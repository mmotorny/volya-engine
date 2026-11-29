// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `suite TARGET SUITE SITE SITE_NEXT [REFERENCES]`: one browser suite on one target, what Bazel's
//! `//tests/browser:<suite>_<target>` runs (build/browser.bzl).

use std::process::ExitCode;

const USAGE: &str = "\
Usage: suite TARGET SUITE SITE SITE_NEXT [REFERENCES]
(Bazel's //tests/browser:<suite>_<target>)

One browser suite on one target, on the site SITE (and SITE_NEXT) with the
suites in VOLYA_TESTS, comparing with REFERENCES: the folder holding
<suite>/, or a file in it. Paths are runfiles paths.";

fn main() -> ExitCode {
    volya_engine_common::main(USAGE, |args| match args {
        [target, suite, site, next] => Some(volya_engine_common::e2e::suite(
            target, suite, site, next, None,
        )),
        [target, suite, site, next, references] => Some(volya_engine_common::e2e::suite(
            target,
            suite,
            site,
            next,
            Some(references),
        )),
        _ => None,
    })
}
