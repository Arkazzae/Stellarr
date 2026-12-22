//! A right click on a message of the open conversation raises the web's
//! message menu as `DmChat` has it: with no actions, so only saving the file
//! under the pointer and copying the words.
use super::*;
use crate::transcript::DmTarget;

impl ChatScene {
    /// The open menu takes every input; a right click on a message raises
    /// it. True when the event is spent.
    pub(super) fn dm_message_menu_event(&mut self, e: &Event) -> bool {
        if self.dm_menu_open() && self.message_menu_event(e) {
            return true;
        }
        if !matches!(e, Event::Secondary) {
            return false;
        }
        let Some((x, y)) = self.pointer else {
            return false;
        };
        let Some(target) = self.dm_message_at(x, y) else {
            return false;
        };
        self.open_dm_menu((x, y), target)
    }
    /// What the menu of the message under the pointer works on. A notice and
    /// the line with the author's name are outside of any message.
    fn dm_message_at(&self, x: i32, y: i32) -> Option<DmTarget> {
        let i = self.private_row_at(x, y)?;
        let front = self.private_front()?;
        let row = &front.messages[i];
        if row.notice().is_some() || !front.entry_rect(i).contains(x, y) {
            return None;
        }
        let (p, id) = (&self.social, row.private()?.id());
        let words = &p.private_message(id)?.content;
        let file = self.placed_files(i).find(|(_, r)| r.contains(x, y));
        Some(DmTarget {
            text: (!words.trim().is_empty()).then(|| words.clone()),
            file: file.and_then(|(n, _)| p.file_op(id, n, false)),
        })
    }
    /// Saves a file as the button on its card does.
    pub(crate) fn run_dm_file(&mut self, op: Op) {
        let button = Button::Run(op);
        self.social.hover = Some(button.clone());
        self.social.pressed = Some(button);
        self.social_event(Event::Up);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::social::tests::{chat, page, row_of, state, words_of};
    use stellarr_client::social::Encryption;

    /// A plain conversation whose newest message carries a file.
    fn open(developer: bool) -> ChatScene {
        let mut scene = chat();
        scene.shell.developer = developer;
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
        for m in &mut page.messages {
            m.encrypted = None;
            m.decrypted = false;
        }
        page.messages[5].attachments = vec![serde_json::json!({
            "id": "f1", "name": "trasa.gpx", "size": 10, "contentType": "text/plain"
        })];
        // The one before it never opened here.
        page.messages[4].encrypted = Some(Default::default());
        scene.social_result(View::Conversation(list, "dm".into(), page));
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
}
