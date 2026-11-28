//! The OpenAI Chat Completions wire protocol (pi-ai's `openai-completions`),
//! for OpenAI itself and any OpenAI-compatible server. Text and tool calls;
//! thinking and images are not handled yet.

use crate::event::{AssistantMessageEvent, DoneReason, ErrorReason, channel_stream};
use crate::types::{
    AssistantMessage, Content, Context, Message, Model, StopReason, StreamOptions, ToolCall,
};
use crate::{AssistantMessageEventStream, InferenceApi};
use futures_util::StreamExt;
use serde_json::{Map, Value, json};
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
                    messages.push(assistant_message(assistant));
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
    if !context.tools.is_empty() {
        let tools: Vec<Value> = context
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "type": "function",
                    "function": {
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": tool.parameters,
                    }
                })
            })
            .collect();
        body["tools"] = json!(tools);
    }
    if let Some(max_tokens) = options.max_tokens.or(model.max_tokens) {
        body["max_tokens"] = json!(max_tokens);
    }
    if let Some(temperature) = options.temperature {
        body["temperature"] = json!(temperature);
    }
    body
}

/// An assistant message: its text, plus `tool_calls` for any tool-call blocks.
fn assistant_message(assistant: &AssistantMessage) -> Value {
    let tool_calls: Vec<Value> = assistant
        .content
        .iter()
        .filter_map(|c| match c {
            Content::ToolCall(call) => Some(json!({
                "id": call.id,
                "type": "function",
                "function": {
                    "name": call.name,
                    "arguments": Value::Object(call.arguments.clone()).to_string(),
                }
            })),
            _ => None,
        })
        .collect();
    let text = assistant.text();
    let mut message = json!({ "role": "assistant", "content": text });
    if !tool_calls.is_empty() {
        if text.is_empty() {
            message["content"] = Value::Null;
        }
        message["tool_calls"] = json!(tool_calls);
    }
    message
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
    /// Open tool calls, in the order they appeared.
    tool_calls: Vec<OpenToolCall>,
    finish_reason: Option<String>,
}

struct OpenToolCall {
    /// The `index` OpenAI uses to address this call across chunks.
    openai_index: u64,
    content_index: usize,
    arguments: String,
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
        for (position, delta) in choice["delta"]["tool_calls"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let openai_index = delta["index"].as_u64().unwrap_or(position as u64);
            let existing = self
                .tool_calls
                .iter()
                .position(|c| c.openai_index == openai_index);
            let slot = match existing {
                Some(slot) => slot,
                None => {
                    message.content.push(Content::ToolCall(ToolCall {
                        id: String::new(),
                        name: String::new(),
                        arguments: Map::new(),
                        arguments_error: None,
                    }));
                    self.tool_calls.push(OpenToolCall {
                        openai_index,
                        content_index: message.content.len() - 1,
                        arguments: String::new(),
                    });
                    self.tool_calls.len() - 1
                }
            };
            let open = &mut self.tool_calls[slot];
            if let Content::ToolCall(call) = &mut message.content[open.content_index] {
                if let Some(id) = delta["id"].as_str().filter(|s| !s.is_empty()) {
                    call.id = id.to_string();
                }
                if let Some(name) = delta["function"]["name"].as_str().filter(|s| !s.is_empty()) {
                    call.name.push_str(name);
                }
            }
            if existing.is_none() {
                events.push(AssistantMessageEvent::ToolcallStart {
                    content_index: open.content_index,
                    partial: message.clone(),
                });
            }
            if let Some(fragment) = delta["function"]["arguments"]
                .as_str()
                .filter(|s| !s.is_empty())
            {
                open.arguments.push_str(fragment);
                events.push(AssistantMessageEvent::ToolcallDelta {
                    content_index: open.content_index,
                    delta: fragment.to_string(),
                    partial: message.clone(),
                });
            }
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
        for open in &self.tool_calls {
            let Content::ToolCall(call) = &mut message.content[open.content_index] else {
                continue;
            };
            let raw = if open.arguments.trim().is_empty() {
                "{}"
            } else {
                open.arguments.as_str()
            };
            match serde_json::from_str::<Value>(raw) {
                Ok(Value::Object(arguments)) => call.arguments = arguments,
                Ok(other) => {
                    call.arguments_error = Some(format!("arguments are not an object: {other}"))
                }
                Err(err) => call.arguments_error = Some(format!("invalid JSON arguments: {err}")),
            }
            let tool_call = call.clone();
            events.push(AssistantMessageEvent::ToolcallEnd {
                content_index: open.content_index,
                tool_call,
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
            tools: vec![],
        };
        let body = request_body(&model(), &context, &StreamOptions::default());
        assert!(body.get("tools").is_none());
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

    #[test]
    fn decoder_assembles_streamed_tool_calls() {
        let mut message = AssistantMessage::empty(&model());
        let mut decoder = Decoder::default();
        let chunks = [
            json!({"choices": [{"delta": {"role": "assistant", "content": null, "tool_calls": [
                {"index": 0, "id": "call_1", "type": "function", "function": {"name": "skill", "arguments": ""}}
            ]}}]}),
            json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {"arguments": "{\"name\":"}}]}}]}),
            json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {"arguments": "\"pirate\"}"}}]}}]}),
            json!({"choices": [{"delta": {}, "finish_reason": "tool_calls"}]}),
        ];
        let mut events = Vec::new();
        for chunk in &chunks {
            events.extend(decoder.apply(&mut message, chunk).unwrap());
        }
        events.extend(decoder.finish(message));
        let deltas = events
            .iter()
            .filter(|e| matches!(e, AssistantMessageEvent::ToolcallDelta { .. }))
            .count();
        assert_eq!(deltas, 2);
        assert!(matches!(
            events[0],
            AssistantMessageEvent::ToolcallStart {
                content_index: 0,
                ..
            }
        ));
        let Some(AssistantMessageEvent::ToolcallEnd { tool_call, .. }) = events
            .iter()
            .find(|e| matches!(e, AssistantMessageEvent::ToolcallEnd { .. }))
        else {
            panic!("no toolcall_end");
        };
        assert_eq!(tool_call.id, "call_1");
        assert_eq!(tool_call.name, "skill");
        assert_eq!(tool_call.arguments["name"], "pirate");
        let AssistantMessageEvent::Done { reason, message } = events.last().unwrap() else {
            panic!("last event is not done");
        };
        assert_eq!(*reason, DoneReason::ToolUse);
        assert_eq!(message.stop_reason, StopReason::ToolUse);
    }

    #[test]
    fn decoder_flags_invalid_tool_arguments() {
        let mut message = AssistantMessage::empty(&model());
        let mut decoder = Decoder::default();
        let chunk = json!({"choices": [{"delta": {"tool_calls": [
            {"index": 0, "id": "c", "function": {"name": "skill", "arguments": "{not json"}}
        ]}, "finish_reason": "tool_calls"}]});
        decoder.apply(&mut message, &chunk).unwrap();
        let events = decoder.finish(message);
        let AssistantMessageEvent::Done { message, .. } = events.last().unwrap() else {
            panic!("last event is not done");
        };
        let Content::ToolCall(call) = &message.content[0] else {
            panic!("not a tool call");
        };
        assert!(call.arguments.is_empty());
        assert!(call.arguments_error.is_some());
    }

    #[test]
    fn request_body_carries_tools_calls_and_results() {
        use crate::types::{Tool, ToolResultMessage};
        let mut assistant = AssistantMessage::empty(&model());
        let mut arguments = Map::new();
        arguments.insert("name".into(), json!("pirate"));
        assistant.content.push(Content::ToolCall(ToolCall {
            id: "call_1".into(),
            name: "skill".into(),
            arguments,
            arguments_error: None,
        }));
        let context = Context {
            system_prompt: None,
            messages: vec![
                Message::User(UserMessage::text("hi")),
                Message::Assistant(assistant),
                Message::ToolResult(ToolResultMessage {
                    tool_call_id: "call_1".into(),
                    tool_name: "skill".into(),
                    content: vec![Content::Text {
                        text: "body".into(),
                    }],
                    is_error: false,
                    timestamp: 0,
                }),
            ],
            tools: vec![Tool {
                name: "skill".into(),
                description: "Load a skill".into(),
                parameters: json!({"type": "object"}),
            }],
        };
        let body = request_body(&model(), &context, &StreamOptions::default());
        assert_eq!(
            body["tools"],
            json!([{"type": "function", "function": {
                "name": "skill", "description": "Load a skill", "parameters": {"type": "object"}
            }}])
        );
        assert_eq!(
            body["messages"][1],
            json!({"role": "assistant", "content": null, "tool_calls": [{
                "id": "call_1", "type": "function",
                "function": {"name": "skill", "arguments": "{\"name\":\"pirate\"}"}
            }]})
        );
        assert_eq!(
            body["messages"][2],
            json!({"role": "tool", "tool_call_id": "call_1", "content": "body"})
        );
    }
}
