// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/wincapture:print-plan`: prints the original's capture
//! on Windows' plan (the `:plan` target writes it into the runner).

use std::process::ExitCode;

const USAGE: &str = "\
Usage: bazel run //tools/wincapture:print-plan

Print the original's capture on Windows' plan (from tests/fidelity/views.rs).";

fn main() -> ExitCode {
    volya_engine_common::main(USAGE, |args| {
        args.is_empty().then(|| {
            print!("{}", volya_engine_wincapture::plan());
            Ok(())
        })
    })
}
