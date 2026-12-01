// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/log-worker`: deploys the log relay (`worker.js`, as
//! `wrangler.toml` configures it) to Cloudflare with Wrangler's latest
//! release, run by npx on the Node.js Bazel fetched (docs/architecture/
//! diagnostics.md). Wrangler signs in as it does on its own (`wrangler
//! login`, or `CLOUDFLARE_API_TOKEN`).

use std::path::Path;
use std::process::ExitCode;

use volya_engine_common::{Result, cmd, output, run, step};

const USAGE: &str = "\
Usage: bazel run //tools/log-worker [-- --dry-run]

Deploy the log relay Worker (tools/log-worker) to Cloudflare. It refuses
uncommitted changes in tools/log-worker. --dry-run builds the Worker and
checks its configuration without deploying (no sign-in needed).";

const CONFIG: &str = "tools/log-worker/wrangler.toml";

fn main() -> ExitCode {
    volya_engine_common::main(USAGE, |args| match args {
        [] => Some(deploy(false)),
        ["--dry-run"] => Some(deploy(true)),
        _ => None,
    })
}

/// npx's arguments: Wrangler's latest release, deploying `CONFIG`.
fn wrangler_args(dry_run: bool) -> Vec<&'static str> {
    let mut args = vec!["--yes", "wrangler@latest", "deploy", "--config", CONFIG];
    if dry_run {
        args.push("--dry-run");
    }
    args
}

fn deploy(dry_run: bool) -> Result {
    if !dry_run {
        let changes = output(&mut cmd(
            "git",
            &["status", "--porcelain", "--", "tools/log-worker"],
        ))?;
        if !changes.trim().is_empty() {
            return Err(format!(
                "tools/log-worker has uncommitted changes:\n{changes}"
            ));
        }
    }
    let node = volya_engine_common::data("VOLYA_NODE")?;
    let npx = volya_engine_common::data("VOLYA_NPX")?;
    // Wrangler's own scripts run `node` from PATH: this one first; its
    // usage telemetry off.
    let node_dir = node.parent().unwrap_or(Path::new("."));
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs = vec![node_dir.to_path_buf()];
    dirs.extend(std::env::split_paths(&path));
    let path = std::env::join_paths(dirs).map_err(|e| format!("PATH: {e}"))?;

    step(if dry_run {
        "Checking the log relay (dry run)"
    } else {
        "Deploying the log relay"
    });
    let npx = npx.to_string_lossy();
    let mut args = vec![npx.as_ref()];
    args.extend(wrangler_args(dry_run));
    run(cmd(&node.to_string_lossy(), &args)
        .env("PATH", path)
        .env("WRANGLER_SEND_METRICS", "false"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deploys_the_checked_in_configuration() {
        assert_eq!(
            wrangler_args(false),
            ["--yes", "wrangler@latest", "deploy", "--config", CONFIG]
        );
        assert_eq!(wrangler_args(true).last(), Some(&"--dry-run"));
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        if root.join(CONFIG).is_file() {
            let config = std::fs::read_to_string(root.join(CONFIG)).expect("readable");
            assert!(config.contains("main = \"worker.js\""));
        }
    }
}
