// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/premerge -- [BAZEL_ARG...]`: the premerge tier, as
//! three Bazel invocations (docs/architecture/build.md, Tier mechanism).

use std::process::ExitCode;
use std::time::Instant;

use volya_engine_common::{Result, cmd, output, run, step};

/// An invocation of the premerge tier: Bazel's command, its flags and the
/// target patterns.
struct Run {
    command: &'static str,
    flags: &'static [&'static str],
    patterns: &'static [&'static str],
}

/// Clippy fails on warnings (the workspace lints: clippy::all).
const CLIPPY_DENY_WARNINGS: &str = "--@rules_rust//rust/settings:clippy_flags=-Dwarnings";

/// Rules_rust's rustfmt and clippy aspects, applied to the top-level targets.
const RUSTFMT_CLIPPY_ASPECTS: &str = "--aspects=@rules_rust//rust:defs.bzl%rustfmt_aspect,\
                                      @rules_rust//rust:defs.bzl%rust_clippy_aspect";

/// Builds the aspects' checks alone, in place of the targets' default outputs.
const RUSTFMT_CLIPPY_CHECKS: &str = "--output_groups=rustfmt_checks,clippy_checks";

/// wasm32 as the target platform.
const WASM32: &str = "--platforms=//build/platforms:wasm32";

/// Rules_rust's clippy aspect alone, applied to the top-level targets.
const CLIPPY_ASPECT: &str = "--aspects=@rules_rust//rust:defs.bzl%rust_clippy_aspect";

/// Builds clippy's checks alone, in place of the targets' default outputs.
const CLIPPY_CHECKS: &str = "--output_groups=clippy_checks";

/// The premerge tier's invocations, in turn: rustfmt and clippy over every
/// Rust target, the premerge tests (SPDX, licences: `manual`, named here),
/// then clippy for wasm32 over the packages that build there (last: a
/// platform change discards Bazel's analysis cache).
const RUNS: &[Run] = &[
    Run {
        command: "build",
        flags: &[
            RUSTFMT_CLIPPY_ASPECTS,
            RUSTFMT_CLIPPY_CHECKS,
            CLIPPY_DENY_WARNINGS,
        ],
        patterns: &["//..."],
    },
    Run {
        command: "test",
        flags: &[],
        patterns: &["//build:spdx", "//build:licenses"],
    },
    Run {
        command: "build",
        flags: &[WASM32, CLIPPY_ASPECT, CLIPPY_CHECKS, CLIPPY_DENY_WARNINGS],
        patterns: &["//crates/...", "//platforms/web/..."],
    },
];

const USAGE: &str = "\
Usage: bazel run //tools/premerge -- [BAZEL_ARG...]

Once memory pressure is normal, run the premerge tier, each with BAZEL_ARGs
after: bazel build //... with rustfmt's and clippy's aspects, bazel test
//build:spdx //build:licenses (SPDX headers, licences), then bazel build
//crates/... //platforms/web/... for wasm32 with clippy's aspect; clippy
fails on warnings. The builds also name the Rust targets tagged manual
under their patterns (the build scripts' binaries), which patterns skip.";

fn main() -> ExitCode {
    volya_engine_common::main(USAGE, |bazel_args| Some(premerge(bazel_args)))
}

/// Runs every invocation of `RUNS` with `bazel_args` after, the later ones
/// too when one fails, and names those that failed.
fn premerge(bazel_args: &[&str]) -> Result {
    volya_engine_common::machine::wait_memory()?;
    let start = Instant::now();
    let mut failed = Vec::new();
    for r in RUNS {
        let words: Vec<&str> = [r.command]
            .into_iter()
            .chain(r.flags.iter().copied())
            .chain(r.patterns.iter().copied())
            .collect();
        let line = format!("bazel {}", words.join(" "));
        step(&line);
        let manual = if r.command == "build" {
            manual_rust_targets(r.patterns)?
        } else {
            Vec::new()
        };
        let mut args = vec![r.command, "--keep_going"];
        args.extend_from_slice(r.flags);
        args.extend_from_slice(bazel_args);
        args.push("--");
        args.extend_from_slice(r.patterns);
        args.extend(manual.iter().map(String::as_str));
        if run(&mut cmd("bazel", &args)).is_err() {
            failed.push(line);
        }
    }
    let took = start.elapsed().as_secs();
    if failed.is_empty() {
        step(&format!("Premerge passed in {took} s"));
        Ok(())
    } else {
        Err(format!("failed in {took} s: {}", failed.join("; ")))
    }
}

/// The Rust targets under `patterns` tagged `manual`, which target patterns
/// skip in a build: the binaries of `cargo_build_script`.
fn manual_rust_targets(patterns: &[&str]) -> Result<Vec<String>> {
    let query = format!(
        r#"attr(tags, "\bmanual\b", kind("^rust_", {}))"#,
        patterns.join(" + ")
    );
    let out = output(&mut cmd("bazel", &["query", &query]))?;
    Ok(out.lines().map(str::to_owned).collect())
}
