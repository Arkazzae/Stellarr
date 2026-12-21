//! One list of pieces per frame, used both to paint and to find what the
//! pointer or keyboard is on, so the two can never disagree.
use super::*;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, centred, in_input};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Primary,
    Plain,
    Danger,
    Quiet,
    /// Not available yet, like the web's disabled button.
    Off,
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

/// `text` cut with an ellipsis to fit `space` pixels.
pub(super) fn fit(text: &str, size: u32, space: u32) -> std::borrow::Cow<'_, str> {
    if width(text, size) <= space {
        return text.into();
    }
    let room = space.saturating_sub(width("…", size));
    let mut cut = String::new();
    for c in text.chars() {
        cut.push(c);
        if width(&cut, size) > room {
            cut.pop();
            break;
        }
    }
    format!("{}…", cut.trim_end()).into()
}

pub(super) fn button_width(label: &str) -> u32 {
    width(label, 14) + 28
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

fn tone(t: Tone) -> (Color, Color, Option<Color>) {
    match t {
        Tone::Primary => (BRAND, ON_BRAND, None),
        Tone::Plain => (FIELD, INK, Some(LINE)),
        Tone::Danger => (FIELD, RED, Some(LINE)),
        Tone::Quiet => (PANEL, LILAC, None),
        Tone::Off => (FIELD, DIM, Some(LINE)),
    }
}

impl ChatScene {
    /// The step dialog's pieces, with its own focus and the pointer.
    pub(super) fn paint_pieces(&self, s: &mut Surface, list: &[Piece], qr: Option<&Qr>) {
        let a = &self.account;
        for piece in list {
            let (focused, hot) = piece.target().map_or((false, false), |(r, t)| {
                (
                    a.focus == Some(t),
                    self.pointer.is_some_and(|(x, y)| r.contains(x, y)),
                )
            });
            self.paint_piece(s, piece, qr, focused, hot);
        }
    }
    /// One piece; `focused` and `hot` come from whatever holds the keyboard
    /// and the pointer, the step dialog or the settings sheet.
    pub(super) fn paint_piece(
        &self,
        s: &mut Surface,
        piece: &Piece,
        qr: Option<&Qr>,
        focused: bool,
        hot: bool,
    ) {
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
            Piece::Button(r, _, label, t) => {
                let (bg, fg, edge) = tone(*t);
                s.rounded(
                    *r,
                    8,
                    if hot && !matches!(t, Tone::Primary | Tone::Off) {
                        OVER
                    } else {
                        bg
                    },
                );
                if let Some(edge) = edge {
                    s.border(*r, 8, 1, edge)
                }
                if focused {
                    s.border(*r, 8, 2, LILAC)
                }
                let label = fit(label, 14, r.width.saturating_sub(16));
                let w = width(&label, 14);
                draw(
                    s,
                    r.x + (r.width.saturating_sub(w) / 2) as i32,
                    r.y + centred(14, r.height),
                    &label,
                    14,
                    fg,
                );
            }
            Piece::Field(r, target, hint) => {
                s.rounded(*r, 8, ROOM);
                s.border(*r, 8, 1, if focused { LILAC } else { LINE });
                let Some((draft, masked)) = a.draft(*target) else {
                    return;
                };
                let inner = Rect::new(r.x + 10, r.y, r.width.saturating_sub(20), r.height);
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
                let b = Rect::new(r.x, r.y + 2, 20, 20);
                s.rounded(b, 5, if *on { BRAND } else { ROOM });
                s.border(
                    b,
                    5,
                    if focused { 2 } else { 1 },
                    if focused { LILAC } else { LINE },
                );
                if *on {
                    icon(s, "check", b.x + 2, b.y + 2, 16, ON_BRAND);
                }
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
