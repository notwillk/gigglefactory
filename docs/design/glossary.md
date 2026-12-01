# Glossary

> Status: draft. Use these terms exactly in docs, code and conversation.

## Naming convention

Things that are specific to gigglefactory take the `giggle` prefix: a
**giggle skill**, a **giggleagent**. General architecture ideas keep their
ordinary names: inference client, agent core, harness, UX layer, plugin, session,
tool. Don't add the prefix to an ordinary idea just to brand it.

Avoid these synonyms: "Rust skill" or "skill impl" (say *giggle skill*),
"agent binary" or "compiled agent" (say *giggleagent*).

## Terms

### Agent project
A directory that describes one giggleagent: a manifest plus the skills it
uses. The manifest's file name, `giggleagent.toml`, is *provisional*. It is
the compiler's input. See [compiler.md](compiler.md).

### giggleagent
The binary that the gigglefactory compiler produces from an agent project. It
is a complete AI agent, made of the four layers with its skills and plugins
compiled in. Written lowercase and as one word.

### gigglefactory
The project as a whole, and the name of its compiler CLI.

### Skill
A capability the agent can activate during a conversation. Every skill has a
**spec skill**. It may also have one or more **giggle skills**. See
[skills.md](skills.md). A skill is either **static** or **dynamic**.

### Static skill
A skill compiled into the giggleagent: the compiler embeds its spec files
(and any chosen giggle skill) at build time, so the binary needs nothing on
disk to use it. The manifest lists static skills under `skills`.

### Dynamic skill
A skill the giggleagent reads from files at run time instead of carrying it
in the binary. Not built yet: planned as its own spike once all four layers
are complete.

### Spec skill
A skill's markdown and scripts: a `SKILL.md` that conforms to the Agent Skills
standard, plus its optional `scripts/`, `references/` and `assets/`. It is the
source of truth for what the skill does.

### giggle skill
A Rust implementation of a skill: a codified interpretation of its spec skill,
written to be more efficient. When a giggle skill is compiled in, activating
the skill runs the giggle skill instead of loading the markdown into the
model's context. A skill can have several giggle skills over time. One is
chosen per giggleagent at compile time.

### Sidecar manifest
A gigglefactory file inside a skill directory, next to `SKILL.md`, that lists
the skill's giggle skills and which is the default. Its file name,
`giggle.toml`, is *provisional*. It lives outside `SKILL.md` so that adding a
giggle skill never changes the spec.

### Core skill
A skill that ships with gigglefactory and that any agent project can include.

### Skill crate
A Rust crate that packages exactly one skill: its spec, embedded unmodified,
and the implementation the crate chooses (the spec, or a giggle skill). It
exports `skill() -> StaticSkill`. Agent projects include one with
`skills = [{ project = "<id>" }]`, taking only the skills they need. Each skill
crate is a moon project (shared ones live in `skills/`), and the agent lists it
in its `dependsOn`. Core skills will ship this way.

### Embed library
The core library that copies a skill directory's raw files into a binary at
build time, byte for byte (in Rust, `include_str!` and `include_bytes!`).
Both giggle skills and the code the compiler generates use it.

### Spec hash
A hash of a skill's spec files. A giggle skill records the spec hash it was
written against, so the compiler can tell when the spec has changed since.

### Inference client
Layer 1. The normalization layer over external model inference endpoints (LLMs and reasoning models today; other model types later).
See [inference-client.md](inference-client.md).

### Provider
An external service or local server that runs models, such as the Anthropic
API, the OpenAI API, or a local OpenAI-compatible server. The inference client has
one **provider adapter** per wire protocol.

### Agent core
Layer 2. The mechanics of the agent loop. See [agent-core.md](agent-core.md).

### Run
One execution of the agent loop. It starts from a prompt and keeps calling the
model and running tools until a stop condition is met.

### Step
One iteration within a run: a model call, followed by running any tools it
asked for.

### Tool
A named function with a JSON Schema for its input, which the model can ask to
call. Tools are executed by the agent core.

### Harness
Layer 3. It owns everything around the loop: sessions, lifecycle hooks,
skills, compaction, logging and configuration. See [harness.md](harness.md).

### Session
One conversation with a giggleagent, held by the harness: its transcript, its
active skills and its settings. A session is made of **turns**.

### Turn
One user input to a session and everything the agent does in response. A turn
contains exactly one run.

### Lifecycle hook
A named point in the harness (for example, before each tool call) where
plugins and active giggle skills can observe or change what happens.

### Compaction
Shrinking a session's context, for example by summarizing older turns, so
that it still fits the model's context window.

### Plugin
Harness middleware, compiled into a giggleagent, that extends the harness for
operators. Plugins are always on and the model never sees them. See
[plugins.md](plugins.md).

### UX adapter
Layer 4 code that exposes a giggleagent through a protocol or interface, such
as the OpenAI-compatible server, a TUI, A2A or ACP. See [ux.md](ux.md).
