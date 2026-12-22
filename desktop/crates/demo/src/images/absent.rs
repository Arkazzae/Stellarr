//! What stands where a picture would that the server did not give or that
//! cannot be read, laid out as the browser does it for the web client: a sign
//! in the corner, and around it the picture's name, or a line when the web
//! gives it none.
use super::*;
use stellarr_ui::text::Face;

const SIGN: i32 = 16;
/// The body's text, at its line-height of 1.6.
const NAME: Face = Face::new(15, 400);
const LINE: i32 = 24;
/// The browser's own colour of the line, in both themes.
const EDGE: Color = Color::rgba(192, 192, 192, 255);

/// The part of `rest` for a line `room` wide: up to the last space or hyphen
/// after which the browser breaks, and at least one word.
fn fitting(rest: &str, room: i32) -> &str {
    let after = |i: usize| rest[i..].starts_with(|c: char| !c.is_ascii_digit());
    let breaks = rest.char_indices().filter_map(|(i, c)| match c {
        ' ' => Some(i + 1),
        '-' if after(i + 1) => Some(i + 1),
        _ => None,
    });
    let mut most = None;
    for end in breaks.chain([rest.len()]) {
        if most.is_some() && NAME.width(rest[..end].trim_end()) as i32 > room {
            break;
        }
        most = Some(end);
    }
    &rest[..most.unwrap_or(rest.len())]
}

/// The lines of `name` in a box `width` wide, each with its place from the
/// box's corner. The first stands beside the sign, or under it when its first
/// word is too long for that.
fn lines(name: &str, width: i32) -> Vec<(i32, i32, &str)> {
    let mut out = vec![];
    let (mut rest, mut left, mut top) = (name, SIGN, 0);
    while !rest.is_empty() {
        let line = fitting(rest, width - left);
        let word = NAME.width(line.trim_end()) as i32;
        if left > 0 && word > width - left {
            (left, top) = (0, SIGN);
            continue;
        }
        out.push((
            left + (width - left - word).max(0) / 2,
            top,
            line.trim_end(),
        ));
        rest = &rest[line.len()..];
        (left, top) = (0, top + LINE);
    }
    out
}

/// In the picture's place `r` with corners of `radius`. An empty `name` is a
/// picture that the web gives none.
pub(crate) fn paint(s: &mut Surface, r: Rect, radius: u32, name: &str) {
    let (w, h) = (r.width as i32, r.height as i32);
    if w < SIGN + 4 || h < SIGN + 4 {
        return;
    }
    let sign = |s: &mut Surface, by: i32| {
        stellarr_ui::icons::draw(s, "image", r.x + by, r.y + by, SIGN as u32, DIM)
    };
    if name.is_empty() {
        // Its own corners are square and cut off by the round ones.
        let cut = (radius as i32 + 1) / 2;
        let (long, tall) = ((w - 2 * cut) as u32, (h - 2 * cut) as u32);
        for y in [r.y, r.y + h - 1] {
            s.fill(Rect::new(r.x + cut, y, long, 1), EDGE);
        }
        for x in [r.x, r.x + w - 1] {
            s.fill(Rect::new(x, r.y + cut, 1, tall), EDGE);
        }
        return sign(s, 2);
    }
    s.with_clip(r, |s| {
        sign(s, 0);
        for (x, y, line) in lines(name, w) {
            let at = NAME.line_below(100 * LINE as u32, r.y + y, 0);
            NAME.draw(s, r.x + x, at, line, INK);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_breaks_after_hyphens_beside_the_sign_and_under_it() {
        fn words(name: &str, width: i32) -> Vec<(i32, &str)> {
            let lines = lines(name, width).into_iter();
            lines.map(|(_, y, line)| (y, line)).collect()
        }
        // As the browser has them on a tile of the media tab.
        let banner = [(0, "stellarr-"), (24, "release-"), (48, "banner.png")];
        assert_eq!(words("stellarr-release-banner.png", 93), banner);
        assert_eq!(
            words("six-themes.png", 93),
            [(0, "six-"), (24, "themes.png")]
        );
        // The first word does not fit beside the sign, and no number is torn
        // from its hyphen.
        assert_eq!(words("przebudowa.png", 93)[0].0, 16);
        assert_eq!(words("plan-2026 b", 60), [(16, "plan-2026"), (40, "b")]);
        let (x, _, line) = lines("six-themes.png", 93)[0];
        assert_eq!(x, 16 + (77 - NAME.width(line) as i32) / 2);
    }
}
