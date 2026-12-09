# plugins Specification

## Purpose
Plugins are operator middleware compiled into a giggleagent: always on, invisible to the model, they observe agent events and change model requests and tool calls through harness hooks, configured only by run-time environment variables.

## Requirements

### Requirement: Plugins are always on and invisible to the model
Every plugin compiled into a giggleagent SHALL apply to every run without being activated, and SHALL NOT appear in the skill catalog or the tools offered to the model.

#### Scenario: Agent with plugins
- **GIVEN** a giggleagent with plugins
- **WHEN** it calls the model
- **THEN** the catalog and tool list mention no plugin, and the plugins' hooks still run

### Requirement: Hooks default to no change
Each plugin hook SHALL default to "no change", so a plugin implements only the hooks it needs.

#### Scenario: Observer-only plugin
- **GIVEN** a plugin that implements only `on_event`
- **WHEN** a run makes model and tool calls
- **THEN** the requests and tool results are unchanged by that plugin

### Requirement: Observe every agent event
A plugin's `on_event` SHALL receive every agent event (run, turn, message and tool execution start and end) before the UX adapter sees it, and SHALL only observe.

#### Scenario: Full event sequence
- **GIVEN** a plugin that records events
- **WHEN** a run calls one tool and then answers
- **THEN** the plugin sees `agent_start`, each `turn_start`, the message events, `tool_execution_start`, `tool_execution_end`, each `turn_end` and `agent_end`, in order

### Requirement: Change a model request
A plugin's `prepare_request` SHALL be able to replace the context (system prompt, messages, tools) of each model call before it reaches the inference client.

#### Scenario: Rewriting the system prompt
- **GIVEN** a plugin whose `prepare_request` rewrites the system prompt
- **WHEN** the run calls the model
- **THEN** the model receives the rewritten system prompt

### Requirement: Block a tool call
A plugin's `before_tool_call` SHALL be able to block a call with a reason, after tool execution starts and arguments are checked; a blocked tool SHALL NOT run, and the model SHALL get the reason as an error result.

#### Scenario: Denied tool
- **GIVEN** a plugin that blocks the `skill` tool
- **WHEN** the model calls `skill`
- **THEN** the skill does not run, and the model receives the plugin's reason as an error tool result

### Requirement: Blocked calls still end
A blocked tool call SHALL still end with a `tool_execution_end` event, so observers see every call.

#### Scenario: Observer sees a blocked call
- **GIVEN** one plugin that blocks a tool and another that records events
- **WHEN** the model calls the blocked tool
- **THEN** the recording plugin sees `tool_execution_end` for it, marked as an error

### Requirement: Change a tool result
A plugin's `after_tool_call` SHALL be able to override a tool result's `content` and/or `isError` after the tool ran, and SHALL NOT be called for blocked calls.

#### Scenario: Redacting a result
- **GIVEN** a plugin whose `after_tool_call` replaces the content
- **WHEN** a tool runs
- **THEN** the model receives the replaced content

### Requirement: Manifest order
Plugins SHALL run in the order the agent project lists them.

#### Scenario: Two plugins
- **GIVEN** a manifest listing plugin A then plugin B
- **WHEN** an event occurs
- **THEN** A sees it before B

### Requirement: Transform hooks chain
`prepare_request` and `after_tool_call` SHALL chain across plugins: each plugin sees the context or result as left by the plugins before it.

#### Scenario: Two plugins patch a result
- **GIVEN** plugin A appends " +a" and plugin C appends " +c" to a tool result, listed A then C
- **WHEN** a tool returns "out"
- **THEN** the model receives "out +a +c"

### Requirement: First block wins
For `before_tool_call`, the first plugin to block SHALL win, and later plugins SHALL NOT be asked.

#### Scenario: Two blocking plugins
- **GIVEN** plugins A (no block), B (blocks) and C (blocks), in that order
- **WHEN** a tool is called
- **THEN** B's reason is used and C is not asked

### Requirement: Events delivered in turn
`on_event` SHALL be delivered to each plugin in turn, each awaited before the next.

#### Scenario: Event order across plugins
- **GIVEN** plugins A then B
- **WHEN** events `agent_start` then `turn_start` occur
- **THEN** the deliveries are A then B for `agent_start`, then A then B for `turn_start`

### Requirement: Plugins are compiled in
A plugin SHALL be Rust code compiled into the giggleagent, with no dynamic loading, that implements `Plugin` and exports `pub fn plugin() -> Result<Arc<dyn Plugin>, String>`.

#### Scenario: Building with a plugin
- **WHEN** an agent project listing a plugin is built
- **THEN** the giggleagent calls that plugin's `plugin()` at startup

### Requirement: Plugin crates by moon project id
A plugin crate SHALL depend on `giggle-harness`, MAY have any other dependencies, and SHALL be a moon project that an agent project includes with `{ project = "<id>" }` and lists in its `moon.yml` `dependsOn`; the id SHALL be resolved through moon.

#### Scenario: Including audit-log
- **GIVEN** a manifest with `plugins = [{ project = "audit-log" }]`
- **WHEN** it is checked
- **THEN** audit-log is included as a plugin crate

#### Scenario: Unknown project id
- **WHEN** a plugins entry names a moon project id that does not exist
- **THEN** the check fails, naming the unknown project

### Requirement: Inline plugins
An inline plugin SHALL be a single `.rs` file inside the agent project, listed with `{ file = "<path>" }` and compiled into the giggleagent as a module, able to use `giggle_harness` and std.

#### Scenario: Including tool-policy inline
- **GIVEN** a manifest with `plugins = [{ file = "plugins/tool_policy.rs" }]`
- **WHEN** it is checked
- **THEN** the file is included as an inline plugin

### Requirement: Inline plugin file names
An inline plugin's file name, without `.rs`, SHALL be a Rust identifier; other names SHALL be rejected.

#### Scenario: Hyphenated file name
- **WHEN** a plugins entry is `{ file = "plugins/Bad-Name.rs" }`
- **THEN** it is rejected because the name is not a Rust identifier

### Requirement: Each plugin listed once
A plugin crate or inline file SHALL appear at most once in `plugins`, and only in table form; a duplicate or a bare name SHALL be rejected.

#### Scenario: Duplicate plugin
- **WHEN** `plugins` lists `{ project = "audit-log" }` twice
- **THEN** the check fails, saying the plugin is listed more than once

#### Scenario: Bare name
- **WHEN** `plugins = ["audit-log"]`
- **THEN** the check fails, saying entries are not bare names

### Requirement: Configuration from environment variables only
A plugin SHALL read its configuration only from environment variables, in `plugin()`, and nothing a plugin needs at run time SHALL be baked into the build.

#### Scenario: Setting changed between runs
- **GIVEN** a built giggleagent with a plugin configured by an environment variable
- **WHEN** it is started with a different value for that variable
- **THEN** the plugin behaves according to the new value without a rebuild

### Requirement: Startup failure stops the giggleagent
If a plugin's `plugin()` returns an error, the giggleagent SHALL stop at startup with exit code 2 and print `<agent>: plugin <name>: <message>` on standard error.

#### Scenario: audit-log without its path
- **GIVEN** pluginagent, which includes audit-log
- **WHEN** it is started without `AUDIT_LOG_PATH`
- **THEN** it exits 2 and prints `pluginagent: plugin audit-log: missing required environment variable AUDIT_LOG_PATH`

### Requirement: No adapter skips the plugins
Every UX adapter SHALL run the agent through the harness so that the plugins' hooks are in the loop and every event reaches the plugins.

#### Scenario: OpenAI server with plugins
- **GIVEN** a giggleagent with plugins and the OpenAI-compatible server
- **WHEN** a chat completion request runs
- **THEN** the plugins see every event of the run and their hooks apply

#### Scenario: CLI with plugins
- **GIVEN** a giggleagent with plugins and the CLI adapter
- **WHEN** it is run with `-m "message"`
- **THEN** the plugins see every event of the run and their hooks apply

### Requirement: Logging pipeline extension
A plugin SHALL be able to add a destination for the harness's spans and events, or filter and enrich them, without changing the harness.

#### Scenario: Extra log destination
- **GIVEN** a plugin that adds a log destination
- **WHEN** a turn runs
- **THEN** the harness's spans reach that destination and the default standard error output remains

### Requirement: Session and compaction events
Plugins SHALL be able to observe session and compaction events once the harness has sessions.

#### Scenario: Session end observed
- **GIVEN** a plugin observing session events
- **WHEN** a session ends
- **THEN** the plugin is notified

### Requirement: Logfire plugin
A Logfire plugin SHALL read its write token and optional service name from environment variables at startup, export the harness's existing spans unchanged to Logfire's OTLP endpoint while keeping console output, and flush unsent spans at shutdown.

#### Scenario: Spans reach Logfire
- **GIVEN** a giggleagent with the Logfire plugin and its token set
- **WHEN** a turn runs and the giggleagent then shuts down
- **THEN** the turn's spans arrive at the OTLP endpoint and also appear on standard error

### Requirement: audit-log records events as JSON lines
The `audit-log` plugin crate SHALL append every agent event, except streaming `message_update` deltas, to the file named by `AUDIT_LOG_PATH`, one JSON object per line.

#### Scenario: A run with one tool call
- **GIVEN** `AUDIT_LOG_PATH` set to a file
- **WHEN** a run calls one tool and answers
- **THEN** the file holds one JSON line per event in order, with no `message_update` lines

### Requirement: audit-log requires its path
The `audit-log` plugin SHALL fail to start when `AUDIT_LOG_PATH` is unset or empty, or when the file cannot be opened.

#### Scenario: Unset path
- **WHEN** a giggleagent with audit-log starts without `AUDIT_LOG_PATH`
- **THEN** it stops at startup with exit code 2

### Requirement: audit-log survives write failures
When writing an event fails, `audit-log` SHALL report the failure on standard error and carry on without failing the run.

#### Scenario: Disk full
- **GIVEN** a running giggleagent with audit-log whose log file can no longer be written
- **WHEN** an event occurs
- **THEN** audit-log reports the write failure on standard error and the run continues

### Requirement: tool-policy blocks denied tools
The `tool-policy` inline plugin SHALL block calls to the tools named in `TOOL_POLICY_DENY` (comma-separated) with the reason `` `<tool>` is denied by tool-policy ``.

#### Scenario: Deny the skill tool
- **GIVEN** `TOOL_POLICY_DENY=skill`
- **WHEN** the model calls `skill`
- **THEN** the call is blocked and the model gets `` `skill` is denied by tool-policy `` as an error result

### Requirement: tool-policy allows everything by default
When `TOOL_POLICY_DENY` is unset or empty, `tool-policy` SHALL allow every tool.

#### Scenario: No deny list
- **WHEN** a giggleagent with tool-policy runs without `TOOL_POLICY_DENY`
- **THEN** tool calls run as usual
