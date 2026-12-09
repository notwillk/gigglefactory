# ux-openai-server Specification

## Purpose
The default UX adapter: an OpenAI-compatible Chat Completions server, started with `serve`, so that existing OpenAI SDKs and tools can use a giggleagent as if it were a model.

## Requirements

### Requirement: Serve subcommand
The system SHALL start an HTTP server exposing the OpenAI-compatible endpoints when the giggleagent runs `serve`, explicitly or as the default command.

#### Scenario: Starting the server
- **WHEN** a giggleagent with the `openai` adapter is run as `agent serve`
- **THEN** it accepts HTTP requests on its listen address until stopped

### Requirement: Listen address
The system SHALL listen on the address given by `serve --listen ADDR`, else the `GIGGLEAGENT_LISTEN` environment variable, else `127.0.0.1:8080`.

#### Scenario: Environment variable
- **WHEN** the giggleagent is started with `GIGGLEAGENT_LISTEN=127.0.0.1:0` and no `--listen`
- **THEN** it listens on a free local port

#### Scenario: Flag wins
- **WHEN** it is started as `agent serve --listen 127.0.0.1:9000` with `GIGGLEAGENT_LISTEN` also set
- **THEN** it listens on `127.0.0.1:9000`

#### Scenario: Default address
- **WHEN** neither `--listen` nor `GIGGLEAGENT_LISTEN` is given
- **THEN** it listens on `127.0.0.1:8080`

### Requirement: Chat completion
The system SHALL answer `POST /v1/chat/completions` without `stream: true` with a JSON `chat.completion` object whose `choices[0].message` is the assistant's reply and which includes `finish_reason` and `usage`.

#### Scenario: Simple completion
- **WHEN** a client posts `{"messages":[{"role":"user","content":"hello"}]}`
- **THEN** the response is 200 with a `chat.completion` whose `choices[0].message.content` is the agent's reply

### Requirement: Streamed chat completion
The system SHALL answer `POST /v1/chat/completions` with `stream: true` as server-sent events (`text/event-stream`) carrying `chat.completion.chunk` objects and ending with `data: [DONE]`.

#### Scenario: Streamed reply
- **WHEN** a client posts a request with `"stream": true`
- **THEN** the response has content type `text/event-stream`
- **AND** the chunks' `delta.content` values concatenate to the reply
- **AND** the last event is `data: [DONE]`

### Requirement: Stream shape
The system SHALL send, in a stream, one chunk carrying the assistant role, then the text of every turn of the run, then a final chunk carrying `finish_reason` and the run's `usage`, before `data: [DONE]`.

#### Scenario: Run spanning two turns
- **WHEN** a streamed request makes the agent call a tool and then answer
- **THEN** exactly one chunk has `delta.role` `assistant`
- **AND** a final chunk carries `finish_reason` and `usage` before `data: [DONE]`

### Requirement: Model listing
The system SHALL answer `GET /v1/models` with an OpenAI-style list containing exactly one model whose `id` is the giggleagent's name.

#### Scenario: Listing models
- **WHEN** a client calls `GET /v1/models` on the giggleagent named `proxyagent`
- **THEN** the `data` array's ids are exactly `["proxyagent"]`

### Requirement: Request model names the agent
The system SHALL treat a request's `model` field only as naming the agent; the underlying model SHALL come from `INFERENCE_MODEL` at run time.

#### Scenario: Model field does not select the upstream model
- **WHEN** a giggleagent started with `INFERENCE_MODEL=upstream-model` receives a request with `"model":"promptagent"`
- **THEN** the model call it makes names `upstream-model`

### Requirement: Health check
The system SHALL answer `GET /healthz` with a success response whose body is `ok`.

#### Scenario: Health check
- **WHEN** a client calls `GET /healthz`
- **THEN** the response is 200 with body `ok`

### Requirement: Instructions are the system prompt
The system SHALL use the agent's system prompt (its instructions) as the system prompt of every request.

#### Scenario: No client system message
- **WHEN** a giggleagent with instructions and no skills receives a request with no `system` or `developer` message
- **THEN** the model receives the instructions, unmodified, as the only system message

### Requirement: Append client system messages
The system SHALL, in `append` mode (the default), combine a request's `system` and `developer` messages with the agent's instructions as the instructions, a blank line, then the client's text, sent as a single system message.

#### Scenario: Client system message appended
- **WHEN** a giggleagent with instructions receives `{"role":"system","content":"Use French."}` and a user message
- **THEN** the model receives one system message: the instructions, a blank line, then `Use French.`

### Requirement: Client system text alone when the agent has no prompt
The system SHALL, in `append` mode, send a client's system text unmodified as the system prompt when the agent has no system prompt of its own.

#### Scenario: Agent without instructions
- **WHEN** a giggleagent with no instructions and no skills receives `{"role":"system","content":"Use French."}` and a user message
- **THEN** the model receives exactly one system message, `Use French.`

### Requirement: Replace client system mode
The system SHALL, in `replace` mode, use the client's `system` and `developer` text in place of the agent's instructions when the request has any.

#### Scenario: Client replaces the instructions
- **WHEN** a giggleagent built with `client_system_prompt = "replace"` receives a request with a system message
- **THEN** the model's system prompt is the client's text, not the agent's instructions

### Requirement: Ignore client system mode
The system SHALL, in `ignore` mode, disregard a request's `system` and `developer` messages and send only the agent's own system prompt.

#### Scenario: Client system message ignored
- **WHEN** a giggleagent built with `client_system_prompt = "ignore"` receives a request with a system message
- **THEN** the model's system prompt is the agent's own, without the client's text

### Requirement: Stateless requests
The system SHALL turn each request into a short-lived session built from the request's messages and discard it afterwards, keeping no state between requests.

#### Scenario: Two independent requests
- **WHEN** a client sends two requests, the second without the first's messages
- **THEN** the model sees none of the first request's messages when answering the second

### Requirement: The agent's own tools run on the server
The system SHALL run the agent's own tools (skill activation, core skill tools, a giggle skill's tools) on the server and return only the final assistant message to the client.

#### Scenario: Skill activation hidden from the client
- **WHEN** answering a request makes the model call the `skill` tool and then reply
- **THEN** the client's response contains only the final reply text and no tool calls

### Requirement: Usage adds up every model call
The system SHALL report in `usage` the sum of the tokens of every model call made during the turn.

#### Scenario: Two model calls
- **WHEN** a request causes two model calls
- **THEN** the response's `usage` totals both calls' tokens

### Requirement: Abort on client disconnect
The system SHALL abort the turn when the client disconnects during a streamed response.

#### Scenario: Client disconnects mid-stream
- **WHEN** a client closes the connection while a streamed turn is running
- **THEN** the turn is aborted and no further model calls are made for it

### Requirement: Model failures become 502
The system SHALL answer a non-streamed request whose run ends in a model error, or hits the turn cap, with HTTP 502 and an OpenAI-style error object (`error.message`, `error.type`) describing the failure.

#### Scenario: Upstream rejects the key
- **WHEN** the inference endpoint answers a model call with 401
- **THEN** the client receives a 502 whose `error.message` mentions the 401

#### Scenario: Turn cap reached
- **WHEN** a giggleagent started with `--max-turns 1` gets a request that would need a second turn
- **THEN** the client receives a 502 whose `error.message` names the limit, such as `stopped after 1 turns`

#### Scenario: Unreachable endpoint
- **WHEN** the inference endpoint cannot be reached
- **THEN** the client receives a 502

### Requirement: Mid-stream errors end the stream
The system SHALL end a streamed response whose run fails with a final OpenAI-style error frame followed by `data: [DONE]`.

#### Scenario: Model error while streaming
- **WHEN** a streamed request's model call fails
- **THEN** the stream's last data frame before `data: [DONE]` is an error object

### Requirement: Client authentication
The system SHALL authenticate clients with a bearer key set at run time, when one is configured, and reject requests that lack it.

#### Scenario: Missing client key
- **WHEN** a giggleagent configured with a client bearer key receives a request without that key
- **THEN** it rejects the request without running the agent
