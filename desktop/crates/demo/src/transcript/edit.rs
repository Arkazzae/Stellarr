//! `MessageEditor`: a message rewritten in the place it sits. The keys are
//! the composer's: Enter saves, Shift+Enter breaks a line, Escape gives up.
//! A refusal keeps the editor open with the text intact, and the composer's
//! own draft is never touched.
use super::*;
use stellarr_ui::text::{draw_weighted, weighted_width};

/// The field's lines, as the composer's.
const ROW: u32 = 22;
/// The field grows to eight lines, then scrolls.
const MOST: usize = 8;
/// `.msg-edit`: 2 px over it, 1 px border, 8 px inside, 10 px across.
const TOP: i32 = 3;
const INSIDE_Y: i32 = 8;
const INSIDE_X: i32 = 11;
/// `.msg-edit-foot`: 8 px under the field, 28 px buttons.
const FOOT: i32 = 8;
const BUTTON: u32 = 28;
/// The 8 px under the foot, the border and the 4 px margin under the box.
const BOTTOM: u32 = 13;
/// `.acc-answer.bad` under the box.
const ERROR: u32 = 22;

pub(crate) struct Editing {
    pub(crate) draft: Draft,
    /// What the message said when the editor opened.
    original: String,
    saving: bool,
    error: Option<&'static str>,
}
impl Editing {
    fn field(&self, x: i32, y: i32, column: u32) -> Rect {
        let w = column.saturating_sub(2 * INSIDE_X as u32).max(1);
        let probe = Rect::new(x, y, w, ROW);
        let lines = self.draft.lines(probe, false).len().clamp(1, MOST) as u32;
        Rect::new(x + INSIDE_X, y + TOP + INSIDE_Y, w, lines * ROW)
    }
    /// The box, its foot and the refusal under it, from the body's top.
    pub(crate) fn height(&self, column: u32) -> u32 {
        let field = self.field(0, 0, column);
        (field.y + field.height as i32 + FOOT) as u32
            + BUTTON
            + BOTTOM
            + if self.error.is_some() { ERROR } else { 0 }
    }
    fn empty(&self) -> bool {
        self.draft.body.trim().is_empty()
    }
}
fn button_width(label: &str) -> u32 {
    weighted_width(label, 13, 600) + 24
}

impl ChatScene {
    /// Where row `i`'s editor starts: the message's text would start there.
    fn edit_origin(&self, i: usize) -> (i32, i32) {
        let g = &self.geometry;
        let row = &self.room().messages[i];
        (
            g.viewport.x + g.padding() + 52,
            self.row_y(i) + row.body_top(self.appearance.style) as i32,
        )
    }
    /// The field, Cancel and Save of row `i`'s editor.
    pub(crate) fn inline_edit_controls(&self, i: usize) -> Vec<(Control, Rect)> {
        let Some(edit) = self.room().messages.get(i).and_then(|r| r.edit.as_ref()) else {
            return vec![];
        };
        let column = self.geometry.column();
        let (x, y) = self.edit_origin(i);
        let field = edit.field(x, y, column);
        let foot = field.y + field.height as i32 + FOOT;
        let end = x + column as i32 - INSIDE_X;
        let save = button_width(web!("common.save"));
        let cancel = button_width(web!("common.cancel"));
        let s = Rect::new(end - save as i32, foot, save, BUTTON);
        let c = Rect::new(s.x - 8 - cancel as i32, foot, cancel, BUTTON);
        vec![
            (Control::EditField(i), field),
            (Control::EditCancel(i), c),
            (Control::EditSave(i), s),
        ]
    }
    fn refit_row(&mut self, i: usize) {
        let (col, style) = (self.geometry.column(), self.appearance.style);
        let room = &mut self.rooms[self.active];
        if let Some(row) = room.messages.get(i) {
            let h = row.height(col, style);
            room.timeline.set_height(i, h);
        }
    }
    /// Opens the editor on row `i`, closing any other: what the message
    /// says now, the caret at its end and nothing selected.
    pub(crate) fn open_inline_edit(&mut self, i: usize) {
        if !self.viewer(i).edit() {
            return;
        }
        let Some(row) = self.room().messages.get(i) else {
            return;
        };
        let text = row
            .wire()
            .map_or_else(|| row.body.clone(), |m| m.content.clone());
        for j in 0..self.room().messages.len() {
            if j != i && self.room().messages[j].edit.is_some() {
                self.rooms[self.active].messages[j].edit = None;
                self.refit_row(j);
            }
        }
        self.rooms[self.active].messages[i].edit = Some(Box::new(Editing {
            draft: Draft {
                caret: text.len(),
                body: text.clone(),
                anchor: None,
            },
            original: text,
            saving: false,
            error: None,
        }));
        self.refit_row(i);
        self.focus.focused = Some(Control::EditField(i));
        self.reveal_inline_edit(i);
    }
    /// Scrolls the editor into view, as focus would.
    fn reveal_inline_edit(&mut self, i: usize) {
        let v = self.geometry.viewport;
        let top = self.row_y(i);
        let bottom = top + self.room().timeline.height(i) as i32;
        let below = bottom - (v.y + v.height as i32);
        if below > 0 {
            self.scroll_by(i64::from(below));
        } else if top < v.y {
            self.scroll_by(i64::from(top - v.y));
        }
    }
    pub(crate) fn close_inline_edit(&mut self, i: usize) {
        let Some(row) = self.rooms[self.active].messages.get_mut(i) else {
            return;
        };
        if row.edit.take().is_none() {
            return;
        }
        self.refit_row(i);
        if entry_of(self.focus.focused.unwrap_or_default()) == Some(i) {
            self.focus.focused = (!self.no_text()).then_some(Control::Input);
        }
    }
    /// Saves what the field holds. Emptying a message is deleting it, which
    /// has its own button; an unchanged message just closes the editor.
    pub(crate) fn save_inline_edit(&mut self, i: usize) {
        let a = self.active;
        let Some(edit) = self.rooms[a].messages.get(i).and_then(|r| r.edit.as_ref()) else {
            return;
        };
        if edit.saving || edit.empty() {
            return;
        }
        let text = edit.draft.body.trim().to_owned();
        if text == edit.original.trim() {
            self.close_inline_edit(i);
            return;
        }
        let id = self.rooms[a].messages[i].id(i);
        let Some(l) = &mut self.live else {
            let row = &mut self.rooms[a].messages[i];
            row.rich = inline::Rich::parse(&text);
            row.body = text;
            row.edited = true;
            self.close_inline_edit(i);
            return;
        };
        if l.pending[a].is_some() {
            return;
        }
        l.pending[a] = Some(text.clone());
        if let Some(edit) = &mut self.rooms[a].messages[i].edit {
            edit.saving = true;
            edit.error = None;
        }
        self.refit_row(i);
        self.action = Some(Action::Edit(a, id, text));
    }
    /// The answer to a saved edit. A refusal leaves the editor open with
    /// the text and says it failed.
    pub(crate) fn finish_inline_edit(&mut self, index: usize, error: Option<&str>) -> bool {
        let Some(i) = self.rooms[index]
            .messages
            .iter()
            .position(|r| r.edit.as_ref().is_some_and(|e| e.saving))
        else {
            return false;
        };
        let row = &mut self.rooms[index].messages[i];
        if error.is_some() {
            if let Some(edit) = &mut row.edit {
                edit.saving = false;
                edit.error = Some(web!("message.edit.failed"));
            }
        } else {
            row.edit = None;
        }
        if index == self.active {
            self.refit_row(i);
            if error.is_none() && self.focus.focused.and_then(entry_of) == Some(i) {
                self.focus.focused = Some(Control::Input);
            }
        }
        true
    }
    /// While the field has focus it takes the keys and the text.
    pub(crate) fn inline_edit_event(&mut self, e: &Event) -> bool {
        let Some(Control::EditField(i)) = self.focus.focused else {
            return false;
        };
        let Some(edit) = self.room().messages.get(i).and_then(|r| r.edit.as_ref()) else {
            self.focus.focused = None;
            return false;
        };
        let saving = edit.saving;
        let field = self
            .inline_edit_controls(i)
            .first()
            .map_or(Rect::new(0, 0, 1, ROW), |(_, r)| *r);
        let mut copy = None;
        let changed = match e {
            Event::Key(Key::Escape) => {
                self.close_inline_edit(i);
                return true;
            }
            Event::Key(Key::Enter) if self.preedit.is_empty() => {
                self.save_inline_edit(i);
                return true;
            }
            Event::Preedit(value) => {
                self.preedit = value.clone();
                return true;
            }
            Event::Text(value) if !saving => {
                self.preedit.clear();
                let mut value = value.replace("\r\n", "\n").replace(['\r', '\t'], " ");
                value.retain(|c| !c.is_control() || c == '\n');
                let row = &mut self.rooms[self.active].messages[i];
                if let Some(edit) = &mut row.edit {
                    edit.draft.insert_limited(&value, 32768);
                    edit.error = None;
                }
                true
            }
            Event::Key(
                key @ (Key::Backspace
                | Key::Delete
                | Key::Left
                | Key::Right
                | Key::Up
                | Key::Down
                | Key::Home
                | Key::End
                | Key::SelectAll
                | Key::Cut
                | Key::Copy),
            ) if !saving || matches!(key, Key::Copy) => {
                let row = &mut self.rooms[self.active].messages[i];
                if let Some(edit) = &mut row.edit {
                    copy = edit.draft.key_at(field, true, false, *key, false);
                }
                matches!(key, Key::Backspace | Key::Delete | Key::Cut)
            }
            Event::Extend(key) => {
                let row = &mut self.rooms[self.active].messages[i];
                if let Some(edit) = &mut row.edit {
                    copy = edit.draft.key_at(field, true, false, *key, true);
                }
                false
            }
            Event::Key(Key::Bold | Key::Italic | Key::Strike | Key::Code | Key::Submit) => {
                if matches!(e, Event::Key(Key::Submit)) {
                    self.save_inline_edit(i);
                }
                return true;
            }
            _ => return false,
        };
        if let Some(data) = copy {
            self.action = Some(Action::Copy(data));
        }
        if changed {
            self.refit_row(i);
        }
        true
    }
    /// A press in the field puts the caret under the pointer.
    pub(crate) fn point_inline_edit(&mut self, i: usize) {
        let Some((x, y)) = self.pointer else { return };
        let Some(&(_, field)) = self.inline_edit_controls(i).first() else {
            return;
        };
        if let Some(edit) = &mut self.rooms[self.active].messages[i].edit
            && field.contains(x, y)
        {
            edit.draft.point_draft(field, x, y);
        }
    }
    /// `.msg-edit`: the field's surface with its line, the keys in the
    /// quietest voice, Cancel as a word and Save on the accent.
    pub(crate) fn paint_inline_edit(&self, s: &mut Surface, i: usize) {
        let Some(edit) = self.room().messages.get(i).and_then(|r| r.edit.as_ref()) else {
            return;
        };
        let controls = self.inline_edit_controls(i);
        let [(_, field), (cancel_c, cancel), (save_c, save)] = controls[..] else {
            return;
        };
        let column = self.geometry.column();
        let (x, y) = self.edit_origin(i);
        let foot = save.y;
        let frame = Rect::new(
            x,
            y + 2,
            column,
            (foot + BUTTON as i32 + 9 - (y + 2)) as u32,
        );
        let focused = self.focus.focused == Some(Control::EditField(i));
        s.rounded(frame, 10, FIELD);
        s.border(frame, 10, 1, LINE);
        self.paint_draft(s, field, &edit.draft, "", focused && !edit.saving, None);
        let hint = web!("message.edit.hint");
        view::label(s, field.x, foot + 6, cancel.x - 8, hint, 12, DIM);
        let hot = |c| self.focus.hovered == Some(c);
        if hot(cancel_c) {
            s.rounded(cancel, BUTTON / 2, OVER);
        }
        let off = edit.saving || edit.empty();
        s.rounded(save, BUTTON / 2, if off { OVER } else { BRAND });
        for (c, r, label, ink) in [
            (
                cancel_c,
                cancel,
                web!("common.cancel"),
                if hot(cancel_c) { INK } else { DIM },
            ),
            (
                save_c,
                save,
                web!("common.save"),
                if off { DIM } else { ON_BRAND },
            ),
        ] {
            if self.focus.focused == Some(c) {
                self.rail_focus_ring(s, r, BUTTON / 2, 0, false);
            }
            let w = weighted_width(label, 13, 600) as i32;
            draw_weighted(
                s,
                r.x + (r.width as i32 - w) / 2,
                r.y + 5,
                label,
                13,
                600,
                ink,
            );
        }
        if let Some(error) = edit.error {
            view::label(
                s,
                x,
                frame.y + frame.height as i32 + 6,
                x + column as i32,
                error,
                13,
                RED,
            );
        }
    }
}
