// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/wait-memory`: returns once memory pressure is
//! normal (AGENTS.md: before any build or test).

use std::process::ExitCode;

const USAGE: &str = "\
Usage: bazel run //tools/wait-memory

Return once memory pressure is normal (run before heavy work).";

fn main() -> ExitCode {
    volya_engine_common::main(USAGE, |args| {
        args.is_empty()
            .then(volya_engine_common::machine::wait_memory)
    })
}
