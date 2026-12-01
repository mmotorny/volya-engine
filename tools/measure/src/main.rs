// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/measure -- MEASUREMENT --target TARGET [--rev REV]`:
//! a measurement run on demand, its figures a report, never a pass or fail
//! (docs/architecture/build.md, Measurements). Each is a browser suite's
//! page (`tests/browser/<measurement>.js`) run as the suites are, on the
//! test site (`VOLYA_SITE`, `VOLYA_SITE_NEXT`: this task's data) or, with
//! `--rev`, on the test site built at another revision, so two builds are
//! measured by the same page.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use volya_engine_common::{Result, cmd, output, root, step};
use volya_engine_site::copy_dir;

/// The measurements, each a page in `tests/browser/`.
const MEASUREMENTS: &[&str] = &["audio-load", "campfire", "io-ring", "frame-cost"];
const TARGETS: &[&str] = &["chrome", "iphone"];

const USAGE: &str = "\
Usage: bazel run //tools/measure -- MEASUREMENT --target TARGET [--rev REV]

A measurement on demand (its figures a report, never a pass or fail):
audio-load (12 minutes of a level's sounds), campfire (GPU and CPU frame
cost around l01_escape's Rookie Village campfire, flat and VR stereo),
io-ring (page-thread OPFS ring read counts, spin time and load time on
l01_escape) or frame-cost (a level's frame intervals and CPU times, the
page's long tasks, keydown to the view turned) on chrome or iphone, on the
test site, or with REV on the test site built at that git revision (in
target/measure/).";

fn main() -> ExitCode {
    volya_engine_suite::main(USAGE, |args| Some(run(args)))
}

/// What `args` name: `MEASUREMENT --target TARGET [--rev REV]`, the
/// options in any order.
#[derive(Debug, PartialEq)]
struct Args<'a> {
    measurement: &'a str,
    target: &'a str,
    rev: Option<&'a str>,
}

fn parse<'a>(args: &[&'a str]) -> Result<Args<'a>> {
    let usage = || {
        format!(
            "measure: expected MEASUREMENT --target TARGET [--rev REV], a \
             measurement of {MEASUREMENTS:?} and a target of {TARGETS:?}"
        )
    };
    let (mut measurement, mut target, mut rev) = (None, None, None);
    let mut rest = args.iter();
    while let Some(&arg) = rest.next() {
        let slot = match arg {
            "--target" => &mut target,
            "--rev" => &mut rev,
            _ if !arg.starts_with('-') => {
                if measurement.replace(arg).is_some() {
                    return Err(usage());
                }
                continue;
            }
            _ => return Err(usage()),
        };
        let value = rest.next().ok_or_else(usage)?;
        if slot.replace(*value).is_some() {
            return Err(usage());
        }
    }
    match (measurement, target) {
        (Some(measurement), Some(target))
            if MEASUREMENTS.contains(&measurement) && TARGETS.contains(&target) =>
        {
            Ok(Args {
                measurement,
                target,
                rev,
            })
        }
        _ => Err(usage()),
    }
}

/// Runs the measurement `args` name and prints its report.
fn run(args: &[&str]) -> Result {
    let args = parse(args)?;
    volya_engine_common::machine::wait_memory()?;
    let (site, next) = match args.rev {
        None => {
            step("The test site");
            (
                volya_engine_common::data("VOLYA_SITE")?,
                volya_engine_common::data("VOLYA_SITE_NEXT")?,
            )
        }
        Some(rev) => sites_at(rev)?,
    };
    volya_engine_suite::run_on(
        args.target,
        args.measurement,
        &site,
        &next,
        &root().join("tests/browser"),
        None,
    )
}

/// The test sites built at `rev`, kept by commit under `target/measure/`
/// (built in a worktree there on first use).
fn sites_at(rev: &str) -> Result<(PathBuf, PathBuf)> {
    let rev = output(&mut cmd("git", &["rev-parse", "--verify", rev]))?;
    let rev = rev.trim();
    let dir = root().join("target/measure");
    let site = dir.join(format!("site-{rev}"));
    let next = dir.join(format!("next-{rev}"));
    if site.is_dir() && next.is_dir() {
        step(&format!("The test site at {rev}, built before"));
        return Ok((site, next));
    }
    step(&format!("The test site at {rev}"));
    let src = dir.join("src");
    volya_engine_common::checkout(&src, rev)?;
    copy_site(&src, "//platforms/web:site_test", &site)?;
    copy_site(&src, "//platforms/web:site_next", &next)?;
    Ok((site, next))
}

/// `target` built in `workspace`, copied to `to`.
fn copy_site(workspace: &Path, target: &str, to: &Path) -> Result {
    let built = volya_engine_common::build_output(workspace, target)?;
    let partial = to.with_extension("partial");
    if partial.exists() {
        std::fs::remove_dir_all(&partial).map_err(|e| format!("{}: {e}", partial.display()))?;
    }
    copy_dir(&built, &partial).map_err(|e| format!("{}: {e}", built.display()))?;
    std::fs::rename(&partial, to).map_err(|e| format!("{}: {e}", to.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args<'a>(measurement: &'a str, target: &'a str, rev: Option<&'a str>) -> Args<'a> {
        Args {
            measurement,
            target,
            rev,
        }
    }

    #[test]
    fn parses_measurement_target_and_revision() {
        assert_eq!(
            parse(&["audio-load", "--target", "chrome"]),
            Ok(args("audio-load", "chrome", None))
        );
        assert_eq!(
            parse(&["--target", "iphone", "audio-load"]),
            Ok(args("audio-load", "iphone", None))
        );
        assert_eq!(
            parse(&["campfire", "--target", "chrome"]),
            Ok(args("campfire", "chrome", None))
        );
        assert_eq!(
            parse(&["--target", "iphone", "campfire"]),
            Ok(args("campfire", "iphone", None))
        );
        assert_eq!(
            parse(&["io-ring", "--target", "chrome"]),
            Ok(args("io-ring", "chrome", None))
        );
        assert_eq!(
            parse(&["frame-cost", "--target", "chrome", "--rev", "a1bb39bf"]),
            Ok(args("frame-cost", "chrome", Some("a1bb39bf")))
        );
        assert_eq!(
            parse(&["--rev", "HEAD~1", "--target", "iphone", "frame-cost"]),
            Ok(args("frame-cost", "iphone", Some("HEAD~1")))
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
            &["audio-load", "--target", "chrome", "--rev"],
            &["audio-load", "--target", "chrome", "--target", "iphone"],
            &["audio-load", "--target", "chrome", "--other", "x"],
        ] {
            assert!(parse(args).is_err(), "{args:?}");
        }
    }
}
