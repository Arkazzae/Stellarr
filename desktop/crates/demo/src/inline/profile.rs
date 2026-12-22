use super::*;
use crate::appearance::rows::{Words, px, snap};
use stellarr_client::chat_ops::safe_link;

// ProfileBio consumes a single level of markup. Status accepts emoji only.
/// What someone says of themselves on their card: the status and the bio.
pub(crate) struct Profile {
    parts: Vec<Part>,
    column: u32,
}
struct Part {
    words: Prose,
    set: Words,
    /// The space over it.
    above: i32,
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
        && url(href)
        && let Some(m) = href.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | ')'))
        && href[m..].starts_with(')')
    {
        return Some((&rest[..n], st, Some(safe_link(&href[..m])?), n + m + 4));
    }
    if url(t) {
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
/// `.mp-status` and `.mp-bio`.
const STATUS: Words = Words::new(14, 550, 150, INK);
const BIO: Words = Words::new(14, 400, 150, BODY);

impl Profile {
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
            let text = &text[..text.floor_char_boundary(4096)];
            let mut p = Prose::default();
            let mut start = 0;
            if bio {
                for (j, _) in text.match_indices(['*', '[', 'h']) {
                    if j >= start
                        && let Some((label, style, href, n)) = token(&text[j..])
                    {
                        p.push(&text[start..j], Style::default(), None);
                        p.push(label, style, href);
                        start = j + n;
                    }
                }
            }
            p.push(&text[start..], Style::default(), None);
            p.replace_emoji(icons, bio);
            parts.push(Part {
                words: p,
                set: if bio { BIO } else { STATUS },
                above: if parts.is_empty() { 8 } else { 4 },
            });
        }
        Self { parts, column }
    }
    /// Set as `how` in a box that has its own space over the words.
    pub(crate) fn boxed(mut self, how: Words) -> Self {
        for part in &mut self.parts {
            part.set = how;
            part.above = 0;
        }
        self
    }
    /// In 64ths of a pixel, with the space over each part.
    pub(crate) fn tall(&self) -> i32 {
        let tall = |p: &Part| {
            let lines = p.words.lines(p.set.face(), self.column).count();
            px(p.above) + p.set.line() * lines as i32
        };
        self.parts.iter().map(tall).sum()
    }
    pub(crate) fn height(&self) -> u32 {
        snap(self.tall()) as u32
    }
    /// Every run of every line, in the order it is read: the run, where it
    /// lies, its text and its face with the pen's place in 64ths.
    fn runs(&self, x: i32, y: i32, mut each: impl FnMut(&Part, &Run, Rect, &str, (Face, i64))) {
        let mut y = px(y);
        for part in &self.parts {
            y += px(part.above);
            let (p, set) = (&part.words, part.set);
            let high = snap(set.line()) as u32;
            for line in p.lines(set.face(), self.column) {
                let from = line.as_ptr() as usize - p.text.as_ptr() as usize;
                let mut pen = i64::from(x) << 6;
                let mut segment = |range: Range<usize>, rtl: bool| {
                    let first = p.runs.partition_point(|r| r.range.end <= range.start);
                    let last = p.runs.partition_point(|r| r.range.start < range.end);
                    let mut put = |run: &Run| {
                        let start = run.range.start.max(range.start);
                        let value = &p.text[start..run.range.end.min(range.end)];
                        let face = if run.style.strong {
                            Face::new(set.face().size(), 650)
                        } else {
                            set.face()
                        };
                        let after = pen + face.run_advance(value) as i64;
                        let left = ((pen + 32) >> 6) as i32;
                        let wide = ((after + 32) >> 6) as i32 - left;
                        let r = Rect::new(left, snap(y), wide.max(0) as u32, high);
                        each(part, run, r, value, (face, pen));
                        pen = after;
                    };
                    let runs = &p.runs[first..last];
                    if rtl {
                        runs.iter().rev().for_each(&mut put);
                    } else {
                        runs.iter().for_each(&mut put);
                    }
                };
                if p.runs.len() > 1 && stellarr_ui::text::bidi::directional(line) {
                    for (r, rtl) in stellarr_ui::text::bidi::visual_runs(line, set.face().size()) {
                        segment(from + r.start..from + r.end, rtl);
                    }
                } else if !line.is_empty() {
                    segment(from..from + line.len(), false);
                }
                y += set.line();
            }
        }
    }
    pub(crate) fn paint(&self, s: &mut Surface, x: i32, y: i32) {
        self.runs(x, y, |part, run, r, value, (face, pen)| {
            if let Some((icon, _)) = &run.icon {
                return images::paint_icon(s, icon, r);
            }
            let over = part.set.at(px(r.y));
            let baseline = over + stellarr_ui::text::baseline(face.size());
            let ink = match (&run.href, run.style.strong) {
                (Some(_), _) => LILAC,
                (_, true) => INK,
                _ => part.set.color(),
            };
            if run.style.italic {
                // Four bands of 6 px down to 8 under the baseline.
                let top = baseline - 16;
                for j in 0..4 {
                    let band = Rect::new(r.x - 2, top + j * 6, r.width + 6, 6);
                    s.with_clip(band, |s| {
                        let lean = 64 * (2 - i64::from(j));
                        face.draw_run(s, pen + lean, over, value, ink)
                    });
                }
            } else {
                face.draw_run(s, pen, over, value, ink)
            }
            if run.href.is_some() {
                // `text-underline-offset: 2px`.
                s.fill(Rect::new(r.x, baseline + 2, r.width, 1), ink);
            }
        });
    }
    /// Where the links lie, a rectangle for each line of one, and which one
    /// of them it is.
    pub(crate) fn links(&self, x: i32, y: i32) -> Vec<(Rect, usize, String)> {
        let mut links: Vec<(Rect, usize, String)> = vec![];
        let mut last: *const Run = std::ptr::null();
        self.runs(x, y, |_, run, r, _, _| {
            let Some(href) = &run.href else { return };
            let n = links.last().map_or(0, |(_, n, _)| *n);
            let more = !links.is_empty() && !std::ptr::eq(last, run);
            last = run;
            links.push((r, n + usize::from(more), href.clone()));
        });
        links
    }
}
