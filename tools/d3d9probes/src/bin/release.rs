// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/d3d9probes:release`: publishes the Direct3D 9
//! probes' Windows runner (`//tests/d3d9probes:runner`, this tool's data).

use std::process::ExitCode;

const USAGE: &str = "\
Usage: bazel run //tools/d3d9probes:release

Publish the Direct3D 9 probes' Windows runner zip as a GitHub release tagged
by its hash, unless it exists.";

fn main() -> ExitCode {
    volya_engine_common::main(USAGE, |args| {
        args.is_empty().then(|| {
            volya_engine_common::data("VOLYA_RUNNER")
                .and_then(|zip| volya_engine_d3d9probes::release(&zip))
        })
    })
}
