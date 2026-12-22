//! The way back to the newest message of a conversation, as a channel has
//! it (`.tr-jump`): a round arrow while the reader is up in the history,
//! the named pill once something arrived below them, and a press takes
//! them down to the end and back to the field.
use super::*;
use crate::transcript::Origin;

impl ChatScene {
    /// Something arrived below a reader up in the history.
    pub(super) fn dm_missed(&self) -> bool {
        self.social.talk_missed()
    }
    /// The way down, 10 px over the transcript's bottom and in its middle,
    /// while the end is off screen. The send menu takes what is beside it,
    /// so it waits under that. The month over the field leaves it there.
    pub(super) fn dm_latest_rect(&self) -> Option<Rect> {
        if self.social.talk_at_end() || !self.talk_reachable() {
            return None;
        }
        let view = self.private_front()?.view;
        let r = self.jump_place(view, self.dm_missed());
        (view.height >= r.height + 10 && view.width >= r.width).then_some(r)
    }
    pub(super) fn paint_dm_latest(&self, s: &mut Surface) {
        let Some(r) = self.dm_latest_rect() else {
            return;
        };
        let p = &self.social;
        let lit = p.hover.as_ref() == Some(&Button::Latest);
        let focused = p.home.focus.as_ref() == Some(&Button::Latest);
        self.paint_jump(s, r, Origin::Private, self.dm_missed(), (lit, focused));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::social::tests::{chat, page, person, row_of, state};
    use stellarr_client::social::Encryption;

    /// A plain conversation long enough to scroll.
    fn open() -> ChatScene {
        let mut scene = chat();
        scene.open_social();
        scene.take_action();
        let mut list = state();
        list.conversations[0].encryption = Some(Encryption {
            state: "off".into(),
            requested_by_id: None,
            enabled_at: None,
            current_epoch_id: None,
        });
        let mut page = page(true);
        page.messages = (0..30)
            .map(|i| Message {
                id: format!("m{i}"),
                content: format!("Wiadomość numer {i}"),
                created_at: format!("2026-12-19T18:{i:02}:00Z"),
                ..arrival("")
            })
            .collect();
        scene.social_result(View::Conversation(list, "dm".into(), page));
        scene
    }
    /// A message from the other person, as the live connection brings it.
    fn arrival(id: &str) -> Message {
        Message {
            id: id.into(),
            channel_id: "dm".into(),
            author: person("maja"),
            content: "Jesteś?".into(),
            created_at: "2026-12-19T19:00:00Z".into(),
            encrypted: None,
            decrypted: false,
            system: None,
            attachments: vec![],
        }
    }
    /// The wheel over the transcript, where it scrolls the history.
    fn wheel(scene: &mut ChatScene, delta: i64) {
        let area = scene.social_area();
        scene.event(Event::Move(area.x + 100, room::HEAD + 100), 0);
        scene.event(Event::Scroll(delta), 0);
    }
    fn press(scene: &mut ChatScene, r: Rect) {
        let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
        for e in [Event::Move(x, y), Event::Down, Event::Up] {
            scene.event(e, 0);
        }
    }

    #[test]
    fn the_way_down_shows_up_in_the_history_and_names_what_arrived() {
        let mut scene = open();
        assert_eq!(scene.dm_latest_rect(), None, "at the end");
        wheel(&mut scene, -200);
        assert!(!scene.social.talk_at_end());
        let arrow = scene.dm_latest_rect().unwrap();
        assert_eq!((arrow.width, arrow.height), (34, 34));
        assert!(!scene.dm_missed());
        // Something arrives below: the reader stays where they were and
        // the arrow becomes the named pill.
        let stands = |scene: &ChatScene| {
            let front = scene.private_front().unwrap();
            front.row_y(row_of(scene, "m20"))
        };
        let stood = stands(&scene);
        // It is read at once, as the web reads the open conversation
        // wherever its reader is.
        assert_eq!(scene.incoming(arrival("m30")), Some("dm".into()));
        assert_eq!(stands(&scene), stood);
        assert!(scene.dm_missed());
        let pill = scene.dm_latest_rect().unwrap();
        assert_eq!(pill.height, 30);
        assert!(pill.width > 34);
        // The press goes down to the end and back to the field.
        press(&mut scene, pill);
        assert!(scene.social.talk_at_end());
        assert_eq!(scene.dm_latest_rect(), None);
        assert!(scene.social.home.focus.is_none());
        // Up again later: nothing new is missed.
        wheel(&mut scene, -200);
        assert!(!scene.dm_missed());
        // Scrolling back to the end puts it away too.
        wheel(&mut scene, 2000);
        assert_eq!(scene.dm_latest_rect(), None);
    }

    #[test]
    fn the_way_down_stays_beside_the_month_and_is_pressed_there() {
        let mut scene = open();
        scene.resize(1280, 640);
        wheel(&mut scene, -200);
        let arrow = scene.dm_latest_rect().unwrap();
        scene.open_dm_when();
        assert!(scene.social.later.when.is_some(), "the time popover");
        assert_eq!(scene.dm_latest_rect(), Some(arrow));
        // The keyboard is in the month, and a reader is given only that.
        let mut list = scene.social_buttons().into_iter();
        assert!(list.all(|(b, ..)| b != Button::Latest));
        // It lights up there, and nothing does under the month.
        let card = scene.dm_when_card().unwrap().frame;
        assert!(card.intersection(arrow).is_none());
        for (over, lit) in [
            (Some(arrow), true),
            (Some(card), false),
            (Some(arrow), true),
            (None, false),
        ] {
            let on = |r: Rect| Event::Move(r.x + 4, r.y + 4);
            scene.event(over.map_or(Event::Leave, on), 0);
            assert_eq!(scene.social.hover == Some(Button::Latest), lit);
        }
        // One press puts the month away and goes down.
        press(&mut scene, arrow);
        assert!(scene.social.later.when.is_none());
        assert!(scene.social.talk_at_end());
        assert!(!scene.typing(), "the keyboard leaves with the arrow");
    }

    #[test]
    fn what_arrives_under_a_layer_is_read_as_on_the_web() {
        let mut scene = open();
        scene.social.home.drawer = true;
        assert_eq!(scene.incoming(arrival("m30")), Some("dm".into()));
        scene.social.home.drawer = false;
        scene.social.security = Some(Security::Unlock);
        assert_eq!(scene.incoming(arrival("m31")), Some("dm".into()));
        scene.social.security = None;
        scene.gallery(vec![("/a.png".into(), "a".into())], "/a.png");
        assert!(scene.images.gallery.is_some());
        assert_eq!(scene.incoming(arrival("m32")), Some("dm".into()));
    }

    #[test]
    fn what_arrives_unseen_stays_unread() {
        // Another conversation's message raises its count instead.
        let mut scene = open();
        let mut elsewhere = arrival("x1");
        elsewhere.channel_id = "other".into();
        assert_eq!(scene.incoming(elsewhere), None);
        // A closed panel shows nothing.
        scene.social.open = false;
        assert_eq!(scene.incoming(arrival("m30")), None);
    }

    #[test]
    fn counts_of_private_messages_follow_the_web() {
        let line = |id: &str, kind: &str| Message {
            channel_id: "other".into(),
            system: Some([("kind", kind)].into_iter().collect()),
            ..arrival(id)
        };
        let mut scene = open();
        let mut other = state().conversations.remove(0);
        (other.id, other.unread) = ("other".into(), 0);
        scene.social.list.conversations.push(other);
        let count = |scene: &ChatScene| {
            let mut all = scene.social.list.conversations.iter();
            all.find(|c| c.id == "other").unwrap().unread
        };
        let first = |scene: &ChatScene| scene.social.list.conversations[0].id.clone();
        // Someone's keys are not news: no count, and no move to the top.
        scene.incoming(line("k1", "device_added"));
        scene.incoming(line("k2", "keys_reset"));
        assert_eq!((count(&scene), first(&scene)), (0, "dm".into()));
        // Of the other lines, only a request that waits for an answer counts.
        scene.incoming(line("k3", "encryption_enabled"));
        assert_eq!((count(&scene), first(&scene)), (0, "other".into()));
        scene.incoming(line("k4", "encryption_requested"));
        assert_eq!(count(&scene), 1);
    }

    #[test]
    fn your_own_messages_show_once_from_any_device() {
        let mut scene = open();
        scene.me_id("leon".into());
        let own = |id: &str| Message {
            author: person("leon"),
            ..arrival(id)
        };
        let shown = |scene: &ChatScene, id: &str| {
            let page = &scene.social.conversation.as_ref().unwrap().1;
            page.messages.iter().filter(|m| m.id == id).count()
        };
        let unread = |scene: &ChatScene| scene.social.list.conversations[0].unread;
        let before = unread(&scene);
        // Written on another device: there at once, with nothing to mark as
        // read, and once however often it is told.
        for _ in 0..2 {
            assert_eq!(scene.incoming(own("phone")), None);
            assert_eq!(shown(&scene, "phone"), 1);
        }
        // Sent from here, its echo comes before or after the answer.
        scene.social_result(View::Sent(own("late")));
        scene.incoming(own("late"));
        scene.incoming(own("early"));
        scene.social_result(View::Sent(own("early")));
        assert_eq!((shown(&scene, "late"), shown(&scene, "early")), (1, 1));
        assert_eq!(unread(&scene), before);
        // With the side shut it is still yours, so it counts for nobody.
        scene.social.open = false;
        scene.incoming(own("away"));
        assert_eq!((shown(&scene, "away"), unread(&scene)), (1, before));
    }

    #[test]
    fn a_list_older_than_the_receipt_leaves_the_open_conversation_read() {
        let mut scene = open();
        assert_eq!(scene.incoming(arrival("m30")), Some("dm".into()));
        let late = |newest: &str| {
            let mut list = state();
            list.conversations[0].unread = 1;
            list.conversations[0].last_message = Some(arrival(newest));
            View::Sync(list)
        };
        assert_eq!(scene.social_result(late("m30")), Some("dm".into()));
        assert_eq!(scene.direct_unread(), 0);
        // What is not on screen yet stays unread.
        assert_eq!(scene.social_result(late("m31")), None);
        assert_eq!(scene.direct_unread(), 1);
    }

    #[test]
    fn a_reader_at_the_end_follows_it_and_sees_no_pill() {
        let mut scene = open();
        assert_eq!(scene.incoming(arrival("m30")), Some("dm".into()));
        assert!(scene.social.talk_at_end());
        assert_eq!(scene.dm_latest_rect(), None);
        assert!(!scene.dm_missed());
    }
}
