//! The manifest's `plugins`: names of core plugins (crates under the
//! repository's `plugins/` directory), compiled in and composed in order.

use anyhow::{Context, Result, bail};
use std::fs;
use std::path::{Path, PathBuf};

/// A plugin the giggleagent will include.
pub struct ResolvedPlugin {
    pub name: String,
    crate_name: String,
    crate_dir: PathBuf,
}

/// Resolve plugin names against `plugins_dir` (one crate per directory):
/// unknown and duplicate names are errors.
pub fn resolve(plugins_dir: &Path, names: &[String]) -> Result<Vec<ResolvedPlugin>> {
    let mut resolved: Vec<ResolvedPlugin> = Vec::new();
    for name in names {
        if resolved.iter().any(|p| &p.name == name) {
            bail!("plugin `{name}` is listed more than once in `plugins`");
        }
        let crate_dir = plugins_dir.join(name);
        let cargo_toml = crate_dir.join("Cargo.toml");
        let valid_name = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !valid_name || !cargo_toml.is_file() {
            bail!(
                "no plugin `{name}` (available: {})",
                available(plugins_dir).join(", ")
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
        resolved.push(ResolvedPlugin {
            name: name.clone(),
            crate_name,
            crate_dir: crate_dir
                .canonicalize()
                .with_context(|| format!("locating {}", crate_dir.display()))?,
        });
    }
    Ok(resolved)
}

/// The core plugins that exist, sorted.
fn available(plugins_dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(plugins_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().join("Cargo.toml").is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

/// Generated code for the chosen plugins.
pub struct PluginsCode {
    /// Cargo dependency lines.
    pub deps: String,
    /// `vec![...]` entries building each plugin.
    pub constructors: String,
}

pub fn code(plugins: &[ResolvedPlugin]) -> Result<PluginsCode> {
    let mut deps = String::new();
    let mut constructors = String::new();
    for plugin in plugins {
        let dir = plugin.crate_dir.to_string_lossy();
        if dir.contains(['"', '\\']) {
            bail!("unsupported characters in the plugin path {dir}");
        }
        deps.push_str(&format!("{} = {{ path = \"{dir}\" }}\n", plugin.crate_name));
        constructors.push_str(&format!(
            "        plugin({:?}, {}::plugin()),\n",
            plugin.name,
            plugin.crate_name.replace('-', "_")
        ));
    }
    Ok(PluginsCode { deps, constructors })
}

/// The `check` summary line.
pub fn summary(plugins: &[ResolvedPlugin]) -> String {
    if plugins.is_empty() {
        "plugins: none".into()
    } else {
        let names: Vec<&str> = plugins.iter().map(|p| p.name.as_str()).collect();
        format!("plugins: {}", names.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugins_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gf-plugins-{}", std::process::id()));
        for (name, krate) in [("audit-log", "p-audit"), ("tool-policy", "p-policy")] {
            fs::create_dir_all(dir.join(name)).unwrap();
            fs::write(
                dir.join(name).join("Cargo.toml"),
                format!("[package]\nname = \"{krate}\"\n"),
            )
            .unwrap();
        }
        dir
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn resolves_in_order_and_generates_code() {
        let dir = plugins_dir();
        let resolved = resolve(&dir, &names(&["tool-policy", "audit-log"])).unwrap();
        assert_eq!(summary(&resolved), "plugins: tool-policy, audit-log");
        let code = code(&resolved).unwrap();
        assert!(code.deps.starts_with("p-policy = { path = "));
        assert_eq!(
            code.constructors,
            "        plugin(\"tool-policy\", p_policy::plugin()),\n        plugin(\"audit-log\", p_audit::plugin()),\n"
        );
        assert_eq!(summary(&[]), "plugins: none");
    }

    #[test]
    fn unknown_and_duplicate_plugins_are_errors() {
        let dir = plugins_dir();
        let err = resolve(&dir, &names(&["nope"])).err().unwrap().to_string();
        assert_eq!(err, "no plugin `nope` (available: audit-log, tool-policy)");
        let err = resolve(&dir, &names(&["../tool-policy"]))
            .err()
            .unwrap()
            .to_string();
        assert!(err.starts_with("no plugin `../tool-policy`"), "{err}");
        let err = resolve(&dir, &names(&["audit-log", "audit-log"]))
            .err()
            .unwrap()
            .to_string();
        assert!(err.contains("more than once"), "{err}");
    }
}
