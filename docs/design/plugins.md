# Plugins

> Status: draft. The hook model and the contract are decided and built (see
> [How plugins work](#how-plugins-work-decided)); the rest is still the plan.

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
| Typical use | a capability (e.g. summarize a PR) | logging, tracing, policy, metrics, redaction, secrets |

## Responsibilities

What a plugin can do:

- **Observe every agent event:** run start and end, turn start and end,
  messages, and tool execution start and end. Session and compaction events
  come later, with sessions.
- **Model calls:** change a request before it reaches the
  [inference client](inference-client.md).
- **Tool calls:** block a call before it runs, or change its result
  afterwards.
- **The logging and tracing pipeline** (planned): add a destination for the
  harness's spans and events, or filter and enrich them.

## Not responsible for

- Adding capabilities for the model. That is what [skills](skills.md) are
  for.
- Protocols for clients. That is what [UX adapters](ux.md) are for.
- Replacing the harness's own behavior wholesale. Plugins hook into the
  harness's points; they don't swap out session storage or compaction
  strategies, which are separate, replaceable parts of the harness.

## How plugins work (decided)

The hook model follows pi. The agent core has pi-agent-core's callbacks, and
plugins work like pi's coding-agent extensions.

**Hooks.** The `Plugin` trait in `giggle-harness` has four methods, each
defaulting to "no change":

| Hook | When | Can |
|---|---|---|
| `on_event(event)` | every `AgentEvent`, before the UX adapter sees it | observe only |
| `prepare_request(ctx)` | before each model call | replace that request's context (system prompt, messages, tools) |
| `before_tool_call(ctx)` | after `tool_execution_start` and argument checks, before the tool runs | block the call with a reason: the tool doesn't run, and the model gets the reason as an error result |
| `after_tool_call(ctx, result)` | after a tool ran (not for blocked calls) | override the result's `content` and/or `isError` |

The last three are the agent core's `AgentHooks` (pi's `prepareRequest`,
`beforeToolCall` and `afterToolCall`). A blocked call still ends with
`tool_execution_end`, so observers see every call.

**Ordering.** Plugins run in the order the agent project lists them, like
pi's extension load order:

- `prepare_request` and `after_tool_call` chain: each plugin sees the latest
  context or result;
- `before_tool_call`: the first plugin to block wins, and later plugins
  aren't asked;
- `on_event`: each plugin in turn, awaited.

```mermaid
sequenceDiagram
    participant L as Agent loop
    participant A as Plugin A
    participant B as Plugin B
    participant T as Tool
    L->>A: before_tool_call
    A-->>L: no change
    L->>B: before_tool_call
    B-->>L: no change
    L->>T: execute
    T-->>L: result
    L->>A: after_tool_call(result)
    A-->>L: patched result
    L->>B: after_tool_call(patched)
    B-->>L: no change
    L-->>A: on_event(tool_execution_end)
    L-->>B: on_event(tool_execution_end)
```

**The contract.** A plugin is Rust code compiled into the giggleagent;
there is no dynamic loading. It implements `Plugin` and exports
`pub fn plugin() -> Result<Arc<dyn Plugin>, String>`. It comes in one of two
forms:

- **A plugin crate,** which depends on `giggle-harness` and can have any
  other dependencies. It's a moon project; shared ones live in the
  repository's `plugins/` directory.
- **An inline plugin:** a single `.rs` file in the agent project, compiled
  into the giggleagent as a module. It can use `giggle_harness` and std,
  which the generated crate already depends on. A plugin that needs other
  crates should be a plugin crate.

**Configuration** comes only from environment variables, which each plugin
reads in `plugin()` (for example `AUDIT_LOG_PATH`). Nothing a plugin needs
at run time is baked into the build. If `plugin()` returns an error, the
giggleagent stops at startup with exit code 2.

**The manifest** lists plugins in order, each as a plugin crate by its moon
project id, or as a file inside the agent project:

```toml
plugins = [
  { project = "audit-log" },             # a plugin crate (a moon project)
  { file = "plugins/tool_policy.rs" },   # an inline plugin
]
```

- **A plugin crate is a moon project.** The agent project lists it in its
  `moon.yml` `dependsOn`, and the compiler resolves the id with
  `moon project <id>`. Nothing in an agent project reaches into another
  project with `../`.
- **An inline file** must have a name, without `.rs`, that is a Rust
  identifier.
- **Errors:** listing the same crate or file twice, a bare name, and an
  unknown project id.

**UX adapters** run the agent through `AgentDefinition::run`, which puts the
plugins' hooks into the loop and delivers events to them. No adapter can
skip the plugins.

## Plugins in this repository

- **`audit-log`** (a plugin crate, `plugins/audit-log`): writes every agent
  event to `AUDIT_LOG_PATH` as JSON lines, with streaming deltas left out.
- **`tool-policy`** (an inline plugin,
  `test-agents/pluginagent/plugins/tool_policy.rs`): blocks the tools named
  in `TOOL_POLICY_DENY`.

## Possible plugins

Ideas the hooks are meant to support. Some need hooks that don't exist yet,
noted in brackets.

- **Secret management** (for example Infisical, Vault or 1Password). Fetch
  secrets at startup so they never sit in plain environment variables or the
  build. Fill in placeholders in tool arguments or model requests
  (`prepare_request`, plus a hook that can change tool arguments). Mask
  secret values that show up in tool results (`after_tool_call`) and logs.
  [It also needs a way to supply the inference API key.]
- **Redaction** of PII and secrets in requests sent to the model
  (`prepare_request`) and in tool results (`after_tool_call`).
- **Tracing export:** OpenTelemetry/OTLP, with Logfire as one destination
  (`on_event`). [Once the harness emits structured spans.]
- **Metrics,** such as Prometheus counters for runs, turns, tool calls,
  tokens and errors (`on_event`).
- **Cost and token budgets:** stop a run that goes over budget. [It needs a
  way to end a run, like pi's `finishTurn` or `terminate`.]
- **Rate limiting** of model calls or tools, per agent or per client.
- **Human approval** for risky tools (`before_tool_call` waiting on an
  approval channel).
- **Caching** model responses for repeated requests. [It needs a way to
  answer a request without calling the model.]
- **Guardrails:** check model output or tool arguments against a policy, or
  a moderation model.

## Example: Logfire (planned)

The harness will record structured spans for sessions, turns, runs, model
calls and tool calls, and by default write them to standard error. A
Logfire plugin adds one destination to that pipeline:

1. The agent project lists the Logfire plugin.
2. At startup the plugin reads its settings (the Logfire write token and an
   optional service name) from environment variables, never from the build.
3. It adds an OpenTelemetry exporter to the tracing pipeline, pointed at
   Logfire's OTLP endpoint. The harness's existing spans arrive in Logfire
   unchanged, with the console output still in place.
4. When the giggleagent shuts down, the plugin flushes any spans it hasn't
   sent yet.

The harness doesn't change at all for this. That is the test for the plugin
system: a new destination is a plugin and nothing more.

## Open questions

- Should the agent project be able to bake in non-secret defaults for a
  plugin's settings? Today it can't.
- Should a generic OpenTelemetry plugin exist, with Logfire just one
  configuration of it?
- What happens when a plugin fails at run time? Today its hooks can't
  return an error: a plugin handles its own errors.
- Can a plugin add tools, or does anything the model can see always have to
  be a skill?
- Should a plugin be able to end a run (pi's `terminate` and `finishTurn`)
  or answer a model request itself?
