//! A draft per conversation, as the web keeps one: leaving a conversation
//! puts its words and files aside, and opening it brings them back. They
//! stay in memory; the web seals its drafts on the device, and this client
//! writes no draft of any kind to disk.
use super::*;

/// A conversation's draft while another one, or none, is open: its words,
/// its files, the key its send goes out with again, the time it was given
/// to go out at, and whether it was written in a plain conversation.
pub(super) struct Parked {
    field: Draft,
    files: Vec<std::path::PathBuf>,
    retry: Option<String>,
    at: Option<stellarr_client::chat_ops::agenda::clock::Timestamp>,
    plain: bool,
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
        let plain = self.current().is_some_and(Conversation::plain);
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
                    plain,
                },
            );
        }
    }
    /// Brings back the open conversation's draft once its field takes text:
    /// an encrypted conversation's waits until it is unlocked. A draft
    /// written under other protection than the conversation has now goes,
    /// as a change of protection takes the open field's.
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
        let plain = self.current().is_some_and(Conversation::plain);
        if let Some(mut parked) = self.parked.remove(&id) {
            if parked.plain != plain {
                drop(Secret::new(std::mem::take(&mut parked.field.body)));
                return;
            }
            self.field = parked.field;
            self.files = parked.files;
            self.retry = parked.retry;
            self.later.at = parked.at;
        }
    }
    /// Forgets the kept drafts of the conversations `gone` picks, their
    /// words wiped as a secret's are.
    pub(super) fn drop_dm_drafts(&mut self, gone: impl Fn(&str) -> bool) {
        self.parked.retain(|id, parked| {
            let keep = !gone(id.as_str());
            if !keep {
                drop(Secret::new(std::mem::take(&mut parked.field.body)));
            }
            keep
        });
    }
    /// Forgets the kept drafts of every conversation not known to be plain.
    pub(super) fn drop_sealed_dm_drafts(&mut self) {
        let plain: Vec<String> = self
            .list
            .conversations
            .iter()
            .filter(|c| c.plain())
            .map(|c| c.id.clone())
            .collect();
        self.drop_dm_drafts(|id| !plain.iter().any(|c| c == id));
    }
    /// A send that went out after its conversation was left: what was put
    /// aside there, with the send's key, was that message.
    pub(super) fn sent_from_parked(&mut self, conversation: &str) {
        if self
            .parked
            .get(conversation)
            .is_some_and(|d| d.retry.is_some())
            && let Some(sent) = self.parked.remove(conversation)
        {
            self.delivered.extend(sent.files);
        }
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
        // Its keys changing takes the words with them, as the open field's,
        // and a plain conversation's draft stays.
        scene.event(Event::Text(" dalej".into()), 0);
        open(&mut scene, "a");
        scene.event(Event::Text("jawne".into()), 0);
        open(&mut scene, "b");
        scene.social_result(View::Changed("dm".into(), None));
        assert!(!scene.social.parked.contains_key("dm"));
        assert!(scene.social.parked.contains_key("a"));
        // Keys locking under an open encrypted conversation take every
        // encrypted draft kept aside.
        scene.social_result(View::Conversation(three(), "dm".into(), page(false)));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.event(Event::Text("znowu".into()), 0);
        open(&mut scene, "b");
        scene.social_result(View::Conversation(three(), "dm".into(), page(false)));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert_eq!(scene.social.field.body, "znowu");
        scene.social_result(View::AccountChanged);
        assert!(scene.social.field.body.is_empty());
        assert!(!scene.social.parked.contains_key("dm"));
        assert!(scene.social.parked.contains_key("a"));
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
        assert!(scene.rooms[0].draft.body.is_empty() && scene.rooms[0].messages.is_empty());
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
