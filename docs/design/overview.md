# Overview

> Status: draft. Names marked *provisional* may change.

gigglefactory is a compile tool and a set of core [skills](glossary.md#skill).
You give it an [agent project](glossary.md#agent-project), which is a set of
skills plus a little configuration. It compiles them into a
[giggleagent](glossary.md#giggleagent): a single, self-contained binary that
is an AI agent, which people or other programs can talk to or call.

gigglefactory is not a hosted service, a model provider, or an agent you chat
with directly. It builds agents. Every giggleagent it builds shares the same
runtime, made of four layers.

## Build time and run time

The design has two separate phases.

**At build time**, the `gigglefactory` [compiler](compiler.md) reads an agent
project. It validates the skills, chooses one [giggle skill](glossary.md#giggle-skill)
for each skill that has any, embeds every skill's raw files, and produces a
giggleagent.

**At run time**, the giggleagent is the four layers below, with skills and
[plugins](glossary.md#plugin) attached to the harness. It needs no
gigglefactory installation, no skill directory on disk, and no Rust toolchain.

```mermaid
flowchart LR
    subgraph build["Build time"]
        project["Agent project<br/>(manifest + skills)"] --> compiler["gigglefactory compiler"]
        core_skills["Core skills"] --> compiler
        compiler --> agent["giggleagent binary"]
    end
    subgraph run["Run time"]
        client["Client<br/>(OpenAI SDK, TUI, other agent)"] <--> agent
        agent <--> provider["Inference provider endpoint"]
    end
```

## The four layers

```mermaid
flowchart TB
    ux["UX layer<br/>OpenAI-compatible server (default), TUI, A2A, ACP"]
    harness["Harness<br/>sessions, lifecycle hooks, skills, compaction, logging"]
    core["Agent core<br/>agent loop, tool execution, streaming, abort"]
    inference["Inference client<br/>one normalized interface over provider endpoints"]
    skills["Skills<br/>spec skills + giggle skills"]
    plugins["Plugins<br/>harness middleware"]
    embed["Embed library<br/>raw skill files, unmodified"]

    ux --> harness --> core --> inference
    skills -. attach to .-> harness
    plugins -. wrap .-> harness
    skills --> embed
```

| Layer | Doc | In one sentence |
|---|---|---|
| 1. Inference client | [inference-client.md](inference-client.md) | Makes every external model endpoint look the same to the layers above. |
| 2. Agent core | [agent-core.md](agent-core.md) | Runs the agent loop (call the model, run the tools it asks for, repeat), streaming as it goes and stopping on abort. |
| 3. Harness | [harness.md](harness.md) | Turns the loop into a product: sessions, lifecycle hooks, skills, context compaction, logging and configuration. |
| 4. UX layer | [ux.md](ux.md) | The ways into a giggleagent. The default is an OpenAI-compatible server. |

Three parts sit beside the layers:

- **Skills** ([skills.md](skills.md)) are the agent's capabilities. They follow
  a superset of the Agent Skills standard. A skill's markdown and scripts are
  its *spec*, and it can have giggle skills, which are Rust code that replaces
  the markdown at run time.
- **Plugins** ([plugins.md](plugins.md)) are harness middleware for operators,
  for example sending the harness's logs to Logfire.
- **The compiler** ([compiler.md](compiler.md)) turns an agent project into a
  giggleagent.

## Design principles

1. **The markdown is the spec.** A skill is first written as markdown and
   scripts, which any Agent Skills-compatible agent can use. A giggle skill is
   a codified interpretation of that spec, usually created by a coding agent,
   and it never replaces the spec in the repository.
2. **Raw files are embedded unmodified.** The [embed library](glossary.md#embed-library)
   copies skill files into the binary byte for byte. Whatever the skill
   author wrote is exactly what the giggleagent carries.
3. **Dependencies point down.** Each layer depends only on the layer below it.
   The agent core knows nothing about sessions or skills, and the inference client
   knows nothing about tools being executed. Skills and plugins attach to the
   harness and never reach past it into the UX layer.
4. **Choices are made at compile time.** Which skills, which giggle skill for
   each, which plugins and which UX adapters go into a giggleagent are all
   fixed when it is built. Run-time configuration covers only what changes per
   deployment: secrets, endpoints, ports and log levels.
5. **One binary.** A giggleagent is self-contained. The one exception is a
   spec skill with scripts, which needs the scripts' interpreters on the host
   (see [skills.md](skills.md#spec-skills-at-run-time)).

## Component map (provisional)

The code will be a Rust workspace driven by moon. The crate names are
provisional.

| Component | Provisional crate | Role |
|---|---|---|
| Inference client | `giggle-inference` | Layer 1, plus one adapter per provider. |
| Agent core | `giggle-core` | Layer 2. |
| Harness | `giggle-harness` | Layer 3, including the interfaces that skills and plugins attach through. |
| Embed library | `giggle-embed` | Embeds a skill directory's raw files into a binary. |
| OpenAI-compatible server | `giggle-ux-openai` | The default UX adapter. |
| Compiler | `gigglefactory` | The CLI that builds giggleagents. |
| Core skills | `skills/` directory | Skills that gigglefactory ships, each with its spec and any giggle skills. |
