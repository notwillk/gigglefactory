# Layer 4: UX layer

> Status: draft. See the [overview](overview.md) for how the layers fit together.

## Purpose

The UX layer is how people and programs reach a
[giggleagent](glossary.md#giggleagent). Each [UX adapter](glossary.md#ux-adapter)
exposes the harness's sessions through one protocol or interface. A
giggleagent can have several adapters compiled in. The default, compiled in
unless the agent project says otherwise, is an **OpenAI-compatible server**.

## Responsibilities

- Turning a protocol's requests into harness operations: create or continue a
  session, submit a turn, abort.
- Turning the harness's turn events into the protocol's responses, including
  streaming.
- Passing client disconnects and cancellations to the harness as an abort.
- Authenticating clients where the protocol needs it, for example with a
  bearer key set at run time.
- Protocol housekeeping, such as model listing, health checks, error formats
  and status codes.

## Not responsible for

- Running the agent. Adapters never call the [agent core](agent-core.md) or
  the [inference client](inference-client.md) directly; everything goes through the
  [harness](harness.md).
- Storing sessions. Adapters ask the harness for sessions by id.
- Deciding what is logged. Adapters add protocol details to the harness's
  spans, and plugins decide where logs go.

## Interfaces to adjacent layers

- **Downward (harness):** the harness's session interface (create or continue
  a session, submit a turn and receive its event stream, abort). It is the
  same for every adapter, so adding an adapter never changes the harness.
- **Outward (clients):** the protocol itself.

## Several adapters in one giggleagent

*Decided:* the manifest lists the adapters to compile in, in order, as
`[agent] ux = ["openai", "cli"]`. Without a `ux` key, only `["openai"]` is
included.

- **Each adapter shapes part of the command line.** `openai` adds the
  `serve` subcommand. `cli` adds the top-level `-m` / `--message` option, so
  `agent -m "message"` sends a message.
  - A flag rather than a bare argument keeps a message from being mistaken
    for a subcommand, for example a message that is just the word "serve",
    and lets a message start with `-`.
- **The compiler checks the list.** Every adapter must be known, none can be
  listed twice, no two adapters can offer the same subcommand, and at most
  one can own `--message`. So one binary can be a server, a CLI, or both.
- **What runs:**
  - `--message`, if given;
  - otherwise a subcommand, if one is given;
  - otherwise the first adapter's default. That's `serve` for `openai`. The
    `cli` adapter has no default, so a CLI-first agent prints usage and
    exits 2.
- **Flags that apply to the whole agent,** such as `--max-turns`, work
  everywhere.

## The CLI adapter

- **`agent -m "message"`** (or `--message`) sends one message, waits for
  the reply, prints it and exits. `--message -` reads the message from
  stdin, which suits scripts and pipes.
- **Output:** the reply streams to **stdout** as it arrives. Tool activity
  goes to **stderr**, for example `→ skill {"name":"pirate-voice"}` and then
  `← skill ok (412 chars)`, so you can see what the agent did without it
  mixing into the reply.
- **Exit codes:** 0 on success, 1 on a model error or the turn cap, and 2 on
  a usage error, such as no message or an empty one.
- **Each invocation is one exchange.** No conversation is kept between
  invocations.

## The default adapter: an OpenAI-compatible server

The first version implements the **Chat Completions** API, so that existing
OpenAI SDKs and tools can use a giggleagent as if it were a model. The
Responses API comes later.

- **Endpoints:** `POST /v1/chat/completions`, with and without streaming
  (`stream: true` sends server-sent events in `chat.completion.chunk` form,
  ending with `data: [DONE]`), and `GET /v1/models`.
- **Model name:** `/v1/models` lists the giggleagent under its name, and the
  request's `model` field only names that agent. *Decided:* the agent's
  underlying model comes from the `INFERENCE_MODEL` environment variable at
  run time, alongside `INFERENCE_BASE_URL` and `INFERENCE_API_KEY`.
- **System messages:** the agent's instructions are the system prompt. A
  client's own `system` or `developer` messages are combined with them as the
  manifest's `client_system_prompt` says: `append` (the default: the
  instructions, a blank line, then the client's text), `replace` or `ignore`.
  Only `append` is implemented so far.
- **Sessions:** Chat Completions has no state; the client sends the whole
  conversation every time. By default each request becomes a short-lived
  harness session, built from the messages in the request, and is discarded
  afterward. Keeping a session across requests needs an extension (see open
  questions).
- **The agent's own tools:** tools the agent runs itself (core skill tools,
  skill activation, a giggle skill's tools) run on the server. The client sees
  only the final assistant message. Streaming can optionally show progress.
- **Usage:** `usage` adds up the tokens of every model call made during the
  turn.
- **Abort:** if the client disconnects during a streamed response, the turn
  is aborted.

## Key flows

A streamed Chat Completions request through the default adapter:

```mermaid
sequenceDiagram
    participant C as OpenAI-compatible client
    participant S as OpenAI server adapter
    participant H as Harness

    C->>S: POST /v1/chat/completions (messages, stream: true)
    S->>H: create short-lived session from messages, submit turn
    loop turn events
        H-->>S: text delta / tool progress / usage
        S-->>C: data: chat.completion.chunk
    end
    H-->>S: turn finished
    S-->>C: final chunk (finish_reason, usage), data: [DONE]
    Note over C,H: client disconnects → adapter aborts the turn
```

## Later adapters

| Adapter | What it offers |
|---|---|
| OpenAI Responses API | `/v1/responses`, which maps more naturally onto sessions, tool calls and reasoning. |
| TUI or chat | An interactive, multi-turn terminal interface. The CLI adapter sends one message per invocation. |
| A2A | Agent2Agent protocol, so other agents can find and call a giggleagent. |
| ACP | Agent Client Protocol, so editors can drive a giggleagent. |

## Open questions

- If a request includes its own `tools` (tools that run on the client), should
  the agent offer them to the model and return `tool_calls` to the client, or
  reject the request?
- How should a client keep one session across requests: a header, the `user`
  field, or only through the Responses API?
- Should reasoning be sent to the client (several clients accept a
  non-standard `reasoning_content` field), and should progress of the agent's
  own tools be streamed?
- Should an adapter be able to serve several agents from one process, or is
  it always exactly one giggleagent per process?
