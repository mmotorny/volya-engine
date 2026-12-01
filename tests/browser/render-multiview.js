// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// The render suite's single-pass multiview check, in Chrome on ANGLE's
// SwiftShader backend (tools/suite's CHROME_FLAGS): the only desktop Chrome
// configuration on macOS whose WebGL 2 exposes `OVR_multiview2`, where the
// render suite, on ANGLE Metal, skips the check (docs/architecture/vr.md,
// #1355). A skip here is a failure: the check must draw.

import { assert, assertEqual } from "./harness.js";

const CHECK = "single-pass multiview matches two-pass and halves world draws";

export const tests = {
  "graphics are up": async () => {
    const { gpu } = await volya.status();
    assertEqual(gpu.state, "ready", `graphics: ${gpu.message}`);
    return `${gpu.format}, textures ${gpu.textures}`;
  },

  [`render check: ${CHECK}`]: async () => {
    const checks = await volya.call("render_selftest");
    assert(checks.includes(CHECK), `no check named "${CHECK}"`);
    const result = await volya.call("render_selftest", { check: CHECK });
    assert(!result.skip, `skipped: ${result.skip}`);
    return result.note;
  },
};
