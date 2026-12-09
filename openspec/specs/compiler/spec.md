# compiler Specification

## Purpose
The `gigglefactory` CLI compiles an agent project (a `giggleagent.toml` manifest plus its skills and plugins) into a giggleagent, a single self-contained binary, and validates projects and skills along the way.

## Requirements

### Requirement: Build command
The system SHALL provide `gigglefactory build <project>`, which validates the agent project, generates a Cargo project for it, runs `cargo build` on that project and copies the resulting giggleagent binary to `<project>/bin/<name>`, where `<name>` is the manifest's agent name.

#### Scenario: Building a valid project
- **WHEN** a user runs `gigglefactory build my-agent` on a valid agent project whose agent name is `my-agent`
- **THEN** the build succeeds and the giggleagent binary exists at `my-agent/bin/my-agent`

### Requirement: Optimized builds
The system SHALL accept `gigglefactory build <project> --release`, which builds the giggleagent with optimizations and still copies it to `<project>/bin/<name>`.

#### Scenario: Release build
- **WHEN** a user runs `gigglefactory build my-agent --release`
- **THEN** an optimized giggleagent is written to `my-agent/bin/<name>`

### Requirement: Generated project lives in a build directory
The system SHALL write the generated Cargo project into a build directory, `<project>/.giggle/build/`, and never into the agent project's source files.

#### Scenario: Source files untouched
- **WHEN** a user builds an agent project
- **THEN** the generated Cargo project is written under `<project>/.giggle/build/`
- **AND** the manifest, instructions, skills and plugin files of the project are unchanged

### Requirement: Check command
The system SHALL provide `gigglefactory check <project>`, which resolves and validates the agent project without building it and prints which implementation (the spec, a named giggle skill, or a skill crate) each skill will use.

#### Scenario: Checking a project with a giggle skill
- **WHEN** a user runs `gigglefactory check` on a project whose `word-stats` skill uses its sidecar's default giggle skill `v1`
- **THEN** the command succeeds without building and prints that `word-stats` uses giggle skill `v1`

#### Scenario: Checking a project with a skill crate
- **WHEN** a user runs `gigglefactory check` on a project that includes `{ project = "pirate-voice" }`
- **THEN** the output contains `skill pirate-voice: project pirate-voice (crate skill-pirate-voice)`

### Requirement: Build validates like check
The system SHALL run the same resolution and validation as `check` before `build` generates or compiles anything, and SHALL stop the build on any validation error.

#### Scenario: Invalid project is not built
- **WHEN** a user runs `gigglefactory build` on a project that `check` would reject
- **THEN** the build exits non-zero with the same validation error and produces no new binary

### Requirement: Spec hash command
The system SHALL provide `gigglefactory spec-hash <skill-dir>`, which prints the skill directory's spec hash in the form `sha256:<hex>`, for recording as a giggle skill's `spec_hash`.

#### Scenario: Printing a spec hash
- **WHEN** a user runs `gigglefactory spec-hash skills/word-stats`
- **THEN** the command prints one `sha256:<64 hex digits>` value
- **AND** that value equals the `spec_hash` a sidecar records for a giggle skill written against the current spec

### Requirement: New command
The system SHALL provide `gigglefactory new`, which creates an agent project.

#### Scenario: Creating an agent project
- **WHEN** a user runs `gigglefactory new`
- **THEN** a new agent project with a `giggleagent.toml` manifest is created

### Requirement: Run command
The system SHALL provide `gigglefactory run`, which builds the giggleagent for an agent project and starts it locally.

#### Scenario: Building and starting an agent
- **WHEN** a user runs `gigglefactory run` on a valid agent project
- **THEN** the giggleagent is built and then started on the local machine

### Requirement: Manifest file
The system SHALL read the agent project's manifest from `giggleagent.toml` in the project directory, with the agent's settings in an `[agent]` table, and SHALL stop with a clear error when the file is missing or cannot be parsed.

#### Scenario: Missing manifest
- **WHEN** a user runs `gigglefactory check` on a directory with no `giggleagent.toml`
- **THEN** the command exits non-zero with an error naming the manifest path

### Requirement: Agent name
The system SHALL use the manifest's `[agent] name` as the giggleagent binary's name and as the model name the agent reports in `/v1/models`.

#### Scenario: Name becomes binary and model name
- **WHEN** a project with `name = "proxyagent"` is built
- **THEN** the binary is `<project>/bin/proxyagent`
- **AND** the giggleagent's `/v1/models` lists `proxyagent`

### Requirement: Optional instructions file
The system SHALL accept an optional `[agent] instructions` path, relative to the project, and SHALL embed that file into the giggleagent unmodified as the agent's own instructions.

#### Scenario: Instructions embedded unmodified
- **WHEN** a project sets `instructions = "instructions.md"` and is built
- **THEN** the giggleagent sends the exact contents of `instructions.md` to the model as its system prompt when it has no skills and the client sends no system message

### Requirement: No instructions means no system prompt of its own
The system SHALL build a giggleagent with no system prompt of its own when the manifest has no `instructions` key and the agent has no skills.

#### Scenario: Agent without instructions
- **WHEN** a project with no `instructions` and no skills is built and receives a request with only a user message
- **THEN** the model receives only that user message, with no system message

### Requirement: Client system prompt mode
The system SHALL accept `[agent] client_system_prompt` with the values `append`, `replace` or `ignore`, defaulting to `append` when it is absent, and SHALL compile the chosen mode into the giggleagent.

#### Scenario: Default mode
- **WHEN** a manifest has no `client_system_prompt`
- **THEN** the giggleagent combines client system messages using `append`

#### Scenario: Explicit mode
- **WHEN** a manifest sets `client_system_prompt = "ignore"`
- **THEN** the build succeeds and the giggleagent applies the `ignore` mode

### Requirement: Skills entries in the manifest
The system SHALL accept `[agent] skills` as a list whose entries are a path to a skill directory (a string or `{ path }`), `{ path, giggle }` choosing a giggle skill by name or `"spec"`, or `{ project = "<id>" }` naming a skill crate by its moon project id; path and project entries MAY be mixed.

#### Scenario: Mixed skills entries
- **WHEN** a manifest has `skills = ["skills/a", { path = "skills/b", giggle = "spec" }, { project = "pirate-voice" }]`
- **THEN** `check` resolves all three skills

### Requirement: Skills table needs exactly one source
The system SHALL reject a `skills` table entry that has both `path` and `project`, or neither, with a clear error.

#### Scenario: Both path and project
- **WHEN** a manifest has `skills = [{ path = "skills/e", project = "e" }]`
- **THEN** `check` fails with an error saying the entry needs exactly one of `path` or `project`

### Requirement: Giggle choice only on path skills
The system SHALL reject a `giggle` key on a `{ project = ... }` skills entry, because a skill crate chooses its own implementation.

#### Scenario: Giggle key on a skill crate entry
- **WHEN** a manifest has `skills = [{ project = "pirate-voice", giggle = "v1" }]`
- **THEN** `check` fails with an error saying `giggle` only applies to path skills

### Requirement: Implementation choice order
The system SHALL choose one implementation for each path skill: the manifest's `giggle` choice if given (`"spec"` forcing the spec skill), else the sidecar's `default`, else the spec skill.

#### Scenario: Sidecar default used
- **WHEN** a skill's `giggle.toml` has `default = "v1"` and the manifest entry has no `giggle`
- **THEN** giggle skill `v1` is compiled in

#### Scenario: Spec forced
- **WHEN** the manifest entry for that skill sets `giggle = "spec"`
- **THEN** the spec skill is compiled in instead

### Requirement: Path skills stay inside the agent project
The system SHALL accept path skills entries only for skill directories inside the agent project itself; a skill in another moon project MUST be included by its project id.

#### Scenario: Path outside the project
- **WHEN** a manifest lists a skill path that resolves outside the agent project directory
- **THEN** `check` fails with a clear error

### Requirement: Skill not found is an error
The system SHALL stop `check` and `build` with a clear error when a listed skill cannot be found, including a skill directory with no `SKILL.md`.

#### Scenario: Missing SKILL.md
- **WHEN** a listed skill directory has no `SKILL.md`
- **THEN** `build` exits non-zero with an error naming `SKILL.md`

#### Scenario: Missing skill directory
- **WHEN** a manifest lists a skill path that does not exist
- **THEN** `check` exits non-zero with an error naming that path

### Requirement: SKILL.md must follow the Agent Skills standard
The system SHALL stop `check` and `build` with a clear error when a skill's `SKILL.md` breaks the Agent Skills standard, for example a missing `description` or a `name` that does not match its directory.

#### Scenario: Name does not match directory
- **WHEN** `skills/pirate-voice/SKILL.md` declares `name: other-name`
- **THEN** `build` exits non-zero with an error saying the name does not match its directory

### Requirement: Sidecar manifest must be valid
The system SHALL stop `check` and `build` with a clear error when a skill's sidecar `giggle.toml` is malformed, or its `default` names a giggle skill it does not list.

#### Scenario: Sidecar default names an unknown giggle skill
- **WHEN** a skill's `giggle.toml` has `default = "v2"` but lists only giggle skill `v1`
- **THEN** `check` exits non-zero with an error naming `v2`

### Requirement: Requested giggle skill must exist
The system SHALL stop `check` and `build` with a clear error when the manifest asks for a giggle skill the skill does not have, listing the known names.

#### Scenario: Unknown giggle skill name
- **WHEN** a manifest has `skills = [{ path = "skills/word-stats", giggle = "v9" }]` and the sidecar has no `v9`
- **THEN** `check` exits non-zero with an error saying the skill has no giggle skill `v9`

### Requirement: Skill names are unique
The system SHALL stop `check` and `build` with a clear error when two skills, across all path and project entries, have the same name.

#### Scenario: Duplicate skill
- **WHEN** a manifest lists `{ project = "demo" }` twice
- **THEN** `check` exits non-zero with `duplicate skill name` naming the skill

### Requirement: Spec drift warning
The system SHALL warn, and still succeed, in both `check` and `build` when a chosen giggle skill's recorded `spec_hash` differs from the skill's current spec hash.

#### Scenario: Spec edited after the giggle skill was written
- **WHEN** a skill's `SKILL.md` is edited so its spec hash no longer matches the chosen giggle skill's `spec_hash`
- **THEN** `check` succeeds and prints a warning that the giggle skill was written against a different spec

### Requirement: Plugins entries in the manifest
The system SHALL accept `[agent] plugins` as an ordered list whose entries are `{ project = "<id>" }`, a plugin crate by its moon project id, or `{ file = "<path>.rs" }`, a Rust file inside the agent project, and SHALL compile them in manifest order.

#### Scenario: One plugin of each form
- **WHEN** a manifest has `plugins = [{ project = "audit-log" }, { file = "plugins/tool_policy.rs" }]`
- **THEN** `check` lists both plugins in that order

### Requirement: Plugin entry errors
The system SHALL stop `check` and `build` with a clear error for a plugins entry that is a bare name, has both or neither of `project` and `file`, names an unknown project id, names a missing file, names a file whose name without `.rs` is not a Rust identifier, or repeats a crate or file already listed.

#### Scenario: Bare name
- **WHEN** a manifest has `plugins = ["audit-log"]`
- **THEN** `check` exits non-zero with an error saying a bare name is not allowed

#### Scenario: Duplicate plugin
- **WHEN** a manifest lists `{ project = "audit-log" }` twice
- **THEN** `check` exits non-zero with an error saying the plugin is listed more than once

### Requirement: Default turn limit
The system SHALL accept `[agent] max_turns` as the giggleagent's default turn cap, defaulting to 16 when absent, and the giggleagent's `--max-turns <n>` option SHALL override it at run time.

#### Scenario: Manifest default
- **WHEN** a manifest sets `max_turns = 8` and the giggleagent is started without `--max-turns`
- **THEN** a run stops after at most 8 turns

#### Scenario: Run-time override
- **WHEN** the same giggleagent is started with `--max-turns 1`
- **THEN** a run stops after at most 1 turn

### Requirement: Moon project ids
The system SHALL resolve every `{ project = "<id>" }` entry (skills and plugins) to that moon project's root with `moon project <id>`, in the moon workspace that contains the agent project (the nearest ancestor directory holding `.moon/`).

#### Scenario: Resolving a skill crate
- **WHEN** a manifest includes `{ project = "pirate-voice" }` and the workspace defines that project
- **THEN** the compiler uses that project's crate as the skill

### Requirement: Unknown project id is an error
The system SHALL stop `check` and `build` with a clear error naming the id when a `{ project = "<id>" }` entry names no moon project.

#### Scenario: Unknown plugin project
- **WHEN** a manifest has `plugins = [{ project = "nope" }]`
- **THEN** `check` exits non-zero with an error containing ``no moon project `nope` ``

### Requirement: Generated project depends on the matching layer crates
The system SHALL make the generated Cargo project depend on the layer crates at the same version as the compiler.

#### Scenario: Version alignment
- **WHEN** compiler version X builds an agent project
- **THEN** the generated project depends on the layer crates at version X

### Requirement: Generated project includes chosen implementations
The system SHALL make the generated Cargo project depend on each chosen giggle skill's crate and each included skill or plugin crate, and SHALL embed, unmodified, the spec files of every skill that runs as a spec skill.

#### Scenario: Spec skill embedded
- **WHEN** a project's skill runs as a spec skill
- **THEN** the giggleagent carries that skill's spec files byte for byte and can serve them without the skill directory on disk

### Requirement: Generated startup code
The system SHALL generate startup code that registers the agent's skills, plugins and UX adapters with the harness and bakes in the agent's instructions.

#### Scenario: Registered components
- **WHEN** a project lists skills, plugins and UX adapters and is built
- **THEN** the giggleagent starts with exactly those skills, plugins (in manifest order) and UX adapters

### Requirement: Reproducible builds
The system SHALL produce the same giggleagent from the same agent project, compiler version and lock file, using a lock file that pins the generated project's dependencies.

#### Scenario: Rebuilding with the same inputs
- **WHEN** the same agent project is built twice with the same compiler version and lock file
- **THEN** both builds use identical dependency versions and produce the same giggleagent

### Requirement: Choices are fixed at compile time
The system SHALL fix which skills, which giggle skill for each, which plugins and which UX adapters a giggleagent contains at build time; run-time configuration SHALL NOT add or change them.

#### Scenario: No run-time skill selection
- **WHEN** a giggleagent built without a given skill is started with any environment
- **THEN** that skill is not available to the agent

### Requirement: Model endpoint is run-time configuration
The system SHALL NOT compile the inference endpoint, API key or model id into a giggleagent; the giggleagent SHALL read them at startup from `INFERENCE_BASE_URL`, `INFERENCE_API_KEY` and `INFERENCE_MODEL`.

#### Scenario: Same binary, different endpoints
- **WHEN** one giggleagent binary is started twice with different `INFERENCE_API_KEY` values
- **THEN** each process calls the model with its own key

#### Scenario: Model id from the environment
- **WHEN** a giggleagent is started with `INFERENCE_MODEL=mock-echo`
- **THEN** its model calls name `mock-echo` as the model

### Requirement: Run-time deployment settings
The system SHALL have a giggleagent read its deployment settings when it starts, from environment variables or a config file: provider API keys and endpoints, the server's address and port, log level, limits and plugin settings.

#### Scenario: Settings from a config file
- **WHEN** a giggleagent is started with its deployment settings in a config file instead of environment variables
- **THEN** it uses those settings

#### Scenario: Log level at run time
- **WHEN** a giggleagent is started with a log level setting
- **THEN** it logs at that level

### Requirement: Secrets are never compiled in
The system SHALL read anything secret, such as API keys, only at run time and SHALL NOT embed it in the giggleagent.

#### Scenario: No key in the binary
- **WHEN** a giggleagent is built
- **THEN** the binary contains no provider API key, and it needs one from its run-time settings to call a model

### Requirement: Self-contained giggleagent
The system SHALL produce a giggleagent that runs without a gigglefactory installation, without skill directories on disk and without a Rust toolchain; the only exception is a spec skill with scripts, which needs those scripts' interpreters on the host.

#### Scenario: Running on a clean host
- **WHEN** a giggleagent whose skills have no scripts is copied to a host with no gigglefactory, no skill files and no Rust toolchain
- **THEN** it starts and its skills work
