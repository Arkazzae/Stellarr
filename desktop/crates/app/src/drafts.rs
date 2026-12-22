//! Keeps what waits in the fields between servers and runs, as the web does:
//! after each turn the scene's words and files are compared with those kept on
//! this device (`stellarr_client::drafts`), and what changed is saved or
//! deleted.
//! A new scene of the same account gets back what was written there before.
use std::collections::{HashMap, HashSet};
use stellarr_client::drafts::{self, Draft, News, Place};
use stellarr_demo::ChatScene;
use stellarr_demo::drafts::Spot;

/// The server and the channels a scene shows, which its places are told by.
#[derive(Clone, Copy)]
pub struct Rooms<'a> {
    pub server: &'a str,
    pub ids: &'a [String],
}
impl Rooms<'_> {
    fn place(self, spot: Spot) -> Option<Place> {
        let (i, thread) = match spot {
            Spot::Room(i) => (i, None),
            Spot::Thread(i, root) => (i, Some(root.to_owned())),
            Spot::Direct(id) => return Some(Place::Direct(id.to_owned())),
        };
        Some(Place::Channel {
            server: self.server.to_owned(),
            channel: self.ids.get(i)?.clone(),
            thread,
        })
    }
    /// Where `place` is on this scene, if it shows it.
    pub fn spot(self, place: &Place) -> Option<Spot<'_>> {
        match place {
            Place::Direct(id) => Some(Spot::Direct(id)),
            Place::Channel {
                server,
                channel,
                thread,
            } => {
                let i = self.ids.iter().position(|id| id == channel)?;
                (server == self.server).then_some(match thread {
                    Some(root) => Spot::Thread(i, root),
                    None => Spot::Room(i),
                })
            }
        }
    }
}

/// What to save, or none to delete what is kept there.
pub type Change = (Place, Option<Draft>);

/// A sign-in's ticket, its account and the drafts kept for it.
type Kept = (u64, String, Vec<(Place, Draft)>);

/// The drafts of the account signed in, as this device keeps them.
#[derive(Default)]
pub struct Mirror {
    /// Tickets up to this one belong to earlier sign-ins.
    since: u64,
    /// The account on screen, once there is one.
    user: String,
    /// What the keeper read for an account not on screen yet.
    kept: Option<Kept>,
    /// What saves are sent under. Without one they wait in `known`.
    ticket: Option<u64>,
    known: HashMap<Place, Draft>,
    /// The places the scene held a draft at when last compared. Only these
    /// can lose theirs: another server's are not on screen to be missed.
    here: HashSet<Place>,
}

impl Mirror {
    /// For a sign-in about to start: nothing of an earlier one reaches it.
    pub fn fresh() -> Self {
        Self {
            since: drafts::latest(),
            ..Self::default()
        }
    }
    pub fn ticket(&self) -> Option<u64> {
        self.ticket
    }

    /// Takes the keeper's word, and returns the place whose draft it could
    /// not save, or could again, if that is what it says.
    pub fn hear(&mut self, news: News) -> Option<(Place, bool)> {
        match news {
            News::Kept {
                ticket,
                user,
                drafts,
            } => {
                if ticket > self.since {
                    self.kept = Some((ticket, user, drafts))
                }
                None
            }
            News::Unsaved(place) => Some((place, false)),
            News::Saved(place) => Some((place, true)),
            News::Lost(server) => {
                let lost = |place: &Place| matches!(place, Place::Channel { server: s, .. } if *s == server);
                self.known.retain(|place, _| !lost(place));
                self.here.retain(|place| !lost(place));
                None
            }
        }
    }

    /// `chat`, a new scene, replaces the one compared so far.
    pub fn replaced(&mut self, user: &str) {
        self.here.clear();
        if self.user != user {
            self.known.clear();
            self.ticket = None;
            self.user = user.to_owned();
        }
    }

    /// Puts what is kept for places the scene has just got in their fields,
    /// where words written meanwhile stay, and says what to save.
    pub fn fill(&mut self, chat: &mut ChatScene, rooms: Rooms) -> Vec<Change> {
        let mut early = vec![];
        if let Some((ticket, _, drafts)) = self.kept.take_if(|(_, user, _)| *user == self.user) {
            // The scene is looked at again with what was kept: what was
            // written before the device answered is newer and stays.
            let written = std::mem::replace(&mut self.known, drafts.into_iter().collect());
            self.here.clear();
            for (place, draft) in written {
                if rooms.spot(&place).is_none() {
                    early.push((place.clone(), Some(draft.clone())));
                    self.known.insert(place, draft);
                }
            }
            self.ticket = Some(ticket);
        }
        for (place, draft) in &self.known {
            if !self.here.contains(place)
                && let Some(spot) = rooms.spot(place)
            {
                chat.put_draft(spot, draft);
                self.here.insert(place.clone());
            }
        }
        early.extend(self.compare(chat, rooms));
        early
    }

    /// What changed in the scene's fields since the last look.
    pub fn compare(&mut self, chat: &ChatScene, rooms: Rooms) -> Vec<Change> {
        let mut changes = vec![];
        let mut held = HashSet::new();
        chat.held_drafts(|spot, words| {
            let Some(place) = rooms.place(spot) else {
                return;
            };
            let same = self.known.get(&place).is_some_and(|kept| {
                *kept.text == words.text
                    && kept.code.as_deref() == words.code
                    && kept.at == words.at
                    && (kept.files.iter().map(|f| &f.id)).eq(words.files.iter().map(|f| &f.id))
            });
            if !same {
                let draft = Draft {
                    text: words.text.to_owned().into(),
                    code: words.code.map(str::to_owned),
                    at: words.at,
                    files: words.files.into_iter().cloned().collect(),
                };
                self.known.insert(place.clone(), draft.clone());
                changes.push((place.clone(), Some(draft)));
            }
            held.insert(place);
        });
        for gone in self.here.difference(&held) {
            self.known.remove(gone);
            changes.push((gone.clone(), None));
        }
        self.here = held;
        changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_demo::Event;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|id| id.to_string()).collect()
    }
    /// With the caret in the open channel's field.
    fn scene(channels: &[String]) -> ChatScene {
        let (server, me) = ("Serwer".into(), "Ja".into());
        let mut chat = ChatScene::connected(1280, 800, server, me, channels.to_vec());
        for press in [Event::Move(640, 750), Event::Down, Event::Up] {
            chat.event(press, 0);
        }
        chat
    }
    fn channel(server: &str, channel: &str) -> Place {
        Place::Channel {
            server: server.into(),
            channel: channel.into(),
            thread: None,
        }
    }
    fn draft(text: &str) -> Draft {
        Draft {
            text: text.to_owned().into(),
            ..Draft::default()
        }
    }
    fn kept(ticket: u64, user: &str, drafts: &[(Place, &str)]) -> News {
        News::Kept {
            ticket,
            user: user.into(),
            drafts: drafts
                .iter()
                .map(|(place, text)| (place.clone(), draft(text)))
                .collect(),
        }
    }
    fn held(chat: &ChatScene) -> Vec<String> {
        let mut all = vec![];
        chat.held_drafts(|spot, words| all.push(format!("{spot:?} {}", words.text)));
        all.sort();
        all
    }
    fn mirror(user: &str) -> Mirror {
        let mut mirror = Mirror::default();
        mirror.replaced(user);
        mirror
    }

    #[test]
    fn edits_are_saved_once_and_an_emptied_field_is_deleted() {
        let ids = ids(&["a", "b"]);
        let rooms = Rooms {
            server: "s",
            ids: &ids,
        };
        let mut chat = scene(&ids);
        let mut mirror = mirror("ja");
        mirror.hear(kept(1, "ja", &[]));
        assert!(mirror.fill(&mut chat, rooms).is_empty());
        assert_eq!(mirror.ticket(), Some(1));
        chat.event(Event::Text("raz".into()), 0);
        let saved = [(channel("s", "a"), Some(draft("raz")))];
        assert_eq!(mirror.compare(&chat, rooms), saved);
        assert!(mirror.compare(&chat, rooms).is_empty());
        for _ in 0..3 {
            chat.event(Event::Key(stellarr_demo::Key::Backspace), 0);
        }
        assert_eq!(mirror.compare(&chat, rooms), [(channel("s", "a"), None)]);
        assert!(mirror.compare(&chat, rooms).is_empty());
    }

    #[test]
    fn files_are_saved_once_and_wait_on_another_server() {
        let (s, t) = (ids(&["a"]), ids(&["x"]));
        let first = Rooms {
            server: "s",
            ids: &s,
        };
        let other = Rooms {
            server: "t",
            ids: &t,
        };
        let mut chat = scene(&s);
        let mut mirror = mirror("ja");
        mirror.hear(kept(1, "ja", &[]));
        mirror.fill(&mut chat, first);
        chat.event(Event::Drop("a.png".into()), 0);
        chat.event(Event::Drop("b.png".into()), 0);
        let saved = mirror.compare(&chat, first);
        let [(place, Some(draft))] = saved.as_slice() else {
            panic!("{saved:?}")
        };
        assert_eq!(*place, channel("s", "a"));
        assert!(draft.text.is_empty() && draft.files.len() == 2);
        assert!(mirror.compare(&chat, first).is_empty());
        // Elsewhere nothing asks to clear them first, and they stay kept.
        let mut next = scene(&t);
        mirror.replaced("ja");
        assert!(mirror.fill(&mut next, other).is_empty());
        assert!(held(&next).is_empty());
        let mut back = scene(&s);
        mirror.replaced("ja");
        assert!(mirror.fill(&mut back, first).is_empty());
        back.held_drafts(|_, waiting| {
            let ids = |files: &[&stellarr_client::chat_ops::uploads::Waiting]| {
                files.iter().map(|f| f.id.clone()).collect::<Vec<_>>()
            };
            assert_eq!(
                ids(&waiting.files),
                ids(&draft.files.iter().collect::<Vec<_>>())
            );
        });
        assert_eq!(held(&back), ["Room(0) "]);
        // They go up only when asked to.
        assert!(back.take_uploads().is_empty());
    }

    #[test]
    fn kept_files_join_words_written_before_the_device_answers() {
        let ids = ids(&["a"]);
        let rooms = Rooms {
            server: "s",
            ids: &ids,
        };
        let mut chat = scene(&ids);
        let mut mirror = mirror("ja");
        mirror.fill(&mut chat, rooms);
        chat.event(Event::Text("nowe".into()), 0);
        mirror.compare(&chat, rooms);
        let source = stellarr_client::chat_ops::uploads::Source::Path("a.png".into());
        let old = Draft {
            files: vec![source.into()],
            ..draft("stare")
        };
        mirror.hear(News::Kept {
            ticket: 1,
            user: "ja".into(),
            drafts: vec![(channel("s", "a"), old.clone())],
        });
        let both = Draft {
            files: old.files,
            ..draft("nowe")
        };
        let saved = [(channel("s", "a"), Some(both))];
        assert_eq!(mirror.fill(&mut chat, rooms), saved);
    }

    #[test]
    fn a_server_switch_brings_the_drafts_of_each_server_back() {
        let (s, t) = (ids(&["a", "b"]), ids(&["x"]));
        let first = Rooms {
            server: "s",
            ids: &s,
        };
        let other = Rooms {
            server: "t",
            ids: &t,
        };
        let mut mirror = mirror("ja");
        let mut chat = scene(&s);
        mirror.hear(kept(
            1,
            "ja",
            &[
                (channel("s", "b"), "stary"),
                (channel("t", "x"), "tam"),
                (channel("s", "ukryty"), "czeka"),
                (Place::Direct("dm".into()), "do Mai"),
            ],
        ));
        assert!(mirror.fill(&mut chat, first).is_empty());
        chat.event(Event::Text("nowy".into()), 0);
        assert_eq!(mirror.compare(&chat, first).len(), 1);
        let mine = ["Direct(\"dm\") do Mai", "Room(0) nowy", "Room(1) stary"];
        assert_eq!(held(&chat), mine);
        // The other server: nothing of the first one is taken for deleted.
        let mut next = scene(&t);
        next.adopt_direct_drafts(&mut chat);
        mirror.replaced("ja");
        assert!(mirror.fill(&mut next, other).is_empty());
        assert_eq!(held(&next), ["Direct(\"dm\") do Mai", "Room(0) tam"]);
        assert!(mirror.compare(&next, other).is_empty());
        // Back again, in another order and with the hidden channel shown.
        let s = ids(&["ukryty", "b", "a"]);
        let first = Rooms {
            server: "s",
            ids: &s,
        };
        let mut back = scene(&s);
        back.adopt_direct_drafts(&mut next);
        mirror.replaced("ja");
        assert!(mirror.fill(&mut back, first).is_empty());
        assert_eq!(
            held(&back),
            [
                "Direct(\"dm\") do Mai",
                "Room(0) czeka",
                "Room(1) stary",
                "Room(2) nowy"
            ]
        );
    }

    #[test]
    fn words_written_before_the_device_answers_win() {
        let ids = ids(&["a", "b"]);
        let rooms = Rooms {
            server: "s",
            ids: &ids,
        };
        let mut chat = scene(&ids);
        let mut mirror = mirror("ja");
        assert!(mirror.fill(&mut chat, rooms).is_empty());
        chat.event(Event::Text("nowe".into()), 0);
        mirror.compare(&chat, rooms);
        assert_eq!(mirror.ticket(), None);
        mirror.hear(kept(
            1,
            "ja",
            &[(channel("s", "a"), "stare"), (channel("s", "b"), "inne")],
        ));
        // Only now is there someone to save them.
        let saved = [(channel("s", "a"), Some(draft("nowe")))];
        assert_eq!(mirror.fill(&mut chat, rooms), saved);
        assert_eq!(held(&chat), ["Room(0) nowe", "Room(1) inne"]);
    }

    #[test]
    fn nothing_kept_for_someone_else_or_an_earlier_sign_in_is_shown() {
        let ids = ids(&["a"]);
        let rooms = Rooms {
            server: "s",
            ids: &ids,
        };
        let mut chat = scene(&ids);
        let mut mirror = Mirror {
            since: 1,
            ..mirror("ja")
        };
        let mine = [(channel("s", "a"), "cudze")];
        mirror.hear(kept(1, "ja", &mine));
        assert!(mirror.fill(&mut chat, rooms).is_empty() && held(&chat).is_empty());
        mirror.hear(kept(2, "ona", &mine));
        assert!(mirror.fill(&mut chat, rooms).is_empty() && held(&chat).is_empty());
        assert_eq!(mirror.ticket(), None);
        // Nor does what was written under one account pass to the next.
        chat.event(Event::Text("moje".into()), 0);
        mirror.compare(&chat, rooms);
        let mut next = scene(&ids);
        mirror.replaced("ona");
        assert!(mirror.fill(&mut next, rooms).is_empty());
        assert_eq!(held(&next), ["Room(0) cudze"]);
    }

    #[test]
    fn a_lost_server_is_forgotten_and_a_failed_save_names_its_place() {
        let ids = ids(&["a"]);
        let rooms = Rooms {
            server: "t",
            ids: &ids,
        };
        let mut chat = scene(&ids);
        let mut mirror = mirror("ja");
        mirror.hear(kept(1, "ja", &[(channel("s", "a"), "tam")]));
        mirror.fill(&mut chat, rooms);
        assert_eq!(mirror.hear(News::Lost("s".into())), None);
        // Invited there again, the person finds an empty field.
        let mut next = scene(&ids);
        mirror.replaced("ja");
        let again = Rooms {
            server: "s",
            ids: &ids,
        };
        mirror.fill(&mut next, again);
        assert!(held(&next).is_empty());
        let place = channel("s", "a");
        let told = mirror.hear(News::Unsaved(place.clone()));
        assert_eq!(told, Some((place, false)));
    }
}
