// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The Windows runners' build actions (`run_binary` actions in
//! `tests/d3d9probes`, `tests/odeharness` and `tools/wincapture`).
//!
//! - `build CLANG OUT SRC...`: `d3d9probes.exe` compiled with llvm-mingw's
//!   `CLANG`, into `OUT`.
//! - `build-odeharness CLANG OUT SRC...`: `odeharness.exe`, likewise.
//! - `zip OUT FILE... [--under FOLDER FILE...]...`: the files in a zip, a
//!   Windows runner.
//! - `references OUT FILE...`: the comparison suite's references, real
//!   hardware's results.

use std::path::Path;
use std::process::ExitCode;

use volya_engine_winrunner as winrunner;

fn main() -> ExitCode {
    volya_engine_common::start();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["build", clang, out, sources @ ..] if !sources.is_empty() => {
            winrunner::build(Path::new(clang), Path::new(out), sources)
        }
        ["build-odeharness", clang, out, sources @ ..] if !sources.is_empty() => {
            winrunner::build_odeharness(Path::new(clang), Path::new(out), sources)
        }
        ["zip", out, files @ ..] if !files.is_empty() => winrunner::zip(Path::new(out), files),
        ["references", out, files @ ..] => winrunner::references(Path::new(out), files),
        _ => Err("usage: winrunner-action build CLANG OUT SRC... \
                  | build-odeharness CLANG OUT SRC... | zip OUT FILE... [--under FOLDER FILE...]... \
                  | references OUT FILE..."
            .into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("winrunner-action: {error}");
            ExitCode::FAILURE
        }
    }
}
