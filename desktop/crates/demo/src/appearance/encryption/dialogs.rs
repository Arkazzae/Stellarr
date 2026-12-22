//! The encryption dialogs over the settings: opening the key backup, what new
//! keys cost, and a new recovery code to save. After the web's
//! `EncryptionDialogs`, on the shared cards.
//!
//! What is typed reaches the card as dots alone, and the new code not at
//! all: both are painted from their `Secret` or draft and never copied into
//! a label. A screen reader gets the new code, as it stands on the screen to
//! be written down, and only while the screen is not shared.
use super::*;
use crate::accessibility::typed::Wrap;
use crate::accessibility::{Snapshot, Target as Access};
use crate::chat_ops::card::{
    BIG, Card, Deed, Entry, Fit, Heard, Mark, Pen, Piece, Row, Said, Short, Stir, foot, unmasked,
};
use crate::controls::Screen;
use crate::dialog::{SHORT, show};
use crate::settings_frame::Dragged;
use accesskit::Role;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    Close,
    Cancel,
    Submit,
    /// The code, the PIN or the password typed.
    Input,
    /// `enc-link`: nothing is left to open the backup with.
    Forgot,
    /// The new code, which is only there to be read and copied.
    Code,
    /// The box saying the new code is kept.
    Saved,
}

/// `.enc-body`'s gap between its parts.
const GAP: u32 = 16;
/// `.enc-err` and `.enc-note`.
const SMALL: Face = Face::regular(13);
const SMALL_LINE: u32 = 1885;
/// The lines a textarea of three rows holds.
const ROWS: usize = 3;

/// `.set-input`'s letters.
pub(super) fn letters(screen: Screen) -> Face {
    if screen.large() {
        BIG
    } else {
        Face::regular(14)
    }
}
/// `.fld-lab` over a field.
fn label(p: &mut Pen<Hit>, text: &str) {
    let face = Face::new(11, 700).tracking(90);
    p.text(p.x, Row::at(p.y, 1760), text, face, DIM);
    p.y += 17.6 + 9.;
}
/// A box in the column `tall` hundredths of a pixel high.
fn row(p: &mut Pen<Hit>, tall: u32) -> Rect {
    let top = p.top();
    p.y += tall as f32 / 100.;
    Rect::new(p.x, top, p.w, (p.top() - top) as u32)
}
/// `.set-input` for a secret, 11 and 14 px round a line of `face`.
fn field(p: &mut Pen<Hit>, name: &str, why: &str, d: &Draft, face: Face, off: bool) {
    let r = row(p, 2400 + 160 * face.size());
    let said = Said::new(Role::PasswordInput, name).refused(why);
    p.stop(r, Hit::Input, off, said);
    p.pieces.push(Piece::Well(r, Hit::Input, Well::Set, false));
    let text = Rect::new(r.x + 15, r.y, r.width.saturating_sub(30), r.height);
    let entry = Entry::masked(Hit::Input, d, face);
    p.pieces.push(Piece::Entry(text, entry));
}
/// `PinInput`: a box for every digit, the next one lit.
struct Pin<'a> {
    typed: usize,
    full: bool,
    lit: bool,
    /// Why the last one was not taken, or nothing.
    refused: &'a str,
    off: bool,
    danger: Color,
}
/// The box of the `i`th digit: 8 px between them, and as much again in the
/// middle.
fn digit(all: Rect, i: usize) -> Rect {
    let w = (all.width - 6 * 8) / PIN as u32;
    let x = all.x + i as i32 * (w as i32 + 8) + if i > 2 { 8 } else { 0 };
    Rect::new(x, all.y, w, all.height)
}
impl Pin<'_> {
    fn place(&self, p: &mut Pen<Hit>) {
        let (w, h) = if self.full { (40, 48) } else { (44, 52) };
        let wide = PIN as u32 * w + 5 * 8 + 8;
        let left = p.x + (p.w as i32 - wide as i32) / 2;
        let all = Rect::new(left, p.top(), wide, h);
        let wrong = !self.refused.is_empty();
        let mut boxes = vec![];
        for i in 0..PIN {
            let r = digit(all, i);
            let next = self.lit && i == self.typed;
            if next {
                boxes.push(Piece::Halo(r, 10, SOFT));
            }
            let line = match (wrong, next) {
                (true, _) => self.danger,
                (_, true) => BRAND,
                _ => LINE,
            };
            boxes.push(Piece::Plate(r, 10, FIELD, Some(line)));
            if i < self.typed {
                let (dx, dy) = ((w as i32 - 10) / 2, (h as i32 - 10) / 2);
                let ink = if wrong { RED } else { INK };
                let dot = Rect::new(r.x + dx, r.y + dy, 10, 10);
                boxes.push(Piece::Plate(dot, 5, ink, None));
            }
        }
        if self.off {
            p.pieces.push(Piece::Group(all, Stir::Faded(60), boxes));
        } else {
            p.pieces.append(&mut boxes);
        }
        let said = Said::new(Role::PasswordInput, web!("e2ee.pin.label"));
        let said = said.refused(self.refused);
        p.stop(all, Hit::Input, self.off, said);
        p.skip(h);
    }
}
/// `.enc-link`, in the middle of the column.
fn link(p: &mut Pen<Hit>, text: &'static str, off: bool) {
    let face = Face::new(13, 500);
    let wide = face.width(text);
    let r = row(p, 2080);
    let at = Rect::new(
        r.x + (r.width as i32 - wide as i32) / 2,
        r.y,
        wide,
        r.height,
    );
    p.stop(at, Hit::Forgot, off, Said::button(text));
    p.pieces.push(Piece::Tile {
        at,
        hit: Some(Hit::Forgot),
        radius: 0,
        fill: (Color::default(), Color::default()),
        ink: (LILAC, LILAC),
        mark: Mark::Letters(text.into(), face),
        off,
    });
}
/// The browser's checkbox and the words beside it, which work it too.
fn tick(p: &mut Pen<Hit>, text: &'static str, on: bool, off: bool) {
    let face = Face::regular(15);
    let from = (p.x, p.top());
    // The box, 13 px, and a space stand before the first word.
    let first = face.wrap(text, p.w.saturating_sub(17)).next().unwrap_or("");
    p.text(p.x + 17, Row::at(p.y, 2400), first, face, INK);
    p.y += 24.;
    let rest = text[first.len()..].trim_start();
    if !rest.is_empty() {
        p.para(rest, face, 2400, INK);
    }
    let all = Rect::new(from.0, from.1, p.w, (p.top() - from.1) as u32);
    let at = Rect::new(from.0, from.1 + 5, 13, 13);
    p.stop(all, Hit::Saved, off, Said::new(Role::CheckBox, text).on(on));
    p.pieces.push(Piece::Tick {
        at,
        row: all,
        hit: Hit::Saved,
        round: false,
        on,
        off,
    });
}
/// What stands in the new code's place while the screen is shared.
fn hidden() -> &'static str {
    tr!(
        "Ukryto podczas udostępniania ekranu.",
        "Hidden while sharing your screen.",
        "Während der Bildschirmfreigabe verborgen."
    )
}
/// The new code's lines in a box `room` px wide inside: a line breaks after
/// a dash, as it does in the browser. Joined they are the code.
pub(super) fn code_lines(code: &str, face: Face, room: u32) -> Vec<&str> {
    let mut lines = vec![];
    let (mut start, mut fits) = (0, 0);
    let ends = code.match_indices('-').map(|(i, dash)| i + dash.len());
    for to in ends.chain([code.len()]) {
        if fits > start && face.width(&code[start..to]) > room {
            lines.push(&code[start..fits]);
            start = fits;
        }
        fits = to;
    }
    lines.push(&code[start..]);
    lines
}

impl Encryption {
    /// One of the dialogs is open.
    pub(in crate::appearance) fn asks(&self) -> bool {
        !matches!(self.step, Step::Status)
    }
    /// The keyboard is on one of the web's fields: what is typed, the code to
    /// copy, or the box that says it is kept.
    pub(in crate::appearance) fn on_field(&self) -> bool {
        let on = self.hold.focus;
        matches!(on, Some(Hit::Input | Hit::Code | Hit::Saved))
    }
    /// What the main button sends could be sent, as the web enables it.
    fn ready(&self) -> bool {
        if self.waiting() {
            return false;
        }
        match &self.step {
            Step::Unlock { pin: true } => {
                let typed = &self.field.body;
                typed.len() == PIN && typed.bytes().all(|b| b.is_ascii_digit())
            }
            // 64 hexadecimal digits, however they are grouped.
            Step::Unlock { pin: false } => {
                let mut typed = self.field.body.chars();
                let count = typed.try_fold(0, |n, c| match c {
                    '-' => Some(n),
                    c if c.is_whitespace() => Some(n),
                    c => c.is_ascii_hexdigit().then_some(n + 1),
                });
                count == Some(64)
            }
            Step::Code {
                saved,
                ticket,
                password,
                ..
            } => *saved && (ticket.is_none() || !*password || self.typed()),
            Step::Status | Step::Forgot => true,
        }
    }
    /// The field takes keys in this step.
    pub(super) fn typing(&self) -> bool {
        match &self.step {
            Step::Unlock { .. } => !self.dead(),
            Step::Code {
                ticket, password, ..
            } => ticket.is_some() && *password,
            _ => false,
        }
    }
    /// Nothing opens the backup any more, so only new keys help.
    fn dead(&self) -> bool {
        matches!(self.step, Step::Unlock { .. })
            && matches!(
                self.error,
                Some(Trouble::Said(
                    BACKUP_DELETED | BACKUP_MISSING | BACKUP_UNUSABLE
                ))
            )
    }
}

impl ChatScene {
    /// The open dialog; none while the pane alone is there.
    pub(super) fn encryption_card(&self) -> Option<Card<Hit>> {
        let e = &self.appearance.encryption;
        let off = e.waiting();
        let fit = Fit::of(self, 448);
        let face = letters(fit.screen);
        let (title, detail, deed, look) = match &e.step {
            Step::Status => return None,
            Step::Unlock { pin } => (
                web!("e2ee.unlock.title"),
                if *pin {
                    web!("e2ee.migrate.unlock")
                } else {
                    web!("e2ee.unlock.detail")
                },
                match (e.dead(), off) {
                    (true, _) => web!("e2ee.forgot.submit"),
                    (_, true) => web!("e2ee.unlock.working"),
                    _ => web!("e2ee.unlock.submit"),
                },
                if e.dead() {
                    Look::Destroy
                } else {
                    Look::Primary
                },
            ),
            Step::Forgot => (
                web!("e2ee.forgot.title"),
                web!("e2ee.forgot.detail"),
                web!("e2ee.forgot.submit"),
                Look::Destroy,
            ),
            Step::Code { legacy, reset, .. } => (
                if *reset {
                    web!("e2ee.reset.title")
                } else {
                    web!("e2ee.setup.title")
                },
                match (legacy, reset) {
                    (true, _) => web!("e2ee.migrate.detail"),
                    (_, true) => web!("e2ee.forgot.note"),
                    _ => web!("e2ee.setup.detail"),
                },
                if off {
                    web!("e2ee.setup.working")
                } else {
                    web!("e2ee.setup.done")
                },
                if *reset { Look::Destroy } else { Look::Primary },
            ),
        };
        let answer = |look, label| Deed::new(Place::Foot, look, label);
        let ready = e.dead() || e.ready();
        let short = Short {
            title,
            detail,
            close: (Hit::Close, off),
            foot: vec![
                (
                    Hit::Cancel,
                    answer(Look::Plain, web!("common.cancel")).off(off),
                ),
                (Hit::Submit, answer(look, deed).off(!ready)),
            ],
            scroll: e.hold.scroll,
        };
        let body = |p: &mut Pen<Hit>| {
            self.encryption_body(p, face, fit.full);
        };
        let mut card = fit.short(short, body);
        if !card.full {
            card.line = self.appearance.tones.line_subtle;
        }
        Some(card)
    }
    /// What stands between the head and the answers.
    fn encryption_body(&self, p: &mut Pen<Hit>, face: Face, full: bool) {
        let e = &self.appearance.encryption;
        let off = e.waiting();
        let refused = e.error.map(Trouble::words).unwrap_or_default();
        let mut gap = 0;
        let mut next = |p: &mut Pen<Hit>| {
            p.skip(gap);
            gap = GAP;
        };
        match &e.step {
            Step::Status => {}
            Step::Forgot => {
                next(p);
                p.para(web!("e2ee.forgot.note"), SMALL, SMALL_LINE, DIM);
            }
            Step::Unlock { .. } if e.dead() => {}
            Step::Unlock { pin: true } => {
                next(p);
                let pin = Pin {
                    typed: e.field.body.len(),
                    full,
                    lit: !off && e.hold.focus == Some(Hit::Input),
                    refused: &refused,
                    off,
                    danger: self.appearance.tones.danger_line,
                };
                pin.place(p);
            }
            Step::Unlock { pin: false } => {
                next(p);
                let name = web!("e2ee.recovery.label");
                label(p, name);
                field(p, name, "", &e.field, face, off);
            }
            Step::Code {
                code,
                ticket,
                password,
                saved,
                ..
            } => {
                next(p);
                let name = web!("e2ee.recovery.label");
                label(p, name);
                // Only the number of lines is read here; the code is drawn
                // from the secret when painting.
                let room = p.w.saturating_sub(30);
                let lines = code_lines(code.reveal(), face, room).len().max(ROWS);
                let r = row(p, 2400 + 160 * face.size() * lines as u32);
                let said = Said::new(Role::MultilineTextInput, name);
                p.stop(r, Hit::Code, false, said);
                p.pieces.push(Piece::Well(r, Hit::Code, Well::Set, false));
                next(p);
                tick(p, web!("e2ee.recovery.saved"), *saved, off);
                if ticket.is_some() && *password {
                    next(p);
                    let name = web!("e2ee.password.label");
                    label(p, name);
                    // What was refused may have been the change itself.
                    let own = e.error == Some(Trouble::Said(WRONG_PASSWORD));
                    let why = if own { &*refused } else { "" };
                    field(p, name, why, &e.field, face, off);
                }
            }
        }
        if !refused.is_empty() {
            next(p);
            p.middle(&refused, SMALL, SMALL_LINE, RED, p.w);
        }
        if matches!(e.step, Step::Unlock { .. }) && !e.dead() {
            next(p);
            link(p, web!("e2ee.unlock.forgot"), off);
        }
    }

    /// Draws the open dialog, or the one on its way out.
    pub(crate) fn paint_encryption_dialog(&self, s: &mut Surface) {
        let scrim = self.appearance.tones.scrim_strong;
        let card = self.encryption_card().map(|card| (card.at, card));
        show(s, "encryption", &SHORT, scrim, card, |s, card| {
            let e = &self.appearance.encryption;
            let mut now = e.hold.now(self.pointer);
            // A form that was sent has the keyboard nowhere until it is
            // answered.
            now.focus = now.focus.filter(|_| !e.waiting());
            self.paint_on_card(s, &card, &now);
            s.with_clip(card.view, |s| {
                if let Some(stop) = card.find(&Hit::Code) {
                    self.paint_code(s, stop.at);
                }
                let on = |x, y| {
                    card.stop(x, y)
                        .is_some_and(|t| t.hit == Hit::Forgot && !t.off)
                };
                if let Some(stop) = card.find(&Hit::Forgot)
                    && self.pointer.is_some_and(|(x, y)| on(x, y))
                {
                    // `text-underline-offset: 3px`.
                    let y = stop.at.y + 18;
                    s.fill(Rect::new(stop.at.x, y, stop.at.width, 1), LILAC);
                }
            });
        });
    }
    /// The new code, drawn from the secret; hidden while the screen is
    /// shared. With the keyboard on it all of it is picked.
    fn paint_code(&self, s: &mut Surface, r: Rect) {
        let face = letters(self.screen());
        let (x, line) = (r.x + 15, 160 * face.size());
        let row = |i: usize| Row::at(r.y as f32 + 12. + (line * i as u32) as f32 / 100., line);
        let Some(code) = self.visible_code() else {
            return face.draw(s, x, row(0).on(face), hidden(), DIM);
        };
        let picked = self.appearance.encryption.hold.focus == Some(Hit::Code);
        let room = r.width.saturating_sub(30);
        for (i, text) in code_lines(code.reveal(), face, room)
            .into_iter()
            .enumerate()
        {
            let row = row(i);
            if picked {
                let wide = face.width(text);
                s.fill(Rect::new(x, row.y, wide, line.div_ceil(100)), SOFT);
            }
            face.draw(s, x, row.on(face), text, INK);
        }
    }
    /// The code to draw: none outside its step or while the screen is shared.
    pub(super) fn visible_code(&self) -> Option<&Secret> {
        match &self.appearance.encryption.step {
            Step::Code { code, .. } if !self.sharing_screen() => Some(code),
            _ => None,
        }
    }

    /// Where an input method puts its window in an open dialog. Of what these
    /// take only the PIN is no password on the web.
    pub(in crate::appearance) fn encryption_ime(&self) -> Option<(i32, i32)> {
        let e = &self.appearance.encryption;
        let pin = matches!(e.step, Step::Unlock { pin: true });
        if !pin || e.hold.focus != Some(Hit::Input) || e.waiting() {
            return None;
        }
        let card = self.encryption_card()?;
        let next = digit(card.find(&Hit::Input)?.at, e.field.body.len().min(PIN - 1));
        Some((next.x + next.width as i32 / 2, foot(next)))
    }
    /// The pointer over an open dialog.
    pub(crate) fn encryption_cursor(&self) -> Option<Cursor> {
        let card = self.encryption_card()?;
        Some(Hold::cursor(&card, self.pointer))
    }
    /// Input while a dialog is open, which takes all of it.
    pub(in crate::appearance) fn encryption_event(&mut self, e: &Event) -> bool {
        // A confirmation stands over the dialog that asked for it.
        if self.security_waiting() {
            return false;
        }
        let Some(card) = self.encryption_card() else {
            return false;
        };
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => self.pointer = None,
            _ => {}
        }
        let dragged = self.card_bar_event(e, &card);
        let st = &mut self.appearance.encryption;
        // Space turns the box, and Enter in it sends the form.
        if matches!(e, Event::Key(Key::Enter | Key::Submit)) && st.hold.focus == Some(Hit::Saved) {
            self.encryption_submit();
            return true;
        }
        match dragged {
            Dragged::No => {}
            Dragged::Used => return true,
            Dragged::To(_, at) => {
                st.hold.scroll = at;
                return true;
            }
        }
        match st.hold.hear(&card, self.pointer, &mut self.clicks, e) {
            Heard::Used => {}
            Heard::Did(hit) => self.encryption_press(hit),
            // An answer may never come once the server is out of reach, so
            // Escape alone also stops waiting for it.
            Heard::Out if st.waiting() && !matches!(e, Event::Key(Key::Escape)) => {}
            Heard::Out => self.encryption_step(Step::Status),
            Heard::Submit if st.hold.focus == Some(Hit::Input) => self.encryption_submit(),
            Heard::Submit => {}
            Heard::Picks(to) => st.field.pick(unmasked(&st.field, to)),
            Heard::Picked => {
                st.field.anchor = Some(0);
                st.field.caret = st.field.body.len();
            }
            Heard::Field if st.hold.focus == Some(Hit::Code) => {
                if matches!(e, Event::Key(Key::Copy))
                    && let Some(code) = self.visible_code()
                {
                    self.action = Some(Action::CopySecret(code.clone()));
                }
            }
            Heard::Field if !st.waiting() => st.edit(e),
            Heard::Field => {}
        }
        true
    }
    fn encryption_press(&mut self, hit: Hit) {
        match hit {
            Hit::Close | Hit::Cancel => self.encryption_step(Step::Status),
            Hit::Submit => self.encryption_submit(),
            Hit::Forgot => self.encryption_step(Step::Forgot),
            Hit::Saved => {
                if let Step::Code { saved, .. } = &mut self.appearance.encryption.step {
                    *saved = !*saved;
                }
            }
            Hit::Input | Hit::Code => {}
        }
    }
    /// What the main button does, once it can.
    pub(super) fn encryption_submit(&mut self) {
        let e = &self.appearance.encryption;
        if e.dead() {
            return self.encryption_step(Step::Forgot);
        }
        if !e.ready() {
            return;
        }
        // The field keeps what was typed until the answer is in.
        let typed = || Secret::new(e.field.body.clone());
        let task = match &e.step {
            Step::Status => return,
            Step::Forgot => Task::PrepareReset,
            Step::Unlock { pin: true } => Task::Change(typed()),
            Step::Unlock { pin: false } => Task::Unlock(typed()),
            Step::Code {
                code, ticket: None, ..
            } => Task::Setup(code.clone()),
            Step::Code {
                ticket: Some(ticket),
                reset: true,
                ..
            } => Task::Reset(ticket.clone(), typed()),
            Step::Code {
                ticket: Some(ticket),
                ..
            } => Task::Replace(ticket.clone(), typed()),
        };
        self.encryption_task(task)
    }

    /// The open dialog for a screen reader; false when there is none.
    pub(in crate::appearance) fn accessible_encryption(&self, tree: &mut Snapshot) -> bool {
        let Some(card) = self.encryption_card() else {
            return false;
        };
        let e = &self.appearance.encryption;
        let at = (
            Access::EncryptionDialog,
            Access::EncryptionStop as fn(usize) -> Access,
        );
        let refused = e
            .error
            .as_ref()
            .map(|error| error.words())
            .unwrap_or_default();
        self.read_card_as(tree, &card, e.hold.focus.as_ref(), at, &refused);
        self.read_code(tree, &card);
        true
    }
    /// Gives the new code's field what stands in it. With the keyboard on it
    /// all of it is picked.
    fn read_code(&self, tree: &mut Snapshot, card: &Card<Hit>) {
        let stop = card.stops.iter().position(|stop| stop.hit == Hit::Code);
        let Some(stop) = stop.map(Access::EncryptionStop) else {
            return;
        };
        let Some(place) = tree.items.iter().position(|i| *i.target() == stop) else {
            return;
        };
        tree.items[place].node.set_read_only();
        let Some(code) = self.visible_code() else {
            return tree.items[place].node.set_value(hidden());
        };
        let mut shown = Draft::kept(code.reveal());
        shown.anchor = tree.items[place].focused.then_some(0);
        tree.typed_in(place, &shown, Wrap::Paragraphs);
    }
    /// Moves the keyboard to the dialog's `k`-th control, as assistive
    /// technology asks.
    pub(crate) fn encryption_focus(&mut self, k: usize) -> bool {
        let Some(card) = self.encryption_card() else {
            return false;
        };
        self.appearance.encryption.hold.focus_stop(&card, k)
    }
}
