//! The manifest's `plugins`, in order: each is a crate by path
//! (`{ path = "../../plugins/audit-log" }`) or a Rust file in the agent
//! project compiled in as a module (`{ file = "plugins/tool_policy.rs" }`).
//! Either way it exports `plugin() -> Result<Arc<dyn Plugin>, String>`.

use crate::core_crates::{self, CoreCrate};
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// One entry of the manifest's `plugins`. A plain string is accepted by
/// the parser only to report a clear error.
#[derive(Deserialize)]
#[serde(untagged)]
pub enum PluginEntry {
    Table(PluginTable),
    Name(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginTable {
    /// A plugin crate's directory, relative to the project.
    path: Option<PathBuf>,
    /// A plugin's Rust file in the project, relative to it.
    file: Option<PathBuf>,
}

/// A plugin the giggleagent will include.
pub enum ResolvedPlugin {
    Crate(CoreCrate),
    /// An inline plugin: `stem` is the file name without `.rs` (a Rust
    /// identifier); `shown` is the path as the manifest gave it.
    File {
        stem: String,
        path: PathBuf,
        shown: PathBuf,
    },
}

impl ResolvedPlugin {
    /// The name used in startup errors.
    fn label(&self) -> &str {
        match self {
            ResolvedPlugin::Crate(krate) => &krate.name,
            ResolvedPlugin::File { stem, .. } => stem,
        }
    }

    fn canonical(&self) -> &Path {
        match self {
            ResolvedPlugin::Crate(krate) => &krate.crate_dir,
            ResolvedPlugin::File { path, .. } => path,
        }
    }

    /// The module an inline plugin is compiled into.
    fn module(stem: &str) -> String {
        format!("plugin_{stem}")
    }
}

/// Validate every entry, in order.
pub fn resolve(project: &Path, entries: &[PluginEntry]) -> Result<Vec<ResolvedPlugin>> {
    let mut resolved: Vec<ResolvedPlugin> = Vec::new();
    for entry in entries {
        let plugin = match entry {
            PluginEntry::Name(name) => bail!(
                "plugins entries are `{{ path = \"...\" }}` (a crate) or `{{ file = \"...\" }}` (a Rust file in the project), not a name (`{name}`)"
            ),
            PluginEntry::Table(PluginTable {
                path: Some(path),
                file: None,
            }) => ResolvedPlugin::Crate(
                core_crates::at(&project.join(path))
                    .with_context(|| format!("plugin crate {}", path.display()))?,
            ),
            PluginEntry::Table(PluginTable {
                path: None,
                file: Some(file),
            }) => inline(project, file)?,
            PluginEntry::Table(_) => {
                bail!("a `plugins` entry needs exactly one of `path` or `file`")
            }
        };
        if resolved.iter().any(|p| p.canonical() == plugin.canonical()) {
            bail!(
                "plugin {} is listed more than once in `plugins`",
                plugin.canonical().display()
            );
        }
        resolved.push(plugin);
    }
    Ok(resolved)
}

fn inline(project: &Path, file: &Path) -> Result<ResolvedPlugin> {
    if file.extension().and_then(|e| e.to_str()) != Some("rs") {
        bail!("plugin file {} is not a .rs file", file.display());
    }
    let stem = file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_string();
    let identifier = stem.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && stem
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !identifier {
        bail!(
            "plugin file {}: the name must be a Rust identifier (lowercase letters, digits and `_`)",
            file.display()
        );
    }
    let path = project
        .join(file)
        .canonicalize()
        .with_context(|| format!("plugin file {} not found", file.display()))?;
    if path.to_string_lossy().contains(['"', '\\']) {
        bail!(
            "unsupported characters in the plugin path {}",
            path.display()
        );
    }
    Ok(ResolvedPlugin::File {
        stem,
        path,
        shown: file.to_path_buf(),
    })
}

/// Generated code for the chosen plugins.
pub struct PluginsCode {
    /// Cargo dependency lines (plugin crates).
    pub deps: String,
    /// `mod` items for inline plugins, by absolute path.
    pub modules: String,
    /// `vec![...]` entries building each plugin.
    pub constructors: String,
}

pub fn code(plugins: &[ResolvedPlugin]) -> Result<PluginsCode> {
    let mut out = PluginsCode {
        deps: String::new(),
        modules: String::new(),
        constructors: String::new(),
    };
    for plugin in plugins {
        let module = match plugin {
            ResolvedPlugin::Crate(krate) => {
                out.deps.push_str(&krate.dep_line()?);
                krate.ident()
            }
            ResolvedPlugin::File { stem, path, .. } => {
                let module = ResolvedPlugin::module(stem);
                out.modules.push_str(&format!(
                    "#[path = {:?}]\nmod {module};\n",
                    path.to_string_lossy()
                ));
                module
            }
        };
        out.constructors.push_str(&format!(
            "        plugin({:?}, {module}::plugin()),\n",
            plugin.label()
        ));
    }
    Ok(out)
}

/// The `check` summary line.
pub fn summary(plugins: &[ResolvedPlugin]) -> String {
    if plugins.is_empty() {
        return "plugins: none".into();
    }
    let parts: Vec<String> = plugins
        .iter()
        .map(|plugin| match plugin {
            ResolvedPlugin::Crate(krate) => {
                format!("{} (crate {})", krate.name, krate.crate_name)
            }
            ResolvedPlugin::File { stem, shown, .. } => {
                format!("{stem} (file {})", shown.display())
            }
        })
        .collect();
    format!("plugins: {}", parts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A fresh project per test (tests run in parallel), with a plugin crate
    /// (`crates/audit-log`) and an inline plugin (`plugins/policy.rs`).
    fn project(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gf-plugins-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("crates/audit-log")).unwrap();
        fs::write(
            dir.join("crates/audit-log/Cargo.toml"),
            "[package]\nname = \"p-audit\"\n",
        )
        .unwrap();
        fs::create_dir_all(dir.join("plugins")).unwrap();
        fs::write(dir.join("plugins/policy.rs"), "// plugin").unwrap();
        fs::write(dir.join("plugins/Bad-Name.rs"), "").unwrap();
        fs::write(dir.join("plugins/notes.txt"), "").unwrap();
        dir
    }

    fn entries(toml_list: &str) -> Vec<PluginEntry> {
        #[derive(Deserialize)]
        struct T {
            plugins: Vec<PluginEntry>,
        }
        toml::from_str::<T>(&format!("plugins = {toml_list}"))
            .unwrap()
            .plugins
    }

    fn error(project: &Path, toml_list: &str) -> String {
        resolve(project, &entries(toml_list))
            .err()
            .map(|e| format!("{e:#}"))
            .unwrap_or_default()
    }

    #[test]
    fn crates_and_files_resolve_in_order_and_generate_code() {
        let dir = project("order");
        let resolved = resolve(
            &dir,
            &entries(r#"[{ file = "plugins/policy.rs" }, { path = "crates/audit-log" }]"#),
        )
        .unwrap();
        assert_eq!(
            summary(&resolved),
            "plugins: policy (file plugins/policy.rs), audit-log (crate p-audit)"
        );
        let code = code(&resolved).unwrap();
        assert!(
            code.deps.starts_with("p-audit = { path = "),
            "{}",
            code.deps
        );
        let policy = dir.join("plugins/policy.rs").canonicalize().unwrap();
        assert_eq!(
            code.modules,
            format!(
                "#[path = {:?}]\nmod plugin_policy;\n",
                policy.to_string_lossy()
            )
        );
        assert_eq!(
            code.constructors,
            "        plugin(\"policy\", plugin_policy::plugin()),\n        plugin(\"audit-log\", p_audit::plugin()),\n"
        );
        assert_eq!(summary(&[]), "plugins: none");
    }

    #[test]
    fn bad_entries_are_errors() {
        let dir = project("errors");
        assert!(error(&dir, r#"["audit-log"]"#).contains("not a name (`audit-log`)"));
        assert!(error(&dir, "[{}]").contains("exactly one of `path` or `file`"));
        assert!(
            error(
                &dir,
                r#"[{ path = "crates/audit-log", file = "plugins/policy.rs" }]"#
            )
            .contains("exactly one of")
        );
        assert!(error(&dir, r#"[{ path = "nope" }]"#).contains("has no Cargo.toml"));
        assert!(error(&dir, r#"[{ file = "plugins/missing.rs" }]"#).contains("not found"));
        assert!(error(&dir, r#"[{ file = "plugins/notes.txt" }]"#).contains("not a .rs file"));
        assert!(error(&dir, r#"[{ file = "plugins/Bad-Name.rs" }]"#).contains("Rust identifier"));
        assert!(
            error(
                &dir,
                r#"[{ path = "crates/audit-log" }, { path = "crates/../crates/audit-log" }]"#
            )
            .contains("more than once")
        );
        assert!(
            error(
                &dir,
                r#"[{ file = "plugins/policy.rs" }, { file = "plugins/policy.rs" }]"#
            )
            .contains("more than once")
        );
    }

    #[test]
    fn unknown_keys_are_rejected() {
        #[derive(Deserialize)]
        struct T {
            #[allow(dead_code)]
            plugins: Vec<PluginEntry>,
        }
        assert!(toml::from_str::<T>(r#"plugins = [{ path = "x", nope = 1 }]"#).is_err());
    }
}
