// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/simshot -- [PATH]`: a screenshot of the test
//! simulator.

use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "\
Usage: bazel run //tools/simshot -- [PATH]

A screenshot of the test simulator (PNG; default: a new file in the system's
temporary directory). Prints its path.";

fn main() -> ExitCode {
    volya_engine_common::main(USAGE, |args| match args {
        [] => Some(volya_engine_common::e2e::screenshot(None).map(drop)),
        [path] => Some(volya_engine_common::e2e::screenshot(Some(Path::new(path))).map(drop)),
        _ => None,
    })
}
