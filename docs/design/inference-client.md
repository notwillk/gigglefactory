# Layer 1: Inference client

> Status: draft. See the [overview](overview.md) for how the layers fit together.

## Purpose

The inference client puts one normalized interface in front of external model
inference endpoints: LLMs and reasoning models today, other model types
later. The [agent core](agent-core.md) asks it for "the model's next response
to this conversation" and never needs to know which
[provider](glossary.md#provider) answers, or what that provider's wire
protocol looks like.

## Responsibilities

- **A common request model.** A request is a system prompt, a list of
  messages, the tool definitions, and generation settings (model id, maximum
  output tokens, temperature, reasoning effort and so on). A message has a
  role (user, assistant or tool result) and a list of content parts: text,
  image, reasoning, tool call, tool result.
- **A common streaming model.** Every response is a stream of normalized
  events: text deltas, reasoning deltas, the start, argument deltas and end of
  each tool call, usage, and a final stop reason (end of turn, tool use,
  maximum tokens, refusal, error). Non-streaming calls are the same stream,
  collected.
- **Carrying provider data through unchanged.** Some providers return data
  that must be sent back unchanged on the next request, such as signed or
  encrypted reasoning blocks, or response ids. The client carries that data on
  the normalized content as an opaque value, so the layers above can keep it
  without understanding it.
- **Provider adapters.** There is one adapter per wire protocol. The first
  candidates are the Anthropic Messages API and OpenAI Chat Completions (which
  also covers many local and hosted OpenAI-compatible servers). Later
  candidates are the OpenAI Responses API and Gemini.
- **Capabilities.** For each model it reports what it supports: tool calling,
  parallel tool calls, image input, reasoning, prompt caching, context window
  size and maximum output. Layers above use this; for example, compaction
  needs to know the context window.
- **Errors.** Provider errors are mapped into a small set of categories:
  authentication, invalid request, context too long, rate limited,
  overloaded, network, and provider error. Each is marked retryable or not.
- **Retries and rate limits.** Retryable errors are retried with backoff,
  honoring any retry-after hint from the provider, until a limit set by the
  caller is reached.
- **Token accounting.** It reports usage for every call, including cached and
  reasoning tokens where the provider reports them, and estimates token counts
  before a call is made.
- **Cancellation.** It stops an in-flight request as soon as the caller aborts.

## Not responsible for

- Running tools, or deciding whether to call the model again. That is the
  [agent core](agent-core.md).
- Conversation history, sessions or compaction. That is the
  [harness](harness.md).
- Choosing a model or provider. The caller says which model it wants. The
  giggleagent's configuration supplies the default.
- Storing secrets. API keys and endpoints are passed in as run-time
  configuration and are never compiled into the binary.

## Interfaces to adjacent layers

- **Upward (agent core):** the core hands over a normalized request and a
  cancellation signal, and gets back a stream of normalized events. The core
  can also ask for a model's capabilities.
- **Downward (providers):** HTTP to each provider's own API. Each adapter owns
  the provider's quirks: how system prompts and tool results are encoded,
  stop-reason names, and streaming formats.
- **Sideways (harness):** the harness reads capabilities (for compaction) and
  usage (for logging), and plugins can wrap model calls (see
  [plugins.md](plugins.md)). The harness always reaches the client through the
  agent core's model calls, never around them.

## Key flows

```mermaid
sequenceDiagram
    participant Core as Agent core
    participant Client as Inference client
    participant Adapter as Provider adapter
    participant API as Provider API

    Core->>Client: normalized request + cancel signal
    Client->>Adapter: select adapter for the model
    Adapter->>API: provider-specific HTTP request
    API-->>Adapter: provider stream (SSE)
    Adapter-->>Client: normalized events
    Client-->>Core: text / reasoning / tool-call deltas, usage, stop reason
    Note over Client,API: retryable error → back off and retry<br/>cancel → stop the HTTP request
```

## Open questions

- Should the first provider adapters be Anthropic Messages and OpenAI Chat
  Completions, or something else?
- How are models named in configuration? As `provider/model`, or as named
  model profiles defined in the agent project?
- Should provider-specific options that the common request model doesn't
  cover be passed through as an untyped map, or added to the common model one
  at a time?
- Do we need a fallback across providers (try provider B when provider A is
  overloaded), and does it belong here or in a plugin?
