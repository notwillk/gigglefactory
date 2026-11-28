//! giggle-ux-openai: the default UX adapter (layer 4 in docs/design), an
//! OpenAI-compatible Chat Completions server for one giggleagent.
//!
//! Chat Completions is stateless, so every request is its own short-lived
//! run: the request's messages become the agent context, the last `user`
//! message is the prompt, and the agent's [`giggle_core::AgentEvent`]s are
//! turned into a `chat.completion` or a stream of `chat.completion.chunk`s.

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use futures_util::StreamExt;
use giggle_core::{AgentContext, AgentEvent, AgentLoopConfig, agent_loop};
use giggle_inference::{
    AssistantMessage, Content, Message, StopReason, Usage, UserMessage, now_millis,
};
use serde_json::{Value, json};
use std::{convert::Infallible, sync::Arc, time::Instant};

/// How a client's own `system`/`developer` messages combine with the agent's
/// instructions. Only `Append` exists so far (the manifest also names
/// `replace` and `ignore`; the compiler rejects them until they're built).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClientSystemPrompt {
    /// The agent's instructions, a blank line, then the client's system text.
    Append,
}

/// Everything the server needs to run one giggleagent.
#[derive(Clone)]
pub struct AgentDefinition {
    /// Listed by `/v1/models` and echoed as `model` in responses.
    pub name: String,
    /// The agent's system prompt, baked in at build time.
    pub instructions: String,
    pub client_system_prompt: ClientSystemPrompt,
    pub config: AgentLoopConfig,
}

pub fn router(agent: AgentDefinition) -> Router {
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/v1/models", get(models))
        .route("/v1/chat/completions", post(chat_completions))
        .with_state(Arc::new(agent))
}

pub async fn serve(
    agent: AgentDefinition,
    listener: tokio::net::TcpListener,
) -> std::io::Result<()> {
    axum::serve(listener, router(agent)).await
}

async fn models(State(agent): State<Arc<AgentDefinition>>) -> Json<Value> {
    Json(json!({
        "object": "list",
        "data": [{ "id": agent.name, "object": "model", "created": 0, "owned_by": "gigglefactory" }]
    }))
}

async fn chat_completions(State(agent): State<Arc<AgentDefinition>>, body: Bytes) -> Response {
    let started = Instant::now();
    let request: Value = match serde_json::from_slice(&body) {
        Ok(value) => value,
        Err(err) => {
            return error(
                StatusCode::BAD_REQUEST,
                "invalid_request_error",
                &format!("invalid JSON: {err}"),
            );
        }
    };
    let (prompts, context) = match to_agent_input(&agent, &request) {
        Ok(input) => input,
        Err(message) => return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message),
    };
    let events = agent_loop(prompts, context, agent.config.clone());
    let id = format!("chatcmpl-{}", now_millis());
    let created = now_millis() / 1000;

    if request["stream"].as_bool().unwrap_or(false) {
        eprintln!("{}: POST /v1/chat/completions (stream)", agent.name);
        let name = agent.name.clone();
        let frames = events
            .filter_map(move |event| {
                let frame = stream_frame(&name, &id, created, event);
                async move { frame }
            })
            .map(Ok::<_, Infallible>);
        return Response::builder()
            .header(header::CONTENT_TYPE, "text/event-stream")
            .header(header::CACHE_CONTROL, "no-cache")
            .body(Body::from_stream(frames))
            .expect("valid response");
    }

    let reply = final_reply(events).await;
    let response = match reply {
        Some(reply) if !failed(&reply) => Json(json!({
            "id": id,
            "object": "chat.completion",
            "created": created,
            "model": agent.name,
            "choices": [{
                "index": 0,
                "message": { "role": "assistant", "content": reply.text() },
                "finish_reason": finish_reason(reply.stop_reason),
            }],
            "usage": usage(&reply.usage),
        }))
        .into_response(),
        Some(reply) => error(
            StatusCode::BAD_GATEWAY,
            "upstream_error",
            reply
                .error_message
                .as_deref()
                .unwrap_or("the model call failed"),
        ),
        None => error(
            StatusCode::BAD_GATEWAY,
            "upstream_error",
            "the agent ended without a reply",
        ),
    };
    eprintln!(
        "{}: POST /v1/chat/completions -> {} ({} ms)",
        agent.name,
        response.status().as_u16(),
        started.elapsed().as_millis()
    );
    response
}

/// Split an OpenAI request into prompt messages and agent context.
fn to_agent_input(
    agent: &AgentDefinition,
    request: &Value,
) -> Result<(Vec<Message>, AgentContext), String> {
    let messages = request["messages"]
        .as_array()
        .filter(|m| !m.is_empty())
        .ok_or("`messages` must be a non-empty array")?;
    let mut client_system = Vec::new();
    let mut history = Vec::new();
    for message in messages {
        let text = text_of(&message["content"]);
        match message["role"].as_str().unwrap_or_default() {
            "system" | "developer" => client_system.push(text),
            "user" => history.push(Message::User(UserMessage {
                content: vec![Content::Text { text }],
                timestamp: now_millis(),
            })),
            "assistant" => {
                let mut reply = AssistantMessage::empty(&agent.config.model);
                reply.content.push(Content::Text { text });
                history.push(Message::Assistant(reply));
            }
            role => return Err(format!("unsupported message role `{role}`")),
        }
    }
    let prompt = match history.pop() {
        Some(prompt @ Message::User(_)) => prompt,
        _ => return Err("the last non-system message must have role `user`".into()),
    };
    let system_prompt = match agent.client_system_prompt {
        ClientSystemPrompt::Append if client_system.is_empty() => agent.instructions.clone(),
        ClientSystemPrompt::Append => format!(
            "{}\n\n{}",
            agent.instructions.trim_end(),
            client_system.join("\n\n")
        ),
    };
    Ok((
        vec![prompt],
        AgentContext {
            system_prompt: Some(system_prompt),
            messages: history,
        },
    ))
}

/// OpenAI content: a string, or an array of parts with `text` fields.
fn text_of(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

async fn final_reply(mut events: giggle_core::AgentEventStream) -> Option<AssistantMessage> {
    while let Some(event) = events.next().await {
        if let AgentEvent::TurnEnd { message } = event {
            return Some(message);
        }
    }
    None
}

/// One agent event as an SSE frame, if it maps to one.
fn stream_frame(model: &str, id: &str, created: u64, event: AgentEvent) -> Option<String> {
    let chunk = |delta: Value, finish: Value, usage: Option<Value>| {
        let mut chunk = json!({
            "id": id,
            "object": "chat.completion.chunk",
            "created": created,
            "model": model,
            "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }],
        });
        if let Some(usage) = usage {
            chunk["usage"] = usage;
        }
        format!("data: {chunk}\n\n")
    };
    match event {
        AgentEvent::MessageStart {
            message: Message::Assistant(_),
        } => Some(chunk(
            json!({ "role": "assistant", "content": "" }),
            Value::Null,
            None,
        )),
        AgentEvent::MessageUpdate {
            assistant_message_event:
                giggle_inference::AssistantMessageEvent::TextDelta { delta, .. },
            ..
        } => Some(chunk(json!({ "content": delta }), Value::Null, None)),
        AgentEvent::TurnEnd { message } if failed(&message) => {
            let body = error_body(
                "upstream_error",
                message
                    .error_message
                    .as_deref()
                    .unwrap_or("the model call failed"),
            );
            Some(format!("data: {body}\n\n"))
        }
        AgentEvent::TurnEnd { message } => Some(chunk(
            json!({}),
            json!(finish_reason(message.stop_reason)),
            Some(usage(&message.usage)),
        )),
        AgentEvent::AgentEnd { .. } => Some("data: [DONE]\n\n".into()),
        _ => None,
    }
}

fn failed(message: &AssistantMessage) -> bool {
    matches!(message.stop_reason, StopReason::Error | StopReason::Aborted)
}

fn finish_reason(reason: StopReason) -> &'static str {
    match reason {
        StopReason::Length => "length",
        StopReason::ToolUse => "tool_calls",
        _ => "stop",
    }
}

fn usage(usage: &Usage) -> Value {
    json!({
        "prompt_tokens": usage.input,
        "completion_tokens": usage.output,
        "total_tokens": usage.total_tokens,
    })
}

fn error_body(kind: &str, message: &str) -> Value {
    json!({ "error": { "message": message, "type": kind, "param": null, "code": kind } })
}

fn error(status: StatusCode, kind: &str, message: &str) -> Response {
    (status, Json(error_body(kind, message))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use giggle_inference::{Model, StreamOptions};

    fn agent() -> AgentDefinition {
        AgentDefinition {
            name: "a".into(),
            instructions: "Be brief.\n".into(),
            client_system_prompt: ClientSystemPrompt::Append,
            config: AgentLoopConfig {
                api: Arc::new(giggle_inference::openai_completions::OpenAiCompletions::new()),
                model: Model {
                    id: "m".into(),
                    name: "m".into(),
                    api: "openai-completions".into(),
                    provider: "p".into(),
                    base_url: String::new(),
                    context_window: None,
                    max_tokens: None,
                },
                options: StreamOptions::default(),
            },
        }
    }

    #[test]
    fn instructions_alone_are_sent_unmodified() {
        let request = json!({"messages": [{"role": "user", "content": "hi"}]});
        let (prompts, context) = to_agent_input(&agent(), &request).unwrap();
        assert_eq!(context.system_prompt.as_deref(), Some("Be brief.\n"));
        assert_eq!(prompts.len(), 1);
        assert!(context.messages.is_empty());
    }

    #[test]
    fn client_system_messages_are_appended() {
        let request = json!({"messages": [
            {"role": "system", "content": "Use French."},
            {"role": "developer", "content": [{"type": "text", "text": "No emoji."}]},
            {"role": "user", "content": "a"},
            {"role": "assistant", "content": "b"},
            {"role": "user", "content": "c"},
        ]});
        let (prompts, context) = to_agent_input(&agent(), &request).unwrap();
        assert_eq!(
            context.system_prompt.as_deref(),
            Some("Be brief.\n\nUse French.\n\nNo emoji.")
        );
        assert_eq!(context.messages.len(), 2);
        let Message::User(prompt) = &prompts[0] else {
            panic!("prompt is not a user message");
        };
        assert_eq!(prompt.content, vec![Content::Text { text: "c".into() }]);
    }

    #[test]
    fn last_message_must_be_user() {
        let request = json!({"messages": [{"role": "user", "content": "a"}, {"role": "assistant", "content": "b"}]});
        assert!(to_agent_input(&agent(), &request).is_err());
    }
}
