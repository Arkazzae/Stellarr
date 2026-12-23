//! Words as a selection has them, a message's or a card's: the place under a
//! point, the word and the line round a place, the bands under selected
//! letters, and what the clipboard gets of them.
use super::canvas::{Fold, past};
use super::layout::{CODE, Laid, Line, Set as Setting};
use super::listing::{bits, px};
use super::*;
use crate::editor::{word_after, word_at, word_before};
use crate::select::{At, Part};
use stellarr_ui::{
    input::System,
    text::{LineBox, bidi, mono},
};
use unicode_segmentation::UnicodeSegmentation;

/// Chrome's own selection colour, as the web sets none: #3367D1 made
/// see-through so that it stays the same on white. White letters lie on it.
const BAND: Color = Color::rgba(0, 65, 197, 204);
const ON_BAND: Color = Color::rgb(255, 255, 255);

/// What lies under a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Under {
    /// Letters that can be read.
    Letters,
    /// A line of words, beside its letters.
    Line,
    /// A covered spoiler: nothing can be selected from it.
    Covered,
    /// None of the message's words. The place is the nearest one.
    Beside,
}

/// The place in the words nearest to a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    pub at: At,
    pub under: Under,
}

/// A line as it is painted.
pub(crate) struct Strip<'a> {
    block: usize,
    y: i32,
    height: u32,
    /// The left edge of its letters.
    x: i32,
    /// The block's text and where the line starts in it.
    text: &'a str,
    start: usize,
    line: &'a str,
    set: Set<'a>,
}
#[derive(Clone, Copy)]
enum Set<'a> {
    Plain(Face),
    Prose(&'a Prose, &'a Laid, &'a Line, &'a [bool], &'a Setting),
    /// Code's size and where its line starts, in 1/64 px.
    Code(u32, i64),
}

/// Letters of one line in one style.
struct Piece {
    range: Range<usize>,
    x: i32,
    width: u32,
    /// What the letters are set in; code stands on its own grid.
    face: Face,
    /// The size of code.
    mono: Option<u32>,
    /// A server emoji or a tab, which is never cut.
    whole: bool,
    covered: bool,
}

/// Where the line after one that ends at byte `end` starts. Spaces that
/// wrapping leaves out belong to the line before them.
fn line_after(text: &str, end: usize) -> usize {
    let rest = text[end..].trim_start_matches(' ');
    let next = text.len() - rest.len();
    let line_break = match rest.as_bytes() {
        [b'\r', b'\n', ..] => 2,
        [b'\r' | b'\n', ..] => 1,
        _ => 0,
    };
    next + line_break
}

impl Part {
    /// The selected bytes of block `block`, whose text is `len` long, and
    /// whether the selection goes on past its end.
    fn within(self, block: usize, len: usize) -> Option<(Range<usize>, bool)> {
        if self.from.block > block || self.to.is_some_and(|to| to.block < block) {
            return None;
        }
        let start = if self.from.block == block {
            self.from.byte.min(len)
        } else {
            0
        };
        let (end, on) = match self.to {
            Some(to) if to.block == block => (to.byte.min(len), false),
            _ => (len, true),
        };
        (on || start < end).then_some((start..end.max(start), on))
    }
    /// The selected bytes of a line at `start..end` of a block's `text`,
    /// and whether the break after it is selected too.
    pub(super) fn on_line(
        self,
        block: usize,
        text: &str,
        line: Range<usize>,
    ) -> Option<(Range<usize>, bool)> {
        let (all, on) = self.within(block, text.len())?;
        let next = line_after(text, line.end);
        let last = next == text.len() && !text[line.end..].contains(['\n', '\r']);
        let past = if last {
            on
        } else {
            all.start < next && all.end > line.end && all.end >= next
        };
        let start = all.start.clamp(line.start, line.end);
        let bytes = start..all.end.clamp(start, line.end);
        (past || !bytes.is_empty()).then_some((bytes, past))
    }
}

// What paints a selection is cold, so that rows without one stay as quick.

/// Paints letters of which `bands` are selected, from the left: the band
/// under them, and the letters in it white. `letters` draws them all, in
/// one ink if it is given one.
#[cold]
pub(super) fn over(
    s: &mut Surface,
    r: Rect,
    bands: &[Range<i32>],
    mut letters: impl FnMut(&mut Surface, Option<Color>),
) {
    let right = r.x + r.width as i32;
    let strip = |from: i32, to: i32| Rect::new(from, r.y, (to - from).max(0) as u32, r.height);
    // Letters are measured from where they start and pieces of a line from
    // where it does, so their edges can lie a pixel apart.
    let edges = |band: &Range<i32>| {
        let start = if band.start <= r.x + 1 {
            r.x
        } else {
            band.start
        };
        let end = if band.end >= right - 1 {
            right
        } else {
            band.end
        };
        start..end
    };
    let bands: Vec<_> = bands.iter().map(edges).collect();
    for band in &bands {
        s.fill(strip(band.start, band.end), BAND);
    }
    if matches!(bands.as_slice(), [band] if band.start <= r.x && band.end >= right) {
        return letters(s, Some(ON_BAND));
    }
    // Slanted letters reach a little over their own box.
    let mut from = r.x - 8;
    for band in bands.iter().filter(|band| !band.is_empty()) {
        if band.start > from {
            s.with_clip(strip(from, band.start), |s| letters(s, None));
        }
        s.with_clip(strip(band.start, band.end), |s| letters(s, Some(ON_BAND)));
        from = band.end;
    }
    s.with_clip(strip(from, right + 8), |s| letters(s, None));
}
/// The bands under bytes `picked` of `value`, set in `face` from `x`.
#[cold]
pub(super) fn bands(face: Face, value: &str, x: i32, picked: Range<usize>) -> Vec<Range<i32>> {
    if !bidi::directional(value) {
        let at = |byte| x + face.caret_x(value, byte) as i32;
        let band = at(picked.start)..at(picked.end);
        return vec![band];
    }
    let mut list: Vec<Range<i32>> = vec![];
    bidi::selection(value, face.size(), picked, |r| {
        list.push(x + r.start as i32..x + r.end as i32)
    });
    list.sort_by_key(|r| r.start);
    let mut out: Vec<Range<i32>> = vec![];
    for r in list {
        match out.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}
/// A plain line from `at` with its letters on `y`, `picked` of its bytes
/// and maybe the break after it selected.
#[cold]
pub(super) fn over_plain(
    s: &mut Surface,
    at: Rect,
    line: &str,
    face: Face,
    y: LineBox,
    picked: Range<usize>,
    past: bool,
) {
    let r = Rect::new(at.x, at.y, face.width(line), at.height);
    let bands = bands(face, line, at.x, picked);
    over(s, r, &bands, |s, ink| {
        face.draw(s, at.x, y, line, ink.unwrap_or(INK))
    });
    if past {
        line_break(s, r.x + r.width as i32, r.y, r.height, face.width(" "));
    }
}
/// Tints a picture that stands among the words, as Chrome does.
#[cold]
pub(super) fn tint(s: &mut Surface, r: Rect) {
    s.fill(r, BAND);
}
/// A line break that is selected shows as a space's width after the line.
#[cold]
pub(super) fn line_break(s: &mut Surface, x: i32, y: i32, height: u32, space: u32) {
    s.fill(Rect::new(x, y, space, height), BAND);
}

impl<'a> Strip<'a> {
    /// The line `line` of the words `p` in block `block`, `y` px down.
    pub(super) fn of(
        block: usize,
        y: i32,
        p: &'a Prose,
        laid: &'a Laid,
        line: &'a Line,
        revealed: &'a [bool],
        set: &'a Setting,
    ) -> Self {
        let words = p.words();
        let start = line.range.start.min(words.len());
        Strip {
            block,
            y,
            height: line.height,
            x: 0,
            text: words,
            start,
            line: &words[start..line.range.end.min(words.len())],
            set: Set::Prose(p, laid, line, revealed, set),
        }
    }
    /// The place past the line's last letter: over the spaces that wrapping
    /// leaves out, so that the next line's first word is the one after it.
    fn past(&self) -> usize {
        let end = self.start + self.line.len();
        let rest = self.text[end..].trim_start_matches(' ');
        let code = matches!(self.set, Set::Code(..));
        if code || rest.is_empty() || rest.starts_with(['\n', '\r']) {
            return end;
        }
        self.text.len() - rest.len()
    }
    /// The line's letters by style, from the left as they are painted.
    fn pieces(&self) -> Vec<Piece> {
        let (p, laid, line, revealed, set) = match self.set {
            _ if self.line.is_empty() => return vec![],
            Set::Plain(face) => {
                return vec![Piece {
                    range: self.start..self.start + self.line.len(),
                    x: self.x,
                    width: face.width(self.line),
                    face,
                    mono: None,
                    whole: false,
                    covered: false,
                }];
            }
            Set::Code(size, start) => {
                let piece = |bit: super::listing::Bit| {
                    let x = px(start + bit.x);
                    Piece {
                        x,
                        width: (px(start + bit.x + bit.width) - x) as u32,
                        face: Face::regular(size),
                        mono: Some(size),
                        whole: self.line[bit.range.clone()] == *"\t",
                        covered: false,
                        range: self.start + bit.range.start..self.start + bit.range.end,
                    }
                };
                return bits(self.line, size).into_iter().map(piece).collect();
            }
            Set::Prose(p, laid, line, revealed, set) => (p, laid, line, revealed, set),
        };
        let left = i64::from(self.x) << 6;
        let px = |at: i64| ((left + at + 32) >> 6) as i32;
        let words = p.words().len();
        let pieces = laid.pieces(line).iter();
        let pieces = pieces.filter(|piece| piece.range.start < words);
        pieces
            .map(|piece| {
                let run = &p.runs[piece.run];
                let x = px(piece.x);
                Piece {
                    range: piece.range.clone(),
                    x,
                    width: (px(piece.x + piece.width) - x) as u32,
                    face: run.face(set),
                    mono: run.style.code.then_some(CODE),
                    whole: run.icon.is_some() || p.text[piece.range.clone()] == *"\t",
                    covered: run.style.spoiler.is_some_and(|n| !revealed[n]),
                }
            })
            .collect()
    }
    /// The place on this line nearest to `x`.
    fn find(&self, x: i32, column: u32) -> Found {
        let pieces = self.pieces();
        let near = |p: &&Piece| (p.x - x).max(x - (p.x + p.width as i32 - 1)).max(0);
        let Some(p) = pieces.iter().min_by_key(near) else {
            return Found {
                at: At::new(self.block, self.start),
                under: if (0..column as i32).contains(&x) {
                    Under::Line
                } else {
                    Under::Beside
                },
            };
        };
        let on = near(&p) == 0;
        let inside = (x - p.x).clamp(0, p.width as i32) as u32;
        let byte = if p.whole || p.covered {
            if 2 * inside < p.width {
                p.range.start
            } else {
                p.range.end
            }
        } else {
            let value = &self.line[p.range.start - self.start..p.range.end - self.start];
            p.range.start
                + match p.mono {
                    Some(size) => mono::caret_at(value, size, inside),
                    None => p.face.caret_at(value, inside),
                }
        };
        let end = self.start + self.line.len();
        let past = !on && x > p.x && byte == end;
        Found {
            at: At::new(self.block, if past { self.past() } else { byte }),
            under: match on {
                true if p.covered => Under::Covered,
                true => Under::Letters,
                false if (0..column as i32).contains(&x) => Under::Line,
                false => Under::Beside,
            },
        }
    }
}

/// A painted line, as the arrow keys go over it.
pub(crate) struct Span {
    pub from: At,
    /// Past its last letter.
    pub to: At,
    /// A line of the text starts with it, and does not only go on.
    pub begins: bool,
    pub y: i32,
    pub height: u32,
}
impl Strip<'_> {
    pub(crate) fn span(&self) -> Span {
        Span {
            from: At::new(self.block, self.start),
            to: At::new(self.block, self.start + self.line.len()),
            begins: self.start == 0 || self.text[..self.start].ends_with('\n'),
            y: self.y,
            height: self.height,
        }
    }
    /// How far along the line the place at `byte` is.
    pub(crate) fn along(&self, byte: usize) -> i32 {
        let pieces = self.pieces();
        let on = pieces.iter().find(|p| p.range.contains(&byte));
        let Some(p) = on.or_else(|| pieces.iter().rfind(|p| p.range.end <= byte)) else {
            return self.x;
        };
        let value = &self.line[p.range.start - self.start..p.range.end - self.start];
        let byte = byte.min(p.range.end) - p.range.start;
        let past = match p.mono {
            _ if p.whole || p.covered => u32::from(byte > 0) * p.width,
            Some(size) => mono::width(&value[..byte], size),
            None => p.face.caret_x(value, byte),
        };
        p.x + past as i32
    }
    /// The place nearest to `x` that is this line's and not the next one's,
    /// which may begin where this one ends.
    pub(crate) fn at_along(&self, x: i32) -> At {
        let end = self.start + self.line.len();
        let next = self.text[end..].chars().next();
        let last = match self.line.grapheme_indices(true).next_back() {
            Some((i, _)) if next.is_some_and(|c| !matches!(c, ' ' | '\n' | '\r')) => self.start + i,
            _ => end,
        };
        At::new(self.block, self.find(x, 0).at.byte.min(last))
    }
}

/// Words that can be selected, block by block.
pub(crate) trait Worded {
    /// Whether the blocks are paragraphs of a page, which Chrome copies with
    /// an empty line between them.
    const APART: bool;
    /// The shown text of block `n`, and what it is set from unless it is
    /// plain or code.
    fn block(&self, n: usize) -> Option<(&str, Option<&Prose>)>;
    /// Which of the spoilers are uncovered.
    fn revealed(&self) -> &[bool] {
        &[]
    }
    /// The shown text of each block, in order.
    fn blocks(&self) -> impl Iterator<Item = &str> {
        (0..).map_while(|n| Some(self.block(n)?.0))
    }
    /// Tells the shown words from any others that may stand here later.
    fn words_stamp(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        for (text, prose) in (0..).map_while(|n| self.block(n)) {
            text.hash(&mut hash);
            let runs = prose.into_iter().flat_map(|p| &p.runs);
            let names = runs.filter_map(|run| run.icon.as_ref());
            names.for_each(|(_, name)| name.hash(&mut hash));
        }
        hash.finish()
    }
    /// The place after the last letter.
    fn words_end(&self) -> At {
        let last = self.blocks().enumerate().last();
        last.map_or(At::default(), |(block, text)| At::new(block, text.len()))
    }
    /// The word, the gap or the mark at `at`, as a double click takes it.
    /// None at the end of the words.
    fn word_round(&self, at: At) -> Option<Range<At>> {
        let (text, prose) = self.block(at.block)?;
        let rest = &text[at.byte..];
        let place = |byte| At::new(at.block, byte);
        let Some(next) = rest.chars().next() else {
            let after = At::new(at.block + 1, 0);
            return (self.words_end() != at).then_some(at..after);
        };
        if next == '\n' {
            return Some(at..place(at.byte + 1));
        }
        // Words don't reach over a line, a server emoji or what is covered.
        let mut from = text[..at.byte].rfind('\n').map_or(0, |i| i + 1);
        let mut to = rest.find('\n').map_or(text.len(), |i| at.byte + i);
        let revealed = self.revealed();
        for run in prose.into_iter().flat_map(|p| &p.runs) {
            let covered = run.style.spoiler.is_some_and(|n| !revealed[n]);
            if run.icon.is_none() && !covered {
                continue;
            }
            if run.range.contains(&at.byte) {
                return Some(place(run.range.start)..place(run.range.end));
            }
            if run.range.end <= at.byte {
                from = from.max(run.range.end)
            } else {
                to = to.min(run.range.start)
            }
        }
        let word = word_at(&text[from..to], at.byte - from);
        Some(place(from + word.start)..place(from + word.end))
    }
    /// The last word, gap or mark.
    fn last_word(&self) -> Option<Range<At>> {
        let end = self.words_end();
        let (text, _) = self.block(end.block)?;
        let (byte, _) = text.char_indices().next_back()?;
        self.word_round(At::new(end.block, byte))
    }
    /// The bytes that are selected whole or not at all: server emoji, and
    /// what is covered.
    fn wholes(&self, prose: Option<&Prose>) -> Vec<Range<usize>> {
        let revealed = self.revealed();
        let mut all: Vec<Range<usize>> = vec![];
        let mut last = None;
        for run in prose.into_iter().flat_map(|p| &p.runs) {
            let covered = run.style.spoiler.filter(|&n| !revealed[n]);
            match all.last_mut() {
                // A spoiler in several styles is one all the same.
                Some(whole) if covered.is_some() && covered == last => whole.end = run.range.end,
                _ if covered.is_some() || run.icon.is_some() => all.push(run.range.clone()),
                _ => {}
            }
            last = covered;
        }
        all
    }
    /// The place a letter after `at`, or before it if `back`. With a `system`
    /// it is the stop a word further, as that system has them. None past the
    /// words' ends.
    fn place_beside(&self, at: At, back: bool, word: Option<System>) -> Option<At> {
        let (text, prose) = self.block(at.block)?;
        if at.byte == if back { 0 } else { text.len() } {
            let block = match back {
                true => at.block.checked_sub(1)?,
                false => at.block + 1,
            };
            let (text, _) = self.block(block)?;
            let edge = At::new(block, if back { text.len() } else { 0 });
            let further = word.filter(|&system| back || system != System::Windows);
            let further = further.and_then(|_| self.place_beside(edge, back, word));
            return Some(further.unwrap_or(edge));
        }
        let (before, after) = text.split_at(at.byte);
        let byte = match word {
            Some(_) if back => word_before(text, at.byte),
            Some(system) => word_after(text, at.byte, system),
            None if back => before.grapheme_indices(true).next_back()?.0,
            None => at.byte + after.graphemes(true).next()?.len(),
        };
        let mut wholes = self.wholes(prose).into_iter();
        let whole = wholes.find(|w| w.start < byte && byte < w.end);
        let byte = whole.map_or(byte, |w| if back { w.start } else { w.end });
        Some(At::new(at.block, byte))
    }
    /// The line at `at`, as a triple click takes it: with the break after it,
    /// unless it ends the words.
    fn line_round(&self, at: At) -> Range<At> {
        let text = self.block(at.block).map_or("", |(text, _)| text);
        let from = text[..at.byte].rfind('\n').map_or(0, |i| i + 1);
        let end = At::new(at.block, text.len());
        let to = match text[at.byte..].find('\n') {
            Some(i) => At::new(at.block, at.byte + i + 1),
            None if self.words_end() == end => end,
            None => At::new(at.block + 1, 0),
        };
        At::new(at.block, from)..to
    }
    /// Adds the selected words to `out` as Chrome copies them: a server
    /// emoji by its name, nothing of a covered spoiler, a line for each
    /// block. The blank lines of code stay, which Chrome loses.
    fn picked_words(&self, part: Part, out: &mut String) {
        let from = out.len();
        // Nothing stands before the break that a selection starts with.
        let next = |out: &mut String| {
            let apart = Self::APART && out.len() > from;
            out.push_str(if apart { "\n\n" } else { "\n" })
        };
        let revealed = self.revealed();
        let mut first = true;
        for (n, (text, prose)) in (0..).map_while(|n| Some((n, self.block(n)?))) {
            let Some((bytes, _)) = part.within(n, text.len()) else {
                // A selection that ends where a block starts has its break.
                if !first && part.to == Some(At::new(n, 0)) {
                    next(out);
                }
                continue;
            };
            if !std::mem::take(&mut first) {
                next(out);
            }
            let Some(p) = prose else {
                push_shown(&text[bytes], out);
                continue;
            };
            for run in &p.runs {
                let range = run.range.start.max(bytes.start)..run.range.end.min(bytes.end);
                if range.is_empty() || run.style.spoiler.is_some_and(|n| !revealed[n]) {
                    continue;
                }
                match &run.icon {
                    Some((_, name)) => out.extend([":", name, ":"]),
                    None => push_shown(&p.text[range], out),
                }
            }
        }
    }
}
impl Worded for Row {
    const APART: bool = false;
    fn block(&self, n: usize) -> Option<(&str, Option<&Prose>)> {
        let Some(rich) = &self.rich else {
            let plain = n == 0 && !self.body.is_empty();
            return plain.then_some((self.body.as_str(), None));
        };
        Some(match rich.blocks.get(n)? {
            Block::Text(p) => (p.words(), Some(p)),
            Block::Code { source, .. } => (source.as_str(), None),
        })
    }
    fn revealed(&self) -> &[bool] {
        match &self.rich {
            Some(rich) => &rich.revealed,
            None => &[],
        }
    }
}
impl Row {
    /// Whether any words of the message can be selected: a message being
    /// rewritten and a picture alone have none.
    pub(crate) fn has_words(&self) -> bool {
        self.edit.is_none() && self.blocks().next().is_some()
    }
    /// The painted lines of the words laid out from `y` = 0, from the top,
    /// until `visit` has had enough.
    pub(crate) fn strips(&self, column: u32, style: Type, mut visit: impl FnMut(Strip) -> bool) {
        let (mut y, mut rest) = (0, 0);
        let face = style.face();
        let set = Setting::of(style, column);
        // What is folded away has no lines, and the button under the rest
        // belongs to the last one.
        let folded = |n: usize, all: Tall, at: (i32, i32)| {
            let fold = Fold::of(set, style, all);
            let open = self.unfolded(n);
            let cut = fold.as_ref().filter(|_| !open).map(Fold::cut);
            let end = fold.map_or_else(|| past(at, all), |fold| (at.0 + fold.end(open), at.1));
            (cut.unwrap_or(i32::MAX), end)
        };
        let Some(rich) = &self.rich else {
            let lines: Vec<_> = face.wrap(&self.body, column).collect();
            let all = Tall::parts(lines.len() as u32 * style.leading);
            let (cut, _) = folded(0, all, (0, 0));
            for (n, line) in (0..).zip(lines) {
                let top = style.lines(n);
                if top as i32 >= cut {
                    return;
                }
                let strip = Strip {
                    block: 0,
                    y: top as i32,
                    height: style.lines(n + 1) - top,
                    x: 0,
                    text: &self.body,
                    start: line.as_ptr() as usize - self.body.as_ptr() as usize,
                    line,
                    set: Set::Plain(face),
                };
                if !visit(strip) {
                    return;
                }
            }
            return;
        };
        for (n, block) in rich.blocks.iter().enumerate() {
            match block {
                Block::Text(p) => {
                    let laid = p.laid(set);
                    let (cut, end) = folded(n, laid.tall, (y, rest));
                    for line in laid.lines.iter().take_while(|line| line.y < cut) {
                        let top = y + line.y;
                        let strip = Strip::of(n, top, p, &laid, line, &rich.revealed, &set);
                        if !visit(strip) {
                            return;
                        }
                    }
                    (y, rest) = end;
                }
                Block::Code {
                    lang,
                    source,
                    listing,
                } => {
                    let plan = listing.plan(lang, source, (0, y), (column, style));
                    let start = plan.start();
                    for i in listing.shown(&plan, source) {
                        let (top, height) = plan.row(i);
                        let line = listing.line(source, i);
                        let strip = Strip {
                            block: n,
                            y: top,
                            height,
                            x: px(start),
                            text: source,
                            start: line.start,
                            line: &source[line],
                            set: Set::Code(plan.size(), start),
                        };
                        if !visit(strip) {
                            return;
                        }
                    }
                    y = plan.frame.y + plan.frame.height as i32;
                }
            }
        }
    }
    /// The place nearest to `at`, counted from where the words start.
    pub(crate) fn place_at(&self, column: u32, style: Type, at: (i32, i32)) -> Option<Found> {
        if !self.has_words() {
            return None;
        }
        nearest(at, column, self.words_end(), |visit| {
            self.strips(column, style, visit)
        })
    }
}
/// The place nearest to `(x, y)` on the lines that `strips` walks, which end
/// at `end`. Over them it is the first place and under them the last.
pub(super) fn nearest(
    (x, y): (i32, i32),
    column: u32,
    end: At,
    strips: impl FnOnce(&mut dyn FnMut(Strip) -> bool),
) -> Option<Found> {
    let beside = |at| Found {
        at,
        under: Under::Beside,
    };
    if y < 0 {
        return Some(beside(At::default()));
    }
    let mut found = None;
    let (mut near, mut bottom) = (i32::MAX, 0);
    strips(&mut |strip| {
        // A code block's head and foot belong to its nearest line.
        bottom = strip.y + strip.height as i32;
        let away = (strip.y - y).max(y - bottom + 1).max(0);
        if away < near {
            near = away;
            let place = strip.find(x, column);
            let under = if away == 0 {
                place.under
            } else {
                Under::Beside
            };
            found = Some(Found { under, ..place });
        }
        away > 0
    });
    if y >= bottom {
        return Some(beside(end));
    }
    found
}
/// Chrome copies a non-breaking space as a space.
fn push_shown(text: &str, out: &mut String) {
    out.extend(text.chars().map(|c| if c == '\u{a0}' { ' ' } else { c }));
}
