//! System monospace for source code. Wide grapheme clusters occupy multiple
//! cells. One grid, of the face's own advance as on the page, drives the
//! caret, selection, wrapping and ink.
use super::fallback::{self, Cut};
use super::{Color, LineBox, Stand, Surface, baseline, nudged_pen, units};
use unicode_width::UnicodeWidthStr;

/// How wide a cell is, in 1/64 px.
fn cell(size: u32) -> u64 {
    (fallback::fixed().advance * f64::from(64 * size)).round() as u64
}
fn cells(g: &str) -> u64 {
    if g == "\t" {
        4
    } else {
        UnicodeWidthStr::width(g).max(1) as u64
    }
}
/// How far `text` moves the pen, in 1/64 px: parts of a line drawn one after
/// another by [draw_run] stay on its grid.
pub fn run_advance(text: &str, size: u32) -> u64 {
    let count = if text.is_ascii() && !text.contains('\t') {
        text.len() as u64
    } else {
        units(text)
            .map(|(_, g)| cells(g))
            .fold(0, u64::saturating_add)
    };
    count.saturating_mul(cell(size))
}
pub fn width(text: &str, size: u32) -> u32 {
    nearest(run_advance(text, size))
}
/// CSS `letter-spacing` after each sign, in thousandths of the size.
fn gap(size: u32, tracking: u32) -> u64 {
    (u64::from(64 * size * tracking) + 500) / 1000
}
/// [width] of what [draw_tracked] draws, with the space after its last sign,
/// as in a browser.
pub fn width_tracked(text: &str, size: u32, tracking: u32) -> u32 {
    let signs = units(text).count() as u64;
    nearest(run_advance(text, size).saturating_add(signs * gap(size, tracking)))
}
/// The pixel the caret itself takes before byte `at`, see
/// [Face::caret_left](super::Face::caret_left).
pub fn caret_left(text: &str, size: u32, at: usize) -> u32 {
    (run_advance(&text[..at], size) / 64).min(u32::MAX.into()) as u32
}
fn nearest(advance: u64) -> u32 {
    (advance.saturating_add(32) / 64).min(u32::MAX.into()) as u32
}
pub fn caret_at(text: &str, size: u32, x: u32) -> usize {
    let cell = cell(size);
    let mut at = 0;
    for (i, g) in units(text) {
        let w = cells(g) * cell;
        if u64::from(x) < u64::from(nearest(at + w / 2)) {
            return i;
        }
        at += w;
    }
    text.len()
}
/// The first pixel and the height of a caret beside text of `size` px on
/// `line` at `scale`: from the face's ascent to its descent.
pub fn caret(line: LineBox, size: u32, scale: f32) -> (i32, u32) {
    let face = fallback::fixed();
    let Stand { y, nudge } = line.stand_fixed(size, scale, 0., (face.ascent, face.descent));
    let round = |em: f64| (em * f64::from(size) + 0.5).floor() as i32;
    let (up, down) = (round(face.ascent), round(face.descent));
    let nudge = (nudge as f32 / scale).round() as i32;
    (y + baseline(size) + nudge - up, (up + down) as u32)
}
/// Draws from `x` on the line `y`: a [LineBox], where the face stands as in
/// a line of its own on the page, or the top of one size + 4 px tall.
pub fn draw(
    surface: &mut Surface,
    x: i32,
    y: impl Into<LineBox>,
    text: &str,
    size: u32,
    color: Color,
) {
    draw_run(surface, i64::from(x) << 6, y, text, size, color)
}
/// [draw] with `tracking` thousandths of the size after each sign.
pub fn draw_tracked(
    surface: &mut Surface,
    (x, y): (i32, impl Into<LineBox>),
    text: &str,
    size: u32,
    tracking: u32,
    color: Color,
) {
    let (at, gap) = (stand(surface, y, size), gap(size, tracking) as i64);
    ink(
        surface,
        i64::from(x) << 6,
        at,
        text,
        (size, gap, Cut::Code),
        color,
    )
}
/// A name that is a code, as the web's `.ss-mono` sets it in bold: in the
/// heavier cut, a hundredth of its size closer.
pub fn draw_name(
    surface: &mut Surface,
    (x, y): (i32, impl Into<LineBox>),
    text: &str,
    size: u32,
    color: Color,
) {
    let (at, gap) = (stand(surface, y, size), -(gap(size, 10) as i64));
    ink(
        surface,
        i64::from(x) << 6,
        at,
        text,
        (size, gap, Cut::Strong),
        color,
    )
}
/// Where the face stands on the line `y`.
fn stand(surface: &Surface, y: impl Into<LineBox>, size: u32) -> Stand {
    let face = fallback::fixed();
    y.into().stand_fixed(
        size,
        surface.scale(),
        surface.text_nudge().1,
        (face.ascent, face.descent),
    )
}
/// [draw] from a pen position in 1/64 px, see [run_advance].
pub fn draw_run(
    surface: &mut Surface,
    x: i64,
    y: impl Into<LineBox>,
    text: &str,
    size: u32,
    color: Color,
) {
    let at = stand(surface, y, size);
    ink(surface, x, at, text, (size, 0, Cut::Code), color)
}
/// [draw_run] for code in a sentence: on the baseline of the text whose line
/// `y` is, as [Face](super::Face) draws `size` px there.
pub fn draw_beside(
    surface: &mut Surface,
    x: i64,
    y: impl Into<LineBox>,
    text: &str,
    size: u32,
    color: Color,
) {
    let at = y
        .into()
        .stand(size, surface.scale(), surface.text_nudge().1);
    ink(surface, x, at, text, (size, 0, Cut::Code), color)
}
fn ink(
    surface: &mut Surface,
    mut x: i64,
    at: Stand,
    text: &str,
    (size, gap, cut): (u32, i64, Cut),
    color: Color,
) {
    let color = surface.resolve(color);
    x = nudged_pen(surface, x);
    let (cell, end) = (cell(size), i64::from(surface.width()) << 6);
    for (_, g) in units(text) {
        let step = (cells(g) * cell) as i64 + gap;
        if x >= end {
            break;
        }
        if x >= -step && g != " " && g != "\t" {
            fallback::render_family(g, size, Some((&mut *surface, x, at, color)), cut);
        }
        x = x.saturating_add(step);
    }
}
/// Break a single logical source line without dropping indentation.
pub fn wrap(line: &str, size: u32, max_width: u32) -> impl Iterator<Item = &str> {
    wrap_tracked(line, size, 0, max_width)
}
/// [wrap] for [draw_tracked]; a wide sign counts as two with their space.
pub fn wrap_tracked(
    line: &str,
    size: u32,
    tracking: u32,
    max_width: u32,
) -> impl Iterator<Item = &str> {
    let step = cell(size) + gap(size, tracking);
    let max = (64 * u64::from(max_width) / step.max(1)).max(1);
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
    // Two spaces, two letters, a wide sign, one with its accent and a wide
    // picture: nine cells of the face's own width, rounded once.
    assert_eq!(run_advance(text, 15), 9 * cell(15));
    assert_eq!(u64::from(width(text, 15)), (9 * cell(15) + 32) / 64);
    for (i, _) in units(text) {
        assert_eq!(caret_at(text, 15, width(&text[..i], 15)), i);
    }
    let room = (4 * cell(15)).div_ceil(64) as u32;
    assert_eq!(
        wrap(text, 15, room).collect::<Vec<_>>(),
        ["  iW", "界a\u{301}", "👋🏽"]
    );
}

/// Every sign of a tracked line is where its share of the space puts it.
#[test]
fn a_tracked_line_keeps_its_space_after_each_sign() {
    let white = Color::rgb(255, 255, 255);
    // 0.04 em of 13 px, in 1/64 px.
    let (text, step) = ("AB-9", cell(13) + 33);
    let whole = width_tracked(text, 13, 40);
    assert_eq!(u64::from(whole), (4 * step + 32) / 64);
    assert_eq!(width_tracked(text, 13, 0), width(text, 13));
    let room = (3 * step).div_ceil(64) as u32;
    let lines = wrap_tracked(text, 13, 40, room);
    assert_eq!(lines.collect::<Vec<_>>(), ["AB-", "9"]);
    let mut tracked = Surface::new(80, 24);
    draw_tracked(&mut tracked, (4, 2), text, 13, 40, white);
    let mut placed = Surface::new(80, 24);
    for (i, sign) in ["A", "B", "-", "9"].into_iter().enumerate() {
        let x = (4 << 6) + i as i64 * step as i64;
        draw_run(&mut placed, x, 2, sign, 13, white);
    }
    assert!(tracked.pixels() == placed.pixels());
}

/// Parts of a line drawn one after another put every letter where the whole
/// line does.
#[test]
fn parts_of_a_line_share_its_grid() {
    let white = Color::rgb(255, 255, 255);
    for scale in [1., 1.5] {
        let drawn = |parts: &[&str]| {
            let mut s = Surface::scaled(200, 24, scale);
            let mut pen = 4 << 6;
            for part in parts {
                draw_run(&mut s, pen, 2, part, 13, white);
                pen += run_advance(part, 13) as i64;
            }
            s.pixels().to_vec()
        };
        assert!(drawn(&["let", " ", "row", " = ", "7;"]) == drawn(&["let row = 7;"]));
    }
}
