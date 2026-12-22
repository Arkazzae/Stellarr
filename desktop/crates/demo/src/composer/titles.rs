//! The web's `title`s of the message box: what a button does, said once the
//! pointer has rested on it for a while.
use super::*;
use voice::Knob;

/// The keys that do the same as two of the bar's buttons.
const MAC: bool = cfg!(target_os = "macos");
const BOLD: &str = if MAC { " (⌘B)" } else { " (Ctrl+B)" };
const ITALIC: &str = if MAC { " (⌘I)" } else { " (Ctrl+I)" };

impl ChatScene {
    /// What the box says of its button `c`: some have a `title` on the web,
    /// the microphone only while it is off.
    pub(crate) fn box_title(&self, c: Control) -> Option<String> {
        use Control::*;
        let words = match c {
            Attach if self.code_box().is_some() => {
                self.file_told().unwrap_or(web!("composer.addAttachment"))
            }
            Attach => web!("composer.commands.open"),
            Format => web!("composer.format"),
            Style(Key::Bold) => return Some(web!("composer.formatBold").to_owned() + BOLD),
            Style(Key::Italic) => return Some(web!("composer.formatItalic").to_owned() + ITALIC),
            Style(Key::Strike) => web!("composer.formatStrike"),
            Style(_) => web!("composer.formatCode"),
            Spoiler => web!("composer.formatSpoiler"),
            CodeMode => web!("composer.sendAsCode"),
            CodeOff => web!("composer.disableCode"),
            Record => self.recorder_off()?,
            DropTime => web!("composer.schedule.remove"),
            Cancel if self.room().mode.is_some() => web!("composer.cancelReply"),
            Tape(Knob::Drop) if self.reviewing_tape() => web!("recorder.deleteRecording"),
            Tape(Knob::Drop) => web!("common.cancel"),
            Tape(Knob::Stop) => web!("recorder.finish"),
            _ => return None,
        };
        Some(words.into())
    }
    /// The button of the box under the pointer that has something to say,
    /// in the channel or in the open thread. None while a button is held, or
    /// while something open over the box has the pointer.
    pub(crate) fn box_titled(&self) -> Option<(Rect, String)> {
        let open = self.keys_over_field()
            || self.plus_open()
            || self.entry_layer_open()
            || self.pop_here().is_some();
        if open || self.shell.coarse || self.no_text() {
            return None;
        }
        let thread = self.panel.reading();
        if self.commanding() {
            let (x, y) = self.pointed(!thread)?;
            let mut buttons = self.argument_titles().into_iter();
            let (r, words) = buttons.find(|(r, _)| r.contains(x, y))?;
            return Some((r, words.into()));
        }
        let (c, r) = if thread {
            self.thread_button_under()?
        } else {
            let over = self.focus.hovered?;
            if self.focus.pressed.is_some() {
                return None;
            }
            let (x, y) = self.pointer?;
            let mut list = self.room_controls().into_iter();
            list.find(|(c, r)| *c == over && r.contains(x, y))?
        };
        Some((r, self.box_title(c)?))
    }
    /// The words of the button the pointer rests on, over the room.
    pub(crate) fn paint_box_title(&self, s: &mut Surface) {
        if let Some((at, words)) = self.box_titled() {
            self.title_note(s, ("box", at.x, at.y, &words), at, &words)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::tests::{channel, thread},
        super::voice::tests::{take, tape},
        *,
    };

    /// What the pointer in the middle of the channel's button `c` is told.
    fn told(scene: &mut ChatScene, c: Control) -> Option<String> {
        let mut list = scene.room_controls().into_iter();
        let r = list.find(|(k, _)| *k == c)?.1;
        let at = Event::Move(r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
        scene.event(at, 0);
        scene.box_titled().map(|(_, words)| words)
    }

    #[test]
    fn the_buttons_of_the_box_say_what_they_do() {
        let mut c = channel(1280, 800);
        for (button, words) in [
            (Control::Attach, web!("composer.commands.open")),
            (Control::Format, web!("composer.format")),
            (Control::CodeMode, web!("composer.sendAsCode")),
        ] {
            assert_eq!(told(&mut c, button).as_deref(), Some(words));
        }
        // These two have no `title` on the web either.
        assert!(told(&mut c, Control::Emoji).is_none());
        assert!(told(&mut c, Control::Record).is_none(), "it can record");
        c.shell.format = true;
        let bold = told(&mut c, Control::Style(Key::Bold)).unwrap();
        assert!(bold.ends_with(BOLD), "{bold}");
        c.shell.format = false;
        // A held button is about to do it.
        assert!(told(&mut c, Control::Format).is_some());
        c.event(Event::Down, 0);
        assert!(c.box_titled().is_none());
        c.event(Event::Up, 0);
        // Nor does it say again what was just done.
        assert!(c.shell.format);
        let again = c.box_titled();
        assert!(again.is_none_or(|(_, words)| c.title_hushed(&words)));
        c.shell.format = false;
        assert!(told(&mut c, Control::Emoji).is_none());
        assert!(!c.title_hushed(web!("composer.format")));
        c.event(Event::Down, 0);
        c.event(Event::Up, 0);
        // Nor does a button talk under an open picker.
        assert!(c.emoji.is_open());
        assert!(told(&mut c, Control::Format).is_none());
    }

    #[test]
    fn a_threads_box_says_the_same() {
        let mut c = thread(1280, 800);
        let laid = c.thread_box(c.thread_rect());
        let mut rest = |r: Rect| {
            let at = Event::Move(r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
            c.event(at, 0);
            c.box_titled().map(|(_, words)| words)
        };
        assert_eq!(
            rest(laid.lead).as_deref(),
            Some(web!("composer.commands.open"))
        );
        for (button, r) in laid.slots {
            let words = match button {
                Control::Format => Some(web!("composer.format")),
                Control::CodeMode => Some(web!("composer.sendAsCode")),
                _ => None,
            };
            assert_eq!(rest(r).as_deref(), words);
        }
    }

    #[test]
    fn a_microphone_that_is_off_says_why() {
        let mut c = channel(1280, 800);
        c.event(Event::Text("Hej".into()), 0);
        assert_eq!(
            told(&mut c, Control::Record).as_deref(),
            Some(web!("composer.voiceMustBeSeparate"))
        );
        c.rooms[0].draft = Draft::default();
        c.voice = None;
        assert_eq!(
            told(&mut c, Control::Record).as_deref(),
            Some(web!("composer.recordingUnavailable"))
        );
    }

    #[test]
    fn a_recording_names_its_two_ends() {
        let mut c = channel(1280, 800);
        tape(&mut c, None);
        assert_eq!(
            told(&mut c, Control::Tape(Knob::Drop)).as_deref(),
            Some(web!("common.cancel"))
        );
        assert_eq!(
            told(&mut c, Control::Tape(Knob::Stop)).as_deref(),
            Some(web!("recorder.finish"))
        );
        c.close_tape();
        take(&mut c);
        assert_eq!(
            told(&mut c, Control::Tape(Knob::Drop)).as_deref(),
            Some(web!("recorder.deleteRecording"))
        );
    }
}
