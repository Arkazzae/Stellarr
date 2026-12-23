//! Picking what is typed in a field, as in a browser: a press puts the caret
//! down and a drag picks from there, by words after a second press close to
//! the first. A third takes the whole field. The dots of a secret are one
//! word.
use super::*;
use crate::editor::Under;
use std::ops::Range;

impl Login {
    /// Whether Shift is held, with which a press selects from where the caret
    /// was, or goes on from what is selected.
    pub fn hold_shift(&mut self, held: bool) {
        self.clicks.hold_shift(held);
    }
    /// Whether `f` is the six cells, whose caret is always after the last
    /// digit. What is picked in them does not show, as on the web.
    pub(super) fn in_cells(&self, f: Field) -> bool {
        f == Field::Code && !self.code_is_text()
    }
    /// Whether what is typed in `f` shows as dots now. On a shared screen a
    /// password does whatever its button says, and a backup code too.
    fn dotted(&self, f: Field) -> bool {
        let bare = f == Field::Password && self.shown;
        let written = f.secret() || f == Field::Code && self.code_is_text();
        f.masked() && !bare || written && self.shared()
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

    /// What of `f` is under the pointer.
    fn under_pointer(&self, f: Field) -> Option<Under<'_>> {
        let body = self.value(f);
        if self.in_cells(f) {
            return Some(Under::new(body, 0, body.len(), false).masked(true));
        }
        let r = self.rect(Id::Field(f))?;
        let shown = self.shown_value(f);
        let input = self.input(f, &shown, "");
        let inner = input.inner(r);
        let x = self.pointer.0 - inner.x + input.shift(inner.width);
        let x = x.max(0) as u32;
        let at = input.script.caret_at(&shown.0, x);
        let past = input.script.caret_x(&shown.0, at) > x;
        let at = body.floor_char_boundary(self.typed_at(f, at));
        let held = self.draft(f).held();
        Some(
            Under::new(body, 0, at, past)
                .masked(self.dotted(f))
                .held(held),
        )
    }
    /// A press in `f`, which had the keyboard before it if `on`.
    pub(super) fn press_field(&mut self, f: Field, on: bool) {
        if !on {
            // Until then a field shows its start, and nothing selected for
            // Shift to go on from.
            let d = self.draft_mut(f);
            (d.caret, d.anchor) = (0, None);
            self.slid = 0;
            self.clicks.hold_shift(false);
        }
        self.point_field(f, false)
    }
    /// Picks from what the press took to the pointer, while it is held.
    pub(super) fn drag_field(&mut self) {
        if let Some(id @ Id::Field(f)) = self.focus.pressed
            && self.focus.focused == Some(id)
        {
            self.point_field(f, true)
        }
    }
    /// Once for a frame: a drag held still past an end of its field goes on.
    /// True while it may.
    pub fn drag_on(&mut self) -> bool {
        if let Some(on) = self.clicks.next_move(self.clock()) {
            self.event(on);
        }
        self.clicks.leads_on()
    }
    fn point_field(&mut self, f: Field, drag: bool) {
        let mut clicks = std::mem::take(&mut self.clicks);
        let to = self.under_pointer(f).map(|u| clicks.point(&u, drag));
        self.clicks = clicks;
        if let Some(to) = to {
            self.draft_mut(f).pick(to);
            self.follow(f)
        }
    }

    /// A key in `f`; with Shift, `extend`, it selects up to where it leads.
    pub(super) fn key_field(&mut self, f: Field, key: Key, extend: bool) -> Option<LoginAction> {
        if matches!(key, Key::Cut | Key::Copy) && !f.read() {
            return None;
        }
        let cells = self.in_cells(f);
        let key = if self.dotted(f) { key.veiled() } else { key };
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
