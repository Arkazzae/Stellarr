//! What the pointer and the keys do to the words in a field, the same in the
//! settings and in the dialogs around servers.
use super::*;
use crate::chat_ops::card::{Entry, type_in};
use crate::shell::Bar;

/// The box of the words in a field, `lead` px in from its start.
pub(super) fn words_in(r: Rect, lead: u32) -> Rect {
    Rect::new(
        r.x + lead as i32,
        r.y,
        r.width.saturating_sub(lead + 15),
        r.height,
    )
}

impl ChatScene {
    /// What is typed in the field `hit` and the box of its words.
    fn sheet_entry(&self, hit: &Hit) -> Option<(Rect, Entry<Hit>)> {
        if let Some(card) = self.dialog_card() {
            return card.entry(hit).map(|(r, entry)| (r, entry.clone()));
        }
        let f = self.sheet_frame();
        let mut entries = f.paint.iter().filter_map(|p| p.entry(self));
        entries.find(|(_, entry)| entry.hit == *hit)
    }
    fn sheet_entry_here(&self) -> Option<(Rect, Entry<Hit>)> {
        self.sheet_entry(self.sheet.focus.as_ref()?)
    }
    /// Whether the focused field takes several lines.
    pub(super) fn sheet_takes_lines(&self) -> bool {
        self.sheet_entry_here()
            .is_some_and(|(_, e)| e.area.is_some())
    }
    /// The draft of the focused field, unless what it says is on its way.
    pub(super) fn sheet_draft(&mut self) -> Option<&mut Draft> {
        if self.sheet_draft_fixed() {
            return None;
        }
        let s = &mut self.sheet;
        let draft = match s.focus {
            Some(Hit::Field(i)) if i >= LOOSE => {
                let count = s.loose.len().max(i - LOOSE + 1);
                s.loose.resize_with(count, Draft::default);
                s.loose.get_mut(i - LOOSE)
            }
            Some(Hit::Field(i)) => s.form.fields.get_mut(i),
            Some(Hit::Query) => Some(&mut s.query),
            _ => None,
        }?;
        draft.remember();
        Some(draft)
    }
    /// Whether nothing can be typed in the focused field now.
    fn sheet_draft_fixed(&self) -> bool {
        let query = self.sheet.focus == Some(Hit::Query);
        match self.sheet.scope {
            // The invite dialog's address is only there to be copied, and
            // the search waits for a list.
            Scope::Invite => !query,
            Scope::Discover if query => self.sheet.listing.is_none(),
            _ if self.dialog_here() => self.dialog_locked(),
            _ => {
                let sound = self.sheet.sound.is_some() && self.sheet.waiting(Wait::Save);
                self.sheet.adding.sending || sound
            }
        }
    }
    /// Where an input method puts its window, while a field of the settings,
    /// of their dialogs or of the question over them has the keyboard.
    pub(crate) fn settings_ime(&self) -> Option<(i32, i32)> {
        if let Some(asked) = &self.sheet.confirm {
            return asked.ime((self.geometry.w, self.geometry.h), &self.preedit);
        }
        if self.sheet_draft_fixed() {
            return None;
        }
        let (r, entry) = self.sheet_entry_here()?;
        Some(entry.composing(&self.preedit).caret_foot(r))
    }
    /// `maxlength` of the focused field, in the UTF-16 units it counts.
    fn sheet_draft_most(&self) -> usize {
        let field = match self.sheet.focus {
            Some(Hit::Field(i)) => i,
            _ => return 100,
        };
        match (&self.sheet.scope, self.sheet.pane) {
            (Scope::NewChannel | Scope::NewSection, _) => 60,
            (Scope::NewServer, _) if field == making::NAME => 80,
            (Scope::NewServer, _) if field == making::ABOUT => 280,
            (Scope::NewServer, _) => 60,
            (Scope::Discover, _) => 512,
            (_, Pane::Overview) if field == 0 => 80,
            (_, Pane::Overview) => overview::ABOUT_MOST,
            (_, Pane::Room) if field == 1 => overview::ABOUT_MOST,
            (_, Pane::Room) => 60,
            (_, Pane::Emoji | Pane::Roles) => 32,
            (_, Pane::Webhooks) => 64,
            (_, Pane::Sounds) => sounds::NAME_LIMIT,
            _ => 100,
        }
    }
    pub(super) fn type_in_sheet(&mut self, text: &str) {
        let mut value = text.replace("\r\n", "\n").replace('\r', "\n");
        value = value.replace('\t', " ");
        if !self.sheet_takes_lines() {
            value = value.replace('\n', " ");
        }
        value.retain(|c| c == '\n' || !c.is_control());
        if self.sheet.pane == Pane::Emoji && !self.dialog_here() {
            value = emoji::sanitised(&value);
        }
        let most = self.sheet_draft_most();
        let Some(d) = self.sheet_draft() else { return };
        if type_in(d, &value, most) {
            self.sheet_typed();
        }
    }
    /// What was typed changed.
    fn sheet_typed(&mut self) {
        if self.dialog_here() {
            self.dialog_typed();
        } else {
            self.sheet.saved = false;
            self.sheet.blocked &= self.sheet.dirty();
            // A field scrolled away comes back with the first letter.
            let f = self.sheet_frame();
            let field = self.sheet.focus.as_ref().and_then(|h| f.rect(h));
            if let Some((r, true)) = field {
                self.show_in_pane(&f, r);
            }
        }
        self.follow_sheet_caret();
    }
    /// Scrolls a textarea to its caret.
    fn follow_sheet_caret(&mut self) {
        if let Some((r, entry)) = self.sheet_entry_here()
            && entry.area.is_some()
        {
            self.sheet.down = entry.reveal(r);
        }
    }
    /// A key in the focused field, picking on from the caret to `extend`.
    /// False where no field has the keyboard or the key is not one it takes.
    pub(super) fn edit_in_sheet(&mut self, key: Key, extend: bool) -> bool {
        use Key::{Backspace, Delete, Down, End, Home, Left, Redo, Right, Undo, Up};
        if !matches!(
            key,
            Backspace | Delete | Down | End | Home | Left | Redo | Right | Undo | Up
        ) {
            return false;
        }
        let Some((r, entry)) = self.sheet_entry_here() else {
            return false;
        };
        // In several lines the arrows, Home and End go by them.
        let lines = entry.area.is_some() && matches!(key, Down | End | Home | Up);
        let to = lines.then(|| entry.along(r, key));
        let Some(d) = self.sheet_draft() else {
            return true;
        };
        if let Some(to) = to {
            d.anchor = extend.then_some(d.anchor.unwrap_or(d.caret));
            d.caret = to;
        } else {
            d.key_at(r, Hand::ONE, key, extend);
        }
        if matches!(key, Backspace | Delete | Redo | Undo) {
            self.sheet_typed();
        } else {
            self.follow_sheet_caret();
        }
        true
    }
    /// Copies what is picked in the focused field, or cuts it out.
    pub(super) fn take_from_sheet(&mut self, cut: bool) {
        let Some(d) = self.sheet_draft() else { return };
        let picked = d.body[d.selection()].to_owned();
        if picked.is_empty() {
            return;
        }
        if cut {
            d.insert("");
            self.sheet_typed();
        }
        self.action = Some(Action::Copy(picked));
    }
    pub(super) fn pick_all_in_sheet(&mut self) {
        if let Some(d) = self.sheet_draft() {
            d.anchor = Some(0);
            d.caret = d.body.len();
        }
    }
    /// Tab came to a control: as in a browser it picks what a line holds, and
    /// leaves the caret of a textarea where it was.
    pub(super) fn tabbed_in_sheet(&mut self) {
        if self
            .sheet_entry_here()
            .is_some_and(|(_, e)| e.area.is_none())
        {
            self.pick_all_in_sheet();
        }
    }
    /// The pointer went down on `hit`: a field takes the keyboard with its
    /// caret there, and any other place takes it from the field.
    pub(super) fn point_in_sheet(&mut self, hit: Option<&Hit>) {
        let field = hit.and_then(|h| self.sheet_entry(h));
        let Some(((r, entry), (x, y))) = field.zip(self.pointer) else {
            if hit.is_none_or(|h| *h == Hit::Out) {
                self.sheet.focus = None;
            }
            return;
        };
        let on = self.sheet.focus.as_ref() == hit;
        let at = entry.at(r, on, x, y);
        self.sheet.focus = hit.cloned();
        if let Some(d) = self.sheet_draft() {
            d.caret = at.min(d.body.len());
            d.anchor = Some(d.caret);
            self.follow_sheet_caret();
        }
    }
    /// The pointer moved, picking on in the field it is held from.
    pub(super) fn drag_in_sheet(&mut self) {
        let field = self
            .sheet
            .pressed
            .as_ref()
            .and_then(|h| self.sheet_entry(h));
        if let Some(((r, entry), (x, y))) = field.zip(self.pointer) {
            let at = entry.at(r, true, x, y);
            if let Some(d) = self.sheet_draft() {
                d.caret = at.min(d.body.len());
                self.follow_sheet_caret();
            }
        }
    }
    /// The wheel over the textarea `hit`. False leaves it to the pane, as
    /// where the textarea goes no further.
    pub(super) fn roll_in_sheet(&mut self, hit: Option<&Hit>, by: i64) -> bool {
        let field = hit.and_then(|h| self.sheet_entry(h));
        let to = field.and_then(|(r, entry)| entry.rolled(r, by));
        self.sheet.down = to.unwrap_or(self.sheet.down);
        to.is_some()
    }
    /// The scrollbar of the settings' textarea, where it is in sight.
    pub(super) fn sheet_field_bar(&self, f: &frame::Frame) -> Option<Bar> {
        let mut entries = f.paint.iter().filter_map(|p| p.entry(self));
        entries.find_map(|(r, entry)| entry.bar(r))
    }
}

#[cfg(test)]
mod tests;
