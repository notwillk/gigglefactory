//! giggle-ux-cli: a command-line UX adapter (layer 4 in docs/design).
//!
//! - `run [PROMPT]`: answer one prompt (the argument, or all of stdin) and
//!   exit. The reply streams to stdout; tool activity goes to stderr.
//! - `chat`: one stdin line per turn, with the conversation kept in memory
//!   for the life of the process.
//!
//! Unlike the OpenAI server, this adapter shows what the agent does: every
//! tool call and its outcome is printed to stderr.

use futures_util::StreamExt;
use giggle_core::{AgentContext, AgentEvent, AgentToolResult, agent_loop};
use giggle_harness::AgentDefinition;
use giggle_inference::{AssistantMessageEvent, Content, Message, StopReason, UserMessage};
use std::io::{IsTerminal, Write};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

/// This adapter's subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum Commands {
    /// Answer one prompt and exit (the prompt is the argument, or stdin).
    Run(RunArgs),
    /// Chat: one line per turn, with the conversation kept in memory.
    Chat(ChatArgs),
}

#[derive(Debug, Default, clap::Args)]
pub struct RunArgs {
    /// The prompt. Read from stdin when omitted.
    pub prompt: Option<String>,
}

#[derive(Debug, Default, clap::Args)]
pub struct ChatArgs {}

/// What runs when the giggleagent is started without a subcommand.
pub fn default_command() -> Commands {
    Commands::Chat(ChatArgs::default())
}

/// Run one of this adapter's subcommands; returns the process exit code.
pub async fn dispatch(command: Commands, agent: AgentDefinition) -> i32 {
    match command {
        Commands::Run(args) => run(args, agent).await,
        Commands::Chat(_) => chat(agent).await,
    }
}

async fn run(args: RunArgs, agent: AgentDefinition) -> i32 {
    let prompt = match args.prompt {
        Some(prompt) => prompt,
        None => {
            let mut input = String::new();
            if let Err(err) = tokio::io::stdin().read_to_string(&mut input).await {
                eprintln!("{}: reading stdin: {err}", agent.name);
                return 2;
            }
            input
        }
    };
    let prompt = prompt.trim_end_matches(['\n', '\r']);
    if prompt.trim().is_empty() {
        eprintln!(
            "{}: no prompt (pass one as an argument or on stdin)",
            agent.name
        );
        return 2;
    }
    match turn(&agent, &[], prompt).await {
        Ok(_) => 0,
        Err(error) => {
            eprintln!("{}: error: {error}", agent.name);
            1
        }
    }
}

async fn chat(agent: AgentDefinition) -> i32 {
    let interactive = std::io::stdin().is_terminal();
    let mut history: Vec<Message> = Vec::new();
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    loop {
        if interactive {
            eprint!("> ");
            let _ = std::io::stderr().flush();
        }
        let line = match lines.next_line().await {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(err) => {
                eprintln!("{}: reading stdin: {err}", agent.name);
                return 2;
            }
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line == "/exit" {
            break;
        }
        match turn(&agent, &history, line).await {
            Ok(added) => history.extend(added),
            // A failed turn is reported and left out of the history.
            Err(error) => eprintln!("{}: error: {error}", agent.name),
        }
    }
    0
}

/// Run one prompt against `history`, rendering to stdout/stderr. Returns the
/// messages the run added, or the error if its last turn failed.
async fn turn(
    agent: &AgentDefinition,
    history: &[Message],
    prompt: &str,
) -> Result<Vec<Message>, String> {
    let context = AgentContext {
        system_prompt: Some(agent.system_prompt_for(&[])),
        messages: history.to_vec(),
    };
    let prompts = vec![Message::User(UserMessage::text(prompt))];
    let mut events = agent_loop(prompts, context, agent.config.clone());
    let stdout = std::io::stdout();
    let stderr = std::io::stderr();
    let mut renderer = Renderer::new(stdout.lock(), stderr.lock());
    while let Some(event) = events.next().await {
        renderer.event(&event);
    }
    renderer.finish()
}

/// Turns [`AgentEvent`]s into terminal output: reply text to `out`, tool
/// activity to `err`.
pub struct Renderer<O: Write, E: Write> {
    out: O,
    err: E,
    /// Whether the reply text so far ends with a newline (or is empty).
    at_line_start: bool,
    last: Option<giggle_inference::AssistantMessage>,
    added: Vec<Message>,
}

impl<O: Write, E: Write> Renderer<O, E> {
    pub fn new(out: O, err: E) -> Self {
        Self {
            out,
            err,
            at_line_start: true,
            last: None,
            added: Vec::new(),
        }
    }

    pub fn event(&mut self, event: &AgentEvent) {
        match event {
            AgentEvent::MessageUpdate {
                assistant_message_event: AssistantMessageEvent::TextDelta { delta, .. },
                ..
            } => {
                let _ = self.out.write_all(delta.as_bytes());
                let _ = self.out.flush();
                self.at_line_start = delta.ends_with('\n');
            }
            AgentEvent::ToolExecutionStart {
                tool_name, args, ..
            } => {
                self.break_line();
                let _ = writeln!(self.err, "→ {tool_name} {args}");
            }
            AgentEvent::ToolExecutionEnd {
                tool_name, result, ..
            } => {
                let _ = writeln!(self.err, "← {tool_name} {}", outcome(result));
            }
            AgentEvent::TurnEnd { message, .. } => self.last = Some(message.clone()),
            AgentEvent::AgentEnd { messages } => self.added = messages.clone(),
            _ => {}
        }
    }

    /// End the reply; the run's new messages, or its error.
    pub fn finish(mut self) -> Result<Vec<Message>, String> {
        self.break_line();
        match self.last {
            Some(last) if matches!(last.stop_reason, StopReason::Error | StopReason::Aborted) => {
                Err(last
                    .error_message
                    .unwrap_or_else(|| "the model call failed".into()))
            }
            Some(_) => Ok(self.added),
            None => Err("the agent ended without a reply".into()),
        }
    }

    /// Keep stderr lines and the next output off a half-written reply line.
    fn break_line(&mut self) {
        if !self.at_line_start {
            let _ = writeln!(self.out);
            let _ = self.out.flush();
            self.at_line_start = true;
        }
    }
}

fn outcome(result: &AgentToolResult) -> String {
    let text: String = result
        .content
        .iter()
        .filter_map(|c| match c {
            Content::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    if result.is_error {
        format!("error: {text}")
    } else {
        format!("ok ({} chars)", text.chars().count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giggle_inference::{AssistantMessage, Model};
    use serde_json::json;

    fn model() -> Model {
        Model {
            id: "m".into(),
            name: "m".into(),
            api: "fake".into(),
            provider: "fake".into(),
            base_url: String::new(),
            context_window: None,
            max_tokens: None,
        }
    }

    fn delta(text: &str) -> AgentEvent {
        let partial = AssistantMessage::empty(&model());
        AgentEvent::MessageUpdate {
            message: partial.clone(),
            assistant_message_event: AssistantMessageEvent::TextDelta {
                content_index: 0,
                delta: text.into(),
                partial,
            },
        }
    }

    #[test]
    fn renders_text_to_stdout_and_tools_to_stderr() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut renderer = Renderer::new(&mut out, &mut err);
        renderer.event(&delta("Looking"));
        renderer.event(&AgentEvent::ToolExecutionStart {
            tool_call_id: "c1".into(),
            tool_name: "skill".into(),
            args: json!({"name": "pirate-voice"}),
        });
        renderer.event(&AgentEvent::ToolExecutionEnd {
            tool_call_id: "c1".into(),
            tool_name: "skill".into(),
            result: AgentToolResult::text("Say arr."),
            is_error: false,
        });
        renderer.event(&delta("Arr, matey"));
        renderer.event(&AgentEvent::TurnEnd {
            message: AssistantMessage::empty(&model()),
            tool_results: vec![],
        });
        renderer.event(&AgentEvent::AgentEnd { messages: vec![] });
        assert_eq!(renderer.finish(), Ok(vec![]));
        assert_eq!(String::from_utf8(out).unwrap(), "Looking\nArr, matey\n");
        assert_eq!(
            String::from_utf8(err).unwrap(),
            "→ skill {\"name\":\"pirate-voice\"}\n← skill ok (8 chars)\n"
        );
    }

    #[test]
    fn a_failed_last_turn_is_an_error() {
        let mut failed = AssistantMessage::empty(&model());
        failed.stop_reason = StopReason::Error;
        failed.error_message = Some("upstream returned 401".into());
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut renderer = Renderer::new(&mut out, &mut err);
        renderer.event(&AgentEvent::ToolExecutionEnd {
            tool_call_id: "c1".into(),
            tool_name: "skill".into(),
            result: AgentToolResult::error("unknown skill"),
            is_error: true,
        });
        renderer.event(&AgentEvent::TurnEnd {
            message: failed,
            tool_results: vec![],
        });
        assert_eq!(renderer.finish(), Err("upstream returned 401".into()));
        assert_eq!(
            String::from_utf8(err).unwrap(),
            "← skill error: unknown skill\n"
        );
    }
}
