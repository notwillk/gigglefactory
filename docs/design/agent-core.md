# Layer 2: Agent core

> Status: draft. See the [overview](overview.md) for how the layers fit together.

## Purpose

The agent core holds the mechanics that make an AI agent work. Its central
piece is the agent loop: call the model, run the tools it asks for, give it
the results, and repeat until it is done. The core streams everything that
happens while the loop runs, and it stops promptly when it is asked to abort.

## Responsibilities

- **The agent loop.** A [run](glossary.md#run) takes a system prompt, the
  messages so far, a set of [tools](glossary.md#tool) and limits. It
  repeats [steps](glossary.md#step) (one model call, then the tools the model
  asked for) until a stop condition is met. It returns the new messages that
  the run added.
- **Tool registry.** Each tool has a name, a description, a JSON Schema for
  its input and an executor. The core sends the definitions to the model and
  sends each tool call to the matching executor.
- **Tool execution.** It validates tool-call input against the schema and
  sends validation errors back to the model as tool results. When the model
  asks for several tools at once, it runs those that are marked safe to run in
  parallel at the same time, and the rest one at a time. It enforces
  per-tool timeouts. A tool failure becomes a tool result the model can see;
  it doesn't end the run.
- **Streaming.** It emits a single ordered stream of run events: run
  started, model text and reasoning deltas (passed through from the
  [inference client](inference-client.md)), tool call started, tool progress, tool call
  finished, step finished with usage, and run finished with its stop reason.
- **Abort.** One cancellation signal covers the whole run. When it fires, the
  core stops the model request in flight, signals any running tools, waits a
  short grace period, and then finishes the run with an "aborted" stop
  reason. The messages produced before the abort are still returned, so the
  transcript stays consistent.
- **Stop conditions.** A run stops when the model ends its turn without
  calling a tool, when it reaches the maximum number of steps or the token
  budget, on an unrecoverable model error, or on abort.
- **Interception points.** Before and after each model call, and before and
  after each tool call, the core calls out to whoever is running it. The
  harness builds its [lifecycle hooks](glossary.md#lifecycle-hook) on these.
  The core gives these points no meaning of its own. *Built:* pi's
  `prepareRequest`, `beforeToolCall` (it can block a call) and
  `afterToolCall` (it can change a result), as the `AgentHooks` trait; see
  [plugins.md](plugins.md#how-plugins-work-decided).

## Not responsible for

- Sessions, stored history and compaction. The core is handed the messages
  for a run and returns the new ones. The [harness](harness.md) owns the
  transcript.
- Skills. To the core, a skill's tools are just tools.
- Choosing tools. The harness decides which tools are available for each run.
- Talking to clients. The [UX layer](ux.md) turns run events into a protocol.
- Provider details. The core only sees normalized requests and events.

## Interfaces to adjacent layers

- **Downward (inference client):** for each step the core sends a normalized
  request and the run's cancellation signal, and consumes the stream of
  normalized events.
- **Upward (harness):** the harness starts a run with messages, tools, limits
  and a cancellation signal. It receives the stream of run events and the new
  messages, and it implements the interception points.

## Key flows

```mermaid
sequenceDiagram
    participant H as Harness
    participant Core as Agent core
    participant LLM as Inference client
    participant T as Tools

    H->>Core: start run (messages, tools, limits, cancel signal)
    loop until a stop condition
        Core->>H: before model call
        Core->>LLM: request
        LLM-->>Core: streamed events
        Core-->>H: text / reasoning deltas
        alt model asked for tools
            Core->>H: before tool call (each)
            par parallel-safe tools
                Core->>T: execute
                T-->>Core: result or error
            end
            Core->>H: after tool call (each)
            Core-->>H: step finished
        else model ended its turn
            Core-->>H: run finished (end of turn)
        end
    end
    Note over H,T: abort → stop the model request, signal tools,<br/>return messages so far, stop reason "aborted"
```

## Open questions

- When a step is cut off by an abort, should the partial assistant message be
  kept in the returned messages, or dropped?
- Should tools be able to stream their own progress events to the client, or
  only return a final result?
- Should tool approval (asking a human before a tool runs) be built into the
  core, or done only as a harness hook that can pause the run?
- What should the default limits be (maximum steps, timeout per tool)?
