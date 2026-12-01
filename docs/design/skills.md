# Skills

> Status: draft. Names marked *provisional* may change.

A [skill](glossary.md#skill) is a capability that a giggleagent can activate
during a conversation. gigglefactory skills are a **superset of the
[Agent Skills](https://agentskills.io/specification) standard**. Every skill
starts as a [spec skill](glossary.md#spec-skill): markdown and scripts that
any Agent Skills-compatible agent can use. Later it can gain one or more
[giggle skills](glossary.md#giggle-skill), which are Rust code that does what
the spec describes, more efficiently.

## What the standard defines

The Agent Skills standard defines a skill as a directory containing a
`SKILL.md` file: YAML frontmatter followed by markdown instructions.

- **Frontmatter.** `name` is required (1–64 characters: lowercase letters,
  digits and single hyphens, and it must match the directory name).
  `description` is required (up to 1024 characters, saying what the skill
  does and when to use it). `license`, `compatibility`, `metadata` (a map of
  strings to strings) and `allowed-tools` (experimental) are optional.
- **Optional directories.** `scripts/` holds executable code, `references/`
  holds documents read on demand, and `assets/` holds templates, images and
  data. The standard allows any other files and directories as well.
- **Progressive disclosure.** Only `name` and `description` (about 100 tokens)
  are loaded at startup. The `SKILL.md` body (recommended under 5000 tokens)
  is loaded when the skill is activated. Resources are loaded only when they
  are needed.
- **Validation.** The `skills-ref` reference library validates a skill
  (`skills-ref validate ./my-skill`).

## What gigglefactory adds

gigglefactory never changes `SKILL.md` or the standard directories. Its
additions sit beside them, so a gigglefactory skill stays a valid,
portable Agent Skill.

```text
summarize-pr/
├── SKILL.md         # the spec (Agent Skills standard)
├── scripts/         # standard, optional
├── references/      # standard, optional
├── assets/          # standard, optional
├── giggle.toml      # sidecar manifest (provisional name)
└── giggle/          # giggle skills (provisional layout)
    ├── v1/          # one Rust crate per giggle skill
    └── v2/
```

- **The sidecar manifest** lists the skill's giggle skills: for each, its
  name, its directory, and the [spec hash](glossary.md#spec-hash) it was
  written against. It also says which one is the default, normally the newest.
- **Each giggle skill** is a Rust crate that attaches to the
  [harness](harness.md).
- **The spec files** are everything in the skill directory except the
  sidecar manifest and `giggle/`. They are what gets embedded and hashed.

The extras live in a sidecar instead of in `SKILL.md`'s `metadata` field for
two reasons. Adding a giggle skill must never change the spec it implements.
And `metadata` only holds flat strings.

## Static and dynamic skills

- **[Static skills](glossary.md#static-skill)** are compiled into the
  giggleagent. The manifest lists them (`skills = ["skills/pirate-voice"]`),
  and the compiler validates each `SKILL.md` and embeds its spec files
  unmodified.
- **[Dynamic skills](glossary.md#dynamic-skill)** are read from files at run
  time. They are deferred to their own spike, after all four layers are
  complete.

*Decided:* the model activates either kind through one **`skill` tool**,
whose `name` argument is restricted to the catalog's skill names. The
catalog (each skill's name and description) goes in the system prompt as an
`<available_skills>` block. For a spec skill, the tool's result is the
`SKILL.md` body without its frontmatter. A giggle skill will instead run its
code when the tool is called.

## Spec skills and giggle skills

The spec skill is the source of truth. A giggle skill is a codified
interpretation of it.

- **A giggle skill replaces the markdown at run time.** When a giggle skill
  is compiled in, activating the skill runs the giggle skill. The `SKILL.md`
  body is not loaded into the model's context the usual way.
- **A giggle skill still carries its spec.** Through the
  [embed library](#embed-library), every giggle skill holds an unmodified
  string copy of its `SKILL.md`, and copies of its other spec files. The
  harness builds the skill catalog entry (name and description) from that
  embedded `SKILL.md`, so the model sees the same entry whether or not a
  giggle skill is compiled in. The giggle skill can also give parts of its
  spec to the model when that helps, for example by quoting a reference file
  or putting a section of instructions in front of a sub-request.
- **A giggle skill can still use the model.** "More efficient" doesn't have
  to mean "no LLM". A giggle skill might do the deterministic parts in code
  and make small, focused model calls for the parts that need judgment.

## Development lifecycle

```mermaid
flowchart LR
    write["1. Write the spec skill<br/>(SKILL.md + scripts)"] --> try["2. Use it as a spec skill<br/>in a giggleagent or any Agent Skills client"]
    try --> codify["3. A coding agent writes<br/>a giggle skill from the spec"]
    codify --> check["4. Check the giggle skill<br/>against the spec"]
    check --> ship["5. Compile it into giggleagents<br/>in place of the markdown"]
    ship -. spec changes or a better approach .-> codify
```

1. Write the skill as markdown and scripts.
2. Use it as a spec skill until it does what you want. At this stage it works
   in any Agent Skills-compatible agent, not only in a giggleagent.
3. Ask a coding agent to create a giggle skill from the spec skill. The spec
   is the prompt for that work.
4. Check the giggle skill against the spec (see open questions), and record
   the spec hash it was written against in the sidecar manifest.
5. Agent projects that include the skill now use the giggle skill by default.

### Several giggle skills per skill

A skill can collect several giggle skills over time while its spec stays the
same: a faster rewrite, one that uses a different library, or an experiment.
Older ones are kept so that agent projects can pin them.

- **One giggle skill is chosen per skill, at compile time.** The agent
  project can name one; otherwise the sidecar's default is used. The agent
  project can also choose the spec skill even when giggle skills exist. Only
  the chosen giggle skill is compiled into the giggleagent.
- **Spec drift.** If a skill's current spec hash doesn't match the hash a
  giggle skill was written against, the [compiler](compiler.md) warns that
  the giggle skill may no longer match its spec.

## Embed library

The embed library is a deliberately small core library. It copies a skill
directory's spec files into a binary at build time, byte for byte (in Rust,
with `include_str!` for text and `include_bytes!` for binary files such as
images in `assets/`). It doesn't parse, render, minify or rewrite anything.

- Giggle skills use it to carry their own spec.
- Code generated by the compiler uses it to embed spec skills that have no
  giggle skill compiled in.
- The harness reads frontmatter from the embedded `SKILL.md` at run time.
  Parsing happens there, not in the embed library.

## Spec skills at run time

A skill with no giggle skill compiled in behaves as the standard describes:

1. At startup, its `name` and `description` go into the skill catalog.
2. On activation, the harness adds the embedded `SKILL.md` body to context.
3. When the model asks for a reference or asset, the harness serves it from
   the embedded files.
4. To run a script, the harness writes the embedded `scripts/` to a private
   temporary directory and runs it from there.

Step 4 is the one place where a giggleagent is not self-contained: the
script's interpreter (Python, Node and so on) must be installed on the host.
Removing that dependency is one reason to write a giggle skill.

## Giggle skills: the format (decided)

The first giggle skill is
`test-agents/giggleskillagent/skills/word-stats/giggle/v1`. It's a Rust
version of a spec that says to run `scripts/stats.sh`.

**The sidecar `giggle.toml`:**

```toml
default = "v1"          # used when the manifest doesn't choose

[[giggle]]
name = "v1"             # names are free-form; versions are the convention
path = "giggle/v1"      # the giggle skill crate, relative to the skill directory
spec_hash = "sha256:…"  # the spec this giggle skill was written against
```

**The spec hash** is SHA-256 over the spec files, which are everything in
the skill directory except `giggle.toml` and `giggle/`.
- The files are sorted by relative path. For each one, the hash covers its
  path, a NUL byte, its length as a little-endian u64, and its bytes.
- It's written as `sha256:<hex>`.
- `gigglefactory spec-hash <skill-dir>` prints it.

**The crate contract:** a giggle skill crate depends on `giggle-harness`,
implements its `GiggleSkill` trait, and exports
`pub fn giggle_skill(spec: &'static EmbeddedSkill) -> Arc<dyn GiggleSkill>`.
- The compiler embeds the spec files unmodified and passes them in, so the
  giggle skill always carries its spec. That includes the string copy of
  `SKILL.md`.
- `GiggleSkill::activate(input)` returns the activation tool's result.

**Choosing the implementation** happens in the manifest:
- `skills = [{ path = "skills/word-stats", giggle = "v1" }]` chooses a giggle
  skill;
- `giggle = "spec"` forces the markdown;
- with no `giggle`, the sidecar's `default` is used, and the spec when there
  isn't one.

`gigglefactory check` shows the choice.

**Spec drift is a warning.** When the chosen giggle skill's `spec_hash`
differs from the current spec, `check` and `build` warn and still succeed.
After checking the giggle skill against the new spec, update `spec_hash`.

**The `skill` tool takes `input`.** Its optional `input` argument is passed
to `activate`. Spec skills ignore it.

## Giggle skills at run time

*Built so far:* activation calls `activate(input)`, and the result goes back
to the model. *The rest of this section is still the plan.*

On activation, the harness calls the giggle skill with the activation request
and a restricted session handle (see [harness.md](harness.md#interfaces-to-adjacent-layers)).
Through that handle the giggle skill can read its embedded spec, add messages,
call the model, run tools, register hooks while it is active, emit events,
and notice an abort. What it returns goes back to the model as the result of
the activation tool.

## Skill crates (decided)

A [skill crate](glossary.md#skill-crate) packages **one skill** as a Rust
crate, so that agents share skills without reaching into each other's
folders, and each agent includes only the skills it needs. The first is
`skills/pirate-voice`.

```text
skills/pirate-voice/
├── Cargo.toml     # package skill-pirate-voice; depends on giggle-harness
├── src/lib.rs     # pub fn skill() -> StaticSkill
└── spec/          # the Agent Skills spec, unmodified (SKILL.md, scripts/, ...)
```

- **The contract.** The crate embeds its own spec with `include_bytes!`
  (an `EmbeddedSkill` whose `dir` is the skill's name) and exports
  `pub fn skill() -> StaticSkill`. **The crate chooses the
  implementation:** `StaticSkill::spec(...)`, or `StaticSkill::giggle(...)`
  with a giggle skill.
- **Its unit tests** check that the spec is a valid skill, and that every
  file under `spec/` is embedded.
- **A skill crate is a moon project,** for example `pirate-voice` at
  `skills/pirate-voice`.
- **Including one:** `skills = [{ project = "pirate-voice" }]`, mixed
  freely with path entries. The agent project also lists the project in
  its `moon.yml` `dependsOn`.
  - The compiler resolves the id with `moon project <id>`. It validates
    `spec/SKILL.md`, whose name must match the crate's directory, and
    rejects duplicate skill names across all entries.
  - It adds the crate as a dependency and calls its `skill()`; the agent
    embeds nothing itself.
  - `giggle = ...` isn't allowed on a project entry.
  - Path entries are only for skill directories inside the agent project
    itself; another project's files are never reached with `../`.
- `gigglefactory check` prints
  `skill pirate-voice: project pirate-voice (crate skill-pirate-voice)`.

## Core skills

gigglefactory ships a set of core skills in this repository, each with its
spec and any giggle skills, which agent projects can include. They'll ship
as [skill crates](#skill-crates-decided). Which ones to ship is still open.
Candidates:

- Reading and writing files in a workspace directory.
- Running shell commands.
- Fetching web pages.
- Planning and keeping a task list during a long turn.
- Writing a giggle skill from a spec skill: the lifecycle above, written as a
  skill for coding agents.

## Open questions

- How is a giggle skill checked against its spec? For example, shared
  scenarios stored with the spec, run against both the spec skill (with a
  model) and the giggle skill, with their results compared.
- Should spec drift ever be an error, for example in CI? (Today it's a
  warning, and updating `spec_hash` marks the giggle skill as checked.)
- How does a giggle skill declare which version of the harness interface it
  needs, and what happens when that interface changes?
- Should scripts in spec skills run in a sandbox?
- Which core skills ship first?
