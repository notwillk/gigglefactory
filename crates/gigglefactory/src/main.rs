//! gigglefactory: compiles an agent project into a giggleagent binary.
//!
//! Two runtimes so far:
//! - `agent` (default): the layered runtime, built from giggle-inference,
//!   giggle-core and giggle-ux-openai, with the project's instructions baked
//!   in as the system prompt.
//! - `proxy`: the original spike, a raw OpenAI-spec proxy.

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const PROXY_CARGO: &str = include_str!("../templates/proxy/Cargo.toml.tmpl");
const PROXY_MAIN: &str = include_str!("../templates/proxy/main.rs.tmpl");
const AGENT_CARGO: &str = include_str!("../templates/agent/Cargo.toml.tmpl");
const AGENT_MAIN: &str = include_str!("../templates/agent/main.rs.tmpl");

/// Where the giggle-* crates live, for the generated crate's path
/// dependencies. Spike: the CLI must be built from this repository.
const CRATES_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");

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
    #[serde(default)]
    runtime: Runtime,
    /// Path to the system prompt, relative to the project (runtime = agent).
    instructions: Option<PathBuf>,
    /// How a client's own system messages combine with the instructions.
    client_system_prompt: Option<ClientSystemPrompt>,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Runtime {
    #[default]
    Agent,
    Proxy,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum ClientSystemPrompt {
    #[default]
    Append,
    Replace,
    Ignore,
}

/// The files of the generated crate, relative to its root.
struct Generated {
    files: Vec<(&'static str, Vec<u8>)>,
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
    let agent = manifest.agent;
    validate_name(&agent.name)?;
    let name = agent.name.clone();

    let generated = match agent.runtime {
        Runtime::Proxy => generate_proxy(&agent)?,
        Runtime::Agent => generate_agent(project, &agent)?,
    };

    // Write the generated crate.
    let build_dir = project.join(".giggle").join("build");
    fs::create_dir_all(build_dir.join("src"))
        .with_context(|| format!("creating {}", build_dir.display()))?;
    for (path, contents) in &generated.files {
        write_if_changed(&build_dir.join(path), contents)?;
    }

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

fn generate_proxy(agent: &AgentSection) -> Result<Generated> {
    if agent.instructions.is_some() || agent.client_system_prompt.is_some() {
        bail!("`instructions` and `client_system_prompt` only apply to runtime = \"agent\"");
    }
    let fill = |template: &str| template.replace("{{name}}", &agent.name).into_bytes();
    Ok(Generated {
        files: vec![
            ("Cargo.toml", fill(PROXY_CARGO)),
            ("src/main.rs", fill(PROXY_MAIN)),
        ],
    })
}

fn generate_agent(project: &Path, agent: &AgentSection) -> Result<Generated> {
    let Some(instructions) = &agent.instructions else {
        bail!("runtime = \"agent\" needs `instructions` (a path to the system prompt)");
    };
    let mode = agent.client_system_prompt.unwrap_or_default();
    if mode != ClientSystemPrompt::Append {
        bail!(
            "client_system_prompt = \"{}\" is not implemented yet (only \"append\" is)",
            format!("{mode:?}").to_lowercase()
        );
    }
    let instructions_path = project.join(instructions);
    // Read as bytes and embed unmodified.
    let instructions = fs::read(&instructions_path)
        .with_context(|| format!("reading {}", instructions_path.display()))?;
    String::from_utf8(instructions.clone())
        .with_context(|| format!("{} is not UTF-8", instructions_path.display()))?;

    let crates_dir = Path::new(CRATES_DIR)
        .canonicalize()
        .context("locating the giggle-* crates")?;
    let crates_dir = crates_dir.to_string_lossy();
    if crates_dir.contains(['"', '\\']) {
        bail!("unsupported characters in the crates path {crates_dir}");
    }
    let fill = |template: &str| {
        template
            .replace("{{name}}", &agent.name)
            .replace("{{crates_dir}}", &crates_dir)
            .replace("{{client_system_prompt}}", "Append")
            .into_bytes()
    };
    Ok(Generated {
        files: vec![
            ("Cargo.toml", fill(AGENT_CARGO)),
            ("src/main.rs", fill(AGENT_MAIN)),
            ("instructions.md", instructions),
        ],
    })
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
fn write_if_changed(path: &Path, contents: &[u8]) -> Result<()> {
    if fs::read(path).is_ok_and(|existing| existing == contents) {
        return Ok(());
    }
    fs::write(path, contents).with_context(|| format!("writing {}", path.display()))
}
