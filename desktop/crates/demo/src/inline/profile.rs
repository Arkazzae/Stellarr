//! What someone says of themselves, on their card and in the settings that
//! show it.
use super::layout::Set;
use super::select::{Found, Strip, Under, Worded, nearest};
use super::*;
use crate::appearance::rows::{Words, px, snap};
use stellarr_ui::text::baseline;

// ProfileBio consumes a single level of markup. Status accepts emoji only.
/// What someone says of themselves on their card: the status and the bio.
pub(crate) struct Profile {
    parts: Vec<Part>,
    column: u32,
}
struct Part {
    words: Prose,
    how: Words,
    /// The space over it.
    above: i32,
}
/// A link of the bio: its place among them, where it leads and the words
/// that lead there.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Leads {
    pub n: usize,
    pub url: String,
    pub shown: String,
}
fn address(text: &str) -> bool {
    text.starts_with("https://") || text.starts_with("http://")
}
fn token(t: &str) -> Option<(&str, Style, Option<String>, usize)> {
    let mut st = Style::default();
    if t.starts_with('*') {
        for mark in ["**", "*"] {
            if let Some(body) = t.strip_prefix(mark)
                && let Some(n) = body.find(['*', '\n'])
                && n > 0
                && body[n..].starts_with(mark)
            {
                st.strong = mark == "**";
                st.italic = !st.strong;
                return Some((&body[..n], st, None, n + 2 * mark.len()));
            }
        }
    }
    if let Some(rest) = t.strip_prefix('[')
        && let Some(n) = rest.find([']', '\n'])
        && n > 0
        && let Some(href) = rest[n..].strip_prefix("](")
        && address(href)
        && let Some(m) = href.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | ')'))
        && href[m..].starts_with(')')
    {
        return Some((&rest[..n], st, Some(safe_link(&href[..m])?), n + m + 4));
    }
    if address(t) {
        let raw = t
            .split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '\u{60}'))
            .next()?;
        let mut parens = raw
            .matches(')')
            .count()
            .saturating_sub(raw.matches('(').count());
        let mut squares = raw
            .matches(']')
            .count()
            .saturating_sub(raw.matches('[').count());
        let link = raw.trim_end_matches(|c| match c {
            ')' if parens > 0 => {
                parens -= 1;
                true
            }
            ']' if squares > 0 => {
                squares -= 1;
                true
            }
            '.' | ',' | ';' | ':' | '!' | '?' | '…' => true,
            _ => false,
        });
        return Some((link, st, Some(safe_link(link)?), link.len()));
    }
    None
}
/// `text` as `white-space: pre-line` shows it: spaces side by side are one,
/// and those round a line break none.
fn collapsed(text: &str) -> String {
    let lines = text.lines().map(|line| {
        let words = line.split([' ', '\t']).filter(|word| !word.is_empty());
        words.collect::<Vec<_>>().join(" ")
    });
    lines.collect::<Vec<_>>().join("\n")
}
/// `.mp-status` and `.mp-bio`.
const STATUS: Words = Words::new(14, 550, 150, INK);
const BIO: Words = Words::new(14, 400, 150, BODY);

impl Part {
    fn set(&self, column: u32) -> Set {
        let face = self.how.face();
        Set {
            face,
            strong: 650,
            em: i64::from(face.size()) << 6,
            picture: [1300, 60, 280],
            leading: self.how.line() as u32,
            base: self.how.at(0).top(face.size(), 1.) + baseline(face.size()),
            column,
        }
    }
    /// Where line `i` stands under `top`, in whole pixels.
    fn line_top(&self, top: i32, i: usize) -> i32 {
        snap(top + self.how.line() * i as i32)
    }
    /// In 64ths of a pixel, as all heights here.
    fn tall(&self, column: u32) -> i32 {
        self.how.line() * self.words.laid(self.set(column)).lines.len() as i32
    }
    fn canvas<'a>(&self, x: i32, column: u32) -> Canvas<'a> {
        let mut canvas = Canvas::set_in(x, 0, self.set(column), Type::default());
        canvas.ink = self.how.color();
        canvas.underlines = true;
        canvas
    }
    /// Takes `canvas` along its lines, from `top` down.
    fn walk(&self, canvas: &mut Canvas, column: u32, top: i32) {
        let laid = self.words.laid(self.set(column));
        for (i, line) in laid.lines.iter().enumerate() {
            canvas.y = self.line_top(top, i) - line.y;
            canvas.line(&self.words, &laid, line, &[]);
        }
    }
}
impl Worded for Profile {
    const APART: bool = true;
    fn block(&self, n: usize) -> Option<(&str, Option<&Prose>)> {
        let words = &self.parts.get(n)?.words;
        Some((words.words(), Some(words)))
    }
}
impl Profile {
    /// Plain words of the app's own, each set as a status.
    pub(crate) fn notes(column: u32, notes: &[&str]) -> Self {
        let part = |text: &&str| {
            let mut words = Prose::default();
            words.push(text, Style::default(), None);
            Part {
                words,
                how: STATUS,
                above: 8,
            }
        };
        let parts = notes.iter().map(part).collect();
        Self { parts, column }
    }
    pub(crate) fn new(
        column: u32,
        icons: &Catalog,
        status: Option<&str>,
        bio: Option<&str>,
    ) -> Self {
        let mut parts: Vec<Part> = vec![];
        for (text, bio) in [(status, false), (bio, true)] {
            let Some(text) = text.filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            let text = &collapsed(&text[..text.floor_char_boundary(4096)]);
            let mut p = Prose::default();
            let plain = |p: &mut Prose, text: &str| {
                let nodes = nodes::with_emoji(text, icons);
                p.write(nodes, Style::default(), &mut vec![]);
            };
            let mut start = 0;
            if bio {
                for (j, _) in text.match_indices(['*', '[', 'h']) {
                    if j >= start
                        && let Some((label, style, href, n)) = token(&text[j..])
                    {
                        plain(&mut p, &text[start..j]);
                        p.push(label, style, href);
                        start = j + n;
                    }
                }
            }
            plain(&mut p, &text[start..]);
            parts.push(Part {
                words: p,
                how: if bio { BIO } else { STATUS },
                above: if parts.is_empty() { 8 } else { 4 },
            });
        }
        Self { parts, column }
    }
    /// Set as `how` in a box that has its own space over the words.
    pub(crate) fn boxed(mut self, how: Words) -> Self {
        for part in &mut self.parts {
            part.how = how;
            part.above = 0;
        }
        self
    }
    /// In 64ths of a pixel, with the space over each part.
    pub(crate) fn tall(&self) -> i32 {
        let tall = |p: &Part| px(p.above) + p.tall(self.column);
        self.parts.iter().map(tall).sum()
    }
    pub(crate) fn height(&self) -> u32 {
        snap(self.tall()) as u32
    }
    /// Each part and its top in 64ths, from `y` down.
    fn tops(&self, y: i32) -> impl Iterator<Item = (&Part, i32)> {
        let mut end = px(y);
        self.parts.iter().map(move |part| {
            let top = end + px(part.above);
            end = top + part.tall(self.column);
            (part, top)
        })
    }
    pub(crate) fn paint(&self, s: &mut Surface, x: i32, y: i32) {
        self.paint_picked(s, x, y, None)
    }
    /// Paints the words with `picked` of them selected.
    pub(crate) fn paint_picked(
        &self,
        s: &mut Surface,
        x: i32,
        y: i32,
        picked: Option<crate::select::Part>,
    ) {
        for (n, (part, top)) in self.tops(y).enumerate() {
            let mut canvas = part.canvas(x, self.column);
            canvas.surface = Some(&mut *s);
            canvas.block = n;
            canvas.part = picked;
            part.walk(&mut canvas, self.column, top);
        }
    }
    /// The painted lines, from the top, until `visit` has had enough.
    pub(crate) fn strips(&self, visit: &mut dyn FnMut(Strip) -> bool) {
        for (n, (part, top)) in self.tops(0).enumerate() {
            let set = part.set(self.column);
            let laid = part.words.laid(set);
            for (i, line) in laid.lines.iter().enumerate() {
                let y = part.line_top(top, i);
                if !visit(Strip::of(n, y, &part.words, &laid, line, &[], &set)) {
                    return;
                }
            }
        }
    }
    /// The place nearest to `at`, counted from the top left corner. The room
    /// over the words and beside them is theirs, as their padding is on web.
    pub(crate) fn place_at(&self, at: (i32, i32)) -> Option<Found> {
        let end = self.words_end();
        let found = nearest(at, self.column, end, |visit| self.strips(visit))?;
        let own = (0..self.height() as i32).contains(&at.1);
        let under = match found.under {
            Under::Beside if own => Under::Line,
            under => under,
        };
        Some(Found { under, ..found })
    }
    /// What each part says and where it starts, from `y` down.
    pub(crate) fn said(&self, y: i32) -> Vec<(i32, String)> {
        let said = |(part, top): (&Part, i32)| {
            let mut said = String::new();
            part.words.speak(&[], &mut said);
            (snap(top), said)
        };
        self.tops(y).map(said).collect()
    }
    /// The links and where they lie, a box for each line of one.
    pub(crate) fn links(&self, x: i32, y: i32) -> Vec<(Rect, Leads)> {
        let mut links = vec![];
        let mut n = 0;
        for (part, top) in self.tops(y) {
            let mut canvas = part.canvas(x, self.column);
            canvas.stops = Some(stops::Laid::default());
            part.walk(&mut canvas, self.column, top);
            let boxes = canvas.stops.unwrap_or_default().boxes;
            for run in &part.words.runs {
                let Some(url) = &run.href else { continue };
                let leads = Leads {
                    n,
                    url: url.clone(),
                    shown: part.words.text[run.range.clone()].to_owned(),
                };
                let own = boxes.iter().filter(|(_, at, _)| *at == run.range.start);
                links.extend(own.map(|&(.., r)| (r, leads.clone())));
                n += 1;
            }
        }
        links
    }
}
