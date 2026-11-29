// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/gc`: removes what deleted worktrees left of
//! Bazel (docs/architecture/build.md, Sharing across worktrees).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use volya_engine_common::{Result, step};

const USAGE: &str = "\
Usage: bazel run //tools/gc

Remove Bazel's output bases of deleted worktrees.";

fn main() -> ExitCode {
    volya_engine_common::main(USAGE, |args| args.is_empty().then(gc))
}

/// Removes the output bases (`~/Library/Caches/bazel/_bazel_<user>/<hash>/`)
/// whose workspace no longer exists, as a deleted worktree leaves its own;
/// one whose server still runs is left for a later run.
fn gc() -> Result {
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("HOME")?);
    let user = std::env::var("USER").map_err(|_| "USER")?;
    let bases = home.join(format!("Library/Caches/bazel/_bazel_{user}"));
    let mut freed = 0;
    for entry in fs::read_dir(&bases).map_err(|e| format!("{}: {e}", bases.display()))? {
        let base = entry.map_err(|e| e.to_string())?.path();
        let Ok(workspace) = fs::read_to_string(base.join("DO_NOT_BUILD_HERE")) else {
            continue;
        };
        let workspace = workspace.trim();
        if Path::new(workspace).exists() {
            continue;
        }
        let pid = fs::read_to_string(base.join("server/server.pid.txt")).unwrap_or_default();
        if pid
            .trim()
            .parse()
            .is_ok_and(volya_engine_common::machine::alive)
        {
            println!("{}: its server still runs ({workspace})", base.display());
            continue;
        }
        println!("Removing {} (was {workspace})", base.display());
        make_writable(&base).map_err(|e| format!("{}: {e}", base.display()))?;
        fs::remove_dir_all(&base).map_err(|e| format!("{}: {e}", base.display()))?;
        freed += 1;
    }
    step(&format!("Removed {freed} output bases"));
    Ok(())
}

/// Bazel leaves its outputs read-only; directories must be writable for
/// their entries to be removed. Links are left alone.
fn make_writable(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let meta = fs::symlink_metadata(dir)?;
    if !meta.is_dir() {
        return Ok(());
    }
    let mut permissions = meta.permissions();
    permissions.set_mode(permissions.mode() | 0o700);
    fs::set_permissions(dir, permissions)?;
    for entry in fs::read_dir(dir)? {
        make_writable(&entry?.path())?;
    }
    Ok(())
}
