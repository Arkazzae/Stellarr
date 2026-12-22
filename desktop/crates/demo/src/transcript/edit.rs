//! `MessageEditor`: a message rewritten in the place it sits. The keys are
//! the composer's: Enter saves, Shift+Enter breaks a line, Escape gives up.
//! A refusal keeps the editor open with the text intact, and the composer's
//! own draft is never touched.
use super::*;
use crate::composer::LineMemo;
use crate::controls::{self, Look, Place, State};
use crate::editor::Clicks;
use stellarr_ui::motion::Pose;
use stellarr_ui::text::{Face, LineBox};

/// `MAX_HEIGHT_PX`: the field grows to eight lines, then scrolls.
const MOST: u32 = 8 * 24;
/// `.msg-edit`: 2 px over it, 1 px border, 8 px inside, 10 px across.
const TOP: i32 = 3;
const INSIDE_Y: i32 = 8;
const INSIDE_X: i32 = 11;
/// `.msg-edit-foot`: 8 px under the field, with buttons of 28 px, or 44
/// for a finger.
const FOOT: i32 = 8;
const BUTTON: u32 = 28;
const TOUCH_BUTTON: u32 = 44;
/// `.msg-edit-hint`: the keys, 8 px before the buttons, on as many lines as
/// that leaves them, each in hundredths of a pixel.
const HINT: Face = Face::new(12, 400);
const HINT_LINE: u32 = 1920;
const HINT_GAP: u32 = 8;
/// The 8 px at the foot of the box and its border.
const END: u32 = 9;
/// The box's margins.
const ABOVE: i32 = 2;
const BELOW: u32 = 4;
/// `.acc-answer`: a refusal under the buttons, 8 px off, and its lines in
/// hundredths of a pixel.
const SAID: Face = Face::new(13, 400);
const SAID_LINE: u32 = 1950;
const SAID_GAP: u32 = 8;

pub(crate) struct Editing {
    pub(crate) draft: Draft,
    /// How many lines the draft takes, asked several times a frame.
    wrapped: LineMemo,
    /// What the message said when the editor opened.
    original: String,
    saving: bool,
    error: Option<&'static str>,
    /// How wide its box is: all of the message's block, which `--measure`
    /// holds only the words of.
    across: u32,
    /// Whether a finger works it (`pointer: coarse`).
    touch: bool,
    /// Opened with Up from the composer's field, which web has no key for:
    /// the caret is back there after it. Any other leaves no keyboard.
    pub(crate) from_field: bool,
}
/// A part of an editor: its field, Cancel or Save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditPart {
    Field,
    Cancel,
    Save,
}
impl EditPart {
    /// The control this part is on row `i`.
    pub(crate) fn on_row(self, i: usize) -> Control {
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
    /// No message holds as much: the editor stays and says this.
    Refuse(&'static str),
    Send(String),
}
impl Editing {
    /// An editor on `text`, `across` wide, the caret at its end and nothing
    /// selected.
    pub(crate) fn new(text: String, across: u32, touch: bool) -> Self {
        let mut draft = Draft::kept(&text);
        draft.remember();
        Self {
            draft,
            wrapped: LineMemo::default(),
            original: text,
            saving: false,
            error: None,
            across,
            touch,
            from_field: false,
        }
    }
    /// The block is `across` wide now, and a finger works it or does not.
    pub(crate) fn fit(&mut self, across: u32, touch: bool) {
        (self.across, self.touch) = (across, touch);
    }
    /// The field, Cancel and Save of the editor over words that would
    /// start at `(x, y)`.
    pub(crate) fn rects(&self, x: i32, y: i32) -> [(EditPart, Rect); 3] {
        let field = self.field(x, y);
        let foot = self.foot(x, y);
        let end = foot.x + foot.width as i32;
        let (cancel, save) = buttons();
        let top = foot.y + (foot.height - self.button()) as i32 / 2;
        let s = Rect::new(end - save as i32, top, save, self.button());
        let c = Rect::new(s.x - 8 - cancel as i32, top, cancel, self.button());
        [
            (EditPart::Field, field),
            (EditPart::Cancel, c),
            (EditPart::Save, s),
        ]
    }
    pub(crate) fn saving(&self) -> bool {
        self.saving
    }
    /// More than a message of words takes goes as a block of code, in the
    /// language it looks like, as a new message does.
    pub(crate) fn save(&self) -> EditSave {
        if self.saving || self.empty() {
            return EditSave::Wait;
        }
        if self.draft.body.trim() == self.original.trim() {
            return EditSave::Close;
        }
        let content = self.draft.content();
        match Draft::refused(&content) {
            Some(why) => EditSave::Refuse(why),
            None => EditSave::Send(content),
        }
    }
    /// The words went out; the editor waits for the answer.
    pub(crate) fn sent(&mut self) {
        self.saving = true;
        self.error = None;
    }
    /// Why the last save did not go through.
    pub(crate) fn problem(&self) -> Option<&'static str> {
        self.error
    }
    /// The words did not go out, or the server refused them: the editor
    /// stays with them and says why.
    pub(crate) fn refuse(&mut self, why: &'static str) {
        self.saving = false;
        self.error = Some(why);
    }
    /// The server's refusal.
    pub(crate) fn failed(&mut self) {
        self.refuse(web!("message.edit.failed"))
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
        let (saving, hand) = (self.saving, self.hand());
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
                let value = self.draft.taken(value);
                self.draft.write(&value);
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
                | Key::Undo
                | Key::Redo
                | Key::Copy
                | Key::Far(_)),
            ) if !saving || matches!(key, Key::Copy) => {
                copy = self.draft.key_at(field, hand, *key, false);
                if key.erases() || matches!(key, Key::Cut | Key::Undo | Key::Redo) {
                    EditInput::Changed
                } else {
                    EditInput::Kept
                }
            }
            Event::Extend(key) => {
                copy = self.draft.key_at(field, hand, *key, true);
                EditInput::Kept
            }
            Event::Key(Key::Submit) => EditInput::Save,
            Event::Key(Key::Bold | Key::Italic | Key::Strike | Key::Code) => EditInput::Kept,
            _ => EditInput::Ignored,
        };
        (done, copy)
    }
    /// How its words are set.
    pub(crate) fn hand(&self) -> Hand {
        Hand::rewriting(self.touch)
    }
    /// A press at `at` in `field`, or a `drag` from the last one.
    pub(crate) fn point(&mut self, clicks: &mut Clicks, field: Rect, at: (i32, i32), drag: bool) {
        if !self.saving {
            let hand = self.hand();
            self.draft.point(clicks, (field, hand), at, drag)
        }
    }
    /// The wheel turns words that do not fit. False when all of them show.
    pub(crate) fn roll(&self, field: Rect, delta: i64) -> bool {
        self.draft.roll(field, self.hand(), delta, false)
    }
    fn button(&self) -> u32 {
        if self.touch { TOUCH_BUTTON } else { BUTTON }
    }
    /// How wide what stands in the box is.
    fn inside(&self) -> u32 {
        self.across.saturating_sub(2 * INSIDE_X as u32).max(1)
    }
    fn field(&self, x: i32, y: i32) -> Rect {
        let w = self.inside();
        let lines = self.wrapped.count(&self.draft, w, self.hand());
        let high = self.hand().tall(lines).min(MOST);
        Rect::new(x + INSIDE_X, y + TOP + INSIDE_Y, w, high)
    }
    /// The keys' names as they break beside the buttons. They are nothing to
    /// a finger.
    fn hint(&self) -> impl Iterator<Item = &'static str> {
        let (cancel, save) = buttons();
        let taken = HINT_GAP + cancel + 8 + save;
        let width = self.inside().saturating_sub(taken);
        let hint = web!("message.edit.hint");
        let shown = (!self.touch).then(|| HINT.wrap_words(hint, width));
        shown.into_iter().flatten()
    }
    /// The line under the field: the keys and the buttons, each in the
    /// middle of the taller.
    fn foot(&self, x: i32, y: i32) -> Rect {
        let field = self.field(x, y);
        let hint = (self.hint().count() as u32 * HINT_LINE + 50) / 100;
        let top = field.y + field.height as i32 + FOOT;
        Rect::new(field.x, top, field.width, self.button().max(hint))
    }
    /// The box with what is around it, from the body's top.
    pub(crate) fn height(&self) -> u32 {
        let frame = self.frame(0, 0);
        frame.y as u32 + frame.height + BELOW
    }
    /// The box, over words that would start at `(x, y)`.
    fn frame(&self, x: i32, y: i32) -> Rect {
        let top = y + ABOVE;
        let foot = self.foot(x, y);
        let foot = (foot.y - top) as u32 + foot.height;
        let said = self.error.map_or(0, |error| {
            let lines = SAID.line_count(error, self.inside());
            SAID_GAP + (lines * SAID_LINE).div_ceil(100)
        });
        Rect::new(x, top, self.across, foot + said + END)
    }
    fn empty(&self) -> bool {
        self.draft.body.trim().is_empty()
    }
}
/// How wide Cancel and Save are.
fn buttons() -> (u32, u32) {
    let width = |label| Face::new(13, 600).width(label) + 24;
    (width(web!("common.cancel")), width(web!("common.save")))
}

impl ChatScene {
    /// The field, Cancel and Save of the editor on row `i` of `front`.
    pub(super) fn edit_stops(&self, front: &Front, i: usize) -> Vec<(Control, Rect)> {
        let Some(edit) = front.messages.get(i).and_then(|r| r.edit.as_ref()) else {
            return vec![];
        };
        // It starts where the message's text would.
        let (x, y) = front.words(i);
        edit.rects(x, y)
            .into_iter()
            .map(|(part, r)| (part.on_row(i), r))
            .collect()
    }
    /// The same of the channel's row `i`.
    pub(crate) fn inline_edit_controls(&self, i: usize) -> Vec<(Control, Rect)> {
        self.edit_stops(&self.channel_front(), i)
    }
    fn refit_row(&mut self, i: usize) {
        let (col, style) = (self.geometry.column(), self.appearance.style);
        let room = &mut self.rooms[self.active];
        if let Some(row) = room.messages.get(i) {
            let h = row.height(col, style);
            room.timeline.set_height(i, h);
        }
    }
    /// Fits an open editor to a block as wide as the window now leaves it,
    /// and to what points at it.
    pub(crate) fn fit_inline_edit(&mut self) {
        let (across, touch) = (self.geometry.across(), self.appearance.style.coarse);
        let rows = &mut self.rooms[self.active].messages;
        let other = |e: &Editing| (e.across, e.touch) != (across, touch);
        let open = |row: &Row| row.edit.as_ref().is_some_and(|e| other(e));
        let Some(i) = rows.iter().position(open) else {
            return;
        };
        if let Some(edit) = &mut rows[i].edit {
            edit.fit(across, touch);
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
        let (across, touch) = (self.geometry.across(), self.appearance.style.coarse);
        self.rooms[self.active].messages[i].edit =
            Some(Box::new(Editing::new(text, across, touch)));
        self.refit_row(i);
        self.focus.focused = Some(Control::EditField(i));
        self.reveal_inline_edit(i);
    }
    /// Scrolls the editor into view, as focus would.
    fn reveal_inline_edit(&mut self, i: usize) {
        let v = self.geometry.viewport;
        let top = self.channel_front().row_top(i);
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
        let Some(edit) = row.edit.take() else {
            return;
        };
        self.refit_row(i);
        if entry_of(self.focus.focused.unwrap_or_default()) == Some(i) {
            self.focus.focused = edit.from_field.then_some(Control::Input);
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
            EditSave::Refuse(why) => {
                if let Some(edit) = &mut self.rooms[a].messages[i].edit {
                    edit.refuse(why)
                }
                return self.refit_row(i);
            }
            EditSave::Send(text) => text,
        };
        let id = self.rooms[a].messages[i].id(i);
        let Some(l) = &mut self.live else {
            let row = &mut self.rooms[a].messages[i];
            row.rich = inline::Rich::parse(&text, true);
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
        let mut back = None;
        if error.is_some() {
            if let Some(edit) = &mut row.edit {
                edit.failed();
            }
        } else {
            let edit = row.edit.take();
            back = (edit.filter(|e| e.from_field)).map(|_| Control::Input);
        }
        if index == self.active {
            self.refit_row(i);
            if error.is_none() && self.focus.focused.and_then(entry_of) == Some(i) {
                self.focus.focused = back;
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
            .map_or(Rect::new(0, 0, 1, 1), |(_, r)| *r);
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
    /// The editor open among the channel's messages, and where its words are.
    pub(crate) fn inline_edit_open(&self) -> Option<(Rect, &Editing)> {
        let rows = &self.room().messages;
        let i = rows.iter().position(|row| row.edit.is_some())?;
        let (_, field) = *self.inline_edit_controls(i).first()?;
        Some((field, rows[i].edit.as_deref()?))
    }
    /// The editor with the keyboard, and where its words are.
    pub(crate) fn inline_editor(&self) -> Option<(Rect, &Editing)> {
        let Some(Control::EditField(i)) = self.focus.focused else {
            return None;
        };
        let edit = self.room().messages.get(i)?.edit.as_deref()?;
        Some((self.inline_edit_controls(i).first()?.1, edit))
    }
    /// A press in row `i`'s field puts the caret under the pointer, and a
    /// drag from there marks words.
    pub(crate) fn point_inline_edit(&mut self, i: usize, extend: bool) {
        let Some(at) = self.pointer else { return };
        let Some(&(_, field)) = self.inline_edit_controls(i).first() else {
            return;
        };
        if let Some(edit) = &mut self.rooms[self.active].messages[i].edit {
            edit.point(&mut self.clicks, field, at, extend);
        }
    }
    /// The wheel over an editor's field.
    pub(crate) fn roll_inline_edit(&self, delta: i64) -> bool {
        let Some(Control::EditField(i)) = self.hit() else {
            return false;
        };
        let edit = self.room().messages[i].edit.as_ref();
        let field = self.inline_edit_controls(i).first().map(|(_, r)| *r);
        edit.zip(field)
            .is_some_and(|(edit, field)| edit.roll(field, delta))
    }
    /// The editor over row `i` of `front`.
    pub(crate) fn paint_inline_edit(&self, s: &mut Surface, front: &Front, i: usize) {
        let Some(edit) = &front.messages[i].edit else {
            return;
        };
        let look = |part: EditPart| {
            let c = Some(part.on_row(i));
            State {
                hot: self.focus.hovered == c,
                down: self.focus.pressed == c,
                focus: self.focus.focused == c,
                off: false,
            }
        };
        self.paint_editor(s, edit, front.words(i), &look);
    }
    /// `.msg-edit`: the field's surface with its line, the keys in the
    /// quietest voice, Cancel as a word and Save on its edge. `look` says
    /// what the pointer and the keyboard do to each part.
    pub(crate) fn paint_editor(
        &self,
        s: &mut Surface,
        edit: &Editing,
        (x, y): (i32, i32),
        look: &dyn Fn(EditPart) -> State,
    ) {
        let [(_, field), (_, cancel), (_, save)] = edit.rects(x, y);
        let frame = edit.frame(x, y);
        s.rounded(frame, 10, FIELD);
        s.border(frame, 10, 1, LINE);
        let still = Pose::faded(if edit.saving { 0.6 } else { 1. });
        let typing = look(EditPart::Field).focus && !edit.saving;
        s.group(still, field, |s| {
            self.paint_draft(s, field, &edit.draft, edit.hand(), "", typing)
        });
        let foot = edit.foot(x, y);
        let lines = edit.hint().count() as u32;
        let over = (100 * foot.height).saturating_sub(lines * HINT_LINE) / 2;
        for (i, line) in edit.hint().enumerate() {
            let below = over + i as u32 * HINT_LINE;
            let at = LineBox::below(12, HINT_LINE, foot.y, below as i32);
            HINT.draw(s, foot.x, at, line, DIM);
        }
        let kit = self.kit(Place::Room, FIELD);
        let state = |part| {
            let at = look(part);
            State {
                focus: self.keyed(at.focus),
                ..at
            }
        };
        let cancels = controls::Button::new(Look::Quiet, web!("common.cancel")).small();
        kit.button(s, cancel, &cancels, state(EditPart::Cancel));
        let saves = controls::Button::new(Look::Primary, web!("common.save")).small();
        let (at, shown) = if edit.saving || edit.empty() {
            (State::default(), 0.45)
        } else {
            (state(EditPart::Save), 1.)
        };
        s.group(Pose::faded(shown), save, |s| {
            kit.button(s, save, &saves, at)
        });
        if let Some(error) = edit.error {
            let top = foot.y + (foot.height + SAID_GAP) as i32;
            for (i, line) in SAID.wrap(error, edit.inside()).enumerate() {
                let at = LineBox::below(13, SAID_LINE, top, (i as u32 * SAID_LINE) as i32);
                SAID.draw(s, field.x, at, line, RED);
            }
        }
    }
}
