use super::*;

/// Words from a person's card for a conversation that has yet to open, with
/// the conversation and the protection known when they were sent. Nothing
/// goes to another one, or in the clear to one that was encrypted.
pub(super) struct Pending {
    pub(super) peer: String,
    expected: Option<(String, bool)>,
    text: Secret,
}

impl ChatScene {
    /// Whether a message to `peer` can leave a card now.
    pub(crate) fn can_message(&self, peer: &str) -> bool {
        let p = &self.social;
        self.live.is_some()
            && self.action.is_none()
            && !p.pending
            && !p.list.blocked.iter().any(|u| u.id == peer)
            && peer != self.shell.me_id
            && (self.shell.members.iter().any(|u| u.id == peer) || p.user(peer).is_some())
    }
    /// Sends what was written on a person's card, as the web does: into
    /// their conversation, which opens for it. Another one that is open
    /// keeps its draft.
    pub(crate) fn message_from_card(&mut self, peer: String, text: String) {
        if !self.can_message(&peer) {
            return;
        }
        let p = &mut self.social;
        if let Some(c) = p.current().filter(|c| c.peer.id == peer) {
            let (id, plain) = (c.id.clone(), c.plain());
            if p.security.is_none() && p.writable() {
                self.action = p.send_from_card(peer, text).map(Action::Social);
            } else if p.code() && !plain {
                p.profile = Some(Pending {
                    peer,
                    expected: Some((id, true)),
                    text: Secret::new(text),
                });
                p.notice = waits();
            } else {
                p.card_waits(&id, &text, None);
                p.notice = unchecked();
            }
            return;
        }
        let expected = p
            .list
            .conversations
            .iter()
            .find(|c| c.peer.id == peer)
            .map(|c| (c.id.clone(), !c.plain()));
        if self.social.open {
            // The conversation opens as the list's own button opens it.
            let p = &mut self.social;
            p.confirm = None;
            p.notice = "";
            p.pending = true;
            p.hover = None;
            self.action = Some(Action::Social(Op::Open(peer.clone())));
        } else {
            self.relationship(peer.clone(), Op::Open(peer.clone()));
        }
        if self.social.open && !text.is_empty() {
            self.social.profile = Some(Pending {
                peer,
                expected,
                text: Secret::new(text),
            });
        }
    }
    /// Where the control the open card hangs off is; None once it is gone.
    pub(crate) fn social_anchor(&self) -> Option<Rect> {
        let (on, nth) = self.social.card_on.as_ref()?;
        let controls = self.social_buttons();
        let mut alike = controls.iter().filter(|(b, ..)| b == on);
        alike.nth(*nth).map(|(_, r, _)| *r).filter(|r| r.height > 0)
    }
    /// Something lies over the pointer's place: nothing under it is lit.
    pub(crate) fn social_unhover(&mut self) {
        self.social.hover = None;
        self.social.pressed = None;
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

fn waits() -> &'static str {
    tr!(
        "Odblokuj i potwierdź wysłanie.",
        "Unlock and confirm sending.",
        "Entsperren und Senden bestätigen."
    )
}
fn unchecked() -> &'static str {
    tr!(
        "Sprawdź szyfrowanie. Nie wysłano.",
        "Check encryption. Message not sent.",
        "Verschlüsselung prüfen. Nicht gesendet."
    )
}

impl Panel {
    /// A message to the open conversation that leaves its draft and files in
    /// the composer. The caller has asked whether the conversation takes
    /// one, as the composer does.
    fn send_from_card(&mut self, peer: String, text: String) -> Option<Op> {
        let conversation = self.current()?.id.clone();
        let key = stellarr_client::new_message_id();
        self.card_leaves(&conversation, &text, &key);
        self.notice = "";
        self.pending = true;
        self.transferring = false;
        self.hover = None;
        Some(if self.unlocked {
            Op::Sealed {
                files: vec![],
                conversation,
                peer,
                text,
                key,
            }
        } else {
            Op::Send {
                conversation,
                peer,
                text,
                key,
            }
        })
    }
    /// The conversation a card's words were meant for did not open: they
    /// wait there as its draft, where one is known.
    pub(super) fn card_unopened(&mut self) {
        let opens = |p: &Pending| self.current().is_none_or(|c| c.peer.id != p.peer);
        if !self.profile.as_ref().is_some_and(opens) {
            return;
        }
        let Some(pending) = self.profile.take() else {
            return;
        };
        if let Some((id, _)) = pending.expected {
            self.card_waits(&id, pending.text.reveal(), None);
        }
    }
    pub(super) fn restore_profile(&mut self, unlocked: bool) {
        let Some(mut pending) = self.profile.take() else {
            return;
        };
        let Some(c) = self.current() else { return };
        if pending.peer != c.peer.id
            || self.list.blocked.iter().any(|u| u.id == pending.peer)
            || self.security.is_some()
            || self.history
            // Unlocked, the words wait in the composer for a confirmation.
            || unlocked
                && (!self.field.body.is_empty() || !self.files.is_empty() || self.retry.is_some())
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
            self.notice = waits();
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
            let id = c.id.clone();
            self.card_waits(&id, pending.text.reveal(), None);
            self.notice = unchecked();
            return;
        }
        if unlocked {
            self.field.insert(pending.text.reveal());
        } else {
            let text = pending.text.reveal().to_owned();
            self.profile_send = self.send_from_card(pending.peer, text);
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
                held: false,
                program: None,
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
        c.give_field_keys(true);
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
        c.give_field_keys(true);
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
    fn a_message_from_the_open_conversations_card_leaves_its_draft() {
        for answered in [true, false] {
            let mut c = scene(false);
            c.social_result(View::Conversation(list(false), "dm".into(), page()));
            c.take_profile_send();
            c.social_result(View::Error("offline"));
            c.social.field = Draft::kept("draft");
            c.social.retry = None;
            c.show_card(0);
            c.take_action();
            c.event(Event::Text("aside".into()), 0);
            c.event(Event::Key(Key::Enter), 0);
            assert!(matches!(
                c.take_action(),
                Some(Action::Social(Op::Send { text, .. })) if text == "aside"
            ));
            assert_eq!(c.social.field.body, "draft");
            // One at a time: the draft waits for the answer.
            c.event(Event::Key(Key::Enter), 0);
            assert!(c.take_action().is_none());
            if answered {
                let mut sent = crate::social::tests::page(false).messages.remove(0);
                sent.channel_id = "dm".into();
                c.social_result(View::Sent(sent));
                assert_eq!(c.social.field.body, "draft");
            } else {
                c.social_result(View::Error("offline"));
                assert_eq!(c.social.field.body, "draft\naside");
            }
        }
    }
    #[test]
    fn a_card_reaches_another_conversation_than_the_open_one() {
        let both = || {
            let mut both = list(false);
            let mut other = list(false).conversations.remove(0);
            other.id = "second".into();
            other.peer.id = "zoe".into();
            both.conversations.push(other);
            both
        };
        for opens in [true, false] {
            let mut c = scene(false);
            c.social_result(View::Conversation(both(), "dm".into(), page()));
            c.take_profile_send();
            c.social_result(View::Error("offline"));
            c.social.field = Draft::kept("draft");
            c.social.retry = None;
            c.roster_members(&[
                roster::demo_member("peer".into(), "Ada".into(), true),
                roster::demo_member("zoe".into(), "Zoe".into(), true),
            ]);
            let zoe = c.shell.members.iter().position(|m| m.id == "zoe");
            c.show_card(zoe.unwrap());
            c.take_action();
            c.event(Event::Text("hello".into()), 0);
            c.event(Event::Key(Key::Enter), 0);
            assert!(matches!(
                c.take_action(),
                Some(Action::Social(Op::Open(id))) if id == "zoe"
            ));
            if opens {
                c.social_result(View::Conversation(both(), "second".into(), page()));
                assert!(matches!(
                    c.take_profile_send(),
                    Some(Op::Send { conversation, peer, text, .. })
                        if conversation == "second" && peer == "zoe" && text == "hello"
                ));
                assert!(c.social.field.body.is_empty());
            } else {
                // The words wait where they were meant to go.
                c.social_result(View::Error("offline"));
                assert_eq!(c.social.field.body, "draft");
                assert_eq!(c.social.parked_words("second"), "hello");
            }
        }
    }
    #[test]
    fn a_card_says_nothing_into_a_conversation_that_takes_no_words() {
        // Encrypted and locked: the words wait for the code, then in the
        // composer. Encrypted before, and not agreed to go on without it:
        // they stay on this side.
        for state in ["on", "requested"] {
            let mut c = scene(true);
            let mut l = list(true);
            l.conversations[0].encryption.as_mut().unwrap().state = state.into();
            l.conversations[0].held = state != "on";
            c.social_result(View::Conversation(l, "dm".into(), page()));
            c.take_profile_send();
            c.take_action();
            c.social_result(View::Error("offline"));
            c.show_card(0);
            c.take_action();
            c.event(Event::Text("aside".into()), 0);
            c.event(Event::Key(Key::Enter), 0);
            assert!(!matches!(
                c.take_action(),
                Some(Action::Social(Op::Send { .. } | Op::Sealed { .. }))
            ));
            assert!(c.take_profile_send().is_none() && !c.social.notice.is_empty());
        }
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
