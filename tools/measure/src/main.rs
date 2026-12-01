// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/measure -- MEASUREMENT --target TARGET`: a
//! measurement run on demand, its figures a report, never a pass or fail
//! (docs/architecture/build.md, Measurements). Each is a browser suite's
//! page (`tests/browser/<measurement>.js`) run as the suites are, on the
//! test site (`VOLYA_SITE`, `VOLYA_SITE_NEXT`: this task's data).

use std::process::ExitCode;

use volya_engine_common::{Result, root, step};

/// The measurements, each a page in `tests/browser/`.
const MEASUREMENTS: &[&str] = &["audio-load", "io-ring"];
const TARGETS: &[&str] = &["chrome", "iphone"];

const USAGE: &str = "\
Usage: bazel run //tools/measure -- MEASUREMENT --target TARGET

A measurement on demand (its figures a report, never a pass or fail):
audio-load (12 minutes of a level's sounds) or io-ring (page-thread OPFS
ring read counts, spin time and load time on l01_escape) on chrome or
iphone, on the test site.";

fn main() -> ExitCode {
    volya_engine_suite::main(USAGE, |args| Some(run(args)))
}

/// The measurement and target `args` name: `MEASUREMENT --target TARGET`.
fn parse<'a>(args: &[&'a str]) -> Result<(&'a str, &'a str)> {
    let usage = || {
        format!(
            "measure: expected MEASUREMENT --target TARGET, a measurement of \
             {MEASUREMENTS:?} and a target of {TARGETS:?}"
        )
    };
    let (measurement, target) = match args {
        [measurement, "--target", target] | ["--target", target, measurement] => {
            (*measurement, *target)
        }
        _ => return Err(usage()),
    };
    if !MEASUREMENTS.contains(&measurement) || !TARGETS.contains(&target) {
        return Err(usage());
    }
    Ok((measurement, target))
}

/// Runs the measurement `args` name and prints its report.
fn run(args: &[&str]) -> Result {
    let (measurement, target) = parse(args)?;
    volya_engine_common::machine::wait_memory()?;
    step("The test site");
    let site = volya_engine_common::data("VOLYA_SITE")?;
    let next = volya_engine_common::data("VOLYA_SITE_NEXT")?;
    volya_engine_suite::run_on(
        target,
        measurement,
        &site,
        &next,
        &root().join("tests/browser"),
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_measurement_and_target() {
        assert_eq!(
            parse(&["audio-load", "--target", "chrome"]),
            Ok(("audio-load", "chrome"))
        );
        assert_eq!(
            parse(&["--target", "iphone", "audio-load"]),
            Ok(("audio-load", "iphone"))
        );
        assert_eq!(
            parse(&["io-ring", "--target", "chrome"]),
            Ok(("io-ring", "chrome"))
        );
    }

    #[test]
    fn rejects_unknown_or_missing_arguments() {
        for args in [
            &[][..],
            &["audio-load"],
            &["audio-load", "--target"],
            &["audio-load", "chrome"],
            &["audio-load", "--target", "safari"],
            &["smoke", "--target", "chrome"],
            &["audio-load", "--target", "chrome", "extra"],
        ] {
            assert!(parse(args).is_err(), "{args:?}");
        }
    }
}
