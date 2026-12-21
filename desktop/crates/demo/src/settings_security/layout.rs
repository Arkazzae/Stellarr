//! One list of pieces per frame, used both to paint and to find what the
//! pointer or keyboard is on, so the two can never disagree.
use super::*;
use crate::controls::{Button, Kit, Look, Place, State, Well};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, centred, in_input};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Primary,
    Plain,
    /// The answer that removes something for good.
    Destroy,
    Quiet,
    /// A main button not available yet, like the web's disabled one.
    Off,
    /// A plain button with an icon before its words.
    With(&'static str),
    /// `.sec-way`: a card that is a button, its words laid on it.
    Card,
}
impl Tone {
    /// The shared control it is, at the size of its height; none for a card.
    pub fn button(self, label: &str, height: u32) -> Option<Button<'_>> {
        let look = match self {
            Tone::Primary | Tone::Off => Look::Primary,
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
    Card(Rect),
    Rule(Rect),
    Text(i32, i32, String, Face, Color),
    Icon(&'static str, i32, i32, u32, Color),
    Button(Rect, Target, String, Tone),
    Field(Rect, Target, String),
    Cells(Rect, Target, usize),
    Meter(Rect, u8),
    Check(Rect, Target, bool, String),
    Qr(Rect),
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
    pub fn text(&mut self, text: &str, size: u32, color: Color, gap: i32) {
        self.y = self.para(self.x, self.y, self.w, text, size, color) + gap;
    }
    /// A section's name above its box, placed as the settings sheet places
    /// it: `.sc-h`, 14/600.
    pub fn heading(&mut self, text: &str) {
        self.list.push(Piece::Text(
            self.x + 4,
            self.y + 6,
            text.to_owned(),
            Face::new(14, 600),
            INK,
        ));
        self.y += 38;
    }
    pub fn button(&mut self, r: Rect, target: Target, label: &str, tone: Tone) {
        self.list
            .push(Piece::Button(r, target, label.to_owned(), tone));
    }
}

/// The width of a pane's button of the web's `size="sm"`, 32 px high.
pub(super) fn button_width(label: &str) -> u32 {
    Tone::Plain.width(label, Place::Sheet, 32)
}

/// A row of a card: icon, title, detail and an optional action on the right.
/// The title is 14 px at `weight`: 550 under `.sec-copy`, 600 in the
/// session and device lists, 400 in the history. The detail is `small` px:
/// 12 under `.sec-copy`, 13 in the session, device and history lists.
#[allow(clippy::too_many_arguments)]
pub(super) fn row(
    f: &mut Flow,
    x: i32,
    w: u32,
    glyph: &'static str,
    (title, weight): (&str, u16),
    (detail, small): (&str, u32),
    detail_color: Color,
    action: Option<(Target, &str, Tone)>,
) {
    let top = f.y;
    let button = action.map(|(_, label, _)| button_width(label)).unwrap_or(0);
    let narrow = w < 420 && button > 0;
    let text_w = if narrow {
        w.saturating_sub(34)
    } else {
        w.saturating_sub(34 + button + 12)
    };
    f.list.push(Piece::Icon(glyph, x, top + 2, 18, LILAC));
    let mut y = f.para_in(x + 30, top, text_w, title, Face::new(14, weight), INK);
    if !detail.is_empty() {
        y = f.para(x + 30, y + 2, text_w, detail, small, detail_color);
    }
    if let Some((target, label, tone)) = action {
        let r = if narrow {
            let r = Rect::new(x + 30, y + 8, button, 32);
            y = r.y + 32;
            r
        } else {
            Rect::new(x + w as i32 - button as i32, top - 2, button, 32)
        };
        f.button(r, target, label, tone);
        f.list
            .push(Piece::Said(Said::About(target), title.to_owned()));
        y = y.max(top + 30);
    }
    f.y = y.max(top + 22);
}

/// The web's `formatShortDate`, "1.12.2026", as every security list
/// writes its dates.
pub(super) fn date(value: &str) -> String {
    stellarr_client::chat_ops::agenda::clock::short_date(value)
}

/// The strength meter's three bars: lit up to `score`, coloured by it.
pub(crate) fn meter(r: Rect, score: u8) -> [(Rect, Color); 3] {
    let gap = 6;
    let w = r.width.saturating_sub(2 * gap) / 3;
    [0u8, 1, 2].map(|i| {
        let bar = Rect::new(r.x + (u32::from(i) * (w + gap)) as i32, r.y, w, r.height);
        let color = match (i < score, score) {
            (false, _) => LINE,
            (true, 1) => RED,
            (true, 2) => LILAC,
            _ => MINT,
        };
        (bar, color)
    })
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
                    off: false,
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
            Piece::Card(r) => {
                s.rounded(*r, 12, PANEL);
                s.border(*r, 12, 1, LINE);
            }
            Piece::Rule(r) => s.fill(*r, LINE),
            Piece::Said(..) => {}
            Piece::Text(x, y, text, face, color) => face.draw(s, *x, *y, text, *color),
            Piece::Icon(name, x, y, size, color) => icon(s, name, *x, *y, *size, *color),
            Piece::Button(r, _, label, t) => match t.button(label, r.height) {
                Some(b) => {
                    let off = *t == Tone::Off;
                    kit.button(s, *r, &b, State { off, ..keyed });
                }
                None => {
                    let (fill, line) = if state.hot {
                        (SOFT, BRAND)
                    } else {
                        (ROOM, self.appearance.tones.line_subtle)
                    };
                    s.rounded(*r, 10, fill);
                    s.border(*r, 10, 1, line);
                    if keyed.focus {
                        kit.ring(s, *r, 10);
                    }
                }
            },
            Piece::Field(r, target, hint) => {
                let well = if kit.place() == Place::Auth {
                    Well::Auth
                } else {
                    Well::Set
                };
                kit.field(s, *r, well, state, false);
                let Some((draft, masked)) = a.draft(*target) else {
                    return;
                };
                let inner = Rect::new(r.x + 14, r.y, r.width.saturating_sub(28), r.height);
                s.with_clip(inner, |s| {
                    // The web's fields set 14/400.
                    let ty = r.y + in_input(14, r.height);
                    if draft.body.is_empty() {
                        draw(s, inner.x, ty, hint, 14, DIM);
                    }
                    let shown;
                    let (body, at) = if masked {
                        shown = "•".repeat(draft.body.chars().count());
                        let at = draft.body[..draft.caret].chars().count() * '•'.len_utf8();
                        (shown.as_str(), at)
                    } else {
                        (draft.body.as_str(), draft.caret)
                    };
                    let caret = caret_x(body, 14, at);
                    let start =
                        inner.x - caret.saturating_sub(inner.width.saturating_sub(4)) as i32;
                    if focused && draft.anchor.is_some() {
                        s.fill(Rect::new(inner.x, ty, inner.width, 18), BRAND)
                    }
                    draw(s, start, ty, body, 14, INK);
                    if focused {
                        s.fill(Rect::new(start + caret as i32, ty, 1, 18), LILAC)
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
            Piece::Meter(r, score) => {
                for (bar, color) in meter(*r, *score) {
                    s.rounded(bar, 2, color);
                }
            }
            Piece::Check(r, _, on, label) => {
                kit.check(s, Rect::new(r.x, r.y + 3, 17, 17), *on, keyed);
                let text_w = r.width.saturating_sub(30);
                for (i, line) in wrap(label, 14, text_w).enumerate() {
                    draw(s, r.x + 30, r.y + 3 + 20 * i as i32, line, 14, BODY);
                }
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
