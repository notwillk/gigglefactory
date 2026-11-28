//! giggle-core: the agent core (layer 2 in docs/design), modeled on
//! pi-agent-core's `agentLoop` and its `AgentEvent` stream.
//!
//! A run takes the prompt messages plus the context (system prompt, earlier
//! messages) and loops: ask the model for an assistant message; if it called
//! tools, run them (in parallel by default, like pi), add their results, and
//! take another turn. It stops when the model calls no tools, on a model
//! error, or at `max_turns` (a safety cap pi doesn't have).

use futures_util::{Stream, StreamExt, future::join_all};
use giggle_inference::{
    AssistantMessage, AssistantMessageEvent, Content, Context, InferenceApi, Message, Model,
    StopReason, StreamOptions, Tool, ToolCall, ToolResultMessage, channel_stream, now_millis,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tokio::sync::mpsc::Sender;

/// The default for [`AgentLoopConfig::max_turns`].
pub const DEFAULT_MAX_TURNS: usize = 16;

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// How a batch of tool calls from one assistant message runs. pi-agent-core:
/// `ToolExecutionMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolExecutionMode {
    /// Run all calls in the batch concurrently (pi's default).
    #[default]
    Parallel,
    /// Run them one at a time, in order.
    Sequential,
}

/// What a tool returns. pi-agent-core: `AgentToolResult` (subset).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentToolResult {
    pub content: Vec<Content>,
    pub is_error: bool,
}

impl AgentToolResult {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            content: vec![Content::Text { text: text.into() }],
            is_error: false,
        }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self {
            content: vec![Content::Text { text: text.into() }],
            is_error: true,
        }
    }
}

/// A tool the agent can run. pi-agent-core: `AgentTool`.
pub trait AgentTool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    /// JSON Schema for the arguments.
    fn parameters(&self) -> Value;
    /// Force a mode for batches containing this tool (pi: `executionMode`).
    fn execution_mode(&self) -> Option<ToolExecutionMode> {
        None
    }
    /// Run the tool. Failures should be returned as an error result (the
    /// model sees it), not panics.
    fn execute(&self, tool_call_id: String, args: Map<String, Value>)
    -> BoxFuture<AgentToolResult>;
}

/// What the agent works on. pi-agent-core: `AgentContext`.
#[derive(Clone, Debug, Default)]
pub struct AgentContext {
    pub system_prompt: Option<String>,
    pub messages: Vec<Message>,
}

/// How the agent calls the model and runs tools.
#[derive(Clone)]
pub struct AgentLoopConfig {
    pub api: Arc<dyn InferenceApi>,
    pub model: Model,
    pub options: StreamOptions,
    pub tools: Vec<Arc<dyn AgentTool>>,
    pub tool_execution: ToolExecutionMode,
    /// Most assistant turns per run; a turn that still calls tools at the
    /// cap ends the run with an error.
    pub max_turns: usize,
}

impl AgentLoopConfig {
    /// No tools, parallel execution, [`DEFAULT_MAX_TURNS`].
    pub fn new(api: Arc<dyn InferenceApi>, model: Model, options: StreamOptions) -> Self {
        Self {
            api,
            model,
            options,
            tools: Vec::new(),
            tool_execution: ToolExecutionMode::Parallel,
            max_turns: DEFAULT_MAX_TURNS,
        }
    }
}

/// pi-agent-core's `AgentEvent` (without `tool_execution_update` for now).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
// `MessageUpdate` carries a partial message plus the LLM event, like pi's.
// Each event is moved once through a channel, so boxing buys nothing.
#[allow(clippy::large_enum_variant)]
pub enum AgentEvent {
    AgentStart,
    TurnStart,
    MessageStart {
        message: Message,
    },
    /// Assistant messages only: the partial message and the LLM event that
    /// changed it.
    MessageUpdate {
        message: AssistantMessage,
        assistant_message_event: AssistantMessageEvent,
    },
    MessageEnd {
        message: Message,
    },
    ToolExecutionStart {
        tool_call_id: String,
        tool_name: String,
        args: Value,
    },
    ToolExecutionEnd {
        tool_call_id: String,
        tool_name: String,
        result: AgentToolResult,
        is_error: bool,
    },
    TurnEnd {
        message: AssistantMessage,
        tool_results: Vec<ToolResultMessage>,
    },
    /// Every message the run added (prompts, replies, tool results), in order.
    AgentEnd {
        messages: Vec<Message>,
    },
}

pub type AgentEventStream = Pin<Box<dyn Stream<Item = AgentEvent> + Send>>;

/// Run the agent on `prompts`. pi-agent-core: `agentLoop(prompts, context,
/// config, signal, streamFn)`. Dropping the returned stream aborts the run.
pub fn agent_loop(
    prompts: Vec<Message>,
    context: AgentContext,
    config: AgentLoopConfig,
) -> AgentEventStream {
    let (tx, stream) = channel_stream(64);
    tokio::spawn(run(prompts, context, config, tx));
    stream
}

async fn run(
    prompts: Vec<Message>,
    mut context: AgentContext,
    config: AgentLoopConfig,
    tx: Sender<AgentEvent>,
) -> Option<()> {
    let send = |event| tx.send(event);
    send(AgentEvent::AgentStart).await.ok()?;
    send(AgentEvent::TurnStart).await.ok()?;

    let mut added = Vec::new();
    for prompt in prompts {
        send(AgentEvent::MessageStart {
            message: prompt.clone(),
        })
        .await
        .ok()?;
        send(AgentEvent::MessageEnd {
            message: prompt.clone(),
        })
        .await
        .ok()?;
        context.messages.push(prompt.clone());
        added.push(prompt);
    }

    let tools: Vec<Tool> = config
        .tools
        .iter()
        .map(|tool| Tool {
            name: tool.name().to_string(),
            description: tool.description().to_string(),
            parameters: tool.parameters(),
        })
        .collect();

    let mut turn = 1;
    loop {
        let llm_context = Context {
            system_prompt: context.system_prompt.clone(),
            messages: context.messages.clone(),
            tools: tools.clone(),
        };
        let mut reply = stream_assistant(&config, &llm_context, &tx).await?;

        let calls: Vec<ToolCall> = reply
            .content
            .iter()
            .filter_map(|c| match c {
                Content::ToolCall(call) => Some(call.clone()),
                _ => None,
            })
            .collect();
        let failed = matches!(reply.stop_reason, StopReason::Error | StopReason::Aborted);
        if !failed && !calls.is_empty() && turn >= config.max_turns {
            reply.stop_reason = StopReason::Error;
            reply.error_message = Some(format!(
                "stopped after {} turns: the model was still calling tools",
                config.max_turns
            ));
        }
        let more = !calls.is_empty() && reply.stop_reason != StopReason::Error && !failed;

        send(AgentEvent::MessageEnd {
            message: Message::Assistant(reply.clone()),
        })
        .await
        .ok()?;
        context.messages.push(Message::Assistant(reply.clone()));
        added.push(Message::Assistant(reply.clone()));

        if !more {
            send(AgentEvent::TurnEnd {
                message: reply,
                tool_results: Vec::new(),
            })
            .await
            .ok()?;
            break;
        }

        let tool_results = run_tools(&config, &calls, &tx).await?;
        for result in &tool_results {
            let message = Message::ToolResult(result.clone());
            send(AgentEvent::MessageStart {
                message: message.clone(),
            })
            .await
            .ok()?;
            send(AgentEvent::MessageEnd {
                message: message.clone(),
            })
            .await
            .ok()?;
            context.messages.push(message.clone());
            added.push(message);
        }
        send(AgentEvent::TurnEnd {
            message: reply,
            tool_results,
        })
        .await
        .ok()?;
        turn += 1;
        send(AgentEvent::TurnStart).await.ok()?;
    }

    send(AgentEvent::AgentEnd { messages: added }).await.ok()
}

/// Stream one assistant message, emitting its start and updates (the caller
/// emits `MessageEnd`, after deciding the final stop reason).
async fn stream_assistant(
    config: &AgentLoopConfig,
    context: &Context,
    tx: &Sender<AgentEvent>,
) -> Option<AssistantMessage> {
    let mut events = config.api.stream(&config.model, context, &config.options);
    let mut started = false;
    let mut reply = None;
    while let Some(event) = events.next().await {
        match event {
            AssistantMessageEvent::Start { partial } => {
                started = true;
                tx.send(AgentEvent::MessageStart {
                    message: Message::Assistant(partial),
                })
                .await
                .ok()?;
            }
            AssistantMessageEvent::Done { message, .. } => {
                reply = Some(message);
                break;
            }
            AssistantMessageEvent::Error { error, .. } => {
                reply = Some(error);
                break;
            }
            update => {
                tx.send(AgentEvent::MessageUpdate {
                    message: partial_of(&update).clone(),
                    assistant_message_event: update,
                })
                .await
                .ok()?;
            }
        }
    }
    let reply = reply.unwrap_or_else(|| {
        let mut message = AssistantMessage::empty(&config.model);
        message.stop_reason = StopReason::Error;
        message.error_message = Some("model stream ended without a done or error event".into());
        message
    });
    // A failure before the stream started still gets a start/end pair.
    if !started {
        tx.send(AgentEvent::MessageStart {
            message: Message::Assistant(reply.clone()),
        })
        .await
        .ok()?;
    }
    Some(reply)
}

/// Run one batch of tool calls and return their results in call order.
async fn run_tools(
    config: &AgentLoopConfig,
    calls: &[ToolCall],
    tx: &Sender<AgentEvent>,
) -> Option<Vec<ToolResultMessage>> {
    for call in calls {
        tx.send(AgentEvent::ToolExecutionStart {
            tool_call_id: call.id.clone(),
            tool_name: call.name.clone(),
            args: Value::Object(call.arguments.clone()),
        })
        .await
        .ok()?;
    }
    let find = |name: &str| config.tools.iter().find(|t| t.name() == name).cloned();
    let sequential = config.tool_execution == ToolExecutionMode::Sequential
        || calls.iter().any(|call| {
            find(&call.name).and_then(|t| t.execution_mode()) == Some(ToolExecutionMode::Sequential)
        });
    let results: Vec<AgentToolResult> = if sequential {
        let mut results = Vec::new();
        for call in calls {
            results.push(run_tool(find(&call.name), call, config).await);
        }
        results
    } else {
        join_all(
            calls
                .iter()
                .map(|call| run_tool(find(&call.name), call, config)),
        )
        .await
    };

    let mut messages = Vec::new();
    for (call, result) in calls.iter().zip(results) {
        tx.send(AgentEvent::ToolExecutionEnd {
            tool_call_id: call.id.clone(),
            tool_name: call.name.clone(),
            is_error: result.is_error,
            result: result.clone(),
        })
        .await
        .ok()?;
        messages.push(ToolResultMessage {
            tool_call_id: call.id.clone(),
            tool_name: call.name.clone(),
            content: result.content,
            is_error: result.is_error,
            timestamp: now_millis(),
        });
    }
    Some(messages)
}

async fn run_tool(
    tool: Option<Arc<dyn AgentTool>>,
    call: &ToolCall,
    config: &AgentLoopConfig,
) -> AgentToolResult {
    if let Some(error) = &call.arguments_error {
        return AgentToolResult::error(format!(
            "invalid arguments for tool `{}`: {error}",
            call.name
        ));
    }
    match tool {
        Some(tool) => tool.execute(call.id.clone(), call.arguments.clone()).await,
        None => {
            let known: Vec<&str> = config.tools.iter().map(|t| t.name()).collect();
            AgentToolResult::error(format!(
                "unknown tool `{}` (available: {})",
                call.name,
                known.join(", ")
            ))
        }
    }
}

fn partial_of(event: &AssistantMessageEvent) -> &AssistantMessage {
    match event {
        AssistantMessageEvent::Start { partial }
        | AssistantMessageEvent::TextStart { partial, .. }
        | AssistantMessageEvent::TextDelta { partial, .. }
        | AssistantMessageEvent::TextEnd { partial, .. }
        | AssistantMessageEvent::ThinkingStart { partial, .. }
        | AssistantMessageEvent::ThinkingDelta { partial, .. }
        | AssistantMessageEvent::ThinkingEnd { partial, .. }
        | AssistantMessageEvent::ToolcallStart { partial, .. }
        | AssistantMessageEvent::ToolcallDelta { partial, .. }
        | AssistantMessageEvent::ToolcallEnd { partial, .. } => partial,
        AssistantMessageEvent::Done { message, .. } => message,
        AssistantMessageEvent::Error { error, .. } => error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giggle_inference::{AssistantMessageEventStream, DoneReason, ErrorReason, UserMessage};
    use std::sync::Mutex;
    use std::time::Duration;

    /// One scripted model reply.
    #[derive(Clone)]
    enum Reply {
        Text(&'static str),
        /// Tool calls: (id, tool name).
        Calls(Vec<(&'static str, &'static str)>),
        Fail,
    }

    /// A scripted InferenceApi: replies in order (repeating the last), and
    /// records every context it was given.
    struct FakeApi {
        replies: Vec<Reply>,
        seen: Mutex<Vec<Context>>,
    }

    impl FakeApi {
        fn new(replies: Vec<Reply>) -> Arc<Self> {
            Arc::new(Self {
                replies,
                seen: Mutex::new(Vec::new()),
            })
        }
    }

    impl InferenceApi for FakeApi {
        fn api(&self) -> &str {
            "fake"
        }

        fn stream(
            &self,
            model: &Model,
            context: &Context,
            _options: &StreamOptions,
        ) -> AssistantMessageEventStream {
            let mut seen = self.seen.lock().unwrap();
            let reply = self.replies[seen.len().min(self.replies.len() - 1)].clone();
            seen.push(context.clone());
            let mut message = AssistantMessage::empty(model);
            let start = AssistantMessageEvent::Start {
                partial: message.clone(),
            };
            let events = match reply {
                Reply::Fail => {
                    message.stop_reason = StopReason::Error;
                    message.error_message = Some("boom".into());
                    vec![AssistantMessageEvent::Error {
                        reason: ErrorReason::Error,
                        error: message,
                    }]
                }
                Reply::Text(text) => {
                    message.content.push(Content::Text { text: text.into() });
                    vec![
                        start,
                        AssistantMessageEvent::Done {
                            reason: DoneReason::Stop,
                            message,
                        },
                    ]
                }
                Reply::Calls(calls) => {
                    for (id, name) in calls {
                        message.content.push(Content::ToolCall(ToolCall {
                            id: id.into(),
                            name: name.into(),
                            arguments: Map::new(),
                            arguments_error: None,
                        }));
                    }
                    message.stop_reason = StopReason::ToolUse;
                    vec![
                        start,
                        AssistantMessageEvent::Done {
                            reason: DoneReason::ToolUse,
                            message,
                        },
                    ]
                }
            };
            Box::pin(futures_util::stream::iter(events))
        }
    }

    /// A tool that waits on a shared barrier, so parallel calls must overlap.
    struct BarrierTool {
        name: &'static str,
        barrier: Arc<tokio::sync::Barrier>,
        mode: Option<ToolExecutionMode>,
    }

    impl AgentTool for BarrierTool {
        fn name(&self) -> &str {
            self.name
        }
        fn description(&self) -> &str {
            "waits for its sibling"
        }
        fn parameters(&self) -> Value {
            serde_json::json!({"type": "object"})
        }
        fn execution_mode(&self) -> Option<ToolExecutionMode> {
            self.mode
        }
        fn execute(&self, _id: String, _args: Map<String, Value>) -> BoxFuture<AgentToolResult> {
            let barrier = self.barrier.clone();
            let name = self.name;
            Box::pin(async move {
                match tokio::time::timeout(Duration::from_millis(200), barrier.wait()).await {
                    Ok(_) => AgentToolResult::text(format!("{name} met its sibling")),
                    Err(_) => AgentToolResult::error(format!("{name} ran alone")),
                }
            })
        }
    }

    /// A tool that just answers.
    struct EchoTool;

    impl AgentTool for EchoTool {
        fn name(&self) -> &str {
            "echo"
        }
        fn description(&self) -> &str {
            "echoes"
        }
        fn parameters(&self) -> Value {
            serde_json::json!({"type": "object"})
        }
        fn execute(&self, id: String, _args: Map<String, Value>) -> BoxFuture<AgentToolResult> {
            Box::pin(async move { AgentToolResult::text(format!("echo for {id}")) })
        }
    }

    fn config(api: Arc<FakeApi>, tools: Vec<Arc<dyn AgentTool>>) -> AgentLoopConfig {
        let mut config = AgentLoopConfig::new(
            api,
            Model {
                id: "m".into(),
                name: "m".into(),
                api: "fake".into(),
                provider: "fake".into(),
                base_url: String::new(),
                context_window: None,
                max_tokens: None,
            },
            StreamOptions::default(),
        );
        config.tools = tools;
        config
    }

    fn prompt() -> Vec<Message> {
        vec![Message::User(UserMessage::text("hi"))]
    }

    fn kind(event: &AgentEvent) -> String {
        let name = serde_json::to_value(event).unwrap()["type"]
            .as_str()
            .unwrap()
            .to_string();
        match event {
            AgentEvent::MessageStart { message } | AgentEvent::MessageEnd { message } => {
                let role = match message {
                    Message::User(_) => "user",
                    Message::Assistant(_) => "assistant",
                    Message::ToolResult(_) => "tool",
                };
                format!("{name}:{role}")
            }
            _ => name,
        }
    }

    async fn run_all(config: AgentLoopConfig, context: AgentContext) -> Vec<AgentEvent> {
        agent_loop(prompt(), context, config).collect().await
    }

    fn tool_results(events: &[AgentEvent]) -> Vec<AgentToolResult> {
        events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::ToolExecutionEnd { result, .. } => Some(result.clone()),
                _ => None,
            })
            .collect()
    }

    fn last_turn(events: &[AgentEvent]) -> AssistantMessage {
        events
            .iter()
            .rev()
            .find_map(|e| match e {
                AgentEvent::TurnEnd { message, .. } => Some(message.clone()),
                _ => None,
            })
            .unwrap()
    }

    #[tokio::test]
    async fn one_turn_without_tools() {
        let api = FakeApi::new(vec![Reply::Text("ok")]);
        let context = AgentContext {
            system_prompt: Some("be brief".into()),
            messages: vec![],
        };
        let events = run_all(config(api.clone(), vec![]), context).await;
        let kinds: Vec<_> = events.iter().map(kind).collect();
        assert_eq!(
            kinds,
            [
                "agent_start",
                "turn_start",
                "message_start:user",
                "message_end:user",
                "message_start:assistant",
                "message_end:assistant",
                "turn_end",
                "agent_end",
            ]
        );
        let seen = api.seen.lock().unwrap();
        assert_eq!(seen[0].system_prompt.as_deref(), Some("be brief"));
        assert!(seen[0].tools.is_empty());
    }

    #[tokio::test]
    async fn tool_round_trip() {
        let api = FakeApi::new(vec![
            Reply::Calls(vec![("c1", "echo")]),
            Reply::Text("done"),
        ]);
        let events = run_all(
            config(api.clone(), vec![Arc::new(EchoTool)]),
            AgentContext::default(),
        )
        .await;
        let kinds: Vec<_> = events.iter().map(kind).collect();
        assert_eq!(
            kinds,
            [
                "agent_start",
                "turn_start",
                "message_start:user",
                "message_end:user",
                "message_start:assistant",
                "message_end:assistant",
                "tool_execution_start",
                "tool_execution_end",
                "message_start:tool",
                "message_end:tool",
                "turn_end",
                "turn_start",
                "message_start:assistant",
                "message_end:assistant",
                "turn_end",
                "agent_end",
            ]
        );
        assert_eq!(
            tool_results(&events)[0],
            AgentToolResult::text("echo for c1")
        );
        let seen = api.seen.lock().unwrap();
        assert_eq!(seen[0].tools[0].name, "echo");
        // The second call sees prompt, assistant tool call, tool result.
        assert_eq!(seen[1].messages.len(), 3);
        assert!(matches!(seen[1].messages[2], Message::ToolResult(_)));
        assert_eq!(last_turn(&events).text(), "done");
    }

    #[tokio::test]
    async fn parallel_calls_overlap() {
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let tools: Vec<Arc<dyn AgentTool>> = vec![
            Arc::new(BarrierTool {
                name: "a",
                barrier: barrier.clone(),
                mode: None,
            }),
            Arc::new(BarrierTool {
                name: "b",
                barrier,
                mode: None,
            }),
        ];
        let api = FakeApi::new(vec![
            Reply::Calls(vec![("1", "a"), ("2", "b")]),
            Reply::Text("done"),
        ]);
        let events = run_all(config(api, tools), AgentContext::default()).await;
        let results = tool_results(&events);
        assert!(results.iter().all(|r| !r.is_error), "{results:?}");
    }

    #[tokio::test]
    async fn sequential_mode_runs_one_at_a_time() {
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let tools: Vec<Arc<dyn AgentTool>> = vec![
            Arc::new(BarrierTool {
                name: "a",
                barrier: barrier.clone(),
                mode: Some(ToolExecutionMode::Sequential),
            }),
            Arc::new(BarrierTool {
                name: "b",
                barrier,
                mode: None,
            }),
        ];
        let api = FakeApi::new(vec![
            Reply::Calls(vec![("1", "a"), ("2", "b")]),
            Reply::Text("done"),
        ]);
        let events = run_all(config(api, tools), AgentContext::default()).await;
        let results = tool_results(&events);
        // `a` ran first with nothing alongside it. (`b` then gets through
        // because tokio's Barrier keeps the timed-out arrival.)
        assert_eq!(results[0], AgentToolResult::error("a ran alone"));
    }

    #[tokio::test]
    async fn unknown_tool_is_reported_to_the_model() {
        let api = FakeApi::new(vec![
            Reply::Calls(vec![("c1", "missing")]),
            Reply::Text("done"),
        ]);
        let events = run_all(
            config(api, vec![Arc::new(EchoTool)]),
            AgentContext::default(),
        )
        .await;
        let result = &tool_results(&events)[0];
        assert!(result.is_error);
        let Content::Text { text } = &result.content[0] else {
            panic!("not text");
        };
        assert!(text.contains("unknown tool `missing`"), "{text}");
        assert_eq!(last_turn(&events).text(), "done");
    }

    #[tokio::test]
    async fn max_turns_stops_a_tool_loop() {
        let api = FakeApi::new(vec![Reply::Calls(vec![("c", "echo")])]);
        let mut config = config(api.clone(), vec![Arc::new(EchoTool)]);
        config.max_turns = 3;
        let events = run_all(config, AgentContext::default()).await;
        assert_eq!(api.seen.lock().unwrap().len(), 3);
        let last = last_turn(&events);
        assert_eq!(last.stop_reason, StopReason::Error);
        assert!(
            last.error_message
                .as_deref()
                .unwrap()
                .contains("stopped after 3 turns")
        );
        assert!(matches!(events.last(), Some(AgentEvent::AgentEnd { .. })));
    }

    #[tokio::test]
    async fn model_error_still_ends_the_turn() {
        let api = FakeApi::new(vec![Reply::Fail]);
        let events = run_all(config(api, vec![]), AgentContext::default()).await;
        let kinds: Vec<_> = events.iter().map(kind).collect();
        assert!(kinds.ends_with(&[
            "message_start:assistant".into(),
            "message_end:assistant".into(),
            "turn_end".into(),
            "agent_end".into(),
        ]));
        let last = last_turn(&events);
        assert_eq!(last.stop_reason, StopReason::Error);
        assert_eq!(last.error_message.as_deref(), Some("boom"));
    }
}
