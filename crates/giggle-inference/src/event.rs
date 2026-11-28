//! The streaming protocol, mirroring pi-ai's `AssistantMessageEvent` union.
//!
//! Every event carries the `partial` message built so far. A stream ends with
//! exactly one `Done` or `Error`; failures after the stream is returned are
//! reported as `Error` events, never as a Rust error.

use crate::types::{AssistantMessage, ToolCall};
use futures_util::Stream;
use serde::{Deserialize, Serialize};
use std::pin::Pin;
use std::task::{Context, Poll};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum AssistantMessageEvent {
    Start {
        partial: AssistantMessage,
    },
    TextStart {
        content_index: usize,
        partial: AssistantMessage,
    },
    TextDelta {
        content_index: usize,
        delta: String,
        partial: AssistantMessage,
    },
    TextEnd {
        content_index: usize,
        content: String,
        partial: AssistantMessage,
    },
    ThinkingStart {
        content_index: usize,
        partial: AssistantMessage,
    },
    ThinkingDelta {
        content_index: usize,
        delta: String,
        partial: AssistantMessage,
    },
    ThinkingEnd {
        content_index: usize,
        content: String,
        partial: AssistantMessage,
    },
    ToolcallStart {
        content_index: usize,
        partial: AssistantMessage,
    },
    ToolcallDelta {
        content_index: usize,
        delta: String,
        partial: AssistantMessage,
    },
    ToolcallEnd {
        content_index: usize,
        tool_call: ToolCall,
        partial: AssistantMessage,
    },
    Done {
        reason: DoneReason,
        message: AssistantMessage,
    },
    Error {
        reason: ErrorReason,
        error: AssistantMessage,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DoneReason {
    Stop,
    Length,
    ToolUse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorReason {
    Aborted,
    Error,
}

/// A boxed stream of events, as returned by [`crate::InferenceApi::stream`].
pub type AssistantMessageEventStream = Pin<Box<dyn Stream<Item = AssistantMessageEvent> + Send>>;

/// A stream fed by a background task. Dropping the stream closes the channel,
/// so the producer's next send fails and it stops (that is how abort works).
pub fn channel_stream<T: Send + 'static>(
    buffer: usize,
) -> (
    tokio::sync::mpsc::Sender<T>,
    Pin<Box<dyn Stream<Item = T> + Send>>,
) {
    let (tx, mut rx) = tokio::sync::mpsc::channel(buffer);
    let stream = futures_util::stream::poll_fn(move |cx: &mut Context<'_>| -> Poll<Option<T>> {
        rx.poll_recv(cx)
    });
    (tx, Box::pin(stream))
}
