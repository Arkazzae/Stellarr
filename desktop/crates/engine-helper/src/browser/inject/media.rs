//! What the DevTools protocol's Media domain says of the videos and sounds a
//! page plays, less everything that could name one: only that it plays,
//! waits, failed or went, by fixed words and numbers. The rest of the domain
//! carries addresses and titles and is not read.

use serde_json::Value;
use stellarr_engine::wire::Media;

/// The most videos kept in mind: a page in a loop makes them without end.
const MOST: usize = 64;
/// How deep a failure's causes are followed.
const DEEPEST: usize = 4;

/// The videos and sounds of the page, each with the number the log knows it
/// by.
#[derive(Default)]
pub(super) struct Players {
    last: u32,
    /// The session of the frame it is in, the engine's id, the number.
    known: Vec<(Option<String>, String, u32)>,
}

impl Players {
    pub(super) fn number(&mut self, session: Option<&str>, id: &str) -> u32 {
        if let Some((_, _, number)) = self.known.iter().find(|(_, known, _)| known == id) {
            return *number;
        }
        if self.known.len() == MOST {
            self.known.remove(0);
        }
        self.last += 1;
        let session = session.map(String::from);
        self.known.push((session, id.into(), self.last));
        self.last
    }
    pub(super) fn forget(&mut self, id: &str) {
        self.known.retain(|(_, known, _)| known != id)
    }
    /// The frame of this session went, and with it what it played.
    pub(super) fn leave(&mut self, session: Option<&str>) {
        self.known
            .retain(|(known, _, _)| known.as_deref() != session)
    }
}

/// One of `Media.playerEventsAdded`: its `value` is JSON of its own.
pub(super) fn event(event: &Value) -> Option<Media> {
    let told: Value = serde_json::from_str(event["value"].as_str()?).ok()?;
    Some(match told["event"].as_str()? {
        "kPlay" => Media::Plays,
        "kPause" | "kSuspended" => Media::Paused,
        "kEnded" => Media::Ended,
        "kWebMediaPlayerDestroyed" => Media::Gone,
        "kBufferingStateChanged" => match told["pipeline_buffering_state"]["state"].as_str()? {
            "BUFFERING_HAVE_NOTHING" => Media::Starved,
            "BUFFERING_HAVE_ENOUGH" => Media::Fed,
            _ => return None,
        },
        _ => return None,
    })
}

/// One of `Media.playerErrorsRaised`, with what caused it. Its stack and its
/// data are left where they are.
pub(super) fn error(error: &Value) -> Media {
    let mut why = Vec::new();
    let mut next = Some(error);
    while let Some(error) = next.filter(|_| why.len() < DEEPEST) {
        // `PipelineStatus::DECODER_ERROR`: the list, then the code's name in
        // it, which the number says as well. The list's is a word.
        let list = error["errorType"].as_str().unwrap_or_default();
        let list = list.split_once("::").map_or(list, |(list, _)| list);
        let word = list.len() <= 40 && list.bytes().all(|b| b.is_ascii_alphanumeric());
        let code = error["code"].as_i64().and_then(|code| code.try_into().ok());
        if let Some(code) = code {
            why.push((if word { list.into() } else { String::new() }, code));
        }
        next = error["cause"].get(0);
    }
    Media::Failed(why)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_videos_events_are_told_without_its_address() {
        let told = |value: Value| event(&json!({ "timestamp": 1, "value": value.to_string() }));
        let buffering = |state: &str| {
            json!({
                "event": "kBufferingStateChanged",
                "pipeline_buffering_state": { "state": state, "reason": "DEMUXER_UNDERFLOW" },
            })
        };
        assert_eq!(told(json!({ "event": "kPlay" })), Some(Media::Plays));
        assert_eq!(told(json!({ "event": "kSuspended" })), Some(Media::Paused));
        assert_eq!(
            told(buffering("BUFFERING_HAVE_NOTHING")),
            Some(Media::Starved)
        );
        assert_eq!(told(buffering("BUFFERING_HAVE_ENOUGH")), Some(Media::Fed));
        assert_eq!(told(buffering("planted")), None);
        let load = json!({ "event": "kLoad", "url": "https://planted.example/v?id=planted" });
        assert_eq!(told(load), None);
        assert_eq!(event(&json!({ "value": "planted" })), None);
        assert_eq!(event(&json!({ "value": 7 })), None);
    }

    #[test]
    fn a_failure_keeps_its_numbers_and_loses_its_words() {
        let raised = json!({
            "errorType": "PipelineStatus::PIPELINE_ERROR_DECODE",
            "code": 3,
            "stack": [{ "file": "planted", "line": 1 }],
            "cause": [{
                "errorType": "https://planted.example/",
                "code": 5,
                "stack": [],
                "cause": [],
                "data": { "url": "planted" },
            }],
            "data": { "message": "planted" },
        });
        let why = vec![("PipelineStatus".into(), 3), (String::new(), 5)];
        assert_eq!(error(&raised), Media::Failed(why));
        // One that names itself its cause without end is left at some point.
        let mut deep = json!({ "errorType": "A", "code": 1, "cause": [] });
        for _ in 0..20 {
            deep = json!({ "errorType": "A", "code": 1, "cause": [deep] });
        }
        assert_eq!(error(&deep), Media::Failed(vec![("A".into(), 1); DEEPEST]));
        assert_eq!(error(&json!({})), Media::Failed(vec![]));
    }

    #[test]
    fn videos_are_numbered_and_forgotten() {
        let mut players = Players::default();
        assert_eq!(players.number(None, "a"), 1);
        assert_eq!(players.number(Some("s"), "b"), 2);
        assert_eq!(players.number(None, "a"), 1);
        players.leave(Some("s"));
        assert_eq!(players.number(Some("s"), "b"), 3);
        players.forget("a");
        assert_eq!(players.number(None, "a"), 4);
        for n in 0..200 {
            players.number(None, &format!("x{n}"));
        }
        assert_eq!(players.known.len(), MOST);
    }
}
