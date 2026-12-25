//! The frames of the wire protocol (`sdk/BOT-CONTRACT.md`, section 5) that
//! the gateway itself writes and reads. The frames of an interaction are
//! another module's.

use serde::Serialize;
use serde_json::{Map, Value};

use crate::bots::replies::Frame;
use crate::values::{Id, Timestamp};

/// The manifest versions of an application that are in use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Revisions {
    /// The approved revision.
    pub current: String,
    /// Every version at least one installation is pinned to, oldest first.
    pub pinned: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Ready<'a> {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub instance_id: Id,
    pub app_id: Id,
    pub server_time: Timestamp,
    pub ping_interval_ms: u64,
    pub max_frame_bytes: usize,
    pub revision_grace_days: i64,
    pub revisions: &'a Revisions,
    /// What this instance accepts and sends beyond the first frames of the
    /// contract, by name.
    pub features: [&'static str; 3],
}

#[derive(Serialize)]
pub(super) struct RevisionsChanged<'a> {
    #[serde(rename = "type")]
    pub kind: &'static str,
    #[serde(flatten)]
    pub revisions: &'a Revisions,
}

#[derive(Serialize)]
pub(super) struct Ping {
    #[serde(rename = "type")]
    pub kind: &'static str,
}

/// What a frame from the worker is, as far as its envelope goes.
pub(super) enum Incoming {
    Pong,
    Reply(Frame),
    Decline(Frame),
    /// `message.send`, with every member of the frame unchecked.
    Send(Map<String, Value>),
    /// A frame about playing in a voice channel, unchecked as well.
    Voice(Voice, Map<String, Value>),
}

pub(super) enum Voice {
    Join,
    Leave,
    Resume,
    Now,
}

/// Why a frame is refused with 1002.
pub(super) enum Unreadable {
    /// Not a JSON object with a string `type`.
    Envelope,
    /// A `type` this instance does not know.
    UnknownType,
}

pub(super) fn parse(bytes: &[u8]) -> Result<Incoming, Unreadable> {
    let Ok(Value::Object(fields)) = serde_json::from_slice::<Value>(bytes) else {
        return Err(Unreadable::Envelope);
    };
    let Some(Value::String(kind)) = fields.get("type") else {
        return Err(Unreadable::Envelope);
    };
    match kind.as_str() {
        "pong" => Ok(Incoming::Pong),
        "interaction.reply" => Ok(Incoming::Reply(frame(fields))),
        "interaction.decline" => Ok(Incoming::Decline(frame(fields))),
        "message.send" => Ok(Incoming::Send(fields)),
        "voice.join" => Ok(Incoming::Voice(Voice::Join, fields)),
        "voice.leave" => Ok(Incoming::Voice(Voice::Leave, fields)),
        "voice.resume" => Ok(Incoming::Voice(Voice::Resume, fields)),
        "voice.now" => Ok(Incoming::Voice(Voice::Now, fields)),
        _ => Err(Unreadable::UnknownType),
    }
}

fn frame(fields: Map<String, Value>) -> Frame {
    let interaction_id = match fields.get("interactionId") {
        Some(Value::String(id)) => Some(id.clone()),
        _ => None,
    };
    Frame {
        interaction_id,
        fields,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_json_object_with_a_string_type_has_an_envelope() {
        for text in ["", "ping", "[]", "{}", r#"{"type":7}"#, r#"{"type":null}"#, "\"pong\""] {
            assert!(
                matches!(parse(text.as_bytes()), Err(Unreadable::Envelope)),
                "{text}"
            );
        }
        assert!(matches!(
            parse(br#"{"type":"command.invoke"}"#),
            Err(Unreadable::UnknownType)
        ));
        assert!(matches!(parse(br#"{"type":"pong","more":1}"#), Ok(Incoming::Pong)));
        let Ok(Incoming::Reply(frame)) =
            parse(br#"{"type":"interaction.reply","interactionId":"q9","text":"hi"}"#)
        else {
            panic!("a reply");
        };
        assert_eq!(frame.interaction_id.as_deref(), Some("q9"));
        let Ok(Incoming::Decline(frame)) = parse(br#"{"type":"interaction.decline","interactionId":5}"#)
        else {
            panic!("a decline");
        };
        assert_eq!(frame.interaction_id, None);
        assert!(matches!(parse(br#"{"type":"message.send"}"#), Ok(Incoming::Send(_))));
    }
}
