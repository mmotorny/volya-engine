// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/simrec -- PATH SECONDS`: records the test
//! simulator's screen.

use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

const USAGE: &str = "\
Usage: bazel run //tools/simrec -- PATH SECONDS

Records the test simulator's screen for SECONDS (H.264). VOLYA_SIM_MEDIA=DIR
(--test_env) records every iphone suite and screenshots its end into DIR.";

fn main() -> ExitCode {
    volya_engine_common::main(USAGE, |args| match args {
        [path, seconds] => Some(
            seconds
                .parse::<f64>()
                .map_err(|e| format!("seconds: {e}"))
                .and_then(|s| {
                    volya_engine_common::e2e::record_for(
                        Path::new(path),
                        Duration::from_secs_f64(s),
                    )
                }),
        ),
        _ => None,
    })
}
