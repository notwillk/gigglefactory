//! Shared crates (plugin and skill crates): moon projects that an agent
//! project includes by project id (see `moon.rs`).

use anyhow::{Context, Result, bail};
use std::fs;
use std::path::{Path, PathBuf};

/// A shared crate, read from its directory.
pub struct CoreCrate {
    /// The directory's name.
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

/// The crate in `crate_dir` (which must hold a Cargo.toml); its name is the
/// directory's name.
pub fn at(crate_dir: &Path) -> Result<CoreCrate> {
    let cargo_toml = crate_dir.join("Cargo.toml");
    if !cargo_toml.is_file() {
        bail!("{} has no Cargo.toml", crate_dir.display());
    }
    let crate_dir = crate_dir
        .canonicalize()
        .with_context(|| format!("locating {}", crate_dir.display()))?;
    let name = crate_dir
        .file_name()
        .and_then(|n| n.to_str())
        .with_context(|| format!("{} has no usable name", crate_dir.display()))?
        .to_string();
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
        name,
        crate_name,
        crate_dir,
    })
}
