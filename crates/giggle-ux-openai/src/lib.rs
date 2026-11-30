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
use giggle_core::{AgentContext, AgentEvent};
pub use giggle_harness::{AgentDefinition, ClientSystemPrompt};
use giggle_inference::{
    AssistantMessage, Content, Message, StopReason, Usage, UserMessage, now_millis,
};
use serde_json::{Value, json};
use std::{convert::Infallible, sync::Arc, time::Instant};

pub fn router(agent: AgentDefinition) -> Router {
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/v1/models", get(models))
        .route("/v1/chat/completions", post(chat_completions))
        .with_state(Arc::new(agent))
}

/// This adapter's subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum Commands {
    /// Serve the OpenAI-compatible Chat Completions API.
    Serve(ServeArgs),
}

#[derive(Debug, Default, clap::Args)]
pub struct ServeArgs {
    /// Address to listen on [default: $GIGGLEAGENT_LISTEN, else 127.0.0.1:8080].
    #[arg(long)]
    pub listen: Option<String>,
}

/// What runs when the giggleagent is started without a subcommand.
pub fn default_command() -> Commands {
    Commands::Serve(ServeArgs::default())
}

/// Run one of this adapter's subcommands; returns the process exit code.
pub async fn dispatch(command: Commands, agent: AgentDefinition) -> i32 {
    match command {
        Commands::Serve(args) => serve(args, agent).await,
    }
}

async fn serve(args: ServeArgs, agent: AgentDefinition) -> i32 {
    let listen = args
        .listen
        .or_else(|| std::env::var("GIGGLEAGENT_LISTEN").ok())
        .unwrap_or_else(|| "127.0.0.1:8080".into());
    let listener = match tokio::net::TcpListener::bind(&listen).await {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("{}: cannot listen on {listen}: {err}", agent.name);
            return 1;
        }
    };
    let addr = listener.local_addr().expect("listener has an address");
    eprintln!(
        "{}: listening on http://{addr} -> {} (model {}, max turns {})",
        agent.name, agent.config.model.base_url, agent.config.model.id, agent.config.max_turns
    );
    let name = agent.name.clone();
    match axum::serve(listener, router(agent)).await {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("{name}: server error: {err}");
            1
        }
    }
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
    let events = agent.run(prompts, context);
    let id = format!("chatcmpl-{}", now_millis());
    let created = now_millis() / 1000;

    if request["stream"].as_bool().unwrap_or(false) {
        eprintln!("{}: POST /v1/chat/completions (stream)", agent.name);
        let mut state = StreamState {
            model: agent.name.clone(),
            id,
            created,
            role_sent: false,
            usage: Usage::default(),
            last: None,
        };
        let frames = events
            .filter_map(move |event| {
                let frame = state.frame(event);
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
        Some((reply, total)) if !failed(&reply) => Json(json!({
            "id": id,
            "object": "chat.completion",
            "created": created,
            "model": agent.name,
            "choices": [{
                "index": 0,
                "message": { "role": "assistant", "content": reply.text() },
                "finish_reason": finish_reason(reply.stop_reason),
            }],
            "usage": usage(&total),
        }))
        .into_response(),
        Some((reply, _)) => error(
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
    let system_prompt = agent.system_prompt_for(&client_system);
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

/// Run to the end: the last turn's message (the reply) and usage summed over
/// every turn. Tool calls in between stay on the server.
async fn final_reply(
    mut events: giggle_core::AgentEventStream,
) -> Option<(AssistantMessage, Usage)> {
    let mut reply = None;
    let mut total = Usage::default();
    while let Some(event) = events.next().await {
        if let AgentEvent::TurnEnd { message, .. } = event {
            add_usage(&mut total, &message.usage);
            reply = Some(message);
        }
    }
    reply.map(|reply| (reply, total))
}

fn add_usage(total: &mut Usage, usage: &Usage) {
    total.input += usage.input;
    total.output += usage.output;
    total.cache_read += usage.cache_read;
    total.cache_write += usage.cache_write;
    total.total_tokens += usage.total_tokens;
}

/// Maps a run's events (possibly several turns) to SSE frames: one role
/// chunk, the text of every turn, then a finish chunk with summed usage (or
/// an error) and `[DONE]` when the run ends.
struct StreamState {
    model: String,
    id: String,
    created: u64,
    role_sent: bool,
    usage: Usage,
    last: Option<AssistantMessage>,
}

impl StreamState {
    fn chunk(&self, delta: Value, finish: Value, usage: Option<Value>) -> String {
        let mut chunk = json!({
            "id": self.id,
            "object": "chat.completion.chunk",
            "created": self.created,
            "model": self.model,
            "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }],
        });
        if let Some(usage) = usage {
            chunk["usage"] = usage;
        }
        format!("data: {chunk}\n\n")
    }

    fn frame(&mut self, event: AgentEvent) -> Option<String> {
        match event {
            AgentEvent::MessageStart {
                message: Message::Assistant(_),
            } if !self.role_sent => {
                self.role_sent = true;
                Some(self.chunk(
                    json!({ "role": "assistant", "content": "" }),
                    Value::Null,
                    None,
                ))
            }
            AgentEvent::MessageUpdate {
                assistant_message_event:
                    giggle_inference::AssistantMessageEvent::TextDelta { delta, .. },
                ..
            } => Some(self.chunk(json!({ "content": delta }), Value::Null, None)),
            AgentEvent::TurnEnd { message, .. } => {
                add_usage(&mut self.usage, &message.usage);
                self.last = Some(message);
                None
            }
            AgentEvent::AgentEnd { .. } => {
                let end = match &self.last {
                    Some(last) if failed(last) => {
                        let body = error_body(
                            "upstream_error",
                            last.error_message
                                .as_deref()
                                .unwrap_or("the model call failed"),
                        );
                        format!("data: {body}\n\n")
                    }
                    last => self.chunk(
                        json!({}),
                        json!(finish_reason(
                            last.as_ref().map_or(StopReason::Stop, |m| m.stop_reason)
                        )),
                        Some(usage(&self.usage)),
                    ),
                };
                Some(format!("{end}data: [DONE]\n\n"))
            }
            _ => None,
        }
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
    use giggle_core::AgentLoopConfig;
    use giggle_inference::{Model, StreamOptions};

    fn agent() -> AgentDefinition {
        AgentDefinition {
            name: "a".into(),
            system_prompt: "Be brief.\n".into(),
            client_system_prompt: ClientSystemPrompt::Append,
            config: AgentLoopConfig::new(
                Arc::new(giggle_inference::openai_completions::OpenAiCompletions::new()),
                Model {
                    id: "m".into(),
                    name: "m".into(),
                    api: "openai-completions".into(),
                    provider: "p".into(),
                    base_url: String::new(),
                    context_window: None,
                    max_tokens: None,
                },
                StreamOptions::default(),
            ),
            plugins: giggle_harness::PluginChain::default(),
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
