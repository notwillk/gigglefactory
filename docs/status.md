# Implementation status

> Where the code stands relative to the [design docs](design/overview.md).
> Read this before building anything. Whenever a change implements, stubs or
> defers part of the design, update this file in the same change.

The design is ahead of the code. Everything below is built **only as far as
a test agent needs it**: each new test agent forces the next slice of the
layers into existence (see [Next steps](#next-steps)). Architecture choices
copy [pi](https://pi.dev/) (`earendil-works/pi`): `pi-ai` for the inference
layer and `pi-agent-core` for the agent loop. See
[Following pi](#following-pi).

## Test agents

| Agent | What it proves | Test |
|---|---|---|
| [proxyagent](../test-agents/proxyagent/) | The smallest giggleagent: no instructions, no skills, the default UX. Each request is one pass through the loop, so one model call with no tools and no system prompt of its own (a client's system message reaches the model unmodified). | `moon run proxyagent:e2e` |
| [promptagent](../test-agents/promptagent/) | A baked-in system prompt reaches the model through the real layers: inference client → agent core → UX. | `moon run promptagent:e2e` |
| [skillagent](../test-agents/skillagent/) | A static skill. The catalog goes in the system prompt, the model calls the `skill` tool, the agent core runs it and takes another turn, and the `SKILL.md` body reaches the model as the tool result. Also covers `--max-turns` and the compiler's skill validation. With `ux = ["openai", "cli"]`, the same binary serves when given no arguments and answers `skillagent -m "message"` on the command line. | `moon run skillagent:e2e` |
| [cliagent](../test-agents/cliagent/) | A CLI-only giggleagent (`ux = ["cli"]`) that includes the pirate-voice [skill crate](../skills/pirate-voice/) (`skills = [{ project = "pirate-voice" }]`, with `dependsOn: ["pirate-voice"]`). Covers `cliagent -m "message"`, `--message -` (stdin), a message starting with `-`, `serve` being rejected without the openai adapter, usage when there is no message, exit codes, and the compiler's `ux` validation. | `moon run cliagent:e2e` |
| [giggleskillagent](../test-agents/giggleskillagent/) | A **giggle skill**: `word-stats`, whose spec says to run `scripts/stats.sh`, has a Rust giggle skill (`giggle/v1`) compiled in instead. Covers the giggle skill matching the script's output, the model getting the result rather than the markdown, the catalog coming from the spec, `check` (the chosen implementation, `giggle = "spec"`, spec drift warnings, unknown names), and `spec-hash` matching the sidecar. | `moon run giggleskillagent:e2e` |
| [pluginagent](../test-agents/pluginagent/) | **Plugins**, one of each form: `audit-log`, a plugin crate by moon project id (every agent event as JSONL in `AUDIT_LOG_PATH`), and `tool-policy`, an inline plugin in [plugins/tool_policy.rs](../test-agents/pluginagent/plugins/tool_policy.rs) (blocks the tools in `TOOL_POLICY_DENY`), with the pirate-voice skill crate for a tool to call. Covers the full ordered event log, a blocked call reaching the model as an error result while audit-log still records it, a plugin that can't start stopping the agent (exit 2), and the compiler rejecting bad `plugins` entries. | `moon run pluginagent:e2e` |

All six run hermetically against
[mock-inference](../mock-services/mock-inference/src/main.rs), a fake
OpenAI-spec server:
- it accepts only the keys in `--keys`;
- it replies `echo: <last user message>`;
- in **scripted tool mode**, when a request offers `tools` and has no tool
  result yet, it calls the first tool. Once a tool result arrives, it replies
  `tool said: <result>`;
- it records each request it receives, served at `GET /_mock/requests`.

## Layers

### Inference client: [crates/giggle-inference](../crates/giggle-inference/src/lib.rs) (partial)

Built:
- **The pi-ai type set:**
  - `Model`, `Context` (including `tools`) and `Tool`;
  - `Message`, and the user, assistant and tool-result messages;
  - `Content` (text, thinking, image, tool call), `Usage` and `StopReason`;
  - every variant of the `AssistantMessageEvent` protocol.
- **The `InferenceApi` trait,** with one function,
  `stream(model, context, options)`, that returns an event stream.
  Implementations are interchangeable. A `complete()` helper collects the
  stream into the final message.
- **`OpenAiCompletions`** (pi's `openai-completions`): Chat Completions with
  `stream: true` and usage, over a hand-written SSE parser.
  - It handles **text and tool calls**: it sends `tools`, replays assistant
    `tool_calls` and `tool` results, and parses streamed `tool_calls` into the
    `toolcall_start`, `toolcall_delta` and `toolcall_end` events.
  - Arguments that aren't valid JSON set `ToolCall.argumentsError`, as pi
    does.
- **`openai_compatible_from_env()`:** the default endpoint, configured by
  `INFERENCE_BASE_URL`, `INFERENCE_API_KEY` and `INFERENCE_MODEL`.

Not yet:
- Thinking (`thinking_*` events) and images: images are dropped when a
  request is built.
- Other adapters (`anthropic-messages`, `openai-responses`, …), a
  provider or model registry, and cost tracking.
- Retries and backoff, rate limits, capability discovery, and estimating
  tokens before a call.

### Agent core: [crates/giggle-core](../crates/giggle-core/src/lib.rs) (partial)

Built:
- **`agent_loop(prompts, context, config)`,** a pi-style loop that streams
  `AgentEvent`s: `agent_start`, `turn_start`, `message_*`,
  `tool_execution_start`, `tool_execution_end`, `turn_end` (with
  `toolResults`) and `agent_end`.
- **Tools:** the `AgentTool` trait (name, description, JSON Schema
  parameters, `execute`), and `AgentToolResult { content, isError }`.
  - Each batch of tool calls runs **in parallel by default**. Set
    `ToolExecutionMode::Sequential` on the config, or return it from a tool's
    `execution_mode()`, to run the batch one call at a time.
  - Tool results are added to the context and the loop takes another turn.
  - An unknown tool, or invalid arguments, gives an `isError` result that
    goes back to the model.
- **`max_turns`** (default 16): a turn that still calls tools at the cap ends
  the run with `stopReason: error`, "stopped after N turns".
- **Model failures** end the turn normally, with `stopReason: error`.
- **Interception points:** `AgentHooks` (in `config.hooks`, default `None`),
  pi's callbacks in snake case:
  - `prepare_request` before each model call can replace that request's
    `Context`;
  - `before_tool_call`, after `tool_execution_start` and argument checks, can
    block a call: the tool doesn't run and its result is an error with the
    reason. Unknown tools and invalid arguments skip the tool hooks;
  - `after_tool_call` can override a result's `content` and/or `isError`
    (not run for blocked calls).

Not yet:
- `tool_execution_update` (tools that report progress while they run), and
  passing abort through to tools that are running.
- The stateful `Agent` (pi's `prompt()`, `steer()` and `followUp()`).
- pi's other hooks: `transformContext`, `finishTurn`, `prepareNextTurn`,
  steering and follow-up messages, and `terminate` on tool hooks.

### Harness: [crates/giggle-harness](../crates/giggle-harness/src/lib.rs) (static skills and plugins)

Built:
- **`skill::parse_skill_md`.** It splits the `SKILL.md` frontmatter and
  parses it with `yaml-rust2`, which was vetted first. It validates the Agent
  Skills rules: `name` uses only lowercase letters, digits and single hyphens
  and matches its directory, and `description` is 1–1024 characters. The
  compiler uses the same code.
- **`SkillCatalog`,** built from embedded skills. `catalog_prompt()` renders
  an `<available_skills>` block.
- **`SkillTool`,** the `skill` activation tool. Its parameters are
  `{ name: enum[skill names], input?: string }`.
  - For a spec skill it returns the `SKILL.md` body without the frontmatter,
    and ignores `input`.
  - For a skill with a giggle skill, it runs `GiggleSkill::activate(input)`.
- **Giggle skills:** the `GiggleSkill` trait, and
  `StaticSkill { spec, giggle }` (the embedded spec, plus an optional giggle
  skill). The catalog entry always comes from the spec. A giggle skill crate
  exports `giggle_skill(spec) -> Arc<dyn GiggleSkill>`, and the harness
  re-exports what such a crate needs (`EmbeddedSkill`, `AgentToolResult`,
  `BoxFuture`).
- **`Harness`,** which provides `system_prompt()` and `tools()`.
  - With skills, the system prompt is the instructions, a short note on how
    to use skills, then the catalog. The UX layer appends any client system
    text after that.
  - With no skills, the instructions are the system prompt, unmodified, and
    there are no tools.
- **`AgentDefinition` and `ClientSystemPrompt`,** shared by every UX adapter.
  `system_prompt_for(client_system)` applies the `append` rule.
  `AgentDefinition::run(prompts, context)` is how UX adapters run the agent:
  it puts the plugins' hooks into the loop and delivers every event to them
  before the adapter sees it.
- **Plugins** ([plugin.rs](../crates/giggle-harness/src/plugin.rs)): the
  `Plugin` trait (`name`, `on_event`, and the three core hooks), and
  `PluginChain`, which composes plugins in manifest order: `prepare_request`
  and `after_tool_call` chain, the first `before_tool_call` block wins, and
  `on_event` is awaited for each plugin in turn.
- **Configuration still lives in the generated `main.rs`**
  ([templates/agent/main.rs.tmpl](../crates/gigglefactory/templates/agent/main.rs.tmpl)):
  - the embedded instructions and skills;
  - the environment variables;
  - the `--max-turns` argument.

Not yet:
- **Scripts and references for spec skills.** Skills are instructions-only:
  the tool returns only the body. Scripts and references need read and run
  tools.
- **A session handle for giggle skills.** `activate` gets only `input`, so
  a giggle skill can't yet call the model, run tools, add messages or
  register hooks (see `skills.md`).
- **Dynamic skills,** read from files at runtime. They are deferred to their
  own spike, after all four layers are complete.
- **Sessions and their storage.** Every request (server) or invocation
  (CLI) is one exchange with no history.
- Session and compaction hooks (there are no sessions yet), and structured
  logging and tracing (servers only write lines to stderr).

### Embed library: [crates/giggle-embed](../crates/giggle-embed/src/lib.rs) (built)

`EmbeddedSkill { dir, files }` and `EmbeddedFile { path, bytes }`: raw
files, with no parsing. The compiler generates the `include_bytes!` lists.

### UX (partial)

A giggleagent compiles in the adapters listed in the manifest's `ux`
(default `["openai"]`).
- An adapter with subcommands (openai) exports a clap `Subcommand` enum,
  `default_command()` and `dispatch()`. The generated `main` flattens those
  enums into one set of subcommands, and the compiler rejects overlapping
  names.
- The CLI adapter instead adds the top-level `-m` / `--message` option
  (`MessageArgs`) and `send()`. At most one adapter may own `--message`.
- **What runs:** `--message`, if given; otherwise a subcommand; otherwise the
  first adapter's default. The CLI adapter has no default, so a CLI-first
  agent prints usage and exits 2.

#### CLI: [crates/giggle-ux-cli](../crates/giggle-ux-cli/src/lib.rs)

Built:
- **`agent -m "message"`** sends one message, waits, and prints the reply. Use
  `--message -` to read the message from stdin.
  - The reply streams to stdout, and tool activity goes to stderr
    (`→ tool args`, then `← tool ok (N chars)` or `error: …`).
  - It exits 0, or 1 on a model error or the turn cap, or 2 on a usage
    error.

Not yet:
- An interactive, multi-turn mode (chat or TUI).
- Ctrl+C to abort the turn in progress.
- **With no message, a CLI-first agent prints usage only after its
  `INFERENCE_*` variables check passes.** `--help` works without them.

#### OpenAI server: [crates/giggle-ux-openai](../crates/giggle-ux-openai/src/lib.rs)

Built:
- **`serve [--listen ADDR]`,** the default command. The address comes from
  `--listen`, else `GIGGLEAGENT_LISTEN`, else `127.0.0.1:8080`.
- **Endpoints:** `POST /v1/chat/completions` (JSON and SSE), `GET /v1/models`
  and `GET /healthz`.
- **No stored state:** each request runs once. Its messages become the
  context, and the last `user` message is the prompt.
- **`model`** in a request only names the agent. `/v1/models` lists the
  agent.
- **A run can span several turns.** The reply is the last turn's message,
  and `usage` is summed over every turn. Tool calls run on the server and
  the client sees only text.
  - A stream sends one role chunk, then the text of every turn, then a
    finish chunk and `[DONE]`.
- **System messages:** `client_system_prompt = append`. The harness's system
  prompt (with trailing whitespace trimmed) comes first, then a blank line,
  then the client's `system` and `developer` text. With no client system
  message, the prompt is sent unmodified.
- **Errors:** a model error, or hitting the turn cap, becomes a 502 with an
  OpenAI-style error, or a final error frame mid-stream.

Not yet:
- The `replace` and `ignore` modes. The compiler rejects them, and the enum
  has only `Append`.
- Client-supplied `tools`, the `tool` message role, and sessions that last
  across requests.
- Streaming tool progress to the client, authenticating clients, other
  adapters (Responses API, A2A, ACP), and sending reasoning to the
  client.

### Compiler: [crates/gigglefactory](../crates/gigglefactory/src/main.rs) (spike)

Built:
- **`gigglefactory build <project> [--release]`.** It reads
  `giggleagent.toml`, generates a crate in `<project>/.giggle/build/`, runs
  `cargo build`, and copies the binary to `<project>/bin/<name>`.
- **Manifest fields:**
  - `[agent] name`;
  - `instructions` (optional: without it the agent has no system prompt
    of its own);
  - `client_system_prompt` (only `append` is accepted);
  - `skills = [...]`: static skills, as a directory relative to the project
    or as `{ path, giggle }` (inside the agent project), or a skill crate by
    its moon project id (`{ project = "pirate-voice" }`, resolved with
    `moon project <id>`). `giggle` names a giggle skill from the skill's
    `giggle.toml`, or `"spec"`; without it, the sidecar's `default` is
    used, else the spec;
  - `max_turns` (default 16);
  - `ux = ["openai", "cli"]`: the UX adapters to compile in, in order
    (default `["openai"]`). Unknown or duplicate adapters, and overlapping
    subcommands, are rejected;
  - `plugins = [...]`, in order: a plugin crate by its moon project id
    (`{ project = "audit-log" }`) or an inline `.rs` file in the project
    (`{ file = "plugins/tool_policy.rs" }`), compiled in as a module by
    absolute path. Bare names, both or neither key, an unknown project, a
    missing file, and duplicates are rejected.
- **The moon workspace:** the compiler finds the workspace root (the nearest
  ancestor with `.moon/`), takes the giggle-* crates from `<root>/crates`,
  and resolves project ids with `moon project <id> --json`. Shared crates
  are moon projects that agent projects list in `dependsOn`.
- **Static skills:** for each skill directory, the compiler:
  - validates `SKILL.md` with the harness's parser, and checks that the name
    matches the directory and isn't a duplicate;
  - embeds every spec file unmodified, using `include_bytes!` with absolute
    paths. It skips `giggle.toml` and `giggle/`, which belong to
    gigglefactory rather than the spec;
  - reads the sidecar `giggle.toml` and chooses the implementation. A chosen
    giggle skill crate becomes a path dependency, and its `giggle_skill()`
    is called with the embedded spec;
  - warns, and still builds, when the spec hash differs from the giggle
    skill's recorded `spec_hash` (spec drift).
- **`gigglefactory check <project>`** validates without building and prints
  each skill's implementation. **`gigglefactory spec-hash <skill-dir>`**
  prints a skill's spec hash.
- **The generated giggleagent accepts `--max-turns <n>`,** which overrides
  the manifest's default.
- **One template,** in [templates/agent/](../crates/gigglefactory/templates/agent/),
  for every giggleagent (there is no special proxy runtime). The
  generated `Cargo.toml` has an empty `[workspace]` table, so it stays
  outside the repo's workspace.

Spike shortcuts to fix:
- **The compiler only works inside this repository's moon workspace.** The
  generated crate depends on the `giggle-*` crates by absolute path, from
  `<workspace root>/crates`, and project ids need the `moon` CLI. Skill files
  are embedded by absolute path too.
- **The generated crate has no `Cargo.lock`,** so its dependency versions
  aren't locked between builds. This is the reproducible-builds open
  question in [compiler.md](design/compiler.md).
- **The CLI depends on `giggle-harness`,** to validate skills, and with it
  the whole runtime stack. It could depend on a smaller skill-spec module
  once the code is split up.
- **No `new` or `run` commands for the compiler,** and no core skills yet.
- **Giggle skill crates are workspace members only through the
  `test-agents/*/skills/*/giggle/*` glob,** so they only work inside this
  repository. Like every member, they use `giggle-harness.workspace = true`
  and inherit `[package]` fields (cargo resolves that even when a generated
  crate outside the workspace depends on them).
- **There's no harness interface version.** Nothing checks that a giggle
  skill was built for the harness it's compiled with, beyond the compile
  itself.
- **The table of UX adapters is hard-coded in the compiler** (`UX_ADAPTERS`:
  each adapter's name, crate and subcommands), so a new adapter means
  editing it.

### Skill crates: [skills/](../skills/) (first one)

Built:
- **[pirate-voice](../skills/pirate-voice/src/lib.rs):** one skill per
  crate, its spec in `spec/` embedded by the crate, `skill() -> StaticSkill`
  (a spec skill). Its tests check that the spec is valid and that every
  file under `spec/` is embedded. It's the moon project `pirate-voice`;
  cliagent and pluginagent include it with `{ project = "pirate-voice" }`
  and list it in `dependsOn`. skillagent keeps its own local copy, to keep
  testing a project-local spec skill.
- **The compiler** resolves the project id with moon, validates
  `spec/SKILL.md`, and calls the crate's `skill()`. See
  [skills.md](design/skills.md#skill-crates-decided).

Not yet: a skill crate with a giggle skill, and core skills shipped this
way.

### Plugins: crates and inline files (first two)

Built:
- **The contract** ([plugins.md](design/plugins.md#how-plugins-work-decided)):
  a plugin implements `Plugin` and exports
  `plugin() -> Result<Arc<dyn Plugin>, String>`, reading its own environment
  variables. An `Err` stops the giggleagent at startup with exit 2
  (`<agent>: plugin <name>: <message>`).
- **Two forms:** a plugin crate, included by moon project id, and an inline plugin, a
  `.rs` file in the agent project compiled in as a module.
- **[audit-log](../plugins/audit-log/src/lib.rs)** (a plugin crate):
  appends every agent event (except `message_update` deltas) to
  `AUDIT_LOG_PATH` as JSON lines.
- **[tool-policy](../test-agents/pluginagent/plugins/tool_policy.rs)**
  (pluginagent's inline plugin): blocks the tools named in
  `TOOL_POLICY_DENY` (comma-separated), with the reason
  `` `<tool>` is denied by tool-policy ``.

Not yet:
- **Structured tracing** (the `tracing` crate in place of `eprintln!`), and
  an OTLP/Logfire export plugin with a mock collector.
- **Manifest defaults** for plugin settings (environment variables only for
  now).
- **Runtime failures inside a plugin.** Hooks can't fail: a plugin handles
  its own errors (audit-log reports a failed write on stderr and carries
  on).
- **Plugins adding tools,** and the other ideas under
  [Possible plugins](design/plugins.md#possible-plugins).

Spike shortcuts:
- Plugin crates have no published or versioned form: an id names a moon
  project in this workspace.
- An inline plugin file isn't covered by the workspace's fmt, clippy and
  test tasks: it's only compiled inside the generated crate, so its own
  unit tests wouldn't run (tool-policy's moved to the e2e).

## Following pi

| Ours | pi | Differences |
|---|---|---|
| `giggle_inference::types` | `pi-ai` `types.ts` | Same serde field names and tags (camelCase, `role` and `type` tags). `Model` drops cost, reasoning and compat. `StopReason` has no `pending` or `deferred`. `Tool` has no `constrainedSampling`. |
| `AssistantMessageEvent` | the same | All variants are present. `done`'s reason has no `deferred`. |
| `InferenceApi::stream` | `stream()` / an api implementation | Aborting works by **dropping the stream**, instead of an `AbortSignal`. |
| `giggle_core::agent_loop`, `AgentEvent` | `agentLoop`, `AgentEvent` | No `tool_execution_update`. No `transformContext`, `convertToLlm`, `finishTurn` or steering hooks. **`max_turns` is our own addition;** pi has no turn cap. |
| `AgentHooks` (`prepare_request`, `before_tool_call`, `after_tool_call`) | `AgentLoopConfig`'s `prepareRequest`, `beforeToolCall`, `afterToolCall` | One trait object instead of separate callbacks. `prepare_request` can replace only the `Context` (not the model or thinking level). No `terminate`, and `after_tool_call` can override only `content` and `isError`. |
| `Plugin`, `PluginChain` | coding-agent extensions (`pi.on(...)`) | `on_event` gets every `AgentEvent`, like pi's notification events. Composition follows pi: load (manifest) order, the first block wins, transforms chain. Plugins are compiled in, not loaded at runtime, and there are no session, input or provider-header events. |
| `AgentTool`, `AgentToolResult` | the same | No `label`, `prepareArguments` or `outputSchema`. The result has only `content` and `isError`: no `details` or `terminate`. Tool-execution end events are emitted in call order after the batch finishes, not as each call completes. |
| `skill` tool, `<available_skills>` | none: pi lists skills in the prompt and the model reads them with its `read` tool | We activate skills through a dedicated tool, which lets giggle skills replace the markdown later. |

## Conventions the next change should keep

- Each new capability arrives with a **test agent** under `test-agents/` and a
  hermetic `e2e.sh` against mock-inference. Extend the mock rather than call
  real endpoints.
- A test agent is a directory with `giggleagent.toml`, an `e2e.sh` that
  sources [`$MOON_WORKSPACE_ROOT/test-agents/e2e-lib.sh`](../test-agents/e2e-lib.sh) (temp dir, cleanup,
  `fail`/`pass`, `start_mock`, `post`, `upstream_requests`, `cli`, and the
  binaries; its scratch directory is in the agent's own `.giggle/`), and a
  `moon.yml` with `tags: ["test-agent"]` (plus `dependsOn` for the shared
  crates it includes), plus its line in `.moon/workspace.yml`. The tag
  inherits `build` (in `check-pre-commit`) and `e2e` (in `check-review`,
  depending on `build` and `root:build`) from
  [.moon/tasks/test-agent.yml](../.moon/tasks/test-agent.yml).
- Run an e2e through moon (`moon run <agent>:e2e`), which builds first and
  sets `MOON_WORKSPACE_ROOT`/`MOON_PROJECT_ROOT`; the script itself doesn't
  build.
- **Stay inside moon project boundaries:** no `../` from one project into
  another. Shared crates are moon projects named by id (with `dependsOn`),
  Cargo uses `[workspace.dependencies]`, and scripts use workspace-root
  paths (see AGENTS.md).
- Name things after their pi counterparts and note any difference in the
  table above.

## Next steps

1. **Spec skills with scripts and references.** These need read and run
   tools, which could be core skills, possibly shipped as giggle skills.
   They also need a decision on sandboxing scripts and on materializing the
   embedded `scripts/` to a temporary directory.
2. **A session handle for giggle skills,** so a giggle skill can call the
   model or run tools. That's needed for giggle skills that do more than
   deterministic work.
3. **Structured tracing and an OTLP/Logfire plugin,** on the plugin system:
   the `tracing` crate for the harness's logs, and a mock OTLP collector.
4. **The dynamic skills spike,** once all four layers are complete: skills
   read from files at runtime, alongside the static ones.

## History

| PR | What landed |
|---|---|
| #1 | The design docs |
| #2 | The compiler spike: the `gigglefactory` CLI, proxyagent and mock-inference |
| #3, #5 | `make check <level>` and `make devcontainer check\|fix` |
| #4 | Rust checks run from a single root moon project |
| #6, #7 | CI: `review` runs on pull requests, `pre-merge` on `main` |
| #8 | promptagent, `giggle-inference` (named `giggle-llm` at first), `giggle-core` and `giggle-ux-openai` |
| #9 | skillagent: the tool loop, the `skill` tool, static skills, `giggle-harness` and `giggle-embed` |
| #10 | cliagent: `giggle-ux-cli` (first with `run` and `chat` subcommands), several UX adapters per giggleagent (`ux`), `AgentDefinition` moved to the harness |
| #11 | The CLI adapter becomes `agent -m "message"` (send, wait, print), with no `run` or `chat` |
| #12 | Giggle skills: `GiggleSkill`, the sidecar `giggle.toml`, spec hash, `check` and `spec-hash`, giggleskillagent |
| #13 | The `proxy` runtime is gone: proxyagent is an ordinary giggleagent with no instructions or skills; `instructions` is optional |
| #14 | Test-agent scaffolding: shared `test-agents/e2e-lib.sh` and `.moon/tasks/test-agent.yml` (by tag); e2e scripts no longer build |
| #15 | Plugins: pi-style hooks in the agent core (`AgentHooks`), `Plugin`/`PluginChain` and `AgentDefinition::run` in the harness, `plugins = [...]`, the audit-log and tool-policy plugins, pluginagent |
| #16 | Skill crates: `skills/pirate-voice` (one skill per crate), `{ library = "..." }` skills entries, cliagent and pluginagent use it |
| #17 | Plugins by path (`{ path }`, a crate anywhere) or inline (`{ file }`, a `.rs` file in the project); tool-policy moves inline into pluginagent |
| #18 | moon project boundaries: shared crates are moon projects named by id (`{ project = ... }`, `dependsOn`), `[workspace.dependencies]` in Cargo, e2e on `$MOON_WORKSPACE_ROOT`; vendored moonrepo `debug-task` skill |
| #20 | Devcontainer: the OpenSpec CLI 2.3.0 (standalone installer, pinned), its global agent skills (claude, codex) and bash completions, with telemetry off (`OPENSPEC_TELEMETRY=0` plus a warning rule), via `.devcontainer/openspec.rulesy.yaml`; the project's `openspec/` config |
