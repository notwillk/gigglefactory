# Implementation status

> Where the code stands relative to the [design docs](design/overview.md).
> Read this before building anything. Whenever a change implements, stubs or
> defers part of the design, update this file in the same change.

The design is ahead of the code. Everything below is built **only as far as
a test agent needs it**: each new test agent forces the next slice of the
layers into existence (see [Next steps](#next-steps)). Architecture choices
copy [pi](https://pi.dev/) (`earendil-works/pi`): `pi-ai` for the inference layer
and `pi-agent-core` for the agent loop. See [Following pi](#following-pi).

## Test agents

| Agent | Runtime | What it proves | Test |
|---|---|---|---|
| [proxyagent](../test-agents/proxyagent/) | `proxy` | The compiler can turn an agent project into a binary. It forwards `/v1/*` byte-for-byte to the upstream. | `moon run proxyagent:e2e` |
| [promptagent](../test-agents/promptagent/) | `agent` | A baked-in system prompt reaches the model through the real layers: inference client → agent core → UX. | `moon run promptagent:e2e` |

Both run hermetically against [mock-inference](../mock-services/mock-inference/src/main.rs).
That is a fake OpenAI-spec server: it accepts the keys in `--keys`, echoes
`echo: <last user message>`, and records each request it receives (served at
`GET /_mock/requests`).

## Layers

### Inference client: [crates/giggle-inference](../crates/giggle-inference/src/lib.rs) (partial)

Built:
- **The pi-ai type set, in full:**
  - `Model`, `Context`, `Message`, and the user, assistant and tool-result
    messages;
  - `Content` (text, thinking, image, tool call), `Usage` and `StopReason`;
  - every variant of the `AssistantMessageEvent` protocol.
- **The `InferenceApi` trait,** with one function, `stream(model, context, options)`,
  that returns an event stream. Implementations are interchangeable. A
  `complete()` helper collects the stream into the final message.
- **`OpenAiCompletions`** (pi's `openai-completions`): Chat Completions with
  `stream: true` and usage, over a hand-written SSE parser.
- **`openai_compatible_from_env()`:** the default endpoint, configured by
  `INFERENCE_BASE_URL`, `INFERENCE_API_KEY` and `INFERENCE_MODEL`.

Not yet:
- The OpenAI adapter handles **text only**:
  - it never emits the `thinking_*` or `toolcall_*` events;
  - images are dropped when a request is built;
  - `tools` is absent from `Context`.
- Other adapters (`anthropic-messages`, `openai-responses`, …), a
  provider or model registry, and cost tracking.
- Retries and backoff, rate limits, capability discovery, and estimating
  tokens before a call.

### Agent core: [crates/giggle-core](../crates/giggle-core/src/lib.rs) (minimal)

Built:
- **`agent_loop(prompts, context, config)`,** a pi-style loop that streams
  `AgentEvent`s: `agent_start`, `turn_start`, `message_start`,
  `message_update`, `message_end`, `turn_end` and `agent_end`.
- **One turn per run.** The prompts are added to the context, one assistant
  message is streamed, and the run ends.
- **Model failures** end the turn normally, with `stopReason: error`.

Not yet:
- Tools: there's no registry and no execution, so no `tool_execution_*`
  events and no further turns after a tool call.
- Limits on steps or tokens.
- The stateful `Agent` (pi's `prompt()`, `steer()` and `followUp()`).
- Interception points for harness hooks.

### Harness: no crate yet

The only harness job anything needs so far is configuration. It lives in the
generated `main.rs`: [templates/agent/main.rs.tmpl](../crates/gigglefactory/templates/agent/main.rs.tmpl)
embeds the instructions, reads the environment and builds the
`AgentDefinition`.

Not yet: sessions and their storage, lifecycle hooks, skills (catalog and
activation), compaction, logging and tracing (servers only write lines to
stderr), and plugins.

### UX: [crates/giggle-ux-openai](../crates/giggle-ux-openai/src/lib.rs) (partial)

Built:
- **Endpoints:** `POST /v1/chat/completions` (JSON and SSE), `GET /v1/models`
  and `GET /healthz`.
- **No stored state:** each request runs once. Its messages become the
  context, and the last `user` message is the prompt.
- **`model`** in a request only names the agent. `/v1/models` lists the
  agent.
- **System messages:** `client_system_prompt = append`. The instructions
  (with trailing whitespace trimmed) come first, then a blank line, then the
  client's `system` and `developer` text. With no client system message, the
  instructions are sent unmodified.
- **Model errors:** they become a 502 with an OpenAI-style error, or a final
  error frame mid-stream.

Not yet:
- The `replace` and `ignore` modes. The compiler rejects them, and the enum
  has only `Append`.
- Client-supplied `tools`, the `tool` message role, and sessions that last
  across requests.
- Authenticating clients, other adapters (Responses API, TUI, A2A, ACP), and
  sending reasoning to the client.

### Compiler: [crates/gigglefactory](../crates/gigglefactory/src/main.rs) (spike)

Built:
- **`gigglefactory build <project> [--release]`.** It reads
  `giggleagent.toml`, generates a crate in `<project>/.giggle/build/`, runs
  `cargo build`, and copies the binary to `<project>/bin/<name>`.
- **Manifest fields:** `[agent] name`, `runtime = "agent" | "proxy"` (default
  `agent`), `instructions` (required for `agent`), and
  `client_system_prompt` (only `append` is accepted).
- **Templates,** in [templates/agent/](../crates/gigglefactory/templates/agent/)
  and [templates/proxy/](../crates/gigglefactory/templates/proxy/). The
  generated `Cargo.toml` has an empty `[workspace]` table, so it stays
  outside the repo's workspace.

Spike shortcuts to fix:
- **The CLI only works inside this repository.** The generated crate depends
  on the `giggle-*` crates by absolute path, taken from the CLI's own
  location when it was compiled.
- **The generated crate has no `Cargo.lock`,** so its dependency versions
  aren't locked between builds. This is the reproducible-builds open
  question in [compiler.md](design/compiler.md).
- **No `check`, `new` or `run` commands,** and no skills, plugins or UX
  choices in the manifest.

### Skills, embed library, plugins: not started

None of [skills.md](design/skills.md) or [plugins.md](design/plugins.md) is
built yet. No `giggle-embed` crate exists. The only use of `include_str!` is
the instructions file in the agent template.

## Following pi

| Ours | pi | Differences |
|---|---|---|
| `giggle_inference::types` | `pi-ai` `types.ts` | Same serde field names and tags (camelCase, `role` and `type` tags). `Model` drops cost, reasoning and compat. `StopReason` has no `pending` or `deferred`. |
| `AssistantMessageEvent` | the same | All variants are present. `done`'s reason has no `deferred`. |
| `InferenceApi::stream` | `stream()` / an api implementation | Aborting works by **dropping the stream**, instead of an `AbortSignal`. |
| `giggle_core::agent_loop`, `AgentEvent` | `agentLoop`, `AgentEvent` | No `tool_execution_*` events yet. No `transformContext` or `convertToLlm` hooks. |

## Conventions the next change should keep

- Each new capability arrives with a **test agent** under `test-agents/` and a
  hermetic `e2e.sh` against mock-inference. Extend the mock rather than call
  real endpoints.
- The test agent's `moon.yml` puts `build` in `check-pre-commit` and `e2e` in
  `check-review`, and `e2e` depends on `build`, because both write `bin/`.
- Name things after their pi counterparts and note any difference in the
  table above.

## Next steps

1. **A tool-using agent.** Add a tool registry and execution to the agent
   core, with `tool_execution_*` events and further turns. Add `toolcall_*`
   parsing to the OpenAI adapter and `tools` to `Context`. mock-inference
   gains a scripted mode that sends tool calls back.
2. **A spec skill.** Build the embed library (`giggle-embed`), the start of a
   harness crate (the skill catalog and activation), and skills in the
   manifest.
3. **A giggle skill** for that same spec skill, proving that it replaces the
   markdown at runtime.
4. **A plugin,** such as a log destination, which proves the harness
   middleware.

## History

| PR | What landed |
|---|---|
| #1 | The design docs |
| #2 | The compiler spike: the `gigglefactory` CLI, proxyagent and mock-inference |
| #3, #5 | `make check <level>` and `make devcontainer check\|fix` |
| #4 | Rust checks run from a single root moon project |
| #6, #7 | CI: `review` runs on pull requests, `pre-merge` on `main` |
| #8 | promptagent, `giggle-inference`, `giggle-core` and `giggle-ux-openai` |
