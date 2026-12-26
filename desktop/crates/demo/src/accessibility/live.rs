//! What a reader is told without moving to it: a message that arrives, and
//! the lines the web keeps live, with its words and its politeness.
use super::*;

/// The messages at the end of a history that the next tree is compared
/// with. When more than these come at once, none is told.
pub(crate) const TAIL: usize = 8;

/// A line that speaks for itself as it appears or changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Line {
    Typing,
    Call,
    Trouble,
    /// Whose picture or sound in the call is missing.
    Missing,
    /// The call's activity ended while you were inside.
    ActivityEnded,
    /// Why joining the call's activity failed.
    ActivityRefused,
    Notice,
    /// The server is older than the app expects.
    OldServer,
    /// How far a new version of the app is.
    Update,
    Edit,
    /// What the channel's field says under itself: why the last message did
    /// not go, or that the words are not kept here.
    Refusal,
    /// What the recording in the box is doing, and why it failed.
    Tape,
    TapeError,
    Thread,
    Uploading,
    NotUploaded,
    Saved,
    NotSaved,
    /// Why a video, or a sound, does not play.
    NoVideo,
    NoSound,
    Invite,
    /// Somebody calls.
    Ring,
    /// What a share would show, and whether sound goes with it.
    Share,
    /// Why a private call could not be made.
    Uncalled,
    /// More than one command has the name typed.
    Commands,
    /// The GIFs did not come, and the one chosen did not go.
    Gifs,
    GifUnsent,
    /// What the list dialog is doing, and why it could not.
    Dialog,
    Refused,
    /// What a new time for a scheduled message comes to.
    When,
    /// Why a vote or an answer to an event did not go through, on its card.
    Card,
}

/// What words of a sign-in page are.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Heading,
    Copy,
    /// A list by its name, and each of what stands in it.
    List,
    Item,
    /// Said as it appears: politely, or at once.
    Status,
    Alert,
}

/// The end of a history on screen, as the web's log is.
#[derive(PartialEq, Debug)]
pub(crate) struct Log {
    pub place: Place,
    /// Each message's ID and what is told when it arrives, newest last.
    pub rows: Vec<(String, String)>,
}
#[derive(PartialEq, Debug)]
pub(crate) enum Place {
    Channel,
    Thread(String),
    Direct(String),
}

impl Snapshot {
    /// What the messages say that came since `before` in a history both
    /// have, once each. Opening a history, an older page and one read anew
    /// are no arrivals: the message that was last must still be there.
    pub fn news(&self, before: &Self) -> Option<String> {
        if !self.same_scope(before) {
            return None;
        }
        let mut told: Vec<&(String, String)> = vec![];
        for log in &self.logs {
            let last = before
                .logs
                .iter()
                .find(|l| l.place == log.place)
                .and_then(|l| l.rows.last());
            if let Some((last, _)) = last
                && let Some(i) = log.rows.iter().position(|(id, _)| id == last)
            {
                for row in &log.rows[i + 1..] {
                    // An answer in the open thread stands in the channel too.
                    if !row.1.is_empty() && !told.iter().any(|t| t.0 == row.0) {
                        told.push(row);
                    }
                }
            }
        }
        let words: Vec<&str> = told.iter().map(|(_, words)| words.as_str()).collect();
        (!words.is_empty()).then(|| words.join("\n"))
    }

    pub(crate) fn live(&mut self, line: Line, words: impl Into<String>, live: Live) {
        let mut node = Node::new(if live == Live::Assertive {
            Role::Alert
        } else {
            Role::Status
        });
        node.set_live(live);
        node.set_live_atomic();
        node.set_label(words);
        // No bounds: it lies over nothing a reader points at.
        self.add(Target::Live(line), node, false);
    }
}

impl ChatScene {
    /// The histories on screen and the live lines, whatever layer is read.
    /// The stage's own window leaves them to the main one.
    pub(super) fn accessible_live(&self, tree: &mut Snapshot) {
        if self.in_popout() {
            return;
        }
        // A call puts the channel aside, and a conversation's messages until
        // its chat is open; as on the web, neither is told meanwhile.
        let channel = !self.social.open && !self.room_in_call() && !self.no_text();
        if channel {
            tree.logs.push(self.channel_log());
            tree.logs.extend(self.thread_log());
        } else if self.social.open && self.talk_shown() {
            tree.logs.extend(self.dm_log());
        }
        if let Some(words) = self.call_words() {
            tree.live(Line::Call, words, Live::Polite);
        }
        if let Some(words) = self.trouble_said() {
            tree.live(Line::Trouble, words, Live::Assertive);
        }
        if let Some(words) = self.stage_notes() {
            tree.live(Line::Missing, words, Live::Polite);
        }
        let (saved, not_saved) = self.saves_told();
        if !saved.is_empty() {
            tree.live(Line::Saved, saved, Live::Polite);
        }
        if !not_saved.is_empty() {
            tree.live(Line::NotSaved, not_saved, Live::Assertive);
        }
        let (video, sound) = self.unplayed();
        if !video.is_empty() {
            tree.live(Line::NoVideo, video, Live::Polite);
        }
        if !sound.is_empty() {
            tree.live(Line::NoSound, sound, Live::Assertive);
        }
        if self.stage_anywhere() {
            if let Some(words) = self.call_activity_ended() {
                tree.live(Line::ActivityEnded, words, Live::Polite);
            }
            if let Some(words) = self.live_activity().and(self.live_activity_error()) {
                tree.live(Line::ActivityRefused, words, Live::Assertive);
            }
        }
        if self.social.open {
            if let Some(words) = self.social.writes().and_then(|w| w.sentence()) {
                tree.live(Line::Typing, words, Live::Polite);
            }
            self.live_uploads(tree);
        }
        if let Some((_, words)) = self.old_server_words() {
            tree.live(Line::OldServer, words, Live::Polite);
        }
        if let Some(words) = self.update_said() {
            tree.live(Line::Update, words, Live::Polite);
        }
        if !channel {
            return;
        }
        if let Some(words) = self.typing.sentence() {
            tree.live(Line::Typing, words, Live::Polite);
        }
        if let Some(l) = self.live.as_ref().filter(|l| !l.notice.is_empty()) {
            tree.live(Line::Notice, l.notice.as_str(), Live::Assertive);
        }
        if let Some(words) = self.edit_refused() {
            tree.live(Line::Edit, words, Live::Assertive);
        }
        let refusal = self.field_told();
        if !refusal.is_empty() {
            tree.live(Line::Refusal, refusal, Live::Assertive);
        }
        self.accessible_tape(tree);
        self.live_uploads(tree);
    }
    /// The files of the open field that go up, and those that did not.
    fn live_uploads(&self, tree: &mut Snapshot) {
        let (uploading, failed) = self.uploads_told();
        for (line, words, live) in [
            (Line::Uploading, uploading, Live::Polite),
            (Line::NotUploaded, failed, Live::Assertive),
        ] {
            if !words.is_empty() {
                tree.live(line, words, live);
            }
        }
    }
}

/// What a reader hears of `scene` at once, whatever it is reading.
#[cfg(test)]
pub(crate) fn at_once(scene: &ChatScene) -> Vec<String> {
    let items = Snapshot::new(1., None, Some(scene)).items.into_iter();
    items
        .filter(|i| i.node.live() == Some(Live::Assertive))
        .filter_map(|i| Some(i.node.label()?.to_owned()))
        .collect()
}
