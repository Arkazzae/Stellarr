//! Code and formatting in a conversation's field, as the channel's composer
//! has them. That a draft is code belongs to the draft: it waits with it and
//! goes with the message. Formatting is for words, so code shuts its bar.
use super::field::Row;
use super::*;
use crate::{code, composer};

/// What the code's head takes of the box.
pub(super) const HEAD: u32 = 32;

impl Panel {
    /// The language the open conversation's draft is written in, if it is
    /// code. A step's field takes a code of another kind.
    pub(crate) fn language(&self) -> Option<&'static str> {
        let source = self.source.filter(|_| !self.backup_input())?;
        Some(code::LANGUAGES[source])
    }
    /// What the draft sends: its words, or a block of its code. Refused when
    /// the block is longer than a message may be.
    pub(super) fn content(&self) -> Result<String, &'static str> {
        let words = self.field.body.trim();
        let Some(language) = self.language().filter(|_| !words.is_empty()) else {
            return Ok(words.to_owned());
        };
        let block = code::fenced(language, &self.field.body);
        if block.encode_utf16().count() > 100_000 {
            return Err(tr!(
                "Kod przekracza limit 100 000 znaków.",
                "Code exceeds 100,000 characters.",
                "Code überschreitet 100.000 Zeichen."
            ));
        }
        Ok(block)
    }
    /// Writes in the field, up to what a message of words or of code holds.
    pub(super) fn write(&mut self, text: &str) {
        let most = if self.language().is_some() {
            300_000
        } else {
            32_768
        };
        self.field.insert_limited(text, most);
        self.retry = None;
        self.notice = "";
    }
}

impl ChatScene {
    /// Turns the field to code in `language`, or back to words.
    pub(crate) fn talk_code(&mut self, language: Option<usize>) {
        self.enter_talk();
        let p = &mut self.social;
        p.source = language;
        p.format = false;
        // The same words are another message now.
        p.retry = None;
        p.notice = "";
    }
    /// Opens the bar from the phone's sheet.
    pub(crate) fn open_talk_format(&mut self) {
        self.enter_talk();
        self.social.format = true;
    }
    /// The formatting bar's buttons, over all that stands on the box.
    pub(super) fn talk_format(&self, row: &Row) -> Vec<(Control, Rect)> {
        let p = &self.social;
        if !p.format || p.language().is_some() || self.commanding() {
            return vec![];
        }
        let top = row.frame.y - row.strip - self.dm_waiting_reserve();
        composer::format_bar(
            (row.frame.x + row.frame.width as i32, top),
            self.fit().compact,
        )
    }
    /// Whether what the field has open lies over the messages at `(x, y)`: a
    /// list, a command's hint or the formatting bar.
    pub(crate) fn under_writing(&self, x: i32, y: i32) -> bool {
        self.under_list(x, y) || self.on_format_bar(x, y)
    }
    fn on_format_bar(&self, x: i32, y: i32) -> bool {
        if !self.social.format || !self.dm_composing() {
            return false;
        }
        let area = self.social_area();
        let bar = self.talk_format(&self.dm_row(area.x, area.width));
        composer::bar_area(&bar).contains(x, y)
    }
    /// The control at `(x, y)`: of what the field has open before the
    /// messages it lies over.
    pub(super) fn talk_hit(
        &self,
        controls: &[(Button, Rect, &'static str)],
        (x, y): (i32, i32),
    ) -> Option<Button> {
        let over = self.talk_pointer().is_some() && self.under_writing(x, y);
        let mut here = controls
            .iter()
            .filter(|(b, r, _)| r.contains(x, y) && b.pointed());
        let hit = here.find(|(b, ..)| !over || matches!(b, Button::Write(_)));
        hit.map(|(b, ..)| b.clone())
    }
    /// A press on the row's code button, the language, the formatting button
    /// or one of its bar.
    pub(super) fn talk_write_press(&mut self, c: Control) {
        let source = self.social.source;
        match c {
            Control::CodeMode => self.talk_code(source.is_none().then_some(0)),
            Control::Language => {
                let next = source.map(|i| (i + 1) % code::LANGUAGES.len());
                self.talk_code(next)
            }
            Control::Format => {
                let open = !self.social.format;
                self.enter_talk();
                self.social.format = open;
            }
            Control::Spoiler | Control::Style(_) => {
                self.enter_talk();
                let p = &mut self.social;
                p.format = false;
                p.retry = None;
                p.field.remember();
                if let Control::Style(key) = c {
                    p.field.key_at(Rect::default(), Hand::PLAIN, key, false);
                } else {
                    p.field.mark("||");
                }
            }
            _ => {}
        }
    }
    /// What the field makes of an input before the conversation takes it.
    /// Escape, or a press beside it, closes the formatting bar. Code takes
    /// the keys as an editor: Enter starts a line, Tab indents, and Ctrl and
    /// Enter send, as they send words.
    pub(super) fn talk_write_event(&mut self, event: Event) -> Option<Event> {
        if self.social.format {
            let at = self.social.home.mouse;
            let own = self.social.hover == Some(Button::Write(Control::Format))
                || at.is_some_and(|(x, y)| self.on_format_bar(x, y));
            match event {
                Event::Key(Key::Escape) => {
                    self.enter_talk();
                    self.social.format = false;
                    return None;
                }
                Event::Down if !own => self.social.format = false,
                _ => {}
            }
        }
        if !self.dm_composing() || !self.talk_keys() || !self.preedit.is_empty() {
            return Some(event);
        }
        if self.social.language().is_none() {
            return Some(match event {
                Event::Key(Key::Submit) => Event::Key(Key::Enter),
                event => event,
            });
        }
        // Escape arms the way out, so the keyboard is never trapped here.
        let release = std::mem::take(&mut self.shell.release_tab);
        match event {
            Event::Key(Key::Submit) => Some(Event::Key(Key::Enter)),
            Event::Key(Key::Enter) => Some(Event::Text("\n".into())),
            Event::Key(Key::Bold | Key::Italic | Key::Strike | Key::Code) => None,
            Event::Tab { reverse } if !release => {
                let p = &mut self.social;
                p.field.indent(reverse);
                p.retry = None;
                None
            }
            Event::Key(Key::Escape) => {
                self.shell.release_tab = true;
                Some(event)
            }
            Event::Tab { .. } | Event::Key(_) | Event::Extend(_) | Event::Text(_) => Some(event),
            // A move of the pointer or a redraw keeps the way out armed.
            other => {
                self.shell.release_tab = release;
                Some(other)
            }
        }
    }
    /// The plus while the draft is code adds files: a slash there is code.
    pub(super) fn talk_browse(&mut self) {
        if let Some(Ok(())) = self.talk_files() {
            self.action = Some(Action::Browse)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::composer::{dm_plain, dm_press};
    use super::super::tests::page;
    use super::*;
    use crate::accessibility::Snapshot;
    use Control::*;
    use accesskit::Toggled;

    fn write(scene: &mut ChatScene, text: &str) {
        scene.event(Event::Text(text.into()), 0);
    }
    fn key(scene: &mut ChatScene, key: Key) {
        scene.event(Event::Key(key), 0);
    }
    fn tab(scene: &mut ChatScene) {
        scene.event(Event::Tab { reverse: false }, 0);
    }
    fn shown(scene: &ChatScene, b: &Button) -> bool {
        scene.social_buttons().iter().any(|(c, ..)| c == b)
    }

    #[test]
    fn code_is_edited_as_code_and_goes_out_in_a_fence() {
        let mut scene = dm_plain(1280, 800);
        dm_press(&mut scene, Button::Write(CodeMode));
        dm_press(&mut scene, Button::Write(Language));
        // A slash and an "at" are code, and so is Enter.
        write(&mut scene, "/** @x */");
        assert!(!scene.suggesting());
        key(&mut scene, Key::Enter);
        tab(&mut scene);
        write(&mut scene, "fn a() {}");
        key(&mut scene, Key::Bold);
        assert!(scene.take_action().is_none());
        let body = scene.social.field.body.clone();
        assert!(body.starts_with("/** @x */\n  ") && body.ends_with("  fn a() {}"));
        scene.draw(&mut Surface::new(1280, 800));
        key(&mut scene, Key::Submit);
        let Some(Action::Social(Op::Send { text, .. })) = scene.take_action() else {
            panic!("nothing was sent")
        };
        assert_eq!(text, format!("```rust\n{body}\n```"));
        // What is written meanwhile stays, as words.
        write(&mut scene, "gotowe");
        let mut sent = page(true).messages.remove(0);
        sent.channel_id = "dm".into();
        scene.social_result(View::Sent(sent));
        assert_eq!(scene.social.field.body, "gotowe");
        assert_eq!(scene.social.language(), None);
    }

    #[test]
    fn the_keyboard_leaves_code_after_escape() {
        let mut scene = dm_plain(1280, 800);
        dm_press(&mut scene, Button::Write(CodeMode));
        write(&mut scene, "a");
        key(&mut scene, Key::Escape);
        tab(&mut scene);
        assert_eq!(scene.social.field.body, "a");
        // The web's order: the language, the field and what stands after it.
        assert!(scene.social.home.focus == Some(Button::Write(CodeMode)));
        scene.event(Event::Tab { reverse: true }, 0);
        assert!(scene.social.home.focus == Some(Button::Input));
        key(&mut scene, Key::Escape);
        scene.event(Event::Tab { reverse: true }, 0);
        assert!(scene.social.home.focus == Some(Button::Write(Language)));
    }

    #[test]
    fn code_has_a_plus_for_files_and_no_commands() {
        crate::language::sign_in(crate::language::Locale::Pl);
        for w in [1280, 360] {
            let mut scene = dm_plain(w, 800);
            // From the list, or the phone's sheet.
            write(&mut scene, "Zobacz");
            dm_press(&mut scene, Button::Browse);
            assert_eq!(scene.sheet_open(), w == 360);
            key(&mut scene, Key::Escape);
            scene.run_named("code");
            assert_eq!(scene.social.language(), Some(""));
            assert_eq!(scene.social.field.body, "Zobacz");
            assert!(!shown(&scene, &Button::Emoji));
            let tree = Snapshot::new(1., None, Some(&scene));
            let named = |name: &str| {
                let mut items = tree.items.iter();
                items.find(|i| i.node.label() == Some(name)).unwrap()
            };
            let pressed = named(web!("composer.sendAsCode")).node.toggled();
            assert_eq!(pressed, Some(Toggled::True));
            named(web!("composer.addAttachment"));
            dm_press(&mut scene, Button::Browse);
            assert!(!scene.sheet_open() && !scene.suggesting());
            assert_eq!(scene.take_action(), Some(Action::Browse));
            // The button again: the words are as they were.
            dm_press(&mut scene, Button::Write(CodeMode));
            assert_eq!(scene.social.language(), None);
            assert_eq!(scene.social.field.body, "Zobacz");
        }
    }

    #[test]
    fn a_language_after_the_command_is_the_codes() {
        crate::language::sign_in(crate::language::Locale::Pl);
        let mut scene = dm_plain(1280, 800);
        write(&mut scene, "/kod ");
        write(&mut scene, "python");
        key(&mut scene, Key::Enter);
        assert_eq!(scene.social.language(), Some("python"));
        assert_eq!(scene.social.field.body, "");
    }

    #[test]
    fn the_formatting_bar_marks_words_and_closes_by_itself() {
        let bold = Button::Write(Style(Key::Bold));
        let mut scene = dm_plain(1280, 800);
        write(&mut scene, "tak");
        key(&mut scene, Key::SelectAll);
        dm_press(&mut scene, Button::Write(Format));
        dm_press(&mut scene, bold.clone());
        assert_eq!(scene.social.field.body, "**tak**");
        assert!(!shown(&scene, &bold));
        dm_press(&mut scene, Button::Write(Format));
        assert!(shown(&scene, &bold));
        key(&mut scene, Key::Escape);
        assert!(!shown(&scene, &bold));
        // A press beside it does what it does without the bar.
        dm_press(&mut scene, Button::Write(Format));
        dm_press(&mut scene, Button::Browse);
        assert!(!shown(&scene, &bold) && scene.plus_open());
        // The phone's row has no button for it; its sheet does.
        let mut scene = dm_plain(360, 800);
        assert!(!shown(&scene, &Button::Write(Format)));
        dm_press(&mut scene, Button::Browse);
        let tree = Snapshot::new(1., None, Some(&scene));
        let named = |label: &str| label.starts_with(web!("composer.format"));
        let mut rows = tree.items.iter();
        let row = rows.find(|i| i.node.label().is_some_and(named)).unwrap();
        assert!(row.focus(None, Some(&mut scene)));
        key(&mut scene, Key::Enter);
        assert!(!scene.sheet_open() && shown(&scene, &bold));
        scene.draw(&mut Surface::new(360, 800));
    }
}
