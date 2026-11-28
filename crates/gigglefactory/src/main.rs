//! gigglefactory: compiles an agent project into a giggleagent binary.
//!
//! Spike: one manifest field (`[agent] name`), one hardcoded runtime (an
//! OpenAI-spec proxy). The real layers from docs/design come later.

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const CARGO_TEMPLATE: &str = include_str!("../templates/Cargo.toml.tmpl");
const MAIN_TEMPLATE: &str = include_str!("../templates/main.rs.tmpl");

#[derive(Parser)]
#[command(
    name = "gigglefactory",
    version,
    about = "Compile agent projects into giggleagents"
)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Build the giggleagent for an agent project into <project>/bin/<name>.
    Build {
        /// Agent project directory (contains giggleagent.toml).
        project: PathBuf,
        /// Build with optimizations.
        #[arg(long)]
        release: bool,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    agent: AgentSection,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentSection {
    name: String,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Cmd::Build { project, release } => build(&project, release),
    }
}

fn build(project: &Path, release: bool) -> Result<()> {
    let manifest_path = project.join("giggleagent.toml");
    let text = fs::read_to_string(&manifest_path)
        .with_context(|| format!("reading {}", manifest_path.display()))?;
    let manifest: Manifest =
        toml::from_str(&text).with_context(|| format!("parsing {}", manifest_path.display()))?;
    let name = manifest.agent.name;
    validate_name(&name)?;

    // Generate the giggleagent crate.
    let build_dir = project.join(".giggle").join("build");
    fs::create_dir_all(build_dir.join("src"))
        .with_context(|| format!("creating {}", build_dir.display()))?;
    write_if_changed(
        &build_dir.join("Cargo.toml"),
        &CARGO_TEMPLATE.replace("{{name}}", &name),
    )?;
    write_if_changed(
        &build_dir.join("src").join("main.rs"),
        &MAIN_TEMPLATE.replace("{{name}}", &name),
    )?;

    // Build it.
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut cmd = Command::new(cargo);
    cmd.arg("build")
        .arg("--manifest-path")
        .arg(build_dir.join("Cargo.toml"));
    if release {
        cmd.arg("--release");
    }
    eprintln!("gigglefactory: building giggleagent `{name}`");
    let status = cmd.status().context("running cargo")?;
    if !status.success() {
        bail!("cargo build failed for giggleagent `{name}` ({status})");
    }

    // Copy the binary out.
    let profile = if release { "release" } else { "debug" };
    let built = build_dir.join("target").join(profile).join(&name);
    let bin_dir = project.join("bin");
    fs::create_dir_all(&bin_dir).with_context(|| format!("creating {}", bin_dir.display()))?;
    let out = bin_dir.join(&name);
    fs::copy(&built, &out)
        .with_context(|| format!("copying {} to {}", built.display(), out.display()))?;
    println!("{}", out.display());
    Ok(())
}

/// The agent name becomes the crate and binary name, so keep it to a safe subset.
fn validate_name(name: &str) -> Result<()> {
    let ok = name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !ok {
        bail!(
            "invalid agent name `{name}`: use lowercase letters, digits, `-` or `_`, starting with a letter"
        );
    }
    Ok(())
}

/// Leave unchanged files alone so cargo doesn't rebuild on every run.
fn write_if_changed(path: &Path, contents: &str) -> Result<()> {
    if fs::read_to_string(path).is_ok_and(|existing| existing == contents) {
        return Ok(());
    }
    fs::write(path, contents).with_context(|| format!("writing {}", path.display()))
}
