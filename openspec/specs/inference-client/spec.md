# inference-client Specification

## Purpose
The inference client (layer 1) puts one normalized request and streaming interface in front of external model inference endpoints, so the agent core never needs to know which provider answers or what its wire protocol looks like.

## Requirements

### Requirement: Normalized request
The inference client SHALL accept a provider-independent request made of a system prompt, a list of messages, the tool definitions the model may call, and generation settings.

#### Scenario: Request with system prompt, messages and tools
- **WHEN** the agent core submits a request with a system prompt, one user message and one tool definition
- **THEN** the selected provider adapter receives all three and encodes them in its own wire format

### Requirement: Generation settings
The inference client SHALL accept generation settings on each request, including the model id, the maximum output tokens, the temperature and the reasoning effort, and SHALL pass each setting that is given to the provider.

#### Scenario: Model id and limits reach the provider
- **WHEN** a request names model `m`, a maximum of 100 output tokens and a temperature of 0.2
- **THEN** the provider request asks for model `m` with at most 100 output tokens at temperature 0.2

#### Scenario: Reasoning effort reaches the provider
- **WHEN** a request sets a reasoning effort for a reasoning-capable model
- **THEN** the provider request carries that reasoning effort in the provider's own form

### Requirement: Message roles
Every message in a request SHALL have exactly one role: user, assistant or tool result.

#### Scenario: Conversation with all three roles
- **WHEN** a request holds a user message, an assistant message that called a tool, and the tool result for that call
- **THEN** the provider receives the three messages in order, each with its role

### Requirement: Message content parts
A message SHALL carry a list of content parts, each of which is text, image, reasoning, tool call or tool result.

#### Scenario: Image input
- **WHEN** a user message contains a text part and an image part and the model accepts image input
- **THEN** both parts are sent to the provider

#### Scenario: Reasoning content
- **WHEN** an earlier assistant message contains a reasoning part
- **THEN** the reasoning part is kept on the normalized message

### Requirement: Normalized event stream
Every model response SHALL be delivered as a stream of normalized events that is the same for every provider.

#### Scenario: Two adapters, one protocol
- **WHEN** the same request is answered once through one provider adapter and once through another
- **THEN** both responses arrive as the same kinds of normalized events

### Requirement: Text deltas
The inference client SHALL emit text deltas as the model produces text.

#### Scenario: Streamed text
- **WHEN** the provider streams the reply `echo: hi` in two pieces
- **THEN** the stream carries a text delta for each piece, and the final message's text is `echo: hi`

### Requirement: Reasoning deltas
The inference client SHALL emit reasoning deltas as a reasoning model produces reasoning.

#### Scenario: Streamed reasoning
- **WHEN** the provider streams reasoning before its answer
- **THEN** the stream carries reasoning deltas before the text deltas

### Requirement: Tool call events
For each tool call the model makes, the inference client SHALL emit a tool-call start event, an event for each argument delta, and a tool-call end event carrying the complete call.

#### Scenario: Tool call streamed in fragments
- **WHEN** the provider streams one tool call whose JSON arguments arrive in two fragments
- **THEN** the stream carries one tool-call start, two argument deltas, and one tool-call end whose call has the id, the tool name and the parsed arguments

### Requirement: Invalid tool-call arguments flagged
When a tool call's streamed arguments are not a valid JSON object, the inference client SHALL mark the tool call with an arguments error and leave its arguments empty, rather than failing the stream.

#### Scenario: Malformed arguments
- **WHEN** the provider streams a tool call whose arguments are `{not json`
- **THEN** the tool-call end event carries the call with empty arguments and an `argumentsError`, and the stream still finishes normally

### Requirement: Usage reported
The inference client SHALL report the token usage of every call as part of its response stream.

#### Scenario: Usage on a streamed reply
- **WHEN** the provider reports 3 input and 2 output tokens for a call
- **THEN** the response reports 3 input tokens, 2 output tokens and 5 total tokens

### Requirement: Cached and reasoning token accounting
The inference client SHALL include cached tokens and reasoning tokens in the reported usage wherever the provider reports them.

#### Scenario: Cached prompt tokens
- **WHEN** the provider reports that part of the prompt was read from its cache
- **THEN** the reported usage includes that cached token count

#### Scenario: Reasoning tokens
- **WHEN** the provider reports reasoning tokens for a call
- **THEN** the reported usage includes that reasoning token count

### Requirement: Final stop reason
Every response stream SHALL end with a final stop reason: end of turn, tool use, maximum tokens, refusal or error.

#### Scenario: End of turn
- **WHEN** the model finishes its answer without calling a tool
- **THEN** the stream ends with the stop reason end of turn

#### Scenario: Tool use
- **WHEN** the model finishes by calling a tool
- **THEN** the stream ends with the stop reason tool use

#### Scenario: Maximum tokens
- **WHEN** the model stops because it reached the maximum output tokens
- **THEN** the stream ends with the stop reason maximum tokens

#### Scenario: Refusal
- **WHEN** the provider reports that the model refused to answer
- **THEN** the stream ends with the stop reason refusal

### Requirement: Provider failure ends the stream with an error
When a call fails at the provider or on the network, the inference client SHALL end the response stream with the stop reason error and a message describing the failure, instead of failing outside the stream.

#### Scenario: Provider rejects the key
- **WHEN** the provider answers a request with HTTP 401
- **THEN** the stream ends with the stop reason error and an error message that names the 401

#### Scenario: Provider unreachable
- **WHEN** the provider's endpoint cannot be reached
- **THEN** the stream ends with the stop reason error

### Requirement: Non-streaming calls are the collected stream
A non-streaming call SHALL return the same final message that collecting the event stream for that request would produce.

#### Scenario: Collected reply
- **WHEN** a caller makes a non-streaming call for a request
- **THEN** it receives the final assistant message, with the same content, usage and stop reason as the end of the stream

### Requirement: Opaque provider data carried through
When a provider returns data that must be sent back unchanged on the next request, such as signed or encrypted reasoning blocks or response ids, the inference client SHALL carry it on the normalized content as an opaque value and send it back unchanged.

#### Scenario: Signed reasoning block round trip
- **WHEN** a provider returns a signed reasoning block and the next request includes that assistant message
- **THEN** the signed block is sent back to the provider byte for byte

### Requirement: One adapter per wire protocol
The inference client SHALL have one provider adapter per wire protocol, and each adapter SHALL own that protocol's encoding of system prompts and tool results, its stop-reason names and its streaming format.

#### Scenario: Stop-reason names translated by the adapter
- **WHEN** a provider reports its own name for a stop reason
- **THEN** the adapter translates it to the normalized stop reason before the layers above see it

### Requirement: Adapter selected for the model
The inference client SHALL select the provider adapter from the model a request names.

#### Scenario: Model on an OpenAI-compatible server
- **WHEN** a request names a model served over the OpenAI Chat Completions protocol
- **THEN** the OpenAI Chat Completions adapter handles the request

### Requirement: OpenAI Chat Completions adapter
The inference client SHALL provide an adapter for the OpenAI Chat Completions protocol, which also serves OpenAI-compatible servers. It SHALL stream responses with usage requested.

#### Scenario: Streaming request with usage
- **WHEN** the adapter sends a request
- **THEN** the request asks for a streamed response and for usage to be included

### Requirement: Chat Completions system prompt encoding
The OpenAI Chat Completions adapter SHALL send a non-empty system prompt as a leading `system` message, and SHALL send no system message when there is no system prompt.

#### Scenario: System prompt present
- **WHEN** a request has the system prompt `be brief` and the user message `hi`
- **THEN** the provider receives a `system` message `be brief` followed by the `user` message `hi`

#### Scenario: No system prompt
- **WHEN** a request has no system prompt
- **THEN** the provider receives only the conversation's own messages

### Requirement: Chat Completions tools and tool results
The OpenAI Chat Completions adapter SHALL send the request's tool definitions as `tools`, replay assistant tool calls as `tool_calls`, and send tool results as `tool` messages linked by `tool_call_id`.

#### Scenario: Second step of a tool round trip
- **WHEN** a request holds a user message, an assistant tool call `call_1` to `skill`, and the tool result for `call_1`
- **THEN** the provider receives the tool definitions, the assistant message with a `tool_calls` entry for `call_1`, and a `tool` message with `tool_call_id` `call_1` and the result text

### Requirement: Anthropic Messages adapter
The inference client SHALL provide an adapter for the Anthropic Messages API.

#### Scenario: Anthropic model
- **WHEN** a request names a model served over the Anthropic Messages API
- **THEN** the request is sent in Anthropic Messages form and its response arrives as normalized events

### Requirement: Model capabilities
The inference client SHALL report, for each model, whether it supports tool calling, parallel tool calls, image input, reasoning and prompt caching, and its context window size and maximum output.

#### Scenario: Context window for compaction
- **WHEN** a caller asks for the capabilities of a model
- **THEN** it receives the model's context window size along with its other capabilities

### Requirement: Error categories
The inference client SHALL map provider errors into the categories authentication, invalid request, context too long, rate limited, overloaded, network and provider error.

#### Scenario: Authentication failure
- **WHEN** the provider rejects the API key
- **THEN** the error is reported in the authentication category

#### Scenario: Context too long
- **WHEN** the provider rejects a request because the conversation exceeds the context window
- **THEN** the error is reported in the context too long category

### Requirement: Retryable errors marked
The inference client SHALL mark every categorized error as retryable or not retryable.

#### Scenario: Rate limit is retryable
- **WHEN** the provider reports a rate limit
- **THEN** the error is marked retryable

#### Scenario: Invalid request is not retryable
- **WHEN** the provider rejects a request as invalid
- **THEN** the error is marked not retryable

### Requirement: Retry with backoff
The inference client SHALL retry retryable errors with backoff until a retry limit set by the caller is reached.

#### Scenario: Transient overload
- **WHEN** the provider reports overload once and then succeeds
- **THEN** the client backs off, retries, and delivers the successful response

#### Scenario: Retry limit reached
- **WHEN** a retryable error keeps occurring past the caller's retry limit
- **THEN** the client stops retrying and ends the stream with the error

### Requirement: Retry-after hint honored
When a provider gives a retry-after hint with a retryable error, the inference client SHALL wait at least that long before retrying.

#### Scenario: Rate limit with retry-after
- **WHEN** the provider answers with a rate limit and a retry-after of 2 seconds
- **THEN** the client waits at least 2 seconds before its next attempt

### Requirement: Token estimation before a call
The inference client SHALL estimate the token count of a request before the call is made.

#### Scenario: Estimate a request
- **WHEN** a caller asks for an estimate of a request's tokens
- **THEN** it receives an estimated token count without calling the model

### Requirement: Cancellation
The inference client SHALL stop an in-flight request as soon as the caller aborts it.

#### Scenario: Caller aborts mid-stream
- **WHEN** the caller aborts while the provider is still streaming
- **THEN** the client stops the HTTP request and delivers no further events

### Requirement: Endpoint configured at run time
The default endpoint SHALL be configured at run time from the environment variables `INFERENCE_BASE_URL`, `INFERENCE_API_KEY` and `INFERENCE_MODEL`, and API keys and endpoints SHALL never be compiled into the giggleagent.

#### Scenario: Model comes from the environment
- **WHEN** a giggleagent runs with `INFERENCE_MODEL=mock-echo`
- **THEN** its requests to the provider name the model `mock-echo`

#### Scenario: Key comes from the environment
- **WHEN** a giggleagent runs with `INFERENCE_API_KEY=key-a` and a client sends a different Authorization header
- **THEN** the provider request authenticates with `key-a`
