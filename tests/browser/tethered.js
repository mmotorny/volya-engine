// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// A tethered iPhone's driven session (`bazel run //tools/iphone`, #1390;
// docs/architecture/web-platform.md, Tethered iPhone): the session's store
// starts empty, so it imports what a New Game reads from the Mac's
// installer, timed, then starts a New Game and runs a fixed path through
// the level (standing, turning, walking on held keys), each part's frames
// reported. It runs as any suite page does (in Chrome too, by hand).
//
// The screen's wake lock needs a user activation: the tool taps the target
// this page puts at the middle of its right edge, clear of the status bar
// (a WebDriver touch tap, whose `touchend` carries one; the page's first
// tap may come without it) until `volyaTethered.wakeLock()` says it is
// held, and again after a reload, which drops it. Taps on the target go no
// further, so the game sees none.
//
// In the level the page waits for the tool twice (`stage` in
// `volyaTethered.wakeLock()`): at "level" for `go({console})`, the console
// lines to type before the path (settings changed as a player would, then
// the video restart), and at "path" for `start()`, sent once the tool
// records the GPU's trace (#1391); "path done" when the path ends. A page
// without the tool goes on after 5 minutes (xctrace can take minutes to
// start). After the path it records each frame's WebGL passes for a
// second, the order the GPU's render commands follow.

import { assert } from "./harness.js";
import {
  enterLevel,
  importGameData,
  key,
  launchToMenu,
  measureWindow,
  needsGame,
  press,
  readGpu,
  sleep,
  until,
  windowLine,
} from "./game.js";

const SETTLE_MS = 3000;
/** Less than the store holds once a New Game's files are imported (3.59 GiB). */
const IMPORTED_BYTES = 2 ** 30;
/** How long the page waits for the tool at each stage. */
const TOOL_MS = 300000;
/** How long each frame's WebGL passes are recorded. */
const PASSES_MS = 1000;
/** Longer than the tool takes to see a stage (it looks every 2 s). */
const STOP_MS = 3000;
/** The path: each part a key held (or none) for a time, in order. */
const PATH = [
  { part: "standing", key: null, ms: 8000 },
  { part: "turning right", key: "ArrowRight", ms: 8000 },
  { part: "walking forward", key: "KeyW", ms: 6000 },
  { part: "turning left", key: "ArrowLeft", ms: 8000 },
  { part: "walking back", key: "KeyS", ms: 6000 },
];

const target = document.createElement("div");
target.id = "wake-lock-target";
target.style.cssText = "position:fixed;top:50%;margin-top:-24px;right:env(safe-area-inset-right, 0px);width:48px;height:48px;z-index:2147483647";
document.body.append(target);
let lock = null;
let error = null;
// Only the tap's end has its default prevented: with its start's prevented
// too, no tap took the lock (`NotAllowedError`; measured, iOS 27.2).
for (const type of ["touchstart", "touchmove", "pointerdown", "pointerup", "pointermove", "mousedown", "mouseup", "click"]) {
  target.addEventListener(type, (event) => event.stopPropagation());
}
target.addEventListener("touchend", (event) => {
  event.stopPropagation();
  event.preventDefault();
  if (lock && !lock.released) return;
  navigator.wakeLock?.request("screen").then(
    (l) => {
      lock = l;
      error = null;
    },
    (e) => {
      error = String(e);
    },
  );
});

/** The stage the page is at for the tool, and the answer it waits for. */
let stage = null;
let answer = null;
/** Waits at stage `name` for the tool's answer (null after `TOOL_MS`). */
function waitFor(name) {
  stage = name;
  return new Promise((resolve) => {
    const timer = setTimeout(() => resolve(null), TOOL_MS);
    answer = (value) => {
      clearTimeout(timer);
      resolve(value);
      return true;
    };
  }).finally(() => {
    answer = null;
  });
}
globalThis.volyaTethered = {
  /** Whether the lock is held, the tap target's centre in CSS pixels, the last request's error; the page's stage. */
  wakeLock: () => {
    const r = target.getBoundingClientRect();
    return { held: Boolean(lock && !lock.released), x: r.x + r.width / 2, y: r.y + r.height / 2, error, stage };
  },
  release: () => lock?.release(),
  /** At "level": the console lines to type before the path; whether it was waiting. */
  go: (options) => (stage === "level" && answer?.(options ?? {})) || false,
  /** At "path": the path starts; whether it was waiting. */
  start: () => (stage === "path" && answer?.(true)) || false,
};

/** Types `line` into the open console (Insert pastes it) and runs it. */
async function typeLine(line) {
  const clipboard = Object.getOwnPropertyDescriptor(Navigator.prototype, "clipboard");
  Object.defineProperty(navigator, "clipboard", { value: { readText: async () => line }, configurable: true });
  try {
    key("Insert");
    await until((s) => s.console.line === line.toLowerCase(), `${line} in the console`);
  } finally {
    delete navigator.clipboard;
    if (clipboard) Object.defineProperty(Navigator.prototype, "clipboard", clipboard);
  }
  key("Enter");
  await until((s) => s.console.line === "", `${line} run`);
}

/**
 * Each frame's WebGL passes for `ms`: per animation frame, the draw
 * framebuffer's passes in order, each its target (`canvas` or a
 * framebuffer's number) and viewport, clears and draws, and the uploads,
 * copies and reads in it that may end a Metal render encoder. Wraps
 * WebGL 2's methods meanwhile.
 */
async function framePasses(ms) {
  const p = WebGL2RenderingContext.prototype;
  const originals = {};
  const ids = new WeakMap();
  let next = 1;
  const frames = [];
  let frame = null;
  let pass = null;
  const passFor = (gl) => {
    if (!pass) {
      const fb = originals.getParameter.call(gl, gl.DRAW_FRAMEBUFFER_BINDING);
      if (fb && !ids.has(fb)) ids.set(fb, next++);
      const [, , w, h] = originals.getParameter.call(gl, gl.VIEWPORT);
      pass = { target: fb ? `fb${ids.get(fb)}` : "canvas", viewport: `${w}x${h}`, clears: 0, draws: 0, other: {}, order: "" };
      frame?.push(pass);
    }
    return pass;
  };
  // The pass's calls in order, run-length coded: C clear, D draw, U buffer
  // upload, T texture upload or copy, I invalidate, B blit, R read, F
  // flush or fence, M mipmaps (`C1D12U1D278I1`).
  const note = (pass, code) => {
    const last = pass.order.match(/([A-Z])(\d+)$/);
    if (last?.[1] === code) pass.order = pass.order.slice(0, -last[2].length) + (Number(last[2]) + 1);
    else pass.order += `${code}1`;
  };
  const codes = {
    bufferData: "U",
    bufferSubData: "U",
    texImage2D: "T",
    texSubImage2D: "T",
    texImage3D: "T",
    texSubImage3D: "T",
    compressedTexSubImage2D: "T",
    copyTexSubImage2D: "T",
    blitFramebuffer: "B",
    readPixels: "R",
    generateMipmap: "M",
    invalidateFramebuffer: "I",
    flush: "F",
    fenceSync: "F",
  };
  const wrap = (name, f) => {
    const original = p[name];
    originals[name] = original;
    p[name] = function (...args) {
      f(this, args);
      return original.apply(this, args);
    };
  };
  originals.getParameter = p.getParameter;
  wrap("bindFramebuffer", (gl, [target]) => {
    if (target !== gl.READ_FRAMEBUFFER) pass = null;
  });
  for (const name of ["clear", "clearBufferfv"]) {
    wrap(name, (gl) => {
      const p = passFor(gl);
      p.clears++;
      note(p, "C");
    });
  }
  // Not `WEBGL_multi_draw`'s draws, which are the extension's methods.
  for (const name of ["drawArrays", "drawElements", "drawArraysInstanced", "drawElementsInstanced", "drawRangeElements"]) {
    wrap(name, (gl) => {
      const p = passFor(gl);
      p.draws++;
      note(p, "D");
    });
  }
  // A call before the pass's first draw opens it too.
  for (const [name, code] of Object.entries(codes)) {
    wrap(name, (gl) => {
      const p = passFor(gl);
      p.other[name] = (p.other[name] ?? 0) + 1;
      note(p, code);
    });
  }
  let running = true;
  const tick = () => {
    frame = [];
    frames.push(frame);
    pass = null;
    if (running) requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
  try {
    await sleep(ms);
  } finally {
    running = false;
    for (const [name, f] of Object.entries(originals)) p[name] = f;
  }
  // The first and last frames may be partial.
  return frames.slice(1, -1).filter((f) => f.length);
}

export const tests = {
  "imports what a New Game reads from the Mac's installer": async () => {
    await readGpu();
    await volya.call("forget_user_config");
    // The session's first load imports; later ones (the tool's runs, the
    // store the origin's) find the game and import only what it lacks.
    const { usage } = await navigator.storage.estimate();
    return importGameData(usage < IMPORTED_BYTES);
  },
  "launches into the title menu": async () => {
    needsGame();
    await launchToMenu();
  },
  "a New Game into the level, its intro skipped": async () => {
    needsGame();
    const started = performance.now();
    await enterLevel();
    return `${((performance.now() - started) / 1000).toFixed(1)} s from New Game to the level`;
  },
  "a fixed path through the level: each part's frame intervals, CPU and GPU done": async () => {
    needsGame();
    const options = await waitFor("level");
    const lines = options?.console ?? [];
    if (lines.length) {
      key("Backquote");
      await until((s) => s.console.open, "the console open");
      for (const line of lines) await typeLine(line);
      key("Escape");
      await until((s) => !s.console.open, "the console closed");
    }
    const render = JSON.stringify((await volya.status()).render);
    await sleep(SETTLE_MS);
    await waitFor("path");
    const parts = [];
    for (const { part, key, ms } of PATH) {
      const figures = await measureWindow(async () => {
        if (key) press(key, true);
        try {
          await sleep(ms);
        } finally {
          if (key) press(key, false);
        }
      });
      // The latest frames' mean from submission to the GPU done.
      const done = (await volya.call("level_stats")).gpu_done_ms;
      parts.push({ part, ...figures, gpu_done_ms: done == null ? null : Math.round(done * 10) / 10 });
    }
    stage = "path done";
    const frames = parts.reduce((n, p) => n + p.interval.n, 0);
    assert(frames > 0, "no frames");
    const fps = (p) => (1000 / p.interval.p50).toFixed(1);
    const done = (p) => (p.gpu_done_ms == null ? "" : `, GPU done ${p.gpu_done_ms} ms`);
    const settings = lines.length ? `${lines.join(", ")}; ` : "";
    return (
      `${settings}drawn at ${render}; ` +
      parts.map((p) => `${p.part}: ${fps(p)} fps median, ${windowLine(p)}${done(p)}`).join("; ") +
      `; ${JSON.stringify(parts)}`
    );
  },
  "each frame's WebGL passes in order": async () => {
    needsGame();
    // After the tool's next look at the stage, which stops its trace: the
    // recording's methods cost time.
    await sleep(STOP_MS);
    const frames = await framePasses(PASSES_MS);
    assert(frames.length > 0, "no frames");
    // Each distinct sequence of passes, with how many frames had it.
    const shapes = new Map();
    for (const f of frames) {
      const shape = JSON.stringify(f.map(({ target, viewport, order }) => [target, viewport, order.replace(/\d+/g, "")]));
      const seen = shapes.get(shape) ?? { frames: 0, passes: f };
      seen.frames++;
      shapes.set(shape, seen);
    }
    return JSON.stringify([...shapes.values()].sort((a, b) => b.frames - a.frames));
  },
  "ends the game": async () => {
    needsGame();
    await volya.call("quit_game");
  },
};
