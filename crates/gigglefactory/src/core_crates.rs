//! Crates the repository ships by name: core plugins (`plugins/<name>`) and
//! skill crates (`skills/<name>`). Each directory holds one crate.

use anyhow::{Context, Result, bail};
use std::fs;
use std::path::{Path, PathBuf};

/// A crate found by name.
pub struct CoreCrate {
    /// The name the manifest uses (the directory's name).
    pub name: String,
    /// The `[package] name` from its Cargo.toml.
    pub crate_name: String,
    /// The crate's directory, canonical.
    pub crate_dir: PathBuf,
}

impl CoreCrate {
    /// The crate as a Rust identifier, for generated code.
    pub fn ident(&self) -> String {
        self.crate_name.replace('-', "_")
    }

    /// A Cargo dependency line by absolute path.
    pub fn dep_line(&self) -> Result<String> {
        let dir = self.crate_dir.to_string_lossy();
        if dir.contains(['"', '\\']) {
            bail!("unsupported characters in the crate path {dir}");
        }
        Ok(format!("{} = {{ path = \"{dir}\" }}\n", self.crate_name))
    }
}

/// Find the crate `name` under `dir`. `kind` names it in errors (e.g.
/// "plugin", "skill library"); an unknown name lists what's available.
pub fn find(dir: &Path, name: &str, kind: &str) -> Result<CoreCrate> {
    let crate_dir = dir.join(name);
    let cargo_toml = crate_dir.join("Cargo.toml");
    let valid_name = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !valid_name || !cargo_toml.is_file() {
        bail!(
            "no {kind} `{name}` (available: {})",
            available(dir).join(", ")
        );
    }
    let manifest: toml::Table = toml::from_str(
        &fs::read_to_string(&cargo_toml)
            .with_context(|| format!("reading {}", cargo_toml.display()))?,
    )
    .with_context(|| format!("parsing {}", cargo_toml.display()))?;
    let crate_name = manifest
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .with_context(|| format!("{} has no [package] name", cargo_toml.display()))?
        .to_string();
    Ok(CoreCrate {
        name: name.to_string(),
        crate_name,
        crate_dir: crate_dir
            .canonicalize()
            .with_context(|| format!("locating {}", crate_dir.display()))?,
    })
}

/// The crates under `dir`, sorted.
fn available(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().join("Cargo.toml").is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}
