//! Asks again what the viewer sees on the server: once the connection is back
//! after a loss, and when the hub says that it changed.
//!
//! Only a refusal ends the session. An answer that is lost is asked for again
//! after a growing delay, as the connection itself is, and until one comes the
//! client counts as disconnected: the hub's events are left out and everything
//! is read anew afterwards. What a change may have taken from the viewer is
//! withheld meanwhile (`Chat::withhold`).
//!
//! Servers up to 0.7.0 say nothing of a channel or a section that was made,
//! renamed or deleted. There the first event about a channel nobody told of
//! asks again, and so does a window that comes back to the front.
use super::*;
use crate::{beside::Beside, chat_ops::admin::order::Layout, http::Bootstrap};

/// Longest wait between two attempts, in seconds, as between connections.
const LONGEST: u64 = 30;
/// How long an answer is taken for what the server still says, where nothing
/// told of a change.
const FRESH: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct Recheck {
    read: Option<Beside<ResultWire<Bootstrap>>>,
    /// When the next attempt starts, while one waits.
    at: Option<Instant>,
    delay: u64,
    /// An answer was just lost, and the worker is yet to hear of it.
    failed: bool,
    /// The channel the hub joined last on this connection.
    pub room: Option<String>,
    /// What is sure to be the viewer's still, once a change was heard of.
    pub sure: Option<Layout>,
    /// When the server last said what the viewer sees.
    answered: Option<Instant>,
    /// Channels it was asked about, for being in no layout. One that stays
    /// unknown is not the viewer's to see: it is not asked about again. Nor
    /// is a private conversation, whose calls are told of like a channel's.
    pub asked: HashSet<String>,
    /// The event that made one known. It waits for the answer.
    pub heard: Option<Update>,
}

impl Recheck {
    pub fn begin(&mut self, api: &Api) {
        let mut api = api.clone();
        self.at = None;
        self.read = Some(Beside::ask(async move { api.bootstrap().await }));
    }
    pub fn reading(&self) -> bool {
        self.read.is_some()
    }
    pub async fn answer(&mut self) -> ResultWire<Bootstrap> {
        let Some(read) = &mut self.read else {
            return std::future::pending().await;
        };
        let answer = read.await;
        self.read = None;
        answer
    }
    /// The next attempt, while one waits for its time.
    pub fn next(&self) -> Option<Instant> {
        self.at
    }
    pub fn waiting(&self) -> bool {
        self.at.is_some()
    }
    /// Something waits for the answer: the attempt moves up to a second
    /// after the last one, and the delay grows from there again.
    pub fn hurry(&mut self) {
        if let Some(at) = &mut self.at {
            *at -= Duration::from_secs(self.delay.saturating_sub(1));
            self.delay = 1;
        }
    }

    /// The answer did not come. The worker hears of it as of a lost connection.
    pub fn lost(&mut self) -> Update {
        self.read = None;
        self.at = None;
        self.failed = true;
        self.delay = (self.delay * 2).clamp(1, LONGEST);
        Update::Retrying
    }
    /// What a lost connection does here. After a lost answer the hub is still
    /// there and the next attempt gets its time; true then. Without the hub
    /// everything waits until it is joined again.
    pub fn disconnected(&mut self) -> bool {
        self.read = None;
        self.at = None;
        self.heard = None;
        if std::mem::take(&mut self.failed) {
            self.at = Some(Instant::now() + Duration::from_secs(self.delay));
            return true;
        }
        self.room = None;
        false
    }
    pub fn settled(&mut self) {
        self.delay = 0;
        self.answered = Some(Instant::now());
    }
    /// Whether enough time went by since the last answer that something may
    /// have changed unheard, and nothing asks yet.
    pub fn stale(&self) -> bool {
        !self.reading() && !self.waiting() && self.answered.is_none_or(|at| at.elapsed() >= FRESH)
    }
    /// Whether an event tells of a channel that `layout` lacks and that was
    /// not asked about yet.
    pub fn unknown(&mut self, layout: &Layout, name: &str, data: &Value) -> bool {
        let Some(id) = navigation::seen_in(name, data) else {
            return false;
        };
        layout.rooms.iter().all(|r| r.id != id) && self.asked.insert(id.into())
    }

    /// The hub told of a change that leaves only `sure` beyond doubt.
    pub fn doubt(&mut self, sure: Layout) {
        match &mut self.sure {
            Some(before) => keep(before, &sure),
            none => *none = Some(sure),
        }
    }
}

/// Leaves in `layout` only what `sure` has too.
pub(super) fn keep(layout: &mut Layout, sure: &Layout) {
    layout
        .rooms
        .retain(|r| sure.rooms.iter().any(|s| s.id == r.id));
    layout
        .sections
        .retain(|r| sure.sections.iter().any(|s| s.id == r.id));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds until the next attempt.
    fn wait(recheck: &mut Recheck) -> u64 {
        recheck.lost();
        assert!(!recheck.waiting());
        let now = Instant::now();
        assert!(recheck.disconnected());
        (recheck.next().unwrap() - now).as_secs()
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_is_believed_for_a_while() {
        let mut recheck = Recheck::default();
        assert!(recheck.stale());
        recheck.settled();
        assert!(!recheck.stale());
        tokio::time::advance(FRESH).await;
        assert!(recheck.stale());
        recheck.lost();
        recheck.disconnected();
        assert!(!recheck.stale());
    }

    #[test]
    fn a_channel_nobody_told_of_is_asked_about_once() {
        let mut recheck = Recheck::default();
        let layout = Layout {
            rooms: vec![crate::chat_ops::admin::Room {
                section_id: None,
                id: "known".into(),
                name: "known".into(),
                topic: String::new(),
                user_limit: 0,
                kind: "text".into(),
            }],
            sections: vec![],
        };
        let mut unknown = |name: &str, data| recheck.unknown(&layout, name, &data);
        let post = |id: &str| serde_json::json!({ "channelId": id });
        assert!(!unknown("MessageCreated", post("known")));
        assert!(!unknown("ChannelReadChanged", post("new")));
        assert!(unknown("MessageCreated", post("new")));
        assert!(!unknown("MessageCreated", post("new")));
        // Everybody who leaves a private call is told of it like this.
        let mut call = serde_json::json!({"channelId": "call", "participants": []});
        assert!(!unknown("VoiceParticipantChanged", call.clone()));
        call["participants"] = serde_json::json!([{}]);
        assert!(unknown("VoiceParticipantChanged", call));
        let mut run = serde_json::json!({"channelId": "voice", "activity": null});
        assert!(!unknown("VoiceActivityChanged", run.clone()));
        run["activity"] = serde_json::json!({});
        assert!(unknown("VoiceActivityChanged", run));
    }

    #[test]
    fn attempts_grow_apart_until_one_is_answered() {
        let mut recheck = Recheck::default();
        for seconds in [1, 2, 4, 8, 16, 30, 30] {
            assert_eq!(wait(&mut recheck), seconds);
        }
        let now = Instant::now();
        recheck.hurry();
        assert!(recheck.next().unwrap() - now <= Duration::from_secs(1));
        // Asked for again it comes no sooner.
        let at = recheck.next();
        recheck.hurry();
        assert_eq!(recheck.next(), at);
        assert_eq!(wait(&mut recheck), 2);
        recheck.settled();
        assert_eq!(wait(&mut recheck), 1);
        // Without the hub there is nothing to repeat until it is back.
        recheck.room = Some("general".into());
        assert!(!recheck.disconnected());
        assert!(!recheck.waiting() && !recheck.reading() && recheck.room.is_none());
    }
}
