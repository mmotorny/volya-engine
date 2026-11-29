// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/suites -- [BASE]`: the tests a diff triggers by
//! area (tests/areas.txt; docs/architecture/build.md, Test triggers).

mod areas;

use std::fs;
use std::process::ExitCode;

use volya_engine_common::{Result, cmd, output, root};

const USAGE: &str = "\
Usage: bazel run //tools/suites -- [BASE]

The tests the changes since BASE (default: the merge base with origin/main;
the working tree's included) trigger by area (tests/areas.txt), one per line,
for `bazel test`.";

fn main() -> ExitCode {
    volya_engine_common::main(USAGE, |args| match args {
        [] => Some(suites(None)),
        [base] => Some(suites(Some(base))),
        _ => None,
    })
}

/// Prints the targets the diff from BASE triggers.
fn suites(base: Option<&str>) -> Result {
    let text = fs::read_to_string(root().join(areas::FILE))
        .map_err(|e| format!("read {}: {e}", areas::FILE))?;
    let areas = areas::Areas::parse(&text)?;
    let base = match base {
        Some(base) => base.to_owned(),
        None => output(&mut cmd("git", &["merge-base", "HEAD", "origin/main"]))?
            .trim()
            .to_owned(),
    };
    // Both sides of a rename; then the files git doesn't track yet.
    let changed = output(&mut cmd(
        "git",
        &["diff", "--name-only", "--no-renames", &base, "--"],
    ))?;
    let untracked = output(&mut cmd(
        "git",
        &["ls-files", "--others", "--exclude-standard"],
    ))?;
    let paths: Vec<&str> = changed.lines().chain(untracked.lines()).collect();
    for target in areas.triggered(&paths) {
        println!("{target}");
    }
    Ok(())
}
