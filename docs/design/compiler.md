# Compiler

> Status: draft. Names marked *provisional* may change.

The `gigglefactory` CLI is the compiler. Its input is an
[agent project](glossary.md#agent-project) and its output is a
[giggleagent](glossary.md#giggleagent).

## Input: the agent project

```text
my-agent/
├── giggleagent.toml   # manifest (provisional name)
├── instructions.md    # the agent's own instructions to the model
└── skills/            # skills that belong to this project
    └── summarize-pr/
```

The manifest describes the agent:

| Part | What it says |
|---|---|
| Agent | The agent's name (which becomes the binary's name and the name in `/v1/models`), its optional instructions file (without one the agent has no system prompt of its own), and `client_system_prompt` (`append`, `replace` or `ignore`: how a client's own system messages combine with the instructions). |
| Skills | Which skills to include: a path to a skill directory, or a [skill crate](skills.md#skill-crates-decided) by its moon project id (`{ project = "pirate-voice" }`). A path entry can be `{ path, giggle }`, choosing a giggle skill from the skill's `giggle.toml`, or `"spec"`; without a choice the sidecar's default is used. See [skills.md](skills.md#giggle-skills-the-format-decided). |
| Model | Default limits. Endpoints, keys and the model id are not included; they are run-time settings (`INFERENCE_BASE_URL`, `INFERENCE_API_KEY`, `INFERENCE_MODEL`). |
| Plugins | Which plugins to include, in order: a plugin crate by its moon project id (`{ project = "audit-log" }`) or an inline `.rs` file in the project (`{ file = "plugins/tool_policy.rs" }`). Their settings are run-time environment variables. See [plugins.md](plugins.md#how-plugins-work-decided). |
| UX adapters | `ux = ["openai", "cli"]`: which adapters to include, in order. `openai` adds the `serve` subcommand and `cli` adds the top-level `-m` / `--message` option (`agent -m "message"`); with neither given, the first adapter's default runs. The default is `["openai"]`. |

## Commands (provisional)

| Command | Does |
|---|---|
| `gigglefactory new` | Creates an agent project. |
| `gigglefactory check` | **Built.** Resolves and validates the project without building it, prints which implementation each skill uses, and warns on spec drift. |
| `gigglefactory build` | **Built.** Builds the giggleagent (after the same validation as `check`). |
| `gigglefactory spec-hash <skill-dir>` | **Built.** Prints a skill's spec hash, to record as a giggle skill's `spec_hash`. |
| `gigglefactory run` | Builds the giggleagent and starts it locally. |

## Key flows

```mermaid
flowchart TD
    read["Read the manifest"] --> resolve["Resolve skills<br/>(core skills, project skills, other paths)"]
    resolve --> validate["Validate"]
    validate --> choose["Choose one giggle skill per skill<br/>(the manifest's choice, else the sidecar default, else the spec skill)"]
    choose --> generate["Generate a Cargo project"]
    generate --> cargo["cargo build"]
    cargo --> out["giggleagent binary"]
```

### Validation

`check` and `build` stop with a clear error when:

- a skill can't be found;
- a `SKILL.md` breaks the Agent Skills standard (for example, a missing
  `description`, or a `name` that doesn't match its directory);
- a sidecar manifest is malformed, or names a giggle skill that doesn't exist;
- the manifest asks for a giggle skill the skill doesn't have;
- two skills have the same name.

They warn when a chosen giggle skill was written against a different
[spec hash](glossary.md#spec-hash) than the skill's current one (see
[skills.md](skills.md#several-giggle-skills-per-skill)).

### The generated Cargo project

The compiler writes a Cargo project into a build directory, not into the
agent project's source. That project:

- depends on the layer crates (see the [overview](overview.md#component-map-provisional))
  at the same version as the compiler;
- depends on each chosen giggle skill's crate;
- uses the [embed library](skills.md#embed-library) to embed the spec files of
  every skill that runs as a spec skill;
- contains generated startup code that registers the skills, plugins and UX
  adapters with the harness and bakes in the agent's instructions and default
  model.

Then the compiler runs `cargo build` on it and copies the binary out. The
generated project is never edited by hand.

### Reproducible builds

The same agent project, compiler version and lock file should give the same
giggleagent. That needs a lock file that pins the generated project's
dependencies; where it lives is an open question below.

## Run-time configuration

A giggleagent reads its deployment settings when it starts, from environment
variables or a config file: provider API keys and endpoints, the server's
address and port, log level, limits, and plugin settings. Anything secret is
read at run time only and is never compiled in.

## Build requirements

Building a giggleagent needs a Rust toolchain on the build machine. Running
one does not. The devcontainer doesn't install Rust yet; adding it is a
Rulesy rule (see [.devcontainer/AGENTS.md](../../.devcontainer/AGENTS.md)).

## Open questions

- Where does the lock file for the generated project live, and is it
  committed with the agent project?
- How do core skills reach the compiler: bundled inside the CLI, or fetched
  as crates at the compiler's version?
- Should the compiler support cross-compiling (for example, building a Linux
  giggleagent on macOS), and building container images?
- Should agent projects be able to pull skills from a Git URL or a registry,
  not only from local paths?
- Does `run` rebuild on every change, or watch the project?
