# harness Specification

## Purpose
The harness (layer 3) turns the agent loop into a running agent: it assembles each run's system prompt and tools, combines client system text with the agent's own, and owns sessions, lifecycle hooks, compaction, logging, run-time configuration and turn control.

## Requirements

### Requirement: Instructions alone are the system prompt
When a giggleagent has no skills, the system SHALL use the agent project's instructions, unmodified, as the harness's system prompt.

#### Scenario: Instructions without skills
- **GIVEN** an agent project with an instructions file and no skills
- **WHEN** the giggleagent sends a request to the model with no client system text
- **THEN** the system message is exactly the instructions file's contents

### Requirement: No instructions means no system prompt of its own
When an agent project has no instructions and no skills, the system SHALL add no system prompt of its own to model requests.

#### Scenario: Agent with neither instructions nor skills
- **GIVEN** an agent project with no instructions and no skills
- **WHEN** a client sends only a user message
- **THEN** the model request contains only that user message and no system message

### Requirement: System prompt with skills
When a giggleagent has skills, the system SHALL build the system prompt from the instructions, followed by a short note telling the model how to use skills, followed by the skill catalog.

#### Scenario: Instructions then usage note then catalog
- **GIVEN** an agent project with instructions and one static skill
- **WHEN** the giggleagent calls the model
- **THEN** the system prompt starts with the instructions and a blank line, continues with the note on using skills, and ends with the `<available_skills>` catalog

### Requirement: Activation tool only with skills
The system SHALL offer the model the `skill` activation tool when the giggleagent has at least one skill, and SHALL offer no harness tools when it has none.

#### Scenario: Agent with skills
- **WHEN** a giggleagent with one or more skills calls the model
- **THEN** the request offers the `skill` tool

#### Scenario: Agent without skills
- **WHEN** a giggleagent with no skills calls the model
- **THEN** the request offers no tools

### Requirement: Tools for each run
For each run the system SHALL decide the available tools as the core skills' tools, the activation tool, and the tools of any active skill.

#### Scenario: An active skill contributes tools
- **GIVEN** a session in which a skill that provides tools has been activated
- **WHEN** the next run starts
- **THEN** the model is offered the core skills' tools, the activation tool, and the active skill's tools

### Requirement: Client system text appended in append mode
In `append` mode, when a client supplies system text, the system SHALL use the agent's system prompt with trailing whitespace trimmed, then a blank line, then the client's system text.

#### Scenario: Client system message appended
- **GIVEN** a giggleagent whose `client_system_prompt` is `append` and whose system prompt is non-empty
- **WHEN** a client request includes a system message "Use French."
- **THEN** the model receives one system message: the agent's system prompt without trailing whitespace, a blank line, then "Use French."

### Requirement: Client system text alone when the agent has no prompt
In `append` mode, when the agent has no system prompt of its own, the system SHALL pass the client's system text to the model unmodified as the system prompt.

#### Scenario: Agent without a prompt receives a client system message
- **GIVEN** a giggleagent with no instructions and no skills
- **WHEN** a client request includes a system message "Use French."
- **THEN** the model receives exactly one system message, "Use French."

### Requirement: Harness prompt unmodified without client system text
When a client supplies no system text, the system SHALL send the harness's system prompt unmodified.

#### Scenario: No client system message
- **GIVEN** a giggleagent with instructions
- **WHEN** a client request has no system or developer messages
- **THEN** the model's system message equals the harness's system prompt byte for byte

### Requirement: Append is the default client system prompt mode
When the agent project does not set `client_system_prompt`, the system SHALL combine client system text using `append`.

#### Scenario: Mode not set
- **GIVEN** an agent project whose manifest omits `client_system_prompt`
- **WHEN** a client sends a system message
- **THEN** the client's text is appended after the agent's system prompt

### Requirement: Replace mode
When the agent project sets `client_system_prompt = "replace"`, the system SHALL use a client's system text in place of the agent's system prompt.

#### Scenario: Client text replaces the agent's prompt
- **GIVEN** a giggleagent built with `client_system_prompt = "replace"`
- **WHEN** a client request includes a system message
- **THEN** the model's system prompt is the client's system text instead of the agent's system prompt

### Requirement: Ignore mode
When the agent project sets `client_system_prompt = "ignore"`, the system SHALL disregard a client's system text and use the agent's system prompt alone.

#### Scenario: Client text is ignored
- **GIVEN** a giggleagent built with `client_system_prompt = "ignore"`
- **WHEN** a client request includes a system message
- **THEN** the model's system prompt is the agent's system prompt only

### Requirement: Session lifecycle
The system SHALL create, continue, list and end sessions.

#### Scenario: Continuing a session
- **GIVEN** a session that has completed one turn
- **WHEN** a UX adapter submits a second input to the same session
- **THEN** the second turn's run sees the first turn's messages in its context

### Requirement: Session state
A session SHALL hold its transcript, its active skills, its settings (model and limits) and its usage totals.

#### Scenario: Usage totals accumulate
- **GIVEN** a session that has completed two turns
- **WHEN** its usage totals are read
- **THEN** they include the usage of every model call in both turns

### Requirement: One run per turn
For each turn the system SHALL take the user input, assemble the context, start exactly one run on the agent core, and append the run's new messages to the session's transcript.

#### Scenario: Turn appends to the transcript
- **WHEN** a turn's run finishes
- **THEN** the run's new messages are appended to the transcript and the session's usage is updated

### Requirement: Pluggable session storage
The system SHALL keep sessions in memory by default, behind a single storage interface that lets a giggleagent store sessions on disk or in a database instead.

#### Scenario: Default storage
- **WHEN** a giggleagent is built without choosing a session store
- **THEN** its sessions are kept in memory

### Requirement: Context assembly
For each run the system SHALL build what the model sees from the agent's instructions, the skill catalog, the session transcript, and whatever the active skills add.

#### Scenario: Active skill content included
- **GIVEN** a session with an active spec skill
- **WHEN** the next run starts
- **THEN** the model's context includes the instructions, the catalog, the transcript and the active skill's instructions

### Requirement: Lifecycle hook points
The system SHALL expose named lifecycle hooks that plugins and active giggle skills can observe or change: session start and end, turn start and end, before and after each model call, before and after each tool call, before and after compaction, and errors.

#### Scenario: Session start hook
- **GIVEN** a plugin observing session events
- **WHEN** a new session is created
- **THEN** the plugin is notified of the session start

### Requirement: Turn hooks bracket the run
The system SHALL call the turn start hook before compacting and assembling the context, and the turn end hook after appending the run's messages to the transcript and updating usage.

#### Scenario: Turn hook order
- **WHEN** a turn is submitted
- **THEN** the turn start hook runs before the run starts, and the turn end hook runs after the transcript is updated and before the UX adapter is told the turn finished

### Requirement: Compaction near the context window
When a session's context gets close to the model's context window, as known from the inference client's capabilities, the system SHALL compact the context before the next run.

#### Scenario: Context near the limit
- **GIVEN** a session whose context is close to the model's context window
- **WHEN** the next turn is submitted
- **THEN** the context is compacted before the run starts

### Requirement: Default compaction strategy
The default compaction strategy SHALL summarize older turns with the model and keep recent turns, the instructions of active skills, and unresolved tool calls word for word.

#### Scenario: Default compaction keeps what matters
- **WHEN** the default strategy compacts a session
- **THEN** older turns are replaced by a model-written summary while recent turns, active skills' instructions and unresolved tool calls are kept verbatim

### Requirement: Swappable compaction strategy
The system SHALL allow the compaction strategy to be replaced.

#### Scenario: Custom strategy
- **GIVEN** a giggleagent configured with a different compaction strategy
- **WHEN** compaction is triggered
- **THEN** that strategy is used instead of the default

### Requirement: Compaction hooks
The system SHALL run a hook before and a hook after each compaction.

#### Scenario: Hooks around compaction
- **WHEN** compaction runs
- **THEN** the before-compaction hook runs first and the after-compaction hook runs once it finishes

### Requirement: Structured spans
The system SHALL record structured spans for each session, turn, run, model call and tool call, carrying ids, timings, usage and errors.

#### Scenario: Tool call span
- **WHEN** a tool call completes
- **THEN** a span for it is recorded with its id, timing and any error

### Requirement: Default log output
By default the system SHALL write its spans and events to standard error, in either a readable or a JSON format.

#### Scenario: JSON logs
- **GIVEN** a giggleagent configured for JSON log output
- **WHEN** a turn runs
- **THEN** its spans are written to standard error as JSON

### Requirement: Build-time and run-time configuration merge
The system SHALL merge what the agent project baked in at build time (instructions, skills, plugins, default model) with run-time settings from environment variables or a config file (API keys, endpoints, log level, limits).

#### Scenario: Run-time setting supplied
- **GIVEN** a giggleagent built with baked-in instructions
- **WHEN** it starts with run-time settings for its endpoint
- **THEN** it uses the baked-in instructions together with the run-time endpoint

### Requirement: Secrets only at run time
The system SHALL take secrets only from run-time settings and SHALL never compile them into a giggleagent.

#### Scenario: API key from the environment
- **WHEN** a giggleagent starts
- **THEN** its inference API key is read from run-time settings, not from the binary

### Requirement: Run-time turn limit override
The system SHALL let a deployment override the agent project's default turn limit at run time with `--max-turns <n>`.

#### Scenario: Lower turn cap at run time
- **GIVEN** a giggleagent whose manifest sets a turn limit
- **WHEN** it is started with `--max-turns 1` and the model calls a tool
- **THEN** the run stops after one turn with an error naming the limit

### Requirement: Turn cancellation
Each turn SHALL get one cancellation signal, and an abort from the UX layer SHALL cancel that turn's run.

#### Scenario: Client disconnects
- **GIVEN** a turn in progress
- **WHEN** the UX adapter aborts it because the client disconnected
- **THEN** the turn's run is cancelled

### Requirement: Second input during a running turn
When a session receives a second input while a turn is still running, the system SHALL handle it by a defined policy: reject it, queue it, or abort the current turn.

#### Scenario: Concurrent input
- **GIVEN** a session with a turn in progress
- **WHEN** a second input arrives for that session
- **THEN** the harness rejects it, queues it, or aborts the current turn according to its policy, and never runs two turns of one session at once

### Requirement: Session interface for UX adapters
The system SHALL offer every UX adapter the same interface: create or continue a session, submit a turn, receive the turn's event stream, and abort.

#### Scenario: Adapter submits a turn
- **WHEN** a UX adapter submits a turn to a session
- **THEN** it receives that turn's events as a stream and can abort the turn

### Requirement: Adapters run the agent through the harness
UX adapters SHALL run the agent loop only through the harness's agent definition, never by calling the agent core directly.

#### Scenario: Any adapter runs a request
- **WHEN** any UX adapter handles a message
- **THEN** the run goes through the harness's agent definition, which applies the giggleagent's plugins
