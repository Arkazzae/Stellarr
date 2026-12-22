//! The open conversation after an outage. The hub does not repeat what it
//! said meanwhile, so the lists come once more (`View::Back`): protection
//! that changed acts as its own notice would have, and messages the page
//! lacks are read. Otherwise the conversation, what is written in it and a
//! call stay as they are, as on the web.
use super::*;

/// Whether the conversation is protected the same way. Another epoch alone
/// is no change: the next message or call reads the keys again. Nor is a
/// request, its refusal or its end where nothing was encrypted.
fn same(a: &Conversation, b: &Conversation) -> bool {
    if a.takes_plain() && b.takes_plain() {
        return a.held == b.held;
    }
    let state = |c: &Conversation| {
        let e = c.encryption.clone()?;
        Some((e.state, e.requested_by_id, e.enabled_at))
    };
    state(a) == state(b) && a.plain() == b.plain()
}

impl ChatScene {
    pub(super) fn social_back(&mut self, list: State) -> Option<String> {
        let changed = self.social.current().and_then(|c| {
            let now = list.conversations.iter().find(|n| n.id == c.id)?;
            let (id, encryption) = (c.id.clone(), now.encryption.clone());
            if !same(c, now) {
                return Some(View::Toggled(id, encryption));
            }
            let moved = now.takes_plain() && c.encryption != encryption;
            moved.then_some(View::Switched(id, encryption?))
        });
        if let Some(changed) = changed {
            self.social_view(changed);
        }
        self.social.behind = true;
        self.social_view(View::Sync(list))
    }
    /// Reads the open conversation again when the lists name a newer message
    /// than the page has. Earlier history or a security card on screen is
    /// not taken away: that waits for the next lists.
    pub(super) fn read_missed(&mut self) {
        let p = &self.social;
        if !p.behind || p.history || p.security.is_some() {
            return;
        }
        let missing = p.conversation.as_ref().and_then(|(id, page)| {
            let newest = p.current()?.last_message.as_ref()?;
            let here = page.messages.iter().any(|m| m.id == newest.id);
            (!here).then(|| id.clone())
        });
        self.social.behind = missing.is_some_and(|id| !self.quietly(Op::Read(id, None)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::social::tests::{chat, page, state};
    use stellarr_client::{social::Encryption, voice};

    /// An unlocked encrypted conversation with a draft and a call in it.
    fn calling() -> ChatScene {
        let mut scene = chat();
        scene.voice = Some(voice::fixture());
        scene.open_social();
        scene.take_action();
        scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.give_field_keys(true);
        scene.event(Event::Text("szkic".into()), 0);
        let call = scene.voice.as_mut().unwrap();
        call.call("dm", "Maja", "maja", true);
        scene.voice_update(voice::Update::Connected(1));
        scene.take_action();
        scene
    }
    fn direct(scene: &ChatScene) -> Option<&str> {
        scene.voice.as_ref().unwrap().direct()
    }
    /// The lists with `id` as the conversation's newest message.
    fn newest(id: &str) -> State {
        let mut list = state();
        let mut message = page(false).messages.pop().unwrap();
        message.id = id.into();
        list.conversations[0].last_message = Some(message);
        list
    }

    #[test]
    fn an_outage_that_changed_nothing_leaves_the_call_and_the_conversation() {
        let mut scene = calling();
        let mut list = newest("5");
        // Someone sent under another epoch meanwhile.
        let encryption = list.conversations[0].encryption.as_mut().unwrap();
        encryption.current_epoch_id = Some("next".into());
        scene.social_result(View::Back(list));
        assert_eq!(direct(&scene), Some("dm"));
        assert!(scene.social.unlocked && scene.social.notice.is_empty());
        assert_eq!(scene.social.field.body, "szkic");
        let (_, page) = scene.social.conversation.as_ref().unwrap();
        assert!(page.messages.iter().all(|m| m.decrypted));
        assert!(scene.take_action().is_none() && !scene.social.behind);
    }

    #[test]
    fn messages_an_outage_kept_back_are_read_once() {
        let mut scene = calling();
        // Another request is on its way out: the reading waits for it.
        scene.action = Some(Action::Browse);
        scene.social_result(View::Back(newest("6")));
        assert!(matches!(scene.take_action(), Some(Action::Browse)));
        scene.social_result(View::Sync(newest("6")));
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Read(id, None))) if id == "dm"
        ));
        scene.social_result(View::Sync(newest("7")));
        assert!(scene.take_action().is_none());
        // Reading it again ends no call and loses no draft.
        scene.social_result(View::Conversation(newest("6"), "dm".into(), page(false)));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert_eq!(direct(&scene), Some("dm"));
        assert_eq!(scene.social.field.body, "szkic");
    }

    #[test]
    fn a_request_made_during_an_outage_closes_nothing() {
        let list = |switch: &str| {
            let mut list = state();
            list.conversations[0].encryption = Some(Encryption {
                state: switch.into(),
                requested_by_id: (switch == "requested").then(|| "maja".into()),
                enabled_at: None,
                current_epoch_id: None,
            });
            list
        };
        let mut scene = chat();
        scene.voice = Some(voice::fixture());
        scene.open_social();
        scene.take_action();
        scene.social_result(View::Conversation(list("off"), "dm".into(), page(false)));
        scene.give_field_keys(true);
        scene.event(Event::Text("szkic".into()), 0);
        let call = scene.voice.as_mut().unwrap();
        call.call("dm", "Maja", "maja", false);
        scene.social_result(View::Back(list("requested")));
        assert_eq!(direct(&scene), Some("dm"));
        assert!(scene.social.field.body == "szkic" && scene.social.notice.is_empty());
        let now = scene.social.current().unwrap();
        assert!(now.plain() && now.encryption == list("requested").conversations[0].encryption);
    }

    #[test]
    fn protection_changed_during_an_outage_acts_as_its_notice_does() {
        let mut off = state();
        let encryption = off.conversations[0].encryption.as_mut().unwrap();
        encryption.state = "requested".into();
        // Off and on again: other keys under the same name.
        let mut again = state();
        let encryption = again.conversations[0].encryption.as_mut().unwrap();
        encryption.enabled_at = Some("2027".into());
        for list in [off, again] {
            let mut scene = calling();
            scene.social_result(View::Back(list));
            // The call goes on with the keys it has.
            assert_eq!(direct(&scene), Some("dm"));
            assert!(scene.voice.as_ref().unwrap().encrypted());
            assert!(!scene.social.unlocked && !scene.social.notice.is_empty());
            let (_, page) = scene.social.conversation.as_ref().unwrap();
            assert!(page.messages.iter().all(|m| !m.decrypted));
        }
    }
}
