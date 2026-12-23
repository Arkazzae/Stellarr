//! A fenced block of code, as the web's `CodeAttachment` shows it: the
//! language, how many lines there are and the button that copies them over
//! the code itself, whose lines are numbered. More than sixteen lines start
//! folded. Long lines are not wrapped, the block scrolls instead.
use super::canvas::{Look, Touch};
use super::*;
use crate::code::languages::Language;
use crate::code::tokens::{self, Kind};
use crate::shell::{BAR, Bar};
use std::cell::{Cell, OnceCell};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{BASE, FAST, Pose};
use stellarr_ui::text::{LineBox, mono};

/// `COLLAPSED_LINES`.
const FOLDED: usize = 16;
/// `COPY_FEEDBACK_MS`.
const COPIED_MS: u64 = 1600;
/// `.att-window`: as wide as `--att-w` at most, under a margin.
const WIDEST: u32 = 560;
const MARGIN: i32 = 6;
/// `tab-size`, in cells.
const TAB: i64 = 2;
/// The numbers' column and the start of the code after it, in tenths of a
/// cell.
const NUMBERS: i64 = 28;
const INDENT: i64 = 42;
/// The language's letters, and those that say the code is copied.
const NAME: Face = Face::new(12, 550).and_a_half();
const TOLD: Face = Face::new(12, 550);

/// A block's code as it is shown, beside its text.
#[derive(Default)]
pub(super) struct Listing {
    /// The language the reader chose in place of the message's own.
    chosen: Option<Language>,
    open: bool,
    /// How far the code is scrolled, right and down.
    at: (i32, i32),
    copied: Cell<Copied>,
    lines: OnceCell<Lines>,
    language: OnceCell<Language>,
    tokens: OnceCell<Vec<(Kind, Range<usize>)>>,
}
#[derive(Clone, Copy, Default, PartialEq)]
enum Copied {
    #[default]
    No,
    /// Since the next frame.
    Now,
    Since(u64),
}
struct Lines {
    ranges: Vec<Range<usize>>,
    /// How far the longest one goes in letters of 64 px, in 1/64 px.
    widest: i64,
}

/// The buttons of a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Button {
    Language,
    Copy,
    /// Shows the whole code, or folds it again.
    More,
}

/// Where the parts of a block stand.
pub(super) struct Plan {
    pub frame: Rect,
    head: Rect,
    /// The code with its padding and its scrollbars.
    pub view: Rect,
    more: Option<Rect>,
    language: Rect,
    copy: Rect,
    /// The letters' size, the padding around the lines and, in 1/64 px, a
    /// line's height.
    size: u32,
    pad: i32,
    line: i64,
    /// What the block is taller than its whole pixels, or lower, in 1/64 px.
    pub rest: i32,
    /// What there is to scroll and how far it is.
    limit: (i32, i32),
    at: (i32, i32),
}

impl Plan {
    pub fn size(&self) -> u32 {
        self.size
    }
    /// Where the lines' first letters stand, in 1/64 px.
    pub fn start(&self) -> i64 {
        let cell = mono::run_advance("0", self.size) as i64;
        64 * i64::from(self.view.x + self.pad - self.at.0) + INDENT * cell / 10
    }
    /// The top of line `n` and its height.
    pub fn row(&self, n: usize) -> (i32, u32) {
        let first = self.view.y + self.pad - self.at.1;
        (first + px(n as i64 * self.line), px(self.line) as u32)
    }
    /// How far it is scrolled down or `across`, and how far it goes.
    pub fn way(&self, across: bool) -> (i32, i32) {
        if across {
            (self.at.0, self.limit.0)
        } else {
            (self.at.1, self.limit.1)
        }
    }
    /// The scrollbar at the side or, turned on its side as [flipped] turns
    /// it, the one along the foot. None while the code fits that way.
    pub fn bar(&self, across: bool) -> Option<Bar> {
        let v = self.view;
        let foot = if self.limit.0 > 0 { BAR } else { 0 };
        let (wide, tall) = (v.width - BAR, v.height - foot);
        let (view, limit, at) = if across {
            (Rect::new(v.y, v.x, v.height, wide), self.limit.0, self.at.0)
        } else {
            (Rect::new(v.x, v.y, v.width, tall), self.limit.1, self.at.1)
        };
        let tall = view.height as i32 + limit;
        (limit > 0).then_some(Bar { view, tall, at })
    }
    /// The scrollbar at a point, and whether the point is on its thumb.
    pub fn bar_at(&self, (x, y): (i32, i32)) -> Option<(bool, bool)> {
        [true, false].into_iter().find_map(|across| {
            let bar = self.bar(across)?;
            let (x, y) = if across { (y, x) } else { (x, y) };
            let on = bar.track().contains(x, y);
            on.then(|| (across, bar.thumb().contains(x, y)))
        })
    }
    /// The buttons that are there, in the order of the page.
    pub fn buttons(&self) -> impl Iterator<Item = (Button, Rect)> + use<> {
        let more = self.more.map(|r| (Button::More, r));
        let head = [(Button::Language, self.language), (Button::Copy, self.copy)];
        head.into_iter().chain(more)
    }
}

/// `r` with right and down swapped.
fn flipped(r: Rect) -> Rect {
    Rect::new(r.y, r.x, r.height, r.width)
}

/// `text` between its tabs, and the tabs, each with where it starts on the
/// line and how far it goes, in 1/64 px.
pub(crate) struct Bit {
    pub range: Range<usize>,
    pub x: i64,
    pub width: i64,
}
pub(crate) fn bits(line: &str, size: u32) -> Vec<Bit> {
    let stop = TAB * mono::run_advance(" ", size) as i64;
    let (mut x, mut at) = (0, 0);
    let mut out = vec![];
    let mut put = |range: Range<usize>, x: &mut i64, width| {
        out.push(Bit {
            range,
            x: *x,
            width,
        });
        *x += width;
    };
    for part in line.split_inclusive('\t') {
        let words = part.strip_suffix('\t').unwrap_or(part);
        let tab = at + words.len();
        if !words.is_empty() {
            put(at..tab, &mut x, mono::run_advance(words, size) as i64);
        }
        if words.len() < part.len() {
            let left = stop - x.rem_euclid(stop);
            put(tab..tab + 1, &mut x, left);
        }
        at += part.len();
    }
    out
}
/// How far `line` goes, in 1/64 px.
pub(crate) fn reach(line: &str, size: u32) -> i64 {
    bits(line, size).last().map_or(0, |bit| bit.x + bit.width)
}
/// How a line of code is set: its line box and size, the baseline its
/// comments lean about, and the top and the height of its row.
pub(crate) struct Row {
    pub y: LineBox,
    pub size: u32,
    pub base: i32,
    pub band: (i32, u32),
}
/// A part of a line in one colour, from where it starts, in 1/64 px.
pub(crate) struct Inked<'a> {
    kind: Option<Kind>,
    words: &'a str,
    x: i64,
    place: Rect,
}
/// The coloured parts of the line `range` of `source` that are in `view`,
/// from the line's `start` in 1/64 px.
pub(crate) fn inked<'a>(
    source: &'a str,
    range: Range<usize>,
    colours: &[(Kind, Range<usize>)],
    start: i64,
    row: &Row,
    view: Rect,
) -> Vec<Inked<'a>> {
    let line = &source[range.clone()];
    let (top, height) = row.band;
    let mut next = colours.partition_point(|(_, r)| r.end <= range.start);
    let mut parts = vec![];
    let bits = bits(line, row.size).into_iter();
    for bit in bits.filter(|bit| line[bit.range.clone()] != *"\t") {
        let (mut at, end) = (range.start + bit.range.start, range.start + bit.range.end);
        let mut x = start + bit.x;
        while at < end {
            while colours.get(next).is_some_and(|(_, r)| r.end <= at) {
                next += 1;
            }
            let colour = colours.get(next).filter(|(_, r)| r.start < end);
            let (kind, to) = match colour {
                Some((kind, r)) if r.start <= at => (Some(*kind), r.end.min(end)),
                Some((_, r)) => (None, r.start),
                None => (None, end),
            };
            let words = &source[at..to];
            let width = mono::run_advance(words, row.size) as i64;
            let place = Rect::new(px(x), top, px(width).max(0) as u32, height);
            if place.x < view.x + view.width as i32 && place.x + place.width as i32 >= view.x {
                parts.push(Inked {
                    kind,
                    words,
                    x,
                    place,
                });
            }
            (at, x) = (to, x + width);
        }
    }
    parts
}
pub(crate) fn draw_inked(
    s: &mut Surface,
    parts: &[Inked],
    row: &Row,
    ink: impl Fn(Option<Kind>) -> Color,
) {
    for part in parts {
        let ink = ink(part.kind);
        let draw = |s: &mut Surface, x| mono::draw_run(s, x, row.y, part.words, row.size, ink);
        if part.kind == Some(Kind::Comment) {
            canvas::lean(s, part.place, row.base, (12, 3), |s, by| {
                draw(s, part.x + by)
            });
        } else {
            draw(s, part.x);
        }
    }
}
/// The pixel nearest to `at` 1/64 px.
pub(crate) fn px(at: i64) -> i32 {
    ((at + 32) >> 6) as i32
}

impl Listing {
    /// Shows its code as `old` did.
    pub fn follow(&mut self, old: &Self) {
        (self.chosen, self.open, self.at) = (old.chosen, old.open, old.at);
        self.copied.set(old.copied.get());
    }
    fn lines(&self, source: &str) -> &Lines {
        self.lines.get_or_init(|| {
            let mut from = 0;
            let ranges: Vec<_> = source
                .split('\n')
                .map(|line| {
                    let start = from;
                    from += line.len() + 1;
                    start..start + line.trim_end_matches('\r').len()
                })
                .collect();
            let reach = ranges.iter().map(|r| reach(&source[r.clone()], 64));
            Lines {
                widest: reach.max().unwrap_or(0),
                ranges,
            }
        })
    }
    pub fn line(&self, source: &str, n: usize) -> Range<usize> {
        self.lines(source).ranges[n].clone()
    }
    pub fn language(&self, info: &str, source: &str) -> Language {
        let own = || *self.language.get_or_init(|| Language::of(info, source));
        self.chosen.unwrap_or_else(own)
    }
    /// Whether it is long enough to fold.
    fn folds(&self, source: &str) -> bool {
        self.lines(source).ranges.len() > FOLDED
    }
    /// The buttons it has, in the order of the page.
    pub fn buttons(&self, source: &str) -> impl Iterator<Item = Button> + use<> {
        let more = self.folds(source).then_some(Button::More);
        [Button::Language, Button::Copy].into_iter().chain(more)
    }
    /// What a button is called.
    pub fn name(&self, button: Button, info: &str, source: &str) -> String {
        match button {
            Button::Language => self.language(info, source).label().into(),
            Button::Copy => match self.copied.get() {
                Copied::No => web!("attachment.copyCode").into(),
                _ => web!("attachment.codeCopied").into(),
            },
            Button::More => self.more_label().into(),
        }
    }
    fn more_label(&self) -> &'static str {
        if self.open {
            web!("attachment.showLessCode")
        } else {
            web!("attachment.showWholeCode")
        }
    }
    /// Its text went to the clipboard.
    pub fn say_copied(&self) {
        self.copied.set(Copied::Now)
    }
    pub fn is_open(&self) -> bool {
        self.open
    }
    /// Shows the whole code, or folds it.
    pub fn turn(&mut self) {
        self.open = !self.open
    }
    pub fn choose(&mut self, language: Language) {
        self.chosen = Some(language);
        self.tokens.take();
    }
    /// Scrolls the code to where a held thumb has it.
    pub fn scroll_to(&mut self, across: bool, at: i32) {
        *if across {
            &mut self.at.0
        } else {
            &mut self.at.1
        } = at
    }
    /// Scrolls the code by what it still can, and says whether it moved.
    pub fn scroll(&mut self, plan: &Plan, by: (i32, i32)) -> bool {
        let to = |at: i32, by: i32, most: i32| at.saturating_add(by).clamp(0, most);
        let next = (
            to(plan.at.0, by.0, plan.limit.0),
            to(plan.at.1, by.1, plan.limit.1),
        );
        let moved = next != plan.at;
        self.at = next;
        moved
    }

    /// Where a block's parts stand under `y`, from `x`.
    pub fn plan(&self, info: &str, source: &str, (x, y): (i32, i32), set: (u32, Type)) -> Plan {
        let (column, style) = set;
        let lines = self.lines(source);
        let count = lines.ranges.len() as i64;
        let (size, pad) = if style.slim { (12, 10) } else { (13, 12) };
        // Chrome rounds a line's height down to its own 1/64 px.
        let line = i64::from(size) * 155 * 64 / 100;
        let width = column.min(WIDEST);
        let top = y + MARGIN;
        let head = Rect::new(x + 1, top + 1, width - 2, if style.touch { 45 } else { 38 });

        let cell = mono::run_advance("0", size) as i64;
        let code = INDENT * cell / 10 + lines.widest * i64::from(size) / 64;
        let wide = 2 * pad + ((code + 63) >> 6) as i32;
        let room = (width - 2 - BAR) as i32;
        let bar = if wide > room { i64::from(BAR) } else { 0 };
        let padding = 64 * i64::from(pad);
        let folds = self.folds(source);
        // A folded block has its lower padding under the part that scrolls.
        let folded = folds && !self.open;
        let (below, under) = if folded { (0, padding) } else { (padding, 0) };
        let inside = padding + count * line + below;
        let most = if folded {
            FOLDED as i64 * i64::from(size) * 155 * 64 / 100 + padding
        } else if folds {
            64 * i64::from(style.code_tall.min(52 * size))
        } else {
            i64::MAX
        };
        let shown = (inside + 64 * bar).min(most);
        let from = head.y + head.height as i32;
        let row = |y: i64| from + px(y);
        let view = Rect::new(head.x, from, head.width, px(shown) as u32);
        let more = if style.touch { 44 } else { 40 };
        let more = folds.then(|| Rect::new(head.x, row(shown + under), head.width, more));
        let end = more.map_or(row(shown + under), |r| r.y + r.height as i32);
        let rest = (shown + under) as i32 - 64 * px(shown + under);

        let limit = (
            (wide - room).max(0),
            (px(inside) - px(shown - 64 * bar)).max(0),
        );
        let label = NAME.width(self.language(info, source).label());
        let tall = if style.touch { 44 } else { 28 };
        let copy = if style.touch { 44 } else { 30 };
        let told = if self.copied.get() == Copied::No {
            0
        } else {
            6 + TOLD.width(web!("attachment.codeCopiedShort"))
        };
        let copy_width = (16 + 14 + told).max(copy);
        let middle = |height: u32| head.y + (head.height - height) as i32 / 2;
        Plan {
            frame: Rect::new(x, top, width, (end + 1 - top) as u32),
            head,
            view,
            more,
            language: Rect::new(x + 7, middle(tall), 9 + label + 6 + 14 + 5, tall),
            copy: Rect::new(
                x + width as i32 - 7 - copy_width as i32,
                middle(copy),
                copy_width,
                copy,
            ),
            size,
            pad,
            line,
            rest,
            at: (self.at.0.min(limit.0), self.at.1.min(limit.1)),
            limit,
        }
    }

    /// Draws the block. `part` is what of the message is selected, and
    /// `block` its place in it.
    pub fn paint(
        &self,
        s: &mut Surface,
        plan: &Plan,
        (info, source): (&str, &str),
        block: usize,
        look: Look,
    ) {
        let tones = look.tones;
        let lit = |button| look.lit == Some(Touch::Button(block, button));
        let id = |button| (look.key, block, button);
        s.rounded(plan.frame, 10, CANVAS);
        let (head, view) = (plan.head, plan.view);
        let deep = Rect::new(head.x, head.y, head.width, head.height + 9);
        s.with_clip(head, |s| s.rounded(deep, 9, PANEL));
        let rule = |y| Rect::new(head.x, y, head.width, 1);
        s.border_end(rule(head.y + head.height as i32 - 1), tones.line_subtle);

        s.inside((false, false), |s| {
            self.paint_head(s, plan, (info, source), block, look)
        });
        s.inside((true, false), |s| {
            self.paint_copy(s, plan.copy, lit(Button::Copy), look, block)
        });
        s.inside((false, false), |s| {
            s.with_clip(view, |s| {
                self.paint_lines(s, plan, (info, source), block, look)
            })
        });
        self.paint_bars(s, plan, block, look);
        if let Some(r) = plan.more {
            let on = lit(Button::More);
            let ground = s.ease(
                "code more",
                id(Button::More),
                if on { OVER } else { PANEL },
                FAST,
            );
            let ink = if on { INK } else { BODY };
            let ink = s.ease("code more ink", id(Button::More), ink, FAST);
            let deep = Rect::new(r.x, r.y - 9, r.width, r.height + 9);
            s.with_clip(r, |s| s.rounded(deep, 9, ground));
            s.border_start(rule(r.y), tones.line_subtle);
            let (face, label) = (Face::new(13, 550), self.more_label());
            let wide = face.width(label) + 6 + 14;
            let x = r.x + (r.width.saturating_sub(wide) / 2) as i32;
            face.draw(
                s,
                x,
                LineBox::centred(13, r.y + 1, r.height - 1),
                label,
                ink,
            );
            let y = r.y + 1 + (r.height as i32 - 15) / 2;
            let name = if self.open { "caretUp" } else { "caret" };
            icon(s, name, x + wide as i32 - 14, y, 14, ink);
        }
        s.border(plan.frame, 10, 1, tones.line_subtle);
    }
    /// What the block is written in, and how many lines it has.
    fn paint_head(
        &self,
        s: &mut Surface,
        plan: &Plan,
        (info, source): (&str, &str),
        block: usize,
        look: Look,
    ) {
        let (head, tones) = (plan.head, look.tones);
        let lit = look.lit == Some(Touch::Button(block, Button::Language));
        let id = (look.key, block, Button::Language);
        // The language and its caret.
        let r = plan.language;
        let ground = if lit {
            tones.surface_hover
        } else {
            Color::default()
        };
        let ground = s.ease("code language", id, ground, FAST);
        s.rounded(r, 6, ground);
        let label = self.language(info, source).label();
        NAME.draw(s, r.x + 9, NAME.line_in(2000, r.y, r.height), label, BODY);
        let caret = Rect::new(
            r.x + r.width as i32 - 19,
            r.y + (r.height as i32 - 14) / 2,
            14,
            14,
        );
        let turn = if look.asks == Some(block) { 180. } else { 0. };
        let turn = s.ease("code caret", id, turn, BASE);
        s.group(Pose::REST.turned(turn), caret, |s| {
            icon(s, "caret", caret.x, caret.y, 14, DIM)
        });

        let count = match source {
            "" => 0,
            _ => self.lines(source).ranges.len() as u64,
        };
        let count = language::counted(
            count,
            ["linia", "linie", "linii"],
            ["line", "lines"],
            ["Zeile", "Zeilen"],
        );
        let x = r.x + r.width as i32 + 6;
        let y = LineBox::in_head(12, 1920, head.y, head.height);
        let end = plan.copy.x - 6;
        s.with_clip(Rect::new(x, head.y, (end - x).max(0) as u32, 44), |s| {
            Face::new(12, 400).draw(s, x, y, &count, DIM)
        });
    }
    fn paint_copy(&self, s: &mut Surface, r: Rect, lit: bool, look: Look, block: usize) {
        let copied = match (self.copied.get(), s.now()) {
            (Copied::No, _) => false,
            (Copied::Now, Some(now)) => {
                self.copied.set(Copied::Since(now));
                s.wake(now + COPIED_MS);
                true
            }
            (Copied::Since(since), Some(now)) if now >= since + COPIED_MS => {
                self.copied.set(Copied::No);
                false
            }
            (Copied::Since(since), Some(_)) => {
                s.wake(since + COPIED_MS);
                true
            }
            (_, None) => true,
        };
        let id = (look.key, block, Button::Copy);
        let ground = if lit { OVER } else { Color::default() };
        let ground = s.ease("code copy", id, ground, FAST);
        s.rounded(r, 6, ground);
        let ink = match (copied, lit) {
            (true, _) => MINT,
            (false, true) => INK,
            (false, false) => DIM,
        };
        let ink = s.ease("code copy ink", id, ink, FAST);
        let y = r.y + (r.height as i32 - 16) / 2;
        if copied {
            icon(s, "tick", r.x + 7, y, 16, ink);
            let y = LineBox::centred(12, r.y, r.height);
            TOLD.draw(s, r.x + 29, y, web!("attachment.codeCopiedShort"), ink);
        } else {
            icon(s, "copy", r.x + (r.width as i32 - 16) / 2, y, 16, ink);
        }
    }
    /// The lines that are in view.
    pub fn shown(&self, plan: &Plan, source: &str) -> Range<usize> {
        let count = self.lines(source).ranges.len();
        let line = |y: i32| 64 * i64::from(y + plan.at.1 - plan.pad) / plan.line;
        let from = line(0).clamp(0, count as i64) as usize;
        let to = line(plan.view.height as i32) + 1;
        from..(to.clamp(0, count as i64) as usize).max(from)
    }
    fn paint_lines(
        &self,
        s: &mut Surface,
        plan: &Plan,
        (info, source): (&str, &str),
        block: usize,
        look: Look,
    ) {
        let read = || tokens::tokens(source, self.language(info, source));
        let tokens = self.tokens.get_or_init(read);
        let (size, view) = (plan.size, plan.view);
        let cell = mono::run_advance("0", size) as i64;
        let start = plan.start();
        let first = view.y + plan.pad - plan.at.1;
        let below = |n: usize| {
            LineBox::below(
                size,
                155 * size,
                first,
                (100 * n as i64 * plan.line / 64) as i32,
            )
        };
        // `opacity: .65` over the numbers alone.
        s.group(Pose::faded(0.65), view, |s| {
            for n in self.shown(plan, source) {
                let number = (n + 1).to_string();
                let room = NUMBERS * cell / 10;
                let before = (room - mono::run_advance(&number, size) as i64).max(0);
                let from = start - INDENT * cell / 10;
                mono::draw_run(s, from + before, below(n), &number, size, DIM);
            }
        });
        for n in self.shown(plan, source) {
            let (top, height) = plan.row(n);
            let y = below(n);
            let range = self.line(source, n);
            let line = &source[range.clone()];
            let set = Row {
                y,
                size,
                // Slanted comments lean about the letters' baseline.
                base: top + (height as i32 + 9) / 2,
                band: (top, height),
            };
            let parts = inked(source, range.clone(), tokens, start, &set, view);
            let letters = |s: &mut Surface, on: Option<Color>| {
                let ink = |kind| on.unwrap_or_else(|| look.tones.syntax(kind));
                draw_inked(s, &parts, &set, ink)
            };
            let picked = look
                .part
                .and_then(|part| part.on_line(block, source, range.clone()));
            let Some((bytes, past)) = picked else {
                letters(s, None);
                continue;
            };
            let edge = |byte: usize| px(start + reach(&line[..byte - range.start], size));
            let end = edge(range.end);
            let r = Rect::new(px(start), top, (end - px(start)).max(0) as u32, height);
            let band = edge(bytes.start)..edge(bytes.end);
            select::over(s, r, &[band], letters);
            if past {
                select::line_break(s, end, top, height, px(cell) as u32);
            }
        }
    }
    fn paint_bars(&self, s: &mut Surface, plan: &Plan, block: usize, look: Look) {
        for across in [true, false] {
            let Some(bar) = plan.bar(across) else {
                continue;
            };
            let mark = bar.mark();
            let ink = if look.lit == Some(Touch::Thumb(block, across)) {
                look.tones.line_strong
            } else {
                LINE
            };
            s.fill(if across { flipped(mark) } else { mark }, ink);
        }
    }
}
