//! Opening the place a click outside the window asked for: a system notice,
//! or the call's own card. It goes there from wherever the person is, an
//! open conversation's draft kept for it, and stays put only while they are
//! in the middle of something.
use super::*;

/// Where a click on a notice leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Follow {
    /// A text channel of the open server, by its place.
    Channel(usize),
    /// A private conversation, by its ID.
    Direct(String),
    /// An event of the open server, by its ID.
    Event(String),
    /// The server that holds the place, by its own place in the rail.
    Server(usize),
}

impl ChatScene {
    /// A dialog, a security step or a request on its way is the person's to
    /// finish: a click elsewhere on the desktop neither closes nor drops it.
    fn follow_waits(&self) -> bool {
        self.action.is_some()
            || self.shell.card.is_some()
            || self.tools.is_open()
            || self.sheet.open
            || self.appearance.open
            || self.gallery_open()
            || self.social.open
                && (self.social.busy()
                    || self.social.transferring
                    || self.social.security.is_some()
                    || self.social.friends.ask.is_some())
    }
    /// Goes to a notice's place, or without one to the conversation that
    /// rings. The request to send, None when it stays or is there already.
    pub fn follow_alert(&mut self, to: Option<Follow>) -> Option<Action> {
        if self.follow_waits() {
            return None;
        }
        let to = match to {
            Some(to) => to,
            None => Follow::Direct(self.ringing_channel()?.to_owned()),
        };
        match to {
            Follow::Direct(id) => {
                let open = self.social.conversation.as_ref();
                if self.social.open && open.is_some_and(|(open, _)| *open == id) {
                    return None;
                }
                let read = Op::Read(id, None);
                self.open_social();
                self.social.friends.asked = vec![read.clone()];
                self.action = Some(Action::Social(read));
            }
            Follow::Channel(i) => {
                if self.live.is_none() || i >= self.rooms.len() {
                    return None;
                }
                self.leave_direct();
                stellarr_ui::text::clear_cache();
                self.focus.focused = Some(Control::Channel(i));
                self.activate(Control::Channel(i));
            }
            Follow::Server(i) => {
                if i >= self.shell.servers.len() {
                    return None;
                }
                self.leave_direct();
                self.activate(Control::Server(i));
            }
            Follow::Event(id) => {
                self.leave_direct();
                self.open_event(id);
            }
        }
        self.relayout();
        self.take_action()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{chat, state};
    use super::*;
    use stellarr_client::chat_ops::{
        Op as Chat,
        agenda::{Request, events::Action as Calendar},
    };

    fn direct(id: &str) -> Follow {
        Follow::Direct(id.into())
    }
    fn read(id: &str) -> Option<Action> {
        Some(Action::Social(Op::Read(id.into(), None)))
    }
    /// One of two plain conversations arrives.
    fn arrive(scene: &mut ChatScene, id: &str) {
        let plain = |id: &str| {
            let mut c = state().conversations.remove(0);
            c.id = id.into();
            c.encryption = Some(stellarr_client::social::Encryption {
                state: "off".into(),
                requested_by_id: None,
                enabled_at: None,
                current_epoch_id: None,
            });
            c
        };
        let list = State {
            conversations: vec![plain("dm"), plain("dm2")],
            ..state()
        };
        let empty = Page {
            messages: vec![],
            next_cursor: None,
        };
        scene.social_result(View::Conversation(list, id.into(), empty));
    }
    /// A conversation, open and with words begun in it.
    fn writing() -> ChatScene {
        let mut scene = chat();
        scene.shell.servers = vec!["Klub".into(), "Praca".into()];
        assert_eq!(scene.follow_alert(Some(direct("dm"))), read("dm"));
        arrive(&mut scene, "dm");
        scene.event(Event::Text("w sobotę o".into()), 0);
        assert_eq!(scene.social.field.body, "w sobotę o");
        scene
    }

    #[test]
    fn a_notice_opens_its_place_and_keeps_the_open_conversations_draft() {
        let event = Follow::Event("spotkanie".into());
        for to in [Follow::Channel(1), Follow::Server(1), event, direct("dm2")] {
            let mut scene = writing();
            let asked = scene.follow_alert(Some(to.clone()));
            match to {
                Follow::Channel(i) => {
                    assert_eq!(asked, Some(Action::Select(i)));
                    assert!(scene.alert_channel_open(i));
                }
                Follow::Server(i) => assert_eq!(asked, Some(Action::Server(i))),
                Follow::Event(id) => {
                    let get = Chat::Agenda(Request::Calendar(Calendar::Get(id)));
                    assert_eq!(asked, Some(Action::Chat(0, get)));
                    assert!(!scene.social.open && scene.tools.is_open());
                    scene.tools = Default::default();
                }
                Follow::Direct(id) => {
                    assert_eq!(asked, read(&id));
                    arrive(&mut scene, &id);
                    assert_eq!(scene.social.field.body, "");
                }
            }
            // Back in the conversation the words are there.
            scene.action = None;
            assert_eq!(scene.follow_alert(Some(direct("dm"))), read("dm"));
            arrive(&mut scene, "dm");
            assert_eq!(scene.social.field.body, "w sobotę o");
        }
    }

    #[test]
    fn a_notice_for_what_is_on_screen_or_gone_changes_nothing() {
        let mut scene = writing();
        for to in [direct("dm"), Follow::Channel(9), Follow::Server(9)] {
            assert_eq!(scene.follow_alert(Some(to)), None);
            assert!(scene.social.open);
            assert_eq!(scene.social.field.body, "w sobotę o");
        }
        // Without a place it is the conversation that rings; none does.
        assert_eq!(scene.follow_alert(None), None);
    }

    /// What a click on a notice never ends. An open conversation alone is
    /// not on this list.
    #[test]
    fn a_notice_waits_for_what_the_person_is_in_the_middle_of() {
        type Middle = (&'static str, fn(&mut ChatScene));
        let middles: [Middle; 10] = [
            ("a request about to leave", |s| {
                s.action = Some(Action::Logout)
            }),
            ("a person's card", |s| {
                s.shell.members = vec![Default::default()];
                s.show_profile(0, Rect::new(0, 0, 1, 1));
                s.action = None;
            }),
            ("a dialog", |s| {
                s.open_events(None);
                s.action = None;
            }),
            ("the server's settings", |s| s.sheet.open = true),
            ("the settings", |s| s.appearance.open = true),
            ("the gallery", |s| {
                s.gallery(vec![("/a.png".into(), "a".into())], "/a.png");
                s.action = None;
            }),
            ("an answer that is awaited", |s| s.social.pending = true),
            ("a file on its way", |s| s.social.transferring = true),
            ("a security step", |s| {
                s.social.security = Some(Security::Unlock)
            }),
            ("a question about a friend", |s| {
                s.social.friends.ask = Some(Op::Remove("maja".into()))
            }),
        ];
        for (middle, enter) in middles {
            let event = Follow::Event("spotkanie".into());
            for to in [Follow::Channel(1), Follow::Server(1), event, direct("dm2")] {
                let mut scene = writing();
                enter(&mut scene);
                let waiting = scene.action.is_some();
                assert_eq!(scene.follow_alert(Some(to)), None, "{middle}");
                assert_eq!(scene.action.is_some(), waiting, "{middle}");
                assert!(scene.social.open, "{middle}");
                assert_eq!(scene.social.field.body, "w sobotę o", "{middle}");
            }
        }
    }
}
