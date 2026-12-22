//! A thread's message rewritten in the place it sits, with the channel's
//! `MessageEditor`: the keys are the composer's, a refusal keeps the
//! words, and one message is rewritten at a time, here or in the channel.
use super::*;
use crate::controls::State;
use crate::transcript::{EditInput, EditPart, EditSave, Editing};

impl Reader {
    /// The message being rewritten.
    pub(super) fn editing(&self) -> Option<usize> {
        self.rows.iter().position(|row| row.edit.is_some())
    }
    /// Where message `n`'s words start, which its editor takes over.
    pub(super) fn words(&self, b: Rect, n: usize) -> (i32, i32) {
        let top = self.at(b, n) + self.rows[n].divider_inset() as i32 + 10;
        (b.x + 68, top + 23)
    }
    /// The field, Cancel and Save of message `n`'s editor.
    pub(super) fn edit_rects(&self, b: Rect, n: usize) -> Option<[(EditPart, Rect); 3]> {
        let edit = self.rows.get(n)?.edit.as_ref()?;
        let (x, y) = self.words(b, n);
        Some(edit.rects(x, y))
    }
    /// The part of message `n`'s editor under `(x, y)`.
    pub(super) fn edit_part(&self, b: Rect, n: usize, x: i32, y: i32) -> Option<EditPart> {
        self.edit_rects(b, n)?
            .into_iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|(part, _)| part)
    }
    /// The wheel over an editor's words turns those that do not fit.
    pub(super) fn roll_edit(&self, b: Rect, (x, y): (i32, i32), delta: i64) -> bool {
        let n = self.editing().filter(|_| b.contains(x, y));
        let rects = n.and_then(|n| Some((n, self.edit_rects(b, n)?)));
        rects.is_some_and(|(n, [(_, field), ..])| {
            let edit = self.rows[n].edit.as_ref();
            field.contains(x, y) && edit.is_some_and(|edit| edit.roll(field, delta))
        })
    }
    /// Scrolls message `n` into a body `height` tall.
    pub(super) fn reveal(&mut self, n: usize, height: u32) {
        let top = self.timeline.row_y(n);
        let bottom = self.timeline.row_y(n + 1) - i64::from(height);
        self.timeline
            .scroll_by(if top < 0 { top } else { bottom.max(0).min(top) });
    }
}

impl ChatScene {
    /// Opens the editor on message `id` of the open thread, closing any
    /// other: what the message says now, the caret at its end. The editor
    /// takes the keys.
    pub(crate) fn open_thread_edit(&mut self, id: &str) {
        let Some(row) = self.thread_message(id) else {
            return;
        };
        if !self.viewer_of(row).edit() {
            return;
        }
        let text = row
            .wire()
            .map_or_else(|| row.body.clone(), |m| m.content.clone());
        for i in 0..self.room().messages.len() {
            if self.room().messages[i].edit.is_some() {
                self.close_inline_edit(i);
            }
        }
        let b = self.thread_body();
        let touch = self.appearance.style.coarse;
        let Some(t) = self.panel.reader.as_mut() else {
            return;
        };
        for row in &mut t.rows {
            row.edit = None;
        }
        let Some(n) = t.position(id) else {
            return;
        };
        t.rows[n].edit = Some(Box::new(Editing::new(text, column(b), touch)));
        t.edit_keys = true;
        t.selected = None;
        self.focus = Focus::default();
        self.panel.focused = true;
        self.panel.stop = None;
        self.reflow_thread();
        if let Some(t) = self.panel.reader.as_mut() {
            t.reveal(n, b.height);
        }
    }
    /// Closes the thread's editor; the field takes the keys back.
    pub(crate) fn close_thread_edit(&mut self) {
        let Some(t) = self.panel.reader.as_mut() else {
            return;
        };
        let Some(n) = t.editing() else {
            return;
        };
        t.rows[n].edit = None;
        t.edit_keys = false;
        self.reflow_thread();
    }
    /// Saves what the editor holds; unchanged words just close it.
    fn save_thread_edit(&mut self) {
        let a = self.active;
        let Some(t) = self.panel.reader.as_ref().filter(|t| t.target.0 == a) else {
            return;
        };
        let Some(n) = t.editing() else {
            return;
        };
        let Some(id) = t.rows[n].wire().map(|m| m.id.clone()) else {
            return;
        };
        let text = match t.rows[n].edit.as_ref().map(|edit| edit.save()) {
            Some(EditSave::Send(text)) => text,
            Some(EditSave::Close) => return self.close_thread_edit(),
            Some(EditSave::Wait) | None => return,
        };
        let Some(l) = &mut self.live else {
            return;
        };
        if l.pending[a].is_some() {
            return;
        }
        l.pending[a] = Some(text.clone());
        l.edits[a] = true;
        if let Some(edit) = self
            .panel
            .reader
            .as_mut()
            .and_then(|t| t.rows[n].edit.as_mut())
        {
            edit.sent();
        }
        self.reflow_thread();
        self.action = Some(Action::Edit(a, id, text));
    }
    /// The answer to an edit saved in the thread of channel `index`. A
    /// refusal leaves the editor open with the words and says it failed;
    /// otherwise the thread reads its messages again. Whether an editor
    /// there was waiting for it.
    pub(crate) fn finish_thread_edit(&mut self, index: usize, failed: bool) -> bool {
        let Some(t) = self.panel.reader.as_mut() else {
            return false;
        };
        let saving = t
            .rows
            .iter()
            .position(|row| row.edit.as_ref().is_some_and(|e| e.saving()));
        let (true, Some(n)) = (t.target.0 == index, saving) else {
            return false;
        };
        if failed {
            if let Some(edit) = t.rows[n].edit.as_mut() {
                edit.refused();
            }
        } else {
            t.rows[n].edit = None;
            t.edit_keys = false;
            t.dirty = true;
        }
        self.reflow_thread();
        true
    }
    /// A press in the words of message `n`'s editor takes the keys there and
    /// puts the caret under the pointer; a drag from there marks words.
    pub(super) fn point_thread_edit(&mut self, n: usize, b: Rect, extend: bool) {
        let pointer = self.panel.pointer;
        let Some(t) = self.panel.reader.as_mut() else {
            return;
        };
        t.edit_keys = true;
        let field = t.edit_rects(b, n).map(|[(_, field), ..]| field);
        if let (Some(at), Some(field)) = (pointer, field)
            && let Some(edit) = t.rows.get_mut(n).and_then(|row| row.edit.as_mut())
        {
            edit.point(field, at, extend);
        }
    }
    /// A part of the thread's editor is pressed.
    pub(super) fn press_thread_edit(&mut self, part: EditPart) {
        match part {
            EditPart::Field => {}
            EditPart::Cancel => self.close_thread_edit(),
            EditPart::Save => self.save_thread_edit(),
        }
    }
    /// The editor's field and words while it has the keys.
    pub(crate) fn thread_edit_keys(&self) -> Option<(Rect, &Editing)> {
        let t = self.panel.reader.as_ref()?;
        if !t.edit_keys || self.panel.stop.is_some() {
            return None;
        }
        let n = t.editing()?;
        let [(_, field), ..] = t.edit_rects(self.thread_body(), n)?;
        Some((field, t.rows[n].edit.as_deref()?))
    }
    /// While the editor has the keys it takes them and the words, unless
    /// the keyboard went to one of the reader's buttons.
    pub(super) fn thread_edit_event(&mut self, e: &Event) -> bool {
        let typed = matches!(
            e,
            Event::Key(_) | Event::Text(_) | Event::Preedit(_) | Event::Extend(_)
        );
        if !typed || !self.panel.focused || self.panel.stop.is_some() {
            return false;
        }
        let b = self.thread_body();
        let Some(t) = self.panel.reader.as_mut() else {
            return false;
        };
        if !t.edit_keys {
            return false;
        }
        let Some(n) = t.editing() else {
            t.edit_keys = false;
            return false;
        };
        let Some([(_, field), ..]) = t.edit_rects(b, n) else {
            return false;
        };
        let Some(edit) = t.rows[n].edit.as_mut() else {
            return false;
        };
        let (done, copy) = edit.input(e, field, &mut self.preedit);
        if let Some(data) = copy {
            self.action = Some(Action::Copy(data));
        }
        match done {
            EditInput::Ignored => return false,
            EditInput::Kept => {}
            EditInput::Changed => self.reflow_thread(),
            EditInput::Close => self.close_thread_edit(),
            EditInput::Save => self.save_thread_edit(),
        }
        true
    }
    /// Message `n`'s editor in the place of its words.
    pub(super) fn paint_thread_edit(&self, s: &mut Surface, b: Rect, t: &Reader, n: usize) {
        let Some(edit) = t.rows[n].edit.as_ref() else {
            return;
        };
        let pointed = t.hover.filter(|(m, _)| *m == n).and_then(|(_, part)| part);
        let keys = t.edit_keys && self.panel.focused && self.panel.stop.is_none();
        let look = |part: EditPart| {
            let target = RowTarget::Entry(Part::Edit(part));
            State {
                hot: pointed == Some(Part::Edit(part)),
                down: t.down.as_ref().is_some_and(|d| *d == (n, target)),
                focus: part == EditPart::Field && keys,
                off: false,
            }
        };
        self.paint_editor(s, edit, t.words(b, n), &look);
    }
}
