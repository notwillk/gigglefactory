//! mock-inference: a deterministic fake OpenAI-spec inference server for
//! hermetic tests.
//!
//! - Accepts only the Bearer tokens passed in `--keys` (comma-separated).
//! - `GET /v1/models` lists one model, `mock-echo`.
//! - `POST /v1/chat/completions` replies `echo: <last user message>`, as a
//!   JSON completion or, with `"stream": true`, as SSE chunks ending in
//!   `data: [DONE]`. With `stream_options.include_usage`, a usage chunk comes
//!   just before `[DONE]`.
//! - Records every authorized chat completion request body;
//!   `GET /_mock/requests` returns them as a JSON array, oldest first.

use axum::{
    Json, Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use clap::Parser;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    convert::Infallible,
    sync::{Arc, Mutex},
};

const MODEL: &str = "mock-echo";

#[derive(Parser)]
#[command(
    name = "mock-inference",
    about = "Fake OpenAI-spec inference server for tests"
)]
struct Args {
    /// Address to listen on. Use port 0 to pick a free port.
    #[arg(long, default_value = "127.0.0.1:9090")]
    listen: String,
    /// Comma-separated API keys that are accepted as Bearer tokens.
    #[arg(long, value_delimiter = ',', required = true)]
    keys: Vec<String>,
}

type Keys = Arc<HashSet<String>>;

/// Request bodies received by `/v1/chat/completions`, oldest first.
type Recorded = Arc<Mutex<Vec<Value>>>;

#[tokio::main]
async fn main() {
    let args = Args::parse();
    let keys: Keys = Arc::new(
        args.keys
            .into_iter()
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty())
            .collect(),
    );
    if keys.is_empty() {
        eprintln!("mock-inference: --keys must list at least one key");
        std::process::exit(2);
    }

    let listener = tokio::net::TcpListener::bind(&args.listen)
        .await
        .unwrap_or_else(|err| {
            eprintln!("mock-inference: cannot listen on {}: {err}", args.listen);
            std::process::exit(1);
        });
    let addr = listener.local_addr().expect("listener has an address");
    eprintln!("mock-inference: listening on http://{addr}");

    let app = Router::new()
        .route("/v1/models", get(models))
        .route("/v1/chat/completions", post(chat_completions))
        .route("/_mock/requests", get(recorded_requests))
        .with_state(Recorded::default())
        .layer(middleware::from_fn_with_state(keys, require_key));
    axum::serve(listener, app).await.expect("server error");
}

async fn require_key(State(keys): State<Keys>, req: Request, next: Next) -> Response {
    match bearer(req.headers()) {
        Some(token) if keys.contains(token) => next.run(req).await,
        Some(_) => unauthorized("Incorrect API key provided."),
        None => unauthorized("Missing bearer token."),
    }
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

fn unauthorized(message: &str) -> Response {
    let body = json!({
        "error": {
            "message": message,
            "type": "invalid_request_error",
            "param": null,
            "code": "invalid_api_key"
        }
    });
    (StatusCode::UNAUTHORIZED, Json(body)).into_response()
}

async fn models() -> Json<Value> {
    Json(json!({
        "object": "list",
        "data": [{ "id": MODEL, "object": "model", "created": 0, "owned_by": "mock-inference" }]
    }))
}

async fn recorded_requests(State(recorded): State<Recorded>) -> Json<Value> {
    Json(Value::Array(recorded.lock().expect("lock").clone()))
}

async fn chat_completions(
    State(recorded): State<Recorded>,
    Json(request): Json<Value>,
) -> Response {
    recorded.lock().expect("lock").push(request.clone());
    let model = request["model"].as_str().unwrap_or(MODEL).to_string();
    let messages = request["messages"].as_array().cloned().unwrap_or_default();
    let last_user = messages
        .iter()
        .rev()
        .find(|m| m["role"] == "user")
        .map(|m| text_of(&m["content"]))
        .unwrap_or_default();
    let reply = format!("echo: {last_user}");
    let prompt_tokens: usize = messages
        .iter()
        .map(|m| text_of(&m["content"]).split_whitespace().count())
        .sum();
    let completion_tokens = reply.split_whitespace().count();

    if request["stream"].as_bool().unwrap_or(false) {
        let usage = request["stream_options"]["include_usage"]
            .as_bool()
            .unwrap_or(false)
            .then(|| usage(prompt_tokens, completion_tokens));
        return stream(&model, &reply, usage);
    }
    Json(json!({
        "id": "chatcmpl-mock",
        "object": "chat.completion",
        "created": 0,
        "model": model,
        "choices": [{
            "index": 0,
            "message": { "role": "assistant", "content": reply },
            "finish_reason": "stop"
        }],
        "usage": usage(prompt_tokens, completion_tokens)
    }))
    .into_response()
}

/// Content is either a string or an array of parts with `text` fields.
fn text_of(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

fn usage(prompt_tokens: usize, completion_tokens: usize) -> Value {
    json!({
        "prompt_tokens": prompt_tokens,
        "completion_tokens": completion_tokens,
        "total_tokens": prompt_tokens + completion_tokens
    })
}

fn stream(model: &str, reply: &str, usage: Option<Value>) -> Response {
    let chunk = |delta: Value, finish: Value| {
        let event = json!({
            "id": "chatcmpl-mock",
            "object": "chat.completion.chunk",
            "created": 0,
            "model": model,
            "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }]
        });
        format!("data: {event}\n\n")
    };

    let mut events = vec![chunk(
        json!({ "role": "assistant", "content": "" }),
        Value::Null,
    )];
    for (i, word) in reply.split(' ').enumerate() {
        let piece = if i == 0 {
            word.to_string()
        } else {
            format!(" {word}")
        };
        events.push(chunk(json!({ "content": piece }), Value::Null));
    }
    events.push(chunk(json!({}), json!("stop")));
    if let Some(usage) = usage {
        let event = json!({
            "id": "chatcmpl-mock",
            "object": "chat.completion.chunk",
            "created": 0,
            "model": model,
            "choices": [],
            "usage": usage
        });
        events.push(format!("data: {event}\n\n"));
    }
    events.push("data: [DONE]\n\n".to_string());

    let body = futures_util::stream::iter(events.into_iter().map(Ok::<_, Infallible>));
    Response::builder()
        .header(header::CONTENT_TYPE, "text/event-stream")
        .header(header::CACHE_CONTROL, "no-cache")
        .body(Body::from_stream(body))
        .expect("valid response")
}
