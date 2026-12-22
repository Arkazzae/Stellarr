//! Text and boxes that do not stand on whole pixels: the web's line heights
//! are fractions of one, and a page's parts add up before any is rounded.
//! Heights and places down the page are in hundredths of a pixel here.
use stellarr_ui::paint::Rect;
use stellarr_ui::text::{Face, LineBox, breaks};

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

/// The parts of `text` a line may end after, each with its spaces.
pub(crate) fn words(text: &str) -> impl Iterator<Item = &str> {
    let mut start = 0;
    let ends = breaks(text).chain((!text.is_empty()).then_some(text.len()));
    ends.map(move |end| &text[std::mem::replace(&mut start, end)..end])
}

/// `text-wrap: balance`: as many lines as the text needs anyway, all of them
/// as evenly full as they can be. Longer texts than six lines stay as they
/// fill, and so do those with line breaks of their own. The web's headings
/// have it, which cut no word that is wider than they are.
pub(crate) fn balance(face: Face, text: &str, width: u32) -> Vec<&str> {
    let lines: Vec<&str> = face.wrap_words(text, width).collect();
    if !(2..=6).contains(&lines.len()) || text.contains(['\n', '\r']) {
        return lines;
    }
    evenly(face, text, width, lines.len(), true).unwrap_or(lines)
}
/// `text-wrap: pretty`: as the lines fill, unless that leaves one word alone
/// on the last and less than a third of it full. Then the last four lines
/// are as evenly full as they can be with two words or more on the last,
/// which may stay short itself.
pub(crate) fn pretty(face: Face, text: &str, width: u32) -> Vec<&str> {
    let mut lines: Vec<&str> = face.wrap_strictly(text, width).collect();
    let Some(last) = lines.last() else {
        return lines;
    };
    if breaks(last).next().is_some() || face.run_advance(last) * 3 >= u64::from(width) * 64 {
        return lines;
    }
    let at = |part: &str| part.as_ptr() as usize - text.as_ptr() as usize;
    // The paragraph that ends there. The ones before it stay as they are.
    let start = text[..at(last)].rfind(['\n', '\r']).map_or(0, |i| i + 1);
    let first = lines.partition_point(|line| at(line) < start);
    let first = first.max(lines.len().saturating_sub(4));
    let count = lines.len() - first;
    if let Some(mut even) = evenly(face, &text[at(lines[first])..], width, count, false) {
        lines.truncate(first);
        lines.append(&mut even);
    }
    lines
}
/// `text` on `count` lines with the sum of the squares of what they leave
/// free as small as it can be. Without `all`, the last line leaves what it
/// likes but takes two words or more.
fn evenly(face: Face, text: &str, width: u32, count: usize, all: bool) -> Option<Vec<&str>> {
    // Where a line may start, and the end.
    let mut stops: Vec<usize> = std::iter::once(0).chain(breaks(text)).collect();
    stops.push(text.len());
    let words = stops.len() - 1;
    let line = |from: usize, to: usize| text[stops[from]..stops[to]].trim_matches(' ');
    // In 1/64 px. As in [Face::wrap_strictly], a line takes no part of one
    // more than there is.
    let free = |from: usize, to: usize| {
        let free = i64::from(width) * 64 - face.run_advance(line(from, to)) as i64;
        (free >= 0).then_some(free)
    };
    // The cheapest way to have each number of words on the lines so far, with
    // where its last line starts.
    let mut ways = vec![vec![None; words + 1]];
    ways[0][0] = Some((0, 0));
    for row in 1..=count {
        let last = row == count;
        let mut next = vec![None; words + 1];
        for (from, way) in ways[row - 1].iter().enumerate().take(words) {
            let Some((cost, _)) = *way else { continue };
            // Only a line that ends the text can be the last one.
            let least = if last { words } else { from + 1 };
            for (to, way) in next.iter_mut().enumerate().skip(least) {
                let Some(free) = free(from, to) else { break };
                let cost = if !last || all {
                    cost + free.pow(2)
                } else if to > from + 1 {
                    cost
                } else {
                    continue;
                };
                if way.is_none_or(|(best, _)| cost < best) {
                    *way = Some((cost, from));
                }
            }
        }
        ways.push(next);
    }
    let mut to = words;
    let mut lines = Vec::with_capacity(count);
    for row in (1..=count).rev() {
        let (_, from) = ways[row][to]?;
        lines.push(line(from, to));
        to = from;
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
        // A third of the line is enough for one word.
        let kinds = "E-mail, hasło, logowanie dwuetapowe i dostawcy logowania";
        assert_eq!(
            pretty(FACE, kinds, 180),
            [
                "E-mail, hasło, logowanie",
                "dwuetapowe i dostawcy",
                "logowania"
            ]
        );
        // Only the last four lines move.
        let gifs = "Wyszukiwanie i pokazywanie GIF-ów od dostawcy GIF-ów instancji, gdy \
                    GIF-y są włączone w Integracjach, a przy GIPHY uczestnik go nie wyłączył";
        assert_eq!(
            pretty(FACE, gifs, 194),
            [
                "Wyszukiwanie i pokazywanie",
                "GIF-ów od dostawcy GIF-ów",
                "instancji, gdy GIF-y są",
                "włączone w Integracjach,",
                "a przy GIPHY uczestnik go",
                "nie wyłączył"
            ]
        );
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
        // Of the ways to three lines it is the one that evens them all out.
        let text = "Podaj e-mail przypisany do konta. Jeśli go rozpoznamy, wyślemy \
                    jednorazowy link ważny przez 60 minut.";
        assert_eq!(
            balance(FACE, text, 290),
            [
                "Podaj e-mail przypisany do konta.",
                "Jeśli go rozpoznamy, wyślemy",
                "jednorazowy link ważny przez 60 minut."
            ]
        );
        // A long word is not cut to even the lines out.
        let text = "Wiederherstellungscode ja";
        let width = FACE.width("Wiederherstellungscode") + 2;
        assert_eq!(balance(FACE, text, width), ["Wiederherstellungscode", "ja"]);
        // Nor is one that is wider than the heading.
        assert_eq!(
            balance(FACE, text, width - 9),
            ["Wiederherstellungscode", "ja"]
        );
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
    fn words_are_what_a_line_may_end_after() {
        let words = |text| words(text).collect::<Vec<_>>();
        assert_eq!(
            words("e-mail  lub 19:00–22:00 "),
            ["e-", "mail  ", "lub ", "19:00–", "22:00 "]
        );
        assert_eq!((words(""), words("a")), (vec![], vec!["a"]));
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
