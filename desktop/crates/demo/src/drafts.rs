//! What waits in the fields, for the app to keep between servers and runs
//! (`stellarr_client::drafts`): the words of every channel, thread and
//! conversation, with their code language and their time, and the files to
//! go with them.
use super::*;
use composer::chips::Place;
use stellarr_client::chat_ops::{agenda::clock::Timestamp, uploads::Waiting};
use stellarr_client::drafts::Draft as Kept;

/// Where words wait: a channel by its index, a thread by its channel's and
/// its first message, a direct conversation by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot<'a> {
    Room(usize),
    Thread(usize, &'a str),
    Direct(&'a str),
}

/// What waits there. As on the web, a field without words keeps neither its
/// language nor its time, only its files.
#[derive(Clone, PartialEq, Eq)]
pub struct Held<'a> {
    pub text: &'a str,
    pub code: Option<&'static str>,
    pub at: Option<Timestamp>,
    pub files: Vec<&'a Waiting>,
}

impl ChatScene {
    /// Tells `each` of every field that holds words or files. A field that
    /// takes a recovery code, a PIN or a password holds no words.
    pub fn held_drafts<'a>(&'a self, mut each: impl FnMut(Spot<'a>, Held<'a>)) {
        for (i, room) in self.rooms.iter().enumerate() {
            let files = self.chips.files(i);
            let text = room.draft.body.as_str();
            if !text.is_empty() || !files.is_empty() {
                let held = Held {
                    text,
                    code: room.draft.kept_code(),
                    at: room.send_at.filter(|_| !text.is_empty()),
                    files,
                };
                each(Spot::Room(i), held)
            }
        }
        for (key, draft) in self.threads.drafts() {
            if !draft.body.is_empty() {
                let place = Place {
                    room: key.0,
                    thread: Some(key.1.clone()),
                };
                let held = Held {
                    text: &draft.body,
                    code: draft.kept_code(),
                    at: self.timing.threads.get(key).copied(),
                    files: self.chips.files(place),
                };
                each(Spot::Thread(key.0, &key.1), held)
            }
        }
        // Threads with files and no words.
        for place in self.chips.places() {
            if let Some(root) = &place.thread
                && !self.threads.has_draft(place.room, root)
            {
                let held = Held {
                    text: "",
                    code: None,
                    at: None,
                    files: self.chips.files(place),
                };
                each(Spot::Thread(place.room, root), held)
            }
        }
        self.social.held_drafts(&mut each)
    }
    /// Puts a kept draft back: its words unless some wait there already, and
    /// before the files added since those not there.
    pub fn put_draft(&mut self, spot: Spot, kept: &Kept) {
        match spot {
            Spot::Room(i) => {
                let Some(room) = self.rooms.get_mut(i) else {
                    return;
                };
                if room.draft.body.is_empty() && !kept.text.is_empty() {
                    room.draft = Draft::put_back(&kept.text, kept.code.as_deref());
                    room.send_at = kept.at.or(room.send_at);
                }
                self.chips.restore(i, &kept.files);
                if i == self.active {
                    self.chips_moved()
                }
            }
            Spot::Thread(room, root) => {
                let key = (room, root.to_owned());
                let draft = || Draft::put_back(&kept.text, kept.code.as_deref());
                if !kept.text.is_empty()
                    && self.threads.put_draft(&key, draft)
                    && let Some(at) = kept.at
                {
                    self.timing.threads.insert(key, at);
                }
                let place = Place {
                    room,
                    thread: Some(root.to_owned()),
                };
                self.chips.restore(place, &kept.files);
                self.chips_moved()
            }
            Spot::Direct(id) => self.social.put_draft(id, kept),
        }
    }
    /// Takes over the direct drafts of `old`, the scene this one replaces.
    /// The caller verifies that both belong to the same account.
    pub fn adopt_direct_drafts(&mut self, old: &mut Self) {
        self.social.adopt_drafts(&mut old.social)
    }
    /// Says under the field that this device could not keep its words, or
    /// takes that back once they are `saved`.
    pub fn draft_saved(&mut self, spot: Spot, saved: bool) {
        match spot {
            Spot::Room(room) => {
                if let Some(at) = self.rooms.get_mut(room) {
                    at.draft.unsaved = !saved
                }
                if room == self.active {
                    self.relayout()
                }
            }
            Spot::Thread(room, root) => {
                self.threads.draft_saved((room, root.to_owned()), saved);
                self.fit_thread()
            }
            Spot::Direct(id) => self.social.draft_saved(id, saved),
        }
    }
    /// Whether words wait that this device could not keep: they are gone once
    /// the app closes.
    pub(crate) fn words_unkept(&self) -> bool {
        self.rooms.iter().any(|room| room.draft.unkept())
            || self.threads.drafts().any(|(_, draft)| draft.unkept())
            || self.social.words_unkept()
    }
    /// Whether a message waits for the server's answer.
    pub fn sending(&self) -> bool {
        self.live
            .as_ref()
            .is_some_and(|l| l.pending.iter().any(Option::is_some))
            || self.social.sending()
    }
}
