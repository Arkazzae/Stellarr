//! A draft per conversation, as the web keeps one: leaving a conversation
//! puts its words and files aside, and opening it brings them back. A change
//! of protection, new account keys or a conversation gone from the list
//! leaves them, as on the web. The app keeps the words between runs, sealed
//! (`stellarr_client::drafts`); the files stay in memory.
use super::*;
use crate::drafts::{Held, Spot};
use stellarr_client::chat_ops::agenda::clock::Timestamp;

/// A conversation's draft while another one, or none, is open: its words,
/// its files, the key its send goes out with again and the time it was given
/// to go out at.
#[derive(Default)]
pub(super) struct Parked {
    field: Draft,
    files: Vec<std::path::PathBuf>,
    retry: Option<String>,
    at: Option<Timestamp>,
}

impl Panel {
    /// Puts the open conversation's draft aside under its id before another
    /// view replaces it. What a security card's field holds is a code or a
    /// password, never a draft, and is not kept.
    pub(super) fn park_dm_draft(&mut self) {
        let Some(id) = self.conversation.as_ref().map(|(id, _)| id.clone()) else {
            return;
        };
        if self.backup_input() {
            return;
        }
        let field = std::mem::take(&mut self.field);
        let files = std::mem::take(&mut self.files);
        let retry = self.retry.take();
        let at = self.later.at.take();
        if !field.body.is_empty() || !files.is_empty() || at.is_some() {
            self.parked.insert(
                id,
                Parked {
                    field,
                    files,
                    retry,
                    at,
                },
            );
        }
    }
    /// Brings back the open conversation's draft once its field takes text:
    /// an encrypted conversation's waits until it is unlocked.
    pub(super) fn resume_dm_draft(&mut self) {
        let Some(id) = self.conversation.as_ref().map(|(id, _)| id.clone()) else {
            return;
        };
        if self.security.is_some()
            || !self.editable()
            || !self.field.body.is_empty()
            || !self.files.is_empty()
        {
            return;
        }
        if let Some(parked) = self.parked.remove(&id) {
            self.field = parked.field;
            self.files = parked.files;
            self.retry = parked.retry;
            self.later.at = parked.at;
        }
    }
    /// A send that went out after its conversation was left or locked: what
    /// was put aside there, with the send's key, was that message.
    pub(super) fn sent_from_parked(&mut self, conversation: &str) {
        self.used_from_parked(conversation, |d| d.retry.is_some())
    }
    /// The same for a message kept by the server for later: what was put
    /// aside with a time.
    pub(super) fn queued_from_parked(&mut self, conversation: &str) {
        self.used_from_parked(conversation, |d| d.at.is_some())
    }
    fn used_from_parked(&mut self, conversation: &str, went: impl Fn(&Parked) -> bool) {
        if self.parked.get(conversation).is_some_and(went)
            && let Some(sent) = self.parked.remove(conversation)
        {
            self.delivered.extend(sent.files);
        }
    }

    /// The words waiting in every conversation, the open one's field
    /// included unless it holds a code.
    pub(crate) fn held_drafts<'a>(&'a self, each: &mut impl FnMut(Spot<'a>, Held<'a>)) {
        let mut tell = |id: &'a str, field: &'a Draft, at| {
            if !field.body.is_empty() {
                let held = Held {
                    text: &field.body,
                    code: None,
                    at,
                };
                each(Spot::Direct(id), held)
            }
        };
        let open = self.conversation.as_ref().map(|(id, _)| id.as_str());
        let open = open.filter(|_| !self.backup_input() && !self.field.body.is_empty());
        for (id, parked) in &self.parked {
            if Some(id.as_str()) != open {
                tell(id, &parked.field, parked.at)
            }
        }
        if let Some(id) = open {
            tell(id, &self.field, self.later.at)
        }
    }
    /// Puts a kept draft in its conversation, unless words wait there.
    pub(crate) fn put_draft(&mut self, id: &str, text: &str, at: Option<Timestamp>) {
        let open = self
            .conversation
            .as_ref()
            .is_some_and(|(open, _)| open == id);
        if open && !self.backup_input() {
            if !self.field.body.is_empty() {
                return;
            }
            if self.security.is_none() && self.editable() {
                self.field = Draft::kept(text);
                self.later.at = at.or(self.later.at);
                self.retry = None;
                return;
            }
        }
        let parked = self.parked.entry(id.to_owned()).or_default();
        if parked.field.body.is_empty() {
            parked.field = Draft::kept(text);
            parked.at = at.or(parked.at);
            parked.retry = None;
        }
    }
    /// Takes over the drafts of `old`, the scene of the same account that
    /// this one replaces.
    pub(crate) fn adopt_drafts(&mut self, old: &mut Self) {
        old.park_dm_draft();
        self.parked.extend(old.parked.drain());
        self.delivered.append(&mut old.delivered);
    }
    /// Says `msg` in the open conversation, if it is `id`.
    pub(crate) fn draft_notice(&mut self, id: &str, msg: &'static str) {
        if self
            .conversation
            .as_ref()
            .is_some_and(|(open, _)| open == id)
            && self.security.is_none()
        {
            self.notice = msg;
        }
    }
    /// Whether a message of the open conversation waits for its answer.
    pub(crate) fn sending(&self) -> bool {
        self.pending && self.retry.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{chat, click, page, person, state};
    use super::*;
    use std::path::PathBuf;
    use stellarr_client::social::Encryption;

    fn plain(id: &str, peer: &str) -> Conversation {
        Conversation {
            id: id.into(),
            peer: person(peer),
            unread: 0,
            encryption: Some(Encryption {
                state: "off".into(),
                requested_by_id: None,
                enabled_at: None,
                current_epoch_id: None,
            }),
            last_message: None,
        }
    }
    /// The encrypted conversation of `state()` and two plain ones.
    fn three() -> State {
        let mut list = state();
        list.conversations.push(plain("a", "leon"));
        list.conversations.push(plain("b", "ola"));
        list
    }
    fn open(scene: &mut ChatScene, id: &str) {
        let empty = Page {
            messages: vec![],
            next_cursor: None,
        };
        scene.social_result(View::Conversation(three(), id.into(), empty));
    }
    fn social(scene: &mut ChatScene) {
        scene.open_social();
        scene.take_action();
        scene.social_result(View::List(three()));
    }

    #[test]
    fn each_conversation_keeps_its_own_draft_and_files() {
        let mut scene = chat();
        social(&mut scene);
        open(&mut scene, "a");
        scene.event(Event::Text("do Leona".into()), 0);
        scene.event(Event::Drop("mapa.png".into()), 0);
        // Another conversation opens from the list with the draft there:
        // nothing asks to clear it first.
        assert!(scene.side_width() > 0);
        let other = scene
            .social_buttons()
            .into_iter()
            .find(|(b, ..)| *b == Button::Run(Op::Read("b".into(), None)))
            .unwrap()
            .1;
        click(&mut scene, other);
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Read("b".into(), None)))
        );
        assert_eq!(scene.social.notice, "");
        open(&mut scene, "b");
        assert!(scene.social.field.body.is_empty() && scene.social.files.is_empty());
        scene.event(Event::Text("do Oli".into()), 0);
        open(&mut scene, "a");
        assert_eq!(scene.social.field.body, "do Leona");
        assert_eq!(scene.social.files, [PathBuf::from("mapa.png")]);
        // The same conversation read again, and a trip through the list,
        // bring it back as it was.
        open(&mut scene, "a");
        assert_eq!(scene.social.field.body, "do Leona");
        scene.social_result(View::List(three()));
        assert!(scene.social.field.body.is_empty() && scene.social.files.is_empty());
        open(&mut scene, "b");
        assert_eq!(scene.social.field.body, "do Oli");
        // So do the server side and the panel opened again.
        assert!(scene.navigate(&Button::ExitRail));
        assert!(!scene.social.open);
        social(&mut scene);
        open(&mut scene, "b");
        assert_eq!(scene.social.field.body, "do Oli");
        // A sent message leaves nothing behind.
        scene.event(Event::Key(Key::Enter), 0);
        let Some(Action::Social(Op::Send { text, .. })) = scene.take_action() else {
            panic!("no send")
        };
        assert_eq!(text, "do Oli");
        let mut sent = page(true).messages.remove(0);
        sent.channel_id = "b".into();
        scene.social_result(View::Sent(sent));
        open(&mut scene, "a");
        open(&mut scene, "b");
        assert!(scene.social.field.body.is_empty());
    }

    #[test]
    fn an_encrypted_draft_waits_for_the_unlock_and_never_meets_the_code() {
        let mut scene = chat();
        social(&mut scene);
        scene.social_result(View::Conversation(three(), "dm".into(), page(false)));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.event(Event::Text("tajne".into()), 0);
        open(&mut scene, "a");
        assert!(scene.social.field.body.is_empty());
        // Back there, the conversation is locked and its field empty: the
        // card's field takes the code alone.
        scene.social_result(View::Conversation(three(), "dm".into(), page(false)));
        assert!(scene.social.field.body.is_empty());
        scene.social.security = Some(Security::Unlock);
        scene.event(Event::Text("KOD".into()), 0);
        assert_eq!(scene.social.field.body, "KOD");
        // A view arriving under the card never keeps the code as a draft.
        scene.social_result(View::List(three()));
        assert!(
            scene
                .social
                .parked
                .values()
                .all(|d| !d.field.body.contains("KOD"))
        );
        scene.social_result(View::Conversation(three(), "dm".into(), page(false)));
        assert!(scene.social.field.body.is_empty());
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert_eq!(scene.social.field.body, "tajne");
    }

    /// The words held for each conversation, sorted.
    fn held(scene: &ChatScene) -> Vec<(String, String)> {
        let mut all = vec![];
        scene.held_drafts(|spot, words| {
            let Spot::Direct(id) = spot else {
                panic!("{spot:?}")
            };
            all.push((id.to_owned(), words.text.to_owned()));
        });
        all.sort();
        all
    }
    fn pair(id: &str, text: &str) -> (String, String) {
        (id.into(), text.into())
    }

    #[test]
    fn protection_and_keys_changing_leave_every_draft_as_on_the_web() {
        let mut scene = chat();
        social(&mut scene);
        open(&mut scene, "a");
        scene.event(Event::Text("jawne".into()), 0);
        scene.social_result(View::Conversation(three(), "dm".into(), page(false)));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.event(Event::Text("tajne".into()), 0);
        let all = [pair("a", "jawne"), pair("dm", "tajne")];
        assert_eq!(held(&scene), all);
        // Locked again, the field is empty and the words wait for the unlock.
        scene.social_result(View::AccountChanged);
        assert!(scene.social.field.body.is_empty());
        assert_eq!(held(&scene), all);
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert_eq!(scene.social.field.body, "tajne");
        // Protection switched off: the words are in the plain field.
        let mut off = three().conversations[0].encryption.clone().unwrap();
        off.state = "off".into();
        off.current_epoch_id = None;
        scene.social_result(View::Changed("dm".into(), Some(off)));
        assert_eq!(held(&scene), all);
        // A conversation gone from the list keeps its draft for its return.
        let mut without = three();
        without.conversations.retain(|c| c.id != "dm");
        scene.social_result(View::Sync(without));
        assert!(scene.social.conversation.is_none() && scene.social.field.body.is_empty());
        assert_eq!(held(&scene), all);
    }

    #[test]
    fn codes_and_passwords_are_never_held_as_drafts() {
        for (security, typed) in [
            (Security::Unlock, "KOD"),
            (Security::Renew, "KOD"),
            (Security::History, "KOD"),
            (Security::Password("t".into()), "haslo"),
        ] {
            for end in 0..5 {
                let mut scene = chat();
                social(&mut scene);
                scene.social_result(View::Conversation(three(), "dm".into(), page(false)));
                scene.put_draft(Spot::Direct("dm"), "tajne", None, None);
                scene.social.security = Some(match &security {
                    Security::Unlock => Security::Unlock,
                    Security::Renew => Security::Renew,
                    Security::History => Security::History,
                    _ => Security::Password("t".into()),
                });
                scene.event(Event::Text(typed.into()), 0);
                assert_eq!(scene.social.field.body, typed);
                let kept = [pair("dm", "tajne")];
                assert_eq!(held(&scene), kept);
                // A draft arriving from the disk leaves the code alone.
                scene.put_draft(Spot::Direct("dm"), "stare", None, None);
                assert_eq!(scene.social.field.body, typed);
                match end {
                    0 => drop(scene.social_result(View::AccountChanged)),
                    1 => drop(scene.social_result(View::Changed("dm".into(), None))),
                    2 => drop(scene.social_result(View::Sync(State::default()))),
                    3 => drop(scene.social_result(View::List(three()))),
                    _ => scene.open_social(),
                }
                assert_eq!(held(&scene), kept, "{end}");
                assert!(!scene.social.field.body.contains(typed), "{end}");
                // Nor does another account's scene, or the next one, get it.
                let mut next = chat();
                next.adopt_direct_drafts(&mut scene);
                assert_eq!(held(&next), kept);
                assert!(next.social.field.body.is_empty());
            }
        }
    }

    #[test]
    fn a_message_confirmed_after_its_conversation_was_left_takes_its_draft() {
        use stellarr_client::chat_ops::agenda::clock;
        for (planned, away) in [(false, 0), (false, 1), (true, 0), (true, 1)] {
            let mut scene = chat();
            social(&mut scene);
            open(&mut scene, "a");
            scene.event(Event::Text("raz".into()), 0);
            if planned {
                let at = clock::Timestamp::now().as_millisecond() + 86_400_000;
                scene.social.later.at = clock::Timestamp::from_millisecond(at).ok();
            }
            scene.event(Event::Key(Key::Enter), 0);
            match (planned, scene.take_action()) {
                (false, Some(Action::Social(Op::Send { .. })))
                | (true, Some(Action::Social(Op::Plan(..)))) => {}
                (_, other) => panic!("{other:?}"),
            }
            assert_eq!(held(&scene), [pair("a", "raz")]);
            if away == 0 {
                open(&mut scene, "b");
            } else {
                scene.navigate(&Button::ExitRail);
                assert!(!scene.social.open);
            }
            scene.social_result(if planned {
                View::Queued("a".into())
            } else {
                let mut sent = page(true).messages.remove(0);
                sent.channel_id = "a".into();
                View::Sent(sent)
            });
            assert!(held(&scene).is_empty(), "{planned} {away}");
        }
    }

    #[test]
    fn a_kept_draft_never_replaces_what_is_written_now() {
        let mut scene = chat();
        social(&mut scene);
        open(&mut scene, "a");
        scene.event(Event::Text("nowe".into()), 0);
        scene.put_draft(Spot::Direct("a"), "stare", None, None);
        scene.put_draft(Spot::Direct("b"), "do Oli", None, None);
        assert_eq!(scene.social.field.body, "nowe");
        assert_eq!(held(&scene), [pair("a", "nowe"), pair("b", "do Oli")]);
        // An empty open field takes the words at once.
        open(&mut scene, "b");
        assert_eq!(scene.social.field.body, "do Oli");
        scene.event(Event::Text("!".into()), 0);
        assert_eq!(held(&scene)[1], pair("b", "do Oli!"));
    }

    #[test]
    fn a_lost_channel_leaves_the_drafts_the_dialog_and_the_call() {
        use crate::chat_ops::sheet::{Pane, Scope};
        use std::sync::Arc;
        use stellarr_client::chat_ops::{
            Op, ResultView,
            admin::{Request, Room, order::Layout},
        };
        let layout = |rooms: &[(&str, &str)]| {
            Arc::new(Layout {
                rooms: rooms
                    .iter()
                    .map(|(id, kind)| Room {
                        id: (*id).into(),
                        kind: (*kind).into(),
                        name: (*id).into(),
                        section_id: None,
                        topic: String::new(),
                        user_limit: 0,
                    })
                    .collect(),
                sections: vec![],
            })
        };
        let ids = ["ogólny".to_owned(), "podróże".to_owned()];
        let mut scene = chat();
        scene.composer_permissions(vec!["administrator".into()]);
        scene.voice = Some(stellarr_client::voice::fixture());
        scene.navigation(
            layout(&[
                ("ogólny", "text"),
                ("podróże", "text"),
                ("Przy ognisku", "voice"),
            ]),
            &ids,
        );
        // A direct draft waits while the server side shows.
        social(&mut scene);
        open(&mut scene, "a");
        scene.event(Event::Text("do Leona".into()), 0);
        assert!(scene.navigate(&Button::ExitRail));
        // A draft in each room, a call and the server's settings.
        scene.rooms[0].draft.body = "w ogólnym".into();
        scene.rooms[1].draft.body = "w podróżach".into();
        scene.voice.as_mut().unwrap().current = Some(0);
        assert!(scene.open_server_settings(Pane::Overview));
        let read = Action::Chat(0, Op::Admin(Request::Sheet));
        let mut sent = vec![];
        while let Some(action) = scene.take_action() {
            sent.push(action);
        }
        assert!(sent.contains(&read));
        // Another admin deletes the open room.
        scene.navigation(
            layout(&[("podróże", "text"), ("Przy ognisku", "voice")]),
            &ids,
        );
        assert_eq!(scene.active, 1);
        assert_eq!(scene.take_action(), Some(Action::Select(1)));
        // The settings' read went through the lost room and is answered
        // there; the sheet reads again through the room shown now.
        scene.chat_result(0, ResultView::Error("Brak dostępu do kanału."));
        assert_eq!(
            scene.take_action(),
            Some(Action::Chat(1, Op::Admin(Request::Sheet)))
        );
        // The lost room's words wait for it to come back.
        assert_eq!(scene.rooms[0].draft.body, "w ogólnym");
        assert!(scene.rooms[0].messages.is_empty());
        assert_eq!(scene.rooms[1].draft.body, "w podróżach");
        assert_eq!(scene.voice.as_ref().unwrap().current, Some(0));
        assert!(matches!(
            scene.sheet_target(),
            Some((Scope::Server, Pane::Overview, ..))
        ));
        // The direct conversation comes back with its draft.
        scene.close_server_settings();
        social(&mut scene);
        open(&mut scene, "a");
        assert_eq!(scene.social.field.body, "do Leona");
    }
}
