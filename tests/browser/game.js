// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// What the game suites share (`game-startup`, `game-level`, `game-input`,
// `game-screens`, `game-memory`): the game is launched as the app launches
// it and driven with synthesized keyboard, mouse, touch and gamepad input.
// State comes from the `menu_state` and `menu_scene` ops; pixels from
// `debug_capture` (the renderer, not the DOM) where graphics exist, with the
// textures transcoded to ETC2 where the GPU has no BC (the iOS Simulator).
// Without graphics everything but the pixels still runs. `game-startup`
// imports into a fresh profile; the others start from Chrome's kept import
// (`keptSetup`), each from the state its tests need.

import { assert, assertEqual, skip } from "./harness.js";

// What docs/behavior/startup.md and title-menu.md read (found by the native
// game-data test), plus the splash's executable and the default user
// settings.
export const ONLY = [
  // The levels (a New Game's level, docs/behavior/level-loading.md).
  "gamedata.db0",
  // The level's objects' models (docs/formats/skeleton-ogf.md).
  "gamedata.db4",
  "gamedata.db5",
  "gamedata.db6",
  "gamedata.db7",
  "gamedata.db8",
  "gamedata.db9",
  "gamedata.dba",
  "gamedata.dbb",
  "gamedata.dbc",
  "gamedata.dbd",
  "bin/XR_3DA.exe",
  "__support/userdocs/user.ltx",
];
// The original's memory figures, K (docs/architecture/memory.md, The
// original: its New Game of l01_escape under Wine, #667): what each caption
// keeps (its `* phase cmem` growth: the next caption's figure less its own,
// the load's end for the last) and the end-of-load h and t. They are
// budgets with no headroom: every figure of ours above one is an excess to
// file as an issue, reported, never failed (AGENTS.md).
export const ORIGINAL = {
  captions: {
    st_prefetching_objects: 85047,
    st_server_starting: 205,
    st_loading_alife_simulator: 0,
    st_creating_new_game: 32164,
    st_server_connecting: 0,
    st_client_connecting_to: 8,
    st_opening_stream: 0,
    st_loading_cform: 72669,
    st_loading_shaders: 1400,
    st_loading_geometry: 353,
    st_loading_spatial_db: 4297,
    st_loading_details: 10,
    st_loading_sectors_portals: 143,
    st_loading_ai_objects: 0,
    st_client_spawning: 4708,
    st_loading_textures: 1,
    st_client_synchronising: 0,
  },
  h: 227120,
  t: 260798,
  // Reported beside, not budgets (console-diagnostics.md 2.1's example).
  titleMenuH: 26449,
  // The game scripts' pool at the load's end, K (#667): reported beside.
  g: "25762-25784",
  // The renderer's pool, K (console-diagnostics.md 2.1): 0 at the load's
  // end, a few hundred K once frames are drawn (15 s into the level).
  r: 0,
  rDrawn: "313-377",
};
const kib = (bytes) => Math.floor(bytes / 1024);
/**
 * The latest load's figures against the original's, from the `load_memory`
 * op: each caption's growth of `* phase cmem` (K, ours/the original's), the
 * end-of-load h and t (g and r beside), the file cache against its budget under each caption
 * and at the load's end, then every excess as an "EXCESS" note.
 */
export async function againstOriginal() {
  const { load, now } = await volya.call("load_memory");
  assert(load?.end, "the load has not ended");
  const marks = load.captions.map(([caption, cmem]) => [caption, kib(cmem)]);
  const excesses = [];
  // The budgets are the original's without sound: the sound memory, the
  // audio worker's, is reported beside h (docs/architecture/memory.md,
  // Deviations).
  const originalH = ORIGINAL.h;
  const kept = marks.map(([caption, cmem], i) => {
    const grown = (marks[i + 1]?.[1] ?? kib(load.end.cmem)) - cmem;
    const original = ORIGINAL.captions[caption];
    if (grown > original) excesses.push(`${caption} keeps ${grown} K, the original ${original} K`);
    return `${caption} ${grown}/${original}`;
  });
  const [h, t] = [kib(load.end.crt_heap), kib(load.end.textures)];
  if (h > originalH) excesses.push(`h ${h} K at the load's end, the original ${originalH} K`);
  if (t > ORIGINAL.t) excesses.push(`t ${t} K at the load's end, the original ${ORIGINAL.t} K`);
  // The file cache: the most it held under each caption and at the load's
  // end against its budget, the bytes of the files the original has open
  // then (docs/architecture/memory.md, File-backed data).
  const cache = marks.map(([caption], i) => {
    const [most, budget] = (load.file_cache[i] ?? [0, 0]).map(kib);
    if (most > budget) excesses.push(`the file cache holds ${most} K under ${caption}, its budget ${budget} K`);
    return `${caption} ${most}/${budget}`;
  });
  const [cacheEnd, cacheBudget] = [kib(load.end.file_cache), kib(load.end.file_cache_budget)];
  if (cacheEnd > cacheBudget) excesses.push(`the file cache holds ${cacheEnd} K at the load's end, its budget ${cacheBudget} K`);
  const excess = excesses.length ? `EXCESS over the original's (to file): ${excesses.join("; ")}; ` : "";
  return `${excess}the sound memory ${kib(now.sound)} K; kept by caption (K, ours/the original's): ${kept.join(", ")}; at the load's end h ${h}/${originalH} K, t ${t}/${ORIGINAL.t} K, g ${kib(load.end.game_lua)}/${ORIGINAL.g} K, r ${kib(load.end.render)}/${ORIGINAL.r} K; h now ${kib(now.crt_heap)} K, g ${kib(now.game_lua)} K, r ${kib(now.render)} K (the original's ${ORIGINAL.rDrawn} K once frames are drawn); the file cache by caption (K, its most/its budget): ${cache.join(", ")}; at the load's end ${cacheEnd}/${cacheBudget} K, its most since the load began ${kib(load.end.file_cache_most)} K`;
}
/** The renderer's pool now against the original's once frames are drawn. */
export const rNow = async () =>
  `the renderer's pool r ${kib((await volya.call("load_memory")).now.render)}/${ORIGINAL.rDrawn} K after these frames`;
/** h now (K), from the `load_memory` op. */
export const hNow = async () => kib((await volya.call("load_memory")).now.crt_heap);
// The wasm heap at the end of the last frame under each caption, MiB, from
// a `heap_log`; in test builds with the most it held live meanwhile
// (`heap/live`), so fragmentation shows as the difference (#357).
export const byCaption = (log) => {
  const stages = [];
  for (const e of log) {
    const name = e.caption ?? e.phase;
    const heap = Math.round(e.wasm_heap_bytes / 2 ** 20);
    const live = e.peak_bytes === undefined ? undefined : Math.round(e.peak_bytes / 2 ** 20);
    const last = stages.at(-1);
    if (last?.name === name) {
      last.heap = heap;
      last.live = Math.max(last.live ?? 0, live ?? 0);
    } else stages.push({ name, heap, live });
  }
  return stages.map((s) => `${s.name} ${s.heap}${s.live === undefined ? "" : `/${s.live}`}`).join(", ");
};
// Each caption's time in a `heap_log` (ms), and the level's frames in it:
// their count and the worst CPU time and interval, its first-sight
// hitches (#813). An entry is logged at its frame's end, with the frame's
// start time: a frame runs the stage of the caption the frame before it
// ended with, until the next frame starts.
export const captionMs = (log) => {
  const stages = [];
  for (let i = 1; i + 1 < log.length; i++) {
    const name = log[i - 1].caption ?? log[i - 1].phase;
    if (stages.at(-1)?.name !== name) stages.push({ name, ms: 0 });
    stages.at(-1).ms += log[i + 1].time_ms - log[i].time_ms;
  }
  return stages.map((s) => `${s.name} ${Math.round(s.ms)}`).join(", ");
};
export const levelFrames = (log) => {
  const level = log.filter((e) => e.phase === "level");
  let cpu = 0;
  let interval = 0;
  for (let i = 1; i < level.length; i++) {
    cpu = Math.max(cpu, level[i].cpu_ms);
    interval = Math.max(interval, level[i].time_ms - level[i - 1].time_ms);
  }
  return `${level.length} level frames, the worst CPU ${cpu.toFixed(1)} ms, interval ${interval.toFixed(1)} ms`;
};
// Touch devices: no full screen offer, touch controls from the start.
export const coarse = () => matchMedia("(pointer: coarse)").matches;
// How long a level may take to load: transcoding its textures (WebGL 2
// without BC, #113) takes about 7 s in the iOS Simulator, on every load
// (#183).
export const loadMs = () => (gpu?.textures === "etc2" ? 120000 : 60000);
export const mib = (bytes) => `${(bytes / 2 ** 20).toFixed(0)} MiB`;
export const CAPTIONS = ["Новая игра", "Загрузить игру", "Сетевая игра", "Опции", "Титры", "Выйти в Windows"];
export let installer;
export let gpu;
// The size the game draws at (#49), shown scaled to fit the canvas.
export let render;
export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const quantile = (values, q) => {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))] ?? NaN;
};
const round2 = (v) => +v.toFixed(2);
/** `values`' count, median, 90th and 99th percentiles and maximum. */
export const summary = (values) => ({
  n: values.length,
  p50: round2(quantile(values, 0.5)),
  p90: round2(quantile(values, 0.9)),
  p99: round2(quantile(values, 0.99)),
  max: round2(Math.max(...values)),
});

/** Whether the browser reports long tasks (`longtask` entries). */
export const longTasks = PerformanceObserver.supportedEntryTypes?.includes("longtask");

/**
 * The level's frames while `during` runs: the engine's frames from the
 * `heap_log` op (intervals between their animation-frame times and the CPU
 * time of each, on whichever thread runs the engine), the page's own
 * animation-frame intervals and its long tasks, where the browser has them.
 */
export async function measureWindow(during) {
  const page = [];
  let last = null;
  let running = true;
  const tick = (t) => {
    if (last !== null) page.push(t - last);
    last = t;
    if (running) requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
  const tasks = [];
  const observer = longTasks ? new PerformanceObserver((list) => tasks.push(...list.getEntries().map((e) => e.duration))) : null;
  observer?.observe({ type: "longtask" });
  await volya.call("heap_log", { on: true });
  try {
    await during();
  } finally {
    running = false;
    observer?.disconnect();
  }
  const log = (await volya.call("heap_log", { on: false })).filter((e) => e.phase === "level");
  assert(log.length > 10, `${log.length} level frames logged`);
  const intervals = [];
  for (let i = 1; i < log.length; i++) intervals.push(log[i].time_ms - log[i - 1].time_ms);
  return {
    interval: summary(intervals),
    cpu: summary(log.map((e) => e.cpu_ms)),
    page: summary(page),
    long_tasks: longTasks
      ? { n: tasks.length, ms: round2(tasks.reduce((a, b) => a + b, 0)), max: round2(Math.max(0, ...tasks)) }
      : null,
  };
}

/** A key's `keydown` (`down`) or `keyup` on the page, by code. */
export const press = (code, down) =>
  document.body.dispatchEvent(new KeyboardEvent(down ? "keydown" : "keyup", { code, bubbles: true, cancelable: true }));

/**
 * A measuring window's figures in a line: the engine's frame intervals and
 * CPU times, and the page's long tasks where it has them.
 */
export const windowLine = (w) =>
  `interval p50 ${w.interval.p50}/p99 ${w.interval.p99}/max ${w.interval.max} ms, CPU p50 ${w.cpu.p50}/p99 ${w.cpu.p99}/max ${w.cpu.max} ms` +
  (w.long_tasks ? `, ${w.long_tasks.n} long tasks (${w.long_tasks.ms} ms)` : "");

/**
 * WebGL 2's calls per frame over 2 s (`debug_gl_calls`): the total and the
 * most frequent kinds; and, from the diagnostic log meanwhile, where it is
 * on, the mean per frame of each span of the frame taking 0.1 ms or more.
 */
export async function glCalls() {
  const since = (performance.timeOrigin + performance.now()) * 1000;
  await volya.call("debug_gl_calls", { on: true });
  await sleep(2000);
  const { frames, calls } = await volya.call("debug_gl_calls", { on: false });
  const per = Object.entries(calls ?? {})
    .map(([name, n]) => [name, n / frames])
    .sort((a, b) => b[1] - a[1]);
  const total = per.reduce((sum, [, n]) => sum + n, 0);
  // Without the counting's own cost: a second more, then the log's periods.
  await sleep(3000);
  const { text } = await volya.call("diagnostic_log");
  const spans = new Map();
  let frameCount = 0;
  for (const e of JSON.parse(text).traceEvents) {
    if (e.name !== "time ms" || e.ts < since + 2.5e6) continue;
    frameCount += e.args["frame n"] ?? 0;
    for (const [key, mean] of Object.entries(e.args)) {
      if (!key.endsWith(" mean")) continue;
      const name = key.slice(0, -" mean".length);
      spans.set(name, (spans.get(name) ?? 0) + mean * (e.args[`${name} n`] ?? 0));
    }
  }
  const times = [...spans]
    .map(([name, sum]) => [name, sum / frameCount])
    .filter(([, ms]) => ms >= 0.1)
    .sort((a, b) => b[1] - a[1]);
  const log = frameCount ? `; ms a frame: ${times.map(([name, ms]) => `${name} ${ms.toFixed(2)}`).join(", ")}` : "";
  return `${total.toFixed(0)} GL calls a frame (${per.slice(0, 10).map(([name, n]) => `${name} ${n.toFixed(0)}`).join(", ")})${log}`;
}
export const state = () => volya.call("menu_state");
// Where the wasm heap's live bytes sit before the New Game (#432), from the
// `heap_map` op: per MiB of the heap "#" for 1000 KiB or more live, "+" for
// 512, "." for 64, "_" for less; then the live blocks of 256 KiB or more
// (MiB address: KiB).
export const heapMaps = [];
export async function noteHeap(label) {
  const m = await volya.call("heap_map").catch(() => null);
  if (!m) return;
  const mib = (b) => Math.round(b / 2 ** 20);
  const occupancy = m.live_kib_per_mib.map((k) => (k >= 1000 ? "#" : k >= 512 ? "+" : k >= 64 ? "." : "_")).join("");
  const large = m.large.map(([at, kib]) => `${at.toFixed(1)}:${kib}`).join(" ");
  heapMaps.push(`${label} ${mib(m.wasm_heap_bytes)}/${mib(m.live_bytes)} MiB [${occupancy}] large ${large}`);
}
// The most the wasm heap held live during a load, and by what (#440): the
// `heap_record` op's bytes per block size and its largest blocks (KiB).
export async function heapRecord(reset) {
  const r = await volya.call("heap_record", { reset }).catch(() => null);
  if (!r || reset) return "";
  const kib = (k) => (k >= 1024 ? `${(k / 1024).toFixed(1)}M` : `${k}K`);
  const size = (b) => (b >= 2 ** 20 ? `${b / 2 ** 20}M` : b >= 1024 ? `${b / 1024}K` : `${b}`);
  const sizes = r.sizes_kib.map(([at, k]) => `≥${size(at)}: ${kib(k)}`).join(", ");
  const growths = (r.growths ?? []).map(([k, at, heap]) => `${kib(k)} at ${at.toFixed(1)} to ${heap.toFixed(0)}`).join(", ");
  return `the most live ${mib(r.live_bytes)} (by block size ${sizes}; largest ${r.large.slice(0, 40).map(([, k]) => kib(k)).join(" ")}); the heap grown by ${r.growth_count ?? 0} allocations (KiB asked for at MiB, to MiB): ${growths}`;
}
export const view = () => document.getElementById("view");
// The memory JavaScript holds, per context (#374): Chrome's
// `performance.measureUserAgentSpecificMemory()`, where the page is
// cross-origin isolated (documented, MDN); the page's and each worker's
// bytes by type, MiB, and the wasm heaps beside them.
export async function jsMemory(stats) {
  if (!performance.measureUserAgentSpecificMemory) return `JS memory not measurable here (crossOriginIsolated ${crossOriginIsolated})`;
  const start = performance.now();
  const m = await Promise.race([performance.measureUserAgentSpecificMemory(), sleep(60000).then(() => null)]).catch((e) => String(e));
  if (!m || typeof m === "string") return `JS memory not measured: ${m ?? "no result in 60 s"}`;
  const where = (b) => {
    const a = b.attribution[0];
    if (!a) return "shared";
    const name = a.url.split("/").pop() || "page";
    return `${a.scope} ${name}`;
  };
  const parts = m.breakdown
    .filter((b) => b.bytes >= 2 ** 19)
    .sort((a, b) => b.bytes - a.bytes)
    .map((b) => `${where(b)} [${b.types.join("+")}] ${(b.bytes / 2 ** 20).toFixed(1)}`);
  return `JS memory ${mib(m.bytes)} in all (${parts.join(", ")}; the wasm heaps ${mib(stats.wasm_heap_bytes)} and ${mib(stats.audio_heap_bytes)}), measured in ${((performance.now() - start) / 1000).toFixed(1)} s`;
}

export function installerBase() {
  const path = location.pathname;
  return `${path.slice(0, path.indexOf("/__test/"))}/__test/installer`;
}

export const source = (name) => ({
  url: `${installerBase()}/${encodeURIComponent(name)}`,
  size: installer.find((f) => f.name === name).size,
});

/** Polls the menu state until `test` holds, or fails after `ms`. */
export async function until(test, what, ms = 5000) {
  const deadline = performance.now() + ms;
  let s;
  while (performance.now() < deadline) {
    s = await state();
    if (test(s)) return s;
    await sleep(30);
  }
  throw new Error(`timed out waiting for ${what}; state ${JSON.stringify(s).slice(0, 400)}`);
}

/** The sound a use of the trader's locked door plays (use-action.md 11.1). */
export const DOOR_SOUND = "device\\door_servomotor";

/** Its emitter (`sound_state`) once it plays, or, with `playing` false, once it has ended. */
export async function doorSound(playing = true, ms = 10000) {
  const deadline = performance.now() + ms;
  while (performance.now() < deadline) {
    const e = (await volya.call("sound_state")).emitters.find((e) => e.name === DOOR_SOUND);
    if (playing ? e : !e) return e ?? null;
    await sleep(30);
  }
  throw new Error(`timed out waiting for ${DOOR_SOUND} to ${playing ? "play" : "end"}`);
}

export function key(code) {
  for (const type of ["keydown", "keyup"]) {
    document.body.dispatchEvent(new KeyboardEvent(type, { code, bubbles: true, cancelable: true }));
  }
}

/** Reads the size the game draws at. */
export async function readRender() {
  render = (await volya.status()).render;
}

/**
 * Page position of UI point (x, y): 1024 × 768 stretched to the drawn
 * picture, which fits the canvas with its aspect kept (#49).
 */
export function client(x, y) {
  const [w, h] = [view().clientWidth, view().clientHeight];
  const [rw, rh] = render ?? [w, h];
  const scale = Math.min(w / rw, h / rh);
  const [fw, fh] = [rw * scale, rh * scale];
  const [cx, cy] = [(w - fw) / 2 + (x * fw) / 1024, (h - fh) / 2 + (y * fh) / 768];
  const rect = view().getBoundingClientRect();
  // Turned 90° clockwise on upright phones (style.css).
  if (rect.width < rect.height !== view().clientWidth < view().clientHeight) return [rect.right - cy, rect.top + cx];
  return [rect.left + cx, rect.top + cy];
}

/** Whether `box` is turned 90° clockwise on the screen (upright phones, style.css). */
export const turned = (box) => {
  const r = box.getBoundingClientRect();
  return r.width < r.height !== box.clientWidth < box.clientHeight;
};

/** Page position of point `[x, y]` in `box`'s own layout, as the page's `local` reads it back. */
export function toClient(box, [x, y]) {
  const b = box.getBoundingClientRect();
  return turned(box) ? [b.right - y, b.top + x] : [b.left + x, b.top + y];
}

export function pointer(type, [x, y], init = {}) {
  document.body.dispatchEvent(
    new PointerEvent(type, {
      clientX: x,
      clientY: y,
      pointerId: 1,
      pointerType: "mouse",
      isPrimary: true,
      button: -1,
      buttons: 0,
      bubbles: true,
      cancelable: true,
      ...init,
    }),
  );
}

/** The centre of item row `i` (title-menu.md section 4.2), UI units and page. */
export const centreOfRow = (i) => [782, 419 + 30 * i + 15];
export const row = (i) => client(...centreOfRow(i));

/**
 * The mouse on item `i`, at rest there. The engine places the pointer by the
 * video mode it fits on its next frame (a mode just set is not yet), and the
 * item may be selected already, so the cursor itself is awaited on the item.
 */
export async function pointAt(i) {
  await readRender();
  const [x, y] = centreOfRow(i);
  for (const deadline = performance.now() + 5000; ; await sleep(30)) {
    pointer("pointermove", row(i));
    const { ui } = await volya.call("input_state");
    if (Math.abs(ui[0] - x) < 2 && Math.abs(ui[1] - y) < 2) break;
    if (performance.now() > deadline) throw new Error(`the cursor at ${ui}, not on item ${i}`);
  }
  await until((s) => s.menu.selected === i && !s.menu.moving, `item ${i} at rest`, 2000);
}

export function needsGame() {
  if (!installer) skip("no installer");
}

/** The axis-aligned bounds of a scene layer. */
export function bounds(scene, layer) {
  const sprites = scene.sprites.filter((s) => s.layer === layer);
  assert(sprites.length > 0, `no ${layer} in the scene`);
  const xs = sprites.flatMap((s) => s.corners.map((c) => c[0]));
  const ys = sprites.flatMap((s) => s.corners.map((c) => c[1]));
  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
}

/** The options screen's state (it must show). */
export async function options() {
  const o = (await state()).options;
  assert(o, "the options screen does not show");
  return o;
}

/** Polls the options screen's state until `test` holds. */
export async function untilOptions(test, what, ms = 5000) {
  return (await until((s) => s.options && test(s.options), what, ms)).options;
}

export const control = (o, name) => o.controls.find((c) => c.name === name) ?? assert(false, `no ${name}`);
export const button = (o, name) => o.buttons.find((b) => b.name === name) ?? assert(false, `no ${name}`);
/** The centre of a reported rectangle, in UI units. */
export const centreOf = ({ rect: [x, y, w, h] }) => [x + w / 2, y + h / 2];

/** A mouse click at UI point `at`. */
export function clickAt(at) {
  const p = client(...at);
  pointer("pointermove", p);
  pointer("pointerdown", p, { button: 0, buttons: 1 });
  pointer("pointerup", p, { button: 0, buttons: 0 });
}

// Touch where the game shows its cursor: trackpad emulation on
// `<canvas id="view">` (`touch_controls_state`, #1359, #1328).
export let touchId = 100;
export const touchControlsState = () => volya.call("touch_controls_state");
export const rectCentre = ([x, y, w, h]) => [x + w / 2, y + h / 2];

/** Dispatches a touch PointerEvent at canvas CSS position `at` (`[x, y]`, unturned). */
export function touchCanvas(type, id, at, { isPrimary = false } = {}) {
  const [x, y] = toClient(view(), at);
  return document.body.dispatchEvent(
    new PointerEvent(type, {
      clientX: x,
      clientY: y,
      pointerId: id,
      pointerType: "touch",
      isPrimary,
      button: type === "pointermove" ? -1 : 0,
      buttons: type === "pointerup" || type === "pointercancel" ? 0 : 1,
      bubbles: true,
      cancelable: true,
    }),
  );
}

/** The touch controls snapshot once they show the cursor's controls: on a touch
 * device at once, elsewhere once a touch is seen (a tap on the picture,
 * which the controls take only to show themselves). */
export async function cursorControls() {
  let tc = await touchControlsState();
  if (tc.view !== "cursor") {
    const t = { pointerType: "touch", pointerId: nextTouch(), isPrimary: true, button: 0 };
    pointer("pointerdown", client(1000, 20), { ...t, buttons: 1 });
    pointer("pointerup", client(1000, 20), { ...t, buttons: 0 });
  }
  for (let i = 0; i < 100 && tc.view !== "cursor"; i++) {
    await sleep(20);
    tc = await touchControlsState();
  }
  assertEqual(tc.view, "cursor", "the touch controls' view");
  return tc;
}

/** Trackpad emulation's acceleration and its wait after a tap for a drag
 * (`touch_controls.rs`: `trackpad_gain`, `TAP_DRAG_MS`). */
const TRACK_GAIN_SLOW = 0.32;
const TRACK_GAIN_FAST = 2.9;
const TRACK_FAST_SPEED = 3300;
const TAP_DRAG_MS = 180;
const trackpadGain = (speed) => TRACK_GAIN_SLOW + (TRACK_GAIN_FAST - TRACK_GAIN_SLOW) * Math.min(1, speed / TRACK_FAST_SPEED);

/** The finger held down by `cursorButton("click", true)`, dragging. */
let dragFinger = null;

/** Where a trackpad finger lands: the canvas's centre, away from its buttons. */
const trackpadSpot = (tc) => rectCentre(tc.trackpad_area);

/** Slides the game's cursor to UI point `target` with one finger of trackpad
 * emulation (#1359), in steps smaller as the cursor nears it, then lifts it;
 * during a drag (`cursorButton("click", true)`) the dragging finger slides. */
export async function slideTo(target) {
  const tc = await cursorControls();
  const near = async () => {
    const { ui } = await volya.call("input_state");
    return [target[0] - ui[0], target[1] - ui[1]];
  };
  // Already there: no touch, which would be a tap.
  if (Math.hypot(...(await near())) < 2) return;
  const own = !dragFinger;
  const finger = dragFinger ?? { id: nextTouch(), at: trackpadSpot(tc) };
  if (own) touchCanvas("pointerdown", finger.id, finger.at);
  // UI units per CSS pixel of the finger at the fastest step's speed (8 px
  // each 25 ms), so no step overshoots.
  const perPx = (trackpadGain(8 / 0.025) * 768) / tc.trackpad_area[3];
  try {
    const started = performance.now();
    while (performance.now() - started < 20000) {
      const [dx, dy] = await near();
      const d = Math.hypot(dx, dy);
      if (d < 2) return;
      const k = Math.min(1, (8 * perPx) / d);
      finger.at = [finger.at[0] + (dx / perPx) * k, finger.at[1] + (dy / perPx) * k];
      touchCanvas("pointermove", finger.id, finger.at);
      await sleep(25);
    }
    const { ui } = await volya.call("input_state");
    throw new Error(`the slide took the cursor to ${ui}, not ${target}`);
  } finally {
    if (own) touchCanvas("pointerup", finger.id, finger.at);
  }
}

/** Presses (`pressed`) or releases a mouse button by trackpad emulation, or
 * the Menu button: "click" pressed taps, then touches again and holds (a
 * drag, slid by `slideTo`), released lifts; "right_click" (or
 * "right-click") pressed is a two-finger tap; "menu" is its button. */
export async function cursorButton(name, pressed) {
  const tc = await cursorControls();
  const key = name.replaceAll("-", "_");
  if (key === "menu") {
    const b = tc.buttons.find((btn) => btn.name === key);
    assert(b, "no Menu button");
    touchCanvas(pressed ? "pointerdown" : "pointerup", 90, rectCentre(b.rect));
    return;
  }
  const spot = trackpadSpot(tc);
  if (key === "right_click") {
    if (!pressed) return;
    const [a, b] = [nextTouch(), nextTouch()];
    const other = [spot[0] + 60, spot[1]];
    touchCanvas("pointerdown", a, spot);
    touchCanvas("pointerdown", b, other);
    touchCanvas("pointerup", a, spot);
    touchCanvas("pointerup", b, other);
    await sleep(TAP_DRAG_MS + 50);
    return;
  }
  assertEqual(key, "click", "a cursor button");
  if (pressed) {
    assert(!dragFinger, "the left button held already");
    // Past the double-click time of an earlier click.
    await sleep(300);
    const tap = nextTouch();
    touchCanvas("pointerdown", tap, spot);
    touchCanvas("pointerup", tap, spot);
    dragFinger = { id: nextTouch(), at: spot };
    touchCanvas("pointerdown", dragFinger.id, dragFinger.at);
  } else if (dragFinger) {
    touchCanvas("pointerup", dragFinger.id, dragFinger.at);
    dragFinger = null;
  }
}

/** Two fingers of trackpad emulation sliding `dy` CSS pixels vertically
 * (+ down) and lifted: the wheel (#1359), a step per 8.6 px, naturally
 * (fingers down are wheel up). */
export async function twoFingerSlide(dy) {
  const tc = await cursorControls();
  const [x, y] = trackpadSpot(tc);
  const fingers = [
    [nextTouch(), x],
    [nextTouch(), x + 60],
  ];
  for (const [id, fx] of fingers) touchCanvas("pointerdown", id, [fx, y]);
  for (let i = 1; i <= 5; i++) {
    for (const [id, fx] of fingers) touchCanvas("pointermove", id, [fx, y + (dy * i) / 5]);
    await sleep(20);
  }
  for (const [id, fx] of fingers) touchCanvas("pointerup", id, [fx, y + dy]);
}

/** Two fingers of trackpad emulation pinching about the surface's centre,
 * their distance apart (60 CSS px) multiplied by `ratio`, then lifted: the
 * picture's magnification (#1360). */
export async function pinch(ratio) {
  const tc = await cursorControls();
  const [x, y] = trackpadSpot(tc);
  const fingers = [
    [nextTouch(), -1],
    [nextTouch(), 1],
  ];
  const at = (side, gap) => [x + (side * gap) / 2, y];
  for (const [id, side] of fingers) touchCanvas("pointerdown", id, at(side, 60));
  for (let i = 1; i <= 5; i++) {
    const gap = 60 * (1 + ((ratio - 1) * i) / 5);
    for (const [id, side] of fingers) touchCanvas("pointermove", id, at(side, gap));
    await sleep(20);
  }
  for (const [id, side] of fingers) touchCanvas("pointerup", id, at(side, 60 * ratio));
}

/** A tap of trackpad emulation (one finger "click", two "right-click") or on
 * Menu ("menu"), past the double-click time of an earlier click, waiting
 * out the tap's wait for a drag: a click at the cursor. */
export async function tapClick(name = "click") {
  await sleep(300);
  const key = name.replaceAll("-", "_");
  if (key === "click") {
    const tc = await cursorControls();
    const id = nextTouch();
    touchCanvas("pointerdown", id, trackpadSpot(tc));
    touchCanvas("pointerup", id, trackpadSpot(tc));
    await sleep(TAP_DRAG_MS + 50);
    return;
  }
  await cursorButton(name, true);
  await cursorButton(name, false);
}
/** The in-game menu's item list (save-load-screens.md section 2). */
export const inGame = (s) => (s.phase === "level" ? s.menu?.menu : undefined);

/** Selects in-game menu item `name` with the arrow keys from where it is. */
export async function selectInGame(name) {
  const m = inGame(await state());
  const target = m.items.findIndex((i) => i.name === name);
  assert(target >= 0, `no ${name}`);
  for (let i = m.selected; i < target; i++) key("ArrowDown");
  for (let i = m.selected; i > target; i--) key("ArrowUp");
  await until((s) => inGame(s)?.selected === target, `${name} selected`);
}

/** Answers the box over the in-game menu by clicking `answer`. */
export async function answerBox(answer) {
  const box = (await until((s) => s.menu?.message, "the box")).menu.message;
  clickAt(centreOf(box.buttons.find((b) => b.answer === answer)));
}

/** From the level: the in-game menu, "Завершить игру", "Да": the title menu. */
export async function quitToTitle() {
  if (!inGame(await state())) key("Escape");
  await until((s) => inGame(s), "the in-game menu");
  await selectInGame("btn_quit_to_mm");
  key("Enter");
  await answerBox("yes");
  const menu = await until((s) => s.phase === "menu", "the title menu");
  await audioFlows("in the title menu after quitting");
  return menu;
}

/**
 * Where the AudioContext runs: over 1.5 s the audio worker mixes about as
 * much as plays, and the AudioWorklet plays nothing as silence for want of
 * it (#452: an iPhone's title menu went silent for 15 s after a quit). The
 * counts are the output ring's, read as they are: the audio worker reports
 * its own once a second of output, so over 1.5 s they moved by whole
 * seconds or by less, as other news came (measured, #1380).
 */
export async function audioFlows(where) {
  if (volya.audioState() !== "running") return;
  const before = await volya.call("level_stats");
  const started = performance.now();
  await sleep(1500);
  const after = await volya.call("level_stats");
  const seconds = (performance.now() - started) / 1000;
  // The ring's counts wrap at 2^32.
  const since = (k) => (after[k] - before[k]) >>> 0;
  const mixed = since("audio_written_frames") / after.audio_rate;
  const silent = since("audio_silent_frames");
  assert(mixed > seconds * 0.5, `audio ${where}: ${mixed.toFixed(2)} s mixed in ${seconds.toFixed(2)} s`);
  assertEqual(silent, 0, `audio ${where}: frames played as silence`);
}

/** From the title menu's main page: New game, the first difficulty. */
export async function newGame() {
  await pointAt(0);
  key("Enter");
  await until((s) => s.menu.list === "menu_new_game", "the difficulty page");
  key("Enter");
}

/**
 * This session's `engine.end` events in the diagnostic log as stored now
 * (not those waiting for the period's end).
 */
export async function storedEnds() {
  const { text } = await volya.call("diagnostic_log", { stored_only: true });
  const events = JSON.parse(text).traceEvents;
  const pid = events.findLast((e) => e.name === "session").pid;
  return events.filter((e) => e.pid === pid && e.name === "engine.end");
}

/**
 * Simulates the page being hidden or shown: the visibility the page reads,
 * then the event (a real hide needs the browser's own controls).
 */
export function setVisibility(state) {
  Object.defineProperty(document, "visibilityState", { value: state, configurable: true });
  Object.defineProperty(document, "hidden", { value: state === "hidden", configurable: true });
  document.dispatchEvent(new Event("visibilitychange"));
  if (state === "visible") {
    delete document.visibilityState;
    delete document.hidden;
  }
}

/** Opens the options screen from the title menu's main page. */
export async function openOptions() {
  // Its row follows the last-save item where the list has one.
  const i = (await until((s) => s.menu?.items, "the title menu")).menu.items.findIndex((m) => m.name === "btn_options");
  pointer("pointermove", row(i));
  await until((s) => s.menu?.selected === i && !s.menu.moving, `item ${i} at rest`, 3000);
  pointer("pointerdown", row(i), { button: 0, buttons: 1 });
  pointer("pointerup", row(i), { button: 0, buttons: 0 });
  return untilOptions(() => true, "the options screen");
}

/** A fresh touch's pointer id. */
export const nextTouch = () => ++touchId;

/** Reads the graphics the page has. */
export async function readGpu() {
  gpu = (await volya.status()).gpu;
}

/**
 * Imports what the game suites read from the installer (skipping when none
 * is served); in a kept profile only what it lacks. `fresh`: nothing was
 * imported before, so every file is written.
 */
export async function importGameData(fresh) {
  const response = await fetch(`${installerBase()}/index.json`);
  if (response.status === 404) skip("VOLYA_GOG_INSTALLER is unset");
  installer = await response.json();
  const exe = installer.find((f) => f.name.endsWith(".exe")).name;
  const bin = installer.find((f) => f.name.endsWith("-1.bin")).name;
  const started = performance.now();
  const result = await volya.importGame({ exe: source(exe), bin: source(bin), only: ONLY });
  if (fresh) assertEqual(result.status.written, ONLY.length, "files written");
  else assert(result.status.written >= ONLY.length, `${result.status.written} files written`);
  return `${(result.status.bytes / 2 ** 30).toFixed(2)} GiB in ${((performance.now() - started) / 1000).toFixed(1)} s`;
}

// How long after `launch` returns its first frame may take to start the
// logo sequence: one frame, but a machine shared with other suites has
// delayed it past 2 s (#809).
export const LOGOS_MS = 30000;

/**
 * Launches the game and skips its logos with Escape: the title menu. Returns
 * how long after `launch` returned the logo sequence started, in ms.
 */
export async function launchToMenu() {
  await volya.call("launch");
  const launched = performance.now();
  await until((s) => s.phase === "startup", "the logo sequence", LOGOS_MS);
  const started = performance.now() - launched;
  for (let item = 1; item <= 5; item++) {
    key("Escape");
    await until((s) => s.phase === "menu" || s.startup?.item === item, `item ${item}`);
  }
  await until((s) => s.phase === "menu", "the menu");
  await readRender();
  return started;
}

/**
 * From the title menu: a New Game's level, its intro skipped with Escape, or
 * with a tap (`tap`: the page has then seen touch).
 */
export async function enterLevel({ tap = false } = {}) {
  await newGame();
  await until((s) => s.phase === "level" && s.overlay_frames === 0, "the level", loadMs());
  if (tap) {
    const t = { pointerType: "touch", pointerId: nextTouch(), isPrimary: true, button: 0 };
    pointer("pointerdown", client(512, 384), { ...t, buttons: 1 });
    pointer("pointerup", client(512, 384), { ...t, buttons: 0 });
  } else key("Escape");
  await until((s) => s.phase === "level" && !s.intro && !s.menu, "the intro skipped");
}

/**
 * The start of a suite on the kept import: the installer's user settings
 * (a stored copy from an earlier run would not apply), what the game reads
 * imported where the profile lacks it, the diagnostic log on, the title
 * menu; with `level`, a New Game's level (`tap`: its intro skipped by touch).
 */
export function keptSetup({ level = false, tap = false } = {}) {
  const tests = {
    "imports what the game reads, where the kept profile lacks it": async () => {
      await readGpu();
      await volya.call("forget_user_config");
      return importGameData(false);
    },
    "the diagnostic log is on for the games that follow": async () => {
      needsGame();
      const status = await volya.call("diagnostic_log_status");
      assert(status.on, "not on");
    },
    "launches into the title menu": async () => {
      needsGame();
      await launchToMenu();
    },
  };
  if (level) {
    tests[`a New Game into the level, its intro skipped by ${tap ? "a tap" : "Escape"}`] = async () => {
      needsGame();
      await enterLevel({ tap });
    };
  }
  return tests;
}

/** The end of a suite on the kept import: the game ended, the user settings forgotten. */
export function keptTeardown() {
  return {
    "leaves the kept profile as it found it: the game ended, the user settings forgotten": async () => {
      if (!installer) return;
      if ((await state()).phase !== "none") {
        await volya.call("quit_game");
        await until((s) => s.phase === "none", "the game to end");
      }
      await volya.call("forget_user_config");
    },
  };
}
