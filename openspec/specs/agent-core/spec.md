# agent-core Specification

## Purpose
The agent core (layer 2) runs the agent loop: call the model, run the tools it asks for, give it the results, and repeat until a stop condition is met, streaming every event as it goes and stopping promptly on abort.

## Requirements

### Requirement: Run inputs
A run SHALL take a system prompt, the messages so far, a set of tools, limits and one cancellation signal from its caller.

#### Scenario: Start a run
- **WHEN** the harness starts a run with a system prompt, earlier messages, a prompt message, one tool and a step limit
- **THEN** the first model request carries that system prompt, those messages and that tool's definition

### Requirement: Steps repeat until a stop condition
A run SHALL repeat steps, each one model call followed by running the tools the model asked for, until a stop condition is met.

#### Scenario: Tool round trip
- **WHEN** the model calls a tool in the first step and answers with text in the second
- **THEN** the run makes exactly two model calls and then stops

### Requirement: Run returns the messages it added
A run SHALL return the new messages it added, in order: the prompt messages, each assistant message, and each tool result.

#### Scenario: Messages after a tool round trip
- **WHEN** a run with one prompt message has the model call one tool and then answer
- **THEN** the run returns the prompt, the assistant tool-call message, the tool result, and the final assistant message, in that order

### Requirement: Tool registry
Each tool SHALL have a name, a description, a JSON Schema for its input and an executor, and the core SHALL send every tool's name, description and schema to the model on each model call.

#### Scenario: Tool definitions offered to the model
- **WHEN** a run is started with a tool named `skill`
- **THEN** each model request offers a tool named `skill` with its description and input schema

### Requirement: Tool calls dispatched to their executor
The core SHALL send each tool call the model makes to the executor of the tool with the matching name.

#### Scenario: Matching executor runs
- **WHEN** the model calls the tool `echo` with id `c1`
- **THEN** the `echo` tool's executor runs with that call's id and arguments

### Requirement: Unknown tool reported to the model
When the model calls a tool that is not in the run's tool set, the core SHALL return an error tool result naming the unknown tool to the model and continue the run.

#### Scenario: Model calls a missing tool
- **WHEN** the model calls `missing` and the run only has `echo`
- **THEN** the tool result is an error that says `missing` is unknown, and the model is called again with it

### Requirement: Tool input validated against its schema
The core SHALL validate each tool call's input against the tool's JSON Schema before the tool runs, and SHALL send any validation error back to the model as an error tool result without running the tool.

#### Scenario: Input that breaks the schema
- **WHEN** the model calls a tool without a property its schema requires
- **THEN** the tool does not run, and the model receives an error tool result describing the validation failure

#### Scenario: Input that is not valid JSON
- **WHEN** the model's tool-call arguments are not a valid JSON object
- **THEN** the tool does not run, and the model receives an error tool result about the invalid arguments

### Requirement: Parallel-safe tools run concurrently
When the model asks for several tools in one step, the core SHALL run the tools marked safe to run in parallel at the same time, and the rest one at a time.

#### Scenario: Two parallel-safe calls
- **WHEN** the model calls two tools in one step and both are marked parallel-safe
- **THEN** their executions overlap

#### Scenario: A call not marked parallel-safe
- **WHEN** the model calls two tools in one step and one is not marked parallel-safe
- **THEN** that call does not run at the same time as any other call

### Requirement: Per-tool timeout
The core SHALL enforce a timeout on each tool call, and a call that exceeds it SHALL end as an error tool result.

#### Scenario: Tool exceeds its timeout
- **WHEN** a tool runs longer than its timeout
- **THEN** the core stops waiting for it and the model receives an error tool result for that call

### Requirement: Tool failure becomes a tool result
A tool failure SHALL become a tool result the model can see, and SHALL NOT end the run.

#### Scenario: Tool reports an error
- **WHEN** a tool fails during a step
- **THEN** the model receives an error tool result for that call in the next step, and the run continues

### Requirement: Tool results feed the next step
After running a step's tools, the core SHALL add their results to the conversation and call the model again.

#### Scenario: Second model call sees the result
- **WHEN** the model calls one tool in the first step
- **THEN** the second model request holds the prompt, the assistant tool call and the tool result

### Requirement: Single ordered run event stream
The core SHALL emit a single ordered stream of run events: `agent_start`, `turn_start`, `message_start`, `message_update`, `message_end`, `tool_execution_start`, `tool_execution_end`, `turn_end` and `agent_end`.

#### Scenario: Events of a one-tool run
- **WHEN** the model calls one tool and then answers
- **THEN** the events are `agent_start`, `turn_start`, the prompt's `message_start`/`message_end`, the assistant's `message_start`/`message_end`, `tool_execution_start`, `tool_execution_end`, the tool result's `message_start`/`message_end`, `turn_end`, `turn_start`, the assistant's `message_start`/`message_end`, `turn_end`, `agent_end`

### Requirement: Model deltas passed through
The core SHALL pass the inference client's text and reasoning deltas through to the run event stream as they arrive.

#### Scenario: Streamed text reaches the caller
- **WHEN** the model streams its reply in several text deltas
- **THEN** the run event stream carries a `message_update` for each delta, in order, before the assistant's `message_end`

### Requirement: Tool progress events
The core SHALL emit tool progress events while a tool that reports progress is running.

#### Scenario: Tool reports progress
- **WHEN** a running tool reports progress
- **THEN** a tool progress event appears between that call's `tool_execution_start` and `tool_execution_end`

### Requirement: Tool execution end events in call order
The core SHALL emit the `tool_execution_end` events of a step in the order the model made the calls.

#### Scenario: Second call finishes first
- **WHEN** the model calls tools `a` then `b` in one step and `b` finishes first
- **THEN** the `tool_execution_end` for `a` is emitted before the one for `b`

### Requirement: Step finished event
At the end of each step the core SHALL emit a step-finished event (`turn_end`) carrying the step's assistant message with its usage and the step's tool results.

#### Scenario: Step with a tool call
- **WHEN** a step's model call reports usage and the model called one tool
- **THEN** that step's `turn_end` carries the assistant message with its usage and the one tool result

### Requirement: Run finished event carries the stop reason
The core SHALL end every run with a run-finished event (`agent_end`) that carries the run's stop reason.

#### Scenario: Run ends normally
- **WHEN** the model ends its turn without calling a tool
- **THEN** the last event is `agent_end` and it carries the stop reason end of turn

### Requirement: Stop when the model ends its turn
A run SHALL stop when the model ends its turn without calling a tool.

#### Scenario: Text-only reply
- **WHEN** the first model call answers with text and no tool calls
- **THEN** the run makes no further model calls and finishes

### Requirement: Stop at the maximum number of steps
A run SHALL stop when it reaches its maximum number of steps; a step at the limit that still calls tools SHALL end the run with the stop reason error and a message saying it stopped after that many turns.

#### Scenario: Model keeps calling tools
- **WHEN** the step limit is 3 and the model calls a tool on every step
- **THEN** the run makes 3 model calls and ends with the stop reason error and the message `stopped after 3 turns`

### Requirement: Default step limit
When the caller sets no maximum number of steps, a run SHALL allow at most 16 steps.

#### Scenario: No limit given
- **WHEN** a run is started without a step limit and the model calls a tool on every step
- **THEN** the run ends after its 16th model call

### Requirement: Stop at the token budget
A run SHALL stop when it reaches its token budget.

#### Scenario: Budget exhausted
- **WHEN** the tokens used by a run's model calls reach the run's token budget
- **THEN** the run makes no further model calls and finishes

### Requirement: Stop on an unrecoverable model error
A run SHALL stop on an unrecoverable model error, ending the step normally with the stop reason error.

#### Scenario: Model call fails
- **WHEN** the model call fails with the error `boom`
- **THEN** the assistant message ends with the stop reason error and the message `boom`, followed by `turn_end` and `agent_end`

### Requirement: Abort stops the model request
When the run's cancellation signal fires, the core SHALL stop the model request in flight.

#### Scenario: Abort during streaming
- **WHEN** the cancellation signal fires while the model is streaming
- **THEN** the model request is stopped

### Requirement: Abort signals running tools
When the run's cancellation signal fires, the core SHALL signal every running tool and wait a short grace period for them before finishing the run.

#### Scenario: Abort during a tool call
- **WHEN** the cancellation signal fires while a tool is running
- **THEN** the tool is signalled to stop and the core waits up to the grace period before finishing

### Requirement: Aborted runs finish with the aborted stop reason
A run whose cancellation signal fires SHALL finish with the stop reason aborted.

#### Scenario: Run aborted
- **WHEN** the cancellation signal fires during a run
- **THEN** the run finishes with the stop reason aborted

### Requirement: Aborted runs return their messages
A run that is aborted SHALL still return the messages it produced before the abort.

#### Scenario: Abort after one complete step
- **WHEN** a run is aborted during its second step
- **THEN** it returns the prompt and the messages of the first step

### Requirement: Interception before each model call
Before each model call the core SHALL call out to its caller, which can replace that call's context (system prompt, messages and tools) for that call only.

#### Scenario: Rewritten system prompt
- **WHEN** the caller replaces the system prompt before each model call
- **THEN** each model request carries the replacement, while the run's own messages still accumulate as before

### Requirement: Interception after each model call
After each model call the core SHALL call out to its caller.

#### Scenario: Caller notified after the model answers
- **WHEN** a model call finishes
- **THEN** the caller's after-model-call interception point runs before any tool of that step

### Requirement: Before-tool-call interception can block
Before each tool call runs, after `tool_execution_start` and the argument checks, the core SHALL call out to its caller, which can block the call; a blocked tool SHALL NOT run, and its result SHALL be an error carrying the caller's reason.

#### Scenario: Caller blocks a call
- **WHEN** the caller blocks the call to `echo` with the reason `echo is off`
- **THEN** `echo` does not run, and the model receives the error tool result `echo is off`

### Requirement: Blocked calls still end with tool_execution_end
A blocked tool call SHALL still be followed by its `tool_execution_end` event, marked as an error.

#### Scenario: Observers see a blocked call
- **WHEN** the caller blocks a tool call
- **THEN** the run event stream carries `tool_execution_end` for that call with `isError` true

### Requirement: After-tool-call interception can change the result
After each tool call runs, the core SHALL call out to its caller, which can override the result's content, its error flag, or both; this interception point SHALL NOT run for blocked calls.

#### Scenario: Caller redacts the content
- **WHEN** a tool returns `echo for c1` and the caller overrides only the content with `[redacted]`
- **THEN** the model receives the non-error tool result `[redacted]`

#### Scenario: Blocked call skips the after hook
- **WHEN** the caller blocks a call and would also override results after tool calls
- **THEN** the blocked call's result is the block reason, not the override

### Requirement: Tool interception skipped for unknown tools and invalid arguments
The core SHALL NOT call the before-tool-call or after-tool-call interception points for a call to an unknown tool or a call whose arguments are invalid.

#### Scenario: Unknown tool
- **WHEN** the model calls a tool that does not exist
- **THEN** the caller's tool interception points are not called for it

#### Scenario: Invalid arguments
- **WHEN** the model calls a known tool with invalid arguments
- **THEN** the caller's tool interception points are not called for it
