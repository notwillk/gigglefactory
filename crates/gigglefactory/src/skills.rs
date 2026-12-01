//! Static skills: resolving the manifest's `skills` entries, the sidecar
//! `giggle.toml`, which implementation (spec or giggle skill) to compile in,
//! the spec hash, and the generated embedding code. See docs/design/skills.md.

use crate::core_crates::{self, CoreCrate};
use crate::moon::Projects;
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Files in a skill directory that belong to gigglefactory, not to the spec;
/// they are never embedded or hashed.
const NOT_SPEC_FILES: [&str; 2] = ["giggle.toml", "giggle"];

/// The sidecar's file name.
const SIDECAR: &str = "giggle.toml";

/// `giggle = "spec"` in a skills entry forces the markdown.
const SPEC: &str = "spec";

/// One entry of the manifest's `skills`: a path, or a table that can choose
/// the implementation.
#[derive(Deserialize)]
#[serde(untagged)]
pub enum SkillEntry {
    Path(PathBuf),
    Table(SkillTable),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillTable {
    /// A skill directory inside the agent project, relative to it.
    path: Option<PathBuf>,
    /// A skill crate: the id of the moon project it is (one skill each).
    project: Option<String>,
    /// A giggle skill name from the sidecar, or `"spec"` (path skills only).
    giggle: Option<String>,
}

/// Where a skill comes from.
enum Source<'a> {
    Path(&'a Path),
    Project(&'a str),
}

impl SkillEntry {
    fn source(&self) -> Result<Source<'_>> {
        match self {
            SkillEntry::Path(path) => Ok(Source::Path(path)),
            SkillEntry::Table(table) => match (&table.path, &table.project) {
                (Some(path), None) => Ok(Source::Path(path)),
                (None, Some(id)) if table.giggle.is_some() => bail!(
                    "skill project `{id}`: `giggle` only applies to path skills (a skill crate chooses its own implementation)"
                ),
                (None, Some(id)) => Ok(Source::Project(id)),
                _ => bail!("a `skills` table needs exactly one of `path` or `project`"),
            },
        }
    }

    fn choice(&self) -> Option<&str> {
        match self {
            SkillEntry::Path(_) => None,
            SkillEntry::Table(table) => table.giggle.as_deref(),
        }
    }
}

/// The sidecar `giggle.toml` in a skill directory.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sidecar {
    /// The giggle skill used when the manifest doesn't choose.
    default: Option<String>,
    #[serde(default)]
    giggle: Vec<SidecarGiggle>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SidecarGiggle {
    name: String,
    /// The giggle skill crate's directory, relative to the skill directory.
    path: PathBuf,
    /// The spec hash this giggle skill was written against.
    spec_hash: String,
}

/// Which implementation of a skill is compiled in.
pub enum Implementation {
    Spec,
    Giggle {
        name: String,
        crate_name: String,
        crate_dir: PathBuf,
    },
    /// A skill crate (a moon project): it embeds its own spec and chooses its
    /// own implementation; the agent just calls its `skill()`.
    SkillCrate {
        project: String,
        krate: CoreCrate,
    },
}

/// A validated static skill, ready to embed.
pub struct ResolvedSkill {
    pub name: String,
    /// Spec files as (relative path with `/`, absolute path), sorted. Empty
    /// for a skill crate, which embeds its own.
    pub files: Vec<(String, String)>,
    pub implementation: Implementation,
}

impl ResolvedSkill {
    /// One line for `gigglefactory check`.
    pub fn summary(&self) -> String {
        match &self.implementation {
            Implementation::Spec => format!("skill {}: spec", self.name),
            Implementation::Giggle {
                name, crate_name, ..
            } => format!(
                "skill {}: giggle skill {name} (crate {crate_name})",
                self.name
            ),
            Implementation::SkillCrate { project, krate } => format!(
                "skill {}: project {project} (crate {})",
                self.name, krate.crate_name
            ),
        }
    }
}

/// Validate every entry and choose its implementation. Warnings (such as
/// spec drift) are appended to `warnings`.
pub fn resolve(
    project: &Path,
    projects: Projects,
    entries: &[SkillEntry],
    warnings: &mut Vec<String>,
) -> Result<Vec<ResolvedSkill>> {
    let mut resolved: Vec<ResolvedSkill> = Vec::new();
    for entry in entries {
        let path = match entry.source()? {
            Source::Path(path) => path,
            Source::Project(id) => {
                let skill = skill_crate(projects, id)?;
                if resolved.iter().any(|s| s.name == skill.name) {
                    bail!("duplicate skill name `{}`", skill.name);
                }
                resolved.push(skill);
                continue;
            }
        };
        let dir = project
            .join(path)
            .canonicalize()
            .with_context(|| format!("skill directory {} not found", path.display()))?;
        let dir_name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .with_context(|| format!("skill directory {} has no usable name", dir.display()))?
            .to_string();
        let skill_md = dir.join("SKILL.md");
        let text = fs::read_to_string(&skill_md)
            .with_context(|| format!("skill `{dir_name}`: reading {}", skill_md.display()))?;
        let skill = giggle_harness::skill::parse_skill_md(&text)
            .map_err(|e| anyhow::anyhow!("skill `{dir_name}` ({}): {e}", skill_md.display()))?;
        giggle_harness::skill::check_dir(&skill, &dir_name)
            .map_err(|e| anyhow::anyhow!("{}: {e}", skill_md.display()))?;
        if resolved.iter().any(|s| s.name == skill.name) {
            bail!("duplicate skill name `{}`", skill.name);
        }
        let files = spec_files(&dir)?;
        let implementation = choose(&dir, &skill.name, entry.choice(), &files, warnings)?;
        resolved.push(ResolvedSkill {
            name: skill.name,
            files,
            implementation,
        });
    }
    Ok(resolved)
}

/// A skill crate, the moon project `id`: its spec (`spec/SKILL.md`) is
/// validated here, and its name must match the crate's directory.
fn skill_crate(projects: Projects, id: &str) -> Result<ResolvedSkill> {
    let krate = projects(id)
        .and_then(|root| core_crates::at(&root))
        .with_context(|| format!("skill project `{id}`"))?;
    let skill_md = krate.crate_dir.join("spec").join("SKILL.md");
    let text = fs::read_to_string(&skill_md)
        .with_context(|| format!("skill project `{id}`: reading {}", skill_md.display()))?;
    let skill = giggle_harness::skill::parse_skill_md(&text)
        .map_err(|e| anyhow::anyhow!("skill project `{id}` ({}): {e}", skill_md.display()))?;
    giggle_harness::skill::check_dir(&skill, &krate.name)
        .map_err(|e| anyhow::anyhow!("{}: {e}", skill_md.display()))?;
    Ok(ResolvedSkill {
        name: skill.name,
        files: Vec::new(),
        implementation: Implementation::SkillCrate {
            project: id.to_string(),
            krate,
        },
    })
}

/// Pick the implementation: the manifest's choice, else the sidecar's
/// default, else the spec.
fn choose(
    dir: &Path,
    skill: &str,
    choice: Option<&str>,
    files: &[(String, String)],
    warnings: &mut Vec<String>,
) -> Result<Implementation> {
    let sidecar_path = dir.join(SIDECAR);
    let sidecar: Option<Sidecar> = if sidecar_path.exists() {
        let text = fs::read_to_string(&sidecar_path)
            .with_context(|| format!("reading {}", sidecar_path.display()))?;
        Some(toml::from_str(&text).with_context(|| format!("parsing {}", sidecar_path.display()))?)
    } else {
        None
    };
    if let Some(sidecar) = &sidecar
        && let Some(default) = &sidecar.default
        && !sidecar.giggle.iter().any(|g| &g.name == default)
    {
        bail!(
            "{}: `default = \"{default}\"` is not one of its giggle skills",
            sidecar_path.display()
        );
    }
    let wanted = match choice {
        Some(SPEC) => return Ok(Implementation::Spec),
        Some(name) => name.to_string(),
        None => match sidecar.as_ref().and_then(|s| s.default.clone()) {
            Some(default) => default,
            None => return Ok(Implementation::Spec),
        },
    };
    let Some(sidecar) = &sidecar else {
        bail!("skill `{skill}` has no {SIDECAR}, so it has no giggle skill `{wanted}`");
    };
    let Some(giggle) = sidecar.giggle.iter().find(|g| g.name == wanted) else {
        let known: Vec<&str> = sidecar.giggle.iter().map(|g| g.name.as_str()).collect();
        bail!(
            "skill `{skill}` has no giggle skill `{wanted}` (known: {}; or \"spec\")",
            known.join(", ")
        );
    };

    let crate_dir = dir.join(&giggle.path);
    let cargo_toml = crate_dir.join("Cargo.toml");
    let manifest: toml::Table =
        toml::from_str(&fs::read_to_string(&cargo_toml).with_context(|| {
            format!(
                "giggle skill `{skill}/{wanted}`: reading {}",
                cargo_toml.display()
            )
        })?)
        .with_context(|| format!("parsing {}", cargo_toml.display()))?;
    let crate_name = manifest
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .with_context(|| format!("{} has no [package] name", cargo_toml.display()))?
        .to_string();

    let current = spec_hash_of(files)?;
    if current != giggle.spec_hash {
        warnings.push(format!(
            "giggle skill `{skill}/{wanted}` was written against spec {}, but the spec is now {current}; check it still matches, then update spec_hash in {}",
            giggle.spec_hash,
            sidecar_path.display()
        ));
    }
    Ok(Implementation::Giggle {
        name: wanted,
        crate_name,
        crate_dir: crate_dir
            .canonicalize()
            .with_context(|| format!("locating {}", crate_dir.display()))?,
    })
}

/// The spec hash of a skill directory (`gigglefactory spec-hash`).
pub fn spec_hash(dir: &Path) -> Result<String> {
    spec_hash_of(&spec_files(dir)?)
}

/// SHA-256 over the spec files, sorted by relative path: for each, the path,
/// a NUL byte, the length as a little-endian u64, then the bytes.
fn spec_hash_of(files: &[(String, String)]) -> Result<String> {
    let mut hasher = Sha256::new();
    for (relative, absolute) in files {
        let bytes = fs::read(absolute).with_context(|| format!("reading {absolute}"))?;
        hasher.update(relative.as_bytes());
        hasher.update([0u8]);
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!("sha256:{hex}"))
}

/// The spec files of a skill directory: everything except gigglefactory's
/// own files, sorted by relative path.
fn spec_files(dir: &Path) -> Result<Vec<(String, String)>> {
    let mut files = Vec::new();
    collect(dir, dir, &mut files)?;
    files.sort();
    Ok(files)
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = entry?.path();
        let relative = path.strip_prefix(root).expect("under root");
        if dir == root
            && relative
                .to_str()
                .is_some_and(|r| NOT_SPEC_FILES.contains(&r))
        {
            continue;
        }
        if path.is_dir() {
            collect(root, &path, out)?;
        } else {
            let relative = relative
                .to_str()
                .with_context(|| format!("non-UTF-8 path {}", path.display()))?
                .replace('\\', "/");
            let absolute = path
                .to_str()
                .with_context(|| format!("non-UTF-8 path {}", path.display()))?
                .to_string();
            out.push((relative, absolute));
        }
    }
    Ok(())
}

/// Generated code for the resolved skills.
pub struct SkillsCode {
    /// The `EmbeddedSkill` array entries (spec files, `include_bytes!`).
    pub specs: String,
    /// The `StaticSkill` constructors, one per skill, in the same order.
    pub constructors: String,
    /// Cargo dependency lines for the chosen giggle skill crates and skill
    /// crates.
    pub deps: String,
    /// How many entries `specs` has (skill crates embed their own spec).
    pub spec_count: usize,
}

pub fn code(skills: &[ResolvedSkill]) -> Result<SkillsCode> {
    let mut out = SkillsCode {
        specs: String::new(),
        constructors: String::new(),
        deps: String::new(),
        spec_count: 0,
    };
    for skill in skills {
        if let Implementation::SkillCrate { krate, .. } = &skill.implementation {
            out.deps.push_str(&krate.dep_line()?);
            out.constructors
                .push_str(&format!("        {}::skill(),\n", krate.ident()));
            continue;
        }
        let index = out.spec_count;
        out.spec_count += 1;
        out.specs.push_str(&format!(
            "    giggle_embed::EmbeddedSkill {{\n        dir: {:?},\n        files: &[\n",
            skill.name
        ));
        for (relative, absolute) in &skill.files {
            out.specs.push_str(&format!(
                "            giggle_embed::EmbeddedFile {{ path: {relative:?}, bytes: include_bytes!({absolute:?}) }},\n"
            ));
        }
        out.specs.push_str("        ],\n    },\n");
        match &skill.implementation {
            // Handled above: skill crates have no entry in SPECS.
            Implementation::SkillCrate { .. } => unreachable!(),
            Implementation::Spec => out.constructors.push_str(&format!(
                "        giggle_harness::StaticSkill::spec(&SPECS[{index}]),\n"
            )),
            Implementation::Giggle {
                crate_name,
                crate_dir,
                ..
            } => {
                let crate_dir = crate_dir.to_string_lossy();
                if crate_dir.contains(['"', '\\']) {
                    bail!("unsupported characters in the giggle skill path {crate_dir}");
                }
                out.deps
                    .push_str(&format!("{crate_name} = {{ path = \"{crate_dir}\" }}\n"));
                out.constructors.push_str(&format!(
                    "        giggle_harness::StaticSkill::giggle(&SPECS[{index}], {}::giggle_skill(&SPECS[{index}])),\n",
                    crate_name.replace('-', "_")
                ));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_skill(files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "giggle-skills-test-{}-{}",
            std::process::id(),
            files.len() * 7 + files.first().map_or(0, |f| f.1.len())
        ));
        let _ = fs::remove_dir_all(&dir);
        for (path, contents) in files {
            let path = dir.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }
        dir
    }

    #[test]
    fn spec_hash_ignores_gigglefactory_files_and_tracks_spec_changes() {
        let dir = temp_skill(&[("SKILL.md", "a"), ("scripts/x.sh", "b")]);
        let before = spec_hash(&dir).unwrap();
        assert!(before.starts_with("sha256:") && before.len() == 7 + 64);
        fs::write(dir.join("giggle.toml"), "default = \"v1\"").unwrap();
        fs::create_dir_all(dir.join("giggle/v1")).unwrap();
        fs::write(dir.join("giggle/v1/lib.rs"), "x").unwrap();
        assert_eq!(spec_hash(&dir).unwrap(), before);
        fs::write(dir.join("SKILL.md"), "changed").unwrap();
        assert_ne!(spec_hash(&dir).unwrap(), before);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn skill_entries_parse_as_paths_or_tables() {
        #[derive(Deserialize)]
        struct T {
            skills: Vec<SkillEntry>,
        }
        let t: T = toml::from_str(
            r#"skills = ["a", { path = "b" }, { path = "c", giggle = "spec" }, { project = "d" },
                { path = "e", project = "e" }, {}, { project = "f", giggle = "v1" }]"#,
        )
        .unwrap();
        assert!(matches!(t.skills[0].source().unwrap(), Source::Path(p) if p == Path::new("a")));
        assert!(matches!(t.skills[1].source().unwrap(), Source::Path(p) if p == Path::new("b")));
        assert_eq!(t.skills[1].choice(), None);
        assert_eq!(t.skills[2].choice(), Some("spec"));
        assert!(matches!(
            t.skills[3].source().unwrap(),
            Source::Project("d")
        ));
        let both = t.skills[4].source().err().unwrap().to_string();
        assert!(
            both.contains("exactly one of `path` or `project`"),
            "{both}"
        );
        assert!(t.skills[5].source().is_err());
        let giggle = t.skills[6].source().err().unwrap().to_string();
        assert!(
            giggle.contains("`giggle` only applies to path skills"),
            "{giggle}"
        );
        assert!(toml::from_str::<T>(r#"skills = [{ path = "b", nope = 1 }]"#).is_err());
        assert!(toml::from_str::<T>(r#"skills = [{ library = "b" }]"#).is_err());
    }

    /// A workspace with one skill crate, the moon project `demo` at
    /// `skills/demo`, whose spec is named `skill_name`.
    fn workspace(skill_name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "giggle-skill-crates-{}-{skill_name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("skills/demo/spec")).unwrap();
        fs::write(
            dir.join("skills/demo/Cargo.toml"),
            "[package]\nname = \"skill-demo\"\n",
        )
        .unwrap();
        fs::write(
            dir.join("skills/demo/spec/SKILL.md"),
            format!("---\nname: {skill_name}\ndescription: A demo.\n---\nbody\n"),
        )
        .unwrap();
        dir
    }

    fn project_entry(id: &str) -> SkillEntry {
        SkillEntry::Table(SkillTable {
            path: None,
            project: Some(id.into()),
            giggle: None,
        })
    }

    /// Resolve with a fake `moon project`: ids are directories under
    /// `<workspace>/skills`.
    fn resolve_in(workspace: &Path, entries: &[SkillEntry]) -> Result<Vec<ResolvedSkill>> {
        let projects = |id: &str| -> Result<PathBuf> {
            let root = workspace.join("skills").join(id);
            if root.is_dir() {
                Ok(root)
            } else {
                bail!("no moon project `{id}`")
            }
        };
        resolve(Path::new("."), &projects, entries, &mut Vec::new())
    }

    fn error(workspace: &Path, entries: &[SkillEntry]) -> String {
        resolve_in(workspace, entries)
            .err()
            .map(|e| format!("{e:#}"))
            .unwrap_or_default()
    }

    #[test]
    fn skill_crates_resolve_by_project_and_call_the_crate() {
        let dir = workspace("demo");
        let resolved = resolve_in(&dir, &[project_entry("demo")]).unwrap();
        assert_eq!(
            resolved[0].summary(),
            "skill demo: project demo (crate skill-demo)"
        );
        let code = code(&resolved).unwrap();
        assert_eq!(code.spec_count, 0);
        assert_eq!(code.specs, "");
        assert_eq!(code.constructors, "        skill_demo::skill(),\n");
        assert!(code.deps.starts_with("skill-demo = { path = "));

        let err = error(&dir, &[project_entry("demo"), project_entry("demo")]);
        assert_eq!(err, "duplicate skill name `demo`");
        let err = error(&dir, &[project_entry("nope")]);
        assert!(err.contains("no moon project `nope`"), "{err}");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_skill_crate_spec_must_be_named_after_its_directory() {
        let dir = workspace("other");
        let err = error(&dir, &[project_entry("demo")]);
        assert!(err.contains("other"), "{err}");
        fs::remove_dir_all(dir).unwrap();
    }
}
