//! The OpenAI Chat Completions wire protocol (pi-ai's `openai-completions`),
//! for OpenAI itself and any OpenAI-compatible server. Text only so far.

use crate::event::{AssistantMessageEvent, DoneReason, ErrorReason, channel_stream};
use crate::types::{AssistantMessage, Content, Context, Message, Model, StopReason, StreamOptions};
use crate::{AssistantMessageEventStream, InferenceApi};
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::sync::mpsc::Sender;

/// The `api` identifier, matching pi-ai.
pub const API: &str = "openai-completions";

#[derive(Clone, Default)]
pub struct OpenAiCompletions {
    client: reqwest::Client,
}

impl OpenAiCompletions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_client(client: reqwest::Client) -> Self {
        Self { client }
    }
}

impl InferenceApi for OpenAiCompletions {
    fn api(&self) -> &str {
        API
    }

    fn stream(
        &self,
        model: &Model,
        context: &Context,
        options: &StreamOptions,
    ) -> AssistantMessageEventStream {
        let (tx, stream) = channel_stream(64);
        let body = request_body(model, context, options);
        let mut request = self
            .client
            .post(format!("{}/chat/completions", model.base_url))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_string());
        if let Some(key) = &options.api_key {
            request = request.bearer_auth(key);
        }
        tokio::spawn(run(request, model.clone(), tx));
        stream
    }
}

/// Convert a [`Context`] into a Chat Completions request body. The system
/// prompt becomes a leading `system` message.
pub fn request_body(model: &Model, context: &Context, options: &StreamOptions) -> Value {
    let mut messages = Vec::new();
    if let Some(system) = context.system_prompt.as_deref().filter(|s| !s.is_empty()) {
        messages.push(json!({ "role": "system", "content": system }));
    }
    for message in &context.messages {
        match message {
            Message::User(user) => {
                messages.push(json!({ "role": "user", "content": text_of(&user.content) }))
            }
            Message::Assistant(assistant) => {
                // A failed turn with nothing in it has nothing to replay.
                let failed = matches!(
                    assistant.stop_reason,
                    StopReason::Error | StopReason::Aborted
                );
                if !(failed && assistant.content.is_empty()) {
                    messages.push(json!({ "role": "assistant", "content": assistant.text() }));
                }
            }
            Message::ToolResult(result) => messages.push(json!({
                "role": "tool",
                "tool_call_id": result.tool_call_id,
                "content": text_of(&result.content),
            })),
        }
    }
    let mut body = json!({
        "model": model.id,
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
    });
    if let Some(max_tokens) = options.max_tokens.or(model.max_tokens) {
        body["max_tokens"] = json!(max_tokens);
    }
    if let Some(temperature) = options.temperature {
        body["temperature"] = json!(temperature);
    }
    body
}

/// Text blocks joined. Images are not sent yet.
fn text_of(content: &[Content]) -> String {
    content
        .iter()
        .filter_map(|c| match c {
            Content::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

async fn run(request: reqwest::RequestBuilder, model: Model, tx: Sender<AssistantMessageEvent>) {
    let mut message = AssistantMessage::empty(&model);
    let response = match request.send().await {
        Ok(response) => response,
        Err(err) => {
            let reason = format!("request to {} failed: {err}", model.base_url);
            return fail(&tx, message, reason).await;
        }
    };
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return fail(
            &tx,
            message,
            format!("upstream returned {status}: {}", body.trim()),
        )
        .await;
    }
    if tx
        .send(AssistantMessageEvent::Start {
            partial: message.clone(),
        })
        .await
        .is_err()
    {
        return;
    }

    let mut sse = SseParser::default();
    let mut decoder = Decoder::default();
    let mut body = response.bytes_stream();
    while let Some(chunk) = body.next().await {
        let chunk = match chunk {
            Ok(chunk) => chunk,
            Err(err) => {
                return fail(&tx, message, format!("reading the stream failed: {err}")).await;
            }
        };
        for data in sse.push(&chunk) {
            if data == "[DONE]" {
                send_all(&tx, decoder.finish(message)).await;
                return;
            }
            let value: Value = match serde_json::from_str(&data) {
                Ok(value) => value,
                Err(err) => {
                    return fail(&tx, message, format!("invalid stream chunk: {err}")).await;
                }
            };
            match decoder.apply(&mut message, &value) {
                Ok(events) => {
                    if !send_all(&tx, events).await {
                        return;
                    }
                }
                Err(reason) => return fail(&tx, message, reason).await,
            }
        }
    }
    // Some servers close the stream without `[DONE]`; treat that as the end.
    send_all(&tx, decoder.finish(message)).await;
}

/// Send events in order; false once the receiver is gone (aborted).
async fn send_all(tx: &Sender<AssistantMessageEvent>, events: Vec<AssistantMessageEvent>) -> bool {
    for event in events {
        if tx.send(event).await.is_err() {
            return false;
        }
    }
    true
}

async fn fail(tx: &Sender<AssistantMessageEvent>, mut message: AssistantMessage, reason: String) {
    message.stop_reason = StopReason::Error;
    message.error_message = Some(reason);
    let _ = tx
        .send(AssistantMessageEvent::Error {
            reason: ErrorReason::Error,
            error: message,
        })
        .await;
}

/// Turns Chat Completions chunks into [`AssistantMessageEvent`]s.
#[derive(Default)]
pub struct Decoder {
    text_index: Option<usize>,
    finish_reason: Option<String>,
}

impl Decoder {
    /// Apply one parsed chunk to `message`; returns the events it produced,
    /// or an error message if the chunk is an error.
    pub fn apply(
        &mut self,
        message: &mut AssistantMessage,
        chunk: &Value,
    ) -> Result<Vec<AssistantMessageEvent>, String> {
        if let Some(error) = chunk.get("error") {
            let text = error["message"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| error.to_string());
            return Err(format!("upstream error: {text}"));
        }
        let mut events = Vec::new();
        let choice = &chunk["choices"][0];
        if let Some(delta) = choice["delta"]["content"]
            .as_str()
            .filter(|d| !d.is_empty())
        {
            let index = match self.text_index {
                Some(index) => index,
                None => {
                    message.content.push(Content::Text {
                        text: String::new(),
                    });
                    let index = message.content.len() - 1;
                    self.text_index = Some(index);
                    events.push(AssistantMessageEvent::TextStart {
                        content_index: index,
                        partial: message.clone(),
                    });
                    index
                }
            };
            if let Content::Text { text } = &mut message.content[index] {
                text.push_str(delta);
            }
            events.push(AssistantMessageEvent::TextDelta {
                content_index: index,
                delta: delta.to_string(),
                partial: message.clone(),
            });
        }
        if let Some(reason) = choice["finish_reason"].as_str() {
            self.finish_reason = Some(reason.to_string());
        }
        if let Some(usage) = chunk.get("usage").filter(|u| u.is_object()) {
            let get = |v: &Value| v.as_u64().unwrap_or(0);
            message.usage.input = get(&usage["prompt_tokens"]);
            message.usage.output = get(&usage["completion_tokens"]);
            message.usage.cache_read = get(&usage["prompt_tokens_details"]["cached_tokens"]);
            message.usage.total_tokens = match get(&usage["total_tokens"]) {
                0 => message.usage.input + message.usage.output,
                total => total,
            };
        }
        Ok(events)
    }

    /// Close any open block and emit `Done`.
    pub fn finish(self, mut message: AssistantMessage) -> Vec<AssistantMessageEvent> {
        let mut events = Vec::new();
        if let Some(index) = self.text_index
            && let Content::Text { text } = &message.content[index]
        {
            events.push(AssistantMessageEvent::TextEnd {
                content_index: index,
                content: text.clone(),
                partial: message.clone(),
            });
        }
        let reason = match self.finish_reason.as_deref() {
            Some("length") => DoneReason::Length,
            Some("tool_calls") => DoneReason::ToolUse,
            _ => DoneReason::Stop,
        };
        message.stop_reason = match reason {
            DoneReason::Stop => StopReason::Stop,
            DoneReason::Length => StopReason::Length,
            DoneReason::ToolUse => StopReason::ToolUse,
        };
        events.push(AssistantMessageEvent::Done { reason, message });
        events
    }
}

/// Minimal server-sent-events parser: feed bytes, get each event's `data`.
#[derive(Default)]
pub struct SseParser {
    buffer: Vec<u8>,
    data: Vec<String>,
}

impl SseParser {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.buffer.extend_from_slice(bytes);
        let mut out = Vec::new();
        while let Some(newline) = self.buffer.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=newline).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\n', '\r']);
            if line.is_empty() {
                if !self.data.is_empty() {
                    out.push(self.data.join("\n"));
                    self.data.clear();
                }
            } else if let Some(value) = line.strip_prefix("data:") {
                self.data
                    .push(value.strip_prefix(' ').unwrap_or(value).to_string());
            }
            // `event:`, `id:`, `retry:` and comments are ignored.
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::UserMessage;

    fn model() -> Model {
        Model {
            id: "m".into(),
            name: "m".into(),
            api: API.into(),
            provider: "p".into(),
            base_url: "http://x/v1".into(),
            context_window: None,
            max_tokens: None,
        }
    }

    #[test]
    fn sse_parser_handles_split_chunks_and_crlf() {
        let mut parser = SseParser::default();
        assert!(parser.push(b"data: {\"a\"").is_empty());
        assert_eq!(parser.push(b":1}\r\n\r\ndata: [DONE]\n"), vec!["{\"a\":1}"]);
        assert_eq!(parser.push(b"\n"), vec!["[DONE]"]);
    }

    #[test]
    fn request_body_puts_system_prompt_first() {
        let context = Context {
            system_prompt: Some("be brief".into()),
            messages: vec![Message::User(UserMessage::text("hi"))],
        };
        let body = request_body(&model(), &context, &StreamOptions::default());
        assert_eq!(
            body["messages"],
            json!([
                { "role": "system", "content": "be brief" },
                { "role": "user", "content": "hi" }
            ])
        );
        assert_eq!(body["model"], "m");
        assert_eq!(body["stream"], true);
        assert_eq!(body["stream_options"]["include_usage"], true);
    }

    #[test]
    fn decoder_emits_pi_event_sequence() {
        let mut message = AssistantMessage::empty(&model());
        let mut decoder = Decoder::default();
        let chunks = [
            json!({"choices": [{"delta": {"role": "assistant", "content": ""}}]}),
            json!({"choices": [{"delta": {"content": "echo:"}}]}),
            json!({"choices": [{"delta": {"content": " hi"}, "finish_reason": null}]}),
            json!({"choices": [{"delta": {}, "finish_reason": "length"}]}),
            json!({"choices": [], "usage": {"prompt_tokens": 3, "completion_tokens": 2, "total_tokens": 5}}),
        ];
        let mut events = Vec::new();
        for chunk in &chunks {
            events.extend(decoder.apply(&mut message, chunk).unwrap());
        }
        events.extend(decoder.finish(message));
        let kinds: Vec<&str> = events
            .iter()
            .map(|e| match e {
                AssistantMessageEvent::TextStart { .. } => "text_start",
                AssistantMessageEvent::TextDelta { .. } => "text_delta",
                AssistantMessageEvent::TextEnd { .. } => "text_end",
                AssistantMessageEvent::Done { .. } => "done",
                _ => "other",
            })
            .collect();
        assert_eq!(
            kinds,
            ["text_start", "text_delta", "text_delta", "text_end", "done"]
        );
        let AssistantMessageEvent::Done { reason, message } = events.last().unwrap() else {
            panic!("last event is not done");
        };
        assert_eq!(*reason, DoneReason::Length);
        assert_eq!(message.text(), "echo: hi");
        assert_eq!(message.stop_reason, StopReason::Length);
        assert_eq!(message.usage.input, 3);
        assert_eq!(message.usage.total_tokens, 5);
    }

    #[test]
    fn decoder_reports_error_chunks() {
        let mut message = AssistantMessage::empty(&model());
        let err = Decoder::default()
            .apply(&mut message, &json!({"error": {"message": "nope"}}))
            .unwrap_err();
        assert_eq!(err, "upstream error: nope");
    }
}
