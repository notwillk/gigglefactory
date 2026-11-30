//! The manifest's `plugins`: names of core plugins (crates under the
//! repository's `plugins/` directory), compiled in and composed in order.

use crate::core_crates::{self, CoreCrate};
use anyhow::{Result, bail};
use std::path::Path;

/// Resolve plugin names against `plugins_dir` (one crate per directory):
/// unknown and duplicate names are errors.
pub fn resolve(plugins_dir: &Path, names: &[String]) -> Result<Vec<CoreCrate>> {
    let mut resolved: Vec<CoreCrate> = Vec::new();
    for name in names {
        if resolved.iter().any(|p| &p.name == name) {
            bail!("plugin `{name}` is listed more than once in `plugins`");
        }
        resolved.push(core_crates::find(plugins_dir, name, "plugin")?);
    }
    Ok(resolved)
}

/// Generated code for the chosen plugins.
pub struct PluginsCode {
    /// Cargo dependency lines.
    pub deps: String,
    /// `vec![...]` entries building each plugin.
    pub constructors: String,
}

pub fn code(plugins: &[CoreCrate]) -> Result<PluginsCode> {
    let mut deps = String::new();
    let mut constructors = String::new();
    for plugin in plugins {
        deps.push_str(&plugin.dep_line()?);
        constructors.push_str(&format!(
            "        plugin({:?}, {}::plugin()),\n",
            plugin.name,
            plugin.ident()
        ));
    }
    Ok(PluginsCode { deps, constructors })
}

/// The `check` summary line.
pub fn summary(plugins: &[CoreCrate]) -> String {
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
    use std::fs;
    use std::path::PathBuf;

    /// A fresh `plugins/` per test (tests run in parallel).
    fn plugins_dir(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gf-plugins-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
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
        let dir = plugins_dir("order");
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
        let dir = plugins_dir("errors");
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
