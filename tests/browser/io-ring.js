// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// Page-thread shared-memory OPFS VFS measurement (#1261, #1263): imports the
// game archives needed by `l01_escape` (reusing Chrome's kept profile where
// present) and measures startup + `l01_escape` New Game loading on the live
// page-thread engine (`Window`) over `IoRing` → `static/io-worker.js`.

import { assertEqual } from "./harness.js";
import { importGameData, needsGame } from "./game.js";

export const tests = {
  "imports what l01_escape reads, where the profile lacks it": async () => {
    await volya.call("forget_user_config");
    return importGameData(false);
  },

  "l01_escape over IoRing on Window": async () => {
    needsGame();
    const ring = await volya.call("io_ring_bench");
    assertEqual(ring.thread, "main", "IoRing ran on Window");
    assertEqual(ring.level_draws, 7782, "l01_escape draws");

    const lv = ring.l01_escape;
    const tot = ring.total;
    const fmt = (s) =>
      `${s.reads} reads, ${s.hits} hits (${s.hit_rate_pct.toFixed(1)}%), ` +
      `${s.wakes} wakes (${s.bytes_mib.toFixed(1)} MiB), ` +
      `spin ${s.spin_ms.toFixed(2)} ms (${s.us_per_wake.toFixed(1)} us/wake, ${s.notify_retries} retries), ` +
      `load ${s.load_ms.toFixed(1)} ms`;
    console.log(`io-ring ${JSON.stringify({ ring })}`);
    return (
      `IoRing Window mount ${ring.mount_ms.toFixed(1)} ms; ` +
      `l01_escape (${ring.textures_read} textures, ${(ring.texture_bytes / 2 ** 20).toFixed(1)} MiB): ${fmt(lv)} ` +
      `(stages ${ring.stages_ms.toFixed(1)} ms, textures ${ring.texture_read_ms.toFixed(1)} ms); ` +
      `startup+l01_escape: ${fmt(tot)}`
    );
  },
};
