//! Picking what is typed in a field, as in a browser: a press puts the caret
//! down and a drag picks from there, by words after a second press close to
//! the first. A third takes the whole field. The dots of a secret are one
//! word.
use super::*;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// Presses this close in time and place count on, as in Chrome.
const AGAIN: Duration = Duration::from_millis(500);
const NEAR: i32 = 2;

/// The last press in a field, and which in a row it was.
pub(super) struct Press {
    when: Instant,
    place: (i32, i32),
    count: u8,
    /// The bytes it took, which a drag adds to.
    took: Range<usize>,
}

/// The bytes of `text` a double click on the letter at byte `at` takes:
/// Unicode's words, but a colon parts them, and so does a point unless it
/// stands between digits. Past the last letter it takes the last word.
fn word(text: &str, at: usize) -> Range<usize> {
    let digit = |c: Option<char>| c.is_some_and(char::is_numeric);
    let mut ends: Vec<usize> = text.split_word_bound_indices().map(|(i, _)| i).collect();
    for (i, mark) in text.match_indices([':', '.']) {
        let after = i + mark.len();
        let number = digit(text[..i].chars().next_back()) && digit(text[after..].chars().next());
        if mark == ":" || !number {
            ends.extend([i, after]);
        }
    }
    ends.push(text.len());
    let end = ends.iter().copied().filter(|&i| i > at).min();
    let end = end.unwrap_or(text.len());
    let start = ends.into_iter().filter(|&i| i <= at && i < end).max();
    start.unwrap_or(0)..end
}

impl Login {
    /// Whether `f` is the six cells, whose caret is always after the last
    /// digit. What is picked in them does not show, as on the web.
    pub(super) fn in_cells(&self, f: Field) -> bool {
        f == Field::Code && !self.code_is_text()
    }
    /// Whether what is typed in `f` shows as dots now.
    fn dotted(&self, f: Field) -> bool {
        f.masked() && !(f == Field::Password && self.shown)
    }
    /// The text shown in a field and the caret's byte index in it.
    pub(super) fn shown_value(&self, f: Field) -> (String, usize) {
        let d = self.draft(f);
        if self.dotted(f) {
            let dots = "•".repeat(d.body.chars().count());
            return (dots, self.shown_at(f, d.caret));
        }
        let (d, _) = d.composing(self.composed(f));
        (d.body.clone(), d.caret)
    }
    /// Where byte `at` of what is typed in `f` is in what shows.
    fn shown_at(&self, f: Field, at: usize) -> usize {
        if self.dotted(f) {
            self.value(f)[..at].chars().count() * '•'.len_utf8()
        } else {
            at
        }
    }
    /// The byte of what is typed in `f` for byte `at` of what shows.
    fn typed_at(&self, f: Field, at: usize) -> usize {
        if !self.dotted(f) {
            return at;
        }
        let body = self.value(f);
        let letter = body.char_indices().nth(at / '•'.len_utf8());
        letter.map_or(body.len(), |(i, _)| i)
    }
    /// What is selected in the text shown in a field.
    pub(super) fn shown_selection(&self, f: Field) -> Range<usize> {
        // What is composed took its place.
        if !self.composed(f).is_empty() {
            return 0..0;
        }
        let picked = self.draft(f).selection();
        self.shown_at(f, picked.start)..self.shown_at(f, picked.end)
    }

    /// What a press takes where the pointer is, being the `count`th in a row.
    fn takes(&self, f: Field, count: u8) -> Option<Range<usize>> {
        let len = self.value(f).len();
        if count > 2 || count == 2 && (self.dotted(f) || self.in_cells(f)) {
            return Some(0..len);
        }
        if self.in_cells(f) {
            return Some(len..len);
        }
        let r = self.rect(Id::Field(f))?;
        let shown = self.shown_value(f);
        let input = self.input(f, &shown, "");
        let inner = input.inner(r);
        let x = self.pointer.0 - inner.x + input.shift(inner.width);
        let x = x.max(0) as u32;
        let at = input.script.caret_at(&shown.0, x);
        if count == 1 {
            let at = self.typed_at(f, at);
            return Some(at..at);
        }
        // The caret may be nearer to the far side of the letter pressed.
        let on = if input.script.caret_x(&shown.0, at) > x {
            let letter = shown.0[..at].grapheme_indices(true).next_back();
            letter.map_or(0, |(i, _)| i)
        } else {
            at
        };
        Some(word(&shown.0, on))
    }
    /// A press in `f`, which had the keyboard before it if `on`.
    pub(super) fn press_field(&mut self, f: Field, on: bool) {
        if !on {
            // Until then a field shows its start.
            let d = self.draft_mut(f);
            (d.caret, d.anchor) = (0, None);
            self.slid = 0;
        }
        let (when, place) = (Instant::now(), self.pointer);
        let near = |a: i32, b: i32| (a - b).abs() <= NEAR;
        let last = self.press.take().filter(|last| {
            on && when.saturating_duration_since(last.when) <= AGAIN
                && near(last.place.0, place.0)
                && near(last.place.1, place.1)
        });
        let count = last.map_or(1, |last| (last.count + 1).min(3));
        let Some(took) = self.takes(f, count) else {
            return;
        };
        let d = self.draft_mut(f);
        (d.anchor, d.caret) = (Some(took.start), took.end);
        self.press = Some(Press {
            when,
            place,
            count,
            took,
        });
        self.follow(f);
    }
    /// Picks from what the press took to the pointer, while it is held.
    pub(super) fn drag_field(&mut self) {
        let Some(id @ Id::Field(f)) = self.focus.pressed else {
            return;
        };
        let held = self.press.as_ref();
        let Some(press) = held.filter(|_| self.focus.focused == Some(id)) else {
            return;
        };
        let Some(here) = self.takes(f, press.count) else {
            return;
        };
        let took = press.took.clone();
        let d = self.draft_mut(f);
        // Something may have been typed since the press.
        if !d.body.is_char_boundary(took.start) || !d.body.is_char_boundary(took.end) {
            return;
        }
        (d.anchor, d.caret) = if here.start < took.start {
            (Some(took.end), here.start)
        } else {
            (Some(took.start), here.end.max(took.end))
        };
        self.follow(f);
    }

    /// A key in `f`; with Shift, `extend`, it selects up to where it leads.
    pub(super) fn key_field(&mut self, f: Field, key: Key, extend: bool) -> Option<LoginAction> {
        if matches!(key, Key::Cut | Key::Copy) && !f.read() {
            return None;
        }
        let cells = self.in_cells(f);
        let d = self.draft_mut(f);
        let before = d.body.len();
        let copied = d.key_at(Rect::default(), Hand::ONE, key, extend);
        if cells && d.selection().is_empty() {
            (d.caret, d.anchor) = (d.body.len(), None);
        }
        if d.body.len() != before {
            self.edited(f);
        }
        self.follow(f);
        copied.map(|text| LoginAction::Clip(Secret::new(text)))
    }

    /// Scrolls the text of `f`, which has the keyboard, no further than its
    /// caret asks for.
    pub(super) fn follow(&mut self, f: Field) {
        if let Some(r) = self.rect(Id::Field(f)) {
            let shown = self.shown_value(f);
            let input = self.input(f, &shown, "");
            self.slid = input.shift(input.inner(r).width);
        }
    }
}

#[cfg(test)]
mod tests;
