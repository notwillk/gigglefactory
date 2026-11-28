//! giggle-inference: the inference client layer (layer 1 in docs/design), modeled on
//! pi-ai. One interface, [`InferenceApi`], over external model inference endpoints; every
//! implementation speaks the same [`AssistantMessageEvent`] protocol, so they
//! are interchangeable.
//!
//! Implementations so far: [`openai_completions::OpenAiCompletions`] (the
//! OpenAI Chat Completions wire protocol, pi-ai's `openai-completions`).

pub mod event;
pub mod openai_completions;
pub mod types;

pub use event::{
    AssistantMessageEvent, AssistantMessageEventStream, DoneReason, ErrorReason, channel_stream,
};
pub use types::*;

use futures_util::StreamExt;
use std::sync::Arc;

/// One wire protocol to some model endpoint. pi-ai: an `api` implementation
/// behind `stream()`.
pub trait InferenceApi: Send + Sync {
    /// The protocol identifier, e.g. `openai-completions`.
    fn api(&self) -> &str;

    /// Stream the model's next assistant message for `context`.
    fn stream(
        &self,
        model: &Model,
        context: &Context,
        options: &StreamOptions,
    ) -> AssistantMessageEventStream;
}

/// Run [`InferenceApi::stream`] to completion and return the final message
/// (`stop_reason` is `Error` or `Aborted` on failure). pi-ai: `complete()`.
pub async fn complete(
    api: &dyn InferenceApi,
    model: &Model,
    context: &Context,
    options: &StreamOptions,
) -> AssistantMessage {
    let mut events = api.stream(model, context, options);
    let mut last = AssistantMessage::empty(model);
    while let Some(event) = events.next().await {
        match event {
            AssistantMessageEvent::Done { message, .. } => return message,
            AssistantMessageEvent::Error { error, .. } => return error,
            AssistantMessageEvent::Start { partial }
            | AssistantMessageEvent::TextStart { partial, .. }
            | AssistantMessageEvent::TextDelta { partial, .. }
            | AssistantMessageEvent::TextEnd { partial, .. }
            | AssistantMessageEvent::ThinkingStart { partial, .. }
            | AssistantMessageEvent::ThinkingDelta { partial, .. }
            | AssistantMessageEvent::ThinkingEnd { partial, .. }
            | AssistantMessageEvent::ToolcallStart { partial, .. }
            | AssistantMessageEvent::ToolcallDelta { partial, .. }
            | AssistantMessageEvent::ToolcallEnd { partial, .. } => last = partial,
        }
    }
    last.stop_reason = StopReason::Error;
    last.error_message = Some("stream ended without a done or error event".into());
    last
}

/// A resolved endpoint: the implementation, the model and its options.
#[derive(Clone)]
pub struct Endpoint {
    pub api: Arc<dyn InferenceApi>,
    pub model: Model,
    pub options: StreamOptions,
}

/// A required environment variable was missing or empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingEnv(pub &'static str);

impl std::fmt::Display for MissingEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "missing required environment variable {}", self.0)
    }
}

impl std::error::Error for MissingEnv {}

/// The default endpoint: a generic OpenAI-compatible server, configured by
/// `INFERENCE_BASE_URL` (e.g. `https://api.openai.com/v1`),
/// `INFERENCE_API_KEY` and `INFERENCE_MODEL`.
pub fn openai_compatible_from_env() -> Result<Endpoint, MissingEnv> {
    openai_compatible_from(|name| std::env::var(name).ok())
}

/// [`openai_compatible_from_env`] with an injectable lookup (for tests).
pub fn openai_compatible_from(
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<Endpoint, MissingEnv> {
    let get = |name: &'static str| {
        lookup(name)
            .filter(|v| !v.trim().is_empty())
            .ok_or(MissingEnv(name))
    };
    let base_url = get("INFERENCE_BASE_URL")?.trim_end_matches('/').to_string();
    let api_key = get("INFERENCE_API_KEY")?;
    let model_id = get("INFERENCE_MODEL")?;
    Ok(Endpoint {
        api: Arc::new(openai_completions::OpenAiCompletions::new()),
        model: Model {
            name: model_id.clone(),
            id: model_id,
            api: openai_completions::API.into(),
            provider: "openai-compatible".into(),
            base_url,
            context_window: None,
            max_tokens: None,
        },
        options: StreamOptions {
            api_key: Some(api_key),
            ..StreamOptions::default()
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_env_reports_the_first_missing_variable() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| v.to_string())
            }
        };
        let err = openai_compatible_from(env(&[("INFERENCE_BASE_URL", "http://x/v1")]))
            .err()
            .unwrap();
        assert_eq!(err, MissingEnv("INFERENCE_API_KEY"));

        let ok = openai_compatible_from(env(&[
            ("INFERENCE_BASE_URL", "http://x/v1/"),
            ("INFERENCE_API_KEY", "k"),
            ("INFERENCE_MODEL", "m"),
        ]))
        .unwrap();
        assert_eq!(ok.model.base_url, "http://x/v1");
        assert_eq!(ok.model.id, "m");
        assert_eq!(ok.model.api, "openai-completions");
        assert_eq!(ok.options.api_key.as_deref(), Some("k"));
    }
}
