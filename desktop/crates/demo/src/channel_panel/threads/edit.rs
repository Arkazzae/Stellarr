//! A thread's message rewritten in the place it sits, with the channel's
//! `MessageEditor`: the keys are the composer's, a refusal keeps the
//! words, and one message is rewritten at a time, here or in the channel.
use super::*;
use crate::controls::State;
use crate::transcript::{EditInput, EditPart, EditSave, Editing, Front};

impl Reader {
    /// The message being rewritten.
    pub(super) fn editing(&self) -> Option<usize> {
        self.rows.iter().position(|row| row.edit.is_some())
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
        let view = self.thread_body();
        let (g, touch) = (&self.geometry, self.appearance.style.coarse);
        let Some(t) = self.panel.reader.as_mut() else {
            return;
        };
        for row in &mut t.rows {
            row.edit = None;
        }
        let Some(n) = t.position(id) else {
            return;
        };
        let across = t.across(view, g);
        t.rows[n].edit = Some(Box::new(Editing::new(text, across, touch)));
        t.edit_keys = true;
        t.selected = None;
        self.focus = Focus::default();
        self.panel.focused = true;
        self.panel.stop = None;
        self.reflow_thread();
        if let Some(t) = self.panel.reader.as_mut() {
            t.reveal(n, view.height);
        }
    }
    /// Closes the thread's editor, whose keyboard goes with it as on web.
    pub(crate) fn close_thread_edit(&mut self) {
        let Some(t) = self.panel.reader.as_mut() else {
            return;
        };
        let Some(n) = t.editing() else {
            return;
        };
        t.rows[n].edit = None;
        if std::mem::take(&mut t.edit_keys) {
            self.panel.keys(Keys::Elsewhere)
        }
        self.reflow_thread();
    }
    /// Saves what the editor holds; unchanged words just close it.
    fn save_thread_edit(&mut self) {
        let a = self.active;
        let Some(t) = self.panel.reader.as_mut().filter(|t| t.target.0 == a) else {
            return;
        };
        let Some(n) = t.editing() else {
            return;
        };
        let Some(id) = t.rows[n].wire().map(|m| m.id.clone()) else {
            return;
        };
        let Some(edit) = t.rows[n].edit.as_mut() else {
            return;
        };
        let text = match edit.save() {
            EditSave::Wait => return,
            EditSave::Close => return self.close_thread_edit(),
            EditSave::Refuse(why) => {
                edit.refuse(why);
                return self.reflow_thread();
            }
            EditSave::Send(text) => text,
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
                edit.failed();
            }
        } else {
            t.rows[n].edit = None;
            t.dirty = true;
            if std::mem::take(&mut t.edit_keys) {
                self.panel.keys(Keys::Elsewhere)
            }
        }
        self.reflow_thread();
        true
    }
    /// The field of the editor over message `n`.
    pub(super) fn thread_edit_field(&self, n: usize) -> Option<Rect> {
        let front = self.thread_front()?;
        let edit = front.messages.get(n)?.edit.as_ref()?;
        let (x, y) = front.words(n);
        let [(_, field), ..] = edit.rects(x, y);
        Some(field)
    }
    /// The wheel over an editor's words turns those that do not fit.
    pub(super) fn roll_thread_edit(&self, delta: i64) -> bool {
        let over = self.panel.pointer;
        let over = over.filter(|&(x, y)| self.thread_body().contains(x, y));
        let t = self.panel.reader.as_ref();
        let (Some((x, y)), Some(t)) = (over, t) else {
            return false;
        };
        t.editing().is_some_and(|n| {
            let field = self.thread_edit_field(n);
            let field = field.filter(|field| field.contains(x, y));
            field
                .zip(t.rows[n].edit.as_ref())
                .is_some_and(|(field, edit)| edit.roll(field, delta))
        })
    }
    /// A press in the words of message `n`'s editor takes the keys there and
    /// puts the caret under the pointer; a drag from there marks words.
    pub(super) fn point_thread_edit(&mut self, n: usize, extend: bool) {
        let field = self.thread_edit_field(n);
        let Some(t) = self.panel.reader.as_mut() else {
            return;
        };
        t.edit_keys = true;
        if let (Some(at), Some(field)) = (self.panel.pointer, field)
            && let Some(edit) = t.rows.get_mut(n).and_then(|row| row.edit.as_mut())
        {
            edit.point(&mut self.clicks, field, at, extend);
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
    /// The editor open in the thread, and where its words are.
    pub(crate) fn thread_edit_open(&self) -> Option<(Rect, &Editing)> {
        let t = self.panel.reader.as_ref()?;
        let n = t.editing()?;
        Some((self.thread_edit_field(n)?, t.rows[n].edit.as_deref()?))
    }
    /// The same while it has the keys.
    pub(crate) fn thread_edit_keys(&self) -> Option<(Rect, &Editing)> {
        let t = self.panel.reader.as_ref()?;
        let keys = t.edit_keys && self.panel.stop.is_none();
        self.thread_edit_open().filter(|_| keys)
    }
    /// The button is up over the thread's editor.
    pub(crate) fn thread_edit_let_go(&mut self) {
        let rows = self.panel.reader.iter_mut().flat_map(|t| &mut t.rows);
        for edit in rows.filter_map(|row| row.edit.as_mut()) {
            edit.draft.let_go()
        }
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
        let Some(t) = self.panel.reader.as_mut().filter(|t| t.edit_keys) else {
            return false;
        };
        let Some(n) = t.editing() else {
            t.edit_keys = false;
            return false;
        };
        let field = self.thread_edit_field(n);
        let edit = (self.panel.reader.as_mut()).and_then(|t| t.rows[n].edit.as_mut());
        let (Some(edit), Some(field)) = (edit, field) else {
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
    pub(crate) fn paint_thread_edit(&self, s: &mut Surface, front: &Front, n: usize) {
        let (Some(t), Some(edit)) = (&self.panel.reader, &front.messages[n].edit) else {
            return;
        };
        let pointed = t.hover.filter(|(m, _)| *m == n).and_then(|(_, part)| part);
        let keyed = self.thread_keyed();
        let look = |part: EditPart| {
            let target = RowTarget::Entry(Part::Edit(part));
            State {
                hot: pointed == Some(Part::Edit(part)),
                down: t.down.as_ref().is_some_and(|d| *d == (n, target)),
                focus: keyed == Some(part.on_row(n)),
                off: false,
            }
        };
        self.paint_editor(s, edit, front.words(n), &look);
    }
}
