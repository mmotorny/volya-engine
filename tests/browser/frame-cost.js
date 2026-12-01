// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// The flat path's frame costs in a New Game's level (#1352), a report for
// `bazel run //tools/measure -- frame-cost`, comparable across builds: it
// reads only what the engine reported before and after it moved to the
// page thread. In each of ROUNDS rounds, after SETTLE_MS: WINDOW_MS standing
// still, then WINDOW_MS turning on the held right arrow, each window's
// engine frames from the `heap_log` op (intervals between their
// animation-frame times and the CPU time of each, on whichever thread runs
// the engine), the page's own animation-frame intervals and its long tasks
// (`longtask` entries, where the browser has them); then LATENCY presses of
// the right arrow, each timed from its keydown on the page to the first
// `menu_state` showing the view turned (polled as fast as a timer allows,
// so the figure includes up to a poll's wait); and LATENCY more, seen frame
// by frame (#1379): from keydown to the page's next animation frame, the
// number of the page's frames until the view shows turned (the state read in
// each, after the engine's own callback on the page thread), and to the
// page's first task after that frame.

import { assert } from "./harness.js";
import { keptSetup, keptTeardown, needsGame, sleep, state } from "./game.js";

const ROUNDS = 3;
const SETTLE_MS = 3000;
const WINDOW_MS = 10000;
const LATENCY = 30;

const quantile = (values, q) => {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))] ?? NaN;
};
const round = (v) => +v.toFixed(2);
const summary = (values) => ({
  n: values.length,
  p50: round(quantile(values, 0.5)),
  p90: round(quantile(values, 0.9)),
  p99: round(quantile(values, 0.99)),
  max: round(Math.max(...values)),
});

const press = (code, down) =>
  document.body.dispatchEvent(new KeyboardEvent(down ? "keydown" : "keyup", { code, bubbles: true, cancelable: true }));

// The page's next task, without a timer's clamping.
const channel = new MessageChannel();
const waiting = [];
channel.port1.onmessage = () => waiting.shift()?.();
const nextTask = () =>
  new Promise((resolve) => {
    waiting.push(resolve);
    channel.port2.postMessage(null);
  });

const longTasks = PerformanceObserver.supportedEntryTypes?.includes("longtask");

/** The page's animation-frame intervals and long tasks while `during` runs, with the engine's frames. */
async function measureWindow(during) {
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
      ? { n: tasks.length, ms: round(tasks.reduce((a, b) => a + b, 0)), max: round(Math.max(0, ...tasks)) }
      : null,
  };
}

/** Keydown to the first state showing the view turned, ms. */
async function latency() {
  const before = (await state()).level.yaw;
  await sleep(50 + Math.random() * 100);
  const start = performance.now();
  press("ArrowRight", true);
  try {
    for (;;) {
      const s = await state();
      if (s.level.yaw !== before) return performance.now() - start;
      assert(performance.now() - start < 5000, "the view did not turn in 5 s");
      await sleep(0);
    }
  } finally {
    press("ArrowRight", false);
  }
}

/**
 * The same press seen frame by frame: from keydown to the page's first
 * animation frame after it, and the number of the page's frames, the state
 * read in each (after the engine's own callback on the page thread), until
 * the view shows turned.
 */
async function framesToTurn() {
  const before = (await state()).level.yaw;
  await sleep(50 + Math.random() * 100);
  const start = performance.now();
  press("ArrowRight", true);
  try {
    return await new Promise((resolve, reject) => {
      let frames = 0;
      let first = null;
      let done = false;
      const tick = () => {
        if (done) return;
        const at = performance.now();
        const frame = ++frames;
        first ??= at - start;
        if (at - start > 5000) {
          done = true;
          reject(new Error("the view did not turn in 5 s"));
          return;
        }
        requestAnimationFrame(tick);
        state().then((s) => {
          if (done || s.level.yaw === before) return;
          done = true;
          const turned = performance.now() - start;
          nextTask().then(() => resolve({ first, frames: frame, turned, task: performance.now() - start }));
        }, reject);
      };
      requestAnimationFrame(tick);
    });
  } finally {
    press("ArrowRight", false);
  }
}

export const tests = {
  ...keptSetup({ level: true }),

  [`${ROUNDS} rounds in the level: frame intervals and CPU, the page's frames and long tasks, keydown to the view turned`]: async () => {
    needsGame();
    const rounds = [];
    for (let r = 0; r < ROUNDS; r++) {
      await sleep(SETTLE_MS);
      const still = await measureWindow(() => sleep(WINDOW_MS));
      const turning = await measureWindow(async () => {
        press("ArrowRight", true);
        try {
          await sleep(WINDOW_MS);
        } finally {
          press("ArrowRight", false);
        }
      });
      const latencies = [];
      for (let i = 0; i < LATENCY; i++) latencies.push(await latency());
      const framed = [];
      for (let i = 0; i < LATENCY; i++) framed.push(await framesToTurn());
      rounds.push({
        still,
        turning,
        input_to_frame: summary(latencies),
        to_next_frame: summary(framed.map((f) => f.first)),
        frames_to_turn: summary(framed.map((f) => f.frames)),
        framed_to_turn: summary(framed.map((f) => f.turned)),
        framed_to_task: summary(framed.map((f) => f.task)),
      });
    }
    const report = { long_tasks_observed: longTasks, rounds };
    console.log(`frame-cost ${JSON.stringify(report)}`);
    const line = (w) =>
      `interval p50 ${w.interval.p50}/p99 ${w.interval.p99}/max ${w.interval.max} ms, CPU p50 ${w.cpu.p50}/p99 ${w.cpu.p99}/max ${w.cpu.max} ms` +
      (w.long_tasks ? `, ${w.long_tasks.n} long tasks (${w.long_tasks.ms} ms)` : "");
    return (
      rounds
        .map(
          (r, i) =>
            `round ${i + 1}: still ${line(r.still)}; turning ${line(r.turning)}; ` +
            `keydown to turned p50 ${r.input_to_frame.p50}/p90 ${r.input_to_frame.p90}/max ${r.input_to_frame.max} ms, ` +
            `to the next frame p50 ${r.to_next_frame.p50}/p90 ${r.to_next_frame.p90} ms, ` +
            `frames to turned p50 ${r.frames_to_turn.p50}/p90 ${r.frames_to_turn.p90}/max ${r.frames_to_turn.max}, ` +
            `to the next task after it p50 ${r.framed_to_task.p50}/p90 ${r.framed_to_task.p90} ms`,
        )
        .join("; ") + `; ${JSON.stringify(report)}`
    );
  },

  ...keptTeardown(),
};
