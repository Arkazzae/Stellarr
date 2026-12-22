//! `MessageEditor`: a message rewritten in the place it sits. The keys are
//! the composer's: Enter saves, Shift+Enter breaks a line, Escape gives up.
//! A refusal keeps the editor open with the text intact, and the composer's
//! own draft is never touched.
use super::*;
use stellarr_ui::text::{centred, draw_weighted, weighted_width};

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
    /// How wide its box is: all of the message's block, which `--measure`
    /// holds only the words of.
    across: u32,
}
/// A part of an editor: its field, Cancel or Save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditPart {
    Field,
    Cancel,
    Save,
}
impl EditPart {
    /// The channel's control for this part on row `i`.
    fn on_row(self, i: usize) -> Control {
        match self {
            EditPart::Field => Control::EditField(i),
            EditPart::Cancel => Control::EditCancel(i),
            EditPart::Save => Control::EditSave(i),
        }
    }
}
/// What a key or words did to an editor.
pub(crate) enum EditInput {
    /// Not the editor's: it goes on.
    Ignored,
    /// Taken, the field as tall as it was.
    Kept,
    /// Taken; the field may have grown or shrunk.
    Changed,
    Close,
    Save,
}
/// What Save does with the field's words.
pub(crate) enum EditSave {
    /// Nothing: it is saving already, or emptied, and emptying a message
    /// is deleting it, which has its own button.
    Wait,
    /// The words are unchanged: the editor just closes.
    Close,
    Send(String),
}
impl Editing {
    /// An editor on `text`, `across` wide, the caret at its end and nothing
    /// selected.
    pub(crate) fn new(text: String, across: u32) -> Self {
        Self {
            draft: Draft {
                caret: text.len(),
                body: text.clone(),
                anchor: None,
            },
            original: text,
            saving: false,
            error: None,
            across,
        }
    }
    /// The block is `across` wide now.
    pub(crate) fn fit(&mut self, across: u32) {
        self.across = across;
    }
    /// The field, Cancel and Save of the editor over words that would
    /// start at `(x, y)`.
    pub(crate) fn rects(&self, x: i32, y: i32) -> [(EditPart, Rect); 3] {
        let field = self.field(x, y);
        let foot = field.y + field.height as i32 + FOOT;
        let end = x + self.across as i32 - INSIDE_X;
        let save = button_width(web!("common.save"));
        let cancel = button_width(web!("common.cancel"));
        let s = Rect::new(end - save as i32, foot, save, BUTTON);
        let c = Rect::new(s.x - 8 - cancel as i32, foot, cancel, BUTTON);
        [
            (EditPart::Field, field),
            (EditPart::Cancel, c),
            (EditPart::Save, s),
        ]
    }
    pub(crate) fn saving(&self) -> bool {
        self.saving
    }
    pub(crate) fn save(&self) -> EditSave {
        if self.saving || self.empty() {
            return EditSave::Wait;
        }
        let text = self.draft.body.trim().to_owned();
        if text == self.original.trim() {
            EditSave::Close
        } else {
            EditSave::Send(text)
        }
    }
    /// The words went out; the editor waits for the answer.
    pub(crate) fn sent(&mut self) {
        self.saving = true;
        self.error = None;
    }
    /// What the editor says when the server refused.
    pub(crate) fn problem(&self) -> Option<&'static str> {
        self.error
    }
    /// The server refused: the editor stays with the words and says so.
    pub(crate) fn refused(&mut self) {
        self.saving = false;
        self.error = Some(web!("message.edit.failed"));
    }
    /// A key or words for the field at `field`, and what a copy took. The
    /// keys are the composer's: Enter saves, Shift+Enter breaks a line,
    /// Escape gives up; while it saves only copying is left.
    pub(crate) fn input(
        &mut self,
        e: &Event,
        field: Rect,
        preedit: &mut String,
    ) -> (EditInput, Option<String>) {
        let saving = self.saving;
        let mut copy = None;
        let done = match e {
            Event::Key(Key::Escape) => EditInput::Close,
            Event::Key(Key::Enter) if preedit.is_empty() => EditInput::Save,
            Event::Preedit(value) => {
                preedit.clone_from(value);
                EditInput::Kept
            }
            Event::Text(value) if !saving => {
                preedit.clear();
                let mut value = value.replace("\r\n", "\n").replace(['\r', '\t'], " ");
                value.retain(|c| !c.is_control() || c == '\n');
                self.draft.insert_limited(&value, 32768);
                self.error = None;
                EditInput::Changed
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
                copy = self.draft.key_at(field, true, false, *key, false);
                if matches!(key, Key::Backspace | Key::Delete | Key::Cut) {
                    EditInput::Changed
                } else {
                    EditInput::Kept
                }
            }
            Event::Extend(key) => {
                copy = self.draft.key_at(field, true, false, *key, true);
                EditInput::Kept
            }
            Event::Key(Key::Submit) => EditInput::Save,
            Event::Key(Key::Bold | Key::Italic | Key::Strike | Key::Code) => EditInput::Kept,
            _ => EditInput::Ignored,
        };
        (done, copy)
    }
    fn field(&self, x: i32, y: i32) -> Rect {
        let w = self.across.saturating_sub(2 * INSIDE_X as u32).max(1);
        let probe = Rect::new(x, y, w, ROW);
        let lines = self.draft.lines(probe, false).len().clamp(1, MOST) as u32;
        Rect::new(x + INSIDE_X, y + TOP + INSIDE_Y, w, lines * ROW)
    }
    /// The box, its foot and the refusal under it, from the body's top.
    pub(crate) fn height(&self) -> u32 {
        let field = self.field(0, 0);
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
        let (x, y) = self.edit_origin(i);
        edit.rects(x, y)
            .into_iter()
            .map(|(part, r)| (part.on_row(i), r))
            .collect()
    }
    fn refit_row(&mut self, i: usize) {
        let (col, style) = (self.geometry.column(), self.appearance.style);
        let room = &mut self.rooms[self.active];
        if let Some(row) = room.messages.get(i) {
            let h = row.height(col, style);
            room.timeline.set_height(i, h);
        }
    }
    /// Fits an open editor to a block as wide as the window now leaves it.
    pub(crate) fn fit_inline_edit(&mut self) {
        let across = self.geometry.across();
        let rows = &mut self.rooms[self.active].messages;
        let open = |row: &Row| row.edit.as_ref().is_some_and(|e| e.across != across);
        let Some(i) = rows.iter().position(open) else {
            return;
        };
        if let Some(edit) = &mut rows[i].edit {
            edit.fit(across);
        }
        self.refit_row(i);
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
        // One message is rewritten at a time, here or in the thread.
        self.close_thread_edit();
        for j in 0..self.room().messages.len() {
            if j != i && self.room().messages[j].edit.is_some() {
                self.rooms[self.active].messages[j].edit = None;
                self.refit_row(j);
            }
        }
        self.rooms[self.active].messages[i].edit =
            Some(Box::new(Editing::new(text, self.geometry.across())));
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
        let text = match edit.save() {
            EditSave::Wait => return,
            EditSave::Close => return self.close_inline_edit(i),
            EditSave::Send(text) => text,
        };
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
        l.edits[a] = true;
        if let Some(edit) = &mut self.rooms[a].messages[i].edit {
            edit.sent();
        }
        self.refit_row(i);
        self.action = Some(Action::Edit(a, id, text));
    }
    /// The answer to a saved edit, in the channel or its thread. A refusal
    /// leaves the editor open with the text and says it failed; one for an
    /// editor closed while it saved goes to the notice line.
    pub(crate) fn finish_inline_edit(&mut self, index: usize, error: Option<&str>) {
        let Some(i) = self.rooms[index]
            .messages
            .iter()
            .position(|r| r.edit.as_ref().is_some_and(|e| e.saving))
        else {
            if !self.finish_thread_edit(index, error.is_some())
                && let (Some(msg), Some(l)) = (error, self.live.as_mut())
            {
                l.notice = msg.into();
            }
            return;
        };
        let row = &mut self.rooms[index].messages[i];
        if error.is_some() {
            if let Some(edit) = &mut row.edit {
                edit.refused();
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
    }
    /// While the field has focus it takes the keys and the text.
    pub(crate) fn inline_edit_event(&mut self, e: &Event) -> bool {
        let Some(Control::EditField(i)) = self.focus.focused else {
            return false;
        };
        if self.room().messages.get(i).is_none_or(|r| r.edit.is_none()) {
            self.focus.focused = None;
            return false;
        }
        let field = self
            .inline_edit_controls(i)
            .first()
            .map_or(Rect::new(0, 0, 1, ROW), |(_, r)| *r);
        let row = &mut self.rooms[self.active].messages[i];
        let Some(edit) = row.edit.as_mut() else {
            return false;
        };
        let (done, copy) = edit.input(e, field, &mut self.preedit);
        if let Some(data) = copy {
            self.action = Some(Action::Copy(data));
        }
        match done {
            EditInput::Ignored => return false,
            EditInput::Kept => {}
            EditInput::Changed => self.refit_row(i),
            EditInput::Close => self.close_inline_edit(i),
            EditInput::Save => self.save_inline_edit(i),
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
    /// Row `i`'s editor in the channel.
    pub(crate) fn paint_inline_edit(&self, s: &mut Surface, i: usize) {
        let Some(edit) = self.room().messages.get(i).and_then(|r| r.edit.as_ref()) else {
            return;
        };
        let look = |part: EditPart| {
            let c = part.on_row(i);
            (self.focus.hovered == Some(c), self.focus.focused == Some(c))
        };
        self.paint_editor(s, edit, self.edit_origin(i), &look);
    }
    /// `.msg-edit`: the field's surface with its line, the keys in the
    /// quietest voice, Cancel as a word and Save on the accent. `look`
    /// says whether the pointer and the keyboard are on each part.
    pub(crate) fn paint_editor(
        &self,
        s: &mut Surface,
        edit: &Editing,
        (x, y): (i32, i32),
        look: &dyn Fn(EditPart) -> (bool, bool),
    ) {
        let [(_, field), (_, cancel), (_, save)] = edit.rects(x, y);
        let foot = save.y;
        let frame = Rect::new(
            x,
            y + 2,
            edit.across,
            (foot + BUTTON as i32 + 9 - (y + 2)) as u32,
        );
        let focused = look(EditPart::Field).1;
        s.rounded(frame, 10, FIELD);
        s.border(frame, 10, 1, LINE);
        self.paint_draft(s, field, &edit.draft, "", focused && !edit.saving, None);
        let hint = web!("message.edit.hint");
        view::label(s, field.x, foot + 6, cancel.x - 8, hint, 12, DIM);
        let hot = |part| look(part).0;
        if hot(EditPart::Cancel) {
            s.rounded(cancel, BUTTON / 2, OVER);
        }
        let off = edit.saving || edit.empty();
        s.rounded(save, BUTTON / 2, if off { OVER } else { BRAND });
        for (part, r, label, ink) in [
            (
                EditPart::Cancel,
                cancel,
                web!("common.cancel"),
                if hot(EditPart::Cancel) { INK } else { DIM },
            ),
            (
                EditPart::Save,
                save,
                web!("common.save"),
                if off { DIM } else { ON_BRAND },
            ),
        ] {
            if look(part).1 {
                self.rail_focus_ring(s, r, BUTTON / 2, 0, false);
            }
            let w = weighted_width(label, 13, 600) as i32;
            draw_weighted(
                s,
                r.x + (r.width as i32 - w) / 2,
                r.y + centred(13, r.height),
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
                frame.y + frame.height as i32 + 9,
                x + edit.across as i32,
                error,
                13,
                RED,
            );
        }
    }
}
