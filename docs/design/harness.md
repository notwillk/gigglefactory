# Layer 3: Harness

> Status: draft. See the [overview](overview.md) for how the layers fit together.

## Purpose

The harness turns the agent loop into a running agent. It owns everything
that lasts longer than one run: [sessions](glossary.md#session),
[lifecycle hooks](glossary.md#lifecycle-hook), [skills](skills.md), context
compaction, logging and configuration. [Skills](glossary.md#skill) and
[plugins](plugins.md) attach to the harness, and [UX adapters](ux.md) talk to
it.

## Responsibilities

- **Sessions.** It creates, continues, lists and ends sessions. A session
  holds its transcript, its active skills, its settings (model, limits) and
  its usage totals. Each [turn](glossary.md#turn) takes the user input,
  assembles the context, starts one run on the [agent core](agent-core.md),
  and adds the new messages to the transcript.
- **Session storage.** Sessions are kept in memory by default. Storage sits
  behind a single interface so that a giggleagent can keep sessions on disk
  or in a database instead.
- **Context assembly.** For each run it builds what the model sees: the
  agent's own instructions (from the agent project), the skill catalog, the
  transcript, and whatever the active skills add. It also decides which tools
  are available: the core skills' tools, the activation tool, and the tools of
  any active skill.
- **Lifecycle hooks.** It exposes named points that plugins and active giggle
  skills can observe or change. The points are: session start and end, turn
  start and end, before and after each model call, before and after each tool
  call, before and after compaction, and errors. Most are built on the agent
  core's interception points. *Built so far:* plugins get every agent event
  (run, turn, message and tool events), and the model call and tool call
  hooks (see [plugins.md](plugins.md#how-plugins-work-decided)).
- **Skills.** It holds the catalog of skills compiled into the giggleagent and
  handles activation (see the flow below and [skills.md](skills.md)).
- **Compaction.** When a session's context gets close to the model's context
  window (known from the [inference client's](inference-client.md) capabilities), it
  [compacts](glossary.md#compaction) the context before the next run. The
  default strategy summarizes older turns with the model and keeps recent
  turns, the instructions of active skills, and unresolved tool calls word for
  word. The strategy can be swapped, and compaction has hooks before and after
  it.
- **Logging and tracing.** It records structured spans for each session,
  turn, run, model call and tool call, carrying ids, timings, usage and
  errors. By default these go to standard error in a readable or JSON format.
  Plugins can add other destinations, such as Logfire.
- **Configuration.** It merges what the agent project baked in at build time
  (instructions, skills, plugins, default model) with run-time settings from
  environment variables or a config file (API keys, endpoints, log level,
  limits). Secrets come only from run-time settings.
- **Turn control.** Each turn gets one cancellation signal. An abort from the
  UX layer (for example, a client disconnecting) cancels the turn's run. The
  harness decides what to do if a session gets a second input while a turn is
  still running: reject it, queue it, or abort the current turn.

## Not responsible for

- The mechanics of the loop, tool execution or streaming from the model.
  Those belong to the [agent core](agent-core.md).
- Wire protocols for clients. Those belong to [UX adapters](ux.md).
- What a skill does. The harness activates skills; the skill's spec or its
  giggle skill decides what happens.

## Interfaces to adjacent layers

- **Downward (agent core):** the harness starts runs, supplies tools and
  limits, implements the core's interception points, and consumes run events.
- **Upward (UX layer):** the harness offers sessions to UX adapters: create
  or continue a session, submit a turn, receive the turn's event stream, and
  abort. Every adapter uses this same interface.
- **Skills:** a [spec skill](glossary.md#spec-skill) is handled entirely by
  the harness. A [giggle skill](glossary.md#giggle-skill) is handed a
  restricted session handle on activation, through which it can read its
  embedded files, add messages, call the model, run tools, register hooks
  while it is active, and emit events.
- **Plugins:** plugins wrap the harness's hooks and its logging pipeline (see
  [plugins.md](plugins.md)).

## Key flows

### A turn

```mermaid
sequenceDiagram
    participant UX as UX adapter
    participant H as Harness
    participant P as Plugins
    participant Core as Agent core

    UX->>H: submit turn (session id, input, cancel signal)
    H->>P: turn start hook
    H->>H: compact if near the context limit
    H->>H: assemble context and tools
    H->>Core: start run
    Core-->>H: run events
    H-->>UX: turn events (streamed)
    Core-->>H: new messages, stop reason
    H->>H: append to transcript, update usage
    H->>P: turn end hook
    H-->>UX: turn finished
```

### Skill activation

The model sees a catalog of skills: the name and description of each, taken
from the frontmatter of its embedded `SKILL.md`. It activates a skill by
calling the harness's activation tool.

```mermaid
flowchart TD
    call["Model calls the activation tool for skill X"] --> which{"Was a giggle skill<br/>compiled in for X?"}
    which -- no --> spec["Spec skill: add the embedded SKILL.md body to context.<br/>The model then reads references and runs scripts on demand."]
    which -- yes --> giggle["giggle skill: run the Rust code with a session handle.<br/>SKILL.md is not loaded into context."]
    giggle --> result["The giggle skill's result goes back to the model<br/>as the activation tool's result"]
    spec --> continue["The run continues"]
    result --> continue
```

## Open questions

- Where should sessions be stored by default once there is more than
  in-memory storage: on disk, SQLite, or something else?
- When a session gets a second input during a running turn, should the
  default be to reject it, queue it, or abort the current turn?
- Should the model be able to deactivate a skill, or do skills stay active
  for the rest of the session?
- Is the activation tool the only way to activate a skill, or can the user
  activate one explicitly (for example, with a slash command through a UX
  adapter)?
- What exactly can a giggle skill do through its session handle, and what
  should it be prevented from doing?
