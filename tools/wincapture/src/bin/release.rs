// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/wincapture:release`: publishes the original's capture
//! on Windows (`//tools/wincapture:runner`, this tool's data).

use std::process::ExitCode;

const USAGE: &str = "\
Usage: bazel run //tools/wincapture:release

Publish the original's capture on Windows (tools/wincapture) as a GitHub
release tagged by its hash, unless it exists.";

fn main() -> ExitCode {
    volya_engine_common::main(USAGE, |args| {
        args.is_empty().then(|| {
            volya_engine_common::data("VOLYA_RUNNER")
                .and_then(|zip| volya_engine_wincapture::release(&zip))
        })
    })
}
