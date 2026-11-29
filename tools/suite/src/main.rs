// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `suite TARGET SUITE`: one browser suite on one target, what Bazel's
//! `//tests/browser:<suite>_<target>` runs (build/browser.bzl).

use std::process::ExitCode;

const USAGE: &str = "\
Usage: suite TARGET SUITE (Bazel's //tests/browser:<suite>_<target>)

One browser suite on one target, on the site VOLYA_SITE (and VOLYA_SITE_NEXT)
with the suites in VOLYA_TESTS.";

fn main() -> ExitCode {
    volya_engine_common::main(USAGE, |args| match args {
        [target, suite] => Some(volya_engine_common::e2e::suite(target, suite)),
        _ => None,
    })
}
