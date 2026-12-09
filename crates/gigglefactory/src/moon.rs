//! The moon workspace an agent project lives in. Shared crates (plugin and
//! skill crates) are moon projects, referenced from a manifest by project id
//! and resolved through moon; the giggle-* crates are found from the
//! workspace root. Nothing reaches across projects with `../`.

use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The workspace root: the nearest ancestor of `start` that holds a
/// `.moon/` directory (how moon finds its workspace).
pub fn workspace_root(start: &Path) -> Result<PathBuf> {
    let start = start
        .canonicalize()
        .with_context(|| format!("locating {}", start.display()))?;
    start
        .ancestors()
        .find(|dir| dir.join(".moon").is_dir())
        .map(Path::to_path_buf)
        .with_context(|| {
            format!(
                "{} is not inside a moon workspace (no .moon/ directory above it)",
                start.display()
            )
        })
}

/// A moon project's root directory, from `moon project <id> --json`.
pub fn project_root(workspace: &Path, id: &str) -> Result<PathBuf> {
    let output = Command::new("moon")
        .args(["project", id, "--json"])
        .current_dir(workspace)
        .output()
        .context("running `moon project` to resolve a project id (is moon installed?)")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let reason = stderr
            .lines()
            .map(str::trim)
            .find(|line| line.contains("No project"))
            .unwrap_or_else(|| stderr.trim());
        bail!("no moon project `{id}`: {reason}");
    }
    let project: serde_json::Value = serde_json::from_slice(&output.stdout)
        .with_context(|| format!("parsing `moon project {id} --json`"))?;
    let root = project["root"]
        .as_str()
        .with_context(|| format!("`moon project {id} --json` has no root"))?;
    Ok(PathBuf::from(root))
}

/// Resolves a moon project id to its root directory. The compiler passes
/// [`project_root`]; unit tests pass a fake.
pub type Projects<'a> = &'a dyn Fn(&str) -> Result<PathBuf>;
