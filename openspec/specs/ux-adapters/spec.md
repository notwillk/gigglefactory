# ux-adapters Specification

## Purpose
The UX layer is how people and programs reach a giggleagent: the manifest's `ux` list chooses which UX adapters are compiled in, each adapter shapes part of the giggleagent's command line, and the generated dispatch decides which adapter runs.

## Requirements

### Requirement: Adapters listed in the manifest
The system SHALL compile into a giggleagent exactly the UX adapters listed in the manifest's `[agent] ux` key, in the listed order.

#### Scenario: Server and CLI in one binary
- **WHEN** a manifest has `ux = ["openai", "cli"]` and is built
- **THEN** the giggleagent offers both the `serve` subcommand and the top-level `-m` / `--message` option

#### Scenario: CLI only
- **WHEN** a manifest has `ux = ["cli"]` and is built
- **THEN** the giggleagent offers `-m` / `--message` and no `serve` subcommand

### Requirement: Default adapter list
The system SHALL compile in only the OpenAI-compatible server adapter (`["openai"]`) when the manifest has no `ux` key.

#### Scenario: No ux key
- **WHEN** a manifest has no `ux` key and is built
- **THEN** the giggleagent offers the `serve` subcommand and runs it when started with no arguments

### Requirement: Unknown adapters rejected
The compiler SHALL reject a `ux` list that names an adapter it does not know, with a clear error.

#### Scenario: Unknown adapter
- **WHEN** a manifest has `ux = ["nope"]`
- **THEN** `gigglefactory build` exits non-zero with an error naming the unknown ux adapter

### Requirement: Duplicate adapters rejected
The compiler SHALL reject a `ux` list that names the same adapter more than once.

#### Scenario: Adapter listed twice
- **WHEN** a manifest has `ux = ["openai", "openai"]`
- **THEN** `gigglefactory check` exits non-zero with an error saying the adapter is listed twice

### Requirement: Overlapping subcommands rejected
The compiler SHALL reject a `ux` list in which two adapters offer the same subcommand.

#### Scenario: Two adapters offering serve
- **WHEN** a manifest lists two adapters that both provide a `serve` subcommand
- **THEN** `gigglefactory check` exits non-zero with an error naming both adapters and the subcommand

### Requirement: At most one message owner
The compiler SHALL reject a `ux` list in which more than one adapter owns the top-level `--message` option.

#### Scenario: Two message owners
- **WHEN** a manifest lists two adapters that both take `--message`
- **THEN** `gigglefactory check` exits non-zero with an error naming both adapters

### Requirement: OpenAI adapter adds serve
The system SHALL add the `serve` subcommand to the giggleagent's command line when the `openai` adapter is compiled in.

#### Scenario: Serve available
- **WHEN** a giggleagent with the `openai` adapter is run as `agent serve`
- **THEN** it starts the OpenAI-compatible server

### Requirement: CLI adapter adds the message option
The system SHALL add the top-level `-m` / `--message` option, rather than a subcommand or bare argument, to the giggleagent's command line when the `cli` adapter is compiled in.

#### Scenario: Message option available
- **WHEN** a giggleagent with the `cli` adapter is run as `agent -m "hello"`
- **THEN** the CLI adapter sends `hello` as one message

### Requirement: Message takes precedence
The system SHALL run the message-owning adapter when `--message` is given, before considering any subcommand.

#### Scenario: Message given to a server-and-CLI agent
- **WHEN** a giggleagent with `ux = ["openai", "cli"]` is run as `agent -m "talk like a pirate"`
- **THEN** it answers on the command line and does not start the server

### Requirement: Subcommand runs when given
The system SHALL run the given subcommand's adapter when no `--message` is given and a subcommand is.

#### Scenario: Explicit serve on a CLI-first agent
- **WHEN** a giggleagent with `ux = ["cli", "openai"]` is run as `agent serve`
- **THEN** it starts the OpenAI-compatible server

### Requirement: First adapter's default runs otherwise
The system SHALL run the first listed adapter's default command when neither `--message` nor a subcommand is given; the `openai` adapter's default is `serve`.

#### Scenario: No arguments on a server-first agent
- **WHEN** a giggleagent with `ux = ["openai", "cli"]` is started with no arguments
- **THEN** it serves the OpenAI-compatible API

### Requirement: CLI-first agent without a message prints usage
The system SHALL print usage and exit with code 2 when the first listed adapter is `cli` (which has no default) and neither `--message` nor a subcommand is given.

#### Scenario: No arguments on a CLI-only agent
- **WHEN** a giggleagent with `ux = ["cli"]` is started with no arguments
- **THEN** it prints a usage message and exits with code 2

### Requirement: Subcommands of absent adapters rejected
The system SHALL treat a subcommand whose adapter is not compiled in as a usage error and exit with code 2.

#### Scenario: Serve on a CLI-only agent
- **WHEN** a giggleagent with `ux = ["cli"]` is run as `agent serve`
- **THEN** it exits with code 2 and does not start a server

### Requirement: Agent-wide flags work everywhere
The system SHALL accept flags that apply to the whole agent, such as `--max-turns`, with every adapter and whichever command runs.

#### Scenario: Turn cap with the server
- **WHEN** a server-first giggleagent is started as `agent --max-turns 1`
- **THEN** the server it starts caps each run at 1 turn

#### Scenario: Turn cap with the CLI
- **WHEN** a giggleagent with the `cli` adapter is run as `agent --max-turns 1 -m "hi"`
- **THEN** that run is capped at 1 turn

### Requirement: Cancellation becomes an abort
Every UX adapter SHALL pass client disconnects and cancellations to the harness as an abort of the turn in progress.

#### Scenario: Client cancels
- **WHEN** a client of any adapter disconnects or cancels while a turn is running
- **THEN** the turn is aborted

### Requirement: Responses API adapter
The system SHALL offer an OpenAI Responses API adapter that serves `/v1/responses`.

#### Scenario: Responses request
- **WHEN** a giggleagent built with the Responses API adapter receives a request on `/v1/responses`
- **THEN** it runs a turn and replies in the Responses API format

### Requirement: TUI adapter
The system SHALL offer a TUI or chat adapter that provides an interactive, multi-turn terminal interface to a giggleagent.

#### Scenario: Multi-turn terminal chat
- **WHEN** a user starts a giggleagent built with the TUI adapter and sends several messages
- **THEN** each reply takes the earlier messages of that conversation into account

### Requirement: A2A adapter
The system SHALL offer an A2A adapter so that other agents can find and call a giggleagent over the Agent2Agent protocol.

#### Scenario: Another agent calls the giggleagent
- **WHEN** an A2A client discovers a giggleagent built with the A2A adapter and sends it a task
- **THEN** the giggleagent runs it and responds over A2A

### Requirement: ACP adapter
The system SHALL offer an ACP adapter so that editors can drive a giggleagent over the Agent Client Protocol.

#### Scenario: Editor drives the agent
- **WHEN** an ACP-capable editor connects to a giggleagent built with the ACP adapter and sends a prompt
- **THEN** the giggleagent runs the turn and responds over ACP
