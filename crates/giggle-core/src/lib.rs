//! giggle-core: the agent core (layer 2 in docs/design), modeled on
//! pi-agent-core's `agentLoop` and its `AgentEvent` stream.
//!
//! Scope so far: one turn, no tools. A run takes the prompt messages plus the
//! context (system prompt and earlier messages), asks the model for one
//! assistant message, and streams every step as an [`AgentEvent`]. Tool
//! execution (`tool_execution_*` events, further turns) comes with the first
//! tool-using agent.

use futures_util::{Stream, StreamExt};
use giggle_inference::{
    AssistantMessage, AssistantMessageEvent, Context, InferenceApi, Message, Model, StopReason,
    StreamOptions, channel_stream,
};
use serde::Serialize;
use std::pin::Pin;
use std::sync::Arc;
use tokio::sync::mpsc::Sender;

/// What the agent works on. pi-agent-core: `AgentContext`.
#[derive(Clone, Debug, Default)]
pub struct AgentContext {
    pub system_prompt: Option<String>,
    pub messages: Vec<Message>,
}

/// How the agent calls the model. pi-agent-core: the model and `streamFn`.
#[derive(Clone)]
pub struct AgentLoopConfig {
    pub api: Arc<dyn InferenceApi>,
    pub model: Model,
    pub options: StreamOptions,
}

/// pi-agent-core's `AgentEvent` (without `tool_execution_*` for now).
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
    TurnEnd {
        message: AssistantMessage,
    },
    /// Every message the run added (prompts and replies), in order.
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

    let llm_context = Context {
        system_prompt: context.system_prompt.clone(),
        messages: context.messages.clone(),
    };
    let mut events = config
        .api
        .stream(&config.model, &llm_context, &config.options);
    let mut started = false;
    let mut reply = None;
    while let Some(event) = events.next().await {
        match event {
            AssistantMessageEvent::Start { partial } => {
                started = true;
                send(AgentEvent::MessageStart {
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
                send(AgentEvent::MessageUpdate {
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
        send(AgentEvent::MessageStart {
            message: Message::Assistant(reply.clone()),
        })
        .await
        .ok()?;
    }
    send(AgentEvent::MessageEnd {
        message: Message::Assistant(reply.clone()),
    })
    .await
    .ok()?;
    send(AgentEvent::TurnEnd {
        message: reply.clone(),
    })
    .await
    .ok()?;
    added.push(Message::Assistant(reply));
    send(AgentEvent::AgentEnd { messages: added }).await.ok()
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
    use giggle_inference::{
        AssistantMessageEventStream, Content, DoneReason, ErrorReason, UserMessage,
    };
    use std::sync::Mutex;

    /// A scripted InferenceApi that records the context it was given.
    struct FakeApi {
        fail: bool,
        seen: Mutex<Option<Context>>,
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
            *self.seen.lock().unwrap() = Some(context.clone());
            let mut message = AssistantMessage::empty(model);
            let events = if self.fail {
                message.stop_reason = StopReason::Error;
                message.error_message = Some("boom".into());
                vec![AssistantMessageEvent::Error {
                    reason: ErrorReason::Error,
                    error: message,
                }]
            } else {
                let start = AssistantMessageEvent::Start {
                    partial: message.clone(),
                };
                message.content.push(Content::Text { text: "ok".into() });
                vec![
                    start,
                    AssistantMessageEvent::TextDelta {
                        content_index: 0,
                        delta: "ok".into(),
                        partial: message.clone(),
                    },
                    AssistantMessageEvent::Done {
                        reason: DoneReason::Stop,
                        message,
                    },
                ]
            };
            Box::pin(futures_util::stream::iter(events))
        }
    }

    fn config(api: Arc<FakeApi>) -> AgentLoopConfig {
        AgentLoopConfig {
            api,
            model: Model {
                id: "m".into(),
                name: "m".into(),
                api: "fake".into(),
                provider: "fake".into(),
                base_url: String::new(),
                context_window: None,
                max_tokens: None,
            },
            options: StreamOptions::default(),
        }
    }

    fn kind(event: &AgentEvent) -> String {
        match event {
            AgentEvent::MessageStart { message } | AgentEvent::MessageEnd { message } => {
                let role = match message {
                    Message::User(_) => "user",
                    Message::Assistant(_) => "assistant",
                    Message::ToolResult(_) => "tool",
                };
                let name = if matches!(event, AgentEvent::MessageStart { .. }) {
                    "message_start"
                } else {
                    "message_end"
                };
                format!("{name}:{role}")
            }
            other => serde_json::to_value(other).unwrap()["type"]
                .as_str()
                .unwrap()
                .to_string(),
        }
    }

    #[tokio::test]
    async fn one_turn_event_order_and_system_prompt() {
        let api = Arc::new(FakeApi {
            fail: false,
            seen: Mutex::new(None),
        });
        let context = AgentContext {
            system_prompt: Some("be brief".into()),
            messages: vec![],
        };
        let prompt = Message::User(UserMessage::text("hi"));
        let events: Vec<_> = agent_loop(vec![prompt], context, config(api.clone()))
            .collect()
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
                "message_update",
                "message_end:assistant",
                "turn_end",
                "agent_end",
            ]
        );
        let seen = api.seen.lock().unwrap().clone().unwrap();
        assert_eq!(seen.system_prompt.as_deref(), Some("be brief"));
        assert_eq!(seen.messages.len(), 1);
        let AgentEvent::AgentEnd { messages } = events.last().unwrap() else {
            panic!("last event is not agent_end");
        };
        assert_eq!(messages.len(), 2);
    }

    #[tokio::test]
    async fn model_error_still_ends_the_turn() {
        let api = Arc::new(FakeApi {
            fail: true,
            seen: Mutex::new(None),
        });
        let prompt = Message::User(UserMessage::text("hi"));
        let events: Vec<_> = agent_loop(vec![prompt], AgentContext::default(), config(api))
            .collect()
            .await;
        let kinds: Vec<_> = events.iter().map(kind).collect();
        assert!(kinds.ends_with(&[
            "message_start:assistant".into(),
            "message_end:assistant".into(),
            "turn_end".into(),
            "agent_end".into(),
        ]));
        let AgentEvent::TurnEnd { message } = &events[events.len() - 2] else {
            panic!("expected turn_end");
        };
        assert_eq!(message.stop_reason, StopReason::Error);
        assert_eq!(message.error_message.as_deref(), Some("boom"));
    }
}
