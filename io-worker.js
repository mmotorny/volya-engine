// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// Parked OPFS I/O worker (docs/architecture/web-platform.md, #1259, #1261,
// #1289): plain JavaScript, no wasm. Owns the session's
// `FileSystemSyncAccessHandle`s and saved-game `File` snapshots.
//
// Three channels share one worker:
// 1. Synchronous hot path (`serviceLoop`, parked in `Atomics.wait` on
//    `WAKE_SEQ`): `OP_READ` (mounted game files via `handle.read`),
//    `OP_READ_SNAPSHOT` (`.sav` and `.dds` byte snapshots captured during async
//    listing),
//    and `OP_WRITE` / `OP_APPEND` / `OP_READ_WRITABLE` (`user.ltx` and
//    `logs/xray_player.log` mirrored in worker memory). In WebKit (measured on
//    the iOS Simulator), async OPFS Promises, `FileReaderSync` on OPFS `File`
//    blobs, and `FileSystemSyncAccessHandle` quota/lifetime IPC (`write`
//    growing capacity, `truncate`, `close`) all route through the WebContent
//    main-thread RunLoop and deadlock if `Window` is spinning in
//    `Atomics.load`; `handle.read` and `handle.write` within pre-allocated
//    capacity operate directly on the worker's fd.
// 2. Fire-and-forget diagnostic write-behind (`diag_batch` on `onmessage`,
//    woken via `DIAG_PENDING` + `WAKE_SEQ` without `ASYNC_PENDING`): the 6
//    `diagnostic-log/0` … `5` handles (`0..3` for the 1 MiB raw diagnostic
//    trace, `4..5` for the compressed `<= 62 KiB` gameplay session ring) are
//    pre-sized once to 256 KiB at open with a `0x00` sentinel byte after the
//    logical end, so steady-state appends and segment wraps write within
//    capacity and flush synchronously on the worker fd with zero `truncate()`
//    calls and zero RunLoop IPC.
// 3. Asynchronous OPFS setup, flush and directory requests (`postMessage` +
//    `ASYNC_PENDING` + `WAKE_SEQ`, serialized on `msgQueue`): `Window` posts a
//    request and `await`s the reply Promise while keeping `Window`'s RunLoop
//    free. Dirty writable buffers flush to OPFS on `flush` and before any
//    close or directory read. The game log's first flush opens a handle it
//    keeps and reserves capacity for twice the log; later writes that only
//    grow it within that capacity are written (from the first changed byte)
//    and flushed on the hot path right after the reply, without `DIRTY`, so
//    `Window` skips no frame for them (#1351).

const CONTROL_WORDS = 16;
const CONTROL_BYTES = CONTROL_WORDS * 4;
const DATA_BYTES = 256 * 1024;

// Control word indices (must match `platforms/web/src/io_ring.rs`).
const STATE = 0;
const OP = 1;
const STATUS = 2;
const ARG0 = 3;
const ARG1 = 4;
const ARG2 = 5;
const OFFSET_LO = 6;
const OFFSET_HI = 7;
const RESULT_LEN = 8;
const RESULT_LO = 9;
const RESULT_HI = 10;
const WORKER_STAGE = 11;
const DIRTY = 12;
const ASYNC_PENDING = 13;
const DIAG_PENDING = 14;
const WAKE_SEQ = 15;

// STATE values.
const STATE_IDLE = 0;
const STATE_BUSY = 1;
const STATE_DONE = 2;

// STATUS values.
const STATUS_OK = 0;
const STATUS_NOT_FOUND = 1;
const STATUS_LOCKED = 2;
const STATUS_IO_ERR = 3;
const STATUS_INVALID = 4;

// Synchronous ring OP values (pure fd / memory ops; zero RunLoop IPC).
const OP_READ = 1;
const OP_READ_SNAPSHOT = 2;
const OP_WRITE = 3;
const OP_APPEND = 4;
const OP_READ_WRITABLE = 5;
const OP_CLOSE_SAVES = 9;

// OP_WRITE / OP_APPEND flags.
const WRITE_TRUNCATE = 1;
const WRITE_FLUSH = 2;

// Constants matching game.rs, saved_games.rs and diagnostics.rs.
const SAVED_GAMES = "savedgames";
const SAVE_HEAD_BYTES = 8;
const USER_CONFIG = "user.ltx";
const LOGS = "logs";
const PENDING_LOGS = "pending-logs";
const DIAG_DIR = "diagnostic-log";
const DIAG_SEGMENTS = 6;
const DIAG_SEGMENT_BYTES = 256 * 1024;
const ZERO_BYTE = new Uint8Array([0]);
/** The game's log (game.rs `LOG_REL_PATH`): written through a kept handle. */
const GAME_LOG = "logs/xray_player.log";
const KEPT_RESERVE_BYTES = 1024 * 1024;
const CONFIG_ATTEMPTS = 20;
const CONFIG_RETRY_MS = 25;
const CLOSED_WAIT_MS = 5000;
const CLOSED_RETRY_MS = 25;

const encoder = new TextEncoder();

let ctrl = null;
let dataView = null;
let namespaceDir = null;
let mounted = false;
let closed = false;
let handlingAsync = false;
let parkTimer = 0;

/** Read-only `FileSystemSyncAccessHandle`s indexed by `fileId`. */
const vfsHandles = [];
/**
 * Pre-opened read-write mirror slots (`{ path, buf, len, existed, written,
 * dirty }`); the game log's is also `keep`, with its kept `handle`, the bytes
 * its file holds (`diskLen`, equal to `buf` below `diffFrom`) and the capacity
 * reserved for it (`reserved`).
 */
const writableHandles = [];
/** A kept slot to persist once the current ring reply is out. */
let pendingPersist = null;
let configuredWritables = [];
/** Saved-game `File` (`Blob`) snapshots keyed by `snapshotId`. */
const snapshots = new Map();
/** Map from saved-game path (`foo.sav`) to `snapshotId`, for deletion cleanup. */
const snapshotIdsByPath = new Map();
let nextSnapshotId = 1;
/** Pre-sized 256 KiB `FileSystemSyncAccessHandle`s for `diagnostic-log/0` … `5`. */
let diagSegments = null;

let sharedReadWorks = true;
let bounce = null;

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const u32 = (word) => word >>> 0;
const readU64 = (loWord, hiWord) =>
  u32(Atomics.load(ctrl, hiWord)) * 0x100000000 + u32(Atomics.load(ctrl, loWord));

function writeU64(loWord, hiWord, value) {
  const lo = value >>> 0;
  const hi = Math.floor(value / 0x100000000) >>> 0;
  Atomics.store(ctrl, loWord, lo | 0);
  Atomics.store(ctrl, hiWord, hi | 0);
}

function errorText(error) {
  if (error && typeof error === "object" && error.name) {
    return error.message ? `${error.name}: ${error.message}` : String(error.name);
  }
  return String(error?.message ?? error);
}

function isLockError(error) {
  const name = error?.name;
  return name === "NoModificationAllowedError" || name === "InvalidStateError";
}

function isNotFoundError(error) {
  const name = error?.name;
  return name === "NotFoundError" || name === "TypeMismatchError";
}

function statusOf(error) {
  if (isNotFoundError(error)) return STATUS_NOT_FOUND;
  if (isLockError(error)) return STATUS_LOCKED;
  return STATUS_IO_ERR;
}

function finishOk(len = 0, resultU64 = 0) {
  Atomics.store(ctrl, RESULT_LEN, len | 0);
  writeU64(RESULT_LO, RESULT_HI, resultU64);
  Atomics.store(ctrl, STATUS, STATUS_OK);
}

function finishError(status, error) {
  const bytes = encoder.encode(errorText(error));
  const len = Math.min(bytes.byteLength, DATA_BYTES);
  if (len > 0) dataView.set(bytes.subarray(0, len), 0);
  Atomics.store(ctrl, RESULT_LEN, len | 0);
  writeU64(RESULT_LO, RESULT_HI, 0);
  Atomics.store(ctrl, STATUS, status);
}

function readFromHandle(handle, len, at) {
  if (len <= 0) return 0;
  if (sharedReadWorks) {
    try {
      return handle.read(dataView.subarray(0, len), { at });
    } catch (error) {
      if (!(error instanceof TypeError)) throw error;
      sharedReadWorks = false;
      bounce ??= new Uint8Array(DATA_BYTES);
    }
  }
  const dst = bounce.subarray(0, len);
  const n = handle.read(dst, { at });
  if (n > 0) dataView.set(dst.subarray(0, n), 0);
  return n;
}

function ensureBufCapacity(entry, needed) {
  if (entry.buf.byteLength >= needed) return;
  let cap = Math.max(entry.buf.byteLength * 2, 4096);
  if (cap < needed) cap = needed;
  const next = new Uint8Array(cap);
  // The whole buffer: a kept file's bytes past `len` still mirror its disk.
  next.set(entry.buf, 0);
  entry.buf = next;
}

function markDirty(entry) {
  entry.dirty = true;
  Atomics.store(ctrl, DIRTY, 1);
}

/**
 * Before `len` bytes of `dataView` land at `at` in a kept entry's mirror:
 * lowers `diffFrom` to the first byte that differs from what its file holds,
 * so a flush writes only from there.
 */
function noteOverwrite(entry, at, len) {
  if (!entry.keep) return;
  const end = Math.min(at + len, entry.diskLen, entry.diffFrom);
  for (let i = at; i < end; i++) {
    if (entry.buf[i] !== dataView[i - at]) {
      entry.diffFrom = i;
      return;
    }
  }
}

/**
 * After a ring write: a kept file whose handle is open, not shrinking and
 * within its reserved capacity is written right after the reply
 * (`pendingPersist`, pure fd work); anything else flushes asynchronously.
 */
function afterWrite(entry) {
  entry.written = true;
  if (!entry.keep) {
    markDirty(entry);
    return;
  }
  entry.dirty = true;
  if (entry.handle && entry.len >= entry.diskLen && entry.len <= entry.reserved) {
    pendingPersist = entry;
  } else {
    pendingPersist = pendingPersist === entry ? null : pendingPersist;
    Atomics.store(ctrl, DIRTY, 1);
  }
}

/**
 * Writes a kept file's changed tail (from `diffFrom`, or its disk end) through
 * its open handle, shrinks it when the mirror got shorter, and flushes. Pure
 * fd work while within the reserved capacity and not shrinking: WebKit's
 * `write` asks `RunLoop::main()` for capacity only past what the handle holds
 * (documented: WebKit's `FileSystemSyncAccessHandle.cpp`).
 */
function persistKept(entry) {
  const handle = entry.handle;
  const from = Math.min(entry.diffFrom, entry.diskLen, entry.len);
  if (entry.len > from) {
    const n = handle.write(entry.buf.subarray(from, entry.len), { at: from });
    if (n !== entry.len - from) throw new Error(`short write (${n} of ${entry.len - from} bytes)`);
  }
  if (entry.len < entry.diskLen) handle.truncate(entry.len);
  handle.flush();
  entry.diskLen = entry.len;
  entry.diffFrom = Infinity;
  entry.dirty = false;
  entry.existed = true;
}

function closeKept(entry) {
  if (pendingPersist === entry) pendingPersist = null;
  if (!entry?.handle) return;
  try {
    entry.handle.close();
  } catch {
    // Already closed.
  }
  entry.handle = null;
  entry.diskLen = 0;
  entry.reserved = 0;
  entry.diffFrom = Infinity;
}

/**
 * Opens a kept file's handle once (asynchronous: creation and capacity growth
 * wait on WebKit's `RunLoop::main()`), reserves capacity for twice its length
 * (at least `KEPT_RESERVE_BYTES`) by growing the file with `truncate` (WebKit
 * grants capacity rounded up and never takes it back; documented in its
 * source), then persists, which truncates it back to the log's length.
 */
async function flushKeptEntry(entry) {
  if (!entry.handle) {
    entry.handle = await withConfigRetry(() => openReadWrite(namespaceDir, entry.path));
    entry.diskLen = entry.handle.getSize();
    entry.reserved = entry.diskLen;
    entry.diffFrom = 0;
  }
  if (entry.len > entry.reserved) {
    const target = Math.max(KEPT_RESERVE_BYTES, entry.len * 2);
    if (target > entry.diskLen) {
      entry.handle.truncate(target);
      entry.diffFrom = Math.min(entry.diffFrom, entry.diskLen);
      entry.diskLen = target;
    }
    entry.reserved = target;
  }
  persistKept(entry);
}

function updateDirtyFlag() {
  if (!ctrl) return;
  const anyWritable = writableHandles.some((e) => e?.dirty);
  Atomics.store(ctrl, DIRTY, anyWritable ? 1 : 0);
}

async function flushWritableEntry(entry) {
  if (!entry || !entry.dirty) return;
  if (entry.keep) {
    await flushKeptEntry(entry);
    return;
  }
  await withConfigRetry(async () => {
    const handle = await openReadWrite(namespaceDir, entry.path);
    try {
      if (entry.len > 0) {
        handle.write(entry.buf.subarray(0, entry.len), { at: 0 });
      }
      handle.truncate(entry.len);
      handle.flush();
    } finally {
      handle.close();
    }
  });
  entry.dirty = false;
  entry.existed = true;
}

function applyDiagBatch(ops) {
  if (!diagSegments || !Array.isArray(ops)) return;
  const touched = new Set();
  for (const op of ops) {
    const handle = diagSegments[op.segment];
    if (!handle) continue;
    const bytes = op.bytes instanceof Uint8Array ? op.bytes : new Uint8Array(op.bytes);
    if (bytes.byteLength > 0) {
      handle.write(bytes, { at: op.at });
      touched.add(handle);
    }
  }
  for (const handle of touched) {
    handle.flush();
  }
}

async function flushAllDirty() {
  for (const entry of writableHandles) await flushWritableEntry(entry);
  updateDirtyFlag();
}

function normalizeParts(path) {
  const parts = [];
  for (const part of path.split(/[\\/]/)) {
    if (part === "" || part === ".") continue;
    if (part === "..") throw new Error(`".." in path ${JSON.stringify(path)}`);
    parts.push(part);
  }
  return parts;
}

async function openSubdir(dir, path, create) {
  let cur = dir;
  for (const part of normalizeParts(path)) {
    cur = await cur.getDirectoryHandle(part, { create });
  }
  return cur;
}

async function existingSubdir(dir, path) {
  try {
    return await openSubdir(dir, path, false);
  } catch (error) {
    if (isNotFoundError(error)) return null;
    throw error;
  }
}

async function dirEntries(dir) {
  const out = [];
  for await (const handle of dir.values()) out.push(handle);
  return out;
}

async function openReadOnly(fileHandle) {
  try {
    return await fileHandle.createSyncAccessHandle({ mode: "read-only" });
  } catch (error) {
    if (error instanceof TypeError) {
      return await fileHandle.createSyncAccessHandle();
    }
    throw error;
  }
}

async function openReadWrite(root, path) {
  const parts = normalizeParts(path);
  const name = parts.pop();
  if (!name) throw new Error(`empty file path ${JSON.stringify(path)}`);
  let dir = root;
  for (const part of parts) {
    dir = await dir.getDirectoryHandle(part, { create: true });
  }
  const file = await dir.getFileHandle(name, { create: true });
  return await file.createSyncAccessHandle();
}

async function removePath(root, path, recursive, fileOnly, ignoreMissing) {
  const parts = normalizeParts(path);
  const name = parts.pop();
  if (!name) throw new Error(`empty delete path ${JSON.stringify(path)}`);
  try {
    let dir = root;
    for (const part of parts) {
      dir = await dir.getDirectoryHandle(part, { create: false });
    }
    if (fileOnly) {
      await dir.getFileHandle(name, { create: false });
    }
    await withConfigRetry(() => dir.removeEntry(name, { recursive }));
  } catch (error) {
    if (ignoreMissing && isNotFoundError(error)) return;
    throw error;
  }
}

async function withConfigRetry(fn) {
  let attempt = 0;
  for (;;) {
    try {
      return await fn();
    } catch (error) {
      if (isLockError(error) && attempt < CONFIG_ATTEMPTS) {
        attempt++;
        await sleep(CONFIG_RETRY_MS);
        continue;
      }
      throw error;
    }
  }
}

function closeVfsHandles() {
  for (const handle of vfsHandles) {
    try {
      handle?.close();
    } catch {
      // Already closed.
    }
  }
  vfsHandles.length = 0;
}

async function readExistingBytes(root, path) {
  const parts = normalizeParts(path);
  const name = parts.pop();
  if (!name) return null;
  try {
    let dir = root;
    for (const part of parts) {
      dir = await dir.getDirectoryHandle(part, { create: false });
    }
    const fileHandle = await dir.getFileHandle(name, { create: false });
    return await withConfigRetry(async () => {
      const handle = await openReadOnly(fileHandle);
      try {
        const out = new Uint8Array(handle.getSize());
        if (out.byteLength > 0) handle.read(out, { at: 0 });
        return out;
      } finally {
        handle.close();
      }
    });
  } catch (error) {
    if (isNotFoundError(error)) return null;
    throw error;
  }
}

async function closeAndCleanWritableHandles(flushFirst = true) {
  if (flushFirst) {
    for (const entry of writableHandles) {
      try {
        await flushWritableEntry(entry);
      } catch {
        // Best-effort flush on teardown.
      }
    }
  }
  for (const entry of writableHandles) closeKept(entry);
  writableHandles.length = 0;
  pendingPersist = null;
  updateDirtyFlag();
}

async function openWritableSlots(paths) {
  await closeAndCleanWritableHandles(true);
  const opened = [];
  for (const raw of paths) {
    const path = normalizeParts(raw).join("/");
    let existing;
    try {
      existing = await readExistingBytes(namespaceDir, path);
    } catch (error) {
      // Another copy of the app keeps the game log's handle open: its
      // writes here then fail as a write that can't open the file does.
      if (path !== GAME_LOG || !isLockError(error)) throw error;
      existing = null;
    }
    const existed = existing !== null;
    const size = existing ? existing.byteLength : 0;
    const buf = new Uint8Array(Math.max(size, 4096));
    if (existing && size > 0) buf.set(existing, 0);
    const slot = writableHandles.length;
    writableHandles.push({
      path,
      buf,
      len: size,
      existed,
      written: existed,
      dirty: false,
      keep: path === GAME_LOG,
      handle: null,
      diskLen: 0,
      reserved: 0,
      diffFrom: Infinity,
    });
    opened.push({ slot, path, existed, size });
  }
  updateDirtyFlag();
  return opened;
}

function closeDiagHandles() {
  if (!diagSegments) return;
  for (const handle of diagSegments) {
    try {
      handle?.close();
    } catch {
      // Already closed.
    }
  }
  diagSegments = null;
}

function clearSnapshots() {
  snapshots.clear();
  snapshotIdsByPath.clear();
}

async function mountVfsTree(root, subpath, create) {
  closeVfsHandles();
  const vfsDir =
    subpath === ""
      ? root
      : create
        ? await openSubdir(root, subpath, true)
        : await existingSubdir(root, subpath);
  if (!vfsDir) {
    return { files: [], dirs: [], error: `no such directory: ${JSON.stringify(subpath)}` };
  }
  const files = [];
  const dirs = [];
  const pending = [["", vfsDir]];
  try {
    while (pending.length > 0) {
      const [path, dir] = pending.pop();
      dirs.push(path);
      for (const handle of await dirEntries(dir)) {
        const name = handle.name;
        const child = path === "" ? name : `${path}/${name}`;
        if (handle.kind === "directory") {
          pending.push([child, handle]);
        } else {
          const access = await openReadOnly(handle);
          const id = vfsHandles.length;
          vfsHandles.push(access);
          files.push([id, child, access.getSize()]);
        }
      }
    }
    return { files, dirs, error: null };
  } catch (error) {
    closeVfsHandles();
    return { files: [], dirs: [], error: errorText(error) };
  }
}

async function collectSavedGames() {
  clearSnapshots();
  const root = await existingSubdir(namespaceDir, SAVED_GAMES);
  if (!root) return [];
  const out = [];
  const pending = [["", root]];
  while (pending.length > 0) {
    const [path, dir] = pending.pop();
    for (const handle of await dirEntries(dir)) {
      const name = handle.name;
      const child = path === "" ? name : `${path}\\${name}`;
      if (handle.kind === "directory") {
        pending.push([child, handle]);
        continue;
      }
      const blob = await handle.getFile();
      const modifiedMs = blob.lastModified;
      const date = new Date(modifiedMs);
      let head = [];
      let snapshotId = 0;
      // Saves and their pictures directly in the folder are snapshotted;
      // only a save's first bytes are listed.
      const lower = name.toLowerCase();
      const isSave = lower.endsWith(".sav");
      if (path === "" && (isSave || lower.endsWith(".dds"))) {
        try {
          const bytes = new Uint8Array(await blob.arrayBuffer());
          if (isSave) head = Array.from(bytes.subarray(0, SAVE_HEAD_BYTES));
          snapshotId = nextSnapshotId++;
          snapshots.set(snapshotId, bytes);
          snapshotIdsByPath.set(child, snapshotId);
        } catch {
          head = [];
        }
      }
      out.push({
        path: child,
        modified_ms: modifiedMs,
        year: date.getFullYear(),
        month: date.getMonth() + 1,
        day: date.getDate(),
        hour: date.getHours(),
        minute: date.getMinutes(),
        head,
        snapshot_id: snapshotId,
        size: blob.size,
      });
    }
  }
  return out;
}

async function openDiagnosticsStore(create, waitClosed) {
  closeDiagHandles();
  if (!create) {
    const existing = await existingSubdir(namespaceDir, DIAG_DIR);
    if (!existing) return { segments: null, waitedMs: 0, notFound: true };
  }
  const start = performance.now();
  let waited = false;
  for (;;) {
    const opened = [];
    try {
      const dir = await namespaceDir.getDirectoryHandle(DIAG_DIR, { create: true });
      for (const entry of await dirEntries(dir)) {
        const idx = Number(entry.name);
        if (!Number.isInteger(idx) || idx < 0 || idx >= DIAG_SEGMENTS || String(idx) !== entry.name) {
          await dir.removeEntry(entry.name, { recursive: true }).catch(() => {});
        }
      }
      for (let i = 0; i < DIAG_SEGMENTS; i++) {
        const file = await dir.getFileHandle(String(i), { create: true });
        opened.push(await file.createSyncAccessHandle());
      }
      const scratch = new Uint8Array(DIAG_SEGMENT_BYTES);
      const segments = opened.map((handle) => {
        const diskSize = handle.getSize();
        let len = 0;
        if (diskSize > 0 && diskSize <= DIAG_SEGMENT_BYTES) {
          const n = handle.read(scratch.subarray(0, diskSize), { at: 0 });
          const nul = scratch.subarray(0, n).indexOf(0);
          len = nul >= 0 ? nul : n;
        }
        const logical = len > 0 ? scratch.slice(0, len) : new Uint8Array(0);
        let changed = false;
        if (diskSize !== DIAG_SEGMENT_BYTES) {
          handle.truncate(DIAG_SEGMENT_BYTES);
          changed = true;
        }
        if (diskSize > DIAG_SEGMENT_BYTES || (changed && len < DIAG_SEGMENT_BYTES)) {
          handle.write(ZERO_BYTE, { at: len });
          changed = true;
        }
        if (changed) handle.flush();
        return logical;
      });
      diagSegments = opened;
      const waitedMs = waited ? Math.round(performance.now() - start) : 0;
      return { segments, waitedMs, notFound: false };
    } catch (error) {
      for (const h of opened) {
        try {
          h.close();
        } catch {
          // Ignore.
        }
      }
      if (
        waitClosed &&
        isLockError(error) &&
        performance.now() - start < CLOSED_WAIT_MS
      ) {
        waited = true;
        await sleep(CLOSED_RETRY_MS);
        continue;
      }
      throw error;
    }
  }
}

/** Runs a purely synchronous ring operation. */
function runSyncOp(op) {
  switch (op) {
    case OP_READ: {
      const fileId = Atomics.load(ctrl, ARG0);
      const len = Atomics.load(ctrl, ARG1);
      const offset = readU64(OFFSET_LO, OFFSET_HI);
      const handle = vfsHandles[fileId];
      if (!handle) {
        finishError(STATUS_NOT_FOUND, `invalid file id ${fileId}`);
        return;
      }
      if (len < 0 || len > DATA_BYTES) {
        finishError(STATUS_INVALID, `invalid read length ${len}`);
        return;
      }
      const n = readFromHandle(handle, len, offset);
      finishOk(n);
      return;
    }
    case OP_READ_SNAPSHOT: {
      const snapshotId = Atomics.load(ctrl, ARG0);
      const len = Atomics.load(ctrl, ARG1);
      const offset = readU64(OFFSET_LO, OFFSET_HI);
      const bytes = snapshots.get(snapshotId);
      if (!bytes) {
        finishError(STATUS_NOT_FOUND, `no snapshot ${snapshotId}`);
        return;
      }
      if (len < 0 || len > DATA_BYTES) {
        finishError(STATUS_INVALID, `invalid snapshot read length ${len}`);
        return;
      }
      const avail = offset >= bytes.byteLength ? 0 : Math.min(len, bytes.byteLength - offset);
      if (avail > 0) dataView.set(bytes.subarray(offset, offset + avail), 0);
      finishOk(avail, bytes.byteLength);
      return;
    }
    case OP_WRITE: {
      const slot = Atomics.load(ctrl, ARG0);
      const flags = Atomics.load(ctrl, ARG1);
      const dataLen = Atomics.load(ctrl, ARG2);
      const offset = readU64(OFFSET_LO, OFFSET_HI);
      const entry = writableHandles[slot];
      if (!entry || dataLen < 0 || dataLen > DATA_BYTES) {
        finishError(STATUS_INVALID, `invalid writable slot (${slot}, ${dataLen})`);
        return;
      }
      const end = offset + dataLen;
      ensureBufCapacity(entry, end);
      if (offset > entry.len) {
        entry.diffFrom = Math.min(entry.diffFrom, entry.len);
        entry.buf.fill(0, entry.len, offset);
      }
      noteOverwrite(entry, offset, dataLen);
      if (dataLen > 0) entry.buf.set(dataView.subarray(0, dataLen), offset);
      entry.len = flags & WRITE_TRUNCATE ? end : Math.max(entry.len, end);
      afterWrite(entry);
      finishOk(dataLen, entry.len);
      return;
    }
    case OP_APPEND: {
      const slot = Atomics.load(ctrl, ARG0);
      const dataLen = Atomics.load(ctrl, ARG2);
      const entry = writableHandles[slot];
      if (!entry || dataLen < 0 || dataLen > DATA_BYTES) {
        finishError(STATUS_INVALID, `invalid writable append (${slot}, ${dataLen})`);
        return;
      }
      const end = entry.len + dataLen;
      ensureBufCapacity(entry, end);
      noteOverwrite(entry, entry.len, dataLen);
      if (dataLen > 0) entry.buf.set(dataView.subarray(0, dataLen), entry.len);
      entry.len = end;
      afterWrite(entry);
      finishOk(dataLen, entry.len);
      return;
    }
    case OP_READ_WRITABLE: {
      const slot = Atomics.load(ctrl, ARG0);
      const maxLen = Atomics.load(ctrl, ARG1);
      const offset = readU64(OFFSET_LO, OFFSET_HI);
      const entry = writableHandles[slot];
      if (!entry || maxLen < 0 || maxLen > DATA_BYTES) {
        finishError(STATUS_INVALID, `invalid writable read (${slot}, ${maxLen})`);
        return;
      }
      if (!entry.written) {
        finishError(STATUS_NOT_FOUND, "writable file has not been written");
        return;
      }
      const size = entry.len;
      const avail = offset >= size ? 0 : Math.min(maxLen, size - offset);
      if (avail > 0) dataView.set(entry.buf.subarray(offset, offset + avail), 0);
      finishOk(avail, size);
      return;
    }
    case OP_CLOSE_SAVES: {
      clearSnapshots();
      finishOk(0);
      return;
    }
    default: {
      finishError(STATUS_INVALID, `unknown sync op ${op}`);
      return;
    }
  }
}

/** Purely synchronous `Atomics.wait` loop: zero Promises while `Window` spins. */
function serviceLoop() {
  while (!closed && !handlingAsync && Atomics.load(ctrl, ASYNC_PENDING) === 0) {
    Atomics.store(ctrl, WORKER_STAGE, 1);
    while (Atomics.load(ctrl, STATE) !== STATE_BUSY) {
      const seq = Atomics.load(ctrl, WAKE_SEQ);
      if (Atomics.load(ctrl, STATE) === STATE_BUSY) break;
      if (Atomics.load(ctrl, ASYNC_PENDING) !== 0) {
        Atomics.store(ctrl, WORKER_STAGE, 3);
        return;
      }
      if (Atomics.load(ctrl, DIAG_PENDING) !== 0) {
        Atomics.store(ctrl, WORKER_STAGE, 3);
        schedulePark();
        return;
      }
      Atomics.wait(ctrl, WAKE_SEQ, seq);
    }
    const op = Atomics.load(ctrl, OP);
    Atomics.store(ctrl, WORKER_STAGE, 2);
    try {
      runSyncOp(op);
    } catch (error) {
      finishError(statusOf(error), error);
    }
    Atomics.store(ctrl, STATE, STATE_DONE);
    Atomics.notify(ctrl, STATE, 1);
    if (pendingPersist) {
      // After the reply, so `Window` goes on with its frame meanwhile.
      const entry = pendingPersist;
      pendingPersist = null;
      try {
        persistKept(entry);
      } catch (error) {
        console.warn(`${entry.path}: ${errorText(error)}`);
        markDirty(entry);
      }
    }
  }
}

/**
 * Parks in `serviceLoop()` on the next macrotask turn rather than inside a
 * Promise microtask: in WebKit, blocking in `Atomics.wait` before `onmessage`'s
 * `async` continuation returns to `WorkerDedicatedRunLoop` prevents the
 * preceding `postMessage` from flushing to `Window`.
 */
function schedulePark() {
  if (closed || handlingAsync || Atomics.load(ctrl, ASYNC_PENDING) !== 0 || parkTimer !== 0) return;
  parkTimer = setTimeout(() => {
    parkTimer = 0;
    if (!closed && !handlingAsync && Atomics.load(ctrl, ASYNC_PENDING) === 0) serviceLoop();
  }, 0);
}

async function handleAsyncRequest(req) {
  switch (req.kind) {
    case "mount_vfs": {
      const vfs = await mountVfsTree(namespaceDir, req.subpath ?? "", Boolean(req.create));
      if (vfs.error) throw new Error(vfs.error);
      return { json: JSON.stringify({ files: vfs.files, dirs: vfs.dirs }) };
    }
    case "unmount_files": {
      closeVfsHandles();
      return {};
    }
    case "flush": {
      await flushAllDirty();
      return {};
    }
    case "diag_sync": {
      return {};
    }
    case "write_file": {
      const path = normalizeParts(req.path).join("/");
      const bytes = req.bytes instanceof Uint8Array ? req.bytes : new Uint8Array(req.bytes);
      const slotEntry = writableHandles.find((e) => e?.path === path);
      if (slotEntry) {
        ensureBufCapacity(slotEntry, bytes.byteLength);
        if (bytes.byteLength > 0) slotEntry.buf.set(bytes, 0);
        slotEntry.len = bytes.byteLength;
        slotEntry.written = true;
        slotEntry.dirty = true;
        slotEntry.diffFrom = 0;
        await flushWritableEntry(slotEntry);
        updateDirtyFlag();
        return {};
      }
      // A saved game's snapshot no longer reads as the file.
      const parts = normalizeParts(path);
      if (parts[0] === SAVED_GAMES && parts.length > 1) {
        const rel = parts.slice(1).join("\\");
        const snapId = snapshotIdsByPath.get(rel);
        if (snapId !== undefined) {
          snapshots.delete(snapId);
          snapshotIdsByPath.delete(rel);
        }
      }
      await withConfigRetry(async () => {
        const handle = await openReadWrite(namespaceDir, path);
        try {
          if (bytes.byteLength > 0) handle.write(bytes, { at: 0 });
          handle.truncate(bytes.byteLength);
          handle.flush();
        } finally {
          handle.close();
        }
      });
      return {};
    }
    // A saved game's file, written as the original's writer writes it
    // (docs/formats/sav.md 1.4): the folders made, the file opened and
    // truncated, then written; closing is not checked. A failure is a
    // reply, `failed` "open" (the file as it was) or "write" (the file
    // keeps what reached it), with the error's text.
    case "write_save": {
      const parts = normalizeParts(req.path);
      const rel = parts.slice(1).join("\\");
      const snapId = snapshotIdsByPath.get(rel);
      if (snapId !== undefined) {
        snapshots.delete(snapId);
        snapshotIdsByPath.delete(rel);
      }
      const bytes = req.bytes instanceof Uint8Array ? req.bytes : new Uint8Array(req.bytes);
      let handle;
      try {
        handle = await withConfigRetry(() => openReadWrite(namespaceDir, parts.join("/")));
        handle.truncate(0);
      } catch (error) {
        try {
          handle?.close();
        } catch {
          // Not checked.
        }
        return { failed: "open", error: errorText(error) };
      }
      try {
        if (bytes.byteLength > 0) handle.write(bytes, { at: 0 });
      } catch (error) {
        return { failed: "write", error: errorText(error) };
      } finally {
        try {
          handle.flush();
          handle.close();
        } catch {
          // Not checked.
        }
      }
      return {};
    }
    case "read_file": {
      const path = normalizeParts(req.path).join("/");
      const slotEntry = writableHandles.find((e) => e?.path === path);
      if (slotEntry?.dirty) {
        await flushWritableEntry(slotEntry);
        updateDirtyFlag();
      }
      if (slotEntry?.handle) {
        // The kept handle holds the file's lock, and the mirror is its bytes.
        return { present: true, bytes: slotEntry.buf.slice(0, slotEntry.len) };
      }
      const bytes = await readExistingBytes(namespaceDir, path);
      if (slotEntry) {
        if (bytes) {
          ensureBufCapacity(slotEntry, bytes.byteLength);
          if (bytes.byteLength > 0) slotEntry.buf.set(bytes, 0);
          slotEntry.len = bytes.byteLength;
          slotEntry.written = true;
          slotEntry.existed = true;
        } else {
          slotEntry.len = 0;
          slotEntry.written = false;
          slotEntry.existed = false;
        }
      }
      return bytes ? { present: true, bytes } : { present: false };
    }
    case "exists": {
      const path = normalizeParts(req.path).join("/");
      for (const entry of writableHandles) {
        if (entry?.dirty && (entry.path === path || entry.path.startsWith(`${path}/`))) {
          await flushWritableEntry(entry);
        }
      }
      updateDirtyFlag();
      const parts = normalizeParts(path);
      const name = parts.pop();
      if (!name) return { present: true };
      try {
        let dir = namespaceDir;
        for (const part of parts) {
          dir = await dir.getDirectoryHandle(part, { create: false });
        }
        try {
          await dir.getFileHandle(name, { create: false });
          return { present: true };
        } catch (fileErr) {
          if (fileErr?.name === "TypeMismatchError") return { present: true };
          if (!isNotFoundError(fileErr)) throw fileErr;
          await dir.getDirectoryHandle(name, { create: false });
          return { present: true };
        }
      } catch (error) {
        if (isNotFoundError(error)) return { present: false };
        throw error;
      }
    }
    case "delete": {
      const parts = normalizeParts(req.path);
      const normPath = parts.join("/");
      for (const entry of writableHandles) {
        if (entry && (entry.path === normPath || entry.path.startsWith(`${normPath}/`))) {
          closeKept(entry);
          entry.len = 0;
          entry.written = false;
          entry.existed = false;
          entry.dirty = false;
        }
      }
      updateDirtyFlag();
      if (parts[0] === SAVED_GAMES && parts.length > 1) {
        const rel = parts.slice(1).join("\\");
        const snapId = snapshotIdsByPath.get(rel);
        if (snapId !== undefined) {
          snapshots.delete(snapId);
          snapshotIdsByPath.delete(rel);
        }
      }
      await removePath(
        namespaceDir,
        req.path,
        Boolean(req.recursive),
        Boolean(req.fileOnly),
        Boolean(req.ignoreMissing),
      );
      return {};
    }
    case "clear_user_data": {
      clearSnapshots();
      await closeAndCleanWritableHandles(false);
      for (const name of [USER_CONFIG, SAVED_GAMES, LOGS, PENDING_LOGS]) {
        await removePath(namespaceDir, name, true, false, true);
      }
      const reopened = configuredWritables.length > 0
        ? await openWritableSlots(configuredWritables)
        : [];
      return { json: JSON.stringify(reopened) };
    }
    case "list_saves": {
      const saves = await collectSavedGames();
      return { json: JSON.stringify(saves) };
    }
    case "open_diagnostics": {
      const { segments, waitedMs, notFound } = await openDiagnosticsStore(
        Boolean(req.create),
        Boolean(req.waitClosed),
      );
      if (notFound) return { found: false };
      return { found: true, waited_ms: waitedMs, segments };
    }
    case "close_diagnostics": {
      closeDiagHandles();
      let deleted = true;
      if (req.deleteDir) {
        try {
          await namespaceDir.removeEntry(DIAG_DIR, { recursive: true });
        } catch (error) {
          if (!isNotFoundError(error)) deleted = false;
        }
      }
      return { deleted };
    }
    case "close_clean": {
      closed = true;
      await closeAndCleanWritableHandles(true);
      closeVfsHandles();
      closeDiagHandles();
      clearSnapshots();
      return {};
    }
    default:
      throw new Error(`unknown async io-worker request ${JSON.stringify(req.kind)}`);
  }
}

async function dispatchMessage(data) {
  if (data?.type === "mount") {
    try {
      const {
        buffer,
        namespace = "volya-engine",
        vfsRoot = null,
        createVfsRoot = false,
        writableFiles = [],
        listSaves = false,
        diagnostics = null,
      } = data;
      if (!(buffer instanceof SharedArrayBuffer) || buffer.byteLength < CONTROL_BYTES + DATA_BYTES) {
        throw new Error("io-worker: invalid SharedArrayBuffer");
      }
      ctrl = new Int32Array(buffer, 0, CONTROL_WORDS);
      dataView = new Uint8Array(buffer, CONTROL_BYTES, DATA_BYTES);
      Atomics.store(ctrl, WORKER_STAGE, 101);

      const storageRoot = await navigator.storage.getDirectory();
      Atomics.store(ctrl, WORKER_STAGE, 102);
      namespaceDir = await openSubdir(storageRoot, namespace, true);
      Atomics.store(ctrl, WORKER_STAGE, 103);

      const namespaceEntries = (await dirEntries(namespaceDir)).map((h) => h.name);
      Atomics.store(ctrl, WORKER_STAGE, 104);

      configuredWritables = Array.isArray(writableFiles) ? [...writableFiles] : [];
      const writables =
        configuredWritables.length > 0 ? await openWritableSlots(configuredWritables) : [];
      Atomics.store(ctrl, WORKER_STAGE, 105);

      let vfs = null;
      if (vfsRoot !== null && vfsRoot !== undefined) {
        vfs = await mountVfsTree(namespaceDir, vfsRoot, createVfsRoot);
      }
      Atomics.store(ctrl, WORKER_STAGE, 106);

      let saves = null;
      let savesError = null;
      if (listSaves) {
        try {
          saves = await collectSavedGames();
        } catch (error) {
          savesError = errorText(error);
        }
      }

      let diagnosticsOpen = null;
      let diagnosticsSegments = null;
      let diagnosticsError = null;
      if (diagnostics) {
        try {
          const opened = await openDiagnosticsStore(
            diagnostics.create !== false,
            Boolean(diagnostics.waitClosed),
          );
          if (!opened.notFound) {
            diagnosticsOpen = { waited_ms: opened.waitedMs };
            diagnosticsSegments = opened.segments;
          }
        } catch (error) {
          diagnosticsError = errorText(error);
        }
      }

      mounted = true;
      Atomics.store(ctrl, STATE, STATE_IDLE);
      Atomics.store(ctrl, WORKER_STAGE, 10);
      const transfer = diagnosticsSegments ? diagnosticsSegments.map((s) => s.buffer) : [];
      postMessage(
        {
          type: "mounted",
          json: JSON.stringify({
            vfs: vfs && !vfs.error ? { files: vfs.files, dirs: vfs.dirs } : null,
            vfs_error: vfs?.error ?? null,
            writables,
            namespace_entries: namespaceEntries,
            saves,
            saves_error: savesError,
            diagnostics: diagnosticsOpen,
            diagnostics_error: diagnosticsError,
          }),
          diagSegments: diagnosticsSegments,
        },
        transfer,
      );
      schedulePark();
    } catch (error) {
      await closeAndCleanWritableHandles(false).catch(() => {});
      closeVfsHandles();
      closeDiagHandles();
      clearSnapshots();
      postMessage({ type: "error", message: errorText(error) });
    }
    return;
  }

  if (!mounted) return;

  if (parkTimer !== 0) {
    clearTimeout(parkTimer);
    parkTimer = 0;
  }

  if (data?.type === "diag_batch") {
    try {
      applyDiagBatch(data.ops);
    } catch (error) {
      console.warn(`diagnostic log: ${errorText(error)}`);
    } finally {
      Atomics.sub(ctrl, DIAG_PENDING, 1);
    }
    schedulePark();
    return;
  }

  if (data?.type === "diag_close") {
    Atomics.sub(ctrl, ASYNC_PENDING, 1);
    closeDiagHandles();
    schedulePark();
    return;
  }

  if (data?.type === "shutdown") {
    closed = true;
    Atomics.sub(ctrl, ASYNC_PENDING, 1);
    closeVfsHandles();
    closeDiagHandles();
    clearSnapshots();
    await closeAndCleanWritableHandles(true).catch(() => {});
    Atomics.store(ctrl, STATE, STATE_IDLE);
    self.close();
    return;
  }

  if (data?.type === "req") {
    handlingAsync = true;
    Atomics.store(ctrl, WORKER_STAGE, 20);
    let reply;
    let transfer = [];
    try {
      const ok = await handleAsyncRequest(data);
      if (ok?.bytes instanceof Uint8Array) transfer = [ok.bytes.buffer];
      else if (Array.isArray(ok?.segments)) transfer = ok.segments.map((s) => s.buffer);
      reply = { type: "reply", id: data.id, ok };
    } catch (error) {
      reply = { type: "reply", id: data.id, error: errorText(error) };
    } finally {
      handlingAsync = false;
      Atomics.sub(ctrl, ASYNC_PENDING, 1);
    }
    Atomics.store(ctrl, WORKER_STAGE, 21);
    postMessage(reply, transfer);
    schedulePark();
  }
}

let msgQueue = Promise.resolve();
let queuedMsgs = 0;
onmessage = ({ data }) => {
  if (parkTimer !== 0) {
    clearTimeout(parkTimer);
    parkTimer = 0;
  }
  if (mounted && queuedMsgs === 0 && data?.type === "diag_batch") {
    try {
      applyDiagBatch(data.ops);
    } catch (error) {
      console.warn(`diagnostic log: ${errorText(error)}`);
    } finally {
      Atomics.sub(ctrl, DIAG_PENDING, 1);
    }
    schedulePark();
    return;
  }
  queuedMsgs++;
  msgQueue = msgQueue
    .then(() => dispatchMessage(data))
    .finally(() => {
      queuedMsgs--;
    });
};
