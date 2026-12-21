//! System monospace for source code. Wide grapheme clusters occupy multiple
//! cells. The same integer grid drives the caret, selection, wrapping and ink.
use super::{Color, Stand, Surface, fallback, units};
use unicode_width::UnicodeWidthStr;

fn cell(size: u32) -> u32 {
    (size.clamp(12, 20) * 3 + 2) / 5
}
fn cells(g: &str) -> u32 {
    if g == "\t" {
        4
    } else {
        UnicodeWidthStr::width(g).max(1) as u32
    }
}
pub fn width(text: &str, size: u32) -> u32 {
    let count = if text.is_ascii() && !text.contains('\t') {
        text.len() as u32
    } else {
        units(text)
            .map(|(_, g)| cells(g))
            .fold(0, u32::saturating_add)
    };
    count.saturating_mul(cell(size))
}
pub fn caret_at(text: &str, size: u32, x: u32) -> usize {
    let mut at = 0;
    for (i, g) in units(text) {
        let w = cells(g) * cell(size);
        if x < at + w.div_ceil(2) {
            return i;
        }
        at += w;
    }
    text.len()
}
pub fn draw(surface: &mut Surface, mut x: i32, y: i32, text: &str, size: u32, color: Color) {
    let color = surface.resolve(color);
    for (_, g) in units(text) {
        let step = cells(g) * cell(size);
        if x >= surface.width() as i32 {
            break;
        }
        if x >= -(step as i32) && g != " " && g != "\t" {
            fallback::render_family(
                g,
                size,
                Some((surface, x, Stand { y, nudge: 0 }, color)),
                true,
            );
        }
        x = x.saturating_add(step as i32);
    }
}
/// Break a single logical source line without dropping indentation.
pub fn wrap(line: &str, size: u32, max_width: u32) -> impl Iterator<Item = &str> {
    let max = (max_width / cell(size)).max(1);
    let mut iter = units(line);
    let mut start = Some(0);
    let mut column = 0;
    std::iter::from_fn(move || {
        let i = start.take()?;
        for (next, cluster) in iter.by_ref() {
            let w = cells(cluster);
            if column + w > max && next > i {
                column = w;
                start = Some(next);
                return Some(&line[i..next]);
            }
            column += w;
        }
        Some(&line[i..])
    })
}

#[test]
fn monospace_caret_and_wrap_share_the_grid() {
    let text = "  iW界a\u{301}👋🏽";
    assert_eq!(width("ii", 15), width("WW", 15));
    assert_eq!(width(text, 15), 9 * 9);
    for (i, _) in units(text) {
        assert_eq!(caret_at(text, 15, width(&text[..i], 15)), i);
    }
    assert_eq!(
        wrap(text, 15, 36).collect::<Vec<_>>(),
        ["  iW", "界a\u{301}", "👋🏽"]
    );
}
