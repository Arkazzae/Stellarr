//! The pane painted: the shared controls where there is one, and what only
//! this pane has: the theme tiles, the palette's chips and its codes.
use super::super::rows::{Seat, px, snap};
use super::layout::{READING, choice_name, choice_run, lead, role_name, sample};
use super::*;
use crate::controls::{Kit, Place, State, Well};
use crate::editor::Under;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{BASE, FAST, Pose};
use stellarr_ui::text::{Face, LineBox, in_input, mono};

/// What the pane draws that is not a control.
pub(in crate::appearance) enum Part {
    /// The miniature, and what its place leaves out in 64ths of a pixel.
    Stage(i32),
    /// The track of a joined pill.
    Track,
}

/// How the words of a field are set.
#[derive(Clone, Copy)]
enum Hand {
    Name(Face),
    Code,
}
impl Hand {
    const CODE: u32 = 11;
    fn inside(self, r: Rect) -> Rect {
        let pad = match self {
            Self::Name(_) => 15,
            Self::Code => 5,
        };
        Rect::new(
            r.x + pad,
            r.y,
            r.width.saturating_sub(2 * pad as u32),
            r.height,
        )
    }
    /// From the field's left end to the place `at` of the words.
    fn x(self, words: &str, at: usize) -> u32 {
        match self {
            Self::Name(face) => face.caret_x(words, at),
            Self::Code => mono::width(&words[..at], Self::CODE),
        }
    }
    /// The pixel of the caret itself, see [Face::caret_left].
    fn caret(self, words: &str, at: usize) -> u32 {
        match self {
            Self::Name(face) => face.caret_left(words, at),
            Self::Code => mono::caret_left(words, Self::CODE, at),
        }
    }
    /// The height of the caret.
    fn tall(self) -> u32 {
        match self {
            Self::Name(face) => face.size() + 6,
            Self::Code => Self::CODE + 4,
        }
    }
    fn at(self, words: &str, x: u32) -> usize {
        match self {
            Self::Name(face) => face.caret_at(words, x),
            Self::Code => mono::caret_at(words, Self::CODE, x),
        }
    }
    /// How far the words go to the left for the caret to show.
    fn shift(self, words: &Draft, room: u32) -> i32 {
        let caret = self.x(&words.body, words.caret);
        caret.saturating_sub(room.saturating_sub(1)) as i32
    }
}

fn hex_color(code: &str) -> Color {
    let part = |i: usize| {
        code.get(i..i + 2)
            .and_then(|c| u8::from_str_radix(c, 16).ok())
    };
    let [r, g, b] = [0, 2, 4].map(|i| part(i).unwrap_or_default());
    Color::rgba(r, g, b, part(6).unwrap_or(255))
}

impl ChatScene {
    fn look_hand(&self, knob: Knob) -> Hand {
        match knob {
            Knob::Name if self.screen().large() => Hand::Name(Face::new(16, 400)),
            Knob::Name => Hand::Name(Face::regular(14)),
            _ => Hand::Code,
        }
    }
    /// Puts the caret of a field under the pointer, or selects as far.
    pub(super) fn point_typed(&mut self, knob: Knob, rect: Rect, x: i32, extend: bool) {
        let hand = self.look_hand(knob);
        let inside = hand.inside(rect);
        let kept = self.look_kept(knob);
        let looks = &mut self.appearance.looks;
        let (_, mut words) = (looks.typed.take())
            .filter(|(k, _)| *k == knob)
            .unwrap_or_else(|| (knob, Draft::kept(&kept)));
        let x = (x - inside.x + hand.shift(&words, inside.width)).max(0) as u32;
        let at = hand.at(&words.body, x);
        let past = hand.x(&words.body, at) > x;
        let under = Under::new(&words.body, 0, at, past).held(words.held());
        let to = self.clicks.point(&under, extend);
        words.pick(to);
        looks.typed = Some((knob, words));
    }
    pub(in crate::appearance) fn paint_looks_part(&self, s: &mut Surface, r: Rect, part: &Part) {
        match part {
            Part::Stage(rest) => {
                let a = &self.appearance;
                let dress = Dress {
                    tones: &a.tones,
                    wall: true,
                    rest: *rest,
                };
                self.paint_miniature(s, r, &dress)
            }
            Part::Track => self.kit(Place::Sheet, ROOM).track(s, r),
        }
    }
    pub(in crate::appearance) fn paint_looks_item(
        &self,
        s: &mut Surface,
        item: &Item,
        state: State,
    ) -> bool {
        let Target::Looks(knob) = item.target else {
            return false;
        };
        let r = item.rect;
        let state = State {
            off: self.look_off(knob),
            ..state
        };
        // The way back to the defaults stands on the sheet itself.
        let ground = if knob == Knob::Reset { PANEL } else { ROOM };
        let kit = self.kit(Place::Sheet, ground);
        if let Some(button) = self.look_button(knob) {
            let rest = item.rest;
            kit.button(s, r, &Button { rest, ..button }, state);
            return true;
        }
        let on = self.look_on(knob);
        match knob {
            Knob::Tile(i) => self.paint_look_tile(s, r, i, state),
            Knob::Scheme(_) | Knob::Size(_) | Knob::Density(_) => {
                let seat = Seat {
                    at: r,
                    rest: item.rest,
                };
                paint_choice(s, &kit, seat, knob, on, state)
            }
            Knob::Accent(i) => {
                let theme = &self.appearance.current;
                let hex = accents(theme).get(i).map_or(0, |(hex, _)| *hex);
                kit.swatch(s, r, color(hex), on, state);
                if i == 0 {
                    let x = r.x + r.width as i32 + 8;
                    s.fill(Rect::new(x, r.y + 4, 1, r.height - 8), LINE);
                }
            }
            Knob::Any if on => {
                let hex = accent_of(&self.appearance.current);
                kit.swatch(s, r, color(hex), true, state)
            }
            Knob::Any => kit.wheel(s, r, state),
            Knob::Contrast | Knob::Picture => {
                let r = Rect::new(r.x, r.y + 9, r.width, 26);
                kit.switch(s, r, on, state)
            }
            Knob::Board => self.paint_look_board(s, r, state),
            Knob::Name => {
                let writing = State {
                    focus: self.appearance.focus == Some(item.target),
                    ..state
                };
                kit.field(s, r, Well::Set, writing, false);
                self.paint_look_words(s, r, knob, INK)
            }
            Knob::Chip(role) => self.paint_look_chip(s, r, role, state),
            Knob::Code(_) => self.paint_look_code(s, r, knob, state),
            Knob::Shade | Knob::Blur => {
                let Some(range) = knob.range() else {
                    return true;
                };
                let held = self.appearance.looks.held == Some(knob);
                let state = State {
                    hot: state.hot || held,
                    ..state
                };
                kit.slider(s, r, range, self.look_value(knob), state);
                let reading = self.look_reading(knob);
                let face = Face::regular(13).tabular();
                let end = r.x + r.width as i32 + 12 + READING as i32;
                let x = end - face.width(&reading) as i32;
                let top = r.y + (r.height as i32 - 21) / 2;
                let y = LineBox::centred_in(13, 2080, top, 21);
                face.draw(s, x, y, &reading, BODY);
            }
            _ => {}
        }
        true
    }
    pub(super) fn look_reading(&self, knob: Knob) -> String {
        let value = self.look_value(knob);
        if knob == Knob::Shade {
            format!("{value}%")
        } else {
            format!("{value} px")
        }
    }
    /// `.ap-tile`: a theme in its own colours, whatever the one in use.
    fn paint_look_tile(&self, s: &mut Surface, r: Rect, i: usize, state: State) {
        let a = &self.appearance;
        let custom = a.current.custom.clone().filter(|_| i == OWN);
        let theme = Theme {
            own: custom.is_some(),
            custom,
            preset: if i == OWN { 0 } else { i },
            high: a.current.high,
            ..Default::default()
        };
        let name = theme
            .selected()
            .map_or_else(|| PRESETS[theme.preset].label, own_name);
        let colors = palette(theme.clone(), a.light());
        let on = self.look_on(Knob::Tile(i));
        let line = match (on, state.hot) {
            (true, _) => colors[7],
            (_, true) => Tones::of(&theme, a.light()).line_strong,
            _ => colors[3],
        };
        let lift: f32 = if state.hot { -1. } else { 0. };
        let lift = s.ease("tile lift", i, lift, FAST).round() as i32;
        let line = s.ease("tile line", i, line, FAST);
        let r = Rect::new(r.x, r.y + lift, r.width, r.height);
        s.rounded(r, 12, colors[0]);
        // `inset 0 0 0 1px`, inside the border it already has.
        s.border(r, 12, if on { 2 } else { 1 }, line);

        let sw = Rect::new(r.x + 6, r.y + 6, r.width.saturating_sub(12), 46);
        let across = |share: u32| sw.x + (sw.width * share / 100) as i32;
        let end = sw.x + sw.width as i32;
        for (from, to, ground) in [
            (sw.x, across(22), colors[13]),
            (across(22), across(52), colors[1]),
            (across(52), end, colors[0]),
        ] {
            let stripe = Rect::new(from, sw.y, (to - from).max(0) as u32, sw.height);
            s.with_clip(stripe, |s| s.rounded(sw, 8, ground));
        }
        let bar = across(52) + 8;
        let wide = (end - 10 - bar).max(0) as u32;
        let Color { r: red, g, b, .. } = colors[6];
        let faint = Color::rgba(red, g, b, 153);
        s.rounded(Rect::new(bar, sw.y + 20, wide * 7 / 10, 5), 2, faint);
        s.rounded(Rect::new(bar, sw.y + 31, wide, 6), 3, colors[7]);

        let end = r.x + r.width as i32 - 10;
        let y = LineBox::centred_in(13, 2080, r.y + 60, 21);
        view::label_face(s, r.x + 10, y, end, name, Face::new(13, 550), colors[4]);
        if on {
            let tick = Rect::new(r.x + r.width as i32 - 14, r.y - 6, 20, 20);
            let ring = Rect::new(tick.x - 2, tick.y - 2, 24, 24);
            s.rounded(ring, 12, ROOM);
            s.rounded(tick, 10, colors[7]);
            icon(s, "tick", tick.x + 4, tick.y + 4, 12, colors[14]);
        }
        if state.focus {
            self.kit(Place::Sheet, ROOM).ring(s, r, 12);
        }
    }
    /// The line that opens the full palette, with the name of the one in use.
    fn paint_look_board(&self, s: &mut Surface, r: Rect, state: State) {
        let a = &self.appearance;
        // Two sides of a square of 7 px, which turns about its own middle.
        let caret = Rect::new(r.x - 2, r.y + 16, 16, 16);
        let pose = if a.looks.open {
            Pose::REST.moved(-2.5, 1.).turned(90.)
        } else {
            Pose::REST
        };
        let pose = s.ease("palette caret", 0, pose, BASE);
        s.group(pose, caret, |s| {
            icon(s, "caretR", caret.x, caret.y, 16, BODY)
        });
        let y = LineBox::centred(13, r.y, r.height);
        let title = web!("theme.fullPalette");
        let face = Face::new(13, 550);
        let end = r.x + r.width as i32;
        view::label_face(s, r.x + 15, y, end, title, face, BODY);
        let x = r.x + 23 + face.width(title) as i32;
        let name = own_name(in_use(&a.current));
        view::label_face(s, x, y, end, name, Face::regular(13), DIM);
        if state.focus {
            self.kit(Place::Sheet, ROOM).ring(s, r, 6);
        }
    }
    fn paint_look_chip(&self, s: &mut Surface, r: Rect, role: usize, state: State) {
        let tones = &self.appearance.tones;
        let shown = hex_color(&in_use(&self.appearance.current).hex(role));
        if shown.a < 255 {
            // `repeating-conic-gradient`: a chequer that shows through.
            s.rounded(r, 6, ROOM);
            for y in 0..r.height / 5 {
                for x in (0..r.width.div_ceil(5)).filter(|x| (x + y) % 2 == 1) {
                    let (dx, dy) = (5 * x, 5 * y);
                    // The corners are round.
                    let side = x == 0 || dx + 6 > r.width;
                    if side && (y == 0 || dy + 6 > r.height) {
                        continue;
                    }
                    let wide = (r.width - dx).min(5);
                    let at = Rect::new(r.x + dx as i32, r.y + dy as i32, wide, 5);
                    s.fill(at, OVER);
                }
            }
        }
        s.rounded(r, 6, shown);
        let line = if state.hot {
            tones.line_strong
        } else {
            tones.line_subtle
        };
        let line = s.ease("chip line", role, line, FAST);
        s.border(r, 6, 1, line);
        if state.focus {
            self.kit(Place::Sheet, ROOM).ring(s, r, 6);
        }
    }
    /// `.code`: a caption until it is pointed at or written in.
    fn paint_look_code(&self, s: &mut Surface, r: Rect, knob: Knob, state: State) {
        let a = &self.appearance;
        let writing = a.focus == Some(Target::Looks(knob));
        let typed = a.looks.typed.as_ref().filter(|(k, _)| *k == knob);
        let wrong = typed.is_some_and(|(_, words)| code(&words.body).is_none());
        let line = match (wrong, writing, state.hot) {
            (true, ..) => Some(a.tones.danger_line),
            (_, true, _) => Some(BRAND),
            (_, _, true) => Some(a.tones.line_subtle),
            _ => None,
        };
        if writing {
            s.rounded(r, 6, FIELD);
        }
        if let Some(line) = line {
            s.border(r, 6, 1, line);
        }
        self.paint_look_words(s, r, knob, if writing { INK } else { DIM });
    }
    /// The words of a field, their selection and the caret.
    fn paint_look_words(&self, s: &mut Surface, r: Rect, knob: Knob, ink: Color) {
        let a = &self.appearance;
        let kept = Draft::kept(&self.look_kept(knob));
        let typed = a.looks.typed.as_ref().filter(|(k, _)| *k == knob);
        let writing = a.focus == Some(Target::Looks(knob));
        let ime = if writing { self.preedit.as_str() } else { "" };
        let (words, own) = typed.map_or(&kept, |(_, words)| words).composing(ime);
        let hand = self.look_hand(knob);
        let inside = hand.inside(r);
        let left = inside.x
            - if writing {
                hand.shift(&words, inside.width)
            } else {
                0
            };
        let across = |at: usize| left + hand.x(&words.body, at) as i32;
        let seen = Rect::new(inside.x - 1, r.y + 1, inside.width + 2, r.height - 2);
        let tall = hand.tall();
        let line = match hand {
            Hand::Name(face) => LineBox::from(r.y + in_input(face.size(), r.height)),
            Hand::Code => LineBox::centred(Hand::CODE, r.y, r.height),
        };
        let bar = r.y + (r.height as i32 - tall as i32) / 2;
        s.with_clip(seen, |s| {
            let chosen = words.selection();
            if writing && !chosen.is_empty() {
                let (from, to) = (across(chosen.start), across(chosen.end));
                s.fill(Rect::new(from, bar, (to - from).max(0) as u32, tall), BRAND);
            }
            let hint = web!("theme.custom.untitled");
            match hand {
                Hand::Name(face) if words.body.is_empty() => face.draw(s, left, line, hint, DIM),
                Hand::Name(face) => face.draw(s, left, line, &words.body, ink),
                Hand::Code => mono::draw(s, left, line, &words.body, Hand::CODE, ink),
            }
            let (from, to) = (across(own.start), across(own.end));
            if from < to {
                let under = bar + tall as i32 - 2;
                s.fill(Rect::new(from, under, (to - from) as u32, 1), ink);
            }
            if writing && chosen.is_empty() && self.caret_lit(s) {
                let caret = left + hand.caret(&words.body, words.caret) as i32;
                s.fill(Rect::new(caret, bar, 1, tall), INK);
            }
        });
    }
    /// Where an input method puts its window in the field `r`.
    pub(in crate::appearance) fn look_ime(&self, knob: Knob, r: Rect) -> Option<(i32, i32)> {
        let kept = self.look_words(knob)?;
        let (words, _) = kept.composing(&self.preedit);
        let hand = self.look_hand(knob);
        let inside = hand.inside(r);
        let along = hand.x(&words.body, words.caret) as i32;
        let x = inside.x - hand.shift(&words, inside.width) + along;
        Some((x, r.y + (r.height + hand.tall()) as i32 / 2))
    }
    /// What lies over the pane: the colour card or what the thing under the
    /// pointer means, and the dialogs.
    pub(in crate::appearance) fn draw_looks_layers(&self, s: &mut Surface, l: &Layout) {
        if self.appearance.page != Page::Appearance {
            return;
        }
        self.paint_look_layer(s, l);
        self.paint_css(s);
        self.paint_bring(s);
    }
    fn paint_look_layer(&self, s: &mut Surface, l: &Layout) {
        let a = &self.appearance;
        let window = (self.geometry.w, self.geometry.h);
        let kit = self.kit(Place::Sheet, ROOM);
        if let Some(picker) = &a.looks.picker {
            let at = Anchor {
                field: picker.field,
                window,
                pointer: self.pointer,
            };
            return kit.colours(s, &picker.colour, &at, self.keyed(true), |s| {
                self.caret_lit(s)
            });
        }
        let covered = a.pressed.is_some()
            || a.looks.held.is_some()
            || a.looks.css.is_some()
            || a.looks.question.is_some();
        let under = self.pointer.filter(|_| !covered);
        let Some(item) = under.and_then(|at| l.under(at)) else {
            return;
        };
        let Some(hint) = self.look_hint(item.target) else {
            return;
        };
        let id = (item.rect.x, item.rect.y, hint.as_str());
        self.title_note(s, id, item.rect, &hint);
    }
    /// The web's `title` of a control.
    fn look_hint(&self, target: Target) -> Option<String> {
        let Target::Looks(knob) = target else {
            return None;
        };
        let theme = &self.appearance.current;
        let text = match knob {
            Knob::Tile(OWN) => match theme.custom.as_deref() {
                Some(mine) if !mine.author.is_empty() => return Some(mine.author.clone()),
                _ => web!("theme.custom.untitled"),
            },
            Knob::Tile(0) => web!("theme.palette.midnight"),
            Knob::Tile(1) => web!("theme.palette.slate"),
            Knob::Tile(2) => web!("theme.palette.evergreen"),
            Knob::Tile(3) => web!("theme.palette.harbor"),
            Knob::Tile(4) => web!("theme.palette.amethyst"),
            Knob::Tile(_) => web!("theme.palette.ink"),
            Knob::Scheme(2) => web!("theme.scheme.systemDetail"),
            Knob::Scheme(0) => web!("theme.scheme.darkDetail"),
            Knob::Scheme(_) => web!("theme.scheme.lightDetail"),
            Knob::Size(-1) => web!("theme.size.smDetail"),
            Knob::Size(0) => web!("theme.size.mdDetail"),
            Knob::Size(_) => web!("theme.size.lgDetail"),
            Knob::Density(false) => web!("theme.density.cozyDetail"),
            Knob::Density(true) => web!("theme.density.compactDetail"),
            Knob::Accent(i) => accents(theme).get(i)?.1,
            Knob::Any => web!("theme.customAccent"),
            Knob::Chip(role) => return Some(pick_name(role)),
            Knob::Code(_) => web!("theme.colorHexHint"),
            _ => return None,
        };
        Some(text.to_owned())
    }
}

pub(super) fn pick_name(role: usize) -> String {
    tr_fmt!(
        "Wybierz kolor: {}",
        "Pick a color: {}",
        "Wählen Sie eine Farbe: {}",
        role_name(role)
    )
}

/// A choice of a joined pill with what leads its words.
fn paint_choice(s: &mut Surface, kit: &Kit, seat: Seat, knob: Knob, on: bool, state: State) {
    let Seat { at: r, rest } = seat;
    let name = choice_name(knob);
    let lead = lead(knob);
    if lead == 0 {
        return kit.cell(s, r, name, on, None, state);
    }
    kit.cell(s, r, "", on, None, state);
    let ink = if on || state.hot { INK } else { DIM };
    let ink = s.ease("choice ink", name, ink, FAST);
    let end = r.x + r.width as i32;
    let pen = px(r.x) + (px(r.width as i32) - choice_run(knob)).max(px(8)) / 2;
    let x = snap(pen);
    match knob {
        Knob::Scheme(i) => {
            let name = ["moon", "sun", "monitor"][usize::from(i.min(2))];
            let y = r.y + snap(rest + px(r.height as i32 - 16) / 2);
            icon(s, name, x, y, 16, ink)
        }
        Knob::Size(size) => {
            let face = sample(size);
            let at = x + (lead - face.width("Aa")) as i32 / 2;
            face.draw(s, at, face.line_from(r.y, rest, r.height), "Aa", ink)
        }
        _ => {}
    }
    let face = Face::new(12, 600);
    let y = face.line_from(r.y, rest, r.height);
    let pen = i64::from(pen + px(lead as i32 + 7));
    view::label_run(s, pen, y, end - 4, name, face, ink);
}

#[test]
fn a_code_with_opacity_is_seen_through() {
    assert_eq!(hex_color("0a141e"), Color::rgba(10, 20, 30, 255));
    assert_eq!(hex_color("0a141e80"), Color::rgba(10, 20, 30, 128));
}
