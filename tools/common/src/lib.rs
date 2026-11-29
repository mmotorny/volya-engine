// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! What the tools share (docs/architecture/build.md, Commands): each is its
//! own package, `bazel run //tools/<tool>`, over this library: running
//! commands, the source tree and runfiles, the memory gate and the
//! Simulator lock, and the browser suites' runner.

mod common;
pub mod e2e;
pub mod machine;

use std::process::ExitCode;

pub use common::{Result, cmd, output, root, run, runfile, start, step};

/// A tool's `main`: under `bazel run`, paths given are the caller's
/// (commands still run in the workspace, [`cmd`]). `task` gets the
/// arguments and returns `None` when they aren't its own, which prints
/// `usage`, as `-h` and `--help` do. A Simulator's reaper ([`e2e::REAPER`])
/// is any tool that starts one. Errors are printed after the tool's name.
pub fn main(usage: &str, task: impl FnOnce(&[&str]) -> Option<Result>) -> ExitCode {
    common::start();
    let name = std::env::args()
        .next()
        .and_then(|arg0| {
            std::path::Path::new(&arg0)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
        })
        .unwrap_or_default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        [e2e::REAPER, holder, udid] => e2e::reap(holder, udid),
        ["-h" | "--help"] => {
            println!("{usage}");
            Ok(())
        }
        args => task(args)
            .unwrap_or_else(|| Err(format!("unknown arguments: {}\n\n{usage}", args.join(" ")))),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("\n{name}: {error}");
            ExitCode::FAILURE
        }
    }
}

/// A runfile whose path (`$(rootpath)`) Bazel passes in the environment
/// variable `var`: a build output a task consumes (its `data`).
pub fn data(var: &str) -> Result<std::path::PathBuf> {
    std::env::var_os(var)
        .map(|path| runfile(std::path::Path::new(&path)))
        .ok_or_else(|| format!("{var} is unset; run the task with `bazel run`"))
}
