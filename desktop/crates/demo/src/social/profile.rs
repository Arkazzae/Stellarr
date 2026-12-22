use super::*;

/// A card never writes to the current DM. Resolve the peer via Open first,
/// pinning any conversation and protection already known at submission.
/// The open conversation's own card leaves its text in the composer.
pub(super) struct Pending {
    pub(super) peer: String,
    expected: Option<(String, bool)>,
    text: Secret,
}

impl ChatScene {
    pub(crate) fn message_from_card(&mut self, peer: String, text: String) {
        let p = &mut self.social;
        if p.current().is_some_and(|c| c.peer.id == peer) {
            if p.editable()
                && p.security.is_none()
                && !p.pending
                && p.field.body.is_empty()
                && p.files.is_empty()
            {
                p.field.insert(&text);
            }
            return;
        }
        let p = &self.social;
        if self.live.is_none()
            || p.pending
            || p.conversation.is_some()
            || !p.field.body.is_empty()
            || !p.files.is_empty()
            || self.action.is_some()
            || p.list.blocked.iter().any(|u| u.id == peer)
            || peer == self.shell.me_id
            || (!self.shell.members.iter().any(|u| u.id == peer) && p.user(&peer).is_none())
        {
            return;
        }
        let expected = p
            .list
            .conversations
            .iter()
            .find(|c| c.peer.id == peer)
            .map(|c| (c.id.clone(), !c.plain()));
        if self.shell.members.iter().any(|u| u.id == peer) {
            self.relationship(peer.clone(), Op::Open(peer.clone()));
        } else if self.social.open {
            // Someone the friends lists know who shares no server: the
            // conversation opens as the list's own button opens it.
            let p = &mut self.social;
            p.confirm = None;
            p.notice = "";
            p.pending = true;
            p.hover = None;
            self.action = Some(Action::Social(Op::Open(peer.clone())));
        } else {
            return;
        }
        if self.social.open && !text.is_empty() {
            self.social.profile = Some(Pending {
                peer,
                expected,
                text: Secret::new(text),
            });
        }
    }

    /// The event loop takes this once, immediately after the verified Open.
    pub fn take_profile_send(&mut self) -> Option<Op> {
        self.social.profile_send.take()
    }

    pub fn clear_profile_input(&mut self) {
        if self.shell.card.take().is_some() {
            drop(Secret::new(std::mem::take(&mut self.preedit)));
        }
        self.social.profile = None;
        self.social.profile_send = None;
    }
}

impl Panel {
    pub(super) fn restore_profile(&mut self, unlocked: bool) {
        let Some(mut pending) = self.profile.take() else {
            return;
        };
        let Some(c) = self.current() else { return };
        if pending.peer != c.peer.id
            || self.list.blocked.iter().any(|u| u.id == pending.peer)
            || !self.field.body.is_empty()
            || !self.files.is_empty()
            || self.security.is_some()
            || self.history
            || self.retry.is_some()
            || pending
                .expected
                .as_ref()
                .is_some_and(|(id, protected)| *id != c.id || *protected && c.plain())
        {
            self.notice = tr!(
                "Rozmowa zmieniona. Nie wysłano.",
                "Chat changed. Message not sent.",
                "Chat geändert. Nicht gesendet."
            );
            return;
        }
        if !unlocked && self.code() {
            pending.expected = Some((c.id.clone(), true));
            self.profile = Some(pending);
            self.notice = tr!(
                "Odblokuj i potwierdź wysłanie.",
                "Unlock and confirm sending.",
                "Entsperren und Senden bestätigen."
            );
            return;
        }
        // Numbers said to differ keep the text out of a composer that is
        // not there.
        if !c.plain()
            && (!(unlocked
                && self.unlocked
                && c.encryption.as_ref().is_some_and(|e| e.state == "on"))
                || self.differs_from(c))
        {
            self.notice = tr!(
                "Sprawdź szyfrowanie. Nie wysłano.",
                "Check encryption. Message not sent.",
                "Verschlüsselung prüfen. Nicht gesendet."
            );
            return;
        }
        let conversation = c.id.clone();
        self.field.insert(pending.text.reveal());
        if !unlocked {
            let key = stellarr_client::new_message_id();
            self.retry = Some(key.clone());
            self.draft_leaves();
            self.pending = true;
            self.profile_send = Some(Op::Send {
                conversation,
                peer: pending.peer,
                text: self.field.body.clone(),
                key,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::social::{Encryption, User};

    fn peer() -> User {
        User {
            id: "peer".into(),
            ..Default::default()
        }
    }
    fn list(encrypted: bool) -> State {
        State {
            conversations: vec![Conversation {
                id: "dm".into(),
                peer: peer(),
                unread: 0,
                encryption: Some(Encryption {
                    state: if encrypted { "on" } else { "off" }.into(),
                    enabled_at: None,
                    current_epoch_id: None,
                    requested_by_id: None,
                }),
                last_message: None,
            }],
            ..Default::default()
        }
    }
    fn page() -> Page {
        Page {
            messages: vec![],
            next_cursor: None,
        }
    }
    fn scene(encrypted: bool) -> ChatScene {
        let mut c = ChatScene::connected(320, 700, "Club".into(), "Me".into(), vec!["room".into()]);
        // No account key kept here: an encrypted chat waits for the code.
        c.social.keyless = true;
        c.roster_members(&[roster::demo_member("peer".into(), "Ada".into(), true)]);
        c.rooms[0].draft.insert("channel");
        c.social_result(View::Sync(list(encrypted)));
        c.show_card(0);
        c.take_action();
        c.event(Event::Text("  secret 🐝  ".into()), 0);
        c.event(Event::Key(Key::Enter), 0);
        assert!(matches!(c.take_action(),Some(Action::Social(Op::Open(id))) if id=="peer"));
        assert_eq!(c.rooms[0].draft.body, "channel");
        assert!(c.take_profile_send().is_none());
        c
    }
    #[test]
    fn plain_profile_sends_once_and_retains_key_on_error() {
        let mut c = scene(false);
        c.social_result(View::Conversation(list(false), "dm".into(), page()));
        let Some(Op::Send {
            conversation,
            peer,
            text,
            key,
        }) = c.take_profile_send()
        else {
            panic!()
        };
        assert_eq!(
            (conversation.as_str(), peer.as_str(), text.as_str()),
            ("dm", "peer", "secret 🐝")
        );
        assert!(c.take_profile_send().is_none());
        c.social_result(View::Error("offline"));
        c.event(Event::Key(Key::Enter), 0);
        assert!(matches!(c.take_action(),Some(Action::Social(Op::Send{key:k,..}))if key==k));
    }
    #[test]
    fn profile_cannot_cross_peers_blocks_or_security_changes() {
        for i in 0..6 {
            let mut c = scene(i == 2);
            let mut state = list(false);
            match i {
                0 => state.conversations[0].peer.id = "other".into(),
                1 => state.blocked.push(peer()),
                2 => {}
                3 => {
                    c.social_result(View::AccountChanged);
                }
                4 => state.conversations[0].encryption = None,
                _ => state.conversations[0].id = "other".into(),
            }
            let id = state.conversations[0].id.clone();
            c.social_result(View::Conversation(state, id, page()));
            assert!(c.take_profile_send().is_none(), "{i}");
            assert!(c.social.field.body.is_empty());
        }
    }
    #[test]
    fn encrypted_profile_requires_unlock_and_confirmation() {
        let mut c = scene(true);
        c.social_result(View::Conversation(list(true), "dm".into(), page()));
        assert!(c.take_profile_send().is_none() && c.social.field.body.is_empty());
        // The note in place of the composer opens the unlock card.
        let unlock = c
            .social_buttons()
            .into_iter()
            .find(|b| b.0 == super::Button::Unlock)
            .unwrap()
            .1;
        crate::social::tests::click(&mut c, unlock);
        c.event(Event::Text("A".repeat(64)), 0);
        c.event(Event::Key(Key::Enter), 0);
        assert!(
            matches!(c.take_action(),Some(Action::Social(Op::Unlock(_,_,s))) if s.reveal()=="A".repeat(64))
        );
        c.social_result(View::Unlocked("dm".into(), page()));
        assert!(c.take_profile_send().is_none());
        assert_eq!(c.social.field.body, "secret 🐝");
        c.event(Event::Key(Key::Enter), 0);
        assert!(
            matches!(c.take_action(),Some(Action::Social(Op::Sealed{peer,conversation,text,..}))if peer=="peer"&&conversation=="dm"&&text=="secret 🐝")
        );
        c.social_result(View::AccountChanged);
        assert!(c.social.field.body.is_empty());
    }
    #[test]
    fn profile_text_waits_out_numbers_said_to_differ() {
        let mut c = scene(true);
        c.social.standing.insert(
            "peer".into(),
            stellarr_client::encryption::Verification::Differs,
        );
        c.social_result(View::Conversation(list(true), "dm".into(), page()));
        c.social_result(View::Unlocked("dm".into(), page()));
        assert!(c.take_profile_send().is_none() && c.social.field.body.is_empty());
        assert!(!c.social.notice.is_empty());
        // Only the lookup of the kept code leaves.
        assert_eq!(
            c.take_action(),
            Some(Action::Social(Op::Verification("peer".into())))
        );
        c.event(Event::Key(Key::Enter), 0);
        assert!(c.take_action().is_none());
    }
}
