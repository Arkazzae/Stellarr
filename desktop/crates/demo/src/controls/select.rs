//! `Dropdown`: a field that shows one choice and the list it is picked from.
//!
//! The scene keeps a [`Select`] for the list, gives it the events first while
//! it is open and draws it last, over everything around the field.
use super::*;
use crate::shell::{mark_in, thumb_in};
use stellarr_ui::icons::{FIELD_ARROW, field_arrow};
use stellarr_ui::text::{LineBox, in_grown_input};

/// One row of the list.
#[derive(Clone, Copy, Default)]
pub(crate) struct Choice<'a> {
    pub label: &'a str,
    /// Why to pick it: a second line in the list and a faint tail on the
    /// field. Empty without one.
    pub detail: &'a str,
    /// Shown, and cannot be picked.
    pub off: bool,
    /// The caption above the row that begins a group.
    pub group: Option<&'a str>,
}
impl<'a> Choice<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            ..Self::default()
        }
    }
}

/// Where a list is and what it offers.
#[derive(Clone, Copy)]
pub(crate) struct Spot<'a> {
    pub field: Rect,
    pub choices: &'a [Choice<'a>],
    pub chosen: Option<usize>,
    /// The window it stays inside.
    pub screen: Screen,
    pub pointer: Option<(i32, i32)>,
}

/// What an event did to a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    /// It is not the list's, and goes on to what is under it. A press
    /// outside closes the list on its way.
    Ignored,
    Used,
    /// This row was picked, and it is not the one chosen already.
    Chosen(usize),
    /// Closed with the choice as it was.
    Closed,
}

/// An open list, or a closed one that remembers what was typed at it.
#[derive(Default)]
pub(crate) struct Select {
    open: bool,
    /// A list of short names: one line a row, what it says and the tick of
    /// the chosen one at the row's end.
    quiet: bool,
    /// The row the arrows and the pointer share.
    lit: usize,
    scroll: u32,
    /// Scroll to the lit row at the next chance.
    seek: bool,
    pressed: Option<Press>,
    typed: (String, u64),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Press {
    Field,
    Row(usize),
    Card,
}

const GAP: i32 = 6;
const EDGE: i32 = 12;
const PAD: i32 = 5;
/// The same in a quiet list, whose rows are 34 px tall, 44 under a finger.
const QUIET_PAD: i32 = 4;
/// How long a typed beginning waits for its next letter.
const TYPING_MS: u64 = 600;

/// A list laid out: the rows' places are inside the content, which scrolls
/// in the card.
struct Laid<'a> {
    card: Rect,
    /// The room around the rows.
    edge: i32,
    /// How far it can scroll.
    limit: u32,
    captions: Vec<(i32, &'a str)>,
    rows: Vec<Row<'a>>,
    size: u32,
    pad: u32,
}
struct Row<'a> {
    y: i32,
    height: u32,
    label: Vec<&'a str>,
    detail: Vec<&'a str>,
}
impl Laid<'_> {
    fn row_at(&self, (x, y): (i32, i32), scroll: u32) -> Option<usize> {
        let inside = self.card.contains(x, y)
            && x >= self.card.x + self.edge
            && x < self.card.x + self.card.width as i32 - self.edge;
        let y = y - self.card.y + scroll as i32;
        let hit = |r: &Row| y >= r.y && y < r.y + r.height as i32;
        inside.then(|| self.rows.iter().position(hit)).flatten()
    }
}

impl<'a> Spot<'a> {
    fn faces(&self, quiet: bool) -> (Face, Face) {
        let size = match (self.screen.phone(), quiet) {
            (true, _) => 15,
            (false, true) => 13,
            (false, false) => 14,
        };
        (Face::new(size, 500), Face::new(12, 400))
    }
    /// Over and under a row's words.
    fn pad(&self) -> u32 {
        if self.screen.phone() { 10 } else { 8 }
    }
    /// The captions and rows in a list `width` px wide, and their height.
    fn rows(&self, width: u32) -> (Vec<(i32, &'a str)>, Vec<Row<'a>>, u32) {
        let (label, detail) = self.faces(false);
        let pad = 100 * self.pad();
        let least = if self.screen.large() { 4400 } else { 0 };
        // The row's padding, the tick's box and the gap after it.
        let room = width.saturating_sub(2 * PAD as u32 + 18 + 14 + 8);
        let mut y = 100 * PAD as u32;
        let (mut captions, mut rows) = (Vec::new(), Vec::new());
        for choice in self.choices {
            if let Some(group) = choice.group {
                captions.push((px(y + 800), group));
                // 12 px on the page's 1.6.
                y += 800 + 1920 + 400;
            }
            let words: Vec<_> = label.wrap(choice.label, room).collect();
            let why: Vec<_> = if choice.detail.is_empty() {
                Vec::new()
            } else {
                detail.wrap(choice.detail, room).collect()
            };
            let mut text = words.len() as u32 * 135 * label.size();
            if !why.is_empty() {
                text += 200 + why.len() as u32 * 1680;
            }
            let height = (text.max(1900) + 2 * pad).max(least);
            rows.push(Row {
                y: px(y),
                height: (px(y + height) - px(y)) as u32,
                label: words,
                detail: why,
            });
            y += height;
        }
        (captions, rows, px(y + 100 * PAD as u32) as u32)
    }
    /// The same in a quiet list.
    fn quiet_rows(&self) -> (Vec<(i32, &'a str)>, Vec<Row<'a>>, u32) {
        let height = if self.screen.large() { 44 } else { 34 };
        let mut y = 100 * QUIET_PAD as u32;
        let (mut captions, mut rows) = (Vec::new(), Vec::new());
        for choice in self.choices {
            if let Some(group) = choice.group {
                captions.push((px(y + 800), group));
                y += 800 + 1920 + 400;
            }
            rows.push(Row {
                y: px(y),
                height,
                label: vec![choice.label],
                detail: vec![choice.detail],
            });
            y += 100 * height;
        }
        (captions, rows, px(y + 100 * QUIET_PAD as u32) as u32)
    }
    /// Under the field, or above it where only that has the room.
    fn laid(&self, quiet: bool) -> Laid<'a> {
        let (w, h) = (self.screen.w as i32, self.screen.h as i32);
        let field = self.field;
        let width = if quiet {
            let most = (w - 2 * EDGE).max(0) as u32;
            field.width.max(240).min(most)
        } else {
            field.width.max(180)
        };
        let below = h - foot(field) - GAP - EDGE;
        let above = field.y - GAP - EDGE;
        let (mut captions, mut rows, mut tall) = if quiet {
            self.quiet_rows()
        } else {
            self.rows(width)
        };
        let up = tall as i32 > below && above > below;
        let most = if up { above } else { below }.clamp(120, 320) as u32;
        if tall > most && !quiet {
            // The scroll bar takes its 8 px from the rows.
            (captions, rows, tall) = self.rows(width - 8);
        }
        let height = tall.min(most);
        let y = if up {
            field.y - GAP - height as i32
        } else {
            foot(field) + GAP
        };
        let x = field.x.min(w - EDGE - width as i32).max(EDGE);
        Laid {
            card: Rect::new(x, y, width, height),
            edge: if quiet { QUIET_PAD } else { PAD },
            limit: tall - height,
            captions,
            rows,
            size: self.faces(quiet).0.size(),
            pad: self.pad(),
        }
    }
}

impl Select {
    pub fn is_open(&self) -> bool {
        self.open
    }
    /// The row the arrows are on, for a screen reader.
    pub fn lit(&self) -> usize {
        self.lit
    }
    /// Where the open list lies.
    pub fn card(&self, at: &Spot) -> Option<Rect> {
        self.open.then(|| at.laid(self.quiet).card)
    }
    /// Opens the list on the choice there is.
    pub fn show(&mut self, chosen: Option<usize>) {
        *self = Self {
            open: true,
            lit: chosen.unwrap_or(0),
            seek: true,
            ..Self::default()
        };
    }
    /// The same with a list of short names, one line a row.
    pub fn show_quiet(&mut self, chosen: Option<usize>) {
        self.show(chosen);
        self.quiet = true;
    }
    pub fn close(&mut self) {
        *self = Self::default();
    }
    /// How far it is scrolled, with the lit row in view when it was moved
    /// there by a key.
    fn offset(&self, laid: &Laid) -> u32 {
        let kept = self.scroll.min(laid.limit);
        let Some(row) = laid.rows.get(self.lit).filter(|_| self.seek) else {
            return kept;
        };
        let top = row.y.max(0) as u32;
        let end = (top + row.height).saturating_sub(laid.card.height);
        kept.clamp(end.min(top), top).min(laid.limit)
    }
    /// The nearest row that can be picked past `from`, or `from`.
    fn step(at: &Spot, from: usize, back: bool) -> usize {
        let can = |i: &usize| !at.choices[*i].off;
        let next = if back {
            (0..from.min(at.choices.len())).rev().find(can)
        } else {
            (from + 1..at.choices.len()).find(can)
        };
        next.unwrap_or(from)
    }
    fn commit(&mut self, at: &Spot, i: usize) -> Pick {
        if at.choices.get(i).is_none_or(|c| c.off) {
            return Pick::Used;
        }
        self.close();
        if at.chosen == Some(i) {
            Pick::Closed
        } else {
            Pick::Chosen(i)
        }
    }
    fn typed(&mut self, at: &Spot, letter: &str, now_ms: u64) -> Pick {
        let (mut prefix, since) = std::mem::take(&mut self.typed);
        if now_ms.saturating_sub(since) > TYPING_MS {
            prefix.clear();
        }
        prefix.push_str(&letter.to_lowercase());
        let count = at.choices.len();
        // From after the row it is on, so that one letter again walks on.
        let from = if self.open { Some(self.lit) } else { at.chosen };
        let from = from.map_or(0, |i| i + 1);
        let hit = (0..count).map(|i| (from + i) % count).find(|i| {
            let c = &at.choices[*i];
            !c.off && c.label.to_lowercase().starts_with(&prefix)
        });
        self.typed = (prefix, now_ms);
        match hit {
            Some(i) if !self.open => {
                let typed = std::mem::take(&mut self.typed);
                let pick = self.commit(at, i);
                self.typed = typed;
                pick
            }
            Some(i) => {
                (self.lit, self.seek) = (i, true);
                Pick::Used
            }
            None => Pick::Used,
        }
    }
    /// The keys of a field that has the keyboard, and everything while the
    /// list is open. A press on the closed field is the scene's own, which
    /// then calls [`Select::show`].
    pub fn event(&mut self, event: &Event, at: &Spot, now_ms: u64) -> Pick {
        if !self.open {
            return match event {
                Event::Key(Key::Down | Key::Up | Key::Enter | Key::Submit) => {
                    self.show(at.chosen);
                    Pick::Used
                }
                Event::Text(t) if t == " " => {
                    self.show(at.chosen);
                    Pick::Used
                }
                Event::Text(t) if t.chars().count() == 1 => self.typed(at, t, now_ms),
                _ => Pick::Ignored,
            };
        }
        let laid = at.laid(self.quiet);
        self.scroll = self.offset(&laid);
        self.seek = false;
        let row = |p| laid.row_at(p, self.scroll);
        let press = |(x, y): (i32, i32)| {
            if laid.card.contains(x, y) {
                Some(row((x, y)).map_or(Press::Card, Press::Row))
            } else {
                at.field.contains(x, y).then_some(Press::Field)
            }
        };
        let from = self.lit;
        let mut lit = |to: usize| {
            (self.lit, self.seek) = (to, true);
            Pick::Used
        };
        match event {
            // Only a hand that moves takes the light from the keyboard.
            Event::Move(x, y) => {
                match row((*x, *y)) {
                    Some(i) if !at.choices[i].off => self.lit = i,
                    None if !laid.card.contains(*x, *y) => return Pick::Ignored,
                    _ => {}
                }
                Pick::Used
            }
            Event::Down => {
                self.pressed = at.pointer.and_then(press);
                if self.pressed.is_some() {
                    return Pick::Used;
                }
                self.close();
                Pick::Ignored
            }
            Event::Up => {
                let began = self.pressed.take();
                match began.filter(|p| at.pointer.and_then(press) == Some(*p)) {
                    Some(Press::Row(i)) => self.commit(at, i),
                    Some(Press::Field) => {
                        self.close();
                        Pick::Closed
                    }
                    _ => Pick::Used,
                }
            }
            Event::Scroll(by) | Event::Wheel(by) => {
                if !at.pointer.is_some_and(|(x, y)| laid.card.contains(x, y)) {
                    return Pick::Ignored;
                }
                let to = i64::from(self.scroll).saturating_add(*by);
                self.scroll = to.clamp(0, i64::from(laid.limit)) as u32;
                Pick::Used
            }
            Event::Key(Key::Down) => lit(Self::step(at, from, false)),
            Event::Key(Key::Up) => lit(Self::step(at, from, true)),
            Event::Key(Key::Home) => {
                let first = at.choices.iter().position(|c| !c.off);
                lit(first.unwrap_or(from))
            }
            Event::Key(Key::End) => {
                let last = at.choices.iter().rposition(|c| !c.off);
                lit(last.unwrap_or(from))
            }
            Event::Key(Key::Enter | Key::Submit) => self.commit(at, self.lit),
            Event::Key(Key::Escape) => {
                self.close();
                Pick::Closed
            }
            Event::Text(t) if t == " " => self.commit(at, self.lit),
            Event::Text(t) if t.chars().count() == 1 => self.typed(at, t, now_ms),
            // The form under it keeps its place.
            Event::Tab { .. } => Pick::Used,
            Event::Blur => {
                self.close();
                Pick::Ignored
            }
            _ => Pick::Ignored,
        }
    }
}

const fn coming(from: &'static [(f32, Pose)]) -> Keyframes<Pose> {
    Keyframes::new(110, STANDARD, Pose::REST, from)
}
pub(super) const FROM_ABOVE: Keyframes<Pose> =
    coming(&[(0., Pose::faded(0.).moved(0., -4.)), (1., Pose::REST)]);
pub(super) const FROM_BELOW: Keyframes<Pose> =
    coming(&[(0., Pose::faded(0.).moved(0., 4.)), (1., Pose::REST)]);

/// The height of a [`Kit::select`] field, in 64ths of a pixel: a line of its
/// words at 1.6 in 9 px of padding and its border, or a finger's room. It is
/// at most 320 px wide, or as wide as its column on a phone. `large` is
/// [`Screen::large`] and `edge` is [`Screen::edge`].
pub(crate) const fn select_height(large: bool, edge: i32) -> i32 {
    if large {
        44 * 64
    } else {
        18 * 64 + 2 * edge + 14 * 160 * 64 / 100
    }
}

/// The height of a [`Kit::native`] field in the settings, in 64ths of a
/// pixel.
pub(crate) const fn native_height(large: bool, edge: i32) -> i32 {
    2 * edge + 64 * if large { 44 } else { 42 }
}

impl Kit<'_> {
    /// Where the web leaves a list to the browser, a `<select>` closed: a
    /// text field whose words the browser puts 4 px further in and ends 12 px
    /// before its `padding-right`, `pad`, and the browser's own arrow.
    pub fn native(
        &self,
        s: &mut Surface,
        r: Rect,
        (label, face, ink): (&str, Face, Color),
        pad: u32,
        at: State,
    ) {
        let shown = if at.off { 0.7 } else { 1. };
        let at = State {
            focus: at.focus && !at.off,
            ..at
        };
        let room = r.width.saturating_sub(19 + 12 + pad + 1);
        let label = crate::shell::ellipsize_face(label, face, room);
        s.group(Pose::faded(shown), r, |s| {
            let dialog = self.place == Place::Dialog;
            let well = if dialog { Well::Step } else { Well::Set };
            self.field(s, r, well, at, false);
            // The browser keeps a line of its own in it, not the page's.
            let y = r.y + in_grown_input(face.size(), r.height);
            face.draw(s, r.x + 19, y, &label, ink);
            let x = r.x + (r.width - FIELD_ARROW.0) as i32 - 4;
            let y = r.y + (r.height + 1 - FIELD_ARROW.1) as i32 / 2;
            field_arrow(s, x, y, ink);
        });
    }
    /// The closed field with the choice it holds, or `hint` when it holds
    /// none that is offered, such as an unplugged microphone.
    pub fn select(
        &self,
        s: &mut Surface,
        r: Rect,
        value: Option<&Choice>,
        hint: &str,
        open: bool,
        at: State,
    ) {
        let keep = if at.off { 50 } else { 100 };
        let fade = |c: Color| wash(self.ground, over(self.ground, self.real(c)), keep);
        s.rounded(r, 10, fade(FIELD));
        let line = match (open, at.hot && !at.off) {
            (true, _) => BRAND,
            (_, true) => LINE,
            _ => self.tones.line_subtle,
        };
        let line = s.ease("select line", s.spot(r), fade(line), FAST);
        s.border(r, 10, 1, line);
        let face = Face::new(if self.phone { 15 } else { 14 }, 500);
        let small = Face::new(13, 400);
        let caret = r.x + r.width as i32 - 25;
        let (x, room) = (r.x + 15, (caret - 10 - r.x - 15).max(0) as u32);
        let y = r.y + centred(face.size(), r.height);
        let (label, ink) = value.map_or((hint, DIM), |v| (v.label, INK));
        let detail = value.map_or("", |v| v.detail);
        let label = crate::shell::ellipsize_face(label, face, room);
        face.draw(s, x, y, &label, fade(ink));
        let used = face.width(&label) + 8;
        if !detail.is_empty() && used < room {
            let drop = baseline(face.size()) - baseline(13);
            let detail = crate::shell::ellipsize_face(detail, small, room - used);
            small.draw(s, x + used as i32, y + drop, &detail, fade(DIM));
        }
        let turn = if open { 180. } else { 0. };
        let turn = s.ease("select caret", s.spot(r), turn, BASE);
        let at_caret = Rect::new(caret, r.y + (r.height as i32 - 14) / 2, 14, 14);
        s.group(Pose::REST.turned(turn), at_caret, |s| {
            icon(s, "caret", at_caret.x, at_caret.y, 14, fade(DIM));
        });
        if at.focus && !at.off {
            self.ring(s, r, 10);
        }
    }
    /// The open list. Nothing while it is closed.
    pub fn list(&self, s: &mut Surface, select: &Select, at: &Spot) {
        if !select.open {
            return;
        }
        let laid = at.laid(select.quiet);
        let card = laid.card;
        // `ui-dropdown-in`: it comes 4 px from the field.
        let up = card.y < at.field.y;
        let frames = if up { &FROM_BELOW } else { &FROM_ABOVE };
        let pose = s.play("select list", s.spot(card), frames);
        s.group(pose, card, |s| self.rows(s, select, at, &laid));
    }
    fn rows(&self, s: &mut Surface, select: &Select, at: &Spot, laid: &Laid) {
        let scroll = select.offset(laid);
        let (label, small) = at.faces(select.quiet);
        let card = laid.card;
        s.shadow(card, 10, 4, 14, self.tones.elev_pop);
        s.rounded(card, 10, PANEL);
        let bar = 8 * u32::from(laid.limit > 0);
        s.with_clip(card, |s| {
            let top = card.y - scroll as i32;
            let x = card.x + laid.edge + if select.quiet { 10 } else { 9 };
            for (y, group) in &laid.captions {
                let y = LineBox::centred_in(12, 1920, top + y, 19);
                Face::new(12, 600).draw(s, x, y, group, DIM);
            }
            for (i, row) in laid.rows.iter().enumerate() {
                let r = Rect::new(
                    card.x + laid.edge,
                    top + row.y,
                    card.width - 2 * laid.edge as u32 - bar,
                    row.height,
                );
                if foot(r) <= card.y || r.y >= foot(card) {
                    continue;
                }
                let choice = &at.choices[i];
                let lit = i == select.lit;
                let ground = self.real(if lit { OVER } else { PANEL });
                let keep = if choice.off { 45 } else { 100 };
                let fade = |c| wash(self.real(PANEL), self.real(c), keep);
                if lit {
                    s.rounded(r, 6, fade(OVER));
                }
                let ink = |c| wash(ground, self.real(c), keep);
                if select.quiet {
                    let chosen = at.chosen == Some(i);
                    let color = match (chosen, lit) {
                        (true, _) => LILAC,
                        (_, true) => INK,
                        _ => BODY,
                    };
                    let y = LineBox::centred_in(laid.size, 135 * laid.size, r.y, r.height);
                    label.draw(s, x, y, choice.label, ink(color));
                    let mut end = r.x + r.width as i32 - 10;
                    if chosen {
                        end -= 14;
                        icon(
                            s,
                            "tick",
                            end,
                            r.y + (r.height as i32 - 14) / 2,
                            14,
                            ink(LILAC),
                        );
                        end -= 10;
                    }
                    let detail = end - small.width(choice.detail) as i32;
                    small.draw(s, detail, y, choice.detail, ink(DIM));
                    continue;
                }
                let y = r.y + laid.pad as i32;
                if at.chosen == Some(i) {
                    icon(s, "tick", x, y + 2, 14, ink(LILAC));
                }
                let line = 135 * laid.size;
                let color = ink(if lit { INK } else { BODY });
                for (n, words) in row.label.iter().enumerate() {
                    let y = LineBox::centred_in(laid.size, line, y + px(n as u32 * line), 19);
                    label.draw(s, x + 22, y, words, color);
                }
                let y = y + px(row.label.len() as u32 * line + 200);
                for (n, words) in row.detail.iter().enumerate() {
                    let y = LineBox::centred_in(12, 1680, y + px(n as u32 * 1680), 17);
                    small.draw(s, x + 22, y, words, ink(DIM));
                }
            }
        });
        if laid.limit > 0 {
            // The mark in the middle of the browser's proportional thumb.
            let (view, all) = (card.height, card.height + laid.limit);
            let thumb = thumb_in(view as i32, all as i32).max(16) as u32;
            let y = card.y + ((view - thumb) * scroll / laid.limit) as i32;
            let (down, mark) = mark_in(thumb as i32);
            let x = card.x + card.width as i32 - 6;
            s.fill(Rect::new(x, y + down, 3, mark as u32), LINE);
        }
    }
}
