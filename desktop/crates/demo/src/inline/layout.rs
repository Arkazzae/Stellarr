//! Where a paragraph's words stand, as Chrome lays out `white-space:
//! pre-wrap` with `overflow-wrap: anywhere`: which bytes each line holds and
//! where every styled part of it starts. Painting, the pointer, selection
//! and the keyboard's stops all read the same lines, which are kept until
//! the width or the letters change.
use super::*;
use std::cell::Ref;
use stellarr_ui::text::{LineBox, baseline, bidi, breaks, mono};
use unicode_segmentation::UnicodeSegmentation;

/// `.msg-mention`'s padding at both ends, on every line it is on.
const CALL_PAD: i64 = 3 * 64;
/// `.msg-spoiler`'s.
pub(super) const SPOILER_PAD: i64 = 2 * 64;
/// `.msg-body code`'s with its edge, at its two ends alone.
const CODE_PAD: i64 = 6 * 64;
/// `.msg-edited`'s `margin-left`.
const MARK_GAP: i64 = 6 * 64;
/// `.msg-body code`'s font size.
pub(super) const CODE: u32 = 13;
/// `.msg-edited`'s letters.
const MARK: Face = Face::new(11, 400);
/// `tab-size`.
const TAB: i64 = 8;

/// What a paragraph is set in.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Set {
    pub face: Face,
    /// The weight of `<strong>`.
    pub strong: u16,
    /// The font size in 1/64 px.
    pub em: i64,
    /// A server emoji's side, the margin on either side of it and how far it
    /// hangs under the baseline, in thousandths of the font size.
    pub picture: [i64; 3],
    /// How tall a line is, in 1/64 px.
    pub leading: u32,
    /// From a line's top to the baseline of its text.
    pub base: i32,
    pub column: u32,
}
impl Set {
    pub fn of(style: Type, column: u32) -> Self {
        let face = style.face();
        let em = if style.size == transcript::jumbo::SIZE {
            f64::from(style.size)
        } else {
            style.measure().0
        };
        Self {
            face,
            strong: 700,
            em: (64. * em) as i64,
            // `.msg-emo`.
            picture: [1375, 20, 300],
            leading: style.leading,
            base: style.text() + baseline(face.size()),
            column,
        }
    }
    /// What Chrome gives the letters over and under the baseline, in whole
    /// pixels.
    pub fn ascent(&self) -> i32 {
        ((self.em + 32) >> 6) as i32
    }
    pub fn descent(&self) -> i32 {
        ((26 * self.em / 100 + 32) >> 6) as i32
    }
    /// A server emoji's side, and the margin on either side of it.
    pub fn emoji(&self) -> (i64, i64) {
        let [side, margin, _] = self.picture;
        (side * self.em / 1000, margin * self.em / 1000)
    }
    /// The line box that puts text of the set on `base` at 100 %, and at
    /// other scales where the browser has it in a line that starts `rest`
    /// 1/64 px under the pixel it was put on.
    pub fn line(&self, base: i32, rest: i32) -> LineBox {
        let leading = (100 * self.leading + 32) >> 6;
        let line = self.face.line_below(leading, base - self.base, 0);
        // Half a pixel and more would be another pixel at 100 %.
        line.lowered(rest.clamp(-32, 31)).on_pixels()
    }
    /// How far over the baseline a server emoji starts.
    pub fn emoji_top(&self) -> i32 {
        let under = self.picture[2] * self.em / 1000;
        ((self.emoji().0 - under + 32) >> 6) as i32
    }
}

/// A part of one line in one style, in 1/64 px from the paragraph's left
/// edge.
#[derive(Clone, Debug)]
pub(super) struct Piece {
    /// Its run, by its place in the paragraph.
    pub run: usize,
    pub range: Range<usize>,
    /// Where its letters start and how far they go.
    pub x: i64,
    pub width: i64,
    /// The padding of its own box beside them.
    pub left: i64,
    pub right: i64,
}
pub(super) struct Line {
    /// Its bytes with the spaces that hang over its end, but without the
    /// break that ends it.
    pub range: Range<usize>,
    /// Its parts from left to right.
    pub pieces: Range<usize>,
    /// From the paragraph's top: the pixel nearest to it, and how far past
    /// that it is, in 1/64 px.
    pub y: i32,
    pub rest: i32,
    pub height: u32,
    /// From the line's top to the baseline of its text.
    pub base: i32,
    /// Where its last part ends.
    pub end: i64,
}
#[derive(Default)]
pub(super) struct Laid {
    set: Option<Set>,
    pub lines: Vec<Line>,
    pieces: Vec<Piece>,
    /// How far down the lines go, which start on the pixels nearest to where
    /// they fall.
    pub tall: Tall,
}
impl Laid {
    pub fn pieces(&self, line: &Line) -> &[Piece] {
        &self.pieces[line.pieces.clone()]
    }
}

/// The pen along a line, and the spoiler it is in.
#[derive(Clone, Copy, Default)]
struct Pen {
    x: i64,
    inside: Option<usize>,
}
impl Pen {
    /// Goes on to text in `spoiler`, past the padding of the box it leaves
    /// and of the one it enters.
    fn enter(&mut self, spoiler: Option<usize>) {
        if self.inside != spoiler {
            self.x +=
                SPOILER_PAD * (i64::from(self.inside.is_some()) + i64::from(spoiler.is_some()));
            self.inside = spoiler;
        }
    }
    /// Where the line would end, with the padding that closes the spoiler.
    fn end(self) -> i64 {
        self.x + SPOILER_PAD * i64::from(self.inside.is_some())
    }
    /// A tab goes to the next stop, or to the one after it where that is
    /// closer than half a space.
    fn tab(self, space: i64) -> i64 {
        let stop = (TAB * space).max(1);
        let left = stop - self.x.rem_euclid(stop);
        if 2 * left < space { left + stop } else { left }
    }
}

impl Run {
    /// What its letters are set in: a call is 600.
    pub(super) fn face(&self, set: &Set) -> Face {
        let (st, face) = (self.style, set.face);
        if self.icon.is_some() {
            face
        } else if st.mark {
            MARK
        } else if st.code {
            Face::regular(CODE)
        } else if st.call.is_some() {
            face.weight(600)
        } else if st.strong {
            face.weight(set.strong)
        } else {
            face
        }
    }
    /// The padding of its box before a part of it that starts at byte
    /// `from`, or after one that ends at `to`.
    fn before(&self, from: usize) -> i64 {
        let starts = from == self.range.start;
        match self.style {
            st if st.call.is_some() => CALL_PAD,
            st if st.code && starts => CODE_PAD,
            _ => 0,
        }
    }
    fn after(&self, to: usize) -> i64 {
        let ends = to == self.range.end;
        match self.style {
            st if st.call.is_some() => CALL_PAD,
            st if st.code && ends => CODE_PAD,
            _ => 0,
        }
    }
    fn gap(&self, from: usize) -> i64 {
        if self.style.mark && from == self.range.start {
            MARK_GAP
        } else {
            0
        }
    }
    /// How far its `text` moves the pen, without a tab in it.
    fn advance(&self, set: &Set, text: &str) -> i64 {
        if self.icon.is_some() {
            let (side, margin) = set.emoji();
            side + 2 * margin
        } else if self.style.code {
            mono::run_advance(text, CODE) as i64
        } else {
            self.face(set).run_advance(text) as i64
        }
    }
}

/// The parts of `text` between line breaks, and where the next starts.
fn paragraph(text: &str, from: usize) -> (usize, Option<usize>) {
    match text[from..].find(['\n', '\r']) {
        Some(i) => {
            let end = from + i;
            let pair = text[end..].starts_with("\r\n");
            (end, Some(end + 1 + usize::from(pair)))
        }
        None => (text.len(), None),
    }
}

impl Prose {
    fn run_at(&self, at: usize) -> usize {
        self.runs.partition_point(|r| r.range.end <= at)
    }
    /// The lines in `set`, laid out again only when it changed.
    pub(super) fn laid(&self, set: Set) -> Ref<'_, Laid> {
        if self.laid.borrow().set != Some(set) {
            let laid = self.lay(set);
            *self.laid.borrow_mut() = laid;
        }
        self.laid.borrow()
    }
    fn lay(&self, set: Set) -> Laid {
        let mut laid = Laid {
            set: Some(set),
            ..Laid::default()
        };
        let text = self.text.as_str();
        let stops: Vec<usize> = breaks(text).collect();
        let space = set.face.run_advance(" ") as i64;
        let mut from = 0;
        loop {
            let (end, next) = paragraph(text, from);
            let shaped = bidi::directional(&text[from..end]);
            loop {
                let to = if shaped {
                    self.shaped_end(&set, space, &stops, from..end)
                } else {
                    self.line_end(&set, space, &stops, from..end)
                };
                self.add_line(&mut laid, &set, space, from..to, shaped);
                from = to;
                if from >= end {
                    break;
                }
            }
            match next {
                Some(next) => from = next,
                None => break,
            }
        }
        laid
    }
    /// Where a line that starts at the start of `rest` ends: before the
    /// first letter that doesn't fit, at the last place it may break, or
    /// right there in a word longer than the line.
    fn line_end(&self, set: &Set, space: i64, stops: &[usize], rest: Range<usize>) -> usize {
        let Range { start, end } = rest;
        let fits = |end: i64| (end + 32) >> 6 <= i64::from(set.column);
        let mut pen = Pen::default();
        let mut split = None;
        let mut next = stops.partition_point(|&at| at <= start);
        for run in &self.runs[self.run_at(start)..] {
            if run.range.start >= end {
                break;
            }
            let part = run.range.start.max(start)..run.range.end.min(end);
            pen.enter(run.style.spoiler);
            pen.x += run.gap(part.start) + run.before(part.start);
            let mut step = run.face(set).pen();
            for (i, unit) in self.text[part.clone()].grapheme_indices(true) {
                let at = part.start + i;
                while let Some(&stop) = stops.get(next).filter(|&&stop| stop <= at) {
                    if stop == at {
                        split = Some(at);
                    }
                    next += 1;
                }
                pen.x += match unit {
                    "\t" => pen.tab(space),
                    _ if run.icon.is_some() || run.style.code => run.advance(set, unit),
                    _ => step.step(unit),
                };
                // Spaces hang over the end.
                if matches!(unit, " " | "\t") || at == start {
                    continue;
                }
                let close = run.after(at + unit.len());
                if !fits(pen.end() + close) {
                    return split.unwrap_or(at);
                }
            }
            pen.x += run.after(part.end);
        }
        end
    }
    /// [Prose::line_end] for text that joins and turns round, which is only
    /// as wide as it is shaped: a word at a time, and a letter at a time in
    /// a word longer than the line.
    fn shaped_end(&self, set: &Set, space: i64, stops: &[usize], rest: Range<usize>) -> usize {
        let Range { start, end } = rest;
        let fits = |to: usize| {
            let shown = self.text[start..to].trim_end_matches([' ', '\t']).len();
            let whole = [(start..start + shown, false)];
            let end = self.pieces(set, space, &whole, |_| {}).end();
            (end + 32) >> 6 <= i64::from(set.column)
        };
        let first = stops.partition_point(|&at| at <= start);
        let words = stops[first..].iter().copied();
        let words = words.take_while(|&at| at < end).chain([end]);
        let mut to = start;
        for word in words {
            if fits(word) {
                to = word;
                continue;
            }
            if to > start {
                return to;
            }
            let word = &self.text[start..word];
            let mut letters = word.grapheme_indices(true).map(|(i, _)| start + i);
            letters.next();
            let mut last = letters.next().unwrap_or(start + word.len());
            for at in letters {
                if !fits(at) {
                    break;
                }
                last = at;
            }
            return last;
        }
        to
    }
    /// Walks the parts of a line, which `spans` cut in the order they are
    /// seen: each its bytes and whether it reads from right to left.
    fn pieces(
        &self,
        set: &Set,
        space: i64,
        spans: &[(Range<usize>, bool)],
        mut add: impl FnMut(Piece),
    ) -> Pen {
        let mut pen = Pen::default();
        for (span, rtl) in spans {
            let first = self.run_at(span.start);
            let last = self.runs.partition_point(|r| r.range.start < span.end);
            let mut walk = |n: usize| {
                let run = &self.runs[n];
                let part = run.range.start.max(span.start)..run.range.end.min(span.end);
                pen.enter(run.style.spoiler);
                let (mut left, mut right) = (run.before(part.start), run.after(part.end));
                if *rtl {
                    std::mem::swap(&mut left, &mut right);
                }
                pen.x += run.gap(part.start) + left;
                let mut put = |range: Range<usize>, width: i64, pen: &mut Pen| {
                    add(Piece {
                        run: n,
                        x: pen.x,
                        width,
                        left: if range.start == part.start { left } else { 0 },
                        right: if range.end == part.end { right } else { 0 },
                        range,
                    });
                    pen.x += width;
                };
                let mut at = part.start;
                for bit in self.text[part.clone()].split_inclusive('\t') {
                    // A tab is a part of its own, with nothing to draw.
                    let words = bit.strip_suffix('\t').unwrap_or(bit);
                    let tab = at + words.len();
                    if !words.is_empty() {
                        put(at..tab, run.advance(set, words), &mut pen);
                    }
                    if words.len() < bit.len() {
                        put(tab..tab + 1, pen.tab(space), &mut pen);
                    }
                    at += bit.len();
                }
                pen.x += right;
            };
            if *rtl {
                (first..last).rev().for_each(&mut walk);
            } else {
                (first..last).for_each(&mut walk);
            }
        }
        pen
    }
    fn add_line(&self, laid: &mut Laid, set: &Set, space: i64, line: Range<usize>, shaped: bool) {
        let text = &self.text[line.clone()];
        let spans = if shaped && bidi::directional(text) {
            bidi::visual_runs(text, set.face.size())
                .into_iter()
                .map(|(r, rtl)| (line.start + r.start..line.start + r.end, rtl))
                .collect()
        } else {
            vec![(line.clone(), false)]
        };
        let from = laid.pieces.len();
        let end = self
            .pieces(set, space, &spans, |piece| laid.pieces.push(piece))
            .end();
        // A cheer's emoji are taller than its line.
        let (mut over, mut under) = (0, 0);
        if laid.pieces[from..]
            .iter()
            .any(|p| self.runs[p.run].icon.is_some())
        {
            let side = ((set.emoji().0 + 32) >> 6) as i32;
            let taller = |by: i32| if by > 1 { by } else { 0 };
            over = taller(set.emoji_top() - set.base);
            let leading = Tall::parts(set.leading).rounded() as i32;
            under = taller(side - set.emoji_top() - (leading - set.base));
        }
        let (y, rest) = (laid.tall.rounded(), laid.tall.past_pixel());
        laid.tall = laid.tall + Tall::parts(set.leading) + Tall::px((over + under) as u32);
        laid.lines.push(Line {
            range: line,
            pieces: from..laid.pieces.len(),
            y: y as i32,
            rest,
            height: laid.tall.rounded() - y,
            base: set.base + over,
            end,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::chat_ops::appearance::Theme;

    #[test]
    fn words_stand_on_their_line_box_as_on_whole_pixels_at_100_percent() {
        let sizes = (-1..=1).flat_map(|size| [false, true].map(|compact| (size, compact)));
        let styles = sizes.map(|(size, compact)| {
            Type::from(Theme {
                size,
                compact,
                ..Theme::default()
            })
        });
        let cheer = Type {
            size: transcript::jumbo::SIZE,
            leading: transcript::jumbo::LEADING,
            ..Type::default()
        };
        for style in styles.chain([cheer]) {
            let set = Set::of(style, 500);
            for rest in [-40, -32, 0, 31, 40] {
                let line = set.line(set.base, rest);
                assert_eq!(
                    line.top(set.face.size(), 1.),
                    style.text(),
                    "{size} px",
                    size = style.size
                );
            }
        }
    }

    /// Lines Chrome broke at 15 px with the web's rules for a message's
    /// words, a server emoji as `*`, and how far each reaches without the
    /// spaces and the padding after its last letter.
    #[test]
    fn lines_end_and_reach_where_chrome_has_them() {
        let link = "Wysoko-wydajny serwer z linkiem https://example.org/a-b/c?d=e&f=g oraz   trzema spacjami";
        let styled = "Hej @ada, **pogrubione słowa** i ||ukryta *dłuższa* treść||!";
        let emoji = "Kot :cat:,:cat::cat: i pies obok";
        let tabs = "a\tb\tc\n  wcięcie  na początku";
        type Lines<'a> = &'a [(&'a str, f64)];
        let cases: [(&str, u32, Lines); 13] = [
            (
                link,
                90,
                &[
                    ("Wysoko-", 58.84),
                    ("wydajny ", 55.17),
                    ("serwer z ", 55.56),
                    ("linkiem ", 46.31),
                    ("https://exam", 84.81),
                    ("ple.org/a-", 67.83),
                    ("b/c?d=e&f=g ", 85.59),
                    ("oraz   trzema ", 86.59),
                    ("spacjami", 59.56),
                ],
            ),
            (
                link,
                200,
                &[
                    ("Wysoko-wydajny serwer z ", 172.67),
                    ("linkiem ", 46.31),
                    ("https://example.org/a-b/c?", 181.36),
                    ("d=e&f=g oraz   trzema ", 146.58),
                    ("spacjami", 59.56),
                ],
            ),
            (
                link,
                330,
                &[
                    ("Wysoko-wydajny serwer z linkiem ", 222.09),
                    ("https://example.org/a-b/c?d=e&f=g oraz   trzema ", 327.92),
                    ("spacjami", 59.56),
                ],
            ),
            (
                styled,
                90,
                &[
                    ("Hej @ada, ", 72.95),
                    ("pogrubione ", 79.05),
                    ("słowa i ", 48.11),
                    ("ukryta ", 44.47),
                    ("dłuższa ", 52.95),
                    ("treść!", 41.02),
                ],
            ),
            (
                styled,
                200,
                &[
                    ("Hej @ada, pogrubione słowa ", 199.61),
                    ("i ukryta dłuższa treść!", 147.13),
                ],
            ),
            (
                styled,
                330,
                &[
                    ("Hej @ada, pogrubione słowa i ukryta dłuższa ", 307.72),
                    ("treść!", 41.02),
                ],
            ),
            (
                emoji,
                90,
                &[("Kot *,*", 72.36), ("* i pies ", 57.33), ("obok", 33.17)],
            ),
            (emoji, 140, &[("Kot *,** i pies ", 129.98), ("obok", 33.17)]),
            (emoji, 330, &[("Kot *,** i pies obok", 166.27)]),
            (
                tabs,
                90,
                &[
                    ("a\tb\tc", 57.16),
                    ("  wcięcie  na ", 77.91),
                    ("początku", 60.44),
                ],
            ),
            (
                tabs,
                330,
                &[("a\tb\tc", 57.16), ("  wcięcie  na początku", 141.44)],
            ),
            (
                "Zmienione słowa",
                90,
                &[
                    ("Zmienione ", 69.27),
                    ("słowa(edytow", 85.92),
                    ("ano)", 21.98),
                ],
            ),
            (
                "Zmienione słowa",
                330,
                &[("Zmienione słowa(edytowano)", 180.11)],
            ),
        ];
        let cat = Arc::new(Icon::new(1, 1, vec![255; 4]));
        let icons = Catalog::from([("cat".into(), cat)]);
        let ada = stellarr_client::Member {
            username: "ada".into(),
            ..Default::default()
        };
        let people = People::new(&[ada], "");
        for (text, column, wanted) in cases {
            let words = Words {
                emoji: Some(&icons),
                people: Some(&people),
                ..Words::default()
            };
            let edited = text == "Zmienione słowa";
            let rich = Rich::read(text, words, vec![], &HashSet::new(), edited).unwrap();
            let Block::Text(p) = &rich.blocks[0] else {
                panic!()
            };
            let set = Set::of(Type::default(), column);
            let space = set.face.run_advance(" ") as i64;
            let laid = p.laid(set);
            let shown: Vec<_> = laid
                .lines
                .iter()
                .map(|line| p.text[line.range.clone()].replace(PICTURE, "*"))
                .collect();
            let lines: Vec<_> = wanted.iter().map(|&(text, _)| text).collect();
            assert_eq!(shown, lines, "{text} at {column}");
            for (line, &(text, reach)) in laid.lines.iter().zip(wanted) {
                let end = line.range.start + p.text[line.range.clone()].trim_end().len();
                let words = [(line.range.start..end, false)];
                let x = p.pieces(&set, space, &words, |_| {}).x as f64 / 64.;
                assert!((x - reach).abs() < 0.3, "{text}: {x}, not {reach}");
            }
        }
    }
    #[test]
    fn a_cheers_emoji_make_its_line_taller() {
        let cat = Arc::new(Icon::new(1, 1, vec![255; 4]));
        let icons = Catalog::from([("cat".into(), cat)]);
        let height = |size, leading| {
            let mut p = Prose::default();
            let nodes = nodes::with_emoji(":cat:", &icons);
            p.write(nodes, Style::default(), &mut vec![]);
            let style = Type {
                size,
                leading,
                ..Type::default()
            };
            p.laid(Set::of(style, 400)).tall.rounded()
        };
        assert_eq!(height(15, 24 << 6), 24);
        assert_eq!(height(14, 20 << 6), 20);
        assert_eq!(
            height(transcript::jumbo::SIZE, transcript::jumbo::LEADING),
            55
        );
    }
}
