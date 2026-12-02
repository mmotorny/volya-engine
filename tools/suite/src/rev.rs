// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The test sites built at another git revision, so two builds are
//! measured by the same page (`tools/measure --rev`, `tools/iphone --rev`).

use std::path::{Path, PathBuf};

use volya_engine_common::{Result, cmd, output, root, step};
use volya_engine_site::copy_dir;

/// The test sites (`site_test`, `site_next`) built at `rev`, kept by commit
/// under `target/measure/` (built in a worktree there on first use).
pub fn sites_at(rev: &str) -> Result<(PathBuf, PathBuf)> {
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
