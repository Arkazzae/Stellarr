//! One list of pieces per frame, used both to paint and to find what the
//! pointer or keyboard is on, so the two can never disagree.
use super::*;
use crate::controls::{Button, Kit, Look, Place, State, Well};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::FAST;
use stellarr_ui::text::{Face, centred, in_input};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Primary,
    Plain,
    /// The answer that removes something for good.
    Destroy,
    Quiet,
    /// A plain button with an icon before its words.
    With(&'static str),
    /// `.sec-way`: a card that is a button, its words laid on it.
    Card,
}
impl Tone {
    /// The shared control it is, at the size of its height; none for a card.
    pub fn button(self, label: &str, height: u32) -> Option<Button<'_>> {
        let look = match self {
            Tone::Primary => Look::Primary,
            Tone::Plain | Tone::With(_) => Look::Plain,
            Tone::Destroy => Look::Destroy,
            Tone::Quiet => Look::Quiet,
            Tone::Card => return None,
        };
        let mut b = Button::new(look, label);
        if let Tone::With(name) = self {
            b = b.icon(name, 15);
        }
        Some(if height < 36 { b.small() } else { b })
    }
    /// How wide it is in `place` at that height.
    pub fn width(self, label: &str, place: Place, height: u32) -> u32 {
        self.button(label, height).map_or(0, |b| place.width(&b))
    }
}
#[derive(Clone)]
pub(crate) enum Piece {
    Text(i32, i32, String, Face, Color),
    Icon(&'static str, i32, i32, u32, Color),
    Button(Rect, Target, String, Tone),
    Field(Rect, Target, String),
    Cells(Rect, Target, usize),
    Check(Rect, Target, bool, String),
    Qr(Rect),
    /// The row a question is about: its icon, its name and a line about it.
    Subject(Rect, &'static str, String, String),
    /// Words for a screen reader that are not drawn as one: see [`Said`].
    Said(Said, String),
}
/// What a [`Piece::Said`] tells a screen reader.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Said {
    /// A step's title, its lead, or the problem shown in red.
    Title,
    Lead,
    Problem,
    /// The row a control acts on, such as the method a button removes, or
    /// what a card says beyond its name. Read only when it holds nothing
    /// like an address.
    About(Target),
    /// What a control is read out as when its words alone do not say it,
    /// like the web's label on a row's button.
    Name(Target),
}
impl Piece {
    pub fn target(&self) -> Option<(Rect, Target)> {
        match self {
            Piece::Button(r, t, ..)
            | Piece::Field(r, t, _)
            | Piece::Cells(r, t, _)
            | Piece::Check(r, t, ..) => Some((*r, *t)),
            _ => None,
        }
    }
}

/// Pieces placed top to bottom in one column.
pub(super) struct Flow {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub list: Vec<Piece>,
}
impl Flow {
    pub fn new(x: i32, y: i32, w: u32) -> Self {
        Self {
            x,
            y,
            w,
            list: vec![],
        }
    }
    /// Wrapped text at `x` within `w`; returns the bottom.
    pub fn para(&mut self, x: i32, y: i32, w: u32, text: &str, size: u32, color: Color) -> i32 {
        self.para_in(x, y, w, text, Face::regular(size), color)
    }
    /// [Flow::para] in `face`, for the web's bold titles.
    pub fn para_in(&mut self, x: i32, y: i32, w: u32, text: &str, face: Face, color: Color) -> i32 {
        let size = face.size() as i32;
        let line = size + size * 2 / 5;
        let mut y = y;
        for row in face.wrap(text, w.max(40)) {
            self.list
                .push(Piece::Text(x, y + 1, row.to_owned(), face, color));
            y += line;
        }
        y
    }
    pub fn button(&mut self, r: Rect, target: Target, label: &str, tone: Tone) {
        self.list
            .push(Piece::Button(r, target, label.to_owned(), tone));
    }
}

/// The web's `formatShortDate`, "1.12.2026", as every security list
/// writes its dates.
pub(super) fn date(value: &str) -> String {
    stellarr_client::chat_ops::agenda::clock::short_date(value)
}

impl ChatScene {
    /// Whose buttons the open step has: a question's or the account
    /// screens'.
    pub(super) fn step_place(&self) -> Place {
        match self.account.step {
            Some(Step::Confirm(_)) => Place::Dialog,
            _ => Place::Auth,
        }
    }
    /// The step dialog's pieces, with its own focus and the pointer.
    pub(super) fn paint_pieces(&self, s: &mut Surface, list: &[Piece], qr: Option<&Qr>) {
        let a = &self.account;
        let kit = self.kit(self.step_place(), ROOM);
        for piece in list {
            let state = piece.target().map_or(State::default(), |(r, t)| {
                let hot = self.pointer.is_some_and(|(x, y)| r.contains(x, y));
                State {
                    hot,
                    down: hot && a.pressed == Some(t),
                    focus: a.focus == Some(t),
                    off: self.security_off(t),
                }
            });
            self.paint_piece(s, &kit, piece, qr, state);
        }
    }
    /// One piece; `state` comes from whatever holds the keyboard and the
    /// pointer, the step dialog or the settings sheet.
    pub(super) fn paint_piece(
        &self,
        s: &mut Surface,
        kit: &Kit,
        piece: &Piece,
        qr: Option<&Qr>,
        state: State,
    ) {
        let focused = state.focus;
        let keyed = State {
            focus: self.keyed(focused),
            ..state
        };
        let a = &self.account;
        match piece {
            Piece::Said(..) => {}
            Piece::Text(x, y, text, face, color) => face.draw(s, *x, *y, text, *color),
            Piece::Icon(name, x, y, size, color) => icon(s, name, *x, *y, *size, *color),
            Piece::Button(r, target, label, t) => match t.button(label, r.height) {
                Some(b) => kit.button(s, *r, &b, keyed),
                None => {
                    let (fill, line) = if state.hot && !state.off {
                        (SOFT, BRAND)
                    } else {
                        (ROOM, self.appearance.tones.line_subtle)
                    };
                    let id = target.id();
                    let fill = s.ease("way fill", id, fill, FAST);
                    let line = s.ease("way line", id, line, FAST);
                    s.rounded(*r, 10, fill);
                    s.border(*r, 10, 1, line);
                    if keyed.focus {
                        kit.ring(s, *r, 10);
                    }
                }
            },
            Piece::Field(r, target, hint) => {
                let sheet = kit.place() == Place::Sheet;
                let well = if sheet { Well::Set } else { Well::Auth };
                kit.field(s, *r, well, state, a.refused(*target));
                let Some((draft, masked)) = a.draft(*target) else {
                    return;
                };
                let inner = Rect::new(r.x + 14, r.y, r.width.saturating_sub(28), r.height);
                s.with_clip(inner, |s| {
                    // The web's fields set 14/400, and 16 on a phone.
                    let size = if sheet && r.height > 46 { 16 } else { 14 };
                    let face = Face::new(size, 400);
                    let ty = r.y + in_input(size, r.height);
                    if draft.body.is_empty() && !sheet {
                        face.draw(s, inner.x, ty, hint, DIM);
                    }
                    let shown;
                    let (body, at) = if masked {
                        shown = "•".repeat(draft.body.chars().count());
                        let at = draft.body[..draft.caret].chars().count() * '•'.len_utf8();
                        (shown.as_str(), at)
                    } else {
                        (draft.body.as_str(), draft.caret)
                    };
                    let caret = face.caret_x(body, at);
                    let start =
                        inner.x - caret.saturating_sub(inner.width.saturating_sub(4)) as i32;
                    if focused && draft.anchor.is_some() {
                        s.fill(Rect::new(inner.x, ty, inner.width, size + 4), BRAND)
                    }
                    face.draw(s, start, ty, body, INK);
                    if focused {
                        s.fill(Rect::new(start + caret as i32, ty, 1, size + 4), INK)
                    }
                });
            }
            Piece::Cells(r, target, count) => {
                let Some((draft, _)) = a.draft(*target) else {
                    return;
                };
                let chars: Vec<char> = draft.body.chars().collect();
                if *count == 0 {
                    s.rounded(*r, 8, ROOM);
                    s.border(*r, 8, 1, if focused { LILAC } else { LINE });
                    let y = r.y + in_input(16, r.height);
                    draw(s, r.x + 12, y, &draft.body, 16, INK);
                    return;
                }
                let gap = 8;
                let cell = (r.width.saturating_sub(gap * (*count as u32 - 1))) / *count as u32;
                for i in 0..*count {
                    let c = Rect::new(r.x + (i as u32 * (cell + gap)) as i32, r.y, cell, r.height);
                    let current = focused && i == chars.len().min(*count - 1);
                    s.rounded(c, 8, ROOM);
                    s.border(
                        c,
                        8,
                        if current { 2 } else { 1 },
                        if current { LILAC } else { LINE },
                    );
                    if let Some(ch) = chars.get(i) {
                        let mut buf = [0u8; 4];
                        let text = ch.encode_utf8(&mut buf);
                        let w = width(text, 20);
                        draw(
                            s,
                            c.x + (cell.saturating_sub(w) / 2) as i32,
                            c.y + centred(20, r.height),
                            text,
                            20,
                            INK,
                        );
                    }
                }
            }
            Piece::Check(r, _, on, label) => {
                kit.check(s, Rect::new(r.x, r.y + 3, 17, 17), *on, keyed);
                let text_w = r.width.saturating_sub(30);
                for (i, line) in wrap(label, 14, text_w).enumerate() {
                    draw(s, r.x + 30, r.y + 3 + 20 * i as i32, line, 14, BODY);
                }
            }
            Piece::Subject(r, glyph, name, detail) => {
                s.rounded(*r, 10, FIELD);
                s.border(*r, 10, 1, self.appearance.tones.line_subtle);
                let tile = Rect::new(r.x + 13, r.y + 12, 36, 36);
                s.rounded(tile, 10, OVER);
                icon(s, glyph, tile.x + 9, tile.y + 9, 18, BODY);
                let (x, end) = (tile.x + 48, r.x + r.width as i32 - 13);
                view::label_face(s, x, r.y + 11, end, name, Face::new(14, 600), INK);
                view::label(s, x, r.y + 31, end, detail, 13, DIM);
            }
            Piece::Qr(r) => {
                // Dark modules on white with a quiet zone of four, as scanners expect.
                s.rounded(*r, 8, WHITE);
                let Some(code) = qr else { return };
                let n = code.size() as u32 + 8;
                let m = (r.width.min(r.height) / n).max(1);
                let ox = r.x + ((r.width - m * n) / 2) as i32 + 4 * m as i32;
                let oy = r.y + ((r.height - m * n) / 2) as i32 + 4 * m as i32;
                for y in 0..code.size() {
                    for x in 0..code.size() {
                        if code.dark(x, y) {
                            s.fill(
                                Rect::new(
                                    ox + (x as u32 * m) as i32,
                                    oy + (y as u32 * m) as i32,
                                    m,
                                    m,
                                ),
                                Color::rgb(0, 0, 0),
                            );
                        }
                    }
                }
            }
        }
    }
}
