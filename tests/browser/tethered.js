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

import { assert } from "./harness.js";
import {
  enterLevel,
  importGameData,
  launchToMenu,
  measureWindow,
  needsGame,
  press,
  readGpu,
  sleep,
  windowLine,
} from "./game.js";

const SETTLE_MS = 3000;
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
globalThis.volyaTethered = {
  /** Whether the lock is held, the tap target's centre in CSS pixels, the last request's error. */
  wakeLock: () => {
    const r = target.getBoundingClientRect();
    return { held: Boolean(lock && !lock.released), x: r.x + r.width / 2, y: r.y + r.height / 2, error };
  },
  release: () => lock?.release(),
};

export const tests = {
  "imports what a New Game reads from the Mac's installer": async () => {
    await readGpu();
    await volya.call("forget_user_config");
    return importGameData(true);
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
  "a fixed path through the level: each part's frame intervals and CPU": async () => {
    needsGame();
    await sleep(SETTLE_MS);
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
      parts.push({ part, ...figures });
    }
    const frames = parts.reduce((n, p) => n + p.interval.n, 0);
    assert(frames > 0, "no frames");
    const fps = (p) => (1000 / p.interval.p50).toFixed(1);
    return parts.map((p) => `${p.part}: ${fps(p)} fps median, ${windowLine(p)}`).join("; ") + `; ${JSON.stringify(parts)}`;
  },
  "ends the game": async () => {
    needsGame();
    await volya.call("quit_game");
  },
};
