//! The cards of the dialogs around servers. A dialog places what stands on
//! its card, [`Piece`]s to paint and [`Stop`]s to reach, in the window's own
//! pixels; painting, pointing, the keyboard and a screen reader all work
//! from that one layout, and so does the card's way out after it has closed.
use super::*;
use crate::accessibility::{Snapshot, Target};
use crate::accessibility::{groups::Groups, states::refuse, typed::Wrap, words::Word};
use crate::appearance::rows::{px, snap};
use crate::controls::{Button, Look, Place, Screen, State, Well};
use crate::editor::Under;
use crate::settings_frame::{Dragged, Scroller};
use crate::shell::{BAR, Bar};
use accesskit::{Action as Request, Live, Node, Role, Toggled};
use std::ops::Range;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{BASE, Calm, Curve, FAST, Keyframes, Pose, SLOW, STANDARD};
use stellarr_ui::text::{Face, LineBox, centred_in, in_input, mono};
use unicode_segmentation::UnicodeSegmentation;
mod hold;
pub(crate) use hold::{Heard, Hold};

/// What a phone's fields are typed in, as light as the text around them.
pub(crate) const BIG: Face = Face::new(16, 400);

/// The stop Tab goes to from the one at `from` of `n`, round the ends and past
/// what is not `open`.
pub(crate) fn tabbed(
    n: usize,
    from: Option<usize>,
    reverse: bool,
    open: impl Fn(usize) -> bool,
) -> Option<usize> {
    let next = |i: usize| (if reverse { i + n - 1 } else { i + 1 }) % n;
    let first = match from {
        Some(i) => next(i),
        None if reverse => n.checked_sub(1)?,
        None => 0,
    };
    std::iter::successors(Some(first), |i| Some(next(*i)))
        .take(n)
        .find(|i| open(*i))
}
/// The choice of `n` an arrow, Home or End goes to from the one at `at`, round
/// the ends.
pub(crate) fn turned(at: usize, n: usize, key: Key) -> Option<usize> {
    Some(match key {
        Key::Left | Key::Up => (at + n - 1) % n,
        Key::Right | Key::Down => (at + 1) % n,
        Key::Home => 0,
        Key::End => n - 1,
        _ => return None,
    })
}

/// What a line `line` hundredths of a pixel high takes: Chrome cuts it to
/// 64ths of a pixel, which the lines under it add up.
pub(crate) fn laid(line: u32) -> f32 {
    (line * 64 / 100) as f32 / 64.
}
/// Where each button of a `.dlg-foot` begins in its `room`, and how wide it
/// is. They share what is left beside their borders, so one with a border is
/// wider by it than one without.
pub(crate) fn shares(room: u32, gap: u32, looks: &[Look]) -> Vec<(i32, u32)> {
    let count = looks.len() as u32;
    let borders: u32 = looks.iter().map(|l| l.border()).sum();
    let taken = gap * count.saturating_sub(1) + borders;
    let each = px(room.saturating_sub(taken) as i32) / count.max(1) as i32;
    let mut at = 0;
    let place = |look: &Look| {
        let from = snap(at);
        at += each + px(look.border() as i32);
        let wide = snap(at) - from;
        at += px(gap as i32);
        (from, wide as u32)
    };
    looks.iter().map(place).collect()
}
/// How tall the caret among words in `face` is: as far as an em of 1.26 goes.
fn caret_tall(face: Face) -> u32 {
    (126 * face.size() + 50) / 100
}
/// How far under the whole pixel nearest to it a place is, in 64ths.
pub(crate) fn rest_of(y: f32) -> i32 {
    ((y - y.round()) * 64.).round() as i32
}

/// A button with its words, as [`controls::Button`] paints it.
#[derive(Clone)]
pub(crate) struct Deed {
    pub place: Place,
    pub look: Look,
    pub label: String,
    pub icon: Option<(&'static str, u32)>,
    pub small: bool,
    pub busy: bool,
    pub off: bool,
    /// [`Button::gap`].
    pub gap: Option<u32>,
    /// [`Button::rest`].
    pub rest: i32,
}
impl Deed {
    pub fn new(place: Place, look: Look, label: impl Into<String>) -> Self {
        Self {
            place,
            look,
            label: label.into(),
            icon: None,
            small: false,
            busy: false,
            off: false,
            gap: None,
            rest: 0,
        }
    }
    pub fn small(self) -> Self {
        Self {
            small: true,
            ..self
        }
    }
    pub fn icon(self, name: &'static str, size: u32) -> Self {
        Self {
            icon: Some((name, size)),
            ..self
        }
    }
    pub fn busy(self, busy: bool) -> Self {
        Self { busy, ..self }
    }
    pub fn off(self, off: bool) -> Self {
        Self { off, ..self }
    }
    /// With `gap` px between the icon and the label.
    pub fn gap(self, gap: u32) -> Self {
        Self {
            gap: Some(gap),
            ..self
        }
    }
    /// Beginning at `y`, which its box takes the nearest whole pixel of.
    pub fn from(self, y: f32) -> Self {
        Self {
            rest: rest_of(y),
            ..self
        }
    }
    fn button(&self) -> Button<'_> {
        Button {
            look: self.look,
            label: &self.label,
            icon: self.icon,
            small: self.small,
            busy: self.busy,
            face: None,
            gap: self.gap,
            rest: self.rest,
        }
    }
    /// As wide as its words.
    pub fn width(&self) -> u32 {
        self.place.width(&self.button())
    }
}

/// How a textarea lays its lines in its box, which is all within its edge.
#[derive(Clone, Copy)]
pub(crate) struct Area {
    /// Their height in hundredths of a pixel.
    pub pitch: u32,
    /// What stays free over the first and under the last.
    pub pad: i32,
    /// How far it is scrolled.
    pub down: i32,
    /// Its corner can be dragged, which takes the end of its bar.
    pub corner: bool,
}
impl Area {
    /// How far down the letters of its `i`th line stand.
    fn line(self, face: Face, i: usize) -> i32 {
        let first = centred_in(face.size(), self.pitch, self.pitch / 100);
        self.pad + first + (i as u32 * self.pitch / 100) as i32
    }
}
/// What stays free beside a textarea's words.
const ASIDE: u32 = 14;

/// What is typed in a field, or its hint, and the caret.
#[derive(Clone)]
pub(crate) struct Entry<H> {
    pub hit: H,
    pub body: String,
    pub caret: usize,
    pub picked: Range<usize>,
    /// What of `body` an input method still composes.
    pub composed: Range<usize>,
    pub hint: String,
    pub face: Face,
    pub hint_face: Face,
    pub ink: Color,
    /// `text-transform: uppercase`, which leaves what was typed alone.
    pub upper: bool,
    /// In the code font, on its grid.
    pub code: bool,
    /// A dot stands for every letter.
    pub masked: bool,
    /// Set where it takes several lines.
    pub area: Option<Area>,
    /// How far under its whole pixel a field of one line begins, in 64ths.
    pub rest: i32,
}
impl<H> Entry<H> {
    pub fn new(hit: H, draft: Option<&Draft>, hint: impl Into<String>, face: Face) -> Self {
        Self {
            hit,
            body: draft.map_or_else(String::new, |d| d.body.clone()),
            caret: draft.map_or(0, |d| d.caret),
            picked: draft.map_or(0..0, Draft::selection),
            composed: 0..0,
            hint: hint.into(),
            face,
            hint_face: face,
            ink: INK,
            upper: false,
            code: false,
            masked: false,
            area: None,
            rest: 0,
        }
    }
    /// In a box that begins at `y` and takes the nearest whole pixel of it.
    pub fn from(self, y: f32) -> Self {
        Self {
            rest: rest_of(y),
            ..self
        }
    }
    /// Where a field of one line in `r` has its words.
    fn row(&self, face: Face, r: Rect) -> i32 {
        let line = face.line_from(r.y, self.rest, r.height);
        line.top(face.size(), 1.)
    }
    /// A field whose words are never shown: a dot stands for every letter.
    pub fn masked(hit: H, d: &Draft, face: Face) -> Self {
        let dots = |at: usize| d.body[..at].chars().count() * DOT.len();
        let picked = d.selection();
        Self {
            body: DOT.repeat(d.body.chars().count()),
            caret: dots(d.caret),
            picked: dots(picked.start)..dots(picked.end),
            masked: true,
            ..Self::new(hit, None, "", face)
        }
    }
    /// The words with what an input method composes at the caret.
    pub fn composing(mut self, words: &str) -> Self {
        if !words.is_empty() {
            let from = self.caret.min(self.body.len());
            self.body.insert_str(from, words);
            self.caret = from + words.len();
            self.composed = from..self.caret;
            self.picked = self.caret..self.caret;
        }
        self
    }
    /// The foot of the caret in `r`, which an input method puts its window at.
    pub fn caret_foot(&self, r: Rect) -> (i32, i32) {
        let tall = caret_tall(self.face) as i32;
        let Some(area) = self.area else {
            let at = self.along_to(&self.shown(&self.body), self.shown_at(self.caret));
            let y = self.row(self.face, r) + tall;
            return (r.x - self.pushed(true, r.width) + at as i32, y);
        };
        let (lines, most) = self.laid(r, area);
        let i = self.caret_line(&lines);
        let line = lines[i].clone();
        let at = self.caret.min(line.end) - line.start;
        let y = r.y - area.down.clamp(0, most) + area.line(self.face, i) + tall;
        (r.x + self.along_to(&self.body[line], at) as i32, y)
    }
    /// How far into `text` the caret before byte `at` stands.
    fn along_to(&self, text: &str, at: usize) -> u32 {
        if self.code {
            mono::width(&text[..at], self.face.size())
        } else {
            self.face.caret_x(text, at)
        }
    }
    /// The pixel of the caret itself, see [Face::caret_left].
    fn caret_left(&self, text: &str, at: usize) -> u32 {
        if self.code {
            mono::caret_left(text, self.face.size(), at)
        } else {
            self.face.caret_left(text, at)
        }
    }
    /// The byte of `text` that a press `x` into it is nearest to.
    fn byte_at(&self, text: &str, x: u32) -> usize {
        if self.code {
            mono::caret_at(text, self.face.size(), x)
        } else {
            self.face.caret_at(text, x)
        }
    }
    /// How far what is typed is pushed left to keep the caret in `width`.
    fn pushed(&self, on: bool, width: u32) -> i32 {
        if !on {
            return 0;
        }
        let at = self.along_to(&self.shown(&self.body), self.shown_at(self.caret));
        at.saturating_sub(width.saturating_sub(2)) as i32
    }
    fn shown(&self, text: &str) -> String {
        if self.upper {
            text.to_uppercase()
        } else {
            text.to_owned()
        }
    }
    /// Where byte `at` of `body` is in what is shown of it.
    fn shown_at(&self, at: usize) -> usize {
        self.shown(&self.body[..at.min(self.body.len())]).len()
    }
    /// What is at `(x, y)` in `r`; the field had the keyboard before if `on`.
    pub fn under(&self, r: Rect, on: bool, (x, y): (i32, i32)) -> Under<'_> {
        let at = self.at(r, on, x, y);
        let (lines, i, past) = self.line_at(r, on, x, y);
        let line = lines[i].clone();
        // The caret may be nearer to the far side of the letter, and never
        // gets past the space a line breaks at.
        let text = self.shown(&self.body[line.clone()]);
        let stands = self.along_to(&text, self.shown_at(at) - self.shown_at(line.start));
        let broken = at < line.end && at == self.last(&lines, i);
        let from = if self.caret == self.picked.start {
            self.picked.end
        } else {
            self.picked.start
        };
        Under::new(&self.body, line.start, at, stands > past || broken)
            .masked(self.masked)
            .held((from, self.caret))
    }
    /// The lines, which of them is at `y`, and how far into it `x` is.
    fn line_at(&self, r: Rect, on: bool, x: i32, y: i32) -> (Vec<Range<usize>>, usize, u32) {
        let Some(area) = self.area else {
            let from = r.x - self.pushed(on, r.width);
            let all = std::iter::once(0..self.body.len());
            return (all.collect(), 0, (x - from).max(0) as u32);
        };
        let (lines, most) = self.laid(r, area);
        let far = y - r.y - area.pad + area.down.clamp(0, most);
        let row = (far.max(0) as u32 * 100 / area.pitch) as usize;
        let row = row.min(lines.len() - 1);
        (lines, row, (x - r.x).max(0) as u32)
    }
    /// The byte of `body` a press at `x` and `y` puts the caret before.
    pub fn at(&self, r: Rect, on: bool, x: i32, y: i32) -> usize {
        let (lines, i, past) = self.line_at(r, on, x, y);
        if self.upper {
            // Case can change a letter's length, so the letters are walked.
            let along = |i: usize| self.face.width(&self.shown(&self.body[..i]));
            let letters = self.body.char_indices();
            let sides = letters.map(|(i, c)| (i, i + c.len_utf8()));
            return sides
                .take_while(|&(from, to)| along(from) + along(to) <= 2 * past)
                .last()
                .map_or(0, |(_, to)| to);
        }
        self.on_line(&lines, i, past)
    }
    /// The lines of a textarea with `width` for its words, as ranges of
    /// `body`: a written line break always breaks.
    fn lines(&self, width: u32) -> Vec<Range<usize>> {
        let mut lines = vec![];
        let mut from = 0;
        for part in self.body.split('\n') {
            let end = from + part.len();
            let mut at = from;
            while at < end {
                let next = at + broken(self.face, &self.body[at..end], width);
                lines.push(at..next);
                at = next;
            }
            if part.is_empty() {
                lines.push(from..from);
            }
            from = end + 1;
        }
        lines
    }
    /// The lines of a textarea in `r`, and how far it scrolls. While it does,
    /// its scrollbar takes its width from the words.
    fn laid(&self, r: Rect, area: Area) -> (Vec<Range<usize>>, i32) {
        let most = |lines: &[Range<usize>]| {
            let tall = lines.len() as u32 * area.pitch / 100;
            (tall as i32 + 2 * area.pad - r.height as i32).max(0)
        };
        let lines = self.lines(r.width);
        if most(&lines) == 0 {
            return (lines, 0);
        }
        let lines = self.lines(r.width.saturating_sub(BAR));
        let most = most(&lines);
        (lines, most)
    }
    /// The byte that `x` into the `i`th of `lines` is nearest to.
    fn on_line(&self, lines: &[Range<usize>], i: usize, x: u32) -> usize {
        let line = lines[i].clone();
        (line.start + self.byte_at(&self.body[line], x)).min(self.last(lines, i))
    }
    /// The furthest the caret gets on the `i`th of `lines`: one that goes on
    /// in the next ends before the space it breaks at.
    fn last(&self, lines: &[Range<usize>], i: usize) -> usize {
        let line = lines[i].clone();
        if lines.get(i + 1).is_none_or(|next| next.start > line.end) {
            return line.end;
        }
        let mut letters = self.body[line.clone()].grapheme_indices(true);
        line.start + letters.next_back().map_or(0, |(at, _)| at)
    }
    /// The line the caret is on among `lines`.
    fn caret_line(&self, lines: &[Range<usize>]) -> usize {
        lines
            .iter()
            .rposition(|l| l.start <= self.caret)
            .unwrap_or(0)
    }
    /// How far a textarea in `r` is scrolled once its caret shows.
    pub fn reveal(&self, r: Rect) -> i32 {
        let Some(area) = self.area else { return 0 };
        let (lines, most) = self.laid(r, area);
        let top = area.line(self.face, self.caret_line(&lines)) - 1;
        let foot = top + self.face.size() as i32 + 6;
        let down = area.down.min(top).max(foot - r.height as i32);
        down.clamp(0, most)
    }
    /// How far a textarea in `r` is scrolled once the wheel has turned by
    /// `by`, unless it goes no further that way.
    pub fn rolled(&self, r: Rect, by: i64) -> Option<i32> {
        let area = self.area?;
        let (_, most) = self.laid(r, area);
        let down = area.down.clamp(0, most);
        let to = (i64::from(down) + by).clamp(0, i64::from(most)) as i32;
        (to != down).then_some(to)
    }
    /// The scrollbar of a textarea in `r`, while it scrolls.
    pub fn bar(&self, r: Rect) -> Option<Bar> {
        let area = self.area?;
        let (_, most) = self.laid(r, area);
        let high = r.height.saturating_sub(if area.corner { BAR } else { 0 });
        let view = Rect::new(r.x - ASIDE as i32, r.y, r.width + 2 * ASIDE, high);
        bar(view, area.down.clamp(0, most), most)
    }
    /// Where the caret lands from a key that moves it by lines, in a textarea
    /// in `r`.
    pub fn along(&self, r: Rect, key: Key) -> usize {
        let Some(area) = self.area else {
            return self.caret;
        };
        let (lines, _) = self.laid(r, area);
        let i = self.caret_line(&lines);
        if key == Key::End {
            return self.last(&lines, i);
        }
        line_on(&self.body, &lines, i, key, |to| {
            let line = lines[i].clone();
            let at = self.caret.min(line.end) - line.start;
            let x = self.along_to(&self.body[line], at);
            self.on_line(&lines, to, x)
        })
    }
    /// `lit` is whether its caret shows just now.
    fn paint(&self, s: &mut Surface, r: Rect, on: bool, lit: bool) {
        s.with_clip(r, |s| {
            if self.body.is_empty() {
                let face = self.hint_face;
                let y = match self.area {
                    Some(area) => r.y + area.line(face, 0),
                    None => self.row(face, r),
                };
                face.draw(s, r.x, y, &self.shown(&self.hint), DIM);
                if lit {
                    s.fill(Rect::new(r.x, y, 1, caret_tall(face)), INK);
                }
                return;
            }
            let Some(area) = self.area else {
                let y = self.row(self.face, r);
                let left = r.x - self.pushed(on, r.width);
                return self.paint_line(s, (left, y), 0..self.body.len(), on, lit);
            };
            let (lines, most) = self.laid(r, area);
            let caret = self.caret_line(&lines);
            let top = r.y - area.down.clamp(0, most);
            for (i, line) in lines.into_iter().enumerate() {
                let y = top + area.line(self.face, i);
                if y < r.y + r.height as i32 && y + area.pitch as i32 / 100 > r.y {
                    self.paint_line(s, (r.x, y), line, on, lit && i == caret);
                }
            }
        });
    }
    /// One line of the words, over what is picked of it while the field is
    /// `on`, and the caret where it stands on it.
    fn paint_line(
        &self,
        s: &mut Surface,
        (x, y): (i32, i32),
        line: Range<usize>,
        on: bool,
        caret: bool,
    ) {
        let (face, tall) = (self.face, self.face.size() + 6);
        let text = self.shown(&self.body[line.clone()]);
        let from = self.shown_at(line.start);
        let stands = |at: usize| x + self.along_to(&text, self.shown_at(at) - from) as i32;
        let picked = self.picked.start.max(line.start)..self.picked.end.min(line.end);
        if on && picked.start < picked.end {
            let (a, b) = (stands(picked.start), stands(picked.end));
            s.fill(Rect::new(a, y - 1, (b - a).max(0) as u32, tall), SOFT);
        }
        if self.code {
            mono::draw(s, x, y, &text, face.size(), self.ink);
        } else {
            face.draw(s, x, y, &text, self.ink);
        }
        let composed = self.composed.start.max(line.start)..self.composed.end.min(line.end);
        if on && composed.start < composed.end {
            let (a, b) = (stands(composed.start), stands(composed.end));
            let under = y + tall as i32 - 2;
            s.fill(Rect::new(a, under, (b - a).max(0) as u32, 1), self.ink);
        }
        if caret && self.picked.is_empty() {
            let at = self.shown_at(self.caret.min(line.end)) - from;
            let left = x + self.caret_left(&text, at) as i32;
            s.fill(Rect::new(left, y, 1, caret_tall(face)), INK);
        }
    }
}
/// How much of `text` one line of a textarea takes: up to the last space with
/// room before it and every space after that, which hang over the end, or as
/// much of a word as fits where it is longer than the line.
fn broken(face: Face, text: &str, width: u32) -> usize {
    let blank = |t: &str| t.len() - t.trim_start_matches(' ').len();
    let lead = blank(text);
    let room = width.saturating_sub(face.caret_x(text, lead)).max(1);
    let words = face.wrap(&text[lead..], room).next().map_or(0, str::len);
    let end = lead + words;
    let first = text.graphemes(true).next().map_or(1, str::len);
    (end + blank(&text[end..])).max(first)
}

/// Types `text` over what is selected, as far as `limit` lets it: the web's
/// `maxlength`, which counts UTF-16 units. Whether anything went in.
pub(crate) fn type_in(d: &mut Draft, text: &str, limit: usize) -> bool {
    let count = |t: &str| t.encode_utf16().count();
    let mut room = limit.saturating_sub(count(&d.body) - count(&d.body[d.selection()]));
    let fits = |c: &char| {
        let fits = c.len_utf16() <= room;
        room = room.saturating_sub(c.len_utf16());
        fits
    };
    let text: String = text.chars().take_while(fits).collect();
    if !text.is_empty() {
        d.insert(&text);
    }
    !text.is_empty()
}

/// What a masked field shows for a letter.
const DOT: &str = "•";
/// Where two places in a masked field's dots are in its own words.
pub(crate) fn unmasked(d: &Draft, (from, to): (usize, usize)) -> (usize, usize) {
    let own = |at: usize| {
        let mut letters = d.body.char_indices();
        letters.nth(at / DOT.len()).map_or(d.body.len(), |(i, _)| i)
    };
    (own(from), own(to))
}

/// What a tile holds.
#[derive(Clone)]
pub(crate) enum Mark {
    None,
    Icon(&'static str, u32),
    /// Its words, and how far under its pixel the tile begins, in 64ths.
    Letters(String, Face, i32),
}

/// What happens to the pieces of a [`Piece::Group`].
#[derive(Clone)]
pub(crate) enum Stir {
    /// `viewIn` and `stepIn`: they fade in 6 px low and rise. Another name
    /// comes in again. Only the second has a rule for less motion.
    Rise(String, Calm),
    /// They are drawn this opaque, out of 100, and take no notice of the
    /// pointer: what they show cannot be used.
    Faded(u32),
}

/// The line of a column a text stands on: its top, in whole pixels of the
/// window and hundredths of one, and its height in hundredths.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Row {
    pub y: i32,
    below: i32,
    line: u32,
}
impl Row {
    pub fn at(y: f32, line: u32) -> Self {
        let whole = y.floor();
        Self {
            y: whole as i32,
            below: ((y - whole) * 100.).round() as i32,
            line,
        }
    }
    /// A line in the middle of `r`'s height, as flex does it.
    pub fn amid(r: Rect, line: u32) -> Self {
        Self {
            y: r.y,
            below: (100 * r.height as i32 - line as i32) / 2,
            line,
        }
    }
    pub fn on(self, face: Face) -> LineBox {
        LineBox::below(face.size(), self.line, self.y, self.below)
    }
    /// Whether `next` is the line right under it.
    fn runs_on(self, next: Row) -> bool {
        let at = |row: Row| row.y * 100 + row.below;
        (at(self) + self.line as i32 - at(next)).abs() <= 2
    }
}

/// One thing on a card, in the window's pixels.
#[derive(Clone)]
pub(crate) enum Piece<H> {
    /// One line of text, from its left end.
    Text(i32, Row, String, Face, Color),
    /// One line of the code face, cut to end inside the width.
    Code(Rect, String, Color),
    /// A box: its corners, its fill and the pixel round it.
    Plate(Rect, u32, Color, Option<Color>),
    /// A line between two parts, see [`Surface::border_start`].
    Rule(Rect, Color),
    /// `1px dashed`.
    Dashed(Rect, u32, Color),
    /// The 3 px round a box of these corners while it has the keyboard.
    Halo(Rect, u32, Color),
    Icon(Rect, &'static str, Color),
    Button(Rect, H, Deed),
    Cross(Rect, H, bool),
    /// The box of a text field, and whether it was refused.
    Well(Rect, H, Well, bool),
    /// What is typed, in the box's room for text.
    Entry(Rect, Entry<H>),
    /// A tile that turns from its rest to its hovered fill and ink. Without
    /// a target it only follows the pointer.
    Tile {
        at: Rect,
        hit: Option<H>,
        radius: u32,
        fill: (Color, Color),
        ink: (Color, Color),
        mark: Mark,
        off: bool,
    },
    Switch(Rect, H, bool),
    /// Someone's face with the state they are in.
    Person(Rect, String, String),
    /// A server's picture, or its letters on a tile.
    Server(Rect, String, Option<String>, Tile),
    Sticker(Rect, &'static str),
    /// The part in sight of what scrolls.
    Scroll(Rect, Vec<Piece<H>>),
    /// The scrollbar of a box, by how far it is scrolled of how much.
    Thumb(Rect, Scroller, i32, i32),
    Group(Rect, Stir, Vec<Piece<H>>),
    /// How many of a flow's three bars are lit.
    Steps(i32, i32, usize),
    /// The box of one of the choices, and whether it is the chosen one.
    Choice(Rect, H, bool),
    /// A choice's dot.
    Dot(Rect, bool),
    /// A channel in a picture of the rail, lit while it is being named.
    Slot(Rect, Glyph, String, bool),
    /// The box of a checkbox or, `round`, of a radio button. The whole `row`
    /// with its words works it.
    Tick {
        at: Rect,
        row: Rect,
        hit: H,
        round: bool,
        on: bool,
        off: bool,
    },
    /// A closed list of choices: the one it stands at, and whether its list
    /// is open.
    Select(Rect, H, String, bool),
    /// How much of the whole is done. A whole of 0 is not known yet.
    Bar(Rect, u64, u64),
}

/// How a server without a picture is drawn: the tile's corners and colours
/// and the face of its letters.
#[derive(Clone, Copy)]
pub(crate) struct Tile {
    pub radius: u32,
    pub fill: Color,
    pub ink: Color,
    pub face: Face,
}
/// `.dlg-mark`.
pub(crate) const MARK: Tile = Tile {
    radius: 12,
    fill: SOFT,
    ink: LILAC,
    face: Face::new(12, 700).tracking(20),
};
/// A channel's kind, as the rail marks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Glyph {
    Hash,
    Speaker,
}

impl<H> Piece<H> {
    /// The stop it draws.
    fn hit(&self) -> Option<&H> {
        match self {
            Self::Button(_, hit, _)
            | Self::Cross(_, hit, _)
            | Self::Well(_, hit, ..)
            | Self::Switch(_, hit, _)
            | Self::Choice(_, hit, _)
            | Self::Select(_, hit, ..)
            | Self::Tick { hit, .. } => Some(hit),
            Self::Entry(_, entry) => Some(&entry.hit),
            Self::Tile { hit, .. } => hit.as_ref(),
            _ => None,
        }
    }
    /// Moves it down the window.
    pub fn shift(&mut self, by: i32) {
        match self {
            Self::Text(_, row, ..) => row.y += by,
            Self::Steps(_, y, ..) => *y += by,
            Self::Code(r, ..)
            | Self::Plate(r, ..)
            | Self::Rule(r, _)
            | Self::Dashed(r, ..)
            | Self::Halo(r, ..)
            | Self::Icon(r, ..)
            | Self::Button(r, ..)
            | Self::Cross(r, ..)
            | Self::Well(r, ..)
            | Self::Entry(r, _)
            | Self::Tile { at: r, .. }
            | Self::Switch(r, ..)
            | Self::Person(r, ..)
            | Self::Server(r, ..)
            | Self::Sticker(r, _)
            | Self::Thumb(r, ..)
            | Self::Choice(r, ..)
            | Self::Slot(r, ..)
            | Self::Select(r, ..)
            | Self::Bar(r, ..)
            | Self::Dot(r, _) => r.y += by,
            Self::Tick { at, row, .. } => {
                at.y += by;
                row.y += by;
            }
            Self::Scroll(r, inner) | Self::Group(r, _, inner) => {
                r.y += by;
                inner.iter_mut().for_each(|p| p.shift(by));
            }
        }
    }
}

/// What a screen reader is told of a stop.
#[derive(Clone)]
pub(crate) struct Said {
    pub role: Role,
    pub name: String,
    /// Whether it is chosen or on.
    pub on: Option<bool>,
    /// What it stands at, or the sentence that goes with it.
    pub note: String,
    /// Why what is typed in it was not taken, or nothing.
    pub refused: String,
    /// The web's named group of controls it is one of, or nothing.
    pub within: &'static str,
}
impl Said {
    pub fn new(role: Role, name: impl Into<String>) -> Self {
        Self {
            role,
            name: name.into(),
            on: None,
            note: String::new(),
            refused: String::new(),
            within: "",
        }
    }
    pub fn button(name: impl Into<String>) -> Self {
        Self::new(Role::Button, name)
    }
    pub fn on(self, on: bool) -> Self {
        Self {
            on: Some(on),
            ..self
        }
    }
    pub fn note(self, note: impl Into<String>) -> Self {
        Self {
            note: note.into(),
            ..self
        }
    }
    pub fn refused(self, why: impl Into<String>) -> Self {
        Self {
            refused: why.into(),
            ..self
        }
    }
}

/// A control that can be reached.
#[derive(Clone)]
pub(crate) struct Stop<H> {
    pub at: Rect,
    pub hit: H,
    pub off: bool,
    /// It scrolls with the card's view.
    pub scrolls: bool,
    /// The list inside the view that it scrolls with first.
    pub list: Option<Rect>,
    /// One of the choices of this name on the web: the arrows walk them, and
    /// Tab stops only at the chosen one.
    pub group: &'static str,
    pub said: Said,
}
impl<H> Stop<H> {
    /// A browser's own box or its label, which keep the arrow where no style
    /// gives them the hand.
    pub fn ticks(&self) -> bool {
        matches!(self.said.role, Role::CheckBox | Role::RadioButton)
    }
    /// It takes typing, and says so with the caret's pointer.
    pub fn typed(&self) -> bool {
        matches!(
            self.said.role,
            Role::TextInput | Role::MultilineTextInput | Role::SearchInput | Role::PasswordInput
        )
    }
}

/// A placed dialog. Its stops are in the order Tab walks them.
#[derive(Clone)]
pub(crate) struct Card<H> {
    pub at: Rect,
    pub full: bool,
    pub radius: u32,
    /// Its flat colour, a palette role.
    pub ground: Color,
    pub line: Color,
    pub pieces: Vec<Piece<H>>,
    pub stops: Vec<Stop<H>>,
    /// The scrolled part and how far it goes, and where a wheel moves it.
    pub view: Rect,
    pub wheel: Rect,
    pub max: i32,
    pub title: String,
    pub detail: String,
    /// Where it pictures what is being made, which a reader is not told.
    pub picture: Rect,
}
impl<H: Clone + PartialEq> Card<H> {
    /// What it writes beside its controls, for a reader: a paragraph each, in
    /// the order they are laid out, with how many stops come before it. The
    /// title, the sentence under it and what a stop says itself are left out.
    fn beside(&self) -> Vec<(usize, Word)> {
        let mut found = Beside {
            card: self,
            list: self.stops.iter().find_map(|stop| stop.list),
            after: 0,
            line: None,
            all: vec![],
        };
        found.read(&self.pieces, None);
        let mut all = found.all;
        all.retain(|(_, word)| {
            let said = |stop: &Stop<H>| {
                let said = &stop.said;
                let all = [&*said.name, &*said.note, &*said.refused, stop.group];
                all.contains(&&*word.words)
            };
            word.words != self.title
                && word.words != self.detail
                && word.words.contains(char::is_alphanumeric)
                && !self.stops.iter().any(said)
        });
        all
    }
    pub fn stop(&self, x: i32, y: i32) -> Option<&Stop<H>> {
        let last = self.stops.iter().rev();
        let mut under = last.filter(|t| {
            t.at.contains(x, y)
                && (!t.scrolls || self.view.contains(x, y))
                && t.list.is_none_or(|list| list.contains(x, y))
        });
        under.next()
    }
    pub fn find(&self, hit: &H) -> Option<&Stop<H>> {
        self.stops.iter().find(|t| t.hit == *hit)
    }
    /// The next stop Tab reaches from `from`.
    pub fn next(&self, from: Option<&H>, reverse: bool) -> Option<&Stop<H>> {
        // A group is reached at its chosen one, or else at its first.
        let of = |name| self.stops.iter().filter(move |t| t.group == name && !t.off);
        let picked = |t: &&Stop<H>| {
            let on = |t: &&Stop<H>| t.said.on == Some(true);
            t.group.is_empty()
                || of(t.group)
                    .find(on)
                    .or_else(|| of(t.group).next())
                    .is_some_and(|first| first.hit == t.hit)
        };
        let at = from.and_then(|h| self.stops.iter().position(|t| t.hit == *h));
        let open = |i: usize| self.stops.get(i).is_some_and(|t| !t.off && picked(&t));
        self.stops.get(tabbed(self.stops.len(), at, reverse, open)?)
    }
    /// The choice an arrow, Home or End picks from `from`, round the ends.
    pub fn turn(&self, from: &H, key: Key) -> Option<&Stop<H>> {
        let name = self.find(from)?.group;
        if name.is_empty() {
            return None;
        }
        let open = |t: &&Stop<H>| t.group == name && !t.off;
        let all: Vec<_> = self.stops.iter().filter(open).collect();
        let at = all.iter().position(|t| t.hit == *from)?;
        all.get(turned(at, all.len(), key)?).copied()
    }
    /// The scroll that shows `stop`, from `scroll` now.
    pub fn reveal(&self, stop: &Stop<H>, scroll: i32) -> i32 {
        if !stop.scrolls {
            return scroll;
        }
        // The ring round it is 4 px out.
        let (top, bottom) = (self.view.y + 4, foot(self.view) - 4);
        let low = foot(stop.at) - bottom;
        let up = top - stop.at.y;
        // What is taller than the view keeps its top in it.
        let by = if up > 0 { -up } else { low.clamp(0, -up) };
        (scroll + by).clamp(0, self.max)
    }
    /// The scrollbar beside `what`, while that scrolls.
    pub fn bar(&self, what: Scroller) -> Option<Bar> {
        fn look<H>(all: &[Piece<H>], what: Scroller) -> Option<Bar> {
            all.iter().find_map(|p| match p {
                Piece::Thumb(r, of, at, max) if *of == what => bar(*r, *at, *max),
                Piece::Entry(r, entry) if what == Scroller::Field => entry.bar(*r),
                Piece::Scroll(_, inner) | Piece::Group(_, _, inner) => look(inner, what),
                _ => None,
            })
        }
        look(&self.pieces, what)
    }
    /// What is typed in the field `hit`, and where.
    pub fn entry(&self, hit: &H) -> Option<(Rect, &Entry<H>)> {
        fn look<'a, H: PartialEq>(all: &'a [Piece<H>], hit: &H) -> Option<(Rect, &'a Entry<H>)> {
            all.iter().find_map(|p| match p {
                Piece::Entry(r, e) if e.hit == *hit => Some((*r, e)),
                Piece::Scroll(_, inner) | Piece::Group(_, _, inner) => look(inner, hit),
                _ => None,
            })
        }
        look(&self.pieces, hit)
    }
    /// What the card says and how far down, for the tests to read.
    #[cfg(test)]
    pub fn words(&self) -> Vec<(i32, String)> {
        fn read<H>(all: &[Piece<H>], out: &mut Vec<(i32, String)>) {
            for p in all {
                match p {
                    Piece::Text(_, row, t, ..) => out.push((row.y, t.clone())),
                    Piece::Slot(r, _, t, _) => out.push((r.y, t.clone())),
                    Piece::Code(r, t, _) => out.push((r.y, t.clone())),
                    Piece::Button(r, _, d) => out.push((r.y, d.label.clone())),
                    Piece::Entry(r, e) if e.body.is_empty() => out.push((r.y, e.hint.clone())),
                    Piece::Entry(r, e) => out.push((r.y, e.body.clone())),
                    Piece::Select(r, _, t, _) => out.push((r.y, t.clone())),
                    Piece::Tile {
                        at,
                        mark: Mark::Letters(t, ..),
                        ..
                    } => out.push((at.y, t.clone())),
                    Piece::Scroll(_, inner) | Piece::Group(_, _, inner) => read(inner, out),
                    _ => {}
                }
            }
        }
        let mut out = vec![];
        read(&self.pieces, &mut out);
        out
    }
    /// Whether some line of it is just `text`.
    #[cfg(test)]
    pub fn says(&self, text: &str) -> bool {
        self.words().iter().any(|(_, t)| t == text)
    }
}

pub(crate) fn foot(r: Rect) -> i32 {
    r.y + r.height as i32
}
pub(crate) fn end(r: Rect) -> i32 {
    r.x + r.width as i32
}

/// Places pieces down a column. `y` keeps the parts of a pixel the web's
/// line heights leave; every piece lands on the pixel Chrome puts it on.
pub(crate) struct Pen<H> {
    pub x: i32,
    pub w: u32,
    pub y: f32,
    pub pieces: Vec<Piece<H>>,
    pub stops: Vec<Stop<H>>,
}
impl<H: Clone + PartialEq> Pen<H> {
    pub fn new(x: i32, y: i32, w: u32) -> Self {
        Self {
            x,
            w,
            y: y as f32,
            pieces: vec![],
            stops: vec![],
        }
    }
    pub fn top(&self) -> i32 {
        self.y.round() as i32
    }
    pub fn skip(&mut self, by: u32) {
        self.y += by as f32;
    }
    pub fn stop(&mut self, at: Rect, hit: H, off: bool, said: Said) {
        self.stops.push(Stop {
            at,
            hit,
            off,
            scrolls: false,
            list: None,
            group: "",
            said,
        });
    }
    /// One of the choices called `group`.
    pub fn choice(&mut self, at: Rect, hit: H, group: &'static str, off: bool, said: Said) {
        self.stop(at, hit, off, said);
        if let Some(stop) = self.stops.last_mut() {
            stop.group = group;
        }
    }
    /// A paragraph over the column, wrapped, with a line height in
    /// hundredths of a pixel.
    pub fn para(&mut self, text: &str, face: Face, line: u32, ink: Color) {
        self.lines(text, face, line, ink, self.w, false)
    }
    /// [`Self::para`] with every line centred, no wider than `most`.
    pub fn middle(&mut self, text: &str, face: Face, line: u32, ink: Color, most: u32) {
        self.lines(text, face, line, ink, most.min(self.w), true)
    }
    fn lines(&mut self, text: &str, face: Face, line: u32, ink: Color, w: u32, middle: bool) {
        for part in face.wrap(text, w.max(1)) {
            let x = if middle {
                self.x + (self.w as i32 - face.width(part) as i32) / 2
            } else {
                self.x
            };
            self.text(x, Row::at(self.y, line), part, face, ink);
            self.y += laid(line);
        }
    }
    /// One line at `x` inside `r`, centred in its height as flex does it and
    /// cut to end by `end`.
    pub fn label(&mut self, x: i32, r: Rect, end: i32, text: &str, face: Face, ink: Color) {
        let room = (end - x).max(0) as u32;
        let text = crate::shell::ellipsize_face(text, face, room);
        let row = Row::amid(r, 160 * face.size());
        self.text(x, row, text, face, ink);
    }
    /// [`Self::label`] in a row `high` px tall that begins where the pen is,
    /// which may be between two pixels.
    pub fn label_here(&mut self, x: i32, high: u32, end: i32, text: &str, face: Face, ink: Color) {
        let room = (end - x).max(0) as u32;
        let text = crate::shell::ellipsize_face(text, face, room);
        let line = 160 * face.size();
        let over = high as f32 / 2. - line as f32 / 200.;
        self.text(x, Row::at(self.y + over, line), text, face, ink);
    }
    pub fn text(&mut self, x: i32, row: Row, text: impl Into<String>, face: Face, ink: Color) {
        self.pieces
            .push(Piece::Text(x, row, text.into(), face, ink));
    }
    pub fn button(&mut self, at: Rect, hit: H, deed: Deed) {
        let said = Said::button(deed.label.clone());
        self.button_as(at, hit, deed, said);
    }
    /// A button whose words alone would not say what it does.
    pub fn button_as(&mut self, at: Rect, hit: H, deed: Deed, said: Said) {
        self.stop(at, hit.clone(), deed.off, said);
        self.pieces.push(Piece::Button(at, hit, deed));
    }
    /// Places in `view` what may be longer than it, from `top` and moved up
    /// by `at`, with its scrollbar. Returns how far it scrolls.
    pub fn scroll(&mut self, view: Rect, top: f32, at: i32, place: impl Fn(&mut Pen<H>)) -> i32 {
        self.scroll_as(Scroller::Pane, view, top, at, place)
    }
    /// The same for a list inside what the card scrolls.
    pub fn scroll_as(
        &mut self,
        what: Scroller,
        view: Rect,
        top: f32,
        at: i32,
        place: impl Fn(&mut Pen<H>),
    ) -> i32 {
        let lay = |bar: u32, y: f32| {
            let mut inner = Pen::new(self.x, 0, self.w.saturating_sub(bar));
            inner.y = y;
            place(&mut inner);
            inner
        };
        let deep = |p: &Pen<H>| (p.top() - foot(view)).max(0);
        let mut inner = lay(0, top);
        let mut max = deep(&inner);
        if max > 0 {
            inner = lay(8, top);
            max = deep(&inner);
        }
        let at = at.clamp(0, max);
        inner.shift(-at);
        self.pieces.push(Piece::Scroll(view, inner.pieces));
        self.pieces.push(Piece::Thumb(view, what, at, max));
        self.stops.extend(inner.stops);
        max
    }
    /// Moves what it placed down the window.
    pub fn shift(&mut self, by: i32) {
        self.y += by as f32;
        self.pieces.iter_mut().for_each(|p| p.shift(by));
        for stop in &mut self.stops {
            stop.at.y += by;
            if let Some(list) = &mut stop.list {
                list.y += by;
            }
        }
    }
    /// Takes in what another pen placed.
    pub fn add(&mut self, other: Pen<H>) {
        self.pieces.extend(other.pieces);
        self.stops.extend(other.stops);
    }
}

/// A dialog's place in the window, before its height is known.
pub(crate) struct Fit {
    /// Under 768 px it fills the window, with no edge of its own.
    pub full: bool,
    pub screen: Screen,
    pub window: Rect,
    pub wide: u32,
    /// What it leaves of the window's width and height.
    pub spare: u32,
}
/// A short dialog: its head, its answers and how it is used now. What it
/// holds between them is placed apart.
pub(crate) struct Short<'a, H> {
    pub title: &'a str,
    pub detail: &'a str,
    /// The cross, and whether nothing closes the dialog now.
    pub close: (H, bool),
    /// `.dlg-foot`: answers of the same width.
    pub foot: Vec<(H, Deed)>,
    pub scroll: i32,
}
impl Fit {
    /// `.act-modal .am-card`, `most` wide.
    pub fn of(chat: &ChatScene, most: u32) -> Self {
        Self::within(chat, most, 64)
    }
    pub fn within(chat: &ChatScene, most: u32, spare: u32) -> Self {
        Self::on(chat.screen(), most, spare)
    }
    pub fn on(screen: Screen, most: u32, spare: u32) -> Self {
        let window = Rect::new(0, 0, screen.w, screen.h);
        let full = screen.phone();
        let wide = if full {
            window.width
        } else {
            most.min(window.width - spare)
        };
        Self {
            full,
            screen,
            window,
            wide,
            spare,
        }
    }
    /// The tallest it may be.
    pub fn most(&self) -> u32 {
        if self.full {
            self.window.height
        } else {
            self.window.height.saturating_sub(self.spare)
        }
    }
    /// The card, `tall` high, in the middle of the window.
    pub fn card(&self, tall: u32) -> Rect {
        let tall = if self.full {
            self.window.height
        } else {
            tall.min(self.most())
        };
        let over = |a: u32, b: u32| (a.saturating_sub(b) as i32 + 1) / 2;
        Rect::new(
            over(self.window.width, self.wide),
            self.window.y + over(self.window.height, tall),
            self.wide,
            tall,
        )
    }
    /// [`Self::card`] for what comes out between two pixels: its box on whole
    /// ones, and how far its top is from the one that takes.
    pub fn between(&self, tall: f32) -> (Rect, f32) {
        if self.full || tall >= self.most() as f32 {
            return (self.card(self.most()), 0.);
        }
        let over = (self.window.height as f32 - tall) / 2.;
        let (top, end) = (over.round(), (over + tall).round());
        let at = Rect {
            y: self.window.y + top as i32,
            height: (end - top) as u32,
            ..self.card(0)
        };
        (at, over - top)
    }
    /// The width of the card's own edge.
    pub fn edge(&self) -> i32 {
        i32::from(!self.full)
    }
    pub fn finish<H>(&self, at: Rect, pen: Pen<H>, title: &str, detail: &str) -> Card<H> {
        Card {
            at,
            full: self.full,
            radius: 16,
            ground: ROOM,
            line: LINE,
            pieces: pen.pieces,
            stops: pen.stops,
            view: Rect::default(),
            wheel: Rect::default(),
            max: 0,
            title: title.into(),
            detail: detail.into(),
            picture: Rect::default(),
        }
    }
    /// The head of a short dialog on the card `at`: the cross in its corner,
    /// the title and the sentence under it, centred over a list to pick from.
    /// The pen it returns stands under them.
    pub fn head<H: Clone + PartialEq>(
        &self,
        at: Rect,
        title: &str,
        detail: &str,
        centred: bool,
        close: (H, bool),
    ) -> Pen<H> {
        self.head_from((at, 0.), title, detail, centred, close)
    }
    /// [`Self::head`] on a card from [`Self::between`].
    fn head_from<H: Clone + PartialEq>(
        &self,
        (at, rest): (Rect, f32),
        title: &str,
        detail: &str,
        centred: bool,
        (close, locked): (H, bool),
    ) -> Pen<H> {
        let edge = self.edge();
        let wide = self.window.width > self.window.height;
        let (size, inset, top, left, right) = match (self.full, centred) {
            (true, true) => (44, 8, if wide { 12 } else { 18 }, 56, 56),
            (true, false) => (44, 8, if wide { 12 } else { 18 }, 16, 64),
            (false, true) => (36, 14, 24, 64, 64),
            (false, false) => (36, 14, 24, 24, 64),
        };
        let inner = at.width - 2 * edge as u32;
        let mut p = Pen::new(at.x + edge + left, at.y + edge + top, inner);
        p.w = inner.saturating_sub((left + right) as u32);
        p.y += rest;
        let cross = Rect::new(
            at.x + at.width as i32 - edge - inset - size,
            at.y + edge + inset,
            size as u32,
            size as u32,
        );
        p.stop(
            cross,
            close.clone(),
            locked,
            Said::button(web!("common.close")),
        );
        p.pieces.push(Piece::Cross(cross, close, locked));
        let head = if centred && !self.full { 24 } else { 20 };
        let small = if self.full { 13 } else { 14 };
        let (face, words) = (Face::new(head, 700), Face::regular(small));
        if centred {
            p.middle(title, face, head * 125, INK, p.w);
            p.skip(6);
            // `42ch`.
            p.middle(detail, words, small * 145, BODY, words.width("0") * 42);
        } else {
            p.para(title, face, head * 125, INK);
            p.skip(6);
            p.para(detail, words, small * 145, BODY);
        }
        p
    }
    /// Lays out a short dialog as tall as what `body` places in it. Where
    /// the window has no room for that, the body scrolls between the head
    /// and the answers.
    pub fn short<H: Clone + PartialEq>(&self, d: Short<H>, body: impl Fn(&mut Pen<H>)) -> Card<H> {
        let (side, gap, tall) = if self.full {
            (16, 16, 44)
        } else {
            (24, 20, self.screen.button(42) as i32)
        };
        let edge = self.edge();
        let room = self.wide.saturating_sub(2 * (edge + side) as u32);
        // The body's own foot: a dialog without answers ends on its body,
        // and one with them lends it 8 px, so that no ring is cut.
        let (own, answers) = if d.foot.is_empty() {
            (side, 0)
        } else {
            (8, 2 * side - 8 + tall)
        };
        let place = |p: &mut Pen<H>| {
            body(p);
            p.skip(own as u32)
        };
        let head = |on| self.head_from(on, d.title, d.detail, false, d.close.clone());
        let mut probe = Pen::new(0, 0, room);
        probe.y = head((Rect::new(0, 0, self.wide, 0), 0.)).y + gap as f32;
        place(&mut probe);
        let wants = probe.y + (answers + edge) as f32;
        let (at, rest) = self.between(wants);
        // Where the card ends, which may be between two pixels as well.
        let end = if self.full || wants >= self.most() as f32 {
            foot(at) as f32
        } else {
            at.y as f32 + rest + wants
        };
        let mut p = head((at, rest));
        let bottom = foot(at) - edge - answers;
        let view = Rect::new(
            at.x + edge,
            p.top(),
            at.width - 2 * edge as u32,
            (bottom - p.top()).max(0) as u32,
        );
        (p.x, p.w) = (at.x + edge + side, room);
        let first = p.stops.len();
        let max = p.scroll(view, p.y + gap as f32, d.scroll, place);
        for stop in &mut p.stops[first..] {
            stop.scrolls = true;
        }
        let looks: Vec<_> = d.foot.iter().map(|(_, deed)| deed.look).collect();
        for ((hit, deed), (x, wide)) in d.foot.into_iter().zip(shares(room, 12, &looks)) {
            let y = end - (edge + side + tall) as f32;
            let r = Rect::new(p.x + x, y.round() as i32, wide, tall as u32);
            p.button(r, hit, deed.from(y));
        }
        let mut card = self.finish(at, p, d.title, d.detail);
        (card.view, card.wheel, card.max) = (view, view, max);
        card
    }
}

/// Goes through a card's pieces for [`Card::beside`].
struct Beside<'a, H> {
    card: &'a Card<H>,
    /// The list inside the card's view.
    list: Option<Rect>,
    /// How many of the stops were met.
    after: usize,
    /// The line read last, while the next may go on from it.
    line: Option<(Row, Face, Color)>,
    all: Vec<(usize, Word)>,
}
impl<H: Clone + PartialEq> Beside<'_, H> {
    /// `within` is the part that scrolls these pieces.
    fn read(&mut self, pieces: &[Piece<H>], within: Option<Rect>) {
        for piece in pieces {
            match piece {
                Piece::Scroll(r, inner) => self.read(inner, Some(*r)),
                Piece::Group(_, _, inner) => self.read(inner, within),
                Piece::Text(x, row, words, face, ink) => {
                    self.text((*x, *row), words, (*face, *ink), within)
                }
                _ => {
                    if let Some(hit) = piece.hit() {
                        self.meet(|stop| stop.hit == *hit);
                    }
                }
            }
        }
    }
    /// Goes past this stop. The pieces of the next one mostly come next.
    fn meet(&mut self, this: impl Fn(&Stop<H>) -> bool) -> bool {
        let stops = &self.card.stops;
        let from = self.after.saturating_sub(1);
        let next = stops[from..].iter().position(&this).map(|k| from + k);
        let k = next.or_else(|| stops[..from].iter().position(&this));
        if let Some(k) = k {
            self.after = self.after.max(k + 1);
        }
        k.is_some()
    }
    fn text(
        &mut self,
        (x, row): (i32, Row),
        words: &str,
        (face, ink): (Face, Color),
        within: Option<Rect>,
    ) {
        let high = row.line / 100;
        let y = row.y + row.below / 100;
        let (px, py) = (x + 1, y + high as i32 / 2);
        // What scrolled out of view may lie under what does not scroll.
        let list = within.filter(|r| self.list == Some(*r));
        let line = self.line.take();
        let own = self.meet(|stop| {
            let with = stop.list == list && (list.is_some() || stop.scrolls == within.is_some());
            with && stop.at.contains(px, py)
        });
        if own || self.card.picture.contains(px, py) {
            return;
        }
        let words = words.trim_matches([' ', '·']);
        let r = Rect::new(x, y, face.width(words), high);
        self.line = Some((row, face, ink));
        if let Some((above, was, tone)) = line
            && (was, tone) == (face, ink)
            && above.runs_on(row)
            && let Some((_, word)) = self.all.last_mut()
        {
            let (left, right) = (word.r.x.min(r.x), end(word.r).max(end(r)));
            let tall = (foot(r) - word.r.y).max(0) as u32;
            word.r = Rect::new(left, word.r.y, (right - left) as u32, tall);
            word.words.push(' ');
            word.words.push_str(words);
            return;
        }
        let words = words.to_owned();
        let title = false;
        self.all.push((self.after, Word { r, words, title }));
    }
}

/// The pointer and the keyboard over an open card.
pub(crate) struct Now<'a, H> {
    pub pointer: Option<(i32, i32)>,
    pub pressed: Option<&'a H>,
    pub focus: Option<&'a H>,
}
impl<H> Now<'_, H> {
    fn over(&self, r: Rect, clip: Rect) -> bool {
        self.pointer
            .is_some_and(|(x, y)| r.contains(x, y) && clip.contains(x, y))
    }
}

/// `viewIn`.
const RISE: Keyframes<f32> = Keyframes::new(140, STANDARD, 1., &[(0., 0.), (1., 1.)]);

impl ChatScene {
    /// Drags a card's scrollbars. A press takes one only where it is seen:
    /// a list may go on under the card's foot.
    pub(crate) fn card_bar_event<H: Clone + PartialEq>(
        &mut self,
        e: &Event,
        card: &Card<H>,
    ) -> Dragged {
        let seen = !matches!(e, Event::Down)
            || self.pointer.is_some_and(|(x, y)| card.wheel.contains(x, y));
        let bar = |what| card.bar(what).filter(|_| seen);
        let dragged = self.sheet.grip.hear(e, self.pointer, bar);
        if dragged != Dragged::No
            && let Event::Move(x, y) = e
        {
            self.pointer = Some((*x, *y))
        }
        dragged
    }
    /// See [`crate::editor::heard_composing`].
    pub(crate) fn hear_composing(&mut self, e: &Event) -> bool {
        crate::editor::heard_composing(&mut self.preedit, e)
    }
    /// What is typed in a field, and the scrollbar of a textarea.
    pub(crate) fn paint_entry<H: Clone>(
        &self,
        s: &mut Surface,
        r: Rect,
        entry: &Entry<H>,
        on: bool,
    ) {
        let lit = on && self.caret_lit(s);
        if on && !self.preedit.is_empty() {
            entry.clone().composing(&self.preedit).paint(s, r, on, lit);
        } else {
            entry.paint(s, r, on, lit);
        }
        self.paint_settings_bar(s, entry.bar(r), Scroller::Field, &self.sheet.grip);
    }
    /// Paints a card alone: its scrim and its way in and out are
    /// [`crate::dialog::show`]'s.
    pub(crate) fn paint_on_card<H: Clone + PartialEq>(
        &self,
        s: &mut Surface,
        card: &Card<H>,
        now: &Now<H>,
    ) {
        if card.full {
            s.fill(card.at, card.ground);
        } else {
            let shade = self.appearance.tones.elev_modal;
            s.shadow(card.at, card.radius, 34, 90, shade);
            s.rounded(card.at, card.radius, card.ground);
        }
        s.with_clip(card.at, |s| {
            self.paint_card_pieces(s, &card.pieces, card.ground, now, card.at)
        });
        if !card.full {
            s.border(card.at, card.radius, 1, card.line);
        }
    }
    fn paint_card_pieces<H: Clone + PartialEq>(
        &self,
        s: &mut Surface,
        pieces: &[Piece<H>],
        ground: Color,
        now: &Now<H>,
        clip: Rect,
    ) {
        let kit = |place| self.kit(place, ground);
        let state = |r: Rect, hit: &H, off: bool| State {
            hot: now.over(r, clip),
            down: now.pressed == Some(hit),
            focus: self.keyed(now.focus == Some(hit)),
            off,
        };
        // `accent-soft` lets what is under it through, which the role's own
        // flat colour does only over the room.
        let accent = self.appearance.colors[7];
        let share = if self.appearance.light() { 31 } else { 36 };
        let soft = Color::rgba(accent.r, accent.g, accent.b, share);
        let thin = |c: Color| if c == SOFT { soft } else { c };
        for piece in pieces {
            match piece {
                Piece::Text(x, row, text, face, ink) => face.draw(s, *x, row.on(*face), text, *ink),
                Piece::Code(r, text, ink) => {
                    let text = cut_code(text, r.width);
                    let y = r.y + in_input(13, r.height);
                    stellarr_ui::text::mono::draw(s, r.x, y, &text, 13, *ink)
                }
                Piece::Plate(r, radius, fill, line) => {
                    s.rounded(*r, *radius, thin(*fill));
                    if let Some(line) = line {
                        s.border(*r, *radius, 1, *line)
                    }
                }
                Piece::Rule(r, ink) => s.border_start(*r, thin(*ink)),
                Piece::Dashed(r, radius, line) => dashed(s, *r, *radius, *line),
                Piece::Halo(r, radius, ink) => {
                    let out = Rect::new(r.x - 3, r.y - 3, r.width + 6, r.height + 6);
                    s.border(out, radius + 3, 3, *ink)
                }
                Piece::Icon(r, name, ink) => icon(s, name, r.x, r.y, r.width, *ink),
                Piece::Button(r, hit, deed) => {
                    kit(deed.place).button(s, *r, &deed.button(), state(*r, hit, deed.off))
                }
                Piece::Cross(r, hit, off) => kit(Place::Dialog).cross(s, *r, state(*r, hit, *off)),
                Piece::Well(r, hit, well, bad) => {
                    let mut at = state(*r, hit, false);
                    at.focus = now.focus == Some(hit);
                    kit(Place::Dialog).field(s, *r, *well, at, *bad)
                }
                Piece::Entry(r, entry) => {
                    self.paint_entry(s, *r, entry, now.focus == Some(&entry.hit));
                }
                Piece::Tile {
                    at,
                    hit,
                    radius,
                    fill,
                    ink,
                    mark,
                    off,
                } => {
                    let hot = now.over(*at, clip) && !off;
                    let id = (s.spot(*at), at.width);
                    let fill = thin(if hot { fill.1 } else { fill.0 });
                    let fill = s.ease("tile fill", id, fill, FAST);
                    s.rounded(*at, *radius, fill);
                    let ink = if hot { ink.1 } else { ink.0 };
                    let ink = s.ease("tile ink", id, ink, FAST);
                    match mark {
                        Mark::None => {}
                        Mark::Icon(name, size) => icon(
                            s,
                            name,
                            at.x + (at.width as i32 - *size as i32) / 2,
                            at.y + (at.height as i32 - *size as i32) / 2,
                            *size,
                            ink,
                        ),
                        Mark::Letters(text, face, rest) => {
                            let x = at.x + (at.width as i32 - face.width(text) as i32) / 2;
                            face.draw(s, x, face.line_from(at.y, *rest, at.height), text, ink)
                        }
                    }
                    if let Some(hit) = hit
                        && state(*at, hit, *off).focus
                    {
                        kit(Place::Dialog).ring(s, *at, *radius)
                    }
                }
                Piece::Switch(r, hit, on) => {
                    kit(Place::Dialog).switch(s, *r, *on, state(*r, hit, false))
                }
                Piece::Person(r, id, presence) => {
                    self.person_face(s, *r, id, Some(presence), ground);
                }
                Piece::Server(r, name, picture, tile) => {
                    let tile = Tile {
                        fill: thin(tile.fill),
                        ..*tile
                    };
                    self.card_server(s, *r, name, picture.as_deref(), &tile)
                }
                Piece::Sticker(r, name) => {
                    crate::login::sticker(s, name, *r, &self.appearance.tones)
                }
                Piece::Scroll(r, inner) => {
                    let seen = clip.intersection(*r).unwrap_or_default();
                    s.with_clip(*r, |s| self.paint_card_pieces(s, inner, ground, now, seen));
                }
                Piece::Thumb(r, what, at, max) => {
                    self.paint_settings_bar(s, bar(*r, *at, *max), *what, &self.sheet.grip)
                }
                Piece::Group(r, stir, inner) => {
                    let pose = match stir {
                        Stir::Faded(share) => Pose::faded(*share as f32 / 100.),
                        Stir::Rise(name, calm) => {
                            let rise = RISE.calm(*calm);
                            let there = s.play("card view", name.as_str(), &rise);
                            Pose::faded(there).moved(0., 6. * (1. - there))
                        }
                    };
                    let still = matches!(stir, Stir::Faded(_));
                    let clip = if still { Rect::default() } else { clip };
                    s.group(pose, *r, |s| match stir {
                        Stir::Faded(_) => self.paint_card_pieces(s, inner, ground, now, clip),
                        Stir::Rise(name, _) => s.place(name.as_str(), (r.x, r.y), |s| {
                            self.paint_card_pieces(s, inner, ground, now, clip)
                        }),
                    });
                }
                Piece::Steps(x, y, lit) => steps(s, *x, *y, *lit),
                Piece::Choice(r, hit, on) => {
                    let at = state(*r, hit, false);
                    let line = match (on, at.hot) {
                        (true, _) => BRAND,
                        (_, true) => self.appearance.tones.line_strong,
                        _ => self.appearance.tones.line_subtle,
                    };
                    let fill = if *on { soft } else { FIELD };
                    let tint = FAST.calm(Calm::None);
                    let fill = s.ease("choice fill", s.spot(*r), fill, tint);
                    let line = s.ease("choice line", s.spot(*r), line, tint);
                    s.rounded(*r, 10, fill);
                    s.border(*r, 10, 1, line);
                    if at.focus {
                        s.border(grown(*r, 4), 14, 2, BRAND);
                    }
                }
                Piece::Dot(r, on) => {
                    let strong = self.appearance.tones.line_strong;
                    let line = if *on { BRAND } else { strong };
                    // 1.5 px: a whole pixel and half of the next.
                    s.border(*r, r.height / 2, 1, line);
                    let real = |c: Color| {
                        let slot = c.role_slot();
                        slot.map_or(c, |i| self.appearance.colors[usize::from(i)])
                    };
                    let line = real(line);
                    let half = Color::rgba(line.r, line.g, line.b, line.a / 2);
                    s.border(grown(*r, -1), r.height / 2 - 1, 1, half);
                    if *on {
                        s.rounded(grown(*r, -5), r.height / 2 - 5, BRAND);
                    }
                }
                Piece::Tick {
                    at,
                    row,
                    hit,
                    round,
                    on,
                    off,
                } => {
                    let kit = kit(Place::Dialog);
                    let state = state(*row, hit, *off);
                    if *round {
                        kit.radio(s, *at, *on, state)
                    } else {
                        kit.check(s, *at, *on, state)
                    }
                }
                Piece::Select(r, hit, value, open) => {
                    let state = state(*r, hit, false);
                    let at = State {
                        focus: state.focus || *open,
                        ..state
                    };
                    // A phone's is 44 px high, with larger text.
                    let face = Face::new(if r.height == 44 { 16 } else { 14 }, 550);
                    kit(Place::Dialog).native(s, *r, (value, face, INK), 14, at)
                }
                Piece::Bar(r, _, 0) => {
                    // As in Chrome, a fifth of it goes there and back.
                    const PACE: Keyframes<f32> =
                        Keyframes::new(1250, Curve::Linear, 0., &[(0., 0.), (1., 1.)])
                            .forever()
                            .alternate()
                            .every(33);
                    let round = r.height / 2;
                    s.rounded(*r, round, OVER);
                    let wide = r.width / 5;
                    let along = s.play("bar", s.spot(*r), &PACE);
                    let x = r.x + (along * (r.width - wide) as f32).round() as i32;
                    s.rounded(Rect::new(x, r.y, wide, r.height), round, BRAND);
                }
                Piece::Bar(r, done, of) => {
                    let round = r.height / 2;
                    s.rounded(*r, round, OVER);
                    let share = *done as f64 / *of as f64;
                    let wide = (f64::from(r.width) * share.min(1.)).round() as u32;
                    let done = Rect::new(r.x, r.y, wide, r.height);
                    s.with_clip(done, |s| s.rounded(*r, round, BRAND));
                }
                Piece::Slot(r, glyph, label, on) => {
                    let (fill, ink, mark) = match on {
                        true => (soft, INK, LILAC),
                        false => (Color::default(), BODY, DIM),
                    };
                    let id = s.spot(*r);
                    let tint = BASE.calm(Calm::None);
                    let fill = s.ease("slot fill", id, fill, tint);
                    let ink = s.ease("slot ink", id, ink, tint);
                    let mark = s.ease("slot mark", id, mark, tint);
                    s.rounded(*r, 8, fill);
                    let high = r.height as i32;
                    match glyph {
                        Glyph::Hash => {
                            let face = Face::regular(15);
                            let x = r.x + 8 + (16 - face.width("#") as i32) / 2;
                            face.draw(s, x, face.line(r.y, r.height), "#", mark)
                        }
                        Glyph::Speaker => {
                            icon(s, "speaker", r.x + 9, r.y + (high - 14) / 2, 14, mark)
                        }
                    }
                    let face = Face::regular(13).and_a_half();
                    let room = r.width.saturating_sub(42);
                    let label = crate::shell::ellipsize_face(label, face, room);
                    let y = face.line(r.y, r.height);
                    face.draw(s, r.x + 34, y, &label, ink);
                }
            }
        }
    }
    /// A server's picture, or its letters on `tile`.
    fn card_server(
        &self,
        s: &mut Surface,
        r: Rect,
        name: &str,
        picture: Option<&str>,
        tile: &Tile,
    ) {
        if picture.is_some_and(|path| self.draw_server_icon(s, path, r)) {
            return;
        }
        s.rounded(r, tile.radius, tile.fill);
        let letters = initials(name);
        let x = r.x + (r.width as i32 - tile.face.width(&letters) as i32) / 2;
        let y = tile.face.line(r.y, r.height);
        tile.face.draw(s, x, y, &letters, tile.ink);
    }
    /// The card of a dialog around servers, for a screen reader.
    pub(crate) fn read_card<H: Clone + PartialEq>(
        &self,
        tree: &mut Snapshot,
        card: &Card<H>,
        focus: Option<&H>,
        refused: &str,
    ) {
        let at = (
            Target::ServerSheet,
            Target::SheetStop as fn(usize) -> Target,
        );
        self.read_card_as(tree, card, focus, at, refused)
    }
    /// A card's dialog, `whole`, its stops and what it writes between them,
    /// for a screen reader; `refused`, which it writes too, is told at once.
    /// Names and values someone typed are read only when they read as names.
    pub(crate) fn read_card_as<H: Clone + PartialEq>(
        &self,
        tree: &mut Snapshot,
        card: &Card<H>,
        focus: Option<&H>,
        (whole, at): (Target, fn(usize) -> Target),
        refused: &str,
    ) {
        let mut dialog = Node::new(Role::Dialog);
        dialog.set_modal();
        dialog.set_label(card.title.as_str());
        if !card.detail.is_empty() {
            dialog.set_description(card.detail.clone());
        }
        tree.plain(whole, card.at, dialog);
        tree.enter();
        let say = |tree: &mut Snapshot, word: Word| {
            let mut node = Node::new(Role::Label);
            node.set_value(word.words);
            tree.plain(Target::Read, word.r, node);
        };
        let beside = card.beside().into_iter();
        let mut beside = beside.filter(|(_, word)| word.words != refused).peekable();
        let mut groups = Groups::default();
        // Each of these is an alert on the web.
        let mut refusals = vec![(card.at, refused)];
        for (k, stop) in card.stops.iter().enumerate() {
            let group = match (stop.group, stop.said.within) {
                ("", "") => None,
                ("", name) => Some((Role::Group, name)),
                (name, _) => Some((Role::RadioGroup, name)),
            };
            groups.turn(tree, group);
            while let Some((_, word)) = beside.next_if(|(after, _)| *after <= k) {
                say(tree, word);
            }
            groups.hold(tree, stop.at);
            let role = stop.said.role;
            let focused = focus == Some(&stop.hit);
            let node = tree.control(at(k), stop.at, role, &stop.said.name, focused);
            if stop.off {
                node.set_disabled();
            }
            if let Some(on) = stop.said.on {
                node.set_toggled(Toggled::from(on));
            }
            if !stop.said.note.is_empty() {
                node.set_description(stop.said.note.as_str());
            }
            if !stop.said.refused.is_empty() {
                refuse(node, &stop.said.refused);
                refusals.push((stop.at, stop.said.refused.as_str()));
            }
            let typed = matches!(
                role,
                Role::TextInput | Role::MultilineTextInput | Role::SearchInput
            );
            if !typed && !matches!(role, Role::Button | Role::Tab) {
                node.add_action(Request::Click);
            }
            if let Some((_, entry)) = card.entry(&stop.hit).filter(|_| typed) {
                let whole = Draft {
                    body: entry.body.clone(),
                    caret: entry.caret,
                    anchor: (!entry.picked.is_empty()).then_some(entry.picked.start),
                    ..Draft::default()
                };
                let area = role == Role::MultilineTextInput;
                tree.typed(&whole, if area { Wrap::Paragraphs } else { Wrap::One });
            }
        }
        groups.turn(tree, None);
        for (_, word) in beside {
            say(tree, word);
        }
        for (i, (r, why)) in refusals.iter().enumerate() {
            if !why.is_empty() && refusals[..i].iter().all(|(_, told)| told != why) {
                tree.notice(*r, why, Live::Assertive);
            }
        }
    }
}

/// The first letters of a name's first two words, or the first two of the only
/// one.
pub(crate) fn initials(name: &str) -> String {
    let mut words = name.split_whitespace();
    let first = words.next().unwrap_or("").chars();
    let letters: String = match words.next() {
        None => first.take(2).collect(),
        Some(second) => first.take(1).chain(second.chars().take(1)).collect(),
    };
    letters.to_uppercase()
}
/// Code cut to `width` with an ellipsis.
fn cut_code(text: &str, width: u32) -> String {
    use stellarr_ui::text::mono;
    if mono::width(text, 13) <= width {
        return text.to_owned();
    }
    let mut kept = text.to_owned();
    while !kept.is_empty() && mono::width(&format!("{kept}…"), 13) > width {
        kept.pop();
    }
    format!("{kept}…")
}
/// The scrollbar of a box scrolled `at` of `max`, if it scrolls.
fn bar(view: Rect, at: i32, max: i32) -> Option<Bar> {
    let tall = view.height as i32 + max;
    (max > 0 && view.height > 0).then_some(Bar { view, tall, at })
}
/// A pixel's dashes round a box, 3 on and 2 off as Chrome lays them.
fn dashed(s: &mut Surface, r: Rect, radius: u32, line: Color) {
    let (k, w, h) = (radius as i32, r.width as i32, r.height as i32);
    let mut run = |to: i32, side: fn(&mut Surface, Rect, Color), at: &dyn Fn(i32, u32) -> Rect| {
        let mut x = k;
        while x < to {
            side(s, at(x, (to - x).min(3) as u32), line);
            x += 5;
        }
    };
    let (start, end) = (Surface::border_start, Surface::border_end);
    run(w - k, start, &|x, n| Rect::new(r.x + x, r.y, n, 1));
    run(w - k, end, &|x, n| Rect::new(r.x + x, r.y + h - 1, n, 1));
    run(h - k, start, &|y, n| Rect::new(r.x, r.y + y, 1, n));
    run(h - k, end, &|y, n| Rect::new(r.x + w - 1, r.y + y, 1, n));
    // Three dashes of each corner's arc, measured at a radius of 10.
    for (x, y, wide) in [(0, 7, 3), (0, 2, 4), (5, 0, 3)] {
        let part = |n: i32| (n * k + 5) / 10;
        let (x, y, wide) = (part(x), part(y), part(wide));
        for (right, low) in [(false, false), (true, false), (false, true), (true, true)] {
            let x = if right { w - x - wide } else { x };
            let y = if low { h - y - wide } else { y };
            let part = Rect::new(r.x + x, r.y + y, wide as u32, wide as u32);
            s.with_clip(part, |s| s.border(r, radius, 1, line));
        }
    }
}
/// The mark's three bars, 3 px apart in a row 16 high: 9, 16 and 12 px tall,
/// the first `lit` of them in the accent.
fn steps(s: &mut Surface, x: i32, y: i32, lit: usize) {
    for (i, tall) in [9, 16, 12].into_iter().enumerate() {
        let ink = if i < lit { BRAND } else { LINE };
        let ink = s.ease("step", i, ink, SLOW.calm(Calm::None));
        let bar = Rect::new(x + i as i32 * 8, y + (16 - tall as i32) / 2, 5, tall);
        s.rounded(bar, 2, ink);
    }
}
/// `r` with `by` more on every side.
fn grown(r: Rect, by: i32) -> Rect {
    let size = |n: u32| (n as i32 + 2 * by).max(0) as u32;
    Rect::new(r.x - by, r.y - by, size(r.width), size(r.height))
}

#[cfg(test)]
mod tests;
