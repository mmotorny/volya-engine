// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/sim -- STEP...`: real touches in the iOS
//! Simulator (tools/simdriver).

use std::process::ExitCode;

const USAGE: &str = "\
Usage: bazel run //tools/sim -- STEP...

Real touches in the iOS Simulator (tools/simdriver): runs the steps, e.g.
'open URL' 'tap-text Play' 'screenshot out.png'.";

fn main() -> ExitCode {
    volya_engine_common::main(USAGE, |steps| {
        (!steps.is_empty()).then(|| volya_engine_common::e2e::sim(steps))
    })
}
