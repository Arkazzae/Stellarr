//! What waits in the fields, for the app to keep between servers and runs
//! (`stellarr_client::drafts`): the words of every channel, thread and
//! conversation, with their code language and their time.
use super::*;
use composer::chips::Place;
use stellarr_client::chat_ops::agenda::clock::Timestamp;

/// Where words wait: a channel by its index, a thread by its channel's and
/// its first message, a direct conversation by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot<'a> {
    Room(usize),
    Thread(usize, &'a str),
    Direct(&'a str),
}

/// The words waiting there. As on the web, a field without words keeps
/// neither its language nor its time.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Held<'a> {
    pub text: &'a str,
    pub code: Option<&'static str>,
    pub at: Option<Timestamp>,
}

impl ChatScene {
    /// Tells `each` of every field that holds words. A field that takes a
    /// recovery code, a PIN or a password holds none.
    pub fn held_drafts<'a>(&'a self, mut each: impl FnMut(Spot<'a>, Held<'a>)) {
        for (i, room) in self.rooms.iter().enumerate() {
            if !room.draft.body.is_empty() {
                let held = Held {
                    text: &room.draft.body,
                    code: room.language(),
                    at: room.send_at,
                };
                each(Spot::Room(i), held)
            }
        }
        for (key, draft) in self.threads.drafts() {
            if !draft.body.is_empty() {
                let held = Held {
                    text: &draft.body,
                    code: None,
                    at: self.timing.threads.get(key).copied(),
                };
                each(Spot::Thread(key.0, &key.1), held)
            }
        }
        self.social.held_drafts(&mut each)
    }
    /// Puts a kept draft back, unless words wait there already.
    pub fn put_draft(&mut self, spot: Spot, text: &str, code: Option<&str>, at: Option<Timestamp>) {
        match spot {
            Spot::Room(i) => {
                let Some(room) = self.rooms.get_mut(i) else {
                    return;
                };
                if !room.draft.body.is_empty() {
                    return;
                }
                room.draft = Draft::kept(text);
                room.code = code.map(|lang| {
                    let known = code::LANGUAGES.iter().position(|l| *l == lang);
                    known.unwrap_or_default()
                });
                room.send_at = at.or(room.send_at);
                if i == self.active {
                    self.relayout()
                }
            }
            Spot::Thread(i, root) => {
                let key = (i, root.to_owned());
                if !self.threads.put_draft(&key, text) {
                    return;
                }
                if let Some(at) = at {
                    self.timing.threads.insert(key, at);
                }
                self.fit_thread()
            }
            Spot::Direct(id) => self.social.put_draft(id, text, at),
        }
    }
    /// Takes over the direct drafts of `old`, the scene this one replaces.
    /// The caller verifies that both belong to the same account.
    pub fn adopt_direct_drafts(&mut self, old: &mut Self) {
        self.social.adopt_drafts(&mut old.social)
    }
    /// Says under the field that this device could not keep its words.
    pub fn draft_unsaved(&mut self, spot: Spot) {
        let failed = web!("pwa.draftFailed");
        match spot {
            Spot::Room(room) if room == self.active => self.notice(failed),
            Spot::Room(_) => {}
            Spot::Thread(room, root) => {
                let open = self.panel.thread_place() == Some((room, root));
                if open {
                    let place = Place {
                        room,
                        thread: Some(root.to_owned()),
                    };
                    self.field_notice(&place, failed)
                }
            }
            Spot::Direct(id) => self.social.draft_notice(id, failed),
        }
    }
    /// Whether a message waits for the server's answer.
    pub fn sending(&self) -> bool {
        self.live
            .as_ref()
            .is_some_and(|l| l.pending.iter().any(Option::is_some))
            || self.social.sending()
    }
}
