//! gigglefactory: compiles an agent project into a giggleagent binary.
//!
//! Two runtimes so far:
//! - `agent` (default): the layered runtime (giggle-inference, giggle-core,
//!   giggle-harness, giggle-ux-openai), with the project's instructions as
//!   the system prompt and its static skills embedded (giggle-embed).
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
    /// Static skills: skill directories, relative to the project.
    skills: Option<Vec<PathBuf>>,
    /// Default turn cap; the giggleagent's `--max-turns` overrides it.
    max_turns: Option<u32>,
    /// UX adapters to compile in, in order; the first one's default
    /// command runs when no subcommand is given. Default: ["openai"].
    ux: Option<Vec<String>>,
}

/// A UX adapter the compiler knows: manifest name, crate, generated enum
/// variant, the subcommands it contributes (which must not overlap), and
/// whether it takes the top-level `--message` option (at most one may).
struct UxAdapter {
    name: &'static str,
    krate: &'static str,
    variant: &'static str,
    commands: &'static [&'static str],
    message: bool,
}

const UX_ADAPTERS: &[UxAdapter] = &[
    UxAdapter {
        name: "openai",
        krate: "giggle-ux-openai",
        variant: "Openai",
        commands: &["serve"],
        message: false,
    },
    UxAdapter {
        name: "cli",
        krate: "giggle-ux-cli",
        variant: "Cli",
        commands: &[],
        message: true,
    },
];

/// The default for `max_turns` when the manifest leaves it out.
const DEFAULT_MAX_TURNS: u32 = 16;

/// Files in a skill directory that belong to gigglefactory, not to the spec
/// (see docs/design/skills.md); they are never embedded.
const NOT_SPEC_FILES: [&str; 2] = ["giggle.toml", "giggle"];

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
    if agent.instructions.is_some()
        || agent.client_system_prompt.is_some()
        || agent.skills.is_some()
        || agent.max_turns.is_some()
        || agent.ux.is_some()
    {
        bail!(
            "`instructions`, `client_system_prompt`, `skills`, `max_turns` and `ux` only apply to runtime = \"agent\""
        );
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
    let max_turns = agent.max_turns.unwrap_or(DEFAULT_MAX_TURNS);
    if max_turns == 0 {
        bail!("`max_turns` must be at least 1");
    }
    let skills = skills_code(project, agent.skills.as_deref().unwrap_or_default())?;
    let ux = ux_code(agent.ux.as_deref())?;
    let fill = |template: &str| {
        template
            // First: the adapter dependency lines contain {{crates_dir}}.
            .replace("{{ux_deps}}", &ux.deps)
            .replace("{{name}}", &agent.name)
            .replace("{{crates_dir}}", &crates_dir)
            .replace("{{client_system_prompt}}", "Append")
            .replace("{{max_turns}}", &max_turns.to_string())
            .replace("{{skills}}", &skills)
            .replace("{{ux}}", &ux.items)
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

/// Generated code for the chosen UX adapters.
struct UxCode {
    /// Cargo dependency lines (containing `{{crates_dir}}`).
    deps: String,
    /// The `Args` struct, the `Command` enum (if any adapter has
    /// subcommands), and `async fn dispatch(args, agent) -> i32`.
    items: String,
}

/// Validate the manifest's `ux` list (non-empty, known, no duplicates, no
/// overlapping subcommands, at most one owner of `--message`) and generate the
/// command line and dispatch for it.
fn ux_code(ux: Option<&[String]>) -> Result<UxCode> {
    let names: Vec<&str> = match ux {
        None => vec!["openai"],
        Some(list) => list.iter().map(String::as_str).collect(),
    };
    if names.is_empty() {
        bail!(
            "`ux` must list at least one adapter (known: {})",
            known_ux()
        );
    }
    let mut chosen: Vec<&UxAdapter> = Vec::new();
    for name in &names {
        let Some(adapter) = UX_ADAPTERS.iter().find(|a| a.name == *name) else {
            bail!("unknown ux adapter `{name}` (known: {})", known_ux());
        };
        if chosen.iter().any(|a| a.name == adapter.name) {
            bail!("ux adapter `{name}` is listed twice");
        }
        for command in adapter.commands {
            if let Some(other) = chosen.iter().find(|a| a.commands.contains(command)) {
                bail!(
                    "ux adapters `{}` and `{}` both provide the `{command}` subcommand",
                    other.name,
                    adapter.name
                );
            }
        }
        if adapter.message
            && let Some(other) = chosen.iter().find(|a| a.message)
        {
            bail!(
                "ux adapters `{}` and `{}` both take the top-level --message option",
                other.name,
                adapter.name
            );
        }
        chosen.push(adapter);
    }
    let module = |a: &UxAdapter| a.krate.replace('-', "_");
    let with_commands: Vec<&&UxAdapter> =
        chosen.iter().filter(|a| !a.commands.is_empty()).collect();
    let messenger = chosen.iter().find(|a| a.message);

    let mut deps = String::new();
    for adapter in &chosen {
        deps.push_str(&format!(
            "{} = {{ path = \"{{{{crates_dir}}}}/{}\" }}\n",
            adapter.krate, adapter.krate
        ));
    }

    // The command line.
    let mut items = String::from(
        "#[derive(Parser)]\n\
         #[command(name = AGENT_NAME, about = \"A giggleagent built by gigglefactory\")]\n\
         struct Args {\n    \
         /// Most assistant turns per request (overrides the manifest's max_turns).\n    \
         #[arg(long, global = true, default_value_t = DEFAULT_MAX_TURNS, value_parser = clap::value_parser!(u32).range(1..))]\n    \
         max_turns: u32,\n",
    );
    if let Some(adapter) = messenger {
        items.push_str(&format!(
            "    #[command(flatten)]\n    message: {}::MessageArgs,\n",
            module(adapter)
        ));
    }
    if !with_commands.is_empty() {
        items.push_str("    #[command(subcommand)]\n    command: Option<Command>,\n");
    }
    items.push_str("}\n");
    if !with_commands.is_empty() {
        items.push_str("\n/// The subcommands of every UX adapter compiled in.\n#[derive(clap::Subcommand)]\nenum Command {\n");
        for adapter in &with_commands {
            items.push_str(&format!(
                "    #[command(flatten)]\n    {}({}::Commands),\n",
                adapter.variant,
                module(adapter)
            ));
        }
        items.push_str("}\n");
    }

    // Dispatch: --message wins, then a subcommand, then the first adapter's
    // default (help, for an adapter that has no default command).
    let default = if chosen[0].commands.is_empty() {
        "{\n            let _ = <Args as clap::CommandFactory>::command().print_help();\n            2\n        }"
            .to_string()
    } else {
        format!(
            "{m}::dispatch({m}::default_command(), agent).await",
            m = module(chosen[0])
        )
    };
    items.push_str("\nasync fn dispatch(args: Args, agent: AgentDefinition) -> i32 {\n");
    if let Some(adapter) = messenger {
        items.push_str(&format!(
            "    if let Some(message) = args.message.message {{\n        return {}::send(message, agent).await;\n    }}\n",
            module(adapter)
        ));
    }
    if with_commands.is_empty() {
        items.push_str(&format!("    let _ = &agent;\n    {default}\n}}\n"));
    } else {
        items.push_str("    match args.command {\n");
        for adapter in &with_commands {
            items.push_str(&format!(
                "        Some(Command::{}(command)) => {}::dispatch(command, agent).await,\n",
                adapter.variant,
                module(adapter)
            ));
        }
        items.push_str(&format!("        None => {default},\n    }}\n}}\n"));
    }
    Ok(UxCode { deps, items })
}

fn known_ux() -> String {
    UX_ADAPTERS
        .iter()
        .map(|a| format!("\"{}\"", a.name))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Validate each static skill and generate the `EmbeddedSkill` entries that
/// embed its spec files unmodified with `include_bytes!`.
fn skills_code(project: &Path, skills: &[PathBuf]) -> Result<String> {
    let mut code = String::new();
    let mut names: Vec<String> = Vec::new();
    for path in skills {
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
        if names.contains(&skill.name) {
            bail!("duplicate skill name `{}`", skill.name);
        }
        names.push(skill.name);

        let mut files = Vec::new();
        collect_spec_files(&dir, &dir, &mut files)?;
        files.sort();
        code.push_str(&format!(
            "    giggle_embed::EmbeddedSkill {{\n        dir: {dir_name:?},\n        files: &[\n"
        ));
        for (relative, absolute) in files {
            code.push_str(&format!(
                "            giggle_embed::EmbeddedFile {{ path: {relative:?}, bytes: include_bytes!({absolute:?}) }},\n"
            ));
        }
        code.push_str("        ],\n    },\n");
    }
    Ok(code)
}

/// Every file under `dir` except gigglefactory's own, as (relative path with
/// `/` separators, absolute path).
fn collect_spec_files(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) -> Result<()> {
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
            collect_spec_files(root, &path, out)?;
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
