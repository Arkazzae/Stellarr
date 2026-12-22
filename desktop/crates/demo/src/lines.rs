//! Text and boxes that do not stand on whole pixels: the web's line heights
//! are fractions of one, and a page's parts add up before any is rounded.
//! Heights and places down the page are in hundredths of a pixel here.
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

fn greedy(face: Face, text: &str, width: u32) -> Vec<&str> {
    face.wrap(text, width).collect()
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
    text.split_whitespace()
        .all(|word| face.width(word) <= width)
}
/// `text-wrap: pretty`: as the lines fill, unless the last one would be less
/// than a third of the width; then the line before gives it words.
pub(crate) fn pretty(face: Face, text: &str, width: u32) -> Vec<&str> {
    let mut lines = greedy(face, text, width);
    let [.., before, last] = lines[..] else {
        return lines;
    };
    let at = |part: &str| part.as_ptr() as usize - text.as_ptr() as usize;
    // Only words wrapped within one paragraph can move.
    if text[at(before) + before.len()..at(last)].contains(['\n', '\r'])
        || face.width(last) * 3 >= width
    {
        return lines;
    }
    let end = at(last) + last.len();
    let moved = before.rmatch_indices(' ').find_map(|(i, _)| {
        let tail = &text[at(before) + i + 1..end];
        let wide = face.width(tail);
        (wide * 3 >= width).then_some((i, tail, wide <= width))
    });
    if let Some((i, tail, true)) = moved {
        let n = lines.len();
        lines[n - 2] = before[..i].trim_end_matches(' ');
        lines[n - 1] = tail;
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACE: Face = Face::new(15, 400);

    #[test]
    fn a_short_last_line_takes_words_from_the_one_before() {
        let text = "Serwer nie wykonał tej operacji. Spróbuj ponownie.";
        let width = FACE.width("Serwer nie wykonał tej operacji. Spróbuj") + 2;
        assert_eq!(FACE.wrap(text, width).last(), Some("ponownie."));
        assert_eq!(
            pretty(FACE, text, width),
            ["Serwer nie wykonał tej operacji.", "Spróbuj ponownie."]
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
    #[test]
    fn boxes_end_where_the_next_begins() {
        // 85.2 px in the middle of 520: from 217.4 to 302.6.
        let top = (52_000 - 8520) / 2;
        assert_eq!((px(top), tall(top, 8520)), (217, 86));
        assert_eq!(tall(0, 8520), 85);
        assert_eq!((px(-50), px(-51)), (0, -1));
    }
}
