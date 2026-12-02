// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// Page and engine runtime (`Window`, docs/architecture/web-platform.md): owns
// the DOM and input, loads and steps `volya-engine-web` directly on `<canvas
// id="view">`, and connects OPFS (`io-worker.js`) and audio (`audio-worker.js`).

import init, * as wasm from "./pkg/volya_engine_web.js";
import { blockZoom } from "./zoom.js";
import { startInput } from "./input.js";
import { createFullscreenOffer, fullScreenSupported } from "./fullscreen.js";
import { createTextEntry } from "./text-entry.js";
import { createConsoleEntry } from "./console-entry.js";
// Early: Chrome offers installing the app once, soon after load.
import "./install.js";
import { startUpdates, versionText } from "./update.js";
import * as diagnostics from "./diagnostics.js";
import * as logUpload from "./log-upload.js";
import * as wakeLock from "./wake-lock.js";
import { ensureIsolated } from "./isolation.js";
import { createRing, ringTarget } from "./audio-ring.js";
import { createXr } from "./xr.js";

// No browser zoom anywhere in the app, first (#345).
blockZoom();

// Installable app: offline start and updates (sw.js, update.js). Registered
// relative to this module so the scope is the app's base path.
const registration = navigator.serviceWorker?.register(new URL("./sw.js", import.meta.url)).catch((error) => {
  console.warn(`service worker: ${error.message}`);
});
const updates = navigator.serviceWorker ? startUpdates(registration) : null;
// OPFS shared-memory I/O and audio output need a cross-origin isolated page
// (isolation.js): one reload when that makes it so, before anything starts;
// otherwise the interface says so (game-ui.js).
const isolation = await ensureIsolated({ registered: registration });
if (isolation === "reloading") await new Promise(() => {});
const isolated = isolation === "isolated";

/** The engine's wasm exports once `startEngine()` initializes them. */
let engine = null;
/** The running engine's build id, stamped by `tools/site`. */
let engineBuild = null;
/** Whether the diagnostic log is on (`start` / `diagnostics_set`). */
let logging = false;

const message = (error) => String(error?.message ?? error);

const e = () => {
  if (!engine) throw new Error("the engine is not started");
  return engine;
};

/**
 * The engine's compiled wasm, once it is known to match the glue's build
 * (`tools/site` stamps both with one id): mixed, the glue would call exports
 * that aren't there.
 */
async function engineModule() {
  const module = await WebAssembly.compileStreaming(fetch(new URL("./pkg/volya_engine_web_bg.wasm", import.meta.url)));
  const [section] = WebAssembly.Module.customSections(module, "volya-engine-build");
  const id = section ? new TextDecoder().decode(section) : "none";
  if (id !== wasm.BUILD_ID) throw new Error(`the engine's code and wasm come from different builds (${wasm.BUILD_ID ?? "none"}, ${id})`);
  return module;
}

let flushing = null;
/** Asynchronously flushes dirty `IoRing` writes (`user.ltx`, game log) to OPFS. */
function flushDirty() {
  if (!engine?.io_has_dirty()) return Promise.resolve();
  flushing ??= (async () => {
    try {
      while (engine?.io_has_dirty()) await engine.io_flush();
    } finally {
      flushing = null;
    }
  })();
  return flushing;
}

let lastDiagPid = null;
/** Syncs `diagnostics.js` and crash-recovery tracking with the live wasm session. */
function syncDiagnosticsSession() {
  if (!engine) return;
  try {
    const raw = engine.diagnostics_current_session();
    const session = raw ? JSON.parse(raw) : null;
    diagnostics.setStatus(session ? { on: true, session } : { on: false, session: null });
    const nextPid = session?.pid ?? null;
    if (nextPid !== lastDiagPid) {
      lastDiagPid = nextPid;
      if (nextPid !== null) {
        if (audio) logAudioState(audio);
        xr?.relogProjectionLayer();
      }
    }
    const activePid = engine.diagnostics_active_game_session();
    if (Number.isInteger(activePid)) logUpload.noteActiveGameSession(activePid);
  } catch {
    // Session unavailable.
  }
}

/** Queues an automatic E2EE log upload if a gameplay session just ended. */
function checkEndedGameSession() {
  if (!engine) return;
  try {
    const endedPid = engine.diagnostics_take_ended_game_session();
    if (Number.isInteger(endedPid)) {
      void logUpload.queueSessionLog(endedPid, { flushBeforeRead: flushDirty, storedOnly: true, call });
    }
  } catch {
    // Engine unavailable.
  }
}

/**
 * Records how the engine ended in the diagnostic log (`engine.end`, on thread
 * `tid`: 1 for the page/engine thread, 2 for the audio worklet).
 */
function ended(reason, text, tid = 1, { flush = true } = {}) {
  try {
    engine?.diagnostics_end(reason, String(text), tid);
    if (flush) {
      void flushDirty();
      checkEndedGameSession();
    }
  } catch {
    // The engine can't record any more.
  }
}

const earlyDiag = [];
function handleDiag(data) {
  if (!engine) {
    earlyDiag.push(data);
    return;
  }
  if (data.type === "end") {
    ended(data.reason, data.message, 1);
    return;
  }
  if (!logging) return;
  try {
    if (data.kind === "event") engine.diagnostics_event(data.name, 1, JSON.stringify(data.args ?? {}));
    else if (data.kind === "metrics") engine.diagnostics_metrics(data.name, data.n, data.min, data.sum, data.max);
    else if (data.kind === "count") engine.diagnostics_count(data.name, data.n);
  } catch (error) {
    console.warn(`diagnostics: ${message(error)}`);
  }
}
diagnostics.connect(handleDiag);
// Uncaught errors on the page end the engine as far as anyone knows (#356).
addEventListener("error", (event) =>
  diagnostics.end("page_error", `${event.message} (${event.filename}:${event.lineno}:${event.colno})`),
);
addEventListener("unhandledrejection", (event) =>
  diagnostics.end("page_error", `unhandled rejection: ${event.reason?.stack ?? event.reason?.message ?? event.reason}`),
);

// Set once the canvas controls exist, below; capture starts off, and so do the
// level's controls.
let setCapture = () => {};
let setLevel = () => {};
let setTextField = () => {};
let setCursor = () => {};
let setConsole = () => {};
let setFullScreen = () => {};
/** Tells the engine whether the page is in full screen, or can't be. */
const reportFullScreen = () => {
  if (!engine) return;
  try {
    engine.full_screen(Boolean(document.fullscreenElement), fullScreenSupported());
  } catch (error) {
    console.warn(`full screen: ${message(error)}`);
  }
};

// The page's live audio context, once made (below), and its connection to
// the engine's mixer.
let audio = null;
let output = null;
/** Contexts holding the AudioWorklet's module (added once per context). */
const worklets = new WeakSet();
// Mixes on the output's schedule for the AudioWorklet, from the engine's
// commands (audio-worker.js); made with the first output (after `io-worker.js`
// has already mounted in `startEngine`, preserving sequential module-worker
// startup under WebKit bug 322883).
let audioWorker = null;
/** The port to the audio worker, once an output is connected. */
let audioPort = null;
/** Outputs connected so far, naming each to the audio worker. */
let outputs = 0;

/** Records the live AudioContext's state and latencies in the diagnostic log. */
function logAudioState(context) {
  const args = { state: context.state, sample_rate: context.sampleRate };
  if (Number.isFinite(context.baseLatency)) {
    args.base_latency_ms = Math.round(context.baseLatency * 1000 * 1000) / 1000;
  }
  if (Number.isFinite(context.outputLatency)) {
    args.output_latency_ms = Math.round(context.outputLatency * 1000 * 1000) / 1000;
  }
  diagnostics.event("AudioContext state", args);
}

/** Sends the audio worker the mixer's commands since the last time, and the files they play. */
function flushAudio() {
  if (!audioPort || !engine) return;
  const files = engine.audio_flush();
  if (files) for (const file of files) audioPort.postMessage(file, [file[1].buffer]);
}

/**
 * Connects an audio context (live or offline) to the engine's mixer: an
 * AudioWorklet playing what the audio worker mixes, which the engine drives,
 * all over the output's shared memory (audio-ring.js). Needs a cross-origin
 * isolated page.
 */
async function connectAudio(context) {
  await started;
  if (!worklets.has(context)) {
    await context.audioWorklet.addModule(new URL("./audio-worklet.js", import.meta.url));
    worklets.add(context);
  }
  const memory = createRing();
  const sampleRate = context.sampleRate;
  const target = ringTarget(sampleRate);
  const node = new AudioWorkletNode(context, "volya-output", {
    numberOfInputs: 0,
    outputChannelCount: [2],
    processorOptions: { memory, target },
  });
  // The processor failed (its constructor too; errors it caught it reports itself).
  node.onprocessorerror = () => ended("worklet_error", "the audio worklet's processor failed", 2);
  node.port.onmessage = ({ data: { error } }) => ended("worklet_error", error, 2);
  node.connect(context.destination);
  audioWorker ??= new Worker(new URL("./audio-worker.js", import.meta.url), { type: "module" });
  const link = new MessageChannel();
  // The audio worker measures the time between its services only while
  // the output is expected to run (#496).
  const id = ++outputs;
  const running = () => document.visibilityState === "visible" && context.state === "running";
  const tell = () => audioWorker?.postMessage({ type: "running", id, on: running() });
  context.addEventListener("statechange", tell);
  document.addEventListener("visibilitychange", tell);
  audioWorker.postMessage({ type: "connect", id, sampleRate, target, memory, engine: link.port1, running: running() }, [link.port1]);
  e().audio_init(sampleRate, memory);
  // One output: a replaced one gets nothing more.
  audioPort?.close();
  audioPort = link.port2;
  link.port2.onmessage = ({ data: report }) => {
    try {
      e().audio_report(report);
    } catch (error) {
      console.warn(`audio: ${message(error)}`);
    }
  };
  flushAudio();
  return node;
}

let capture = false;
let controls = 0;
let field = "";
let cursor = false;
let consoleOpen = false;
let consoleMenu = false;
let entry = null;
let consoleEntry = null;

/** Updates DOM shims when input capture, level controls, cursor, console, or text field changed. */
function syncCapture(afterFrame = false) {
  const on = e().input_capture();
  if (on !== capture) {
    capture = on;
    diagnostics.setInputCapture(on);
    setCapture(on);
    // The game runs while the engine has the input (#1442).
    wakeLock.setPlaying(on);
  }
  const bits = e().level_controls();
  if (bits !== controls) {
    controls = bits;
    setLevel({
      level: (bits & 1) !== 0,
      keys: (bits & 32) !== 0,
    });
  }
  const full = e().full_screen_request();
  if (full >= 0) setFullScreen(full === 1);
  const shown = e().cursor_shown();
  if (shown !== cursor) {
    cursor = shown;
    setCursor(shown);
  }
  const open = e().console_open();
  const menu = e().console_opens_over_menu();
  if (open !== consoleOpen || menu !== consoleMenu) {
    consoleOpen = open;
    consoleMenu = menu;
    setConsole({ open, menu });
  }
  const f = e().text_field();
  const focused = f ? f[4] === 1 : false;
  const key = f ? Array.from(f).join() : "";
  if (key !== field) {
    field = key;
    setTextField({
      rect: f ? Array.from(f.subarray(0, 4)) : null,
      focused,
      over: f ? f[5] === 1 : false,
    });
  }
  if (afterFrame) {
    consoleEntry?.afterFrame(open);
    entry?.afterFrame(focused);
  }
}

let hidden = false;
let scheduled = false;
let broken = false;
let xr = null;
/** Asks for the next animation frame unless one is queued, XR owns the loop, the page is hidden, or the engine broke. */
function schedule() {
  if (scheduled || hidden || broken || !engine || xr?.isActive()) return;
  scheduled = true;
  requestAnimationFrame(loop);
}

function loop(time) {
  scheduled = false;
  if (hidden || !engine || xr?.isActive()) return;
  try {
    if (capture) {
      forward.poll();
      diagnostics.flushFrameInput();
    }
    engine.frame(time);
    flushAudio();
    syncCapture(true);
    void flushDirty();
    checkEndedGameSession();
  } catch (error) {
    // A broken engine stops drawing; calls report their own errors.
    console.error(`frame: ${message(error)}`);
    broken = true;
    ended("engine_error", error?.stack ?? message(error), 1);
    return;
  }
  schedule();
}

/** Engine interface (docs/testing.md): runs `op` with `args` in the engine. */
async function call(op, args = {}) {
  await started;
  let result;
  let failed;
  try {
    result = JSON.parse(await e().call(op, JSON.stringify(args ?? {})));
    // Captures carry their pixels as base64 (gpu.rs, Capture), the logs their
    // archive (lib.rs, logs): handed over as bytes.
    for (const key of ["rgba", "zip", "bundle"]) {
      if (typeof result?.[`${key}_base64`] !== "string") continue;
      const text = atob(result[`${key}_base64`]);
      const bytes = new Uint8Array(text.length);
      for (let i = 0; i < text.length; i++) bytes[i] = text.charCodeAt(i);
      delete result[`${key}_base64`];
      result[key] = bytes;
    }
    if (op === "diagnostics_set") logging = Boolean(result?.on);
  } catch (error) {
    failed = error instanceof Error ? error : new Error(message(error));
  }
  // Flush audio and sync UI capture before resolving so callers immediately
  // observe sound commands and input capture state.
  flushAudio();
  try {
    syncCapture(false);
  } catch {
    // Capture stays as it was.
  }
  syncDiagnosticsSession();
  if (engine?.io_has_dirty()) await flushDirty();
  checkEndedGameSession();
  if (failed) throw failed;
  return result;
}

// Our design (#93): every browser throttles or suspends hidden pages, so the
// engine stops while the page is hidden (another tab, a minimised window, an
// app sent to the background): in a level the menu opens, the engine clock
// stands still, the frame loop idles and audio is suspended; the player
// resumes from the menu. `visibilitychange` is the one event every browser
// fires on all of these (documented, MDN); Chrome's `freeze` only ever follows
// it (documented, Page Lifecycle API) and `pagehide` closes OPFS handles anyway.
function applyEngineVisibility(nowHidden) {
  if (engine) {
    try {
      engine.visibility(nowHidden);
      flushAudio();
      syncCapture(false);
      void flushDirty();
    } catch (error) {
      console.warn(`visibility: ${message(error)}`);
    }
    schedule();
  }
  if (!audio) return;
  if (nowHidden) audio.suspend().catch(() => {});
  // Resume unconditionally: a suspend just requested may not show in `state`
  // yet. iOS may refuse without a gesture; the next gesture resumes it (below).
  else audio.resume().catch(() => {});
}

function visibilityChanged() {
  const docHidden = document.visibilityState === "hidden";
  // The engine records the end and flushes it (a hidden page may be ended
  // without notice); kept in localStorage too should the page close before
  // `io-worker.js` finishes flushing.
  if (docHidden) {
    syncDiagnosticsSession();
    diagnostics.keepEnd("page_hidden", "the page was hidden");
  } else diagnostics.forgetEnd();
  const effectiveHidden = docHidden || Boolean(xr?.isHidden());
  if (effectiveHidden === hidden && engine) {
    schedule();
    return;
  }
  hidden = effectiveHidden;
  applyEngineVisibility(hidden);
}
document.addEventListener("visibilitychange", visibilityChanged);

// `io-worker.js` holds OPFS file locks. Browsers keep left pages alive in the
// back-forward cache, which would keep those locks from the next page: close
// `io-worker.js` and `audio-worker.js` when the page hides, and reload if it
// is restored (#356).
addEventListener("pagehide", (event) => {
  const text = "the page was closed";
  syncDiagnosticsSession();
  // `persisted`: the page may be kept in the back-forward cache.
  diagnostics.event("pagehide", { persisted: event.persisted });
  diagnostics.keepEnd("page_closed", text);
  ended("page_closed", text, 1, { flush: false });
  engine?.io_close();
  audioWorker?.terminate();
});
addEventListener("pageshow", (event) => {
  diagnostics.event("pageshow", { persisted: event.persisted });
  if (!event.persisted) return;
  diagnostics.restoredReload();
  location.reload();
});

const view = document.getElementById("view");
view.addEventListener("webglcontextlost", () => queueMicrotask(checkEndedGameSession));
function applyViewportToEngine(box) {
  if (!engine || !box) return;
  const { width, height, dpr, turned, insets, vv } = box;
  engine.set_viewport(
    width,
    height,
    dpr,
    turned,
    insets.top,
    insets.right,
    insets.bottom,
    insets.left,
    vv !== null,
    vv ? vv.left : 0,
    vv ? vv.top : 0,
    vv ? vv.width : 0,
    vv ? vv.height : 0,
  );
}

globalThis.volya = {
  call,
  get xr() {
    return xr;
  },
  status: () => call("status"),
  connectAudio,
  audioState: () => audio?.state,
  diagnostics,
  logUpload,
  wakeLock,
  updates,
  get engineBuild() {
    return engineBuild;
  },
};

// Input goes to the engine only while it owns the screen (input.js); the
// page's own interface hides meanwhile.
const send = (event) => {
  if (!engine) return;
  try {
    engine.input(event);
  } catch (error) {
    console.warn(`input: ${message(error)}`);
  }
};
// Unseen `<input>` shims for the save screen's name field (#94) and the
// console (#642), focused inside the tap gesture that activates them.
entry = createTextEntry(send);
const forward = startInput(() => view, send, {
  pollExternally: true,
  onTouchPointer: (id, kind, phase, x, y, time, isPrimary) =>
    engine ? engine.touch_pointer(id, kind, phase, x, y, time, isPrimary) : 0,
  onTouchEnd: () => (engine ? engine.touch_end() : false),
  onFocusText: () => entry.click(),
  onFocusConsole: () => consoleEntry?.raise(),
  onViewportChange: applyViewportToEngine,
});
consoleEntry = createConsoleEntry(forward.consoleKeys, {
  onFocusChange: (focused) => {
    forward.setConsoleFocused(focused);
    if (!engine) return;
    try {
      engine.set_console_focused(focused);
    } catch (error) {
      console.warn(`console focus: ${message(error)}`);
    }
  },
});
const resized = () => {
  forward.syncViewport();
};
xr = createXr({
  getEngine: () => engine,
  send,
  setXrInputActive: (on) => forward.setXrActive(on),
  releaseFlatInput: () => forward.releaseAll(),
  afterFrame: () => {
    flushAudio();
    syncCapture(true);
    void flushDirty();
    checkEndedGameSession();
  },
  onVisibilityChange: (xrHidden) => {
    const effective = document.visibilityState === "hidden" || xrHidden;
    if (effective !== hidden) {
      hidden = effective;
      applyEngineVisibility(hidden);
    }
  },
  onSessionEnded: ({ wasHidden }) => {
    resized();
    const docHidden = document.visibilityState === "hidden";
    hidden = docHidden;
    if (engine) {
      try {
        if (wasHidden) {
          if (!docHidden) applyEngineVisibility(false);
        } else if ((engine.level_controls() & 1) !== 0) {
          // Headset-initiated exit over a live level: open the pause menu and
          // leave the canvas frame loop live when the page is visible.
          engine.visibility(true);
          if (!docHidden) engine.visibility(false);
          flushAudio();
          syncCapture(false);
          void flushDirty();
        }
      } catch (error) {
        console.warn(`xr end: ${message(error)}`);
      }
    }
    schedule();
  },
  onFrameError: (error) => {
    console.error(`xr frame: ${message(error)}`);
    broken = true;
    ended("engine_error", error?.stack ?? message(error), 1);
    void xr.exit();
  },
});
setCursor = (shown) => {
  forward.setCursor(shown);
};
setConsole = (state) => {
  forward.setConsole(state.open);
  consoleEntry.update(state);
};
// Full screen with Keyboard Lock, offered in the level (#85).
const offer = createFullscreenOffer(() => call("bound_keys"));
document.body.append(consoleEntry.element, offer.element, entry.element);
setTextField = (f) => entry.update(f);
// The options screen's full screen (`rs_fullscreen`) is the page's.
setFullScreen = (on) => offer.setFullScreen(on, reportFullScreen);
document.addEventListener("fullscreenchange", reportFullScreen);
setCapture = (on) => {
  forward.setCapture(on);
  consoleEntry.setCapture(on);
  document.querySelector("main").hidden = on;
  if (!on) {
    offer.leave();
    void xr?.exit();
  }
};
setLevel = (c) => {
  forward.setLevel(c.level, c.keys);
  offer.update(c);
};

/** Loads `volya-engine-web` on `Window`, mounts `IoRing` and WebGL 2 on `<canvas id="view">`. */
async function startEngine() {
  await init({ module_or_path: await engineModule() });
  logUpload.connect(wasm.encode_log_envelope);
  engineBuild = wasm.BUILD_ID;
  const diagEnabled = diagnostics.enabled();
  const diagStatus = JSON.parse(
    await wasm.start(
      view,
      JSON.stringify({
        on: diagEnabled,
        session: diagEnabled ? diagnostics.session() : null,
        previous_end: diagEnabled ? diagnostics.takeKeptEnd() : null,
      }),
    ),
  );
  engine = wasm;
  engine.set_coarse_pointer(matchMedia("(pointer: coarse)").matches);
  engine.set_console_focused(consoleEntry.isFocused());
  xr?.syncEyeHeight();
  xr?.syncRenderScale();
  logging = Boolean(diagStatus?.on);
  lastDiagPid = diagStatus?.on ? (diagStatus.session?.pid ?? null) : null;
  diagnostics.setStatus(diagStatus);
  for (const item of earlyDiag.splice(0)) handleDiag(item);
  reportFullScreen();
  if (document.visibilityState === "hidden") visibilityChanged();
  resized();
  schedule();
}

const started = startEngine();
// devicePixelRatio changes alone (e.g. moving to another display) resize nothing.
(function watchPixelRatio() {
  matchMedia(`(resolution: ${devicePixelRatio}dppx)`).addEventListener(
    "change",
    () => {
      resized();
      watchPixelRatio();
    },
    { once: true },
  );
})();

const status = document.getElementById("status");
try {
  await started;
  void logUpload.recoverAndFlush({ call, flushBeforeRead: flushDirty });
  // One version: the build's time and commit (docs/architecture/web-platform.md).
  const name = `Volya Engine · ${versionText()}`;
  // Missing graphics is explained in the page itself (game-ui.js).
  status.textContent = name;
  status.dataset.text = status.textContent;
  status.dataset.state = "ready";
  // Browsers start audio suspended until a user gesture (iOS especially).
  audio = new AudioContext({ latencyHint: "interactive" });
  logAudioState(audio);
  audio.addEventListener("statechange", () => logAudioState(audio));
  // Made while hidden: suspended until shown.
  if (document.visibilityState === "hidden") audio.suspend().catch(() => {});
  // Not isolated, nothing plays: the interface says so before anything else.
  if (isolated) output = await connectAudio(audio);
  const resume = () => document.visibilityState === "visible" && !xr?.isHidden() && audio.state !== "running" && audio.resume();
  for (const event of ["pointerdown", "keydown", "touchend"]) addEventListener(event, resume);
  // Keep screen on while playing, where the player turned it on (#1437, #1442).
  wakeLock.startWakeLock();
  await import("./game-ui.js").then((ui) => ui.start(call, updates, { isolated }));
} catch (error) {
  // The same panel as the interface's other problems, drawn without the engine.
  status.textContent = `Volya Engine · ${versionText()}`;
  status.dataset.state = "ready";
  await import("./game-ui.js")
    .then((ui) => ui.showProblem(error))
    .catch(() => {
      status.textContent = `Failed to start: ${error.message}`;
      status.dataset.state = "error";
    });
  throw error;
}
