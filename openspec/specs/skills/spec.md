# skills Specification

## Purpose
Skills are the capabilities a giggleagent's model can activate: spec skills that follow a superset of the Agent Skills standard, optional giggle skills that replace the markdown with Rust code, the embed library that carries spec files, skill crates, and the planned dynamic and core skills.

## Requirements

### Requirement: Skill name rules
A skill's `SKILL.md` SHALL start with YAML frontmatter whose required `name` is 1 to 64 characters of lowercase letters, digits and single hyphens, not starting or ending with a hyphen; a skill that breaks this SHALL be rejected.

#### Scenario: Invalid name
- **GIVEN** a skill whose `SKILL.md` frontmatter has `name: Bad_Name`
- **WHEN** an agent project including it is checked or built
- **THEN** the skill is rejected as invalid

#### Scenario: Missing frontmatter
- **GIVEN** a skill whose `SKILL.md` has no `---` frontmatter
- **WHEN** an agent project including it is checked or built
- **THEN** the skill is rejected as invalid

### Requirement: Name matches directory
A skill's `name` SHALL match the name of the skill's directory; a skill whose name differs SHALL be rejected.

#### Scenario: Mismatched directory
- **GIVEN** a skill directory `pirate-voice` whose `SKILL.md` says `name: other-name`
- **WHEN** the agent project is built
- **THEN** the build fails, saying the name does not match its directory

### Requirement: Description rules
A skill's frontmatter SHALL have a `description` of 1 to 1024 characters; a missing, blank or longer description SHALL be rejected.

#### Scenario: Blank description
- **GIVEN** a skill whose `description` is only whitespace
- **WHEN** an agent project including it is checked
- **THEN** the skill is rejected as invalid

### Requirement: Optional standard fields accepted
The system SHALL accept the Agent Skills standard's optional frontmatter fields (`license`, `compatibility`, `metadata`, `allowed-tools`) and any other files or directories in a skill.

#### Scenario: Skill with license and metadata
- **GIVEN** a skill whose frontmatter also has `license` and `metadata`
- **WHEN** it is validated
- **THEN** it is accepted

### Requirement: Missing SKILL.md rejected
A skill directory without a `SKILL.md` SHALL be rejected.

#### Scenario: No SKILL.md
- **GIVEN** a skills entry pointing at a directory with no `SKILL.md`
- **WHEN** the agent project is built
- **THEN** the build fails and names `SKILL.md`

### Requirement: Unique skill names
Every skill in a giggleagent SHALL have a distinct name across all skills entries, path and skill crate alike; a duplicate SHALL be rejected.

#### Scenario: Same skill crate twice
- **GIVEN** a manifest that lists `{ project = "pirate-voice" }` twice
- **WHEN** it is checked
- **THEN** it fails with a duplicate skill name error

### Requirement: The spec is never modified
gigglefactory SHALL never change `SKILL.md` or the standard directories; its additions (the sidecar manifest and `giggle/`) SHALL sit beside them so the skill stays a valid, portable Agent Skill.

#### Scenario: Adding a giggle skill
- **WHEN** a giggle skill is added to a skill
- **THEN** `SKILL.md`, `scripts/`, `references/` and `assets/` are unchanged

### Requirement: Spec files
A skill's spec files SHALL be every file in the skill directory except the sidecar `giggle.toml` and the `giggle/` directory; these are the files that are embedded and hashed.

#### Scenario: Sidecar excluded
- **GIVEN** a skill directory with `SKILL.md`, `scripts/x.sh`, `giggle.toml` and `giggle/v1/`
- **WHEN** its spec files are determined
- **THEN** they are `SKILL.md` and `scripts/x.sh` only

### Requirement: Static skills embedded unmodified
For each static skill, the system SHALL embed every spec file into the giggleagent byte for byte, so the giggleagent needs no skill directory on disk at run time.

#### Scenario: Binary carries its skills
- **GIVEN** a giggleagent built with a static skill
- **WHEN** it runs on a host without the skill directory
- **THEN** the skill is still in its catalog and can be activated

### Requirement: Embed library holds raw files only
The embed library SHALL hold a skill directory's spec files as raw bytes at their relative paths and SHALL NOT parse, render, minify or rewrite them; parsing `SKILL.md` frontmatter SHALL happen in the harness at run time.

#### Scenario: Looking up an embedded file
- **WHEN** an embedded file is read back by its relative path
- **THEN** its bytes are exactly the file's original bytes

### Requirement: Skill catalog in the system prompt
At startup the system SHALL put each skill's `name` and `description`, read from its embedded `SKILL.md`, into the system prompt as an `<available_skills>` block, without loading the skill bodies.

#### Scenario: Catalog entry
- **GIVEN** a static skill named `pirate-voice`
- **WHEN** the giggleagent calls the model
- **THEN** the system prompt contains an `<available_skills>` block with a `<skill>` entry giving `pirate-voice` and its description

### Requirement: Catalog entry comes from the spec
The catalog entry for a skill SHALL come from its embedded `SKILL.md` whether or not a giggle skill is compiled in, so the model sees the same entry either way.

#### Scenario: Skill with a giggle skill
- **GIVEN** a skill whose giggle skill is compiled in
- **WHEN** the giggleagent calls the model
- **THEN** the catalog shows the name and description from that skill's `SKILL.md`

### Requirement: The skill tool
The model SHALL activate skills through one tool named `skill`, whose required `name` argument is restricted to the catalog's skill names and whose optional `input` argument is a string.

#### Scenario: Tool schema
- **GIVEN** a giggleagent whose only skill is `pirate-voice`
- **WHEN** it calls the model
- **THEN** the `skill` tool's `name` parameter is an enum of exactly `["pirate-voice"]`, and `input` is an optional string

### Requirement: Unknown skill names rejected
Activating a name that is not in the catalog SHALL give the model an error result instead of activating anything.

#### Scenario: Unknown name
- **WHEN** the `skill` tool is called with a name that is not in the catalog
- **THEN** the tool result is an error

### Requirement: Spec skill activation returns the body
For a skill with no giggle skill compiled in, activation SHALL return the `SKILL.md` body without its frontmatter as the tool result, and the run SHALL continue.

#### Scenario: Activating a spec skill
- **WHEN** the model calls `skill` with `name: "pirate-voice"`, a spec skill
- **THEN** the tool result sent back to the model is the `SKILL.md` body with no frontmatter, and the model takes another turn

### Requirement: Spec skills ignore input
A spec skill's activation SHALL ignore the `skill` tool's `input` argument.

#### Scenario: Input given to a spec skill
- **WHEN** the model calls `skill` for a spec skill with an `input` value
- **THEN** the tool result is still exactly the `SKILL.md` body

### Requirement: Giggle skill activation
When a giggle skill is compiled in for a skill, activation SHALL run the giggle skill with the `skill` tool's `input` and return its result to the model as the tool result, without loading the `SKILL.md` body into context.

#### Scenario: Activating a giggle skill
- **GIVEN** `word-stats`, whose giggle skill is compiled in
- **WHEN** the model calls `skill` with `name: "word-stats"` and some text as `input`
- **THEN** the model receives the giggle skill's output, not the `SKILL.md` markdown

### Requirement: Spec skill references and assets
When the model asks for a spec skill's reference or asset, the system SHALL serve it from the embedded files.

#### Scenario: Reading a reference
- **GIVEN** an active spec skill with `references/guide.md`
- **WHEN** the model asks for that reference
- **THEN** the harness returns the embedded file's contents

### Requirement: Spec skill scripts
To run a spec skill's script, the system SHALL write the embedded `scripts/` to a private temporary directory and run it from there, using the script's interpreter installed on the host.

#### Scenario: Running a script
- **GIVEN** an active spec skill with `scripts/stats.sh`
- **WHEN** the model asks to run that script
- **THEN** the harness materializes `scripts/` in a private temporary directory and runs the script from it

### Requirement: Sidecar manifest format
A skill's giggle skills SHALL be listed in a sidecar `giggle.toml` beside `SKILL.md`, with an optional `default` and one `[[giggle]]` table per giggle skill giving its `name`, its crate `path` relative to the skill directory, and the `spec_hash` it was written against.

#### Scenario: Valid sidecar
- **GIVEN** a `giggle.toml` with `default = "v1"` and a `[[giggle]]` named `v1` at `giggle/v1` with a `spec_hash`
- **WHEN** an agent project including the skill is checked
- **THEN** the giggle skill `v1` is chosen

### Requirement: Sidecar must be well formed
A sidecar that is malformed, or whose `default` names a giggle skill it does not list, SHALL be rejected.

#### Scenario: Default not listed
- **GIVEN** a `giggle.toml` with `default = "v2"` and only a `[[giggle]]` named `v1`
- **WHEN** an agent project including the skill is checked
- **THEN** the check fails, saying the default is not one of its giggle skills

### Requirement: Choosing a giggle skill by name
A path skills entry with `giggle = "<name>"` SHALL compile in that giggle skill from the skill's sidecar.

#### Scenario: Pinning a giggle skill
- **WHEN** the manifest has `skills = [{ path = "skills/word-stats", giggle = "v1" }]`
- **THEN** giggle skill `v1` is compiled in for `word-stats`

### Requirement: Forcing the spec skill
A path skills entry with `giggle = "spec"` SHALL compile the spec skill in even when giggle skills exist.

#### Scenario: Spec forced
- **GIVEN** a skill whose sidecar default is `v1`
- **WHEN** the manifest entry sets `giggle = "spec"`
- **THEN** the skill is compiled in as a spec skill

### Requirement: Default implementation
With no `giggle` choice, the system SHALL compile in the sidecar's `default` giggle skill, or the spec skill when there is no sidecar or no default.

#### Scenario: Sidecar default used
- **GIVEN** a skill whose sidecar has `default = "v1"`
- **WHEN** the manifest entry names no `giggle`
- **THEN** giggle skill `v1` is compiled in

#### Scenario: No sidecar
- **GIVEN** a skill with no `giggle.toml`
- **WHEN** the manifest entry names no `giggle`
- **THEN** the skill is compiled in as a spec skill

### Requirement: Unknown giggle skill rejected
Asking for a giggle skill the skill does not have SHALL be rejected.

#### Scenario: Unknown giggle name
- **WHEN** the manifest entry sets `giggle = "v9"` and the sidecar has no `v9`
- **THEN** the check fails, saying the skill has no giggle skill `v9`

### Requirement: Only the chosen giggle skill is compiled in
Exactly one implementation SHALL be chosen per skill at compile time, and only the chosen giggle skill SHALL be compiled into the giggleagent.

#### Scenario: Several giggle skills
- **GIVEN** a skill whose sidecar lists `v1` and `v2` with `default = "v2"`
- **WHEN** the agent project is built without a choice
- **THEN** only `v2` is compiled into the giggleagent

### Requirement: Implementation choice is reported
Checking an agent project SHALL report which implementation each skill uses: the spec, a named giggle skill with its crate, or a skill crate with its project and crate.

#### Scenario: Reporting a giggle skill
- **WHEN** an agent project whose `word-stats` uses giggle skill `v1` is checked
- **THEN** the output includes `skill word-stats: giggle skill v1 (crate word-stats-giggle-v1)`

### Requirement: Spec hash
The spec hash SHALL be SHA-256 over the spec files sorted by relative path, covering for each file its relative path, a NUL byte, its length as a little-endian u64 and its bytes, written as `sha256:<hex>` and printed by `gigglefactory spec-hash <skill-dir>`.

#### Scenario: Sidecar files do not change the hash
- **GIVEN** a skill directory's spec hash
- **WHEN** a `giggle.toml` and files under `giggle/` are added
- **THEN** the spec hash is unchanged

#### Scenario: Spec change changes the hash
- **WHEN** any byte of `SKILL.md` changes
- **THEN** the spec hash changes

### Requirement: Spec drift is a warning
When the chosen giggle skill's recorded `spec_hash` differs from the skill's current spec hash, checking and building SHALL warn that the giggle skill may no longer match its spec, and SHALL still succeed.

#### Scenario: Spec edited after the giggle skill
- **GIVEN** a giggle skill whose `spec_hash` was recorded before `SKILL.md` was edited
- **WHEN** the agent project is checked or built
- **THEN** a warning says the giggle skill was written against a different spec, and the command succeeds

### Requirement: Giggle skill crate contract
A giggle skill SHALL be a Rust crate that depends on `giggle-harness`, implements the `GiggleSkill` trait, and exports `pub fn giggle_skill(spec: &'static EmbeddedSkill) -> Arc<dyn GiggleSkill>`.

#### Scenario: Compiling a giggle skill in
- **WHEN** a giggle skill is chosen for a skill
- **THEN** the giggleagent depends on its crate and calls its `giggle_skill` with the skill's embedded spec

### Requirement: Giggle skills carry their spec
Every giggle skill SHALL receive its skill's spec files, embedded unmodified, including a string copy of `SKILL.md`, so it can give parts of its spec to the model.

#### Scenario: Reading the embedded spec
- **WHEN** a giggle skill is constructed
- **THEN** it can read its skill's `SKILL.md` text and other spec files from the embedded spec it was given

### Requirement: Giggle skill session handle
On activation the system SHALL give a giggle skill a restricted session handle through which it can read its embedded spec, add messages, call the model, run tools, register hooks while it is active, emit events and notice an abort.

#### Scenario: Giggle skill calls the model
- **GIVEN** a giggle skill that needs judgment for part of its work
- **WHEN** it is activated
- **THEN** it can make a model call through its session handle and return a result built from the reply

### Requirement: Skill crate contract
A skill crate SHALL package exactly one skill: it embeds its own spec unmodified (an `EmbeddedSkill` whose directory name is the skill's name) and exports `pub fn skill() -> StaticSkill`.

#### Scenario: Including a skill crate
- **WHEN** an agent project includes a skill crate
- **THEN** the giggleagent depends on the crate and calls its `skill()`, embedding nothing for that skill itself

### Requirement: Skill crate chooses its implementation
A skill crate SHALL choose its own implementation, the spec or a giggle skill, and a skills entry naming a skill crate SHALL NOT accept a `giggle` choice.

#### Scenario: giggle on a project entry
- **WHEN** the manifest has `skills = [{ project = "pirate-voice", giggle = "v1" }]`
- **THEN** it is rejected because `giggle` applies only to path skills

### Requirement: Skill crates included by moon project id
An agent project SHALL include a skill crate by its moon project id with `{ project = "<id>" }`, mixed freely with path entries, list that project in its `moon.yml` `dependsOn`, and the id SHALL be resolved through moon.

#### Scenario: Including pirate-voice
- **GIVEN** an agent project with `skills = [{ project = "pirate-voice" }]` and `dependsOn: ["pirate-voice"]`
- **WHEN** it is checked
- **THEN** the output includes `skill pirate-voice: project pirate-voice (crate skill-pirate-voice)`

#### Scenario: Unknown project id
- **WHEN** a skills entry names a moon project id that does not exist
- **THEN** the check fails, naming the unknown project

### Requirement: Skill crate spec location and name
A skill crate's spec SHALL live in its `spec/` directory, and the name in `spec/SKILL.md` SHALL match the crate's directory name.

#### Scenario: Spec named differently from the crate directory
- **GIVEN** a skill crate at `skills/demo` whose `spec/SKILL.md` says `name: other`
- **WHEN** an agent project including it is checked
- **THEN** the check fails

### Requirement: Skill crate self-tests
A skill crate's unit tests SHALL check that its spec is a valid skill and that every file under `spec/` is embedded.

#### Scenario: A spec file left out
- **WHEN** a file is added under a skill crate's `spec/` without being embedded
- **THEN** the crate's unit tests fail

### Requirement: Path skills stay inside the agent project
Path skills entries SHALL refer only to skill directories inside the agent project itself; another project's files SHALL never be reached with `../`.

#### Scenario: Path outside the project
- **WHEN** a skills path entry points outside the agent project
- **THEN** it is rejected

### Requirement: Dynamic skills
The system SHALL support dynamic skills, read from files at run time instead of carried in the binary, alongside static skills.

#### Scenario: Skill read at run time
- **GIVEN** a giggleagent configured to load a dynamic skill from a directory
- **WHEN** it starts
- **THEN** the dynamic skill appears in the catalog with the static skills

### Requirement: One activation tool for every kind of skill
The model SHALL activate static and dynamic skills alike through the same `skill` tool.

#### Scenario: Activating a dynamic skill
- **WHEN** the model calls `skill` with a dynamic skill's name
- **THEN** that skill is activated the same way a static skill would be

### Requirement: Core skills
gigglefactory SHALL ship a set of core skills, each with its spec and any giggle skills, as skill crates that any agent project can include.

#### Scenario: Including a core skill
- **WHEN** an agent project lists a core skill's project id in `skills`
- **THEN** the core skill is compiled into its giggleagent
