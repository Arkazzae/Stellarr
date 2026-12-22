//! The commands of a conversation's field: the list behind its plus and
//! after a slash, a command being told its arguments, and the phone's sheet
//! are the channel composer's own (`suggestions`). Here they find this field,
//! what it may do, and whether something lies over it.
use super::*;
use stellarr_client::chat_ops::agenda::clock::Timestamp;

impl ChatScene {
    /// The conversation whose message is being written. A step's field takes
    /// a code or a password, so no command is ever looked for in that.
    pub(crate) fn talk_desk(&self) -> Option<&str> {
        let (id, _) = self.social.conversation.as_ref()?;
        self.dm_composing().then_some(id.as_str())
    }
    pub(crate) fn talk_draft(&self) -> &Draft {
        &self.social.field
    }
    /// Writes the draft for a command. Other words than those sent last are
    /// another message.
    pub(crate) fn talk_write(&mut self, draft: Draft) {
        let p = &mut self.social;
        if p.field.body != draft.body {
            p.draft_changed();
        }
        p.field = draft;
    }
    /// The field's box, and the plus in it.
    pub(crate) fn talk_box(&self) -> (Rect, Rect) {
        let a = self.social_area();
        let row = self.dm_row(a.x, a.width);
        (row.frame, row.lead)
    }
    /// Beside a call the row is the phone's at any window's width.
    pub(crate) fn talk_narrow(&self) -> bool {
        self.chat_open()
    }
    /// Nothing lies over the conversation or its field.
    pub(super) fn talk_clear(&self) -> bool {
        let p = &self.social;
        p.later.when.is_none()
            && p.later.menu.is_none()
            && p.friends.ask.is_none()
            && p.friends.menu.is_none()
            && !self.dm_menu_open()
            && !self.dm_sheet_open()
            && !self.floating()
            && !self.rail_only()
    }
    /// What is typed goes to the message.
    pub(crate) fn talk_keys(&self) -> bool {
        let home = &self.social.home;
        self.field_has_keys()
            && !home.find
            && !self.grid_has_keys()
            && matches!(home.focus, None | Some(Button::Input))
            && self.talk_clear()
    }
    pub(crate) fn enter_talk(&mut self) {
        self.give_field_keys(true);
        let p = &mut self.social;
        p.home.find = false;
        p.home.focus = None;
        p.hover = None;
        p.pressed = None;
    }
    /// The pointer, unless something else is under it: a ringing call's card
    /// and the dock's panel stand over the lists, though not over the sheet.
    pub(crate) fn talk_pointer(&self) -> Option<(i32, i32)> {
        let (x, y) = self.social.home.mouse.filter(|_| self.talk_clear())?;
        let on = |(_, r, _): &(Button, Rect, &str)| r.contains(x, y);
        let over = self.field_pop_covers(x, y)
            || !self.sheet_open()
                && (self.banner_controls().iter().any(on) || self.dm_pop_controls().iter().any(on));
        (!over).then_some((x, y))
    }
    /// The sheet, the command in the field or the list takes an input before
    /// the conversation does.
    pub(super) fn talk_command_event(&mut self, event: &Event) -> bool {
        let pointing = matches!(
            event,
            Event::Move(..) | Event::Down | Event::Up | Event::Secondary | Event::Scroll(_)
        );
        let elsewhere = self.social.home.mouse.is_some() && self.talk_pointer().is_none();
        if !self.talk_clear() || pointing && elsewhere {
            return false;
        }
        // Nothing here counts time from an input.
        self.command_event(event, 0)
    }
    /// Whether the message takes files, and why it takes none now.
    pub(crate) fn talk_files(&self) -> Option<Result<(), &'static str>> {
        let p = &self.social;
        p.current().filter(|c| p.can_call(c))?;
        Some(
            if p.files.len() >= stellarr_client::social::MAX_ATTACHMENTS {
                Err(web!("composer.attachmentLimit"))
            } else if p.pending {
                Err(web!("composer.sending"))
            } else {
                Ok(())
            },
        )
    }
    /// The time a command gave for the message, or the popover to choose it.
    pub(crate) fn talk_schedule(&mut self, at: Option<Timestamp>) {
        match at {
            Some(at) => self.social.later.at = Some(at),
            None => self.open_dm_when(),
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::composer::{dm_plain, dm_press};
    use super::super::tests::{chat, page, state};
    use super::*;
    use crate::accessibility::Snapshot;
    use accesskit::HasPopup;

    fn write(scene: &mut ChatScene, text: &str) {
        scene.event(Event::Text(text.into()), 0);
    }
    fn key(scene: &mut ChatScene, key: Key) {
        scene.event(Event::Key(key), 0);
    }
    /// What a reader is offered: the rows of the list, or the sheet's.
    fn offered(scene: &ChatScene) -> Vec<String> {
        let tree = Snapshot::new(1., None, Some(scene));
        let rows = tree.items.iter().filter(|i| {
            use crate::accessibility::Target::{CommandSheet, Suggestion};
            use crate::suggestions::Stop::Entry;
            matches!(i.target(), Suggestion(_) | CommandSheet(Entry(_)))
        });
        rows.map(|i| i.node.label().unwrap().to_owned()).collect()
    }
    /// Whether what is offered are these commands, in this order.
    fn offers(scene: &ChatScene, names: &[&str]) -> bool {
        let rows = offered(scene);
        rows.len() == names.len() && rows.iter().zip(names).all(|(row, name)| row.contains(name))
    }
    /// The plus, then `/zaplanuj` by a reader's click: it waits for a time.
    pub(in crate::social) fn begin_schedule(scene: &mut ChatScene) {
        dm_press(scene, Button::Browse);
        let tree = Snapshot::new(1., None, Some(&*scene));
        let named = |label: &str| label.starts_with("/zaplanuj");
        let mut rows = tree.items.iter();
        let row = rows.find(|i| i.node.label().is_some_and(named)).unwrap();
        assert!(row.focus(None, Some(&mut *scene)));
        key(scene, Key::Enter);
        assert!(scene.commanding());
    }
    /// The encrypted conversation of `state()`, unlocked.
    fn sealed() -> ChatScene {
        let mut scene = chat();
        scene.open_social();
        scene.take_action();
        scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.give_field_keys(true);
        scene.take_action();
        scene
    }

    #[test]
    fn a_conversation_offers_what_the_web_does_there() {
        crate::language::sign_in(crate::language::Locale::Pl);
        let mut scene = dm_plain(1280, 800);
        dm_press(&mut scene, Button::Browse);
        assert!(offers(&scene, &["/plik", "/zaplanuj", "/kod", "/spoiler"]));
        // The plus again puts them away, and Escape does.
        dm_press(&mut scene, Button::Browse);
        assert!(offered(&scene).is_empty());
        write(&mut scene, "/sp");
        assert!(offers(&scene, &["/spoiler"]));
        // Enter takes the row and sends nothing.
        key(&mut scene, Key::Enter);
        assert!(scene.commanding() && scene.take_action().is_none());
        write(&mut scene, "Kto zabił");
        key(&mut scene, Key::Enter);
        assert_eq!(scene.social.field.body, "||Kto zabił|| ");
        // "@" names nobody else here.
        write(&mut scene, "@L");
        assert!(offered(&scene).is_empty());
        // An encrypted message cannot wait on the server for its time.
        let mut scene = sealed();
        dm_press(&mut scene, Button::Browse);
        assert!(offers(&scene, &["/plik", "/kod", "/spoiler"]));
        key(&mut scene, Key::Enter);
        assert_eq!(scene.take_action(), Some(Action::Browse));
    }

    #[test]
    fn a_time_typed_after_the_command_is_the_messages() {
        crate::language::sign_in(crate::language::Locale::Pl);
        let mut scene = dm_plain(1280, 800);
        write(&mut scene, "/zaplanuj ");
        assert!(scene.commanding());
        write(&mut scene, "jutro 9:00");
        key(&mut scene, Key::Enter);
        assert!(!scene.commanding() && scene.social.later.at.is_some());
        // Without one the popover asks for it.
        let mut scene = dm_plain(1280, 800);
        write(&mut scene, "/zaplanuj ");
        key(&mut scene, Key::Enter);
        assert!(scene.dm_when().is_some());
    }

    /// The field of a step's card is not a message's.
    #[test]
    fn a_code_or_a_password_is_never_a_command() {
        let steps: [fn() -> Security; 3] = [
            || Security::Unlock,
            || Security::History,
            || Security::Reset(Secret::new("code".into()), "ticket".into(), true),
        ];
        for step in steps {
            let mut scene = sealed();
            write(&mut scene, "/");
            assert!(!offered(&scene).is_empty());
            scene.social.field = Draft::default();
            scene.social.security = Some(step());
            for typed in ["/", "plik", " "] {
                write(&mut scene, typed);
                assert!(!scene.suggesting() && !scene.commanding());
            }
            scene.open_commands();
            assert!(!scene.plus_open());
            assert_eq!(scene.social.field.body, "/plik ");
        }
    }

    /// The message that was on its way arrives while a command is told its
    /// time: its words are gone, and the ones written after it stay.
    #[test]
    fn a_command_brings_no_sent_words_back() {
        crate::language::sign_in(crate::language::Locale::Pl);
        for (after, left) in [("", ""), (" druga", "druga")] {
            for run in [false, true] {
                let mut scene = dm_plain(1280, 800);
                write(&mut scene, "pierwsza");
                key(&mut scene, Key::Enter);
                assert!(scene.sending());
                write(&mut scene, after);
                begin_schedule(&mut scene);
                let mut sent = page(true).messages.remove(0);
                sent.channel_id = "dm".into();
                scene.social_result(View::Sent(sent));
                assert!(scene.commanding());
                key(&mut scene, if run { Key::Enter } else { Key::Escape });
                assert!(!scene.commanding());
                assert_eq!(scene.social.field.body, left);
            }
        }
    }

    #[test]
    fn a_phones_row_opens_the_sheet_and_a_reader_hears_which() {
        crate::language::sign_in(crate::language::Locale::Pl);
        for (w, popup) in [(1280, HasPopup::Listbox), (360, HasPopup::Dialog)] {
            let mut scene = dm_plain(w, 800);
            write(&mut scene, "Mapa");
            let tree = Snapshot::new(1., None, Some(&scene));
            let named = |name: &str| {
                let mut items = tree.items.iter();
                items.find(|i| i.node.label() == Some(name)).unwrap()
            };
            let plus = named(web!("composer.commands.open"));
            assert_eq!(plus.node.has_popup(), Some(popup));
            dm_press(&mut scene, Button::Browse);
            assert_eq!(scene.sheet_open(), w == 360);
            assert!(!offered(&scene).is_empty());
            scene.draw(&mut Surface::new(w, 800));
            // A press beside the sheet closes it alone.
            if w == 360 {
                scene.event(Event::Move(180, 20), 0);
                scene.event(Event::Down, 0);
                scene.event(Event::Up, 0);
                assert!(!scene.sheet_open() && scene.social.conversation.is_some());
            }
            assert_eq!(scene.social.field.body, "Mapa");
        }
    }
}
