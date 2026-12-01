// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/d3d9probes:release`: publishes the Direct3D 9
//! probes' Windows runner (`//tests/d3d9probes:runner`, this tool's data).

use std::process::ExitCode;

const NOTES: &str = "The Direct3D 9 probes' Windows runner (tests/d3d9probes/, built by \
                     `//tests/d3d9probes:runner`). Steps: docs/testing.md, Direct3D 9 probes on \
                     real hardware.";

const USAGE: &str = "\
Usage: bazel run //tools/d3d9probes:release

Publish the Direct3D 9 probes' Windows runner zip as a GitHub release tagged
by its hash, unless it exists.";

fn main() -> ExitCode {
    volya_engine_common::main(USAGE, |args| {
        args.is_empty().then(|| {
            volya_engine_common::data("VOLYA_RUNNER").and_then(|zip| {
                volya_engine_winrunner::publish(&zip, "d3d9probes-", "d3d9probes.zip", NOTES)
            })
        })
    })
}
