//! What the keys do to code (`onCodeKeyDown`): Enter begins a line, Tab
//! moves lines in and Shift+Tab out, and Ctrl, or Cmd, with Enter sends.
use super::draft::{TAKEN, WORDS, units};
use super::*;

/// What a key came to in a field of code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Typed {
    /// All it does is done.
    Spent,
    /// The field goes on with it.
    On,
    /// The field writes the end of a line.
    Line,
    /// The message goes out.
    Send,
}

impl Draft {
    /// What a field takes of `text`, typed or pasted: code keeps its tabs,
    /// and so does a paste long enough to become code.
    pub(crate) fn taken(&self, text: &str) -> String {
        let code = self.is_code() || units(text) > WORDS;
        let mut text = text.replace("\r\n", "\n").replace('\r', "\n");
        if !code {
            text = text.replace('\t', " ");
        }
        text.retain(|c| !c.is_control() || matches!(c, '\n' | '\t'));
        text
    }
    /// Writes `text` at the caret, up to what a field holds. More words than
    /// a message takes turn into code by themselves.
    pub(crate) fn write(&mut self, text: &str) {
        self.insert_limited(text, TAKEN)
    }
    /// What `event` does in this draft while it is code. Escape sets `leave`,
    /// and the next Tab then goes on to the next control, so that the
    /// keyboard is never trapped in the field.
    pub(crate) fn type_code(&mut self, event: &Event, leave: &mut bool) -> Typed {
        let left = std::mem::take(leave);
        match event {
            Event::Key(Key::Submit) => Typed::Send,
            Event::Key(Key::Enter) => Typed::Line,
            // Code has no formatting.
            Event::Key(Key::Bold | Key::Italic | Key::Strike | Key::Code) => Typed::Spent,
            Event::Tab { reverse } if !left => {
                self.indent(*reverse);
                Typed::Spent
            }
            Event::Key(Key::Escape) => {
                *leave = true;
                Typed::On
            }
            Event::Tab { .. } | Event::Key(_) | Event::Extend(_) | Event::Text(_) => Typed::On,
            // A move of the pointer or a redraw keeps the way out.
            _ => {
                *leave = left;
                Typed::On
            }
        }
    }
}
