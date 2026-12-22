//! A right click on a message of the open conversation, or the menu key on
//! a part of it, raises the web's message menu as `DmChat` has it: with no
//! actions, so only saving a file and copying a picture and the words.
use super::talk::RowPart;
use super::*;
use crate::chat_ops::parts;
use crate::transcript::DmTarget;

impl ChatScene {
    /// The open menu takes every input; a right click on a message raises
    /// it. True when the event is spent.
    pub(super) fn dm_message_menu_event(&mut self, e: &Event) -> bool {
        if self.dm_menu_open() && self.message_menu_event(e) {
            return true;
        }
        let found = match e {
            Event::Secondary => self
                .pointer
                .and_then(|at| Some((at, self.dm_message_at(at.0, at.1)?))),
            Event::Key(Key::Menu) => self.dm_message_keyed(),
            _ => None,
        };
        found.is_some_and(|(at, target)| self.open_dm_menu(at, target))
    }
    /// The message whose part has the keyboard, and where its menu goes. The
    /// face and the name are outside of it.
    fn dm_message_keyed(&self) -> Option<((i32, i32), DmTarget)> {
        let Button::Row(id, part) = self.social.home.focus.as_ref()? else {
            return None;
        };
        if matches!(part, RowPart::Author(_)) {
            return None;
        }
        let (i, _) = self.private_said(id)?;
        let r = self.private_front()?.entry_rect(i);
        Some(((r.x + 24, r.y + 8), self.dm_message(id)?))
    }
    /// What the menu of the message under the pointer works on. A notice and
    /// the line with the author's name are outside of any message.
    fn dm_message_at(&self, x: i32, y: i32) -> Option<DmTarget> {
        let i = self.private_row_at(x, y)?;
        let front = self.private_front()?;
        if !front.entry_rect(i).contains(x, y) {
            return None;
        }
        // The file under the pointer, else the first, as the web's
        // `downloadTarget` picks it.
        let under = self.placed_files(i).find(|(_, r)| r.contains(x, y));
        let n = under.map_or(0, |(n, _)| n);
        self.dm_target(front.messages[i].private()?.id(), n)
    }
    /// What there is to copy and save of message `id`, its first file as
    /// from no pointer.
    pub(crate) fn dm_message(&self, id: &PrivateId) -> Option<DmTarget> {
        self.dm_target(id, 0)
    }
    /// The same with file `n`. A notice has nothing, nor has what stands in
    /// place of a message that is not open here.
    fn dm_target(&self, id: &PrivateId, n: usize) -> Option<DmTarget> {
        self.private_said(id)?;
        let p = &self.social;
        let words = &p.private_message(id)?.content;
        let picture = p.private_file(id, n).filter(|f| parts::is_picture(f));
        Some(DmTarget {
            text: (!words.trim().is_empty()).then(|| words.clone()),
            file: p.file_op(id, n, false),
            picture: picture.map(|f| {
                if parts::sealed(f) {
                    f.id.clone()
                } else {
                    format!("/assets/{}", f.id)
                }
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::social::tests::{chat, page, row_of, state, words_of};
    use stellarr_client::social::Encryption;

    /// The lists with the conversation as a plain one.
    fn off() -> State {
        let mut list = state();
        list.conversations[0].encryption = Some(Encryption {
            state: "off".into(),
            requested_by_id: None,
            enabled_at: None,
            current_epoch_id: None,
        });
        list
    }
    /// A plain conversation whose newest message carries a file.
    fn open(developer: bool) -> ChatScene {
        let mut scene = chat();
        scene.shell.developer = developer;
        scene.open_social();
        scene.take_action();
        let mut page = page(true);
        for m in &mut page.messages {
            m.encrypted = None;
            m.decrypted = false;
        }
        page.messages[5].attachments = vec![serde_json::json!({
            "id": "f1", "name": "trasa.gpx", "size": 10, "contentType": "text/plain"
        })];
        // The one before it never opened here.
        page.messages[4].encrypted = Some(Default::default());
        scene.social_result(View::Conversation(off(), "dm".into(), page));
        scene
    }
    /// The middle of the file under message `id`.
    fn file_of(scene: &ChatScene, id: &str) -> (i32, i32) {
        let (_, r) = scene.placed_files(row_of(scene, id)).next().unwrap();
        (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2)
    }
    fn right_click(scene: &mut ChatScene, (x, y): (i32, i32)) {
        scene.event(Event::Move(x, y), 0);
        scene.event(Event::Secondary, 0);
    }
    fn labels(scene: &ChatScene) -> Vec<&'static str> {
        scene
            .message_menu_nodes()
            .map(|(_, items)| items.into_iter().map(|i| i.2).collect())
            .unwrap_or_default()
    }
    fn choose(scene: &mut ChatScene, n: usize) {
        for _ in 0..n {
            scene.event(Event::Key(Key::Down), 0);
        }
        scene.event(Event::Key(Key::Enter), 0);
    }

    #[test]
    fn a_message_offers_its_file_and_its_words_and_no_actions() {
        let mut scene = open(false);
        let at = file_of(&scene, "5");
        right_click(&mut scene, at);
        assert_eq!(
            labels(&scene),
            [web!("common.download"), web!("message.action.copyText")]
        );
        choose(&mut scene, 0);
        assert!(!scene.dm_menu_open());
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::SaveFile(f))) if f.id == "f1"
        ));
        // Its words: only copying.
        let at = words_of(&scene, "3");
        right_click(&mut scene, at);
        assert_eq!(labels(&scene), [web!("message.action.copyText")]);
        choose(&mut scene, 0);
        assert_eq!(
            scene.take_action(),
            Some(Action::Copy("Znalazłem! Pamiętasz ten różowy świt?".into()))
        );
    }

    #[test]
    fn a_picture_is_copied_and_only_one_with_an_address_gives_it() {
        use stellarr_client::images::{Photo, Want};
        let attached = |page: &mut Page| {
            page.messages[5].content = "Zobacz".into();
            page.messages[5].attachments = vec![
                serde_json::json!({"id": "p1", "name": "szczyt.png", "size": 10,
                    "contentType": "image/png", "width": 200, "height": 100}),
                serde_json::json!({"id": "f1", "name": "trasa.gpx", "size": 10,
                    "contentType": "text/plain"}),
            ];
        };
        let (save, picture) = (web!("common.download"), web!("media.copyImage"));
        let (link, text) = (web!("media.copyImageLink"), web!("message.action.copyText"));
        let copy = |source: &str| {
            Some(Action::Photo(Photo {
                source: source.into(),
                want: Want::Copy,
            }))
        };
        let mut plain = open(false);
        let mut history = page(true);
        attached(&mut history);
        for m in &mut history.messages {
            (m.encrypted, m.decrypted) = (None, false);
        }
        plain.social_result(View::Conversation(off(), "dm".into(), history));
        // Over the words it is the first file, as on the web.
        for at in [file_of(&plain, "5"), words_of(&plain, "5")] {
            right_click(&mut plain, at);
            assert_eq!(labels(&plain), [save, picture, link, text]);
            plain.event(Event::Key(Key::Escape), 0);
        }
        let at = file_of(&plain, "5");
        right_click(&mut plain, at);
        choose(&mut plain, 1);
        assert_eq!(plain.take_action(), copy("/assets/p1"));
        right_click(&mut plain, at);
        choose(&mut plain, 2);
        let address = Action::CopyAddress("/assets/p1".into());
        assert_eq!(plain.take_action(), Some(address));

        let mut sealed = chat();
        sealed.open_social();
        sealed.social_result(View::Conversation(state(), "dm".into(), page(false)));
        let mut history = page(true);
        attached(&mut history);
        sealed.social_result(View::Unlocked("dm".into(), history));
        while sealed.take_action().is_some() {}
        let at = file_of(&sealed, "5");
        right_click(&mut sealed, at);
        assert_eq!(labels(&sealed), [save, picture, text]);
        choose(&mut sealed, 1);
        assert_eq!(sealed.take_action(), copy("sealed:p1"));
    }

    #[test]
    fn a_sealed_notice_has_no_menu_and_no_message_an_id_to_copy() {
        for developer in [false, true] {
            // The message that never opened here is the sealed notice, which
            // is no message of its own to copy from.
            let mut scene = open(developer);
            let at = words_of(&scene, "4");
            right_click(&mut scene, at);
            assert!(!scene.dm_menu_open(), "nothing to offer");
            // The web keeps the id of a private message to itself.
            let at = words_of(&scene, "3");
            right_click(&mut scene, at);
            assert_eq!(labels(&scene), [web!("message.action.copyText")]);
            // Escape closes the menu and leaves the conversation open.
            scene.event(Event::Key(Key::Escape), 0);
            assert!(!scene.dm_menu_open() && scene.social.conversation.is_some());
            // Nothing of it stays over the channel.
            right_click(&mut scene, at);
            assert!(scene.dm_menu_open());
            scene.social.open = false;
            let mut s = Surface::new(960, 640);
            scene.draw(&mut s);
            assert!(scene.message_menu_nodes().is_none());
        }
    }

    /// The menu key raises it on the part of a message that has the
    /// keyboard, and not on the name over it, as on the web.
    #[test]
    fn the_menu_key_raises_it_where_the_keyboard_is() {
        let mut scene = open(false);
        let on = |scene: &mut ChatScene, wanted: fn(&RowPart) -> bool| {
            let of = |b: &Button| match b {
                Button::Row(id, part) => id.text() == "5" && wanted(part),
                _ => false,
            };
            let mut controls = scene.social_buttons().into_iter();
            let (b, ..) = controls.find(|(b, ..)| of(b)).unwrap();
            scene.focus_on(b);
            scene.event(Event::Key(Key::Menu), 0);
        };
        on(&mut scene, |part| matches!(part, RowPart::Fetch(0)));
        let entries = [web!("common.download"), web!("message.action.copyText")];
        assert_eq!(labels(&scene), entries);
        scene.event(Event::Key(Key::Menu), 0);
        assert!(!scene.dm_menu_open());
        on(&mut scene, |part| matches!(part, RowPart::Author(_)));
        assert!(!scene.dm_menu_open());
    }
}
