// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

import { assert, assertEqual, resumeAfterReload, skip } from "./harness.js";

// The app's base path (tests are served under it, in __test/).
const base = location.pathname.slice(0, location.pathname.indexOf("/__test/") + 1);

/** The `[path, hash]` list injected into a deployed sw.js. */
const precacheOf = (source) => JSON.parse(source.match(/const PRECACHE = (\[.*?\]);/s)[1]);

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
/** Waits for `ok` (may be async) to hold, failing with `what`. */
async function until(ok, what, ms = 5000) {
  const end = performance.now() + ms;
  while (!(await ok())) {
    assert(performance.now() < end, what);
    await sleep(20);
  }
}

/** The "Send anonymous logs" checkbox in Settings' Logs panel. */
const sendLogsToggle = (panel) => {
  const row = [...panel.querySelectorAll(".switch")].find(
    (s) => s.querySelector("strong")?.textContent === "Send anonymous logs",
  );
  return row?.querySelector('input[type="checkbox"]') ?? null;
};

/** Opens Settings; its Logs panel. */
async function openSettingsLogs() {
  await volya.showSettings();
  const panel = [...document.querySelectorAll("#game .panel")].find((p) => p.querySelector(".label")?.textContent === "Logs");
  assert(panel, "no Logs panel");
  return panel;
}

/**
 * Turns this page's log off, deleting it, so a copy of the app (an
 * iframe) keeps its own log in storage.
 */
const pauseLog = () => volya.diagnostics.setEnabled(false, volya.call);

/** Turns this page's log on again, in storage, once the copies let go of its files. */
async function resumeLog() {
  await until(async () => (await volya.diagnostics.setEnabled(false, volya.call)).deleted, "a copy's log files are held", 20000);
  await volya.diagnostics.setEnabled(true, volya.call);
}

/**
 * Reads a ZIP archive (APPNOTE.TXT, stored method 0 or raw DEFLATE method 8):
 * name to `{ bytes, method, compressedSize }`, read through its central
 * directory, each entry checked against its local header and inflated when
 * compressed.
 */
async function unzipEntries(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const end = bytes.length - 22;
  assertEqual(view.getUint32(end, true), 0x06054b50, "the archive's end record");
  const files = new Map();
  let at = view.getUint32(end + 16, true);
  assertEqual(at + view.getUint32(end + 12, true), end, "central directory end");
  for (let i = 0; i < view.getUint16(end + 10, true); i++) {
    assertEqual(view.getUint32(at, true), 0x02014b50, "a central directory entry");
    const method = view.getUint16(at + 10, true);
    assert(method === 0 || method === 8, `unexpected ZIP method ${method}`);
    const compressedSize = view.getUint32(at + 20, true);
    const uncompressedSize = view.getUint32(at + 24, true);
    const nameLength = view.getUint16(at + 28, true);
    const name = new TextDecoder().decode(bytes.subarray(at + 46, at + 46 + nameLength));
    const local = view.getUint32(at + 42, true);
    assertEqual(view.getUint32(local, true), 0x04034b50, "a local header");
    assertEqual(view.getUint16(local + 8, true), method, "local method");
    assertEqual(view.getUint32(local + 18, true), compressedSize, "local compressed size");
    assertEqual(view.getUint32(local + 22, true), uncompressedSize, "local uncompressed size");
    const data = local + 30 + view.getUint16(local + 26, true) + view.getUint16(local + 28, true);
    const raw = bytes.subarray(data, data + compressedSize);
    let content;
    if (method === 0) {
      assertEqual(compressedSize, uncompressedSize, "stored size");
      content = raw.slice();
    } else {
      const stream = new Blob([raw]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
      content = new Uint8Array(await new Response(stream).arrayBuffer());
      assertEqual(content.byteLength, uncompressedSize, "inflated size");
    }
    files.set(name, { bytes: content, method, compressedSize });
    at += 46 + nameLength + view.getUint16(at + 30, true) + view.getUint16(at + 32, true);
  }
  return files;
}

/** The game's log file stored now, or null. */
async function storedGameLog() {
  try {
    const dir = await (await (await navigator.storage.getDirectory()).getDirectoryHandle("volya-engine")).getDirectoryHandle("logs");
    return new Uint8Array(await (await (await dir.getFileHandle("xray_player.log")).getFile()).arrayBuffer());
  } catch {
    return null;
  }
}

/** Stores `text` as the game's log file. */
async function putGameLog(text) {
  const root = await (await navigator.storage.getDirectory()).getDirectoryHandle("volya-engine", { create: true });
  const dir = await root.getDirectoryHandle("logs", { create: true });
  const writable = await (await dir.getFileHandle("xray_player.log", { create: true })).createWritable();
  await writable.write(text);
  await writable.close();
}

/**
 * Calls the `logs` op and unpacks its DEFLATE `.zip`: the files in it and the
 * performance log's trace (if it holds one).
 */
async function readLogArchive(args = {}) {
  const { zip } = await volya.call("logs", args);
  const entries = await unzipEntries(zip);
  const files = new Map([...entries].map(([k, v]) => [k, v.bytes]));
  assert([...files.keys()].every((n) => n === "xray_player.log" || n === "performance-log.json"), `files ${[...files.keys()]}`);
  const json = files.get("performance-log.json");
  const trace = json ? JSON.parse(new TextDecoder().decode(json)) : null;
  if (trace) checkTraceFormat(trace);
  return { zip, entries, files, trace };
}

/**
 * The Trace Event Format's JSON Object Format, as documented: a
 * `traceEvents` array of events, each with `ph`, `name`, `pid`, `tid` and
 * `ts` (µs); `X` with `dur`; `C` with numeric `args`; `i` with a scope.
 */
function checkTraceFormat(trace) {
  assert(Array.isArray(trace.traceEvents), "no traceEvents");
  for (const e of trace.traceEvents) {
    const where = JSON.stringify(e).slice(0, 120);
    assert(["X", "C", "i", "M"].includes(e.ph), `phase: ${where}`);
    assert(typeof e.name === "string" && Number.isInteger(e.pid) && Number.isInteger(e.tid), `fields: ${where}`);
    assert(typeof e.ts === "number", `ts: ${where}`);
    if (e.ph === "X") assert(typeof e.dur === "number" && e.dur >= 0, `dur: ${where}`);
    if (e.ph === "C") assert(Object.values(e.args ?? {}).every((v) => typeof v === "number"), `counter: ${where}`);
    if (e.ph === "i") assert(["t", "p", "g"].includes(e.s), `scope: ${where}`);
  }
}

export const tests = {
  "engine reports ready": async () => {
    const status = await volya.status();
    assertEqual(status.state, "ready", "state");
    assert(/^\d+\.\d+\.\d+$/.test(status.version), `version ${status.version}`);
  },

  "engine runs on the page thread": async () => {
    assertEqual((await volya.status()).thread, "main");
  },

  "status is shown": async () => {
    const el = document.getElementById("status");
    assertEqual(el.dataset.state, "ready", "data-state");
    const { BUILD, BUILT, versionText } = await import(`${base}update.js`);
    assert(/^[0-9a-f]{7,}\+?$/.test(BUILD), `build ${BUILD}`);
    assert(!Number.isNaN(new Date(BUILT).getTime()), `built ${BUILT}`);
    assert(/^\d{4}-\d\d-\d\d \d\d:\d\d · [0-9a-f]{7,}\+?$/.test(versionText()), `version ${versionText()}`);
    // One version: the build's time and commit (missing graphics is said in the page).
    assertEqual(el.textContent, `Volya Engine · ${versionText()}`, "text");
    const startupEvents = JSON.parse((await volya.call("diagnostic_log")).text).traceEvents;
    const audioStates = startupEvents.filter((e) => e.ph === "i" && e.name === "AudioContext state");
    assert(audioStates.length >= 1, "no startup AudioContext state event");
    for (const e of audioStates) {
      assert(typeof e.args.state === "string" && e.args.sample_rate > 0, `AudioContext state args: ${JSON.stringify(e.args)}`);
      assert(
        typeof e.args.base_latency_ms === "number" && Number.isFinite(e.args.base_latency_ms) && e.args.base_latency_ms >= 0,
        `AudioContext state base_latency_ms: ${JSON.stringify(e.args)}`,
      );
      if ("output_latency_ms" in e.args) {
        assert(
          typeof e.args.output_latency_ms === "number" && Number.isFinite(e.args.output_latency_ms) && e.args.output_latency_ms >= 0,
          `AudioContext state output_latency_ms: ${JSON.stringify(e.args)}`,
        );
      }
    }
  },

  "updates: never restart by themselves; opted out, nothing downloads unasked": async () => {
    const { startUpdates } = await import(`${base}update.js`);
    const fake = ({ auto }) => {
      const registration = Object.assign(new EventTarget(), { waiting: null, installing: null, updates: 0, scope: "https://example.test/" });
      registration.update = async () => registration.updates++;
      const container = Object.assign(new EventTarget(), { controller: {} });
      const worker = Object.assign(new EventTarget(), { state: "installing", messages: [] });
      worker.postMessage = (m) => worker.messages.push(m);
      let saved = { auto };
      const store = { read: async () => saved, write: async (s) => (saved = s) };
      const reloads = { count: 0 };
      const reload = () => reloads.count++;
      const updates = startUpdates(Promise.resolve(registration), { container, store, reload, takeOverMs: 50 });
      const waitFor = async () => {
        registration.installing = worker;
        registration.dispatchEvent(new Event("updatefound"));
        registration.installing = null;
        registration.waiting = worker;
        worker.state = "installed";
        worker.dispatchEvent(new Event("statechange"));
      };
      return { updates, registration, container, worker, store: () => saved, waitFor, reloads };
    };
    const tick = () => new Promise((r) => setTimeout(r));

    // Automatic downloads: a downloaded update waits; Finish update applies it.
    const a = fake({ auto: true });
    await tick();
    assert(a.updates.auto, "automatic by default");
    await a.waitFor();
    await a.updates.check();
    assertEqual(a.updates.status, "ready", "status");
    assertEqual(a.worker.messages.length, 0, "restarted by itself");
    a.updates.apply();
    assertEqual(JSON.stringify(a.worker.messages), '[{"type":"take-over"}]', "Finish update didn't apply");
    // It reloads once the new worker takes over, and only once.
    a.container.dispatchEvent(new Event("controllerchange"));
    assertEqual(a.reloads.count, 1, "reloads on take-over");
    await sleep(80);
    assertEqual(a.reloads.count, 1, "reloaded twice");
    // Without word of the take-over, it reloads anyway.
    const c = fake({ auto: true });
    await tick();
    await c.waitFor();
    await c.updates.check();
    c.updates.apply();
    assertEqual(c.reloads.count, 0, "reloaded before the take-over could be told");
    await sleep(80);
    assertEqual(c.reloads.count, 1, "no reload without word of the take-over");
    // Another copy finished an update: a new controller this page didn't ask
    // for reloads it at once (#445); the first install taking over doesn't.
    const d = fake({ auto: true });
    await tick();
    d.container.dispatchEvent(new Event("controllerchange"));
    assertEqual(d.reloads.count, 1, "no reload after an update finished elsewhere");
    d.container.dispatchEvent(new Event("controllerchange"));
    assertEqual(d.reloads.count, 1, "reloaded twice after an update finished elsewhere");
    const first = Object.assign(new EventTarget(), { controller: null });
    let firstReloads = 0;
    startUpdates(Promise.resolve(null), { container: first, store: { read: async () => ({}), write: async () => {} }, reload: () => firstReloads++ });
    first.controller = {};
    first.dispatchEvent(new Event("controllerchange"));
    assertEqual(firstReloads, 0, "reloaded when the first install took over");

    // Opted out: an offer with its size; downloads only when asked; still waits.
    const b = fake({ auto: false });
    await tick();
    assert(!b.updates.auto, "opt-out not read");
    await b.updates.check();
    assertEqual(b.registration.updates, 1, "check");
    b.container.dispatchEvent(new MessageEvent("message", { data: { type: "update-available", build: "c0ffee1", bytes: 1234 } }));
    assertEqual(`${b.updates.status} ${b.updates.bytes} ${b.updates.build}`, "available 1234 c0ffee1", "offer");
    await b.updates.download();
    assertEqual(b.store().consent, "c0ffee1", "consent recorded for that build");
    assertEqual(b.registration.updates, 2, "download asks the browser to install");
    await b.waitFor();
    assertEqual(b.updates.status, "ready", "downloaded");
    assertEqual(b.worker.messages.length, 0, "restarted by itself after download");
    // Turning automatic downloads back on is remembered.
    await b.updates.setAuto(true);
    assertEqual(b.store().auto, true, "setting saved");
  },

  "updates: Check for updates tells found, none, offline and failed apart": async () => {
    const { startUpdates } = await import(`${base}update.js`);
    const tick = () => new Promise((r) => setTimeout(r));
    const fake = (update) => {
      const registration = Object.assign(new EventTarget(), { waiting: null, installing: null, scope: "https://example.test/" });
      const container = Object.assign(new EventTarget(), { controller: {} });
      registration.update = () => update(registration, container);
      const store = { read: async () => ({}), write: async () => {} };
      return startUpdates(Promise.resolve(registration), { container, store });
    };
    const outcome = async (update) => {
      const updates = fake(update);
      await tick();
      return [await updates.checkNow(), updates.requested];
    };
    // A new worker installs (automatic downloads, or consented).
    const installs = async (registration) => {
      registration.installing = Object.assign(new EventTarget(), { state: "installing" });
      registration.dispatchEvent(new Event("updatefound"));
    };
    assertEqual(String(await outcome(installs)), "found,true", "installing");
    // Opted out: the worker offers it and refuses; nothing is left installing.
    const offers = async (registration, container) => {
      registration.dispatchEvent(new Event("updatefound"));
      container.dispatchEvent(new MessageEvent("message", { data: { type: "update-available", build: "b2", bytes: 1 } }));
      throw new TypeError("install failed");
    };
    assertEqual(String(await outcome(offers)), "found,true", "offered");
    // Already downloaded.
    assertEqual(String(await outcome(async (r) => (r.waiting = {}))), "found,true", "waiting");
    assertEqual(String(await outcome(async () => {})), "none,false", "none");
    const rejects = async () => {
      throw new TypeError("Failed to update a ServiceWorker");
    };
    assertEqual(String(await outcome(rejects)), "failed,false", "failed while the browser says it's online");
    Object.defineProperty(navigator, "onLine", { configurable: true, get: () => false });
    try {
      assertEqual(String(await outcome(rejects)), "offline,false", "offline");
    } finally {
      delete navigator.onLine;
    }
  },

  // Audio output needs SharedArrayBuffer (#354). GitHub Pages can't send
  // COOP/COEP: the service worker adds them; test pages run without it, so
  // the dev server sends them for everything but the app's page.
  "page is cross-origin isolated": () => {
    assertEqual(self.crossOriginIsolated, true);
    assert(typeof SharedArrayBuffer === "function", "no SharedArrayBuffer");
  },

  "a page the service worker didn't serve reloads once, as soon as it can": async () => {
    const { ensureIsolated } = await import(`${base}isolation.js`);
    const tick = () => new Promise((r) => setTimeout(r));
    const env = ({ controller = null, active = null, installing = null, stored = {} } = {}) => {
      const container = Object.assign(new EventTarget(), { controller });
      const items = { ...stored };
      const storage = { getItem: (k) => items[k] ?? null, setItem: (k, v) => (items[k] = v), removeItem: (k) => delete items[k] };
      const registration = { active, installing, waiting: null };
      const e = { container, storage, reloads: 0, items, isolated: false };
      e.run = () => ensureIsolated({ ...e, registered: Promise.resolve(registration), reload: () => e.reloads++ });
      return e;
    };
    // Isolated: nothing to do.
    const ok = env();
    assertEqual(await ensureIsolated({ ...ok, isolated: true, reload: () => ok.reloads++ }), "isolated", "isolated");
    // A hard reload, the worker installed: reloads at once.
    const hard = env({ active: {} });
    assertEqual([await hard.run(), hard.reloads].join(), "reloading,1", "hard reload");
    // The reload didn't isolate it: no second reload in the page session.
    assertEqual([await hard.run(), hard.reloads].join(), "blocked,1", "a second time");
    // Once isolated, a later hard reload reloads again.
    assertEqual(await ensureIsolated({ ...hard, isolated: true }), "isolated", "isolated after all");
    assertEqual([await hard.run(), hard.reloads].join(), "reloading,2", "a later hard reload");
    // First visit: reloads once the worker installed and claimed the page.
    const installing = Object.assign(new EventTarget(), { state: "installing" });
    const first = env({ installing });
    const outcome = first.run();
    await tick();
    assertEqual(first.reloads, 0, "reloaded before the worker controls the page");
    first.container.dispatchEvent(new Event("controllerchange"));
    assertEqual([await outcome, first.reloads].join(), "reloading,1", "first visit");
    // An install that fails: no reload, the player is told.
    const failing = Object.assign(new EventTarget(), { state: "installing" });
    const failed = env({ installing: failing });
    const failure = failed.run();
    await tick();
    failing.state = "redundant";
    failing.dispatchEvent(new Event("statechange"));
    assertEqual([await failure, failed.reloads].join(), "blocked,0", "failed install");
    // Served by the worker and not isolated: the browser ignores the headers.
    const ignored = env({ controller: {}, active: {} });
    assertEqual([await ignored.run(), ignored.reloads].join(), "blocked,0", "headers ignored");
  },

  "service worker controls the app scope": async () => {
    const timeout = new Promise((_, reject) => setTimeout(() => reject(new Error("timeout")), 10000));
    const registration = await Promise.race([navigator.serviceWorker.ready, timeout]);
    assert(registration.scope.endsWith("/volya-engine/"), `scope ${registration.scope}`);
  },

  // The dev server sends the app's page without them, as GitHub Pages does.
  "the service worker serves the app with COOP and COEP": async () => {
    if (!navigator.serviceWorker.controller) {
      await new Promise((resolve) => navigator.serviceWorker.addEventListener("controllerchange", resolve, { once: true }));
    }
    const page = await fetch(base);
    const worker = await fetch(`${base}audio-worker.js`);
    for (const [name, response] of [["page", page], ["audio worker", worker]]) {
      assertEqual(response.headers.get("Cross-Origin-Opener-Policy"), "same-origin", `${name} COOP`);
      assertEqual(response.headers.get("Cross-Origin-Embedder-Policy"), "require-corp", `${name} COEP`);
    }
    for (const response of [page, worker]) await response.arrayBuffer();
  },

  "the whole app works offline once installed": async () => {
    const registration = await navigator.serviceWorker.ready;
    // The page must be controlled to use the kept copies.
    if (!navigator.serviceWorker.controller) {
      await new Promise((resolve) => navigator.serviceWorker.addEventListener("controllerchange", resolve, { once: true }));
    }
    assert(registration.active, "no active service worker");
    const source = await (await fetch(`${base}sw.js`, { cache: "no-store" })).text();
    const files = precacheOf(source).map(([path]) => path);
    assert(files.includes("./") && files.includes("index.html") && files.some((f) => f.endsWith(".wasm")), `files ${files.join(" ")}`);
    const name = source.match(/const CACHE = "(volya-engine-build-[0-9a-f]+)";/)?.[1];
    assert(name, "no build cache name injected");
    const cache = await caches.open(name);
    const kept = async (path) => Boolean(await cache.match(new URL(path, registration.scope).href));
    for (let i = 0; i < 100 && !(await Promise.all(files.map(kept))).every(Boolean); i++) {
      await new Promise((r) => setTimeout(r, 100));
    }
    const offline = (on) => fetch(`${base}__test/offline/${on ? "on" : "off"}`, { method: "POST" });
    await offline(true);
    try {
      const unreachable = await fetch(`${base}not-in-the-build`).then(() => false, () => true);
      assert(unreachable, "the network is still reachable");
      const missing = [];
      for (const file of files) {
        const response = await fetch(`${base}${file === "./" ? "" : file}`).catch(() => null);
        if (!response?.ok || (await response.arrayBuffer()).byteLength === 0) missing.push(file);
      }
      assertEqual(missing.join(" "), "", "files unavailable offline");
    } finally {
      await offline(false);
    }
  },

  "an update installs into a cache of its own, with consent, verified, and waits; the running build is untouched": async () => {
    const source = await (await fetch(`${base}sw.js`, { cache: "no-store" })).text();
    const scope = "https://example.test/app/";
    const hashOf = async (text) =>
      Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text))).slice(0, 8), (b) => b.toString(16).padStart(2, "0")).join("");
    // A fake CacheStorage: name → (url → response).
    const storage = new Map();
    const caches = {
      open: async (name) => {
        if (!storage.has(name)) storage.set(name, new Map());
        const entries = storage.get(name);
        return { match: async (url) => entries.get(url)?.clone(), put: async (url, response) => void entries.set(url, response) };
      },
      has: async (name) => storage.has(name),
      keys: async () => [...storage.keys()],
      delete: async (name) => storage.delete(name),
    };
    const SETTINGS = "volya-engine-settings";
    const setSettings = async (settings) => (await caches.open(SETTINGS)).put(`${scope}__settings.json`, new Response(JSON.stringify(settings)));
    // The network: path → body; what install fetched.
    let network = {};
    let downloaded = [];
    const fakeFetch = async (url) => {
      const path = (url.url ?? url).slice(scope.length);
      downloaded.push(path);
      const body = network[path];
      return body === undefined ? new Response("", { status: 404 }) : new Response(body, { headers: { "Content-Type": "text/plain" } });
    };
    let told = [];
    const registration = { scope, active: null };
    // Runs the real sw.js for a build of `files` (path → body) against fakes.
    const worker = async (build, files) => {
      const precache = await Promise.all(Object.entries(files).map(async ([path, body]) => [path, await hashOf(body), body.length]));
      const listeners = {};
      const state = { skipped: 0, claimed: 0 };
      const client = { postMessage: (m) => told.push(m) };
      const self = {
        addEventListener: (type, f) => (listeners[type] = f),
        skipWaiting: () => state.skipped++,
        registration,
        clients: { claim: async () => state.claimed++, matchAll: async () => [client] },
      };
      const code = source
        .replace(/const CACHE = ".*?";/, `const CACHE = "volya-engine-build-${build}";`)
        .replace(/const BUILD = ".*?";/, `const BUILD = ${JSON.stringify(build)};`)
        .replace(/const PRECACHE = \[.*?\];/s, `const PRECACHE = ${JSON.stringify(precache)};`);
      new Function("self", "caches", "fetch", code)(self, caches, fakeFetch);
      const run = async (type, data) => {
        let done;
        listeners[type]({ data, waitUntil: (p) => (done = p) });
        await done;
      };
      const install = async () => {
        downloaded = [];
        told = [];
        let error = null;
        await run("install").catch((e) => (error = e));
        return error;
      };
      const activate = async () => {
        await run("activate");
        registration.active = self;
      };
      // What this worker serves for `path`, or null when it leaves it to the network.
      const serve = async (path) => {
        let response = null;
        listeners.fetch({ request: { method: "GET", url: `${scope}${path}` }, respondWith: (p) => (response = p) });
        return response && (await response).text();
      };
      return { state, run, install, activate, serve };
    };
    const files = (name) => [...(storage.get(`volya-engine-build-${name}`)?.keys() ?? [])].map((u) => u.slice(scope.length)).sort().join(" ");

    // The first install downloads even when opted out, and serves its build.
    await setSettings({ auto: false });
    const v1 = { "a.js": "a1", "b.wasm": "b1" };
    network = { ...v1 };
    const b1 = await worker("b1", v1);
    assertEqual(await b1.install(), null, "first install failed");
    assertEqual(downloaded.sort().join(" "), "a.js b.wasm", "first install");
    assertEqual(told.length, 0, "a first install announced as an update");
    await b1.activate();
    assertEqual(await b1.serve("b.wasm"), "b1", "served");
    assertEqual(await b1.serve("elsewhere.js"), null, "a file outside the build served from the cache");
    // Opted out: no download; the pages hear the size; the install fails.
    const v2 = { "a.js": "a1", "b.wasm": "b2-wasm", "c.css": "c2" };
    network = { ...v2 };
    const b2 = await worker("b2", v2);
    assert(await b2.install(), "install succeeded without consent");
    assertEqual(downloaded.join(" "), "", "downloaded without consent");
    assertEqual(JSON.stringify(told), '[{"type":"update-available","build":"b2","bytes":9,"files":2}]', "told");
    // Consent for that build: only the changed files download, the
    // unchanged one is copied; it waits.
    await setSettings({ auto: false, consent: "b2" });
    assertEqual(await b2.install(), null, "install with consent failed");
    assertEqual(downloaded.sort().join(" "), "b.wasm c.css", "update");
    assertEqual(files("b2"), "a.js b.wasm c.css", "the update's cache");
    assertEqual(told[0]?.type, "update-downloading", "told downloading");
    assertEqual(b2.state.skipped, 0, "took over without being asked");
    // The mix of #444: the running build still serves its own files.
    assertEqual([await b1.serve("a.js"), await b1.serve("b.wasm")].join(" "), "a1 b1", "the running build got the update's files");
    assertEqual(files("b1"), "a.js b.wasm", "the running build's cache changed");
    await b2.run("message", { type: "something else" });
    assertEqual(b2.state.skipped, 0, "took over on another message");
    await b2.run("message", { type: "take-over" });
    assertEqual(b2.state.skipped, 1, "did not take over when asked");
    // Consent was for b2 only.
    assert(await (await worker("b3", { ...v2, "d.js": "d3" })).install(), "b3 installed on b2's consent");
    // A download that isn't the build's (stale, half deployed) fails the
    // install; the next try downloads only what is still missing.
    await setSettings({ auto: true });
    const v4 = { "a.js": "a1", "b.wasm": "b4-wasm", "d.js": "d4" };
    network = { ...v4, "b.wasm": "b2-wasm" };
    const b4 = await worker("b4", v4);
    const mismatch = await b4.install();
    assert(String(mismatch).includes("b.wasm"), `a stale download installed: ${mismatch}`);
    await sleep(20);
    assertEqual(await b1.serve("b.wasm"), "b1", "the running build changed by a failed install");
    network = { ...v4 };
    assertEqual(await b4.install(), null, "retry failed");
    assertEqual(downloaded.join(" "), "b.wasm", "retry");
    // Nothing missing, nothing downloads; an evicted copy comes from another
    // build's cache, else the network.
    await b4.install();
    assertEqual(downloaded.join(" "), "", "no changes");
    storage.get("volya-engine-build-b4").delete(`${scope}a.js`);
    await b4.install();
    assertEqual(downloaded.join(" "), "", "evicted copy downloaded though kept elsewhere");
    for (const name of ["b1", "b2", "b3", "b4"]) storage.get(`volya-engine-build-${name}`).delete(`${scope}a.js`);
    await b4.install();
    assertEqual(downloaded.join(" "), "a.js", "evicted copy");
    // Activation deletes the other builds' caches and the legacy one, whose
    // settings move unless there are newer.
    storage.delete(SETTINGS);
    const legacy = await caches.open("volya-engine-app");
    await legacy.put(`${scope}__settings.json`, new Response('{"auto":false}'));
    await legacy.put(`${scope}a.js`, new Response("a0"));
    await b4.activate();
    assertEqual([...storage.keys()].sort().join(" "), `volya-engine-build-b4 ${SETTINGS}`, "caches after activation");
    assertEqual(await (await (await caches.open(SETTINGS)).match(`${scope}__settings.json`)).text(), '{"auto":false}', "settings moved");
    assertEqual(b4.state.claimed, 1, "claims once active");
    assertEqual(await b4.serve("d.js"), "d4", "served after activation");
  },

  "game files the browser deleted are said so, on the import screen": async () => {
    // Without graphics the app says it can't run the game instead (no import screen).
    if ((await volya.status()).gpu.state !== "ready") skip("no graphics here");
    localStorage.setItem("volya-engine.imported", "1");
    try {
      await volya.refresh();
      const notice = document.querySelector("#game .callout.problem strong");
      assertEqual(notice?.textContent, "The browser deleted the game files", "notice");
    } finally {
      localStorage.removeItem("volya-engine.imported");
      await volya.refresh();
    }
    assert(!document.querySelector("#game .callout.problem"), "notice without the mark");
  },

  "a damaged import record is said so, on the import screen": async () => {
    if ((await volya.status()).gpu.state !== "ready") skip("no graphics here");
    const status = await volya.call("game_status");
    if (status.imported || status.written > 0) skip("a real import is present");
    const dir = await (await navigator.storage.getDirectory()).getDirectoryHandle("volya-engine", { create: true });
    const file = await dir.getFileHandle("import.json", { create: true });
    const writable = await file.createWritable();
    await writable.write("not json");
    await writable.close();
    try {
      await volya.refresh();
      const notice = document.querySelector("#game .callout.problem");
      assertEqual(notice?.querySelector("strong")?.textContent, "The game files are damaged", "notice");
      assert(notice.textContent.includes("import.json:"), `engine's words missing: ${notice.textContent}`);
    } finally {
      await dir.removeEntry("import.json");
      await volya.refresh();
    }
  },

  "settings: updates and a danger zone, reachable from the bottom": async () => {
    const settings = [...document.querySelectorAll("#game .bottom button")].find((b) => b.textContent === "Settings");
    assert(settings, "no Settings button at the bottom");
    // Scrolled down to reach it, as on a short screen: Settings opens at its top.
    document.body.style.minHeight = "300vh";
    scrollTo(0, document.documentElement.scrollHeight);
    // Settled before the tap, as a player's scroll is: iOS Safari scrolls
    // asynchronously, and a scroll still on its way may land after the
    // app's scroll to the top (measured: the iOS Simulator kept the bottom
    // in 4 runs of 5 before this wait, in none of 3 since).
    const frame = () => new Promise((r) => requestAnimationFrame(r));
    for (let i = 0, last = -1; i < 50 && scrollY !== last; i++) {
      last = scrollY;
      await frame();
      await frame();
    }
    settings.click();
    for (let i = 0; i < 50 && !document.querySelector(".screen-head"); i++) await new Promise((r) => setTimeout(r, 20));
    const labels = [...document.querySelectorAll("#game .label")].map((l) => l.textContent);
    assert(labels.includes("Updates") && !labels.includes("Storage"), `labels ${labels}`);
    for (let i = 0; i < 50 && scrollY !== 0; i++) await new Promise((r) => setTimeout(r, 20));
    assertEqual(scrollY, 0, "Settings opened scrolled");
    document.body.style.minHeight = "";
    const toggle = document.querySelector('#game .switch input[type="checkbox"]');
    assert(toggle && toggle.checked, "automatic updates not on by default");
    assert(
      [...document.querySelectorAll("#game .panel button")].some((b) => b.textContent === "Check for updates"),
      "no Check for updates button",
    );
    assertEqual(document.activeElement?.textContent, "‹ Back", "focus starts on Back (keyboard)");
    // Licences (#757) is in the footer beside the source (#859), not here:
    // Volya Engine's licence, then the third-party notices (#860), on a
    // screen of the app's own (#854), not a new tab; Back returns to the screen it was opened from.
    assert(![...document.querySelectorAll("#game a")].some((a) => a.textContent === "Licences"), "Licences still in Settings");
    const licences = document.querySelector("footer .links a.licences");
    assert(licences && !licences.closest("[hidden]"), "no Licences link in the footer");
    assertEqual(licences.closest(".links"), document.querySelector("footer .source").closest(".links"), "Licences not on the source's line");
    assertEqual(new URL(licences.href).pathname, `${base}third-party-licenses.txt`, "Licences' target");
    assert(!licences.target, "Licences opens another tab");
    const notices = await (await fetch(licences.href)).text();
    const here = location.href;
    licences.click();
    const heading = () => document.querySelector(".screen-head h2")?.textContent;
    for (let i = 0; i < 100 && !document.querySelector("#game .notices pre"); i++) await new Promise((r) => setTimeout(r, 20));
    assertEqual(location.href, here, "Licences left the page");
    assertEqual(heading(), "Licences", "the Licences screen's heading");
    const text = document.querySelector("#game .notices pre")?.textContent;
    assert(text?.startsWith("Volya Engine, under BSD-3-Clause:\n\nBSD 3-Clause License\n") && text === notices, "the licences not shown whole");
    assert(text.indexOf("\nThird-party software in this app") > text.indexOf("THIS SOFTWARE IS PROVIDED"), "the third-party notices not after Volya Engine's licence");
    assertEqual(document.activeElement?.textContent, "‹ Back", "focus on Licences' Back (keyboard)");
    document.activeElement.click();
    for (let i = 0; i < 50 && heading() !== "Settings"; i++) await new Promise((r) => setTimeout(r, 20));
    assertEqual(heading(), "Settings", "Back did not return to Settings");
    // The logo leads Home too.
    document.querySelector(".brand").click();
    for (let i = 0; i < 50 && document.querySelector(".screen-head"); i++) await new Promise((r) => setTimeout(r, 20));
    assert(!document.querySelector(".screen-head"), "the logo did not lead Home");
    // From the first screen, Licences' Back returns to it.
    licences.click();
    for (let i = 0; i < 100 && heading() !== "Licences"; i++) await new Promise((r) => setTimeout(r, 20));
    assertEqual(heading(), "Licences", "Licences from the first screen");
    document.activeElement.click();
    for (let i = 0; i < 50 && document.querySelector(".screen-head"); i++) await new Promise((r) => setTimeout(r, 20));
    assert(!document.querySelector(".screen-head"), "Back did not return to the first screen");
    [...document.querySelectorAll("#game .bottom button")].find((b) => b.textContent === "Settings").click();
    for (let i = 0; i < 50 && !document.querySelector(".screen-head"); i++) await new Promise((r) => setTimeout(r, 20));
    document.activeElement.click();
    for (let i = 0; i < 50 && document.querySelector(".screen-head"); i++) await new Promise((r) => setTimeout(r, 20));
    assert(!document.querySelector(".screen-head"), "Back did not leave Settings");
  },

  "Check for updates: up to date, can't reach the server, found leads Home": async () => {
    const registration = await navigator.serviceWorker.ready;
    const wait = async (ok, what) => {
      for (let i = 0; i < 250 && !ok(); i++) await new Promise((r) => setTimeout(r, 20));
      assert(ok(), what);
    };
    const TEXTS = ["Check for updates", "Checking…", "Up to date", "Can't check while offline", "Couldn't check for updates"];
    const button = () => [...document.querySelectorAll("#game .panel button")].find((b) => TEXTS.includes(b.textContent));
    [...document.querySelectorAll("#game .bottom button")].find((b) => b.textContent === "Settings").click();
    await wait(() => button()?.textContent === "Check for updates", "no Check for updates in Settings");
    // This build is the one served: the real check finds nothing.
    button().click();
    assertEqual(button().textContent, "Checking…", "while checking");
    assert(button().disabled, "enabled while checking");
    await wait(() => button().textContent === "Up to date", `after the check: ${button().textContent}`);
    await wait(() => button().textContent === "Check for updates" && !button().disabled, "the button didn't return");
    // The server unreachable while the browser says it's online: the cause
    // isn't known. What update() rejects with, as measured.
    const offline = (on) => fetch(`${base}__test/offline/${on ? "on" : "off"}`, { method: "POST" });
    let rejection;
    await offline(true);
    try {
      rejection = await registration.update().then(
        () => "resolved",
        (e) => `${e.name}: ${e.message}`,
      );
      button().click();
      await wait(() => button().textContent === "Couldn't check for updates", `unreachable: ${button().textContent}`);
    } finally {
      await offline(false);
    }
    // An update found (a new worker installing): Home, where its row is.
    const update = registration.update;
    registration.update = async () => registration.dispatchEvent(new Event("updatefound"));
    try {
      await wait(() => button()?.textContent === "Check for updates", "the button didn't return after failing");
      button().click();
      await wait(() => !document.querySelector(".screen-head"), "found didn't lead Home");
      assert([...document.querySelectorAll("#game .bottom button")].some((b) => b.textContent === "Settings"), "not Home");
    } finally {
      registration.update = update;
    }
    return `update() unreachable: ${rejection}; navigator.onLine ${navigator.onLine}`;
  },

  "Delete saves and settings: asks first, deletes saves, settings, and any stored logs, and the game then starts from the defaults": async () => {
    const dir = await (await navigator.storage.getDirectory()).getDirectoryHandle("volya-engine", { create: true });
    const put = async (at, name, text) => {
      const writable = await (await at.getFileHandle(name, { create: true })).createWritable();
      await writable.write(text);
      await writable.close();
    };
    const names = async () => {
      const out = [];
      for await (const name of dir.keys()) out.push(name);
      return out.sort();
    };
    const button = (label) => [...document.querySelectorAll("#game button")].find((b) => b.textContent === label);
    await put(dir, "user.ltx", "bind forward kT\r\n");
    await put(await dir.getDirectoryHandle("savedgames", { create: true }), "test.sav", "test");
    await put(await dir.getDirectoryHandle("logs", { create: true }), "xray_player.log", "line\r\n");
    await put(await dir.getDirectoryHandle("pending-logs", { create: true }), "0001.vlog", "\x0a\x02\x04\x00");
    const storage = JSON.stringify(Object.entries(localStorage).sort());
    localStorage.setItem("volya-engine.last-log-sent-at", "1795982640000");
    const cached = (await caches.keys()).sort().join();
    volya.diagnostics.event("test before deleting", { run: "smoke" });
    await volya.call("diagnostic_log");
    const others = (await names()).filter((n) => !["user.ltx", "savedgames", "logs", "pending-logs", "diagnostic-log"].includes(n));
    await volya.showSettings();
    const remove = button("Delete saves and settings");
    assert(remove?.closest(".danger-zone"), "no Delete saves and settings in the danger zone");
    assertEqual(
      remove.closest(".danger-item").querySelector(".note").textContent,
      "Deletes the game's saves, settings and stored logs from this app's storage. The game then starts with its default settings.",
      "the note",
    );
    // Asked first; Escape (the keyboard) cancels.
    remove.click();
    const ask = document.querySelector("#game .confirm");
    assertEqual(ask?.querySelector("strong").textContent, "Delete the game's saves and settings?", "the question");
    assertEqual(document.activeElement?.textContent, "Cancel", "focus on Cancel");
    document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    await until(() => !document.querySelector("#game .confirm") && button("Delete saves and settings"), "Escape didn't cancel");
    assertEqual(document.activeElement?.textContent, "Delete saves and settings", "focus back on the button");
    assert((await names()).includes("user.ltx"), "deleted though cancelled");
    button("Delete saves and settings").click();
    button("Delete").click();
    await until(() => document.querySelector('#game [role="status"]')?.textContent === "Saves and settings deleted", "not deleted");
    // The performance log starts anew.
    const status = await volya.call("diagnostic_log_status");
    assert(status.on, "the performance log is off");
    const { text } = await volya.call("diagnostic_log");
    const restartedEvents = JSON.parse(text).traceEvents;
    assert(!restartedEvents.some((e) => e.name === "test before deleting"), "the performance log is left");
    const restartedAudio = restartedEvents.find(
      (e) => e.ph === "i" && e.name === "AudioContext state" && e.pid === status.session.pid,
    );
    assert(
      restartedAudio &&
        typeof restartedAudio.args.state === "string" &&
        restartedAudio.args.sample_rate > 0 &&
        typeof restartedAudio.args.base_latency_ms === "number" &&
        Number.isFinite(restartedAudio.args.base_latency_ms),
      `restarted session AudioContext state: ${JSON.stringify(restartedAudio)}`,
    );
    assertEqual((await names()).filter((n) => n !== "diagnostic-log"), others, "what's left in storage");
    assertEqual(await storedGameLog(), null, "the game's log is left");
    assertEqual(await volya.call("user_config"), null, "a user configuration is still read");
    assertEqual(JSON.stringify(Object.entries(localStorage).sort()), storage, "the shell's preferences changed");
    assertEqual((await caches.keys()).sort().join(), cached, "the offline copy changed");
    // Nothing left to delete: not offered, nor for the game's log alone.
    await volya.showSettings();
    assert(!button("Delete saves and settings"), "offered with nothing stored");
    await put(await dir.getDirectoryHandle("logs", { create: true }), "xray_player.log", "line\r\n");
    await volya.showSettings();
    assert(!button("Delete saves and settings"), "offered for the game's log alone");
    await dir.removeEntry("logs", { recursive: true });
  },

  "Delete game files: asks in the page, Escape cancels, a failure is told": async () => {
    // The smoke page has no game imported: the UX audit frame's fake engine has one.
    const frame = Object.assign(document.createElement("iframe"), { width: 1280, height: 800 });
    frame.style.cssText = "position: fixed; left: -5000px; top: 0";
    frame.src = `${base}ux-audit/frame.html#desktop/settings-delete-game-failed`;
    document.body.append(frame);
    try {
      const doc = () => frame.contentDocument;
      const button = (label) => [...(doc()?.querySelectorAll("#game button") ?? [])].find((b) => b.textContent === label);
      await until(() => doc()?.documentElement?.dataset.ready === "true" && button("Delete game files"), "the frame didn't render");
      const note = button("Delete game files").closest(".danger-item").querySelector(".note");
      assertEqual(note.classList.contains("error") && note.textContent, "Couldn't delete the game files.", "the failure");
      button("Delete game files").click();
      const ask = doc().querySelector("#game .confirm");
      assertEqual(ask?.querySelector("strong").textContent, "Delete the game files?", "the question");
      assertEqual(ask.querySelector("span")?.textContent, "The game's saves and settings stay.", "the detail");
      assert(ask.closest(".danger-zone"), "not in the danger zone");
      assertEqual(doc().activeElement?.textContent, "Cancel", "focus on Cancel");
      doc().activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      await until(() => !doc().querySelector("#game .confirm") && button("Delete game files"), "Escape didn't cancel");
      assertEqual(doc().activeElement?.textContent, "Delete game files", "focus back on the button");
    } finally {
      frame.remove();
    }
  },

  "the UX audit page renders every state on every device": async () => {
    const { DEVICES, STATES } = await import(`${base}ux-audit/states.js`);
    const failed = [];
    const logTexts = new Map();
    for (const device of DEVICES) {
      for (const state of STATES) {
        const frame = Object.assign(document.createElement("iframe"), { width: device.width, height: device.height });
        frame.style.cssText = "position: fixed; left: -5000px; top: 0";
        frame.src = `${base}ux-audit/frame.html#${device.id}/${state.id}`;
        document.body.append(frame);
        let ok = false;
        for (let i = 0; i < 100 && !ok; i++) {
          await new Promise((r) => setTimeout(r, 20));
          // The frame's document exists before its parser has added the
          // root element (HTML, creating a document; #597): no root yet is
          // not ready yet.
          const doc = frame.contentDocument;
          // The level's state shows the desktop full screen offer instead of a screen.
          const shown = state.level
            ? doc?.getElementById("fullscreen-offer")?.hidden === false
            : doc?.getElementById("game")?.children.length > 0;
          ok = doc?.documentElement?.dataset.ready === "true" && (shown || state.startError);
        }
        if (!ok) failed.push(`${device.id}/${state.id}`);
        const doc = frame.contentDocument;
        if (doc && ok) {
          if (doc.querySelector(".log-status-pill, .shell-top")) {
            failed.push(`${device.id}/${state.id}: unexpected header log-status-pill`);
          }
          if (state.screen === "settings") {
            const statusLine = doc.querySelector("#game .log-status-line");
            if (state.sendLogs || state.logUpload || state.lastLogSentAt) {
              if (!statusLine || statusLine.hidden || !statusLine.textContent.trim()) {
                failed.push(`${device.id}/${state.id}: log-status-line hidden`);
              } else {
                const overflow = doc.documentElement.scrollWidth - device.width;
                if (overflow > 0) failed.push(`${device.id}/${state.id}: horizontal overflow ${overflow}px`);
                const snapshot = statusLine.closest(".panel")?.innerText.trim() ?? "";
                if (!logTexts.has(state.id)) logTexts.set(state.id, snapshot);
                else if (logTexts.get(state.id) !== snapshot) failed.push(`${device.id}/${state.id}: text differs by device`);
              }
            } else if (!statusLine || !statusLine.hidden) {
              failed.push(`${device.id}/${state.id}: unexpected visible log-status-line`);
            }
          }
        }
        frame.remove();
      }
    }
    assertEqual(failed.join(" "), "", "frames that didn't render");
  },

  "the UX audit board lays out every state and keeps its view": async () => {
    const frame = Object.assign(document.createElement("iframe"), { width: 1600, height: 900 });
    frame.style.cssText = "position: fixed; left: -5000px; top: 0";
    frame.src = `${base}ux-audit/`;
    // The board's defaults, whatever an earlier run left.
    const VIEW = "volya-engine.ux-audit.view";
    localStorage.removeItem(VIEW);
    document.body.append(frame);
    try {
      const { STATES } = await import(`${base}ux-audit/states.js`);
      let doc = null;
      for (let i = 0; i < 100 && !doc?.querySelector(".state"); i++) {
        await new Promise((r) => setTimeout(r, 20));
        doc = frame.contentDocument;
      }
      assertEqual(doc.querySelectorAll(".state").length, STATES.length, "states on the board");
      // Toggling a device re-renders once (no listeners piling up).
      const box = doc.querySelector(".devices input");
      box.click();
      box.click();
      assertEqual(doc.querySelectorAll(".state").length, STATES.length, "states after toggling a device");
      // The view is kept across reloads.
      const zoom = doc.querySelector(".zoom input");
      zoom.value = 55;
      zoom.dispatchEvent(new Event("change"));
      box.click();
      // The view seen saved before the reload, and the reloaded board read,
      // known by its document (#537): a load listener added after reload()
      // may hear the old document's own load, still due while its frames
      // load. A failure says what was saved.
      const view = () => JSON.parse(localStorage.getItem(VIEW) ?? "null");
      await until(() => view()?.zoom === "55" && !view().shown.includes("desktop"), `the view wasn't saved: ${localStorage.getItem(VIEW)}`);
      frame.contentWindow.location.reload();
      await until(() => frame.contentDocument !== doc && frame.contentDocument?.querySelector(".state"), "the board didn't reload", 10000);
      const again = frame.contentDocument;
      const seen = `the view saved: ${localStorage.getItem(VIEW)}`;
      assertEqual(again.querySelector(".zoom input").value, "55", `zoom after reload (${seen})`);
      assert(!again.querySelector(".devices input").checked, `device tick after reload (${seen})`);
    } finally {
      localStorage.removeItem(VIEW);
      frame.remove();
    }
  },

  "two copies can open the game's files at once where read-only handles exist": async () => {
    // As io-worker.js opens them (static/io-worker.js: mode "read-only"), twice.
    const code = `onmessage = async () => {
      const root = await navigator.storage.getDirectory();
      const dir = await root.getDirectoryHandle("volya-engine-test-shared", { create: true });
      const file = await dir.getFileHandle("probe.bin", { create: true });
      const open = () => file.createSyncAccessHandle({ mode: "read-only" });
      const first = await open();
      let second = null, error = null;
      try { second = await open(); } catch (e) { error = e.name + ": " + e.message; }
      first.close(); second?.close();
      await root.removeEntry("volya-engine-test-shared", { recursive: true });
      postMessage({ shared: Boolean(second), error });
    };`;
    const worker = new Worker(URL.createObjectURL(new Blob([code], { type: "text/javascript" })));
    const result = await new Promise((resolve, reject) => {
      worker.onmessage = ({ data }) => resolve(data);
      worker.onerror = (e) => reject(new Error(e.message));
      worker.postMessage(null);
    });
    worker.terminate();
    if (navigator.userAgentData) assert(result.shared, `Chromium refused a second read-only handle: ${result.error}`);
    return result.shared ? "shared" : `exclusive: ${result.error}`;
  },

  "zoom: the viewport forbids scaling, every element pans without zooming, the guard cancels pinches, the page is at scale 1": async () => {
    // Safari ignores the viewport's limits in tabs (documented); the rest is
    // what blocks zoom there (zoom.js). Real gestures: docs/testing.md.
    const index = new DOMParser().parseFromString(await (await fetch(`${base}index.html`)).text(), "text/html");
    const viewport = index.querySelector('meta[name="viewport"]').content;
    assertEqual(viewport, "width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no, viewport-fit=cover", "index.html's viewport");
    assertEqual(document.querySelector('meta[name="viewport"]').content, viewport, "the test page's viewport");
    const touchAction = (el) => getComputedStyle(el).touchAction;
    const root = document.documentElement;
    for (const el of [root, document.body, document.querySelector("main"), document.getElementById("status")]) {
      assertEqual(touchAction(el), "pan-x pan-y", `touch-action of ${el.tagName.toLowerCase()}`);
    }
    // The engine's canvas and document take every touch, lock out document
    // scrolling and overscroll, and cancel single-finger touchmove too while
    // the engine owns input; outside the game, one-finger shell scrolling stays
    // untouched.
    const view = document.getElementById("view");
    assert(view, "the canvas");
    assert(!root.hasAttribute("data-engine-input"), "the engine owns the screen");
    const cancelled = (type, touches) => {
      const event = new Event(type, { bubbles: true, cancelable: true });
      if (touches !== undefined) Object.defineProperty(event, "touches", { value: { length: touches } });
      view.dispatchEvent(event);
      return event.defaultPrevented;
    };
    root.toggleAttribute("data-engine-input", true);
    try {
      for (const el of [root, document.body, view]) {
        assertEqual(touchAction(el), "none", `touch-action of ${el.id || el.tagName.toLowerCase()} while the engine takes input`);
      }
      for (const el of [root, document.body]) {
        const style = getComputedStyle(el);
        const name = el.tagName.toLowerCase();
        assertEqual(style.overflowX, "hidden", `overflow-x of ${name} while the engine takes input`);
        assertEqual(style.overflowY, "hidden", `overflow-y of ${name} while the engine takes input`);
        assertEqual(style.overscrollBehaviorX, "none", `overscroll-behavior-x of ${name} while the engine takes input`);
        assertEqual(style.overscrollBehaviorY, "none", `overscroll-behavior-y of ${name} while the engine takes input`);
      }
      assert(cancelled("touchmove", 1), "a one-finger touchmove not cancelled while the engine takes input");
    } finally {
      root.toggleAttribute("data-engine-input", false);
    }
    assertEqual(getComputedStyle(root).overscrollBehaviorY, "auto", "overscroll-behavior-y outside the game");
    // WebKit's gesture events and two-finger moves are cancelled; one-finger
    // moves (scrolling) are not outside the game.
    for (const type of ["gesturestart", "gesturechange", "gestureend"]) assert(cancelled(type), `${type} not cancelled`);
    assert(cancelled("touchmove", 2), "a two-finger touchmove not cancelled");
    assert(!cancelled("touchmove", 1), "a one-finger touchmove cancelled");
    assertEqual(visualViewport.scale, 1, "visualViewport.scale");
    assert(!root.hasAttribute("data-zoomed"), "marked zoomed at scale 1");
  },

  "diagnostic log: on from the start, Settings offers Send anonymous logs (off by default); off (tests), nothing runs for it per frame": async () => {
    assert(volya.diagnostics.enabled() && (await volya.call("diagnostic_log_status")).on, "off at the start");
    assertEqual(localStorage.getItem("volya-engine.diagnostic-log"), null, "the old setting is kept");
    localStorage.removeItem("volya-engine.send-logs");
    assertEqual(volya.logUpload.sendLogsEnabled(), false, "Send anonymous logs should default to off");
    const panel = await openSettingsLogs();
    assert(!panel.hidden, "the Logs panel is hidden");
    const controls = [...panel.querySelectorAll("button, input")].filter((c) => !c.hidden);
    const toggle = sendLogsToggle(panel);
    assert(toggle && controls.length === 1 && controls[0] === toggle, "the Logs panel's controls");
    assertEqual(toggle.checked, false, "unchecked by default");
    assertEqual(
      panel.querySelector(".note")?.textContent,
      "Sends each session's game and performance logs when a game ends.",
      "the description",
    );
    toggle.click();
    assertEqual([toggle.checked, localStorage.getItem("volya-engine.send-logs"), volya.logUpload.sendLogsEnabled()], [true, "1", true], "toggled on");
    toggle.click();
    assertEqual([toggle.checked, localStorage.getItem("volya-engine.send-logs"), volya.logUpload.sendLogsEnabled()], [false, "0", false], "toggled off");
    localStorage.removeItem("volya-engine.send-logs");
    await volya.diagnostics.setEnabled(false, volya.call);
    try {
      const off = await volya.call("debug_diagnostics_bench", { frames: 20000 });
      assert(!off.on, "on");
      // The size of the kept log doesn't change while off.
      const before = (await volya.call("diagnostic_log_status")).bytes;
      await sleep(300);
      assertEqual((await volya.call("diagnostic_log_status")).bytes, before, "log grew while off");
      return `recording a frame's spans while off: ${off.us_per_frame.toFixed(3)} µs`;
    } finally {
      await volya.diagnostics.setEnabled(true, volya.call);
    }
  },

  "Settings offers Keep screen on while playing (off by default): on, it takes the wake lock while the game runs, again at the next activation once lost, and releases it on leaving the game or turning it off": async () => {
    localStorage.removeItem("volya-engine.keep-awake");
    assertEqual(volya.wakeLock.keepAwakeEnabled(), false, "Keep screen on while playing should default to off");
    // A stand-in lock: Safari's refusal without a gesture, and the browser's
    // release when hidden, are the cases to see. The game's running is
    // stood in for too (main.js tells it from the engine's input capture).
    let grant = true;
    const requests = [];
    const sentinels = [];
    Object.defineProperty(navigator, "wakeLock", {
      configurable: true,
      value: {
        request: async (type) => {
          requests.push(type);
          if (!grant) throw new DOMException("no user activation", "NotAllowedError");
          const sentinel = { released: false, release: async () => void (sentinel.released = true) };
          sentinels.push(sentinel);
          return sentinel;
        },
      },
    });
    try {
      await volya.showSettings();
      const panel = [...document.querySelectorAll("#game .panel")].find((p) => p.querySelector(".label")?.textContent === "Screen");
      assert(panel, "no Screen panel");
      const toggle = panel.querySelector('.switch input[type="checkbox"]');
      assertEqual(panel.querySelector(".switch strong")?.textContent, "Keep screen on while playing", "the option's name");
      assertEqual(panel.querySelector(".note"), null, "a note");
      assertEqual(toggle.checked, false, "unchecked by default");
      volya.wakeLock.setPlaying(true);
      dispatchEvent(new Event("click"));
      assertEqual(requests.length, 0, "asked while off");
      volya.wakeLock.setPlaying(false);

      // On in Settings: kept, but no lock until the game runs.
      toggle.click();
      assertEqual(localStorage.getItem("volya-engine.keep-awake"), "1", "turned on");
      dispatchEvent(new Event("click"));
      await sleep(0);
      assertEqual(requests.length, 0, "asked outside the game");

      volya.wakeLock.setPlaying(true);
      await until(() => volya.wakeLock.wakeLockHeld(), "the lock taken when the game starts");
      assertEqual(requests, ["screen"], "asked once");

      // Lost (the page hidden): refused without a gesture, taken at the next one.
      sentinels[0].released = true;
      grant = false;
      dispatchEvent(new KeyboardEvent("keydown", { key: "a" }));
      await until(() => requests.length === 2, "asked again at a key");
      await sleep(0);
      assert(!volya.wakeLock.wakeLockHeld(), "held though refused");
      grant = true;
      dispatchEvent(new Event("touchend"));
      await until(() => volya.wakeLock.wakeLockHeld(), "the lock taken again at a tap");
      dispatchEvent(new Event("pointerup"));
      await sleep(0);
      assertEqual(requests.length, 3, "asked while held");

      // Leaving the game releases it; nothing asks until it runs again.
      volya.wakeLock.setPlaying(false);
      assertEqual([sentinels[1].released, volya.wakeLock.wakeLockHeld()], [true, false], "left the game");
      dispatchEvent(new Event("click"));
      await sleep(0);
      assertEqual(requests.length, 3, "asked after leaving the game");

      volya.wakeLock.setPlaying(true);
      await until(() => volya.wakeLock.wakeLockHeld(), "the lock taken when the game starts again");
      toggle.click();
      assertEqual([sentinels[2].released, localStorage.getItem("volya-engine.keep-awake"), volya.wakeLock.wakeLockHeld()], [true, "0", false], "turned off");
      dispatchEvent(new Event("click"));
      await sleep(0);
      assertEqual(requests.length, 4, "asked after turned off");
    } finally {
      volya.wakeLock.setPlaying(false);
      delete navigator.wakeLock;
      localStorage.removeItem("volya-engine.keep-awake");
    }
  },

  "diagnostic log: it records; logs builds a DEFLATE .zip with its trace and the game's log": async () => {
    const panel = await openSettingsLogs();
    assert(sendLogsToggle(panel) && !panel.hidden, "no Logs panel");
    const on = await volya.call("debug_diagnostics_bench", { frames: 20000 });
    // A few long frames, and a page event.
    await volya.call("debug_frame_cost", { ms: 70 });
    await sleep(400);
    await volya.call("debug_frame_cost", { ms: 0 });
    volya.diagnostics.event("test marker", { run: "smoke" });
    volya.diagnostics.metric("test.page_ms", 2);
    volya.diagnostics.metric("test.page_ms", 4);
    await volya.call("stop_sounds");
    await volya.call("input_capture", { on: true });
    try {
      document.body.dispatchEvent(new PointerEvent("pointermove", { clientX: 20, clientY: 20, pointerId: 1, pointerType: "mouse", bubbles: true, cancelable: true }));
      document.body.dispatchEvent(new KeyboardEvent("keydown", { code: "ArrowDown", bubbles: true, cancelable: true }));
      document.body.dispatchEvent(new KeyboardEvent("keyup", { code: "ArrowDown", bubbles: true, cancelable: true }));
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    } finally {
      await volya.call("input_capture", { on: false });
    }
    await sleep(1300);
    const { entries, files, trace } = await readLogArchive();
    const perfEntry = entries.get("performance-log.json");
    assertEqual(perfEntry?.method, 8, "performance-log.json should be DEFLATE-compressed");
    assert(perfEntry.compressedSize < perfEntry.bytes.byteLength, "DEFLATE did not shrink performance-log.json");
    assertEqual(files.has("xray_player.log"), (await volya.call("game_log_status")).present, "the game's log in the archive");
    const events = trace.traceEvents;
    const pid = events.findLast((e) => e.name === "session").pid;
    const mine = events.filter((e) => e.pid === pid);
    const find = (ph, name) => mine.filter((e) => e.ph === ph && e.name === name);
    const meta = find("M", "process_name")[0];
    assert(meta?.args.name.startsWith("Volya Engine "), "no process name");
    const session = find("i", "session")[0].args;
    for (const key of ["version", "user_agent", "screen", "dpr", "cores", "navigation", "restored_reload", "display_mode", "gpu_state", "game"]) {
      assert(key in session, `session lacks ${key}`);
    }
    assert(session.version, "no version");
    assert(["navigate", "reload", "back_forward"].includes(session.navigation), `navigation ${session.navigation}`);
    assertEqual([session.display_mode, session.restored_reload], ["browser", false], "display mode, restored reload");
    assert(/^volya,v:\S+$/.test(find("i", "session")[0].cat), "no commit");
    if (session.game === "imported") assert(/^ver\. \S+$/.test(session.game_version) && "game_language" in session, "no game version");
    else assertEqual(session.game, "not imported", "game");
    if (session.gpu_state === "ready") {
      assert(session.gpu_textures, "no texture path");
      assert(session.gpu_renderer, "no WebGL 2 renderer");
    }
    assert(find("i", "test marker")[0]?.tid === 1, "no page event");
    // A period's series: the spans' times, the metrics and counts.
    const series = (key) => mine.filter((e) => e.ph === "C" && key in e.args).length;
    const page = mine.find((e) => e.ph === "C" && "test.page_ms mean" in e.args)?.args;
    assertEqual([page?.["test.page_ms min"], page?.["test.page_ms mean"], page?.["test.page_ms max"]].join(), "2,3,4", "page metric");
    const input = mine.find((e) => e.ph === "C" && "page.input_ms mean" in e.args)?.args;
    assert(
      input &&
        input["page.input_ms min"] >= 0 &&
        input["page.input_ms mean"] >= 0 &&
        input["page.input_ms max"] >= input["page.input_ms mean"] &&
        input["page.input_events"] >= 3,
      `page input metrics: ${JSON.stringify(input)}`,
    );
    for (const key of ["frame mean", "frame max", "frame n", "engine max", "render max", "sound max", "frame.interval_ms max", "frame.late", "MiB"]) {
      assert(series(key) > 0, `no ${key} series`);
    }
    const long = find("X", "frame").filter((e) => e.dur >= 50000);
    assert(long.length > 0, "no long frame");
    assert(
      mine.some((e) => e.ph === "X" && e.name === "engine" && e.ts >= long[0].ts && e.ts < long[0].ts + long[0].dur),
      "a long frame without what ran in it",
    );
    if (volya.audioState() === "running") {
      for (const key of [
        "audio.fill_ms min",
        "audio.underrun_frames",
        "audio.mix_ms max",
        "audio.service_gap_ms max",
        "audio.pending_cmd_ms min",
        "audio.pending_cmd_ms mean",
        "audio.pending_cmd_ms max",
      ]) {
        assert(series(key) > 0, `no ${key} series`);
      }
    }
    assertEqual(trace.otherData.cap_bytes, 1 * 2 ** 20, "cap");
    return `recording a frame's spans while on: ${on.us_per_frame.toFixed(2)} µs; ${events.length} events; audio ${volya.audioState()}`;
  },

  "audio host telemetry: pending_cmd_ms records immediate batches, ongoing file waits, unblocking, and resets": async () => {
    const wasm = await import(`${base}pkg/volya_engine_web.js`);
    await wasm.default();
    const { OUT_READ, OUT_WRITE, createRing } = await import(`${base}audio-ring.js`);
    const memory = createRing();
    const control = new Int32Array(memory, 0, 16);
    const commands = new Uint8Array(memory, 64, 1 << 18);
    let writeAt = 0;
    const pushCmd = (bytes) => {
      commands.set(bytes, writeAt);
      writeAt += bytes.length;
      Atomics.store(control, 4, writeAt);
    };
    const stepSecond = () => {
      Atomics.store(control, OUT_READ, Atomics.load(control, OUT_WRITE));
      wasm.audio_host_service(false);
      return JSON.parse(wasm.audio_host_report());
    };
    const play = (id, file) => [
      1, id, 0, 0, 0, file, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x80, 0x3f, 0, 0, 0, 0, 0,
    ];

    wasm.audio_host_connect(256, 256, memory, false);
    // Immediate command batch (`INIT` at 256 Hz): 0 ms wait, count 1.
    pushCmd([0, 0, 1, 0, 0]);
    wasm.audio_host_service(false);
    const r1 = JSON.parse(wasm.audio_host_report());
    assertEqual(r1.diagnostics.slice(14, 18), [0, 0, 0, 1], "immediate command batch");

    // Command batch waiting for a file over MessagePort: sampled into the 1 s
    // report while still blocked, without clearing `pending_since`.
    pushCmd(play(0, 7));
    wasm.audio_host_service(false);
    await sleep(20);
    const [midMin, midSum, midMax, midCount] = stepSecond().diagnostics.slice(14, 18);
    assert(
      midCount === 1 && midMin >= 10 && midMin === midSum && midMin === midMax,
      `ongoing file wait sample: ${[midMin, midSum, midMax, midCount]}`,
    );

    // File arrives: unblocks and records the full wait since `pending_since`, then clears it.
    await sleep(20);
    wasm.audio_host_file(7, new Uint8Array(0));
    const [doneMin, doneSum, doneMax, doneCount] = stepSecond().diagnostics.slice(14, 18);
    assert(
      doneCount === 1 && doneMin >= midMin && doneMin === doneSum && doneMin === doneMax,
      `unblocked file wait: ${[doneMin, doneSum, doneMax, doneCount]} vs ${midMin}`,
    );
    assertEqual(stepSecond().diagnostics.slice(14, 18), [0, 0, 0, 0], "idle second after unblock");

    // Reconnecting clears `pending_since`.
    pushCmd(play(1, 8));
    wasm.audio_host_service(false);
    await sleep(10);
    wasm.audio_host_connect(256, 256, createRing(), false);
    wasm.audio_host_service(false);
    assertEqual(JSON.parse(wasm.audio_host_report()).diagnostics.slice(14, 18), [0, 0, 0, 0], "cleared on connect");
    return `ongoing sample ${midMin.toFixed(1)} ms, unblocked at ${doneMin.toFixed(1)} ms`;
  },

  "diagnostic log: the session records the imported game's version and installer": async () => {
    const status = await volya.call("game_status");
    if (status.imported || status.written > 0) skip("a real import is present");
    const dir = await (await navigator.storage.getDirectory()).getDirectoryHandle("volya-engine", { create: true });
    const write = async (manifest) => {
      const writable = await (await dir.getFileHandle("import.json", { create: true })).createWritable();
      await writable.write(JSON.stringify(manifest));
      await writable.close();
    };
    /** The session event as a new session would make it now. */
    const session = async () => {
      await volya.call("debug_session_event");
      const { text } = await volya.call("diagnostic_log");
      return JSON.parse(text).traceEvents.findLast((e) => e.name === "session").args;
    };
    const installer = { exe: "setup_test.exe", bin: "setup_test-1.bin", app_name: "Test Game", app_version: "2.0 test" };
    try {
      await write({ language: "ru-RU", complete: true, files: [], installer });
      let s = await session();
      assert(s.version, "no Volya Engine version");
      assertEqual(
        [s.game, s.game_version, s.game_language, "installer_exe" in s, "installer_bin" in s, s.installer_name, s.installer_version].join("|"),
        "imported|ver. 1.0006|ru-RU|false|false|Test Game|2.0 test",
        "imported game",
      );
      await write({ language: "", complete: false, files: [], installer });
      s = await session();
      assertEqual([s.game, s.game_version, s.game_language].join("|"), "partly imported|ver. 1.0006|", "partial import");
      // Recorded before the installer was.
      await write({ language: "en-US", complete: true, files: [] });
      s = await session();
      assertEqual([s.game, s.game_version, "installer_name" in s].join("|"), "imported|ver. 1.0006|false", "older record");
      await dir.removeEntry("import.json");
      s = await session();
      assertEqual([s.game, "game_version" in s].join("|"), "not imported|false", "no game");
    } finally {
      await dir.removeEntry("import.json").catch(() => {});
    }
  },

  "diagnostic log: the 1 MiB cap holds, the oldest go first, and session headers survive wrapping": async () => {
    volya.diagnostics.event("settings", { vid_mode: "1280x720" });
    volya.diagnostics.event("video mode", { width: 1280, height: 720, canvas_width: 1280, canvas_height: 720 });
    const { bytes } = await volya.call("debug_diagnostics_fill", { events: 15000 });
    assert(bytes <= 1 * 2 ** 20 && bytes > 0.75 * 2 ** 20, `log of ${bytes} bytes`);
    const { trace } = await readLogArchive();
    const fill = trace.traceEvents.filter((e) => e.name?.startsWith("fill "));
    const first = Number(fill[0].name.slice(5));
    assert(first > 0, "the oldest weren't dropped");
    assertEqual(fill.at(-1).name, "fill 0014999", "the newest");
    assertEqual(fill.length, 15000 - first, "a gap");
    assertEqual(trace.traceEvents.filter((e) => e.ph === "M" && e.name === "process_name").length, 1, "process_name preserved once");
    assertEqual(trace.traceEvents.filter((e) => e.name === "session").length, 1, "session preserved once");
    assertEqual(trace.traceEvents.find((e) => e.name === "settings")?.args.vid_mode, "1280x720", "settings preserved across wrap");
    assertEqual(trace.traceEvents.find((e) => e.name === "video mode")?.args.width, 1280, "video mode preserved across wrap");
    return `kept ${bytes} bytes: fill ${first} on`;
  },

  "diagnostic log: it survives a reload, in a new session": async () => {
    // A copy of the app, logging from its start (this page's log off
    // meanwhile, so the copy's is stored).
    await pauseLog();
    const frame = Object.assign(document.createElement("iframe"), { width: 400, height: 800 });
    frame.style.cssText = "position: fixed; left: -5000px; top: 0";
    frame.src = base;
    document.body.append(frame);
    try {
      /** The copy's log status once on (not session `not`), and its call. */
      const started = async (not) => {
        let found = null;
        await until(
          async () => {
            const call = frame.contentWindow.volya?.call;
            // Calls fail until its engine has started.
            const status = await call?.("diagnostic_log_status").catch(() => null);
            if (status?.on && status.session && status.session.pid !== not) found = { call, status };
            return found;
          },
          "the copy's log isn't on",
          20000,
        );
        return found;
      };
      let { call, status: on } = await started();
      frame.contentWindow.volya.diagnostics.event("test kept", { run: "smoke" });
      // Stored now (a read stores the period so far).
      await call("diagnostic_log");
      const first = on.session.pid;
      await sleep(1100);
      frame.contentWindow.location.reload();
      ({ call, status: on } = await started(first));
      const read = async () => JSON.parse((await call("diagnostic_log")).text);
      // On once its store is open (#428): read at once, from storage.
      let trace = await read();
      assert(trace.otherData.stored, "the reloaded app's log isn't stored");
      assert(trace.traceEvents.some((e) => e.name === "test kept"), "the log didn't survive the reload");
      // Its own session, after the earlier one's events: its event comes
      // once its graphics are set up.
      const mine = () => trace.traceEvents.findLast((e) => e.name === "session" && e.pid === on.session.pid);
      await until(async () => mine() ?? ((trace = await read()), mine()), "no session event of its own", 20000);
      const before = trace.traceEvents.find((e) => e.name === "test kept");
      assert(on.session.pid !== before.pid && mine().ts > before.ts, `sessions ${on.session.pid} ${before.pid}`);
    } finally {
      frame.remove();
      await resumeLog();
    }
  },

  "the game's log: in the .zip byte for byte, tail-capped past 256 KiB; Logs panel stays visible without logs": async () => {
    const root = await (await navigator.storage.getDirectory()).getDirectoryHandle("volya-engine", { create: true });
    await root.removeEntry("logs", { recursive: true }).catch(() => {});
    await pauseLog();
    try {
      const emptyPanel = await openSettingsLogs();
      assert(!emptyPanel.hidden && sendLogsToggle(emptyPanel), "Logs panel must stay visible before any logs exist");
      const emptyLogs = await volya.call("logs").then(() => "ok", (e) => e.message);
      assertEqual(emptyLogs, "no logs here", "logs op with no logs");
      const text = "line\r\n \r\nя?\r\n";
      await putGameLog(text);
      const { files, trace } = await readLogArchive();
      assertEqual([[...files.keys()].join(), trace], ["xray_player.log", null], "the archive's files");
      assertEqual(new TextDecoder().decode(files.get("xray_player.log")), text, "the game's log, byte for byte");

      // A game log exceeding 256 KiB is tail-capped cleanly at a line boundary.
      const lines = Array.from({ length: 12000 }, (_, i) => `* line ${String(i).padStart(6, "0")} padding-bytes\r\n`).join("");
      assert(lines.length > 300 * 1024, "oversized fixture");
      await putGameLog(lines);
      const { files: cappedFiles } = await readLogArchive();
      const cappedBytes = cappedFiles.get("xray_player.log");
      assert(cappedBytes.byteLength <= 256 * 1024 && cappedBytes.byteLength > 240 * 1024, `capped size ${cappedBytes.byteLength}`);
      const cappedText = new TextDecoder().decode(cappedBytes);
      assert(cappedText.startsWith("* line ") && cappedText.endsWith("* line 011999 padding-bytes\r\n"), "line-aligned tail");
    } finally {
      await root.removeEntry("logs", { recursive: true }).catch(() => {});
      await volya.diagnostics.setEnabled(true, volya.call);
    }
  },

  "automatic E2EE log upload: sends < 63 KiB EncryptedLogEnvelope keepalive POST unconditionally, keeps chunk 0 + aligned tail chunks across multi-MiB wrap, queues offline (capped to 3), and recovers crashes": async () => {
    const recipient = await crypto.subtle.generateKey({ name: "ECDH", namedCurve: "P-256" }, true, ["deriveBits"]);
    const recipientPubRaw = new Uint8Array(await crypto.subtle.exportKey("raw", recipient.publicKey));
    const recipientPubHex = Array.from(recipientPubRaw, (b) => b.toString(16).padStart(2, "0")).join("");

    const toBase64 = (bytes) => {
      let binary = "";
      for (let i = 0; i < bytes.length; i++) binary += String.fromCharCode(bytes[i]);
      return btoa(binary);
    };
    const fromBase64 = (b64) => {
      const text = atob(b64);
      const out = new Uint8Array(text.length);
      for (let i = 0; i < text.length; i++) out[i] = text.charCodeAt(i);
      return out;
    };

    async function openEnvelope(envelope) {
      assert(
        !(envelope[0] === 0x56 && envelope[1] === 0x4c && envelope[2] === 0x4f && envelope[3] === 0x47),
        "EncryptedLogEnvelope carries zero VLOG magic bytes",
      );
      const decoded = await volya.call("debug_decode_log_envelope", { envelope_base64: toBase64(envelope) });
      const ephemeralPubRaw = fromBase64(decoded.ephemeral_pub_base64);
      const iv = fromBase64(decoded.iv_base64);
      const ciphertextAndTag = fromBase64(decoded.ciphertext_base64);
      assertEqual(ephemeralPubRaw.byteLength, 65, "65-byte SEC1 ephemeral key");
      assertEqual(ephemeralPubRaw[0], 0x04, "uncompressed SEC1 point");
      assertEqual(iv.byteLength, 12, "12-byte AES-GCM IV");
      assert(ciphertextAndTag.byteLength >= 16, "ciphertext carries 16-byte GCM tag");
      const ephemeralPub = await crypto.subtle.importKey("raw", ephemeralPubRaw, { name: "ECDH", namedCurve: "P-256" }, false, []);
      const sharedBits = await crypto.subtle.deriveBits({ name: "ECDH", public: ephemeralPub }, recipient.privateKey, 256);
      const salt = new Uint8Array(130);
      salt.set(ephemeralPubRaw, 0);
      salt.set(recipientPubRaw, 65);
      const hkdfKey = await crypto.subtle.importKey("raw", sharedBits, "HKDF", false, ["deriveKey"]);
      const aesKey = await crypto.subtle.deriveKey(
        { name: "HKDF", hash: "SHA-256", salt, info: new TextEncoder().encode("volya-engine-log-v1") },
        hkdfKey,
        { name: "AES-GCM", length: 256 },
        false,
        ["decrypt"],
      );
      const plain = await crypto.subtle.decrypt(
        { name: "AES-GCM", iv, additionalData: ephemeralPubRaw },
        aesKey,
        ciphertextAndTag,
      );
      return new Uint8Array(plain);
    }

    async function openEnvelopeEntries(envelope) {
      const bundleBytes = await openEnvelope(envelope);
      const inflated = new Uint8Array(
        await new Response(new Blob([bundleBytes]).stream().pipeThrough(new DecompressionStream("deflate-raw"))).arrayBuffer(),
      );
      assert(inflated.byteLength > 0, "deflate-raw stream non-empty");
      const { zip } = await volya.call("debug_decode_log_bundle", { bundle_base64: toBase64(bundleBytes) });
      return unzipEntries(zip);
    }

    const root = await (await navigator.storage.getDirectory()).getDirectoryHandle("volya-engine", { create: true });
    const hasPendingDir = async () => {
      try {
        await root.getDirectoryHandle("pending-logs", { create: false });
        return true;
      } catch {
        return false;
      }
    };
    const pendingCount = async () => {
      try {
        const dir = await root.getDirectoryHandle("pending-logs", { create: false });
        let n = 0;
        for await (const [name, h] of dir.entries()) if (h.kind === "file" && name.endsWith(".vlog")) n++;
        return n;
      } catch {
        return 0;
      }
    };

    const originalFetch = globalThis.fetch;
    const uploadEndpoint = "https://volya-engine.test/v1/logs";
    let failNetwork = false;
    const uploaded = [];
    const seenKeepalive = [];
    globalThis.volyaLogUploadUrl = uploadEndpoint;
    globalThis.volyaLogPublicKey = recipientPubHex;
    globalThis.fetch = async (input, init) => {
      const url = typeof input === "string" ? input : input.url;
      if (url === uploadEndpoint) {
        if (failNetwork) throw new TypeError("Failed to fetch");
        assertEqual(init?.method, "POST", "upload method");
        assertEqual(init?.mode, "cors", "upload mode");
        assertEqual(init?.credentials, "omit", "upload credentials");
        assertEqual(init?.headers, undefined, "CORS-simple upload omits custom headers");
        const body = init.body instanceof Uint8Array ? init.body.slice() : new Uint8Array(init.body);
        assert(body.byteLength < 63 * 1024, `sealed EncryptedLogEnvelope ${body.byteLength} B >= 63 KiB`);
        assertEqual(init?.keepalive, true, "every upload uses keepalive: true unconditionally");
        uploaded.push(body);
        seenKeepalive.push(init?.keepalive);
        return new Response(JSON.stringify({ ok: true, key: `logs:${Date.now()}:deadbeef` }), { status: 201 });
      }
      return originalFetch(input, init);
    };

    try {
      await volya.logUpload.clearPendingLogs();
      const panel = await openSettingsLogs();
      const toggle = sendLogsToggle(panel);
      if (!toggle.checked) toggle.click();
      assert(volya.logUpload.sendLogsEnabled(), "Send anonymous logs enabled");

      // 1. Online <= 63 KiB upload: posts immediately with keepalive: true without creating OPFS pending-logs/.
      const directStatus = await volya.call("debug_begin_game_session");
      const directPid = directStatus.session.pid;
      assertEqual(JSON.parse(localStorage.getItem("volya-engine.active-game-session") ?? "null")?.pid, directPid, "active session marker recorded");
      volya.diagnostics.event("direct keepalive", { seq: 0, mixed: 12.5 });
      await volya.call("status");
      await putGameLog("* direct keepalive\r\n");
      volya.diagnostics.end("quit", "left the game");
      await until(
        async () =>
          uploaded.length === 1 &&
          localStorage.getItem("volya-engine.active-game-session") === null &&
          !(await volya.call("game_log_status")).present &&
          (await volya.call("diagnostic_log_status")).bytes === 0 &&
          volya.logUpload.uploadStatus().state === "sent",
        "direct keepalive upload did not complete",
      );
      assertEqual(seenKeepalive[0], true, "direct <= 63 KiB upload uses keepalive: true");
      assertEqual(await hasPendingDir(), false, "happy-path keepalive upload never touches OPFS pending-logs/");
      const directEntries = await openEnvelopeEntries(uploaded[0]);
      assertEqual(new TextDecoder().decode(directEntries.get("xray_player.log").bytes), "* direct keepalive\r\n", "direct game log");
      const directTrace = JSON.parse(new TextDecoder().decode(directEntries.get("performance-log.json").bytes));
      checkTraceFormat(directTrace);
      assert(directTrace.traceEvents.every((e) => e.pid === directPid) && directTrace.traceEvents.some((e) => e.name === "direct keepalive"), "direct trace");
      const directAudio = directTrace.traceEvents.filter((e) => e.ph === "i" && e.name === "AudioContext state");
      assertEqual(directAudio.length, 1, "gameplay session trace records AudioContext state once on session start");
      assert(
        typeof directAudio[0].args.state === "string" &&
          directAudio[0].args.sample_rate > 0 &&
          typeof directAudio[0].args.base_latency_ms === "number" &&
          Number.isFinite(directAudio[0].args.base_latency_ms),
        `gameplay session AudioContext state: ${JSON.stringify(directAudio[0])}`,
      );

      // 2. Offline <= 63 KiB sessions: fall back to OPFS pending-logs/, clear raw logs once persisted, cap to latest 3.
      failNetwork = true;
      const sessionPids = [];
      for (let i = 0; i < 4; i++) {
        const status = await volya.call("debug_begin_game_session");
        const pid = status.session.pid;
        assert(sessionPids.length === 0 || pid > sessionPids.at(-1), `strictly increasing gameplay pid (${pid})`);
        sessionPids.push(pid);
        assertEqual(JSON.parse(localStorage.getItem("volya-engine.active-game-session") ?? "null")?.pid, pid, "active gameplay session recorded");
        volya.diagnostics.event(`offline session ${i}`, { seq: i });
        await putGameLog(`* session ${i}\r\n`);
        volya.diagnostics.end("quit", "left the game");
        const expectedQueued = Math.min(i + 1, 3);
        await until(
          async () =>
            localStorage.getItem("volya-engine.active-game-session") === null &&
            (await pendingCount()) === expectedQueued &&
            volya.logUpload.uploadStatus().state === "waiting" &&
            !(await volya.call("game_log_status")).present &&
            (await volya.call("diagnostic_log_status")).bytes === 0,
          `session ${i} not queued in OPFS after failed fetch`,
        );
        assertEqual(await storedGameLog(), null, `session ${i} raw xray_player.log cleared`);
        assertEqual(
          JSON.parse((await volya.call("diagnostic_log", { stored_only: true })).text).traceEvents.length,
          0,
          `session ${i} raw diagnostic-log segments cleared`,
        );
        // A second end or duplicate queue attempt for the same gameplay session pid is ignored.
        assertEqual(await volya.logUpload.queueSessionLog(pid, { call: volya.call }), false, "duplicate session pid skipped");
      }
      assertEqual(await pendingCount(), 3, "pending-logs capped to latest 3 envelopes");
      assertEqual(uploaded.length, 1, "nothing uploaded while offline");

      // visibilitychange no longer triggers upload retries (keepalive handles normal exit; online + startup handle offline queue).
      failNetwork = false;
      document.dispatchEvent(new Event("visibilitychange"));
      await sleep(50);
      assertEqual([uploaded.length, await pendingCount()], [1, 3], "visibilitychange does not retry pending-logs");

      // Reconnect: online event flushes the 3 retained envelopes and deletes them from OPFS.
      dispatchEvent(new Event("online"));
      await until(async () => uploaded.length === 4 && (await pendingCount()) === 0, "pending-logs did not flush on reconnect", 10000);
      assertEqual((await volya.call("game_log_status")).present, false, "game_log_status empty after upload");
      assertEqual((await volya.call("diagnostic_log_status")).bytes, 0, "diagnostic_log_status empty after upload");

      for (let idx = 0; idx < 3; idx++) {
        assertEqual(seenKeepalive[idx + 1], true, `session ${idx + 1} sent with keepalive`);
        const entries = await openEnvelopeEntries(uploaded[idx + 1]);
        const logText = new TextDecoder().decode(entries.get("xray_player.log").bytes);
        assertEqual(logText, `* session ${idx + 1}\r\n`, `session ${idx + 1} game log`);
        const trace = JSON.parse(new TextDecoder().decode(entries.get("performance-log.json").bytes));
        checkTraceFormat(trace);
        assert(trace.traceEvents.every((e) => e.pid === sessionPids[idx + 1]), `session ${idx + 1} isolated pid`);
        assert(!trace.traceEvents.some((e) => e.name === `offline session ${idx}`), `session ${idx + 1} did not merge prior session`);
        assert(trace.traceEvents.some((e) => e.name === `offline session ${idx + 1}`), `session ${idx + 1} marker`);
        assertEqual(trace.traceEvents.at(-1)?.name, "engine.end", `session ${idx + 1} ends with engine.end`);
      }

      // 3. Mid-gameplay crash recovery: ACTIVE_SESSION_KEY stays set until upload or writePendingEnvelope succeeds.
      const crashedStatus = await volya.call("debug_begin_game_session");
      const crashedPid = crashedStatus.session.pid;
      assertEqual(JSON.parse(localStorage.getItem("volya-engine.active-game-session") ?? "null")?.pid, crashedPid, "active session marker written");
      volya.diagnostics.event("crashed level", { level: "l01_escape" });
      await putGameLog("* crashed game log\r\n");

      // A stale clear_session_logs for an older pid never wipes a newer game session's raw logs.
      assertEqual((await volya.call("clear_session_logs", { pid: sessionPids[0] })).cleared, false, "stale clear_session_logs skipped");
      assert((await volya.call("game_log_status")).present && (await volya.call("diagnostic_log_status")).bytes > 0, "newer game logs preserved");

      // Interrupted during call("log_bundle"): ACTIVE_SESSION_KEY stays intact.
      let sawMarkerDuringRead = false;
      const interruptedRead = await volya.logUpload.recoverAndFlush({
        call: async (op) => {
          assertEqual(op, "log_bundle", "recovery calls log_bundle first");
          sawMarkerDuringRead = JSON.parse(localStorage.getItem("volya-engine.active-game-session") ?? "null")?.pid === crashedPid;
          throw new Error("interrupted before upload");
        },
      });
      assert(!interruptedRead && sawMarkerDuringRead, "marker kept while log_bundle op is in flight");
      assertEqual(JSON.parse(localStorage.getItem("volya-engine.active-game-session") ?? "null")?.pid, crashedPid, "marker survives interrupted log_bundle op");
      assertEqual(await pendingCount(), 0, "nothing written to pending-logs on interrupted log_bundle op");

      // Interrupted during sealLogEnvelope: ACTIVE_SESSION_KEY and raw logs stay intact.
      globalThis.volyaLogPublicKey = "00";
      assertEqual(await volya.logUpload.recoverAndFlush({ call: volya.call }), false, "interrupted sealLogEnvelope returns false");
      assertEqual(JSON.parse(localStorage.getItem("volya-engine.active-game-session") ?? "null")?.pid, crashedPid, "marker survives interrupted seal");
      assert((await volya.call("game_log_status")).present && (await volya.call("diagnostic_log_status")).bytes > 0, "raw logs survive interrupted seal");

      // Recovery succeeds once upload completes, clearing the marker and raw logs without leaving OPFS files.
      globalThis.volyaLogPublicKey = recipientPubHex;
      assertEqual(await volya.logUpload.recoverAndFlush({ call: volya.call }), true, "recovered session sealed and uploaded");
      assertEqual(localStorage.getItem("volya-engine.active-game-session"), null, "active session marker cleared after upload");
      assertEqual((await volya.call("game_log_status")).present, false, "recovered raw game log cleared");
      assertEqual((await volya.call("diagnostic_log_status")).bytes, 0, "recovered raw diagnostic log cleared");
      assertEqual(await pendingCount(), 0, "no pending-logs left after recovered upload");
      assertEqual(uploaded.length, 5, "recovered session uploaded");
      const recoveredEntries = await openEnvelopeEntries(uploaded[4]);
      assertEqual(new TextDecoder().decode(recoveredEntries.get("xray_player.log").bytes), "* crashed game log\r\n", "recovered game log");
      const recoveredTrace = JSON.parse(new TextDecoder().decode(recoveredEntries.get("performance-log.json").bytes));
      assert(recoveredTrace.traceEvents.every((e) => e.pid === crashedPid), "recovered trace isolated to crashed pid");
      assert(recoveredTrace.traceEvents.some((e) => e.name === "crashed level"), "recovered diagnostic event");

      // 4. Multi-MiB gameplay session wrap (> 3 MiB raw trace + game log): stays < 63 KiB keepalive,
      // never evicts chunk[0] (session metadata + initial settings/video mode + startup log), and
      // evicts middle chunks atomically so both logs cover the exact same [t_0, t_1] U [t_k, t_end] periods.
      const wrappedStatus = await volya.call("debug_begin_game_session");
      const wrappedPid = wrappedStatus.session.pid;
      volya.diagnostics.event("settings", { vid_mode: "2560x1440", _preset: "High" });
      volya.diagnostics.event("video mode", { width: 2560, height: 1440, canvas_width: 2560, canvas_height: 1440 });
      const fillStats = await volya.call("debug_session_fill", { periods: 320, events_per_period: 45 });
      assert(fillStats.raw_trace_approx + fillStats.raw_log_bytes > 2.5 * 1024 * 1024, "multi-MiB session fixture");
      volya.diagnostics.end("quit", "left the game");
      await until(
        async () => uploaded.length === 6 && localStorage.getItem("volya-engine.active-game-session") === null,
        "multi-MiB session did not upload directly via keepalive",
        10000,
      );
      assertEqual(seenKeepalive[5], true, "multi-MiB session uploaded with keepalive: true");
      assertEqual(await pendingCount(), 0, "multi-MiB session did not fall back to pending-logs");
      const wrappedBundle = await openEnvelope(uploaded[5]);
      assert(wrappedBundle.byteLength <= 62 * 1024, `bundle ${wrappedBundle.byteLength} B > 62 KiB`);
      const wrappedEntries = await openEnvelopeEntries(uploaded[5]);
      const wrappedLog = new TextDecoder().decode(wrappedEntries.get("xray_player.log").bytes);
      const wrappedTrace = JSON.parse(new TextDecoder().decode(wrappedEntries.get("performance-log.json").bytes));
      checkTraceFormat(wrappedTrace);
      const wrappedEvs = wrappedTrace.traceEvents;
      assert(wrappedEvs.every((e) => e.pid === wrappedPid), "wrapped trace isolated to pid");
      assertEqual(wrappedEvs[0]?.name, "process_name", "chunk[0] process_name preserved");
      assert(wrappedEvs.some((e) => e.name === "session" && e.args.version), "chunk[0] session device/version preserved");
      assertEqual(wrappedEvs.find((e) => e.name === "settings")?.args.vid_mode, "2560x1440", "chunk[0] settings preserved");
      assertEqual(wrappedEvs.find((e) => e.name === "video mode")?.args.width, 2560, "chunk[0] video mode preserved");
      assert(
        wrappedEvs.some((e) => e.name === "AudioContext state" && e.args.sample_rate > 0),
        "chunk[0] AudioContext state preserved",
      );
      assertEqual(wrappedEvs.at(-1)?.name, "engine.end", "wrapped trace ends with engine.end");
      assert(wrappedLog.startsWith("* Detected CPU: WebAssembly\r\nInitializing File System...\r\n* period=0000 step=00 "), "chunk[0] game log preserved");

      const dedupNums = (arr) => arr.filter((v, idx) => idx === 0 || v !== arr[idx - 1]);
      const tracePeriods = dedupNums(
        wrappedEvs.filter((e) => e.name?.startsWith("sfill_")).map((e) => e.args.period),
      );
      const logPeriods = dedupNums(
        wrappedLog
          .split("\r\n")
          .filter((l) => l.startsWith("* period="))
          .map((l) => Number(l.slice(9, 13))),
      );
      assertEqual(tracePeriods[0], 0, "chunk[0] starts at period 0");
      assertEqual(tracePeriods.at(-1), 319, "tail ends at period 319");
      assert(tracePeriods.length < 260, `expected middle chunks evicted, kept ${tracePeriods.length} of 320 periods`);
      assertEqual(logPeriods.join(","), tracePeriods.join(","), "both logs cover identical surviving chunks");

      // 5. `clear_log` mid-session clears earlier chunks' xray_player.log while keeping chunk[0] + tail traceEvents.
      await volya.call("debug_begin_game_session");
      await volya.call("debug_session_fill", { periods: 220, events_per_period: 45, clear_at_period: 215 });
      volya.diagnostics.end("quit", "left the game");
      await until(() => uploaded.length === 7, "cleared-log session did not upload", 10000);
      const clearedEntries = await openEnvelopeEntries(uploaded[6]);
      const clearedLog = new TextDecoder().decode(clearedEntries.get("xray_player.log").bytes);
      const clearedTrace = JSON.parse(new TextDecoder().decode(clearedEntries.get("performance-log.json").bytes));
      assert(clearedLog.startsWith("* Log file has been cleaned successfully!\r\n* period=0215 step=00 "), "clear_log discards earlier game log lines");
      assert(!clearedLog.includes("* period=0000 ") && clearedLog.includes("* period=0219 "), "only post-clear game log lines kept");
      assert(clearedTrace.traceEvents.some((e) => e.name === "session") && clearedTrace.traceEvents.some((e) => e.args?.period === 0), "chunk[0] trace survives clear_log");

      // An empty marker with no matching logs clears cleanly instead of looping.
      localStorage.setItem("volya-engine.active-game-session", JSON.stringify({ pid: wrappedPid + 99999 }));
      assertEqual(await volya.logUpload.recoverAndFlush({ call: volya.call }), false, "empty marker returns false");
      assertEqual(localStorage.getItem("volya-engine.active-game-session"), null, "empty marker cleared");

      return `7 session bundles decrypted (${uploaded.map((b) => `${b.byteLength} B`).join(", ")}; wrapped kept ${tracePeriods.length}/320 periods)`;
    } finally {
      globalThis.fetch = originalFetch;
      delete globalThis.volyaLogUploadUrl;
      delete globalThis.volyaLogPublicKey;
      localStorage.removeItem("volya-engine.send-logs");
      localStorage.removeItem("volya-engine.active-game-session");
      await volya.logUpload.clearPendingLogs();
      await root.removeEntry("logs", { recursive: true }).catch(() => {});
    }
  },

  "log upload keepalive quota: multiple ~50 KiB sessions upload back-to-back over real fetch and flush in one pass (#1315)": async () => {
    const root = await (await navigator.storage.getDirectory()).getDirectoryHandle("volya-engine", { create: true });
    const pendingCount = async () => {
      try {
        const dir = await root.getDirectoryHandle("pending-logs", { create: false });
        let n = 0;
        for await (const [name, h] of dir.entries()) if (h.kind === "file" && name.endsWith(".vlog")) n++;
        return n;
      } catch {
        return 0;
      }
    };
    const uploadEndpoint = `${location.origin}${base}__test/logs`;
    const offline = async (on) => {
      const r = await fetch(`${base}__test/offline/${on ? "on" : "off"}`, { method: "POST" });
      await r.arrayBuffer();
    };
    const receivedSizes = async () => (await fetch(uploadEndpoint)).json();

    globalThis.volyaLogUploadUrl = uploadEndpoint;
    try {
      await (await fetch(uploadEndpoint, { method: "DELETE" })).arrayBuffer();
      await offline(false);
      await volya.logUpload.clearPendingLogs();
      volya.logUpload.setSendLogsEnabled(true);

      // 1. Three sequential ~50 KiB keepalive: true uploads over real network fetch (> 140 KiB > 64 KiB cap).
      for (let i = 0; i < 3; i++) {
        await volya.call("debug_begin_game_session");
        await volya.call("debug_session_fill", { periods: 115, events_per_period: 45 });
        volya.diagnostics.end("quit", "left the game");
        await until(
          async () =>
            localStorage.getItem("volya-engine.active-game-session") === null &&
            (volya.logUpload.uploadStatus().state === "sent" || volya.logUpload.uploadStatus().state === "waiting"),
          `session ${i} did not settle`,
          10000,
        );
        assertEqual(
          [volya.logUpload.uploadStatus().state, await pendingCount()],
          ["sent", 0],
          `session ${i} exceeded keepalive quota and fell back to pending-logs`,
        );
      }
      const directSizes = await receivedSizes();
      assertEqual(directSizes.length, 3, `expected 3 direct uploads, got ${directSizes.join(", ")}`);
      for (const size of directSizes) {
        assert(size >= 45 * 1024 && size < 63 * 1024, `expected ~50 KiB envelope, got ${size} B`);
      }
      assert(directSizes[0] + directSizes[1] > 65536, `two envelopes (${directSizes[0] + directSizes[1]} B) must exceed 64 KiB`);

      // 2. Two offline ~50 KiB pending envelopes (> 90 KiB > 64 KiB cap) flush in a single flushPendingLogs() pass.
      await offline(true);
      for (let i = 0; i < 2; i++) {
        await volya.call("debug_begin_game_session");
        await volya.call("debug_session_fill", { periods: 115, events_per_period: 45 });
        volya.diagnostics.end("quit", "left the game");
        await until(
          async () => localStorage.getItem("volya-engine.active-game-session") === null && (await pendingCount()) === i + 1,
          `offline session ${i} not staged in pending-logs`,
          10000,
        );
      }
      assertEqual(volya.logUpload.uploadStatus().state, "waiting", "waiting while 2 ~50 KiB logs are queued");
      await offline(false);

      const flushed = await volya.logUpload.flushPendingLogs();
      assertEqual(flushed, { sent: 2, remaining: 0 }, "flushPendingLogs must upload both ~50 KiB envelopes in one pass");
      assertEqual(await pendingCount(), 0, "no pending-logs left after single flush pass");
      const allSizes = await receivedSizes();
      assertEqual(allSizes.length, 5, `expected 5 total uploads, got ${allSizes.join(", ")}`);
      for (const size of allSizes.slice(3)) {
        assert(size >= 45 * 1024 && size < 63 * 1024, `expected ~50 KiB flushed envelope, got ${size} B`);
      }
      assert(allSizes[3] + allSizes[4] > 65536, `flushed pair (${allSizes[3] + allSizes[4]} B) must exceed 64 KiB`);
      return `5 keepalive POSTs (${allSizes.map((n) => `${n} B`).join(", ")})`;
    } finally {
      await offline(false).catch(() => {});
      await (await fetch(uploadEndpoint, { method: "DELETE" })).arrayBuffer().catch(() => {});
      delete globalThis.volyaLogUploadUrl;
      localStorage.removeItem("volya-engine.send-logs");
      localStorage.removeItem("volya-engine.active-game-session");
      await volya.logUpload.clearPendingLogs();
      await root.removeEntry("logs", { recursive: true }).catch(() => {});
    }
  },

  "log upload status: shown only in Settings, tracks last-sent timestamp, and resets on Delete saves and settings": async () => {
    const recipient = await crypto.subtle.generateKey({ name: "ECDH", namedCurve: "P-256" }, true, ["deriveBits"]);
    const recipientPubRaw = new Uint8Array(await crypto.subtle.exportKey("raw", recipient.publicKey));
    const recipientPubHex = Array.from(recipientPubRaw, (b) => b.toString(16).padStart(2, "0")).join("");
    const root = await (await navigator.storage.getDirectory()).getDirectoryHandle("volya-engine", { create: true });

    const pill = () => document.querySelector(".log-status-pill, .shell-top");
    const statusLine = () => document.querySelector("#game .log-status-line");

    const originalFetch = globalThis.fetch;
    const uploadEndpoint = "https://volya-engine.test/v1/logs-indicator";
    let mode = "hold";
    let heldSettle = null;
    globalThis.volyaLogUploadUrl = uploadEndpoint;
    globalThis.volyaLogPublicKey = recipientPubHex;
    globalThis.fetch = async (input, init) => {
      const url = typeof input === "string" ? input : input.url;
      if (url === uploadEndpoint) {
        if (mode === "hold") {
          return await new Promise((resolve, reject) => {
            heldSettle = { resolve, reject };
          });
        }
        if (mode === "fail") throw new TypeError("Failed to fetch");
        return new Response(JSON.stringify({ ok: true }), { status: 201 });
      }
      return originalFetch(input, init);
    };

    try {
      await volya.logUpload.clearPendingLogs();
      localStorage.removeItem("volya-engine.send-logs");
      assertEqual(volya.logUpload.uploadStatus(), { state: "idle", count: 0, lastSentAt: null }, "idle at start");
      await volya.refresh();
      assertEqual(pill(), null, "no header log-status-pill on Home");

      const panel = await openSettingsLogs();
      assertEqual(pill(), null, "no header log-status-pill in Settings");
      assert(statusLine() && statusLine().hidden, "Settings status line hidden when Send anonymous logs is off");
      const toggle = sendLogsToggle(panel);
      if (!toggle.checked) toggle.click();
      assert(!statusLine().hidden && statusLine().dataset.state === "idle", "Settings status line visible immediately when turned on");
      assertEqual(statusLine().textContent, "No logs sent yet", "Settings status line before any upload");
      assertEqual(volya.logUpload.uploadStatus(), { state: "idle", count: 0, lastSentAt: null }, "idle status before any upload");

      await volya.refresh();
      assertEqual(pill(), null, "no header log-status-pill on Home when enabled");

      const transitions = [];
      const unsubscribe = volya.logUpload.onUploadStatus((s) => transitions.push(`${s.state}:${s.count}`));

      // Start and finish session 1 while upload fetch is held in flight -> Home stays clean; Settings shows "Sending log…".
      await volya.call("debug_begin_game_session");
      volya.diagnostics.event("indicator session 1", { seq: 1 });
      await putGameLog("* indicator 1\r\n");
      volya.diagnostics.end("quit", "left the game");

      await until(() => heldSettle !== null, "first upload fetch did not start");
      assertEqual(volya.logUpload.uploadStatus(), { state: "sending", count: 1, lastSentAt: null }, "status while sending 1 log");
      assertEqual(pill(), null, "no header log-status-pill on Home while sending");

      await openSettingsLogs();
      assertEqual(pill(), null, "no header log-status-pill in Settings while sending");
      assert(!statusLine().hidden && statusLine().dataset.state === "sending", "Settings status line visible while sending");
      assertEqual(statusLine().textContent, "Sending log…", "Settings status line text while sending 1 log");

      // Fail the in-flight upload -> Home stays clean; Settings shows "Waiting for connection · 1 log queued".
      mode = "fail";
      const firstHold = heldSettle;
      heldSettle = null;
      firstHold.reject(new TypeError("Failed to fetch"));

      await until(() => volya.logUpload.uploadStatus().state === "waiting", "did not transition to waiting after failed fetch");
      assertEqual(volya.logUpload.uploadStatus(), { state: "waiting", count: 1, lastSentAt: null }, "waiting status for 1 log");
      assert(!statusLine().hidden && statusLine().dataset.state === "waiting", "Settings status line visible in waiting state");
      assertEqual(statusLine().textContent, "Waiting for connection · 1 log queued", "Settings status line text when 1 log is waiting");

      await volya.refresh();
      assertEqual(pill(), null, "no header log-status-pill on Home while waiting");
      await openSettingsLogs();

      // Queue a second session offline -> plural copy in Settings.
      await volya.call("debug_begin_game_session");
      volya.diagnostics.event("indicator session 2", { seq: 2 });
      await putGameLog("* indicator 2\r\n");
      volya.diagnostics.end("quit", "left the game");

      await until(
        () => volya.logUpload.uploadStatus().state === "waiting" && volya.logUpload.uploadStatus().count === 2,
        "did not transition to 2 logs waiting",
      );
      assertEqual(statusLine().textContent, "Waiting for connection · 2 logs queued", "Settings plural waiting text");

      // Reconnect while holding the first retry fetch -> "Sending 2 logs…", then resolve 201 -> "Log sent" -> "Last log sent ...".
      mode = "hold";
      dispatchEvent(new Event("online"));
      await until(() => heldSettle !== null, "retry upload fetch did not start");
      assertEqual(volya.logUpload.uploadStatus(), { state: "sending", count: 2, lastSentAt: null }, "status while sending 2 logs");
      assertEqual(statusLine().textContent, "Sending 2 logs…", "Settings plural sending text");

      const beforeSend = Date.now();
      mode = "ok";
      const retryHold = heldSettle;
      heldSettle = null;
      retryHold.resolve(new Response(JSON.stringify({ ok: true }), { status: 201 }));

      await until(() => volya.logUpload.uploadStatus().state === "sent", "did not transition to sent after 201");
      const sentSnapshot = volya.logUpload.uploadStatus();
      assertEqual([sentSnapshot.state, sentSnapshot.count], ["sent", 0], "sent status");
      assert(
        Number.isInteger(sentSnapshot.lastSentAt) && sentSnapshot.lastSentAt >= beforeSend && sentSnapshot.lastSentAt <= Date.now(),
        `lastSentAt ${sentSnapshot.lastSentAt}`,
      );
      assertEqual(
        localStorage.getItem(volya.logUpload.LAST_LOG_SENT_KEY),
        String(sentSnapshot.lastSentAt),
        "lastSentAt persisted in localStorage",
      );
      assert(!statusLine().hidden && statusLine().dataset.state === "sent", "Settings status line visible in sent state");
      assertEqual(statusLine().textContent, "Log sent", "Settings status line sent text");

      // Home never shows a log-status-pill even during the sent confirmation window.
      await volya.refresh();
      assertEqual(pill(), null, "no header log-status-pill on Home while sent");
      await openSettingsLogs();

      // After SENT_HOLD_MS, status settles to idle and Settings shows the formatted last-sent timestamp.
      await until(
        () => volya.logUpload.uploadStatus().state === "idle",
        "did not transition to idle after SENT_HOLD_MS",
        volya.logUpload.SENT_HOLD_MS + 2000,
      );
      assertEqual(volya.logUpload.uploadStatus(), { state: "idle", count: 0, lastSentAt: sentSnapshot.lastSentAt }, "idle status with lastSentAt");
      const expectedFormatted = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" }).format(
        new Date(sentSnapshot.lastSentAt),
      );
      assertEqual(statusLine().dataset.state, "idle", "Settings status line idle state");
      assertEqual(statusLine().textContent, `Last log sent ${expectedFormatted}`, "Settings status line last-sent timestamp");

      // Clearing pending logs (Delete saves and settings) resets LAST_LOG_SENT_KEY and returns to "No logs sent yet".
      await volya.logUpload.clearPendingLogs();
      assertEqual(localStorage.getItem(volya.logUpload.LAST_LOG_SENT_KEY), null, "LAST_LOG_SENT_KEY cleared");
      assertEqual(volya.logUpload.uploadStatus(), { state: "idle", count: 0, lastSentAt: null }, "status reset after clearPendingLogs");
      assertEqual(statusLine().dataset.state, "idle", "Settings status line stays idle after clearPendingLogs");
      assertEqual(statusLine().textContent, "No logs sent yet", "Settings status line reset to No logs sent yet");

      unsubscribe();
      const seenCount = transitions.length;
      assert(
        transitions.includes("sending:1") &&
          transitions.includes("waiting:1") &&
          transitions.includes("sending:2") &&
          transitions.includes("sent:0") &&
          transitions.includes("idle:0"),
        `transitions ${transitions.join(",")}`,
      );

      // Turning automatic uploads off hides the status line immediately without notifying unsubscribed listeners.
      volya.logUpload.setSendLogsEnabled(false);
      assertEqual(volya.logUpload.uploadStatus(), { state: "idle", count: 0, lastSentAt: null }, "idle when turned off");
      assert(statusLine().hidden, "Settings status line hidden after turning off");
      assertEqual(transitions.length, seenCount, "unsubscribed listener not called");
    } finally {
      heldSettle?.reject(new TypeError("cleanup"));
      globalThis.fetch = originalFetch;
      delete globalThis.volyaLogUploadUrl;
      delete globalThis.volyaLogPublicKey;
      localStorage.removeItem("volya-engine.send-logs");
      localStorage.removeItem("volya-engine.active-game-session");
      await volya.logUpload.clearPendingLogs();
      await root.removeEntry("logs", { recursive: true }).catch(() => {});
      await volya.refresh();
    }
  },

  "diagnostic log: a lost GPU device and each reload end the session with engine.end, stored": async () => {
    const END_KEY = "volya-engine.diagnostic-log-end";
    // A copy of the app logging from its start (this page's log off
    // meanwhile), finding the end an earlier session's page kept as it
    // closed.
    await pauseLog();
    const kept = { pid: 12345, cat: "volya,v:test", ts: Date.now() * 1000, reason: "page_closed", message: "the page was closed" };
    localStorage.setItem(END_KEY, JSON.stringify(kept));
    const frame = Object.assign(document.createElement("iframe"), { width: 400, height: 800 });
    frame.style.cssText = "position: fixed; left: -5000px; top: 0";
    frame.src = base;
    document.body.append(frame);
    /** The copy's session once its log is on (not session `not`): `{call, pid}`. */
    const started = async (not) => {
      let found = null;
      await until(
        async () => {
          const call = frame.contentWindow.volya?.call;
          const status = await call?.("diagnostic_log_status").catch(() => null);
          const pid = status?.on ? status.session?.pid : undefined;
          if (pid !== undefined && pid !== not) found = { call, pid };
          return found;
        },
        "the copy's log isn't on",
        20000,
      );
      return found;
    };
    /** Session `pid`'s events as stored (not those waiting for the period's end). */
    const stored = async (call, pid) => {
      const log = await call("diagnostic_log", { stored_only: true });
      return JSON.parse(log.text).traceEvents.filter((e) => e.pid === pid);
    };
    try {
      let session = await started();
      const added = (await stored(session.call, kept.pid)).at(-1);
      assertEqual([added?.name, added?.args.reason, added?.args.recorded_by], ["engine.end", "page_closed", "page"], "the kept end");
      assertEqual(localStorage.getItem(END_KEY), null, "the kept end is taken");
      const notes = [];
      // A lost device: recorded and stored at once.
      const gpu = (await session.call("status")).gpu;
      if (gpu.state === "ready") {
        await session.call("debug_lose_device");
        let lost;
        await until(async () => (lost = (await stored(session.call, session.pid)).findLast((e) => e.name === "engine.end")), "no stored engine.end");
        assertEqual(lost.args.reason, "device_lost", "reason");
        notes.push(`device lost: ${lost.args.message}`);
      } else notes.push(`no GPU: ${gpu.message}`);
      // Reloads: each session's last stored event is its end (sessions are
      // numbered by their start in seconds).
      const by = {};
      for (let i = 0; i < 3; i++) {
        await sleep(1100);
        frame.contentWindow.location.reload();
        const next = await started(session.pid);
        const last = (await stored(next.call, session.pid)).at(-1);
        assertEqual(last?.name, "engine.end", `reload ${i}: the session's last event`);
        assert(["page_closed", "page_hidden"].includes(last.args.reason), `reason ${last.args.reason}`);
        const key = `${last.args.reason} by the ${last.args.recorded_by ?? "engine"}`;
        by[key] = (by[key] ?? 0) + 1;
        session = next;
      }
      notes.push(`reloads: ${Object.entries(by).map(([k, n]) => `${n}× ${k}`).join(", ")}`);
      return notes.join("; ");
    } finally {
      localStorage.removeItem(END_KEY);
      frame.remove();
      await resumeLog();
    }
  },

  // The update flow with a real next build: the browser suites' runner (`//tools/suite`) serves
  // dist-next on request (its engine and a shell module, game-ui.js, tell
  // it apart), both with GitHub Pages' cache lifetime (#446, #450). Near the
  // end: Finish update takes over this page's service worker.
  "Finish update reloads this page into the next build whole, also after a reload": async (resumed) => {
    /** The build this page runs: its engine's, the version shown, its shell module's. */
    const running = async () => {
      await until(() => volya.engineBuild && document.getElementById("status").dataset.state === "ready", "the engine didn't start", 30000);
      const { NEXT_BUILD } = await import(`${base}game-ui.js`);
      return { engine: volya.engineBuild, version: document.getElementById("status").textContent, shell: NEXT_BUILD ? "next" : "first" };
    };
    const now = await running();
    if (!resumed) {
      assertEqual(now.shell, "first", "the shell before the update");
      assert(!now.version.endsWith("-next"), `the version before the update: ${now.version}`);
      await fetch(`${base}__test/next/on`, { method: "POST" });
      await volya.updates.setAuto(true);
      assertEqual(await volya.updates.checkNow(), "found", "check for updates");
      await until(() => volya.updates.status === "ready", `the update didn't download (${volya.updates.status})`, 30000);
      return resumeAfterReload({ before: now.engine, step: "finished" }, () => volya.updates.apply());
    }
    const what = resumed.step === "finished" ? "after Finish update" : "after a reload";
    assert(now.engine !== resumed.before, `${what}: the engine is the first build's`);
    assert(now.version.endsWith("-next"), `${what}: the version shown is ${now.version}`);
    assertEqual(now.shell, "next", `${what}: the shell module`);
    if (resumed.step === "finished") return resumeAfterReload({ ...resumed, step: "reloaded" }, () => location.reload());
    return `${resumed.before} → ${now.engine}`;
  },

  // The same in a copy of the app, its page served by the service worker:
  // back from the next build to the first. Finish update there gives this
  // page the copy's worker too, a controllerchange it didn't ask for: this
  // page reloads itself (#445), then runs the copy's build, as does a copy
  // loaded afresh.
  "Finish update in a copy of the app reloads this page into the copy's build": async (resumed) => {
    const frame = Object.assign(document.createElement("iframe"), { width: 400, height: 800 });
    frame.style.cssText = "position: fixed; left: -5000px; top: 0";
    const load = () => new Promise((r) => frame.addEventListener("load", r, { once: true }));
    /** The copy's build: engine, version shown and shell module, once its engine runs. */
    const started = async (when) => {
      await until(
        () => {
          const doc = frame.contentDocument;
          const problem = doc?.querySelector("#game h2")?.textContent.includes("couldn't start");
          if (problem) throw new Error(`${when}: ${doc.getElementById("game").textContent}`);
          return frame.contentWindow.volya?.engineBuild && doc.getElementById("status").dataset.state === "ready";
        },
        `${when}: the engine didn't start`,
        30000,
      );
      // The copy's own module (its realm's module map).
      const { NEXT_BUILD } = await new frame.contentWindow.Function("url", "return import(url)")(`${location.origin}${base}game-ui.js`);
      return {
        engine: frame.contentWindow.volya.engineBuild,
        version: frame.contentDocument.getElementById("status").textContent,
        shell: NEXT_BUILD ? "next" : "first",
      };
    };
    const loaded = load();
    frame.src = base;
    document.body.append(frame);
    try {
      await loaded;
      const copy = await started(resumed ? "a copy after the reload" : "before");
      if (!resumed) {
        await fetch(`${base}__test/next/off`, { method: "POST" });
        const updates = frame.contentWindow.volya.updates;
        await updates.setAuto(true);
        assertEqual(await updates.checkNow(), "found", "check for updates");
        await until(() => updates.status === "ready", `the update didn't download (${updates.status})`, 30000);
        await Promise.race([resumeAfterReload({ before: copy }, () => updates.apply()), sleep(15000)]);
        // Still here: nothing to resume.
        sessionStorage.removeItem("volya-engine-test.resume");
        throw new Error("this page didn't reload when the copy finished the update");
      }
      const { before } = resumed;
      assert(copy.engine !== before.engine, "the copy's engine is still the first build's");
      assert(copy.version !== before.version, `the copy's version shown is still ${copy.version}`);
      assert(copy.shell !== before.shell, `the copy's shell module is still the ${copy.shell} build's`);
      const { NEXT_BUILD } = await import(`${base}game-ui.js`);
      const own = { engine: volya.engineBuild, version: document.getElementById("status").textContent, shell: NEXT_BUILD ? "next" : "first" };
      assertEqual(JSON.stringify(own), JSON.stringify(copy), "this page's build after the reload");
      return `${before.engine} → ${copy.engine}`;
    } finally {
      frame.remove();
    }
  },

  "layout fits the viewport": () => {
    const overflow = document.documentElement.scrollWidth - window.innerWidth;
    assert(overflow <= 0, `horizontal overflow ${overflow}px`);
  },
};
