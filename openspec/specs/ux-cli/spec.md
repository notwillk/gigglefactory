# ux-cli Specification

## Purpose
The CLI UX adapter lets a person or script send one message to a giggleagent with `agent -m "message"`, see the reply on stdout and the agent's tool activity on stderr, and get a meaningful exit code.

## Requirements

### Requirement: Send one message
The system SHALL, for `agent -m "message"` (or `--message "message"`), send that one message, wait for the reply, print it and exit.

#### Scenario: Sending a message
- **WHEN** a user runs `agent -m "talk like a pirate"`
- **THEN** the agent's reply is printed and the process exits

### Requirement: Message from stdin
The system SHALL read the message from standard input when the message argument is `-` (`--message -`).

#### Scenario: Piped message
- **WHEN** a user runs `echo hello | agent --message -`
- **THEN** the message sent to the model is `hello`

### Requirement: Message is never mistaken for a subcommand or flag
The system SHALL send the option's value as the message even when it starts with `-` or equals a subcommand name such as `serve`.

#### Scenario: Message starting with a dash
- **WHEN** a user runs `agent -m "-v is not a flag here"`
- **THEN** the message sent to the model is `-v is not a flag here`

#### Scenario: Message that is a subcommand name
- **WHEN** a user runs `agent -m serve` on an agent that also has the `serve` subcommand
- **THEN** `serve` is sent as the message and no server starts

### Requirement: Reply streams to stdout
The system SHALL write the reply to standard output as it arrives, and nothing else to standard output.

#### Scenario: Reply on stdout only
- **WHEN** the agent calls a tool and then replies
- **THEN** standard output contains the reply text and no tool activity

### Requirement: Tool calls shown on stderr
The system SHALL write each tool call the agent starts to standard error as `→ <tool> <arguments as JSON>`.

#### Scenario: Skill call line
- **WHEN** the model calls the `skill` tool with `{"name":"pirate-voice"}`
- **THEN** standard error contains the line `→ skill {"name":"pirate-voice"}`

### Requirement: Tool results shown on stderr
The system SHALL write each tool result to standard error as `← <tool> ok (<N> chars)` on success, or `← <tool> error: <message>` when the tool failed.

#### Scenario: Successful tool
- **WHEN** the `skill` tool returns 412 characters
- **THEN** standard error contains the line `← skill ok (412 chars)`

#### Scenario: Failed tool
- **WHEN** the `skill` tool returns the error `unknown skill`
- **THEN** standard error contains the line `← skill error: unknown skill`

### Requirement: Exit 0 on success
The system SHALL exit with code 0 when the reply completes successfully.

#### Scenario: Successful exchange
- **WHEN** the model replies without error
- **THEN** the process exits with code 0

### Requirement: Exit 1 on a model error
The system SHALL exit with code 1, with the error on standard error, when the run ends in a model error.

#### Scenario: Upstream rejects the key
- **WHEN** the inference endpoint answers with 401
- **THEN** the process exits with code 1 and standard error mentions the 401

### Requirement: Exit 1 at the turn cap
The system SHALL exit with code 1, with the reason on standard error, when the run reaches the turn cap set by the manifest's `max_turns` or `--max-turns`.

#### Scenario: One-turn cap
- **WHEN** a user runs `agent --max-turns 1 -m "talk like a pirate"` and the model calls a tool
- **THEN** the process exits with code 1 and standard error contains `stopped after 1 turns`

### Requirement: Exit 2 on an empty message
The system SHALL treat an empty message (including empty or whitespace-only stdin with `--message -`) as a usage error and exit with code 2 without calling the model.

#### Scenario: Empty message
- **WHEN** a user runs `agent -m ""`
- **THEN** the process exits with code 2 and no model call is made

### Requirement: One exchange per invocation
The system SHALL keep no conversation between invocations; each invocation sends only its own message.

#### Scenario: Second invocation has no history
- **WHEN** a user runs `agent -m "first"` and then `agent -m "second"`
- **THEN** the model receives no trace of `first` when answering `second`

### Requirement: Cancellation aborts the turn
The system SHALL abort the turn in progress when the user cancels the invocation, for example with Ctrl+C.

#### Scenario: Ctrl+C during a reply
- **WHEN** the user presses Ctrl+C while the agent is replying
- **THEN** the turn is aborted and the process exits
