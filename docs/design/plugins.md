# Plugins

> Status: draft. See the [harness](harness.md) for the hooks that plugins wrap.

## Purpose

[Plugins](glossary.md#plugin) are middleware that extend the harness. They are
for the people who build and operate a giggleagent, not for the model: a
plugin is always on, applies to every session, and is invisible to the model.
The motivating example is sending the harness's default logs to Logfire.

| | Skill | Plugin |
|---|---|---|
| For | the model | operators |
| Active | when the model activates it | always |
| Visible to the model | yes, in the skill catalog | no |
| Typical use | a capability (e.g. summarize a PR) | logging, tracing, policy, metrics, redaction |

## Responsibilities

What a plugin can wrap:

- **Lifecycle hooks:** session start and end, turn start and end, before and
  after compaction, errors.
- **Model calls:** inspect or change a request before it reaches the
  [inference client](inference-client.md), and the response on the way back.
- **Tool calls:** inspect, change, block or replace a tool call, and its
  result.
- **The logging and tracing pipeline:** add a destination for the harness's
  spans and events, or filter and enrich them.

Wrapping works the same way at every point. Each plugin receives the call and
a "next" step. It can look at or change the input, call next, look at or
change the output, or not call next at all (for example, a policy plugin
blocking a tool call).

## Not responsible for

- Adding capabilities for the model. That is what [skills](skills.md) are
  for.
- Protocols for clients. That is what [UX adapters](ux.md) are for.
- Replacing the harness's own behavior wholesale. Plugins wrap the harness's
  points; they don't swap out session storage or compaction strategies, which
  are separate, replaceable parts of the harness.

## Interfaces to adjacent layers

- **Harness:** plugins register for the points they wrap when the
  giggleagent starts. They receive their configuration from the run-time
  settings.
- **Build time:** plugins are Rust crates, compiled into the giggleagent. The
  agent project lists them in order, and each one's configuration is read at
  run time. There is no dynamic loading.

## Key flows

### Ordering

Plugins wrap in the order the agent project lists them. The first plugin is
the outermost: it sees a call first on the way in and last on the way out.

```mermaid
flowchart LR
    harness["Harness"] --> a["Plugin A"] --> b["Plugin B"] --> point["Hook point<br/>(e.g. tool call)"]
    point --> b2["Plugin B"] --> a2["Plugin A"] --> harness2["Harness"]
```

### Example: Logfire

The harness records structured spans for sessions, turns, runs, model calls
and tool calls, and by default writes them to standard error. A Logfire
plugin adds one destination to that pipeline:

1. The agent project lists the Logfire plugin.
2. At startup the plugin reads its settings (the Logfire write token and an
   optional service name) from the run-time configuration, never from the
   build.
3. It adds an OpenTelemetry exporter to the tracing pipeline, pointed at
   Logfire's OTLP endpoint. The harness's existing spans arrive in Logfire
   unchanged, with the console output still in place.
4. When the giggleagent shuts down, the plugin flushes any spans it hasn't
   sent yet.

The harness doesn't change at all for this. That is the test for the plugin
system: a new destination is a plugin and nothing more.

## Open questions

- Are plugins configured only at run time, or can the agent project bake in
  non-secret defaults?
- Should a generic OpenTelemetry plugin exist, with Logfire just one
  configuration of it?
- What happens when a plugin fails: does the call fail, or is the plugin
  skipped with a logged error?
- Can a plugin add tools, or does anything the model can see always have to
  be a skill?
