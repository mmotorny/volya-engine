// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// Platform capabilities the web architecture relies on (#11, #1263, #1292).

import { assert, assertEqual } from "./harness.js";

/** Runs `op` in a fresh module worker and resolves with its result. */
function inWorker(op, extra = {}, transfer = []) {
  return new Promise((resolve, reject) => {
    const worker = new Worker(new URL("./platform-worker.js", import.meta.url), { type: "module" });
    const done = (fn, value) => {
      clearTimeout(timer);
      worker.terminate();
      fn(value);
    };
    const timer = setTimeout(() => done(reject, new Error(`${op}: timeout`)), 15000);
    worker.onmessage = ({ data }) =>
      data.error ? done(reject, new Error(data.error)) : done(resolve, data.ok);
    worker.onerror = (e) => {
      e.preventDefault();
      done(reject, new Error(`worker error: ${e.message}`));
    };
    worker.postMessage({ op, ...extra }, transfer);
  });
}

/** Standard base64 of `bytes`. */
function base64Of(bytes) {
  let binary = "";
  for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(binary);
}

export const tests = {
  "wasm runs in a module worker": async () => {
    const status = await inWorker("wasm");
    assertEqual(status.state, "ready", "state");
  },

  // The renderer's name says whether WebGL runs on the GPU (ANGLE over
  // Metal on the Mac) or in software (SwiftShader).
  "WebGL 2 renders on a page canvas": async () => {
    const el = document.createElement("canvas");
    el.width = el.height = 16;
    const gl = el.getContext("webgl2");
    assert(Boolean(gl), "no webgl2 context on canvas");
    gl.clearColor(1, 128 / 255, 0, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    const rgba = new Uint8Array(4);
    gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, rgba);
    const info = gl.getExtension("WEBGL_debug_renderer_info");
    const renderer = gl.getParameter(info ? info.UNMASKED_RENDERER_WEBGL : gl.RENDERER);
    const expected = [255, 128, 0, 255];
    assert(
      Array.from(rgba).every((v, i) => Math.abs(v - expected[i]) <= 2),
      `pixel ${rgba} != ${expected}`,
    );
    return renderer;
  },

  "engine canvas WebGL 2 context is opaque without antialias, depth or stencil": async () => {
    const status = await volya.status();
    assertEqual(status.gpu.state, "ready", "gpu.state");
    const gl = document.getElementById("view").getContext("webgl2");
    assert(Boolean(gl), "no webgl2 context on #view");
    const attrs = gl.getContextAttributes();
    assert(Boolean(attrs), "no context attributes on #view");
    assertEqual(attrs.alpha, false, "alpha");
    assertEqual(attrs.antialias, false, "antialias");
    assertEqual(attrs.depth, false, "depth");
    assertEqual(attrs.stencil, false, "stencil");
  },

  "engine OPFS VFS passes conformance and round-trip checks": async () => {
    const result = await volya.call("vfs_selftest");
    assertEqual(result.thread, "main", "thread");
    assert(result.reads > 0 && result.hits > 0 && result.wakes > 0, JSON.stringify(result));
    return `${result.reads} reads, ${result.hits} hits, ${result.wakes} wakes, ${result.spin_ms.toFixed(2)} ms spin`;
  },

  // Before any other world is made in the engine (the script runtime's
  // self-test makes some): the first scenario reads the values the library
  // loads with.
  "physics comparison's scenarios compute on the page thread as natively": async () => {
    // Each scenario of crates/volya-engine-odeharness against the native
    // arm64 build's output (//tests/odeharness:platform_references), bit for
    // bit.
    const names = await volya.call("physics_scenarios");
    const base = `${location.pathname.slice(0, location.pathname.indexOf("/__test/"))}/__test/reference/platform/odeharness/`;
    const differences = [];
    let words = 0;
    for (const [index, name] of names.entries()) {
      const response = await fetch(`${base}${name}.bin`);
      if (!response.ok) throw new Error(`${name}: no native output (//tests/odeharness:platform_references)`);
      const native = new Uint8Array(await response.arrayBuffer());
      const result = await volya.call("physics_scenario", { index, native_base64: base64Of(native) });
      words += result.words;
      if (result.difference) differences.push(`${name}: ${result.difference}`);
    }
    if (differences.length) throw new Error(differences.join("\n"));
    return `${names.length} scenarios, ${words} words identical`;
  },

  "physics solver steps a falling body as natively on the page thread": async () => {
    // physics::ode::fall_check: within 0.1 mm of the closed form at each
    // step; 10 - 19.62 * 0.01^2 * 100 * 101 / 2 at the last, and that
    // single-precision value (sent as its shortest decimal) the same as
    // natively (FALL_LAST_Y).
    const y = await volya.call("physics_selftest");
    assert(Math.abs(y - 0.0919) < 1e-4, `y ${y}`);
    assertEqual(Math.fround(y), Math.fround(0.091897085));
  },

  // After the physics comparison: its physics checks make worlds, which set
  // the library-wide values.
  "script runtime passes its self-test on the page thread": async () => {
    assertEqual(await volya.call("script_selftest"), "Lua 5.1 (alpha) + LuaJIT 1.0.3");
  },

  "OPFS sync access handle works in a worker": async () => {
    assertEqual(await inWorker("opfs"), "volya");
  },
};
