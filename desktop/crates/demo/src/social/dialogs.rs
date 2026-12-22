//! The encryption steps as modal cards over the conversation, laid out like
//! `EncryptionDialogs` on web: a header with the title, its sentence and a
//! close button (the safety code adds the mascot and reads down the middle),
//! a body with the field, code or note the step is about, and a foot with
//! cancel and the step's own button. Over a phone the card is the whole
//! window. In a low one the body scrolls and the foot stays.
//!
//! The cards only draw [`Security`]: the state, the one secret field
//! `Panel::field` and every rule about clearing it stay where they were.
use super::*;
use crate::controls::{Look, Place, State, Well};
use crate::dialog::{Entrance, SHORT};
use stellarr_client::social::Moment;
use stellarr_ui::text::{Face, LineBox, baseline, centred};

/// As `.enc-dialog .am-card` on web.
const CARD: i32 = 448;
const PIN: usize = 6;
/// Between the parts of a body.
const GAP: i32 = 16;
/// The least of a body that is worth scrolling under a header that stays.
const LEAST: i32 = 96;
/// The browser's own box to tick.
const TICK: u32 = 13;
/// `.fld-lab` with the space under it.
const LABEL: i32 = 27;
/// `.set-input` with `n` lines of `size` px.
fn input_height(size: u32, n: i32) -> i32 {
    24 + (16 * size as i32 * n + 5) / 10
}
/// `.fld-lab`: 11/700, 0.09 em apart.
fn field_label() -> Face {
    Face::new(11, 700).tracking(90)
}
/// Whose buttons answer in a step's foot.
const FOOT: Place = Place::Room;
/// `.enc-link`.
fn link_face() -> Face {
    Face::new(13, 500)
}

/// What a card holds between its header and its foot.
enum Body {
    /// The masked field, as six boxes for an old PIN.
    Field {
        label: &'static str,
        pin: bool,
    },
    /// The safety code in groups of five under the two faces; empty while
    /// it is being worked out.
    Code(String),
    /// A new recovery code, the box that says it was saved and, for an
    /// account that has one, the password.
    Recovery {
        code: String,
        password: bool,
    },
    Note(&'static str),
    /// Only what was refused.
    Empty,
}
struct Card {
    sticker: bool,
    title: &'static str,
    detail: &'static str,
    body: Body,
    /// The way on without what the step asks for, under its field.
    link: bool,
    /// Cancel first, then the step's button: its label, look and whether it
    /// can be pressed.
    foot: Vec<(Button, &'static str, Look, bool)>,
}

/// A part of the body.
enum Piece {
    Field(&'static str),
    Pin(&'static str),
    Pair,
    Code(Vec<String>),
    Recovery(Vec<String>),
    /// The words with how far in each line starts, see [`tick_lines`].
    Tick(Vec<(i32, String)>),
    Note(Vec<String>),
    Refusal(Vec<String>),
    Link(&'static str),
}

/// Where everything of a card stands in the window.
struct Frame {
    card: Rect,
    /// Border and padding at the sides.
    pad: i32,
    close: Rect,
    art: Option<Rect>,
    title: (Face, i32, Vec<String>),
    title_y: i32,
    detail: (Face, Vec<String>),
    detail_y: i32,
    /// The part between the header and the foot, what it holds and how far
    /// down each part of it starts, and its height.
    body: Rect,
    pieces: Vec<(i32, i32, Piece)>,
    height: i32,
    /// The window is too low for both: the header scrolls with the body.
    rolls: bool,
    foot: Vec<Rect>,
}

/// A step's title, its words, and the code it shows with that code's name.
pub(super) type Words = (String, String, Option<(&'static str, String)>);

impl Panel {
    /// Whether the open step's field takes the old six-digit PIN: the
    /// backup is still the PIN kind (web's `migrationRequired`).
    pub(super) fn pin(&self) -> bool {
        matches!(self.security, Some(Security::Unlock | Security::History))
            && self.backup.is_some_and(|b| b.legacy)
    }
    /// The backup cannot be opened any more: only new account keys help.
    fn dead(&self) -> bool {
        let unusable = language::worker_message(stellarr_client::encryption::BACKUP_UNUSABLE);
        matches!(self.security, Some(Security::Unlock | Security::History))
            && (self.gone || self.notice == unusable)
    }
    /// A new code was said to be saved, with the password beside it if the
    /// account has one.
    pub(super) fn code_ready(&self) -> bool {
        self.saved
            && match &self.security {
                Some(Security::Reset(_, _, password)) => !password || !self.field.body.is_empty(),
                _ => true,
            }
    }
    /// All of a PIN or of a recovery code was typed: 64 hex digits, however
    /// they are spaced (web's `normalizeRecoveryCode`). Tries are few, so
    /// half a code costs none.
    pub(super) fn code_whole(&self) -> bool {
        let typed = &self.field.body;
        if self.pin() {
            return typed.len() == PIN;
        }
        let mut digits = typed.chars().filter(|c| !c.is_whitespace() && *c != '-');
        let count = digits.clone().count();
        count == 64 && digits.all(|c| c.is_ascii_hexdigit())
    }
    fn card(&self) -> Option<Card> {
        let security = self.security.as_ref()?;
        let free = !self.pending;
        let cancel = (Button::Back, web!("common.cancel"), Look::Plain, free);
        let pin = self.pin();
        // The recovery code, or six boxes for an old PIN.
        let field = if pin {
            Body::Field {
                label: web!("e2ee.pin.label"),
                pin: true,
            }
        } else {
            Body::Field {
                label: web!("e2ee.recovery.label"),
                pin: false,
            }
        };
        let mut card = Card {
            sticker: false,
            title: "",
            detail: "",
            body: Body::Empty,
            link: false,
            foot: vec![cancel],
        };
        let filled = self.code_whole();
        // The step's button while its answer is on the way.
        let submit = |label, working| {
            let label = if free { label } else { working };
            (Button::Submit, label, Look::Primary, filled && free)
        };
        let activate = |look| {
            let label = if free {
                web!("e2ee.setup.done")
            } else {
                web!("e2ee.setup.working")
            };
            (Button::Confirm, label, look, self.code_ready() && free)
        };
        let fresh = web!("e2ee.forgot.submit");
        match security {
            // History sealed under earlier encryption opens the same way.
            Security::Unlock | Security::History => {
                card.title = web!("e2ee.unlock.title");
                card.detail = if pin {
                    web!("e2ee.migrate.unlock")
                } else {
                    web!("e2ee.unlock.detail")
                };
                if self.dead() {
                    card.foot.push((Button::Forgot, fresh, Look::Destroy, free));
                } else {
                    card.body = field;
                    card.link = true;
                    card.foot.push(submit(
                        web!("e2ee.unlock.submit"),
                        web!("e2ee.unlock.working"),
                    ));
                }
            }
            Security::Forgot => {
                card.title = web!("e2ee.forgot.title");
                card.detail = web!("e2ee.forgot.detail");
                card.body = Body::Note(web!("e2ee.forgot.note"));
                card.foot.push((Button::Fresh, fresh, Look::Destroy, free));
            }
            Security::Backup(code) => {
                card.title = web!("e2ee.setup.title");
                card.detail = web!("e2ee.setup.detail");
                card.body = Body::Recovery {
                    code: code.reveal().into(),
                    password: false,
                };
                card.foot.push(activate(Look::Primary));
            }
            Security::Replacement(code, _, legacy) => {
                card.title = web!("e2ee.setup.title");
                card.detail = if *legacy {
                    web!("e2ee.migrate.detail")
                } else {
                    web!("e2ee.setup.detail")
                };
                card.body = Body::Recovery {
                    code: code.reveal().into(),
                    password: true,
                };
                card.foot.push(activate(Look::Primary));
            }
            Security::Reset(code, _, password) => {
                card.title = web!("e2ee.reset.title");
                card.detail = web!("e2ee.forgot.note");
                card.body = Body::Recovery {
                    code: code.reveal().into(),
                    password: *password,
                };
                card.foot.push(activate(Look::Destroy));
            }
            Security::Compare(code) | Security::Review(code) => {
                card.sticker = true;
                card.title = web!("e2ee.safety.title");
                card.detail = web!("e2ee.safety.detail");
                card.body = Body::Code(code.clone());
                let ready = !code.is_empty() && free;
                card.foot = if self.differs() {
                    vec![(Button::Back, web!("e2ee.safety.close"), Look::Plain, true)]
                } else {
                    vec![
                        (
                            Button::Differ,
                            web!("e2ee.safety.differ"),
                            Look::Plain,
                            ready,
                        ),
                        (
                            Button::Confirm,
                            web!("e2ee.safety.same"),
                            Look::Primary,
                            ready,
                        ),
                    ]
                };
            }
        }
        Some(card)
    }
    /// The open step's title and words, with the code it shows and that
    /// code's name, for the accessibility tree. As on web, a code shown for
    /// comparing or saving is read; a typed one never is.
    pub(super) fn words(&self) -> Option<Words> {
        let card = self.card()?;
        let (title, detail) = (card.title.to_owned(), card.detail.to_owned());
        Some(match card.body {
            Body::Code(code) if code.is_empty() => (
                title,
                format!("{detail} {}", web!("e2ee.safety.loading")),
                None,
            ),
            Body::Code(code) => (title, detail, Some((web!("e2ee.safety.title"), code))),
            Body::Recovery { code, .. } => {
                (title, detail, Some((web!("e2ee.recovery.label"), code)))
            }
            Body::Note(note) => (title, format!("{detail} {note}"), None),
            _ => (title, detail, None),
        })
    }
    /// The person said the numbers on the open card differ.
    pub(super) fn differs(&self) -> bool {
        matches!(
            self.security,
            Some(Security::Compare(_) | Security::Review(_))
        ) && self.differed
    }
    /// Why what stands in the step's field was refused. As on the web, a PIN
    /// says so whatever it was, a password only when it was the wrong one,
    /// and a recovery code never.
    pub(super) fn field_refusal(&self) -> Option<std::borrow::Cow<'static, str>> {
        use stellarr_client::encryption::WRONG_PASSWORD;
        let own = match self.card()?.body {
            Body::Field { pin, .. } => pin,
            Body::Recovery { password, .. } => {
                password && self.notice == language::worker_message(WRONG_PASSWORD)
            }
            _ => false,
        };
        Some(self.refusal()).filter(|said| own && !said.is_empty())
    }
    /// What the body says in red under the step's field or code.
    fn body_refusal(&self) -> std::borrow::Cow<'static, str> {
        if self.differs() {
            return web!("e2ee.safety.mismatch").into();
        }
        let said = self.refusal();
        if said.is_empty() && self.dead() {
            return web!("e2ee.unlock.missing").into();
        }
        said
    }
}

/// `n` lines of 13 px at 1.45.
fn note_height(n: usize) -> i32 {
    (1885 * n as i32 + 50) / 100
}
/// The words beside a box to tick, which stands in their first line like a
/// word of it, and how far in each line of them starts.
fn tick_lines(words: &str, room: u32) -> Vec<(i32, String)> {
    let after = TICK + width(" ", 15);
    let face = Face::regular(15);
    let mut lines = face.wrap(words, room.saturating_sub(after));
    let first = lines.next().unwrap_or("");
    let rest = words[first.len()..].trim_start();
    let mut lines = vec![(after as i32, first.to_owned())];
    if !rest.is_empty() {
        lines.extend(face.wrap(rest, room).map(|l| (0, l.to_owned())))
    }
    lines
}
fn owned<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    lines.map(str::to_owned).collect()
}
/// A recovery code over as many lines as it needs: a line ends at a hyphen.
fn code_lines(code: &str, face: Face, room: u32) -> Vec<String> {
    let mut lines = vec![String::new()];
    for group in code.split_inclusive('-') {
        let last = lines.last_mut().expect("starts with one");
        if !last.is_empty() && face.width(last) + face.width(group) > room {
            lines.push(group.into());
        } else {
            last.push_str(group);
        }
    }
    lines
}

impl ChatScene {
    /// How large the letters of a step's fields are.
    pub(super) fn dm_step_letters(&self) -> u32 {
        if self.screen().large() { 16 } else { 14 }
    }
    /// The open step's controls, its close button first, with the card and
    /// the backdrop last so nothing under them is reached.
    pub(super) fn dialog_controls(&self) -> Vec<(Button, Rect, &'static str)> {
        let mut out = vec![];
        if let Some(card) = self.social.card() {
            let f = self.dialog_frame(&card);
            if !self.social.pending {
                out.push((Button::Dismiss, f.close, "x"));
            }
            let at = self.step_slide(&f);
            for (y, h, piece) in &f.pieces {
                if let Some((b, r, t)) = self.piece_control(&f, piece, f.body.y + y - at, *h) {
                    // Out of sight a part keeps its place in the order, so
                    // the keyboard still reaches it, and no room to press.
                    let end = f.body.y + f.body.height as i32;
                    let gone = Rect::new(r.x, r.y.clamp(f.body.y, end), r.width, 0);
                    out.push((b, r.intersection(self.body_clip(&f)).unwrap_or(gone), t));
                }
            }
            for ((b, t, _, ready), r) in card.foot.iter().zip(&f.foot) {
                if *ready {
                    out.push((b.clone(), *r, *t));
                }
            }
            out.push((Button::Card, f.card, ""));
        }
        out.push((
            Button::Scrim,
            Rect::new(0, 0, self.geometry.w, self.geometry.h),
            "",
        ));
        out
    }
    /// The body with the room a field's outline takes at its sides.
    fn body_clip(&self, f: &Frame) -> Rect {
        Rect::new(f.body.x - 5, f.body.y, f.body.width + 10, f.body.height)
    }
    fn piece_control(
        &self,
        f: &Frame,
        piece: &Piece,
        y: i32,
        h: i32,
    ) -> Option<(Button, Rect, &'static str)> {
        let (x, w) = (f.body.x, f.body.width);
        Some(match piece {
            Piece::Field(name) => {
                let r = Rect::new(x, y + LABEL, w, (h - LABEL) as u32);
                (Button::Input, r, *name)
            }
            Piece::Pin(name) => {
                let row = pin_row(self.phone()).0;
                let left = x + (w as i32 - row) / 2;
                (
                    Button::Input,
                    Rect::new(left, y, row as u32, h as u32),
                    *name,
                )
            }
            Piece::Tick(_) => (
                Button::Saved,
                Rect::new(x, y, w, h as u32),
                web!("e2ee.recovery.saved"),
            ),
            Piece::Link(t) => {
                let wide = link_face().width(t);
                let left = x + (w as i32 - wide as i32) / 2;
                let b = Button::Forgot;
                (b, Rect::new(left, y, wide, h as u32), *t)
            }
            _ => return None,
        })
    }
    fn step_key(&self) -> &'static str {
        // Each step starts at its top.
        match self.social.security {
            Some(Security::Unlock) => "step unlock",
            Some(Security::History) => "step history",
            Some(Security::Forgot) => "step forgot",
            Some(Security::Compare(_) | Security::Review(_)) => "step safety",
            Some(Security::Replacement(..)) => "step change",
            Some(Security::Reset(..)) => "step reset",
            Some(Security::Backup(_)) | None => "step setup",
        }
    }
    fn step_slide(&self, f: &Frame) -> i32 {
        let limit = f.height - f.body.height as i32;
        self.social.slide(self.step_key(), limit)
    }
    /// The wheel turns the body of the open step.
    pub(super) fn dialog_wheel(&mut self, delta: i64) {
        let Some(card) = self.social.card() else {
            return;
        };
        let f = self.dialog_frame(&card);
        let limit = (f.height - f.body.height as i32).max(0);
        let at = self.step_slide(&f) + delta.clamp(-640, 640) as i32;
        self.social.slid = (self.step_key().into(), at.clamp(0, limit));
        self.social.hover = None;
    }
    /// Brings the part of the step the keyboard went to into view.
    pub(super) fn follow_step(&mut self) {
        let (Some(card), Some(focus)) = (self.social.card(), self.social.home.focus.clone()) else {
            return;
        };
        let f = self.dialog_frame(&card);
        let found = f.pieces.iter().find(|(y, h, piece)| {
            self.piece_control(&f, piece, *y, *h)
                .is_some_and(|(b, ..)| b == focus)
        });
        if let Some((y, h, _)) = found {
            let room = f.body.height as i32;
            let limit = (f.height - room).max(0);
            let at = self.step_slide(&f).min(y - 5).max(y + h + 5 - room);
            self.social.slid = (self.step_key().into(), at.clamp(0, limit));
        }
    }
    /// `--elev-modal`: cast 34 px down over 90 by a card that waits for an
    /// answer.
    pub(super) fn modal_shadow(&self, s: &mut Surface, r: Rect, radius: u32) {
        s.shadow(r, radius, 34, 90, self.appearance.tones.elev_modal);
    }
    /// Where a card and its parts stand.
    fn dialog_frame(&self, card: &Card) -> Frame {
        let w = self.geometry.w as i32;
        let h = self.geometry.h as i32;
        let phone = self.phone();
        let wide = if phone { w } else { CARD.min(w - 64) };
        // The border and the padding, which a sheet of the window's size
        // has less of.
        let (border, side, over, under) = if phone {
            (0, 16, 18, 16)
        } else {
            (1, 24, 24, 24)
        };
        let pad = border + side;
        let inner = (wide - 2 * pad).max(40);
        // The cross keeps 64 px free, on both sides of what is centred.
        let clear = if phone && card.sticker { 56 } else { 64 };
        let head_w = if card.sticker {
            wide - 2 * border - 2 * clear
        } else {
            wide - 2 * border - side - clear
        };
        let head_w = head_w.max(40) as u32;
        let (title, line) = if card.sticker && !phone {
            (Face::new(24, 700), 30)
        } else {
            (Face::new(20, 700), 25)
        };
        let lead = Face::regular(if phone { 13 } else { 14 });
        // `42ch` under the mascot.
        let lead_w = if card.sticker {
            head_w.min(lead.width(&"0".repeat(42)))
        } else {
            head_w
        };
        let title_lines = owned(title.wrap(card.title, head_w));
        let lead_lines = owned(lead.wrap(card.detail, lead_w));
        let art = if card.sticker { 93 } else { 0 };
        let title_h = line * title_lines.len() as i32;
        let lead_h = (145 * lead.size() as i32 * lead_lines.len() as i32 + 50) / 100;
        let head = border + over + art + title_h + 6 + lead_h + if phone { 16 } else { 20 };
        let (mut pieces, mut height) = self.dialog_pieces(card, inner);
        let button_h = if self.screen().large() { 44 } else { 42 };
        let foot = side + button_h + under + border;
        let (y, total) = if phone {
            (0, h)
        } else {
            let total = (head + height + foot).min((h - 64).max(foot + LEAST));
            ((h - total) / 2, total)
        };
        let x = (w - wide) / 2;
        let rolls = total - head - foot < height.min(LEAST);
        let mut from = head;
        if rolls {
            from = border;
            height += head - border;
            for (at, ..) in &mut pieces {
                *at += head - border;
            }
        }
        let body = Rect::new(
            x + pad,
            y + from,
            inner as u32,
            (total - from - foot).max(0) as u32,
        );
        let looks: Vec<_> = card.foot.iter().map(|(_, _, look, _)| *look).collect();
        let top = y + total - border - under - button_h;
        let foot = crate::chat_ops::card::shares(inner as u32, 12, &looks)
            .into_iter()
            .map(|(from, wide)| Rect::new(x + pad + from, top, wide, button_h as u32))
            .collect();
        let cross = if phone { 44 } else { 36 };
        let inset = border + if phone { 8 } else { 14 };
        let top = y + border + over;
        Frame {
            card: Rect::new(x, y, wide as u32, total as u32),
            pad,
            close: Rect::new(
                x + wide - inset - cross,
                y + inset,
                cross as u32,
                cross as u32,
            ),
            // The art's own margin is trimmed over and under it.
            art: (card.sticker).then(|| Rect::new(x + wide / 2 - 48, top - 6, 96, 96)),
            title: (title, line, title_lines),
            title_y: top + art,
            detail: (lead, lead_lines),
            detail_y: top + art + title_h + 6,
            body,
            pieces,
            height,
            rolls,
            foot,
        }
    }
    /// The parts of a card's body, each with where it starts and its
    /// height, and the height of them all.
    fn dialog_pieces(&self, card: &Card, inner: i32) -> (Vec<(i32, i32, Piece)>, i32) {
        let p = &self.social;
        let room = inner as u32;
        let size = self.dm_step_letters();
        let input = LABEL + input_height(size, 1);
        let notes = |t: &str| owned(wrap(t, 13, room));
        let mut parts: Vec<(i32, Piece)> = vec![];
        match &card.body {
            Body::Field { label, pin: true } => {
                parts.push((pin_row(self.phone()).2, Piece::Pin(label)))
            }
            Body::Field { label, .. } => parts.push((input, Piece::Field(label))),
            Body::Code(code) => {
                parts.push((24, Piece::Pair));
                if code.is_empty() && p.refusal().is_empty() {
                    let lines = notes(web!("e2ee.safety.loading"));
                    parts.push((note_height(lines.len()), Piece::Note(lines)));
                } else if !code.is_empty() {
                    let groups = owned(code.split(' '));
                    let rows = groups.len().div_ceil(self.code_columns()) as i32;
                    let h = 32 + (rows * 256 + (rows - 1) * 120 + 5) / 10;
                    parts.push((h, Piece::Code(groups)));
                }
            }
            Body::Recovery { code, password } => {
                let lines = code_lines(code, Face::new(size, 400), room.saturating_sub(30));
                let rows = lines.len().max(3) as i32;
                let h = LABEL + input_height(size, rows);
                parts.push((h, Piece::Recovery(lines)));
                let words = tick_lines(web!("e2ee.recovery.saved"), room);
                parts.push((24 * words.len() as i32, Piece::Tick(words)));
                if *password {
                    parts.push((input, Piece::Field(web!("e2ee.password.label"))));
                }
            }
            Body::Note(text) => {
                let lines = notes(text);
                parts.push((note_height(lines.len()), Piece::Note(lines)));
            }
            Body::Empty => {}
        }
        let refusal = p.body_refusal();
        if !refusal.is_empty() {
            let lines = notes(&refusal);
            parts.push((note_height(lines.len()), Piece::Refusal(lines)));
        }
        if card.link {
            parts.push((21, Piece::Link(web!("e2ee.unlock.forgot"))));
        }
        let mut y = 0;
        let pieces: Vec<_> = parts
            .into_iter()
            .map(|(h, piece)| {
                let at = y;
                y += h + GAP;
                (at, h, piece)
            })
            .collect();
        (pieces, (y - GAP).max(0))
    }
    fn code_columns(&self) -> usize {
        if self.phone() { 3 } else { 4 }
    }
    /// The open step's card. Each step is a dialog of its own, so the next
    /// one comes in anew, as on the web. Ask every frame, open or not: the
    /// words before new keys stay to leave. The others are gone with their
    /// step, and no picture is kept of the codes on them.
    pub(super) fn draw_dialog(&self, s: &mut Surface) {
        let card = self.social.card();
        if card.is_some() {
            // A call that comes in shows through what is behind the card.
            self.paint_ring(s);
        }
        let words = matches!(self.social.security, Some(Security::Forgot));
        let (words, step) = if words { (card, None) } else { (None, card) };
        self.show_step(s, "step forgot", &SHORT, words);
        if step.is_some() {
            self.show_step(s, self.step_key(), &SHORT.gone_at_once(), step);
        }
    }
    fn show_step(&self, s: &mut Surface, name: &str, how: &Entrance, card: Option<Card>) {
        let open = card.map(|card| {
            let f = self.dialog_frame(&card);
            (f.card, (card, f))
        });
        let scrim = self.appearance.tones.scrim_strong;
        crate::dialog::show(s, name, how, scrim, open, |s, (card, f)| {
            self.paint_step(s, &card, &f)
        });
    }
    fn paint_step(&self, s: &mut Surface, card: &Card, f: &Frame) {
        let p = &self.social;
        if self.phone() {
            s.fill(f.card, ROOM);
        } else {
            self.modal_shadow(s, f.card, 16);
            s.rounded(f.card, 16, ROOM);
            s.border(f.card, 16, 1, self.appearance.tones.line_subtle);
        }
        let slid = self.step_slide(f);
        if f.rolls {
            s.with_clip(self.body_clip(f), |s| self.draw_dialog_head(s, f, slid));
        } else {
            self.draw_dialog_head(s, f, 0);
        }
        let kit = self.kit(FOOT, ROOM);
        let state = |b: &Button, off| State {
            off,
            ..self.held(b)
        };
        kit.cross(s, f.close, state(&Button::Dismiss, p.pending));

        let limit = f.height - f.body.height as i32;
        s.with_clip(self.body_clip(f), |s| {
            for (y, h, piece) in &f.pieces {
                self.draw_piece(s, f, piece, f.body.y + y - slid, *h, card.sticker);
            }
        });
        if limit > 0 {
            let reach = Rect::new(
                f.body.x,
                f.body.y,
                f.body.width + f.pad as u32,
                f.body.height,
            );
            person::draw_thumb(s, reach, slid, limit);
        }
        for ((b, t, look, ready), r) in card.foot.iter().zip(&f.foot) {
            kit.button(s, *r, &controls::Button::new(*look, t), state(b, !ready));
        }
    }
    /// The mascot, the title and its sentence, `lift` higher than they start.
    fn draw_dialog_head(&self, s: &mut Surface, f: &Frame, lift: i32) {
        if let Some(at) = f.art {
            let (w, h, pixels) = Moment::Safety.rgba();
            s.kept_bitmap(
                Rect::new(at.x, at.y - lift, at.width, at.height),
                stellarr_ui::paint::Picture::fixed(w, h, pixels),
                false,
            );
        }
        // Under the mascot it all reads down the middle.
        let place = |face: Face, t: &str| {
            if f.art.is_some() {
                f.card.x + (f.card.width as i32 - face.width(t) as i32) / 2
            } else {
                f.card.x + f.pad
            }
        };
        let (face, line, lines) = &f.title;
        let tall = *line as u32;
        for (i, t) in lines.iter().enumerate() {
            let y = LineBox::centred_in(
                face.size(),
                100 * tall,
                f.title_y - lift + line * i as i32,
                tall,
            );
            face.draw(s, place(*face, t), y, t, INK);
        }
        let (face, lines) = &f.detail;
        let line = 145 * face.size();
        for (i, t) in lines.iter().enumerate() {
            let y = LineBox::centred_in(
                face.size(),
                line,
                f.detail_y - lift + (line as i32 * i as i32 + 50) / 100,
                (line + 50) / 100,
            );
            face.draw(s, place(*face, t), y, t, BODY);
        }
    }
    fn draw_piece(&self, s: &mut Surface, f: &Frame, piece: &Piece, y: i32, h: i32, middle: bool) {
        let p = &self.social;
        let tones = &self.appearance.tones;
        let (x, w) = (f.body.x, f.body.width);
        // Typing reaches the field while nothing else holds the keyboard.
        let typing = !p.pending && p.home.focus.as_ref().is_none_or(|b| *b == Button::Input);
        let notes = |s: &mut Surface, lines: &[String], centre: bool, ink: Color| {
            for (i, t) in lines.iter().enumerate() {
                let left = if centre {
                    x + (w as i32 - width(t, 13) as i32) / 2
                } else {
                    x
                };
                draw(
                    s,
                    left,
                    LineBox::centred_in(13, 1885, y + note_height(i), 19),
                    t,
                    13,
                    ink,
                );
            }
        };
        let name = |s: &mut Surface, t: &str| {
            field_label().draw(s, x, LineBox::centred(11, y, 18), t, DIM);
        };
        match piece {
            Piece::Field(t) => {
                name(s, t);
                self.draw_masked(s, Rect::new(x, y + LABEL, w, (h - LABEL) as u32), typing);
            }
            Piece::Pin(_) => {
                let (row, wide, tall) = pin_row(self.phone());
                let typed = p.field.body.chars().count();
                let wrong = !p.refusal().is_empty();
                let mut left = x + (w as i32 - row) / 2;
                let part = if p.pending { 153 } else { 255 };
                let fade =
                    |c: Color| Color::rgba(c.r, c.g, c.b, (u32::from(c.a) * part / 255) as u8);
                for i in 0..PIN {
                    let b = Rect::new(left, y, wide as u32, tall as u32);
                    let current = typing && i == typed;
                    if current {
                        // `--accent-soft`, 3 px round the box.
                        let ring = Rect::new(b.x - 3, b.y - 3, b.width + 6, b.height + 6);
                        s.border(ring, 13, 3, Color::rgba(BRAND.r, BRAND.g, BRAND.b, 36));
                    }
                    s.rounded(b, 10, fade(FIELD));
                    let edge = if wrong {
                        tones.danger_line
                    } else if current {
                        BRAND
                    } else {
                        LINE
                    };
                    s.border(b, 10, 1, fade(edge));
                    if i < typed {
                        let dot = Rect::new(b.x + wide / 2 - 5, b.y + tall / 2 - 5, 10, 10);
                        s.rounded(dot, 5, fade(if wrong { RED } else { INK }));
                    }
                    left += wide + 8 + if i == 2 { 8 } else { 0 };
                }
            }
            Piece::Pair => {
                let Some((me, peer, text)) = self.current_pair() else {
                    return;
                };
                let room = w.saturating_sub(64);
                let text = crate::shell::ellipsize(&text, 13, room);
                let tw = width(&text, 13) as i32;
                let left = x + (w as i32 - (tw + 64)) / 2;
                view::avatar(self, s, left, y, 24, &me, None);
                draw(s, left + 32, LineBox::centred(13, y, 24), &text, 13, BODY);
                view::avatar(self, s, left + 32 + tw + 8, y, 24, &peer, None);
            }
            Piece::Code(groups) => {
                s.rounded(Rect::new(x, y, w, h as u32), 10, FIELD);
                let columns = self.code_columns();
                // 12 px inside, the columns 8 apart.
                let cell = (w as i32 - 24 - 8 * (columns as i32 - 1)) / columns as i32;
                // `.enc-code`: 16/500, 0.06 em apart, in even figures.
                let face = Face::new(16, 500).tracking(60).tabular();
                for (i, g) in groups.iter().enumerate() {
                    let left = x + 12 + (i % columns) as i32 * (cell + 8);
                    let row = (i / columns) as i32;
                    let top = LineBox::centred(16, y + 16 + (row * 376 + 5) / 10, 26);
                    let across = (cell - face.width(g) as i32) / 2;
                    face.draw(s, left + across, top, g, INK);
                }
            }
            Piece::Recovery(lines) => {
                name(s, web!("e2ee.recovery.label"));
                let r = Rect::new(x, y + LABEL, w, (h - LABEL) as u32);
                s.rounded(r, 10, FIELD);
                s.border(r, 10, 1, tones.line_subtle);
                let size = self.dm_step_letters();
                let (face, line) = (Face::new(size, 400), 16 * size);
                for (i, t) in lines.iter().enumerate() {
                    let top = r.y + 12 + (line as i32 * i as i32 + 5) / 10;
                    face.draw(s, x + 15, LineBox::centred(size, top, line / 10), t, INK);
                }
            }
            Piece::Tick(lines) => {
                let at = State {
                    off: p.pending,
                    ..self.held(&Button::Saved)
                };
                let kit = self.kit(FOOT, ROOM);
                // It stands on the words' baseline.
                let foot = y + centred(15, 24) + baseline(15);
                let r = Rect::new(x, foot - TICK as i32, TICK, TICK);
                kit.check(s, r, p.saved, at);
                for (i, (from, t)) in lines.iter().enumerate() {
                    draw(
                        s,
                        x + from,
                        LineBox::centred(15, y + 24 * i as i32, 24),
                        t,
                        15,
                        INK,
                    );
                }
            }
            Piece::Note(lines) => notes(s, lines, middle, DIM),
            Piece::Refusal(lines) => notes(s, lines, true, RED),
            Piece::Link(t) => {
                let wide = link_face().width(t);
                let left = x + (w as i32 - wide as i32) / 2;
                let top = y + centred(13, h as u32);
                link_face().draw(s, left, top, t, LILAC);
                let at = self.held(&Button::Forgot);
                if at.hot {
                    s.fill(Rect::new(left, top + baseline(13) + 3, wide, 1), LILAC);
                }
                if at.focus {
                    self.focus_ring(s, Rect::new(left, y, wide, h as u32), 4);
                }
            }
        }
    }
    /// `.set-input` of the password kind: the value is drawn as dots
    /// whatever it holds.
    fn draw_masked(&self, s: &mut Surface, r: Rect, typing: bool) {
        let at = State {
            focus: typing,
            ..State::default()
        };
        self.kit(FOOT, ROOM).field(s, r, Well::Set, at, false);
        let line = home::SideLine::secret(&self.social.field, r, self.dm_step_letters());
        self.paint_side_line(s, &line, "", typing)
    }
    /// The two faces and "You and {name}" above a safety code.
    fn current_pair(&self) -> Option<(String, String, String)> {
        let c = self.social.current()?;
        let name = c.peer.display_name.as_str();
        Some((
            self.shell.me_id.clone(),
            c.peer.id.clone(),
            tr_fmt!("Ty i {name}", "You and {name}", "Sie und {name}"),
        ))
    }
}
/// The six boxes with the wider gap in their middle: the row's width, a
/// box's width and its height.
fn pin_row(phone: bool) -> (i32, i32, i32) {
    let (wide, tall) = if phone { (40, 48) } else { (44, 52) };
    (PIN as i32 * wide + PIN as i32 * 8, wide, tall)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::social::tests::{chat, click, page, state};
    use stellarr_client::social::Secret;

    const CODE: &str = "12345 67890 12345 67890 12345 67890 12345 67890 12345 67890 12345 67890";

    fn typed() -> String {
        "ABCDEF12-".repeat(7) + "ABCDEF12"
    }
    fn locked(w: u32, h: u32) -> ChatScene {
        let mut scene = chat();
        scene.resize(w, h);
        scene.open_social();
        scene.take_action();
        scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
        // Still locked, it looks up what this device keeps about the code.
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Verification("maja".into())))
        );
        scene
    }
    fn at(scene: &ChatScene, b: &Button) -> Option<Rect> {
        scene
            .social_buttons()
            .into_iter()
            .find(|(c, ..)| c == b)
            .map(|(_, r, _)| r)
    }
    fn press(scene: &mut ChatScene, b: Button) {
        let r = at(scene, &b).expect("on screen");
        click(scene, r);
    }
    fn paint(scene: &ChatScene) {
        let mut s = Surface::new(scene.geometry.w, scene.geometry.h);
        scene.draw(&mut s);
    }

    #[test]
    fn only_the_words_before_new_keys_stay_to_leave() {
        use stellarr_ui::motion::Reduce;
        // How many groups are on their way, the scrim with everything on it
        // and the card, and whether anything is drawn.
        let draw = |scene: &ChatScene, s: &mut Surface, now, reduce| {
            s.frame(now, reduce);
            s.reset();
            scene.draw_dialog(s);
            (s.layers().len(), !s.commands().is_empty())
        };
        let (gone, comes, rests) = ((0, false), (2, true), (0, true));
        let mut scene = locked(1280, 800);
        let s = &mut Surface::recorder(1280, 800);
        assert_eq!(draw(&scene, s, 0, Reduce::Off), gone);
        press(&mut scene, Button::Unlock);
        scene.take_action();
        assert_eq!(draw(&scene, s, 1000, Reduce::Off), gone);
        assert_eq!(draw(&scene, s, 1070, Reduce::Off), comes);
        assert_eq!(draw(&scene, s, 1200, Reduce::Off), rests);
        // A refused code changes the same card.
        scene.social.notice = language::worker_message(stellarr_client::encryption::WRONG_CODE);
        assert_eq!(draw(&scene, s, 1300, Reduce::Off), rests);
        // The next step is a card of its own, over nothing of the last.
        press(&mut scene, Button::Forgot);
        assert_eq!(draw(&scene, s, 2000, Reduce::Off), gone);
        assert_eq!(draw(&scene, s, 2070, Reduce::Off), comes);
        assert_eq!(draw(&scene, s, 2200, Reduce::Off), rests);
        press(&mut scene, Button::Back);
        assert!(at(&scene, &Button::Back).is_none(), "it takes nothing more");
        assert_eq!(draw(&scene, s, 3000, Reduce::Off), rests);
        assert_eq!(draw(&scene, s, 3070, Reduce::Off), comes);
        assert_eq!(draw(&scene, s, 3200, Reduce::Off), gone);
        // With less motion it is there and gone at once.
        scene.social.security = Some(Security::Forgot);
        assert_eq!(draw(&scene, s, 4000, Reduce::Setting), rests);
        scene.social.security = None;
        assert_eq!(draw(&scene, s, 4010, Reduce::Setting), gone);
        // Whatever shows or takes a code leaves nothing behind.
        for step in [
            Security::Unlock,
            Security::Reset(Secret::new(typed()), "t".into(), true),
            Security::Backup(Secret::new(typed())),
            Security::Replacement(Secret::new(typed()), "t".into(), true),
            Security::Compare(CODE.into()),
        ] {
            let s = &mut Surface::recorder(1280, 800);
            scene.social.security = Some(step);
            draw(&scene, s, 0, Reduce::Off);
            assert_eq!(draw(&scene, s, 200, Reduce::Off), rests);
            scene.social.security = None;
            assert_eq!(draw(&scene, s, 201, Reduce::Off), gone);
        }
    }

    /// Chrome's places at 1280 x 800, where a card's inside begins at 441.
    #[test]
    fn a_steps_foot_and_its_box_to_tick_stand_as_in_the_browser() {
        let mut scene = locked(1280, 800);
        scene.social.security = Some(Security::Backup(Secret::new(typed())));
        scene.social.saved = true;
        let across = |b| at(&scene, &b).map(|r| (r.x, r.width));
        // The one with a border is wider by it.
        assert_eq!(across(Button::Back), Some((441, 194)));
        assert_eq!(across(Button::Confirm), Some((647, 192)));
        // A space stands between the box and the words, and what does not
        // fit beside the box goes under it.
        let words = "one two three four five six seven eight nine ten";
        assert_eq!(tick_lines(words, 398), [(16, words.to_owned())]);
        let lines = tick_lines(words, 200);
        assert_eq!((lines[0].0, lines[1].0), (16, 0));
        let said: Vec<_> = lines.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(said.join(" "), words);
    }

    #[test]
    fn a_press_among_the_dots_puts_the_caret_there_and_two_take_them_all() {
        let mut scene = locked(1280, 800);
        press(&mut scene, Button::Unlock);
        scene.event(Event::Text(typed()), 0);
        let r = at(&scene, &Button::Input).unwrap();
        let line = scene.side_line(&Button::Input, r).unwrap();
        assert!(line.shown.chars().all(|c| c == '•'));
        let dot = |n: usize| line.face.caret_x(&line.shown, n * '•'.len_utf8()) as i32;
        // From the end back: a long code has moved for its caret to show.
        let n = typed().len() - 9;
        let x = line.start + dot(n);
        scene.event(Event::Move(x, r.y + 12), 1000);
        for (now, taken) in [(1000, n..n), (1100, 0..typed().len())] {
            scene.event(Event::Down, now);
            scene.event(Event::Up, now);
            assert_eq!(scene.social.field.selection(), taken);
        }
        paint(&scene);
    }

    #[test]
    fn a_locked_chat_unlocks_from_its_card_and_sends_nothing_by_itself() {
        let mut scene = locked(960, 640);
        assert!(!scene.social.editable() && scene.social.private_fields());
        assert!(
            at(&scene, &Button::Input).is_none(),
            "no composer while locked"
        );
        // As on web, the note is the lock and one button.
        let (text, action) = scene.composer_off().unwrap();
        assert!(text.is_empty());
        assert!(matches!(action, Some((Button::Unlock, t)) if t == web!("e2ee.composer.unlock")));
        press(&mut scene, Button::Unlock);
        assert!(matches!(scene.social.security, Some(Security::Unlock)));
        // The card asks whether the backup is still an old PIN.
        assert_eq!(scene.take_action(), Some(Action::Social(Op::BackupState)));
        assert!(at(&scene, &Button::Submit).is_none(), "nothing typed yet");
        // Half a code costs none of the few tries.
        scene.event(Event::Text("ABCDEF12-".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(at(&scene, &Button::Submit).is_none() && scene.take_action().is_none());
        scene.event(Event::Text(typed()["ABCDEF12-".len()..].into()), 0);
        paint(&scene);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Unlock(id, peer, code))) if id == "dm" && peer == "maja" && code.reveal() == typed()
        ));
        assert!(scene.social.field.body.is_empty());
        // A refusal stays on the card.
        scene.social_result(View::Error("x"));
        assert!(matches!(scene.social.security, Some(Security::Unlock)));
        assert!(!scene.social.notice.is_empty());
        paint(&scene);
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert!(scene.social.security.is_none() && scene.social.field.body.is_empty());
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Verification("maja".into()))),
            "unlocking only looks up the safety code"
        );
        // Escape drops what was typed.
        let mut again = locked(960, 640);
        press(&mut again, Button::Unlock);
        again.event(Event::Text("typed".into()), 0);
        again.event(Event::Key(Key::Escape), 0);
        assert!(again.social.security.is_none() && again.social.field.body.is_empty());
    }

    #[test]
    fn the_safety_code_reads_in_groups_and_numbers_that_differ_stop_writing() {
        let mut scene = locked(1280, 720);
        scene.voice = Some(stellarr_client::voice::fixture());
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.take_action();
        scene.social_result(View::Safety(CODE.into()));
        let card = scene.social.card().unwrap();
        assert!(card.sticker && matches!(&card.body, Body::Code(c) if c.split(' ').count() == 12));
        paint(&scene);
        press(&mut scene, Button::Differ);
        // The device keeps the answer.
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Differ("maja".into())))
        );
        assert!(scene.social.differs());
        assert!(at(&scene, &Button::Confirm).is_none(), "only close is left");
        paint(&scene);
        press(&mut scene, Button::Back);
        assert!(!scene.social.editable());
        let blocked = |scene: &ChatScene| {
            let (text, action) = scene.composer_off().unwrap();
            assert!(text.is_empty(), "the note is one button");
            assert!(matches!(
                action,
                Some((Button::Run(Op::Safety(_)), t)) if t == web!("e2ee.code.changed")
            ));
            // A call waits too.
            assert!(scene.call_locked());
        };
        blocked(&scene);
        let code_row = |scene: &ChatScene| {
            let rows = scene.encryption_rows();
            let row = rows
                .into_iter()
                .find(|r| r.label == web!("e2ee.code.title"))
                .unwrap();
            (row.detail, row.tone)
        };
        assert!(code_row(&scene) == (web!("e2ee.code.changed").into(), notices::WARN));
        // Nothing typed, dropped or submitted leaves while it holds.
        scene.event(Event::Text("x".into()), 0);
        scene.event(Event::Drop("file".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.take_action().is_none());
        assert!(scene.social.field.body.is_empty() && scene.social.files.is_empty());
        // Numbers compared again and said to match lift it.
        press(&mut scene, Button::Run(Op::Safety("dm".into())));
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Safety("dm".into())))
        );
        scene.social_result(View::Safety(CODE.into()));
        press(&mut scene, Button::Confirm);
        // The match is kept on the device, as on web.
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Review(
                "dm".into(),
                "maja".into(),
                Some(CODE.into())
            )))
        );
        scene.social_result(View::Reviewed(CODE.into(), true));
        assert!(scene.social.editable() && scene.social.security.is_none());
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Verification("maja".into())))
        );
        scene.social_result(View::Verification(
            "maja".into(),
            Verification::Confirmed {
                code: CODE.into(),
                at: "2026-12-21T10:00:00Z".into(),
            },
        ));
        let (detail, tone) = code_row(&scene);
        assert!(tone == MINT && detail.contains("2026"), "{detail}");
        assert!(scene.social_buttons().iter().any(|b| b.0 == Button::Call));
        // New keys do not lift a kept "differ", nor does a change to the
        // account's own security: the core opens the chat read only.
        scene.social_result(View::Safety(CODE.into()));
        press(&mut scene, Button::Differ);
        scene.take_action();
        press(&mut scene, Button::Back);
        scene.social_result(View::Verification("maja".into(), Verification::Differs));
        let encryption = state().conversations[0].encryption.clone();
        scene.social_result(View::Changed("dm".into(), encryption));
        scene.social_result(View::AccountChanged);
        scene.social_result(View::History("dm".into(), page(true)));
        assert!(!scene.social.editable() && scene.call_locked());
        let (text, action) = scene.composer_off().unwrap();
        assert!(text.is_empty());
        assert!(matches!(
            action,
            Some((Button::Run(Op::Review(_, _, None)), t)) if t == web!("e2ee.code.changed")
        ));
    }

    #[test]
    fn differing_numbers_count_only_while_encryption_is_on() {
        let mut scene = locked(1280, 720);
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.social_result(View::Safety(CODE.into()));
        press(&mut scene, Button::Differ);
        press(&mut scene, Button::Back);
        let mut encryption = state().conversations[0].encryption.clone().unwrap();
        encryption.state = "off".into();
        scene.social_result(View::Changed("dm".into(), Some(encryption.clone())));
        // Switched off, the conversation asks about sending in the clear.
        let (_, action) = scene.composer_off().unwrap();
        assert!(matches!(action, Some((Button::Disable, _))));
        // Back on, the comparison comes before any unlock.
        encryption.state = "on".into();
        scene.social_result(View::Changed("dm".into(), Some(encryption)));
        let (_, action) = scene.composer_off().unwrap();
        assert!(matches!(action, Some((_, t)) if t == web!("e2ee.code.changed")));
    }

    #[test]
    fn a_new_peer_key_is_compared_before_the_unlock_card() {
        let mut scene = locked(960, 640);
        scene.social_result(View::Reviewed(CODE.into(), false));
        assert!(scene.social.card().is_some_and(|c| c.sticker));
        press(&mut scene, Button::Confirm);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Review(_, _, Some(code)))) if code == CODE
        ));
        scene.social_result(View::Reviewed(CODE.into(), true));
        assert!(matches!(scene.social.security, Some(Security::Unlock)));
    }

    /// An encrypted conversation opened on a device that may keep the key.
    fn kept(w: u32, h: u32) -> ChatScene {
        let mut scene = chat();
        scene.social.keyless = false;
        scene.resize(w, h);
        scene.voice = Some(stellarr_client::voice::fixture());
        scene.open_social();
        scene.take_action();
        scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
        scene
    }
    fn tried(scene: &mut ChatScene) -> bool {
        matches!(
            scene.take_action(),
            Some(Action::Social(Op::Unlock(id, peer, code)))
                if id == "dm" && peer == "maja" && code.reveal().is_empty()
        )
    }

    #[test]
    fn an_encrypted_chat_opens_with_the_key_kept_on_this_device() {
        let mut scene = kept(960, 640);
        // An empty code asks for the key kept here, as web opens the chat
        // once the account is unlocked.
        assert!(tried(&mut scene));
        let (text, action) = scene.composer_off().unwrap();
        assert!(text == web!("e2ee.unlock.working") && action.is_none());
        // One try at a time: a sealed message's button waits for it.
        if let Some(r) = at(&scene, &Button::Unlock) {
            click(&mut scene, r);
        }
        assert!(scene.social.security.is_none() && scene.take_action().is_none());
        paint(&scene);
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert!(scene.social.editable() && scene.social.notice.is_empty());
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Verification("maja".into())))
        );
        // Without a kept key the chat waits behind its one button, quietly,
        // and the next press goes straight to the card.
        let mut scene = kept(960, 640);
        assert!(tried(&mut scene));
        scene.social_result(View::Error(NO_KEPT_KEY));
        assert!(scene.social.notice.is_empty() && scene.social.security.is_none());
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Verification("maja".into())))
        );
        let (text, action) = scene.composer_off().unwrap();
        assert!(text.is_empty() && matches!(action, Some((Button::Unlock, _))));
        press(&mut scene, Button::Unlock);
        assert!(matches!(scene.social.security, Some(Security::Unlock)));
        assert_eq!(scene.take_action(), Some(Action::Social(Op::BackupState)));
        // Another refusal is said, as for a typed code.
        let mut scene = kept(960, 640);
        assert!(tried(&mut scene));
        let changed = stellarr_client::encryption::CODE_CHANGED;
        scene.social_result(View::Error(changed));
        assert_eq!(scene.social.notice, language::worker_message(changed));
        assert!(!scene.social.keyless);
        // It is compared before any unlock, which the core would refuse.
        let (_, action) = scene.composer_off().unwrap();
        assert!(matches!(
            action,
            Some((Button::Run(Op::Review(_, _, None)), _))
        ));
        assert!(scene.call_locked());
        // A refusal after the person asked still leaves the card open, with
        // the refusal in it.
        let mut scene = kept(960, 640);
        assert!(tried(&mut scene));
        scene.social_result(View::Error("x"));
        scene.take_action();
        press(&mut scene, Button::Unlock);
        assert!(tried(&mut scene));
        scene.social_result(View::Error("x"));
        assert!(matches!(scene.social.security, Some(Security::Unlock)));
        assert_eq!(scene.social.notice, language::worker_message("x"));
        // Keys that kept arriving from elsewhere are said, and no card asks
        // for a code that would not help.
        let gave_up = stellarr_client::encryption::GAVE_UP;
        let mut scene = kept(960, 640);
        assert!(tried(&mut scene));
        scene.social_result(View::Error(gave_up));
        scene.take_action();
        press(&mut scene, Button::Unlock);
        assert!(tried(&mut scene));
        scene.social_result(View::Error(gave_up));
        assert!(scene.social.security.is_none() && !scene.social.keyless);
        assert_eq!(scene.social.notice, language::worker_message(gave_up));
        // A device without a kept key shows a code kept as differing at once.
        let mut scene = locked(960, 640);
        scene.social_result(View::Verification("maja".into(), Verification::Differs));
        let (_, action) = scene.composer_off().unwrap();
        assert!(matches!(
            action,
            Some((Button::Run(Op::Review(_, _, None)), _))
        ));
    }

    #[test]
    fn no_conversation_key_is_made_by_hand_as_on_web() {
        // The core makes a new key when the current one no longer covers
        // today's keys, as the web does before it sends; the profile only
        // switches encryption and compares the code, locked or not.
        let only = |scene: &ChatScene| {
            let compare = scene.social.compare_button(scene.social.current().unwrap());
            scene
                .encryption_rows()
                .iter()
                .all(|r| r.button == Button::Disable || Some(&r.button) == compare.as_ref())
        };
        let mut scene = kept(1440, 900);
        assert!(tried(&mut scene));
        assert!(only(&scene));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.take_action();
        assert!(scene.social.editable() && only(&scene));
        assert!(only(&locked(1440, 900)));
    }

    #[test]
    fn a_call_from_a_friends_row_waits_for_the_kept_key() {
        let mut scene = kept(960, 640);
        scene.take_action();
        scene.social_result(View::List(state()));
        scene.social.friends.call = Some("maja".into());
        scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
        assert!(tried(&mut scene));
        assert!(scene.voice.as_ref().unwrap().direct().is_none());
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        let voice = scene.voice.as_ref().unwrap();
        assert!(voice.direct() == Some("dm") && voice.encrypted());
    }

    #[test]
    fn the_changed_code_button_wraps_in_a_narrow_window_as_on_web() {
        use crate::language::{Locale, sign_in};
        for locale in [Locale::Pl, Locale::En, Locale::De] {
            sign_in(locale);
            let mut scene = kept(320, 640);
            assert!(tried(&mut scene));
            scene.social_result(View::History("dm".into(), page(true)));
            let (text, action) = scene.composer_off().unwrap();
            let (_, label) = action.unwrap();
            assert!(text.is_empty());
            let (note, button) = scene.composer_off_layout().unwrap();
            let r = button.unwrap();
            let lines = scene.composer_off_lines(note.width);
            // No word is lost and every line fits inside the button.
            assert_eq!(lines.join(" "), label, "{locale:?}");
            assert!(
                lines.iter().all(|l| width(l, 13) + 24 <= r.width),
                "{locale:?} {lines:?}"
            );
            assert!(locale != Locale::Pl || lines.len() > 1, "{lines:?}");
            // The taller note keeps its button and stays in the window.
            let (end, bottom) = (r.y + r.height as i32, note.y + note.height as i32);
            assert!(r.y > note.y && end < bottom && bottom <= 640);
            assert!(scene.social_area().bottom < note.y);
            paint(&scene);
        }
        sign_in(Locale::Pl);
    }

    #[test]
    fn a_changed_code_opens_the_chat_read_only_until_compared() {
        let mut scene = kept(1280, 720);
        assert!(tried(&mut scene));
        scene.social.friends.call = Some("maja".into());
        scene.social_result(View::History("dm".into(), page(true)));
        assert!(scene.social.history && !scene.social.editable());
        assert!(
            scene.social.friends.call.is_none(),
            "no call under a changed code"
        );
        let changed = stellarr_client::encryption::CODE_CHANGED;
        assert_eq!(scene.social.notice, language::worker_message(changed));
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Verification("maja".into())))
        );
        // The note is one button that compares; the rows say the code
        // changed; a call only says why it waits.
        let review = Button::Run(Op::Review("dm".into(), "maja".into(), None));
        let (text, action) = scene.composer_off().unwrap();
        assert!(text.is_empty());
        assert!(matches!(&action, Some((b, t)) if *b == review && *t == web!("e2ee.code.changed")));
        let rows = scene.encryption_rows();
        assert!(
            rows.iter()
                .any(|r| r.button == review && r.tone == notices::WARN)
        );
        assert!(scene.call_locked());
        paint(&scene);
        press(&mut scene, review.clone());
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Review("dm".into(), "maja".into(), None)))
        );
        scene.social_result(View::Reviewed(CODE.into(), false));
        press(&mut scene, Button::Confirm);
        scene.take_action();
        // Confirmed, the chat opens again with the kept key.
        scene.social_result(View::Reviewed(CODE.into(), true));
        assert!(tried(&mut scene));
        assert!(scene.social.security.is_none());
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert!(!scene.social.history && scene.social.editable());
        // Without a kept key the try locked the keys: the read-only page
        // goes and the card asks for the code.
        let mut scene = kept(1280, 720);
        assert!(tried(&mut scene));
        scene.social_result(View::History("dm".into(), page(true)));
        scene.take_action();
        scene.social_result(View::Reviewed(CODE.into(), true));
        assert!(tried(&mut scene));
        scene.social_result(View::Error(NO_KEPT_KEY));
        assert!(!scene.social.history);
        assert!(matches!(scene.social.security, Some(Security::Unlock)));
        let (_, sealed) = scene.social.conversation.as_ref().unwrap();
        assert!(
            sealed
                .messages
                .iter()
                .all(|m| !m.decrypted && m.content.is_empty())
        );
    }

    #[test]
    fn a_send_refused_for_a_changed_code_offers_the_comparison() {
        let mut scene = kept(960, 640);
        assert!(tried(&mut scene));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.give_field_keys(true);
        scene.take_action();
        scene.event(Event::Text("Hej".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Sealed { .. }))
        ));
        let changed = stellarr_client::encryption::CODE_CHANGED;
        scene.social_result(View::Error(changed));
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Verification("maja".into())))
        );
        scene.social_result(View::Verification("maja".into(), Verification::Differs));
        assert!(!scene.social.editable());
        let (_, action) = scene.composer_off().unwrap();
        assert!(matches!(action, Some((Button::Run(Op::Safety(_)), _))));
    }

    fn backup(legacy: bool, remaining: u32) -> View {
        View::BackupState(Backup {
            legacy,
            remaining: Some(remaining),
        })
    }

    #[test]
    fn an_old_pin_backup_takes_six_digits_in_boxes() {
        let mut scene = locked(960, 640);
        press(&mut scene, Button::Unlock);
        assert_eq!(scene.take_action(), Some(Action::Social(Op::BackupState)));
        scene.event(Event::Text("typed".into()), 0);
        // The backup says it is the old kind: the field turns into boxes and
        // what was typed for the code goes.
        scene.social_result(backup(true, 10));
        assert!(scene.social.pin() && scene.social.field.body.is_empty());
        assert_eq!(
            scene.social.card().unwrap().detail,
            web!("e2ee.migrate.unlock")
        );
        scene.event(Event::Text("12a34".into()), 0);
        assert!(
            at(&scene, &Button::Submit).is_none(),
            "four digits are not a PIN"
        );
        scene.event(Event::Text("56789".into()), 0);
        assert_eq!(scene.social.field.body, "123456");
        paint(&scene);
        press(&mut scene, Button::Submit);
        // The core opens an old PIN backup only to move it to a recovery
        // code, so the PIN goes there, as web asks right after the unlock.
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::RenewBackup(pin))) if pin.reveal() == "123456"
        ));
        // A refusal keeps the card in boxes.
        scene.social_result(View::Error("x"));
        assert!(scene.social.pin());
        // A recovery code backup keeps the one field.
        scene.social_result(backup(false, 10));
        assert!(!scene.social.pin());
    }

    #[test]
    fn a_backup_that_cannot_be_opened_offers_only_new_keys() {
        use stellarr_client::encryption::{BACKUP_DELETED, BACKUP_MISSING, BACKUP_UNUSABLE};
        for why in [BACKUP_DELETED, BACKUP_MISSING, BACKUP_UNUSABLE] {
            let mut scene = locked(960, 640);
            press(&mut scene, Button::Unlock);
            scene.take_action();
            scene.social_result(backup(false, 10));
            scene.event(Event::Text(typed()), 0);
            scene.event(Event::Key(Key::Enter), 0);
            scene.take_action();
            scene.social_result(View::Error(why));
            assert_eq!(scene.social.refusal(), language::worker_message(why));
            assert!(at(&scene, &Button::Forgot).is_some(), "{why}");
            assert!(at(&scene, &Button::Submit).is_none(), "{why}");
            paint(&scene);
        }
    }

    #[test]
    fn a_wrong_code_says_how_many_attempts_are_left() {
        let mut scene = locked(960, 640);
        press(&mut scene, Button::Unlock);
        scene.take_action();
        scene.social_result(backup(false, 10));
        scene.event(Event::Text(typed()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        scene.take_action();
        scene.social_result(View::Error(stellarr_client::encryption::WRONG_CODE));
        // The count comes with the backup's state; until then the plain
        // refusal stands.
        assert_eq!(scene.take_action(), Some(Action::Social(Op::BackupState)));
        let wrong = language::worker_message(stellarr_client::encryption::WRONG_CODE);
        assert_eq!(scene.social.refusal(), wrong);
        scene.social_result(backup(false, 3));
        assert_eq!(
            scene.social.refusal(),
            "Błędny kod. Zostały 3 próby, potem kopia kluczy zostanie usunięta."
        );
        assert!(matches!(scene.social.security, Some(Security::Unlock)));
        paint(&scene);
        // The screen reader hears the same line.
        let tree = crate::accessibility::Snapshot::new(1., None, Some(&scene));
        let line = scene.social.refusal();
        assert!(tree.items.iter().any(|i| i.node.label() == Some(&*line)));
        // Polish counts one, two to four and the rest apart.
        for (n, word) in [
            (1, "Została 1 próba"),
            (2, "Zostały 2 próby"),
            (5, "Zostało 5 prób"),
            (12, "Zostało 12 prób"),
            (22, "Zostały 22 próby"),
        ] {
            assert!(wrong_code(n).contains(word), "{n}");
        }
        // Another refusal is not counted.
        scene.social_result(View::Error("x"));
        assert_ne!(scene.social.refusal(), wrong_code(3));
    }

    #[test]
    fn a_lost_code_leads_to_new_account_keys() {
        use stellarr_client::encryption::{Report, Status, Task};
        let code = |ticket: &str| {
            View::Encryption(Report::Code {
                code: Secret::new(typed()),
                ticket: Some(ticket.into()),
                legacy: false,
                reset: true,
                password: true,
            })
        };
        let mut scene = locked(1280, 720);
        scene.voice = Some(stellarr_client::voice::fixture());
        press(&mut scene, Button::Unlock);
        scene.take_action();
        scene.event(Event::Text("half a code".into()), 0);
        press(&mut scene, Button::Forgot);
        // What it costs is said before anything is asked of the server.
        assert!(scene.take_action().is_none() && scene.social.field.body.is_empty());
        assert_eq!(
            scene.social.card().unwrap().title,
            web!("e2ee.forgot.title")
        );
        paint(&scene);
        press(&mut scene, Button::Fresh);
        let prepare = Some(Action::Social(Op::Encryption(Task::PrepareReset)));
        assert_eq!(scene.take_action(), prepare);
        scene.social_result(code("one"));
        assert_eq!(scene.social.card().unwrap().title, web!("e2ee.reset.title"));
        // It waits for the box and for the password.
        scene.event(Event::Text("password".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.take_action().is_none());
        press(&mut scene, Button::Saved);
        // Neither the box nor its label has the hand on the web.
        assert_eq!(scene.social.cursor(), Some(crate::Cursor::Default));
        paint(&scene);
        press(&mut scene, Button::Confirm);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Encryption(Task::Reset(t, pw))))
                if t == "one" && pw.reveal() == "password"
        ));
        assert!(scene.social.field.body.is_empty());
        // Until the answer the box stays as it was sent.
        press(&mut scene, Button::Saved);
        assert!(scene.social.saved && scene.take_action().is_none());
        assert_eq!(scene.social.cursor(), Some(crate::Cursor::Default));
        let tree = crate::accessibility::Snapshot::new(1., None, Some(&scene));
        let mut boxes = tree.items.iter().map(|i| &i.node);
        let tick = boxes.find(|n| n.role() == accesskit::Role::CheckBox);
        assert!(tick.unwrap().is_disabled());
        paint(&scene);
        // A refusal spends the code: the next press makes another.
        scene.social_result(View::Encryption(Report::Error("x")));
        assert!(matches!(scene.social.security, Some(Security::Forgot)));
        assert!(!scene.social.refusal().is_empty() && !scene.social.saved);
        press(&mut scene, Button::Fresh);
        assert_eq!(scene.take_action(), prepare);
        scene.social_result(code("two"));
        scene.event(Event::Text("password".into()), 0);
        // Space turns the box and writes nothing. Enter in it sends the form
        // once that is ready, and leaves the box as it is.
        scene.social.home.focus = Some(Button::Saved);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.take_action().is_none() && !scene.social.saved);
        scene.event(Event::Text(" ".into()), 0);
        assert!(scene.social.saved);
        assert_eq!(scene.social.field.body, "password");
        scene.event(Event::Key(Key::Enter), 0);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Encryption(Task::Reset(t, _)))) if t == "two"
        ));
        scene.social_result(View::Encryption(Report::Status(Box::new(Status {
            has_key: true,
            unlocked: true,
            backup: true,
            migration: false,
            keeping: stellarr_client::encryption::Keeping::Session,
            devices: None,
            notice: None,
        }))));
        // The conversation opens with the new keys.
        assert!(scene.social.security.is_none());
        assert!(tried(&mut scene));
        // A code nobody waits for any more is never shown.
        let mut gone = locked(1280, 720);
        press(&mut gone, Button::Unlock);
        gone.take_action();
        press(&mut gone, Button::Forgot);
        press(&mut gone, Button::Fresh);
        gone.take_action();
        let encryption = state().conversations[0].encryption.clone();
        gone.social_result(View::Changed("dm".into(), encryption));
        gone.social_result(code("late"));
        assert!(gone.social.security.is_none());
    }

    #[test]
    fn without_a_backup_no_code_is_asked_for() {
        let mut scene = locked(1280, 720);
        press(&mut scene, Button::Unlock);
        scene.take_action();
        scene.social_result(View::BackupState(Backup {
            legacy: false,
            remaining: None,
        }));
        assert!(at(&scene, &Button::Input).is_none() && at(&scene, &Button::Submit).is_none());
        assert_eq!(scene.social.body_refusal(), web!("e2ee.unlock.missing"));
        paint(&scene);
        // Its button goes on to the new keys, and so does the next unlock.
        press(&mut scene, Button::Forgot);
        assert!(matches!(scene.social.security, Some(Security::Forgot)));
        press(&mut scene, Button::Back);
        press(&mut scene, Button::Unlock);
        assert!(matches!(scene.social.security, Some(Security::Forgot)));
    }

    #[test]
    fn a_press_beside_the_card_closes_it_and_one_on_it_does_not() {
        let mut scene = locked(1280, 720);
        press(&mut scene, Button::Unlock);
        let card = at(&scene, &Button::Card).unwrap();
        // The rail and the room stay where they were behind it.
        assert!(scene.side_width() > 0 && scene.composer_off().is_some());
        click(&mut scene, Rect::new(card.x + 8, card.y + 8, 2, 2));
        assert!(scene.social.security.is_some());
        click(&mut scene, Rect::new(card.x - 20, card.y, 4, 4));
        assert!(scene.social.security.is_none());
        // For a finger the code's letters and the answers are larger.
        let tall = |scene: &ChatScene, b| at(scene, &b).unwrap().height;
        let mut scene = locked(1280, 720);
        press(&mut scene, Button::Unlock);
        assert_eq!(
            [Button::Input, Button::Back].map(|b| tall(&scene, b)),
            [46, 42]
        );
        scene.pointer_coarse(true);
        assert_eq!(
            [Button::Input, Button::Back].map(|b| tall(&scene, b)),
            [50, 44]
        );
        // Over a phone it is the window.
        let mut scene = locked(360, 720);
        press(&mut scene, Button::Unlock);
        assert_eq!(at(&scene, &Button::Card), Some(Rect::new(0, 0, 360, 720)));
        assert_eq!(at(&scene, &Button::Back).unwrap().y, 720 - 16 - 44);
    }

    #[test]
    fn the_safety_code_opens_before_it_is_worked_out() {
        let mut scene = locked(1280, 720);
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.take_action();
        scene.friends_nav(&Button::Who);
        press(&mut scene, Button::Run(Op::Safety("dm".into())));
        assert!(scene.social.card().is_some_and(|c| c.sticker));
        assert!(at(&scene, &Button::Confirm).is_none());
        paint(&scene);
        scene.take_action();
        scene.social_result(View::Error("x"));
        assert_eq!(scene.social.refusal(), web!("e2ee.safety.failed"));
        assert!(at(&scene, &Button::Confirm).is_none());
        paint(&scene);
    }

    #[test]
    fn every_card_fits_the_window_at_every_width() {
        for (w, h) in [
            (320, 640),
            (360, 300),
            (767, 720),
            (1280, 720),
            (1440, 300),
            (1440, 900),
        ] {
            let steps: Vec<Box<dyn Fn() -> Security>> = vec![
                Box::new(|| Security::Unlock),
                Box::new(|| Security::History),
                Box::new(|| Security::Forgot),
                Box::new(|| Security::Reset(Secret::new(typed()), "t".into(), true)),
                Box::new(|| Security::Backup(Secret::new(typed()))),
                Box::new(|| Security::Replacement(Secret::new(typed()), "t".into(), true)),
                Box::new(|| Security::Compare(CODE.into())),
                Box::new(|| Security::Review(CODE.into())),
            ];
            // Each step also with an old PIN backup and the attempts line.
            for (step, legacy) in steps.iter().flat_map(|s| [(s, false), (s, true)]) {
                let mut scene = locked(w, h);
                scene.social.security = Some(step());
                scene.social.backup = Some(Backup {
                    legacy,
                    remaining: Some(7),
                });
                if legacy {
                    scene.social.notice =
                        language::worker_message(stellarr_client::encryption::WRONG_CODE);
                }
                let controls = scene.social_buttons();
                assert!(controls.iter().any(|(b, ..)| *b == Button::Dismiss));
                for (b, r, _) in &controls {
                    if *b != Button::Scrim {
                        assert!(r.x >= 0 && r.x + r.width as i32 <= w as i32, "{w}");
                        assert!(r.y >= 0 && r.y + r.height as i32 <= h as i32, "{w}");
                    }
                }
                // What the body holds is reached by keyboard, whole.
                for b in [Button::Input, Button::Saved, Button::Forgot] {
                    if controls.iter().any(|(c, ..)| *c == b) {
                        scene.social.home.focus = Some(b.clone());
                        scene.follow_step();
                        assert!(at(&scene, &b).unwrap().height >= 21, "{w}×{h}");
                    }
                }
                scene.event(Event::Scroll(640), 0);
                paint(&scene);
            }
        }
    }
}
