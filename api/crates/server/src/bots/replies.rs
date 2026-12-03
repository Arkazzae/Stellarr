//! What the worker answers an invocation with: `interaction.reply` and
//! `interaction.decline`. The gateway reads the envelope and hands the frame
//! to the two functions here, which answer the frame to send back on the same
//! connection, if any.
//!
//! The storage of a reply and the ending of an interaction are not built yet:
//! until they are, every interaction is one the instance does not know. The
//! package that builds them replaces the bodies of [`on_reply`] and
//! [`on_decline`] and leaves the gateway alone.

use serde::Serialize;
use serde_json::{Map, Value};

use crate::state::AppState;
use crate::values::Id;

/// A frame of the worker whose `type` is `interaction.reply` or
/// `interaction.decline`, once it is known to be a JSON object.
#[derive(Debug, Clone)]
pub struct Frame {
    /// The frame's `interactionId` when it is a string.
    pub interaction_id: Option<String>,
    /// Every member of the frame, `type` and `interactionId` included. Nothing
    /// else has been checked.
    pub fields: Map<String, Value>,
}

/// A frame of the instance about an interaction: `interaction.error` or
/// `interaction.result`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub interaction_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declined: Option<bool>,
}

impl Answer {
    /// `{"type":"interaction.error","interactionId":…,"code":…}`.
    pub fn error(interaction_id: Option<String>, code: &'static str) -> Answer {
        Answer {
            kind: "interaction.error",
            interaction_id,
            code: Some(code),
            retry_after_ms: None,
            message_id: None,
            declined: None,
        }
    }
}

/// A frame with no string `interactionId` cannot be an answer to anything.
fn unknown(frame: &Frame) -> Answer {
    match &frame.interaction_id {
        Some(_) => Answer::error(frame.interaction_id.clone(), "unknown_interaction"),
        None => Answer::error(None, "invalid_reply"),
    }
}

/// The worker replied to an interaction of `app`.
pub async fn on_reply(_state: &AppState, _app: Id, frame: Frame) -> Option<Answer> {
    Some(unknown(&frame))
}

/// The worker declined an interaction of `app`.
pub async fn on_decline(_state: &AppState, _app: Id, frame: Frame) -> Option<Answer> {
    Some(unknown(&frame))
}
