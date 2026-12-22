//! What a message field remembers of its own changes, for Ctrl+Z and
//! Ctrl+Shift+Z. A field only has this once it is asked to
//! ([Draft::remember]), so a password or a code is never kept.
use super::*;
use unicode_segmentation::UnicodeSegmentation;

/// The most a field keeps, in bytes of text.
const ROOM: usize = 1 << 20;

/// The caret and the other end of the selection.
type Place = (usize, Option<usize>);

struct Step {
    at: usize,
    was: String,
    now: String,
    before: Place,
    after: Place,
}
/// A private message is wiped with its field, and so is what was in it.
impl Drop for Step {
    fn drop(&mut self) {
        use stellarr_client::social::Secret;
        for words in [&mut self.was, &mut self.now] {
            drop(Secret::new(std::mem::take(words)))
        }
    }
}
#[derive(Default)]
pub(crate) struct Past {
    done: Vec<Step>,
    undone: Vec<Step>,
    /// The length of the text after the last change. Another length means
    /// that the text was replaced since, and the steps are no longer its.
    long: usize,
    /// What is typed or deleted next belongs to the last step.
    open: bool,
}
impl Past {
    /// Notes that `was` at `at` became `now`, in a text `long` bytes after.
    fn note(&mut self, step: Step, long: usize) {
        if self.long != long + step.was.len() - step.now.len() {
            self.done.clear();
        }
        self.long = long;
        self.undone.clear();
        let one = |text: &str| text.graphemes(true).nth(1).is_none();
        let typed = step.was.is_empty() && one(&step.now);
        let gone = step.now.is_empty() && one(&step.was);
        if self.open
            && let Some(last) = self.done.last_mut()
        {
            if typed && last.was.is_empty() && last.at + last.now.len() == step.at {
                last.now += &step.now;
                last.after = step.after;
                return;
            }
            if gone && last.now.is_empty() {
                // Backspace goes on to the left, Delete stays where it is.
                if step.at + step.was.len() == last.at {
                    last.was.insert_str(0, &step.was);
                    last.at = step.at;
                    last.after = step.after;
                    return;
                }
                if step.at == last.at {
                    last.was += &step.was;
                    last.after = step.after;
                    return;
                }
            }
        }
        self.open = typed || gone;
        self.done.push(step);
        let mut kept = 0;
        let fits = self.done.iter().rev().take_while(|s| {
            kept += s.was.len() + s.now.len();
            kept <= ROOM
        });
        let over = self.done.len() - fits.count().max(1);
        self.done.drain(..over);
    }
}

impl Draft {
    /// From now on the field's changes can be taken back.
    pub(crate) fn remember(&mut self) {
        self.past.get_or_insert_with(|| {
            Box::new(Past {
                long: self.body.len(),
                ..Past::default()
            })
        });
    }
    /// Nothing before this can be taken back, and what comes next is not
    /// kept: a code or a password must not stay behind here.
    pub(crate) fn forget(&mut self) {
        self.past = None
    }
    /// Replaces `range` with `text` and leaves the caret after it.
    pub(crate) fn change(&mut self, range: std::ops::Range<usize>, text: &str) {
        let before = (self.caret, self.anchor);
        self.caret = range.start + text.len();
        self.anchor = None;
        let at = range.start;
        let was = match self.past {
            Some(_) => self.body[range.clone()].to_owned(),
            None => String::new(),
        };
        self.body.replace_range(range, text);
        if let Some(past) = &mut self.past
            && !(was.is_empty() && text.is_empty())
        {
            let step = Step {
                at,
                was,
                now: text.into(),
                before,
                after: (self.caret, None),
            };
            past.note(step, self.body.len());
        }
    }
    /// The next change is a step of its own.
    pub(super) fn part(&mut self) {
        if let Some(past) = &mut self.past {
            past.open = false
        }
    }
    /// What is selected after the last change, for a redo to select again.
    pub(crate) fn leave(&mut self, picked: std::ops::Range<usize>) {
        self.caret = picked.end;
        self.anchor = (!picked.is_empty()).then_some(picked.start);
        let after = (self.caret, self.anchor);
        if let Some(past) = &mut self.past {
            past.open = false;
            if let Some(last) = past.done.last_mut() {
                last.after = after
            }
        }
    }
    /// Takes the last change back, or puts the last one taken back again.
    pub(super) fn turn(&mut self, back: bool) {
        let Some(past) = &mut self.past else { return };
        past.open = false;
        if past.long != self.body.len() {
            past.done.clear();
            past.undone.clear();
            past.long = self.body.len();
        }
        let (from, to) = if back {
            (&mut past.done, &mut past.undone)
        } else {
            (&mut past.undone, &mut past.done)
        };
        let Some(step) = from.pop() else { return };
        let (gone, put, place) = if back {
            (&step.now, &step.was, step.before)
        } else {
            (&step.was, &step.now, step.after)
        };
        let range = step.at..step.at + gone.len();
        if self.body.get(range.clone()) != Some(gone.as_str()) {
            from.clear();
            return to.clear();
        }
        self.body.replace_range(range, put);
        (self.caret, self.anchor) = place;
        to.push(step);
        past.long = self.body.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field() -> Draft {
        let mut d = Draft::default();
        d.remember();
        d
    }
    fn write(d: &mut Draft, text: &str) {
        for letter in text.graphemes(true) {
            d.insert(letter)
        }
    }

    #[test]
    fn typing_goes_back_in_one_step_and_comes_again() {
        let mut d = field();
        write(&mut d, "Dzień dobry");
        d.move_key(Key::Home, false);
        write(&mut d, "→ ");
        d.turn(true);
        assert_eq!((d.body.as_str(), d.caret), ("Dzień dobry", 0));
        d.turn(true);
        assert_eq!((d.body.as_str(), d.caret), ("", 0));
        d.turn(true);
        d.turn(false);
        assert_eq!((d.body.as_str(), d.caret), ("Dzień dobry", 12));
        d.turn(false);
        assert_eq!(d.body, "→ Dzień dobry");
        // Something new leaves nothing to put again.
        d.turn(true);
        write(&mut d, "!");
        d.turn(false);
        assert_eq!(d.body, "!Dzień dobry");
    }

    #[test]
    fn deleting_replacing_and_formatting_are_steps_of_their_own() {
        let mut d = field();
        write(&mut d, "jeden dwa");
        for _ in 0..3 {
            d.move_key(Key::Backspace, false);
        }
        d.turn(true);
        assert_eq!((d.body.as_str(), d.caret), ("jeden dwa", 9));
        d.anchor = Some(6);
        d.insert("trzy");
        d.turn(true);
        assert_eq!((d.body.as_str(), d.selection()), ("jeden dwa", 6..9));
        d.mark("**");
        assert_eq!((d.body.as_str(), d.selection()), ("jeden **dwa**", 8..11));
        d.turn(true);
        assert_eq!((d.body.as_str(), d.selection()), ("jeden dwa", 6..9));
        d.turn(false);
        assert_eq!((d.body.as_str(), d.selection()), ("jeden **dwa**", 8..11));
    }

    #[test]
    fn a_text_put_there_since_has_nothing_to_take_back() {
        let mut d = field();
        write(&mut d, "wysłane");
        d.body = "nowe".into();
        d.caret = 4;
        d.turn(true);
        assert_eq!((d.body.as_str(), d.caret), ("nowe", 4));
        // Nor does one of the same length.
        write(&mut d, "!");
        d.body = "stare".into();
        d.turn(true);
        assert_eq!(d.body, "stare");
        // A field that was never asked keeps nothing.
        let mut code = Draft::default();
        write(&mut code, "123456");
        code.turn(true);
        assert_eq!(code.body, "123456");
        assert!(code.past.is_none());
    }
}
