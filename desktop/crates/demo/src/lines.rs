//! Text and boxes that do not stand on whole pixels: the web's line heights
//! are fractions of one, and a page's parts add up before any is rounded.
//! Heights and places down the page are in hundredths of a pixel here.
use stellarr_ui::paint::Rect;
use stellarr_ui::text::{Face, LineBox};

/// The pixel a browser snaps a place to.
pub(crate) const fn px(at: i32) -> i32 {
    (at + 50).div_euclid(100)
}
/// How tall a box is painted that starts at `top`: from pixel to pixel, so
/// the same box may take one more further down.
pub(crate) const fn tall(top: i32, height: i32) -> u32 {
    (px(top + height) - px(top)) as u32
}
/// The line for text of `size` px whose line box starts at `top` down the
/// page and is `line` tall.
pub(crate) const fn text_y(size: u32, top: i32, line: i32) -> LineBox {
    LineBox::below(size, line as u32, 0, top)
}

/// A box between the pixels, all four of its sides in hundredths of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Exact {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) w: i32,
    pub(crate) h: i32,
}
impl From<Rect> for Exact {
    fn from(r: Rect) -> Self {
        let [x, y] = [r.x, r.y].map(|at| 100 * at);
        let [w, h] = [r.width, r.height].map(|size| 100 * size as i32);
        Self { x, y, w, h }
    }
}
impl Exact {
    /// The pixels a browser snaps its sides to.
    pub(crate) const fn rect(self) -> Rect {
        let Self { x, y, w, h } = self;
        Rect::new(px(x), px(y), tall(x, w), tall(y, h))
    }
    /// The line in its middle for text of `size` px at the body's
    /// line-height.
    pub(crate) const fn line(self, size: u32) -> LineBox {
        let line = 160 * size as i32;
        text_y(size, self.y + (self.h - line) / 2, line)
    }
    /// Where the pen stands, in 64ths of a pixel, for text in its middle.
    pub(crate) fn amid(self, face: Face, text: &str) -> i64 {
        let middle = 32 * i64::from(2 * self.x + self.w) / 100;
        middle - face.run_advance(text) as i64 / 2
    }
}

fn greedy(face: Face, text: &str, width: u32) -> Vec<&str> {
    face.wrap_strictly(text, width).collect()
}
/// The least whole width that takes `text` on one line.
fn wide(face: Face, text: &str) -> u32 {
    face.run_advance(text).div_ceil(64) as u32
}
/// `text-wrap: balance`: the narrowest lines that are no more than the text
/// needs anyway.
pub(crate) fn balance(face: Face, text: &str, width: u32) -> Vec<&str> {
    let lines = greedy(face, text, width);
    if lines.len() < 2 || lines.len() > 6 {
        return lines;
    }
    let (mut low, mut high) = (width / lines.len() as u32 / 2, width);
    while low + 1 < high {
        let middle = (low + high) / 2;
        // A word wider than the line would be cut in two, which never helps.
        if fits(face, text, middle) && greedy(face, text, middle).len() <= lines.len() {
            high = middle
        } else {
            low = middle
        }
    }
    greedy(face, text, high)
}
fn fits(face: Face, text: &str, width: u32) -> bool {
    text.split([' ', '\n', '\r'])
        .all(|word| wide(face, word) <= width)
}
/// `text-wrap: pretty`: as the lines fill, unless that leaves one word alone
/// on the last. Then the lines before it are as evenly full as they can be
/// with at least two words there.
pub(crate) fn pretty(face: Face, text: &str, width: u32) -> Vec<&str> {
    let mut lines = greedy(face, text, width);
    let Some(last) = lines.last().filter(|last| !last.trim().contains(' ')) else {
        return lines;
    };
    let at = |part: &str| part.as_ptr() as usize - text.as_ptr() as usize;
    // The paragraph that ends there. The ones before it stay as they are.
    let start = text[..at(last)].rfind(['\n', '\r']).map_or(0, |i| i + 1);
    let first = lines.partition_point(|line| at(line) < start);
    let count = lines.len() - first;
    if let Some(mut even) = evenly(face, &text[start..], width, count) {
        lines.truncate(first);
        lines.append(&mut even);
    }
    lines
}
/// `text` on `count` lines with two words or more on the last, and the sum of
/// the squares of what the other lines leave free as small as it can be.
fn evenly(face: Face, text: &str, width: u32, count: usize) -> Option<Vec<&str>> {
    let at = |part: &str| part.as_ptr() as usize - text.as_ptr() as usize;
    // A space that does not break keeps its words together.
    let words: Vec<&str> = text.split(' ').filter(|word| !word.is_empty()).collect();
    let line = |from: usize, to: usize| {
        let end = words[to - 1];
        &text[at(words[from])..at(end) + end.len()]
    };
    // The cheapest way to have each number of words on the lines so far, with
    // where its last line starts.
    let mut ways = vec![vec![None; words.len() + 1]];
    ways[0][0] = Some((0_u64, 0));
    for _ in 1..count {
        let mut next = vec![None; words.len() + 1];
        for (from, way) in ways[ways.len() - 1].iter().enumerate() {
            let Some((cost, _)) = *way else { continue };
            for (to, best) in next.iter_mut().enumerate().skip(from + 1) {
                let Some(free) = width.checked_sub(wide(face, line(from, to))) else {
                    break;
                };
                let cost = cost + u64::from(free).pow(2);
                if best.is_none_or(|(least, _)| cost < least) {
                    *best = Some((cost, from));
                }
            }
        }
        ways.push(next);
    }
    let ends = (0..words.len().saturating_sub(1)).filter_map(|from| {
        let (cost, _) = ways[count - 1][from]?;
        (wide(face, line(from, words.len())) <= width).then_some((cost, from))
    });
    let mut from = ends.min()?.1;
    let mut lines = vec![line(from, words.len())];
    for row in (1..count).rev() {
        let to = from;
        from = ways[row][to]?.1;
        lines.push(line(from, to));
    }
    lines.reverse();
    Some(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACE: Face = Face::new(15, 400);

    #[test]
    fn a_last_word_alone_takes_one_from_the_line_before() {
        let text = "Serwer nie wykonał tej operacji. Spróbuj ponownie.";
        let width = FACE.width("Serwer nie wykonał tej operacji. Spróbuj") + 2;
        assert_eq!(FACE.wrap(text, width).last(), Some("ponownie."));
        assert_eq!(
            pretty(FACE, text, width),
            ["Serwer nie wykonał tej operacji.", "Spróbuj ponownie."]
        );
        // Two words may stand there, however short they are.
        let text = "Inne sesje tego konta zostały wylogowane. Zaloguj się nowym hasłem.";
        assert_eq!(
            pretty(FACE, text, 392),
            [
                "Inne sesje tego konta zostały wylogowane. Zaloguj się",
                "nowym hasłem."
            ]
        );
        // The lines before the last two move as well, as Chrome sets them.
        let text = "wylogowane hasła link serwerze zmiany o zapisaniu tego w zostały \
                    Inne o inne się niego wysłaliśmy a niego wylogowane.";
        assert_eq!(
            pretty(FACE, text, 392),
            [
                "wylogowane hasła link serwerze zmiany o zapisaniu",
                "tego w zostały Inne o inne się niego wysłaliśmy a",
                "niego wylogowane."
            ]
        );
        // A paragraph's own short last line is left alone.
        let two = "Serwer nie wykonał tej operacji.\nTak.";
        assert_eq!(pretty(FACE, two, width).last(), Some(&"Tak."));
        // One word to a line has none to give.
        let width = FACE.width("Serwer") + 2;
        assert_eq!(pretty(FACE, "Serwer a", width), ["Serwer", "a"]);
    }
    #[test]
    fn balanced_lines_are_as_many_and_even() {
        let text = "Zabezpiecz konto drugim krokiem";
        let width = FACE.width("Zabezpiecz konto drugim") + 2;
        assert_eq!(FACE.wrap(text, width).last(), Some("krokiem"));
        assert_eq!(
            balance(FACE, text, width),
            ["Zabezpiecz konto", "drugim krokiem"]
        );
        // A long word is not cut to even the lines out.
        let text = "Wiederherstellungscode ja";
        let width = FACE.width("Wiederherstellungscode") + 2;
        assert_eq!(balance(FACE, text, width), ["Wiederherstellungscode", "ja"]);
    }
    /// Chrome breaks what is wider than its room by any part of a pixel.
    #[test]
    fn a_line_a_hair_too_wide_is_broken() {
        let face = Face::regular(14);
        let foot = "Nie masz konta? Na serwer Stellarr dołącza się z\u{a0}zaproszenia.";
        assert_eq!(face.width(foot), 380);
        assert_eq!([380, 381].map(|w| pretty(face, foot, w).len()), [2, 1]);
    }
    #[test]
    fn boxes_end_where_the_next_begins() {
        // 85.2 px in the middle of 520: from 217.4 to 302.6.
        let top = (52_000 - 8520) / 2;
        assert_eq!((px(top), tall(top, 8520)), (217, 86));
        assert_eq!(tall(0, 8520), 85);
        assert_eq!((px(-50), px(-51)), (0, -1));
    }
}
