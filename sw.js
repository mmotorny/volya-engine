// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// Service worker: keeps the whole build for offline use and serves it, so a
// page always runs one consistent version. The established precache pattern
// (as in Workbox's injectManifest):
//
// - the site's build (`tools/site`) injects the build's files, each with a hash of its
//   content and its size, into PRECACHE, and a cache name made from them, so
//   this script changes exactly when the build does, and browsers install it
//   anew then (they compare the script's bytes when the app opens and on
//   `registration.update()`).
// - Each build has a cache of its own (CACHE). Install fills it: files an
//   earlier build's cache holds with the same hash are copied, the rest
//   downloaded and checked against their hash; a mismatch (a stale or
//   half-deployed response) fails the install, and the browser tries again at
//   its next check. Nothing it writes is served before it activates.
// - A new worker waits until the page asks it to take over (update.js), so a
//   running page never gets files of another version. Activation deletes the
//   other builds' caches.
// - Files of the build are served from its cache; anything else goes to the
//   network.
//
// Downloading an update needs consent: automatic updates (the default), or
// the player's tap for this version when they turned them off (metered
// connections). Without it, install downloads nothing: it tells the pages
// what the update would download and fails, so the browser drops this worker
// and offers it again at its next check. The first install always downloads:
// the page itself was just loaded from the network.
//
// Cache names are namespaced: the github.io origin is shared
// (docs/architecture/web-platform.md).
//
// Every response it serves carries COOP and COEP (ISOLATION), which GitHub
// Pages can't send: they make the page cross-origin isolated, so it has
// SharedArrayBuffer, which audio output needs (#354). Browsers apply a
// navigation's headers as the service worker's response gives them
// (documented, the Fetch and HTML standards; the method of the common
// coi-serviceworker). A page the service worker didn't serve (the first
// visit, a hard reload) reloads once to be (isolation.js).

/** The prefix of every build's cache. */
const BUILDS = "volya-engine-build-";
/** This build's cache (injected: named by a hash of PRECACHE). */
const CACHE = "volya-engine-build-4ce64f1781c3c27c";
/** This build's commit (injected). */
const BUILD = "cbac556e";
/** `[path, content hash, size]` of every file of the build; `./` is the page. */
const PRECACHE = [["audio-ring.js","a24443e9a9b67838",1213],["audio-worker.js","fc91cc2e605d9e82",3555],["audio-worklet.js","d189e49d2e8f3d13",2267],["console-entry.js","f2fec570e3967c4e",3720],["diagnostics.js","3d8986828973d13d",8547],["fullscreen.js","d3e66c0e5b635e3a",8454],["game-ui.js","f4e4d04e183446ff",52882],["icon-180.png","e6874c5c48457d36",43246],["icon-192.png","ec21016448fe618a",48598],["icon-512.png","da291d5f56851f87",233991],["icon.svg","4079e3f4cce080d5",5034],["import-worker.js","b29fd451cd873711",2561],["index.html","21a7ee56f195aa48",2166],["./","21a7ee56f195aa48",2166],["input.js","d30c759c5b93a815",20940],["install.js","e5824624be13c5cf",2572],["io-worker.js","a50b1c1bda4437a0",41080],["isolation.js","6347d25b906fd8b5",2500],["log-upload.js","ff74bed50626f23d",20104],["logo-drawing.svg","1f101c8cf8d61765",4553],["logo-wordmark.svg","904c0aa8b2ef95ac",1986],["logo.svg","2446e97e7516260d",6277],["main.js","e514c03753f94735",23903],["manifest.webmanifest","484bf06580fc2cb6",460],["pkg/volya_engine_web.js","cb6b7f66fceb46d8",91809],["pkg/volya_engine_web_bg.wasm","da2e4fc660232ad9",13684516],["style.css","cda592ea3b967cf4",28735],["text-entry.js","3fbfde98286c8c17",5034],["third-party-licenses.txt","ee1700b250258669",140752],["update.js","836284f63ac399dd",9142],["wake-lock.js","bf00f326b08ed50c",3520],["xr.js","da1a48bb3e34abc1",32797],["zoom.js","8b5064940fc6fa35",2516]];
/** The header a kept copy carries its content hash in. */
const HASH = "X-Volya-Engine-Hash";
/** Settings shared with the page (update.js): `{ auto, consent }`. */
const SETTINGS = "__settings.json";
/** The cache the settings live in (update.js). */
const SETTINGS_CACHE = "volya-engine-settings";
/** The one cache of the versions before #444; its settings move on activation. */
const LEGACY = "volya-engine-app";

/** The headers that make a page cross-origin isolated. */
const ISOLATION = { "Cross-Origin-Opener-Policy": "same-origin", "Cross-Origin-Embedder-Policy": "require-corp" };

/**
 * `response` with ISOLATION's headers, and `no-cache`: kept with GitHub
 * Pages' `max-age=600`, Safari reused an earlier build's copy for a worker's
 * module import without asking this worker, after an update took over
 * (measured in the iOS Simulator, #446); revalidating, it asks.
 */
const isolated = (response) => {
  if (response.status === 0) return response;
  const headers = new Headers(response.headers);
  for (const [name, value] of Object.entries(ISOLATION)) headers.set(name, value);
  headers.set("Cache-Control", "no-cache");
  return new Response(response.body, { status: response.status, statusText: response.statusText, headers });
};

const scope = () => self.registration.scope;
const absolute = (path) => new URL(path, scope()).href;

/** The hash PRECACHE gives `bytes`: the first 8 bytes of its SHA-256, in hex. */
const hashOf = async (bytes) =>
  Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)).slice(0, 8), (b) => b.toString(16).padStart(2, "0")).join("");

/** The stored settings: in their cache, else in the legacy one. */
const readSettings = async () => {
  for (const name of [SETTINGS_CACHE, LEGACY]) {
    if (!(await caches.has(name))) continue;
    const response = await (await caches.open(name)).match(absolute(SETTINGS));
    if (response) return response.json();
  }
  return {};
};

const tell = async (message) => {
  for (const client of await self.clients.matchAll({ includeUncontrolled: true })) client.postMessage(message);
};

/** Downloads `path` into `cache`, failing unless its content has `hash`. */
const download = async (cache, path, hash) => {
  const response = await fetch(absolute(path), { cache: "no-cache" });
  if (!response.ok) throw new Error(`${path}: HTTP ${response.status}`);
  const bytes = await response.arrayBuffer();
  const got = await hashOf(bytes);
  if (got !== hash) throw new Error(`${path}: content ${got}, expected ${hash}`);
  const headers = new Headers(response.headers);
  headers.set(HASH, hash);
  await cache.put(absolute(path), new Response(bytes, { status: response.status, statusText: response.statusText, headers }));
};

self.addEventListener("install", (event) => {
  event.waitUntil(
    (async () => {
      const cache = await caches.open(CACHE);
      // This build's own cache first: an interrupted install keeps its files.
      const others = (await caches.keys()).filter((name) => name.startsWith(BUILDS) && name !== CACHE);
      const copies = [];
      const changed = [];
      for (const [path, hash, size] of PRECACHE) {
        if ((await cache.match(absolute(path)))?.headers.get(HASH) === hash) continue;
        let copy = null;
        for (const name of others) {
          const response = await (await caches.open(name)).match(absolute(path));
          if (response?.headers.get(HASH) === hash) {
            copy = response;
            break;
          }
        }
        if (copy) copies.push([path, copy]);
        else changed.push([path, hash, size]);
      }
      const update = Boolean(self.registration.active);
      const settings = await readSettings();
      const consented = !update || settings.auto !== false || settings.consent === BUILD;
      const bytes = changed.reduce((sum, [, , size]) => sum + size, 0);
      if (!consented) {
        await tell({ type: "update-available", build: BUILD, bytes, files: changed.length });
        throw new Error(`update ${BUILD} needs consent`);
      }
      // A first install is no update: nothing to say.
      if (update) await tell({ type: "update-downloading", build: BUILD, bytes, files: changed.length });
      for (const [path, response] of copies) await cache.put(absolute(path), response);
      await Promise.all(changed.map(([path, hash]) => download(cache, path, hash)));
    })(),
  );
});

self.addEventListener("message", (event) => {
  if (event.data?.type === "take-over") self.skipWaiting();
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    (async () => {
      // Settings kept by a version before #444 move to their own cache.
      if (await caches.has(LEGACY)) {
        const legacy = await (await caches.open(LEGACY)).match(absolute(SETTINGS));
        const settings = await caches.open(SETTINGS_CACHE);
        if (legacy && !(await settings.match(absolute(SETTINGS)))) await settings.put(absolute(SETTINGS), legacy);
      }
      for (const name of await caches.keys()) {
        if (name === LEGACY || (name.startsWith(BUILDS) && name !== CACHE)) await caches.delete(name);
      }
      // A first install controls the open page at once (it has no version to
      // conflict with); an update only activates when the page asked for it.
      await self.clients.claim();
    })(),
  );
});

self.addEventListener("fetch", (event) => {
  const request = event.request;
  if (request.method !== "GET") return;
  const url = new URL(request.url);
  url.search = "";
  url.hash = "";
  if (!PRECACHE.some(([path]) => absolute(path) === url.href)) return;
  event.respondWith(
    (async () => {
      const kept = await (await caches.open(CACHE)).match(url.href);
      return isolated(kept ?? (await fetch(request)));
    })(),
  );
});
