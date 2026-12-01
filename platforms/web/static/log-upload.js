// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// Opt-in automatic per-session E2EE log uploads and live upload status (#1298,
// #1300, #1302, #1303, #1307, #1311, #1315, #1317; docs/architecture/diagnostics.md).
//
// When "Send logs automatically" is enabled (`localStorage` key
// `volya-engine.send-logs` === `"1"`), each finished or crash-recovered
// gameplay session's `<= 62 KiB` (`MAX_KEEPALIVE_BUNDLE_BYTES`) structural
// columnar Protobuf + DEFLATE-9 `log_bundle` (`chunks[0]` + rolling tail chunks
// of `performance-log.json` and `xray_player.log`) is sealed in browser Web
// Crypto (`tools/logs/src/crypto.rs`: ephemeral P-256 ECDH + HKDF-SHA256 +
// AES-256-GCM with the 65-byte uncompressed ephemeral key as AAD) and encoded
// into an `EncryptedLogEnvelope` Protobuf via wasm `prost` (`< 63 KiB` total),
// then POSTed immediately as a CORS-simple `keepalive: true` request without
// staging to OPFS beforehand, draining the response body so Chromium releases
// its 64 KiB `inflightKeepaliveBytes` quota at once, and falling back to OPFS
// `volya-engine/pending-logs/` (retaining at most the latest 3 `.vlog`
// envelopes, retried on `online` and app startup) only when offline or
// rejected.

export const DEFAULT_UPLOAD_URL = "https://volya-engine.mmotorny.workers.dev/v1/logs";
export const DEFAULT_PUBLIC_KEY_HEX =
  "04b951a828f04ecfc228b4c2b5083ebc56203ed22c046eeeca19e011515d1981c73df2572339b631f15b327a513bb5ce871e66263d7d590647e53118ecbef87a41";

export const SEND_LOGS_KEY = "volya-engine.send-logs";
export const ACTIVE_SESSION_KEY = "volya-engine.active-game-session";
export const LAST_LOG_SENT_KEY = "volya-engine.last-log-sent-at";
export const SENT_HOLD_MS = 4000;

const NAMESPACE = "volya-engine";
const PENDING_DIR = "pending-logs";
const MAX_PENDING_LOGS = 3;
const HKDF_INFO = new TextEncoder().encode("volya-engine-log-v1");

let encodeEnvelope = null;

/** Connects the wasm `EncryptedLogEnvelope` Protobuf encoder (`encode_log_envelope`). */
export function connect(encodeFn) {
  encodeEnvelope = encodeFn;
}

const queuedPids = new Set();
let queueChain = Promise.resolve();

const statusListeners = new Set();
let currentStatus = { state: "idle", count: 0 };
let fallbackLastSentAt = null;
let sentTimer = null;
let packagingCount = 0;
let knownPendingCount = 0;
let flushingNow = false;

const uploadUrl = () => globalThis.volyaLogUploadUrl ?? DEFAULT_UPLOAD_URL;
const publicKeyHex = () => globalThis.volyaLogPublicKey ?? DEFAULT_PUBLIC_KEY_HEX;
const activeSendingCount = () => Math.max(1, Math.min(MAX_PENDING_LOGS, knownPendingCount + packagingCount));

function validTimestamp(value) {
  if (typeof value === "number") {
    return Number.isFinite(value) && value > 0 ? Math.trunc(value) : null;
  }
  if (typeof value === "string" && /^\d+$/.test(value)) {
    const parsed = Number(value);
    return Number.isSafeInteger(parsed) && parsed > 0 ? parsed : null;
  }
  return null;
}

function readLastSentAt() {
  if (globalThis.volyaLastLogSentAt !== undefined) {
    return validTimestamp(globalThis.volyaLastLogSentAt);
  }
  try {
    const raw = localStorage.getItem(LAST_LOG_SENT_KEY);
    if (raw === null) return fallbackLastSentAt;
    return validTimestamp(raw);
  } catch {
    return fallbackLastSentAt;
  }
}

function recordLastSentAt(now = Date.now()) {
  if (globalThis.volyaUploadStatus) return;
  const ts = Math.trunc(now);
  try {
    localStorage.setItem(LAST_LOG_SENT_KEY, String(ts));
    fallbackLastSentAt = null;
  } catch {
    fallbackLastSentAt = ts;
  }
  notifyStatusListeners();
}

function clearLastSentAt() {
  fallbackLastSentAt = null;
  try {
    localStorage.removeItem(LAST_LOG_SENT_KEY);
  } catch {
    // Storage refused.
  }
}

function clearSentTimer() {
  if (sentTimer !== null) {
    clearTimeout(sentTimer);
    sentTimer = null;
  }
}

function notifyStatusListeners() {
  const snapshot = uploadStatus();
  for (const listener of statusListeners) {
    try {
      listener(snapshot);
    } catch (error) {
      console.warn(`log upload status listener: ${error?.message ?? error}`);
    }
  }
}

function setStatus(state, count) {
  if (!sendLogsEnabled() && state !== "idle") {
    state = "idle";
    count = 0;
  }
  if (state !== "sent") clearSentTimer();
  if (currentStatus.state === state && currentStatus.count === count) return;
  currentStatus = { state, count };
  notifyStatusListeners();
}

/** Current automatic log upload status (`{ state: "idle" | "sending" | "sent" | "waiting", count, lastSentAt }`). */
export function uploadStatus() {
  const override = globalThis.volyaUploadStatus;
  if (override) {
    const overrideLastSentAt =
      typeof override === "object" && override.lastSentAt !== undefined
        ? validTimestamp(override.lastSentAt)
        : globalThis.volyaLastLogSentAt !== undefined
          ? validTimestamp(globalThis.volyaLastLogSentAt)
          : null;
    if (typeof override === "string") {
      return {
        state: override,
        count: override === "sending" || override === "waiting" ? 1 : 0,
        lastSentAt: overrideLastSentAt,
      };
    }
    return {
      state: override.state,
      count: override.count ?? 0,
      lastSentAt: overrideLastSentAt,
    };
  }
  if (!sendLogsEnabled()) return { state: "idle", count: 0, lastSentAt: null };
  return { ...currentStatus, lastSentAt: readLastSentAt() };
}

/** Subscribes to changes in `uploadStatus()`; returns an `unsubscribe` function. */
export function onUploadStatus(listener) {
  statusListeners.add(listener);
  return () => statusListeners.delete(listener);
}

function enqueueTask(fn) {
  const next = queueChain.then(fn, fn);
  queueChain = next.catch(() => {});
  return next;
}

/** Whether automatic session log uploads are enabled (off by default). */
export function sendLogsEnabled() {
  if (globalThis.volyaSendLogs !== undefined) return Boolean(globalThis.volyaSendLogs);
  try {
    return localStorage.getItem(SEND_LOGS_KEY) === "1";
  } catch {
    return false;
  }
}

/** Updates the player's automatic log upload setting; flushes queued logs when turned on. */
export function setSendLogsEnabled(on) {
  const enabled = Boolean(on);
  if (globalThis.volyaSendLogs !== undefined) globalThis.volyaSendLogs = enabled;
  try {
    localStorage.setItem(SEND_LOGS_KEY, enabled ? "1" : "0");
  } catch {
    // Storage refused.
  }
  if (!enabled) {
    if (globalThis.volyaUploadStatus !== undefined) delete globalThis.volyaUploadStatus;
    clearActiveSessionMarker();
    clearSentTimer();
    currentStatus = { state: "idle", count: 0 };
    notifyStatusListeners();
  } else {
    notifyStatusListeners();
    void flushPendingLogs();
  }
}

/** Records that gameplay session `pid` is live and not yet ended, for mid-gameplay crash recovery. */
export function noteActiveGameSession(pid) {
  if (!Number.isInteger(pid) || queuedPids.has(pid)) return;
  if (!sendLogsEnabled()) {
    clearActiveSessionMarker();
    return;
  }
  try {
    localStorage.setItem(ACTIVE_SESSION_KEY, JSON.stringify({ pid }));
  } catch {
    // Storage refused.
  }
}

export function clearActiveSessionMarker(expectedPid = null) {
  try {
    if (expectedPid !== null) {
      const current = JSON.parse(localStorage.getItem(ACTIVE_SESSION_KEY));
      if (current?.pid !== expectedPid) return;
    }
    localStorage.removeItem(ACTIVE_SESSION_KEY);
  } catch {
    try {
      localStorage.removeItem(ACTIVE_SESSION_KEY);
    } catch {
      // Storage refused.
    }
  }
}

function peekActiveSessionMarker() {
  try {
    const raw = localStorage.getItem(ACTIVE_SESSION_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    if (!Number.isInteger(parsed?.pid)) {
      localStorage.removeItem(ACTIVE_SESSION_KEY);
      return null;
    }
    return parsed.pid;
  } catch {
    clearActiveSessionMarker();
    return null;
  }
}

function decodeHex(hex) {
  const clean = String(hex).trim();
  if (clean.length % 2 !== 0) throw new Error("public key hex has odd length");
  const out = new Uint8Array(clean.length / 2);
  for (let i = 0; i < clean.length; i += 2) {
    const byte = Number.parseInt(clean.slice(i, i + 2), 16);
    if (Number.isNaN(byte)) throw new Error("invalid hex in public key");
    out[i / 2] = byte;
  }
  return out;
}

function randomHex(byteCount) {
  const bytes = crypto.getRandomValues(new Uint8Array(byteCount));
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

/**
 * Seals `bundleBytes` into a `prost`-encoded `EncryptedLogEnvelope` Protobuf
 * byte-for-byte compatible with `tools/logs/src/crypto.rs` (`open`).
 */
export async function sealLogEnvelope(bundleBytes, recipientHex = publicKeyHex()) {
  if (typeof encodeEnvelope !== "function") {
    throw new Error("EncryptedLogEnvelope encoder is not initialized");
  }
  const recipientPub = recipientHex instanceof Uint8Array ? recipientHex : decodeHex(recipientHex);
  if (recipientPub.byteLength !== 65 || recipientPub[0] !== 0x04) {
    throw new Error("expected 65-byte uncompressed SEC1 P-256 public key");
  }
  const recipientKey = await crypto.subtle.importKey(
    "raw",
    recipientPub,
    { name: "ECDH", namedCurve: "P-256" },
    false,
    [],
  );
  const keyPair = await crypto.subtle.generateKey(
    { name: "ECDH", namedCurve: "P-256" },
    true,
    ["deriveBits"],
  );
  const ephemeralPub = new Uint8Array(await crypto.subtle.exportKey("raw", keyPair.publicKey));
  const sharedBits = await crypto.subtle.deriveBits(
    { name: "ECDH", public: recipientKey },
    keyPair.privateKey,
    256,
  );
  const salt = new Uint8Array(130);
  salt.set(ephemeralPub, 0);
  salt.set(recipientPub, 65);
  const hkdfKey = await crypto.subtle.importKey("raw", sharedBits, "HKDF", false, ["deriveKey"]);
  const aesKey = await crypto.subtle.deriveKey(
    {
      name: "HKDF",
      hash: "SHA-256",
      salt,
      info: HKDF_INFO,
    },
    hkdfKey,
    { name: "AES-GCM", length: 256 },
    false,
    ["encrypt"],
  );
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const plain = bundleBytes instanceof Uint8Array ? bundleBytes : new Uint8Array(bundleBytes);
  const ciphertextAndTag = new Uint8Array(
    await crypto.subtle.encrypt(
      { name: "AES-GCM", iv, additionalData: ephemeralPub },
      aesKey,
      plain,
    ),
  );
  return encodeEnvelope(ephemeralPub, iv, ciphertextAndTag);
}

async function postEnvelope(bytes) {
  const response = await fetch(uploadUrl(), {
    method: "POST",
    mode: "cors",
    credentials: "omit",
    keepalive: true,
    body: bytes,
  });
  const ok = response.status === 200 || response.status === 201;
  // Drain the response body to end-of-body so Chromium decrements
  // `ResourceFetcher::inflight_keepalive_bytes_` (64 KiB per document) before
  // the next session upload or `flushPendingNow()` retry (#1315).
  await response.arrayBuffer().catch(() => {});
  return ok;
}

async function openPendingDir(create) {
  if (!navigator.storage?.getDirectory) return null;
  const root = await navigator.storage.getDirectory();
  const ns = await root.getDirectoryHandle(NAMESPACE, { create });
  return await ns.getDirectoryHandle(PENDING_DIR, { create });
}

async function listPendingFiles(dir) {
  const names = [];
  for await (const [name, handle] of dir.entries()) {
    if (handle.kind === "file" && name.endsWith(".vlog")) names.push(name);
  }
  names.sort();
  return names;
}

async function trimOldestPending(dir, names) {
  while (names.length > MAX_PENDING_LOGS) {
    const oldest = names.shift();
    await dir.removeEntry(oldest).catch(() => {});
  }
}

async function writePendingEnvelope(envelope) {
  const dir = await openPendingDir(true);
  if (!dir) return null;
  const name = `${String(Date.now()).padStart(15, "0")}-${randomHex(4)}.vlog`;
  const file = await dir.getFileHandle(name, { create: true });
  const writable = await file.createWritable();
  await writable.write(envelope);
  await writable.close();
  const names = await listPendingFiles(dir);
  await trimOldestPending(dir, names);
  knownPendingCount = names.length;
  return name;
}

function finishFlushStatus(sent, remaining) {
  knownPendingCount = remaining;
  if (!sendLogsEnabled()) {
    setStatus("idle", 0);
  } else if (packagingCount > 0) {
    setStatus("sending", activeSendingCount());
  } else if (remaining > 0) {
    setStatus("waiting", remaining);
  } else if (sent > 0) {
    clearSentTimer();
    setStatus("sent", 0);
    if (!globalThis.volyaHoldCheckResult) {
      sentTimer = setTimeout(() => {
        sentTimer = null;
        if (currentStatus.state === "sent" && packagingCount === 0 && knownPendingCount === 0) {
          setStatus("idle", 0);
        }
      }, SENT_HOLD_MS);
    }
  } else if (currentStatus.state !== "sent") {
    setStatus("idle", 0);
  }
  return { sent, remaining };
}

async function flushPendingNow({ alreadySent = 0 } = {}) {
  if (!sendLogsEnabled()) {
    setStatus("idle", 0);
    return { sent: 0, remaining: 0 };
  }
  flushingNow = true;
  try {
    let dir = null;
    try {
      dir = await openPendingDir(false);
    } catch {
      dir = null;
    }
    if (!dir) {
      return finishFlushStatus(alreadySent, 0);
    }
    const names = await listPendingFiles(dir);
    await trimOldestPending(dir, names);
    knownPendingCount = names.length;
    if (names.length === 0) {
      return finishFlushStatus(alreadySent, 0);
    }
    let sent = alreadySent;
    while (names.length > 0 && sendLogsEnabled()) {
      knownPendingCount = names.length;
      setStatus("sending", activeSendingCount());
      const name = names[0];
      let bytes;
      try {
        const file = await (await dir.getFileHandle(name)).getFile();
        bytes = new Uint8Array(await file.arrayBuffer());
      } catch {
        names.shift();
        await dir.removeEntry(name).catch(() => {});
        knownPendingCount = names.length;
        continue;
      }
      try {
        if (await postEnvelope(bytes)) {
          recordLastSentAt();
          names.shift();
          await dir.removeEntry(name).catch(() => {});
          knownPendingCount = names.length;
          sent += 1;
          continue;
        }
      } catch {
        // Offline or unreachable: keep in OPFS for the next retry.
      }
      break;
    }
    return finishFlushStatus(sent, names.length);
  } finally {
    flushingNow = false;
  }
}

/** Uploads any `.vlog` envelopes waiting in OPFS `pending-logs/`. */
export function flushPendingLogs() {
  return enqueueTask(() => flushPendingNow());
}

/**
 * Packages gameplay session `pid` into a `< 63 KiB` `EncryptedLogEnvelope` and
 * dispatches a CORS-simple `keepalive: true` `POST` directly without
 * pre-staging to OPFS, falling back to OPFS `pending-logs/<id>.vlog` if offline
 * or rejected. Clears the mid-gameplay crash marker and raw session logs once
 * either the upload succeeds or the envelope is persisted in OPFS.
 */
export function queueSessionLog(pid, { flushBeforeRead = null, storedOnly = false, call } = {}) {
  if (!Number.isInteger(pid) || queuedPids.has(pid)) {
    return Promise.resolve(false);
  }
  if (!sendLogsEnabled()) {
    clearActiveSessionMarker(pid);
    return Promise.resolve(false);
  }
  queuedPids.add(pid);
  packagingCount += 1;
  setStatus("sending", activeSendingCount());
  return enqueueTask(async () => {
    let sealed = false;
    let counted = true;
    const releasePackaging = () => {
      if (!counted) return;
      counted = false;
      packagingCount = Math.max(0, packagingCount - 1);
    };
    try {
      if (!sendLogsEnabled()) {
        releasePackaging();
        clearActiveSessionMarker(pid);
        setStatus("idle", 0);
        return false;
      }
      setStatus("sending", activeSendingCount());
      await flushBeforeRead?.();
      const { bundle } = await call("log_bundle", { pid, stored_only: storedOnly });
      const envelope = await sealLogEnvelope(bundle);
      if (!sendLogsEnabled()) {
        releasePackaging();
        clearActiveSessionMarker(pid);
        setStatus("idle", 0);
        return false;
      }

      let sentDirect = false;
      try {
        sentDirect = await postEnvelope(envelope);
      } catch {
        sentDirect = false;
      }
      if (sentDirect) {
        recordLastSentAt();
        sealed = true;
        clearActiveSessionMarker(pid);
        await call("clear_session_logs", { pid }).catch(() => {});
        releasePackaging();
        await flushPendingNow({ alreadySent: 1 });
        return true;
      }
      if (!sendLogsEnabled()) {
        releasePackaging();
        clearActiveSessionMarker(pid);
        setStatus("idle", 0);
        return false;
      }
      const written = await writePendingEnvelope(envelope);
      releasePackaging();
      if (written) {
        sealed = true;
        clearActiveSessionMarker(pid);
        await call("clear_session_logs", { pid }).catch(() => {});
      } else {
        queuedPids.delete(pid);
      }
      finishFlushStatus(0, knownPendingCount);
      return sealed;
    } catch (error) {
      releasePackaging();
      const msg = String(error?.message ?? error);
      if (msg === "no logs here") {
        clearActiveSessionMarker(pid);
      } else if (!sealed) {
        queuedPids.delete(pid);
      }
      if (!sendLogsEnabled()) setStatus("idle", 0);
      else if (packagingCount > 0) setStatus("sending", activeSendingCount());
      else if (knownPendingCount > 0) setStatus("waiting", knownPendingCount);
      else setStatus("idle", 0);
      console.warn(`log upload: ${msg}`);
      return false;
    } finally {
      releasePackaging();
    }
  });
}

async function inspectPendingOnStartup() {
  try {
    const dir = await openPendingDir(false);
    if (!dir) return;
    const names = await listPendingFiles(dir);
    const count = Math.min(names.length, MAX_PENDING_LOGS);
    if (count > 0 && sendLogsEnabled() && packagingCount === 0 && !flushingNow && currentStatus.state === "idle") {
      knownPendingCount = count;
      setStatus("waiting", count);
    }
  } catch {
    // Absent or unreadable.
  }
}

/**
 * Startup recovery: packages an unqueued prior gameplay session interrupted
 * mid-game by a crash or tab kill (once `wasm.start` has added any kept
 * `engine.end`), keeping `ACTIVE_SESSION_KEY` set until either the upload
 * succeeds or `pending-logs/<id>.vlog` is persisted, then flushes
 * `pending-logs/`.
 */
export function recoverAndFlush({ call, flushBeforeRead = null } = {}) {
  if (!sendLogsEnabled()) {
    clearActiveSessionMarker();
    setStatus("idle", 0);
    return Promise.resolve(false);
  }
  const priorPid = peekActiveSessionMarker();
  if (priorPid !== null) {
    return queueSessionLog(priorPid, { flushBeforeRead, call });
  }
  void inspectPendingOnStartup();
  return flushPendingLogs();
}

/**
 * Removes all queued `.vlog` envelopes in OPFS `pending-logs/` and clears the
 * active-session recovery marker and last-sent timestamp, leaving the player's
 * `send-logs` preference untouched (`Delete saves and settings`).
 */
export function clearPendingLogs() {
  clearActiveSessionMarker();
  clearLastSentAt();
  knownPendingCount = 0;
  if (packagingCount === 0) {
    clearSentTimer();
    currentStatus = { state: "idle", count: 0 };
  }
  notifyStatusListeners();
  return enqueueTask(async () => {
    if (navigator.storage?.getDirectory) {
      try {
        const root = await navigator.storage.getDirectory();
        const ns = await root.getDirectoryHandle(NAMESPACE, { create: false });
        await ns.removeEntry(PENDING_DIR, { recursive: true });
      } catch {
        // Already absent.
      }
    }
    clearLastSentAt();
    knownPendingCount = 0;
    if (packagingCount === 0) {
      clearSentTimer();
      currentStatus = { state: "idle", count: 0 };
    }
    notifyStatusListeners();
  });
}

if (typeof addEventListener === "function") {
  addEventListener("online", () => {
    if (sendLogsEnabled()) void flushPendingLogs();
  });
}
