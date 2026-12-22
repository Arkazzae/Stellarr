//! `<input type="color">`: the round button that stands for any colour and
//! the card it opens, with a square of saturation and brightness, a strip of
//! hues and the code to type.
//!
//! The scene keeps a [`Colour`] while the card is open, gives it the events
//! first and draws it last, as it does a [`Select`].
use super::select::{FROM_ABOVE, FROM_BELOW};
use super::*;
use std::sync::LazyLock;
use stellarr_ui::paint::Picture;
use stellarr_ui::text::in_input;

/// The colour in an open card. The hue is kept beside it, as a grey has none
/// to read back.
pub(crate) struct Colour {
    /// In degrees, then saturation and brightness out of 1.
    hue: f32,
    sat: f32,
    val: f32,
    code: Draft,
    on: Part,
    held: Option<Part>,
}
/// What the pointer or the keyboard is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Square,
    Hue,
    Code,
}
/// Where the card hangs from.
#[derive(Clone, Copy)]
pub(crate) struct Anchor {
    pub field: Rect,
    /// The size of the window it stays inside.
    pub window: (u32, u32),
    pub pointer: Option<(i32, i32)>,
}
/// What an event did to the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tint {
    /// It is not the card's, and goes on to what is under it. A press
    /// outside closes the card on its way.
    Ignored,
    Used,
    /// There is another colour to take from [`Colour::hex`].
    Changed,
    Closed,
}

const PAD: i32 = 12;
const SQUARE: (u32, u32) = (208, 136);
const STRIP: u32 = 12;
const CODE: u32 = 36;
const GAP: i32 = 6;
const EDGE: i32 = 12;

struct Laid {
    card: Rect,
    square: Rect,
    strip: Rect,
    chip: Rect,
    code: Rect,
}
impl Anchor {
    fn laid(&self) -> Laid {
        let (w, h) = (self.window.0 as i32, self.window.1 as i32);
        let width = SQUARE.0 + 2 * PAD as u32;
        let height = SQUARE.1 + STRIP + CODE + 4 * PAD as u32;
        let field = self.field;
        let below = foot(field) + GAP;
        let above = field.y - GAP - height as i32;
        let up = below + height as i32 > h - EDGE && above >= EDGE;
        let x = field.x.min(w - EDGE - width as i32).max(EDGE);
        let y = if up {
            above
        } else {
            below.min(h - EDGE - height as i32).max(0)
        };
        let left = x + PAD;
        let square = Rect::new(left, y + PAD, SQUARE.0, SQUARE.1);
        let strip = Rect::new(left, foot(square) + PAD, SQUARE.0, STRIP);
        let chip = Rect::new(left, foot(strip) + PAD, CODE, CODE);
        Laid {
            card: Rect::new(x, y, width, height),
            square,
            strip,
            chip,
            code: Rect::new(left + CODE as i32 + 8, chip.y, SQUARE.0 - CODE - 8, CODE),
        }
    }
}

fn within(r: Rect, by: u32) -> Rect {
    let (x, y) = (r.x + by as i32, r.y + by as i32);
    Rect::new(x, y, r.width - 2 * by, r.height - 2 * by)
}
/// `#rrggbb`, or as much without its `#`.
fn read(code: &str) -> Option<Color> {
    let code = code.trim().trim_start_matches('#');
    let n = u32::from_str_radix(code, 16)
        .ok()
        .filter(|_| code.len() == 6)?;
    let [_, r, g, b] = n.to_be_bytes();
    Some(rgb(r, g, b))
}
/// The colour of a hue, a saturation and a brightness.
fn mixed(hue: f32, sat: f32, val: f32) -> Color {
    let part = |n: f32| {
        let k = (n + hue / 60.) % 6.;
        let v = val - val * sat * k.min(4. - k).clamp(0., 1.);
        (v * 255.).round() as u8
    };
    rgb(part(5.), part(3.), part(1.))
}
/// Its hue in degrees, 0 for a grey, its saturation and its brightness.
fn parts(c: Color) -> (f32, f32, f32) {
    let [r, g, b] = [c.r, c.g, c.b].map(|x| f32::from(x) / 255.);
    let max = r.max(g).max(b);
    let span = max - r.min(g).min(b);
    let hue = if span == 0. {
        0.
    } else if max == r {
        ((g - b) / span).rem_euclid(6.)
    } else if max == g {
        (b - r) / span + 2.
    } else {
        (r - g) / span + 4.
    };
    (hue * 60., if max == 0. { 0. } else { span / max }, max)
}

impl Colour {
    /// The card on `code`, or on the accent where that is none.
    pub fn open(code: &str) -> Self {
        let mut at = Self {
            hue: 0.,
            sat: 0.,
            val: 0.,
            code: Draft::default(),
            on: Part::Square,
            held: None,
        };
        at.take(read(code).unwrap_or(rgb(139, 124, 246)));
        at.spell();
        at
    }
    fn take(&mut self, c: Color) {
        let (hue, sat, val) = parts(c);
        if sat > 0. {
            self.hue = hue;
        }
        (self.sat, self.val) = (sat, val);
    }
    fn color(&self) -> Color {
        mixed(self.hue, self.sat, self.val)
    }
    /// The keyboard is in the field with the code.
    pub fn typing(&self) -> bool {
        self.on == Part::Code
    }
    pub fn hex(&self) -> String {
        let c = self.color();
        format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
    }
    fn spell(&mut self) {
        self.code = Draft::default();
        self.code.insert(&self.hex());
    }
    /// Takes the colour under the pointer, past the edges too while held.
    fn drag(&mut self, part: Part, laid: &Laid, (x, y): (i32, i32)) -> Tint {
        let along =
            |at: i32, from: i32, span: u32| ((at - from) as f32 / (span as f32 - 1.)).clamp(0., 1.);
        let before = self.hex();
        match part {
            Part::Square => {
                self.sat = along(x, laid.square.x, laid.square.width);
                self.val = 1. - along(y, laid.square.y, laid.square.height);
            }
            Part::Hue => self.hue = 359. * along(x, laid.strip.x, laid.strip.width),
            Part::Code => return Tint::Used,
        }
        self.changed(before)
    }
    fn changed(&mut self, before: String) -> Tint {
        self.spell();
        if self.hex() == before {
            Tint::Used
        } else {
            Tint::Changed
        }
    }
    /// An arrow moves a hundredth of the square, or a degree of the strip.
    fn key(&mut self, key: Key) -> Tint {
        let before = self.hex();
        let step = |at: &mut f32, by: f32| *at = (*at + by).clamp(0., 1.);
        match (self.on, key) {
            (_, Key::Enter | Key::Submit | Key::Escape) => return Tint::Closed,
            (Part::Code, _) => {
                self.code.key_at(Rect::default(), Hand::ONE, key, false);
                return self.typed(before);
            }
            (Part::Square, Key::Left) => step(&mut self.sat, -0.01),
            (Part::Square, Key::Right) => step(&mut self.sat, 0.01),
            (Part::Square, Key::Up) => step(&mut self.val, 0.01),
            (Part::Square, Key::Down) => step(&mut self.val, -0.01),
            (Part::Hue, Key::Left | Key::Down) => self.hue = (self.hue - 1.).max(0.),
            (Part::Hue, Key::Right | Key::Up) => self.hue = (self.hue + 1.).min(359.),
            (Part::Hue, Key::PageDown) => self.hue = (self.hue - 30.).max(0.),
            (Part::Hue, Key::PageUp) => self.hue = (self.hue + 30.).min(359.),
            (Part::Hue, Key::Home) => self.hue = 0.,
            (Part::Hue, Key::End) => self.hue = 359.,
            _ => return Tint::Used,
        }
        self.changed(before)
    }
    /// Takes the typed code once it is whole.
    fn typed(&mut self, before: String) -> Tint {
        match read(&self.code.body) {
            Some(c) => {
                self.take(c);
                if self.hex() == before {
                    Tint::Used
                } else {
                    Tint::Changed
                }
            }
            None => Tint::Used,
        }
    }
    pub fn event(&mut self, event: &Event, at: &Anchor) -> Tint {
        let laid = at.laid();
        let part = |(x, y): (i32, i32)| {
            if grown(laid.square, 6).contains(x, y) {
                Some(Part::Square)
            } else if grown(laid.strip, 6).contains(x, y) {
                Some(Part::Hue)
            } else {
                laid.code.contains(x, y).then_some(Part::Code)
            }
        };
        match event {
            Event::Move(x, y) => match self.held {
                Some(part) => self.drag(part, &laid, (*x, *y)),
                None if laid.card.contains(*x, *y) => Tint::Used,
                None => Tint::Ignored,
            },
            Event::Down => {
                let Some(p) = at.pointer else {
                    return Tint::Ignored;
                };
                if at.field.contains(p.0, p.1) {
                    return Tint::Closed;
                }
                if !laid.card.contains(p.0, p.1) {
                    return Tint::Ignored;
                }
                let Some(part) = part(p) else {
                    return Tint::Used;
                };
                (self.on, self.held) = (part, Some(part));
                self.drag(part, &laid, p)
            }
            Event::Up if self.held.take().is_some() => Tint::Used,
            Event::Scroll(_) | Event::Wheel(_) => match at.pointer {
                Some((x, y)) if laid.card.contains(x, y) => Tint::Used,
                _ => Tint::Ignored,
            },
            Event::Tab { reverse } => {
                self.on = match (self.on, reverse) {
                    (Part::Square, false) | (Part::Code, true) => Part::Hue,
                    (Part::Hue, false) | (Part::Square, true) => Part::Code,
                    _ => Part::Square,
                };
                Tint::Used
            }
            Event::Key(Key::SelectAll) => {
                self.code.anchor = Some(0);
                self.code.caret = self.code.body.len();
                Tint::Used
            }
            Event::Key(key) => self.key(*key),
            Event::Text(text) => {
                if self.on != Part::Code {
                    return Tint::Used;
                }
                let before = self.hex();
                let mut kept = text.trim().to_owned();
                kept.retain(|c| c.is_ascii_hexdigit() || c == '#');
                self.code.insert_limited(&kept, 7);
                self.typed(before)
            }
            _ => Tint::Ignored,
        }
    }
}

/// Pixels that stay the same for as long as the app runs.
struct Still {
    size: (u32, u32),
    rgba: Vec<u8>,
}
impl Still {
    fn of(size: (u32, u32), at: impl Fn(f32, f32) -> Color) -> Self {
        let mut rgba = Vec::with_capacity((4 * size.0 * size.1) as usize);
        for y in 0..size.1 {
            for x in 0..size.0 {
                let c = at(
                    x as f32 / (size.0 - 1) as f32,
                    y as f32 / (size.1 - 1) as f32,
                );
                rgba.extend([c.r, c.g, c.b, c.a]);
            }
        }
        Self { size, rgba }
    }
    fn draw(&self, s: &mut Surface, name: &str, r: Rect, radius: u32) {
        let picture = Picture {
            id: crate::images::picture_id("colour", name),
            version: 1,
            width: self.size.0,
            height: self.size.1,
            rgba: &self.rgba,
        };
        s.kept_cover(r, picture, radius);
    }
}
/// What lies over a pure hue in the square: white from the left, black from
/// the foot.
static WASH: LazyLock<Still> = LazyLock::new(|| {
    Still::of(SQUARE, |x, y| {
        let lit = 1. - y;
        let cover = 1. - x * lit;
        let grey = if cover > 0. {
            (1. - x) * lit / cover
        } else {
            0.
        };
        let grey = (grey * 255.).round() as u8;
        Color::rgba(grey, grey, grey, (cover * 255.).round() as u8)
    })
});
static HUES: LazyLock<Still> =
    LazyLock::new(|| Still::of((SQUARE.0, STRIP), |x, _| mixed(359. * x, 1., 1.)));
/// `conic-gradient(in oklch longer hue, oklch(.68 .19 25), oklch(.68 .19 25))`.
static WHEEL: LazyLock<Still> = LazyLock::new(|| {
    Still::of((78, 78), |x, y| {
        // Clockwise from the top.
        let turn = (x - 0.5).atan2(0.5 - y).to_degrees();
        let hue = (25. + turn).rem_euclid(360.);
        crate::chat_ops::oklch(0.68, 0.19, hue as u32)
    })
});

impl Kit<'_> {
    /// A round swatch, `.ap-acc`: a ring of its own colour while it is the
    /// one chosen.
    pub fn swatch(&self, s: &mut Surface, r: Rect, color: Color, on: bool, at: State) {
        self.dot(s, r, at, |s| {
            if on {
                s.rounded(grown(r, 4), r.width / 2 + 4, color);
                s.rounded(grown(r, 2), r.width / 2 + 2, self.ground);
            }
            s.rounded(r, r.width / 2, color);
            if !on {
                let edge = glass(self.real(INK), 36);
                s.border(r, r.width / 2, 1, edge);
            }
        });
    }
    /// `.ap-acc.custom`: the wheel that stands for any colour.
    pub fn wheel(&self, s: &mut Surface, r: Rect, at: State) {
        self.dot(s, r, at, |s| {
            WHEEL.draw(s, "wheel", r, r.width / 2);
            s.rounded(within(r, 5), r.width / 2 - 5, self.ground);
        });
    }
    /// Pointed at, it grows by 1.08.
    fn dot(&self, s: &mut Surface, r: Rect, at: State, draw: impl FnOnce(&mut Surface)) {
        let by = if at.hot && !at.off { 1.08 } else { 1. };
        let by = s.ease("swatch", s.spot(r), by, FAST);
        s.group(Pose::REST.scaled(by), grown(r, 6), draw);
        if at.focus {
            self.ring(s, grown(r, 2), r.width / 2 + 2);
        }
    }
    /// The open card. `lit` says whether a caret shows just now.
    pub fn colours(
        &self,
        s: &mut Surface,
        colour: &Colour,
        at: &Anchor,
        keyed: bool,
        lit: impl FnOnce(&mut Surface) -> bool,
    ) {
        let laid = at.laid();
        let up = laid.card.y < at.field.y;
        let frames = if up { &FROM_BELOW } else { &FROM_ABOVE };
        let pose = s.play("colour card", s.spot(laid.card), frames);
        s.group(pose, laid.card, |s| {
            let lit = colour.on == Part::Code && lit(s);
            self.card(s, colour, &laid, keyed, lit)
        });
    }
    fn card(&self, s: &mut Surface, colour: &Colour, laid: &Laid, keyed: bool, lit: bool) {
        s.shadow(laid.card, 10, 4, 14, self.tones.elev_pop);
        s.rounded(laid.card, 10, PANEL);
        s.border(laid.card, 10, 1, self.tones.line_subtle);
        let square = laid.square;
        s.rounded(square, 6, mixed(colour.hue, 1., 1.));
        WASH.draw(s, "wash", square, 6);
        HUES.draw(s, "hues", laid.strip, STRIP / 2);
        let on = |part: Part| keyed && colour.on == part;
        let along = |part: f32, from: i32, span: u32| from + (part * (span - 1) as f32) as i32;
        let x = along(colour.sat, square.x, square.width);
        let y = along(1. - colour.val, square.y, square.height);
        self.thumb(s, (x, y), colour.color(), on(Part::Square));
        let strip = laid.strip;
        let x = along(colour.hue / 359., strip.x, strip.width);
        let y = strip.y + STRIP as i32 / 2;
        self.thumb(s, (x, y), mixed(colour.hue, 1., 1.), on(Part::Hue));
        s.rounded(laid.chip, 10, colour.color());
        s.border(laid.chip, 10, 1, glass(self.real(INK), 36));
        let typing = colour.on == Part::Code;
        let state = State {
            focus: typing,
            ..State::default()
        };
        self.field(s, laid.code, Well::Set, state, false);
        let face = Face::regular(14).tabular();
        let (x, y) = (laid.code.x + 14, laid.code.y + in_input(14, CODE));
        s.with_clip(laid.code, |s| {
            face.draw(s, x, y, &colour.code.body, INK);
            if lit {
                let at = face.caret_left(&colour.code.body, colour.code.caret);
                s.fill(Rect::new(x + at as i32, y - 1, 1, 20), INK);
            }
        });
    }
    /// What is dragged: a white ring round the colour it stands on.
    fn thumb(&self, s: &mut Surface, (x, y): (i32, i32), color: Color, focus: bool) {
        let r = Rect::new(x - 8, y - 8, 16, 16);
        if focus {
            s.rounded(grown(r, 3), 11, self.tones.accent_quiet);
        }
        s.shadow(r, 8, 1, 3, Color::rgba(0, 0, 0, 160));
        s.rounded(r, 8, WHITE);
        s.rounded(within(r, 2), 6, color);
    }
}

#[cfg(test)]
mod tests;
