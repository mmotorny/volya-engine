// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/d3d9probes:odeharness-release`: publishes the physics
//! library comparison's Windows runner (`//tests/odeharness:runner`, this
//! tool's data).

use std::process::ExitCode;

const NOTES: &str = "The physics library comparison's Windows runner (tests/odeharness/, \
                     built by `//tests/odeharness:runner`). Steps: docs/testing.md, The \
                     physics library against the shipped one.";

const USAGE: &str = "\
Usage: bazel run //tools/d3d9probes:odeharness-release

Publish the physics library comparison's Windows runner zip (tests/odeharness)
as a GitHub release tagged by its hash, unless it exists.";

fn main() -> ExitCode {
    volya_engine_common::main(USAGE, |args| {
        args.is_empty().then(|| {
            volya_engine_common::data("VOLYA_RUNNER").and_then(|zip| {
                volya_engine_winrunner::publish(&zip, "odeharness-", "odeharness.zip", NOTES)
            })
        })
    })
}
