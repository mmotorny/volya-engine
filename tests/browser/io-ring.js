// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// Page-thread shared-memory OPFS VFS measurement (#1261): imports the game
// archives needed by `l01_escape` (reusing Chrome's kept profile where
// present), releases the engine worker's OPFS handles, runs `l01_escape`
// loading directly on `Window` over `IoRing` → `static/io-worker.js`, and
// compares it with the identical load over `OpfsVfs` inside `engine-worker.js`.

import { assert, assertEqual } from "./harness.js";
import { importGameData, needsGame } from "./game.js";

const base = location.pathname.slice(0, location.pathname.indexOf("/__test/") + 1);

export const tests = {
  "imports what l01_escape reads, where the profile lacks it": async () => {
    await volya.call("forget_user_config");
    return importGameData(false);
  },

  "l01_escape over IoRing on Window vs OpfsVfs in worker": async () => {
    needsGame();
    // Release engine-worker.js's handles first so Safari's exclusive lock on
    // SyncAccessHandle is free for io-worker.js.
    await volya.call("unmount_game");

    const { default: init, io_ring_bench } = await import(`${base}pkg/volya_engine_web.js`);
    await init();
    const ring = JSON.parse(await io_ring_bench());
    assertEqual(ring.thread, "main", "IoRing ran on Window");
    assertEqual(ring.level_draws, 7782, "l01_escape draws");

    // Baseline on the identical workload over OpfsVfs inside engine-worker.js.
    const worker = await volya.call("opfs_vfs_bench");
    assertEqual(worker.level_draws, 7782, "OpfsVfs l01_escape draws");
    await volya.call("unmount_game");

    const lv = ring.l01_escape;
    const tot = ring.total;
    const fmt = (s) =>
      `${s.reads} reads, ${s.hits} hits (${s.hit_rate_pct.toFixed(1)}%), ` +
      `${s.wakes} wakes (${s.bytes_mib.toFixed(1)} MiB), ` +
      `spin ${s.spin_ms.toFixed(2)} ms (${s.us_per_wake.toFixed(1)} us/wake, ${s.notify_retries} retries), ` +
      `load ${s.load_ms.toFixed(1)} ms`;
    const report = { ring, worker };
    console.log(`io-ring ${JSON.stringify(report)}`);
    return (
      `IoRing Window mount ${ring.mount_ms.toFixed(1)} ms; ` +
      `l01_escape (${ring.textures_read} textures, ${(ring.texture_bytes / 2 ** 20).toFixed(1)} MiB): ${fmt(lv)} ` +
      `(stages ${ring.stages_ms.toFixed(1)} ms, textures ${ring.texture_read_ms.toFixed(1)} ms); ` +
      `startup+l01_escape: ${fmt(tot)}; ` +
      `OpfsVfs worker: mount ${worker.mount_ms.toFixed(1)} ms, startup ${worker.startup_ms.toFixed(1)} ms, ` +
      `l01_escape ${worker.l01_escape_ms.toFixed(1)} ms (stages ${worker.stages_ms.toFixed(1)} ms, ` +
      `textures ${worker.texture_read_ms.toFixed(1)} ms), total ${worker.total_ms.toFixed(1)} ms`
    );
  },
};
