//! Native coverage masks and artwork baked by desktop/tools/bake-art.mjs.
use crate::paint::{ART, ART_HEIGHT, ART_WIDTH, Color, ICON_SLOT, Picture, Rect, Surface};
use std::sync::OnceLock;
const SIZES: [u32; 11] = [10, 12, 13, 14, 15, 16, 18, 20, 22, 24, 32];
const MASKS: &[u8] = include_bytes!("art/icons.bin");
/// Each icon's strokes, one icon a line in names.txt order, paths split by
/// `|`; the brand's pictures have none. From tools/bake-art.mjs.
const PATHS: &str = include_str!("art/paths.txt");
/// Keeps these masks apart from other makers' in the atlas.
const TAG: u64 = 0x4963_6f6e << 32;
const TICK: u64 = 0x5469_636b << 32;

/// How many icons names.txt lists, one a line.
pub(crate) const COUNT: usize = {
    let bytes = include_str!("art/names.txt").as_bytes();
    let (mut n, mut i) = (0, 0);
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            n += 1;
        }
        i += 1;
    }
    if !bytes.is_empty() && bytes[bytes.len() - 1] != b'\n' {
        n += 1;
    }
    n
};
/// The slots all of them take in the glyph cache, see paint::ICON_SLOT.
pub(crate) const SLOTS: usize = COUNT * SIZES.len();
/// @stellarr/icons names in the web client's default broken style. Of the
/// brand mark, from website/src/images/logo/small.svg, `color` is only the
/// bubble's; its bars stay indigo.
pub fn draw(s: &mut Surface, name: &str, x: i32, y: i32, size: u32, color: Color) {
    let Some(id) = find(name) else { return };
    // Off scale 1, and at a size nothing was baked at, an icon is drawn at
    // the size it takes, as the browser draws an SVG; the brand's pictures
    // stretch their nearest bake.
    if (s.scale() != 1. || !SIZES.contains(&size))
        && let Some(outline) = outline(id)
    {
        let rect = s.device(Rect::new(x, y, size, size));
        let side = rect.width.min(rect.height);
        if side > 0 {
            let rect = Rect::new(rect.x, rect.y, side, side);
            let key = (TAG, id as u64 | u64::from(side) << 16);
            let color = s.resolve(color);
            s.device_mask(rect, key, color, || mask(id, outline, side));
        }
        return;
    }
    let (rank, &side) = SIZES
        .iter()
        .enumerate()
        .min_by_key(|(_, v)| v.abs_diff(size))
        .unwrap();
    let offset = (size as i32 - side as i32) / 2;
    let r = Rect::new(x + offset, y + offset, side, side);
    let mut stamp = |id: usize, c| {
        let slot = ICON_SLOT + (rank * COUNT + id) as u32;
        s.glyph(r, slot, baked(rank, id), s.resolve(c));
    };
    if name == "brand" {
        stamp(id, color);
        stamp(id + 1, Color::rgb(111, 101, 209));
    } else {
        stamp(id, color)
    }
}

/// The icon a quarter back, as `rotate(-90deg)` leaves it once at rest: a
/// caret that points down points right.
pub fn draw_turned(s: &mut Surface, name: &str, x: i32, y: i32, size: u32, color: Color) {
    let Some(id) = find(name) else { return };
    let Some(outline) = outline(id) else { return };
    let rect = s.device(Rect::new(x, y, size, size));
    let side = rect.width.min(rect.height);
    if side == 0 {
        return;
    }
    let rect = Rect::new(rect.x, rect.y, side, side);
    let key = (TAG, id as u64 | u64::from(side) << 16 | TURNED);
    let color = s.resolve(color);
    let turned = || quarter_back(&mask(id, outline, side), side as usize);
    s.device_mask(rect, key, color, turned)
}
/// The mark in a checked box, as Chrome draws its own: bolder than the icon
/// of that name, with square ends.
pub fn tick(s: &mut Surface, r: Rect, color: Color) {
    use swash::zeno::{Cap, Join, Mask, Stroke, Transform};
    let rect = s.device(r);
    let side = rect.width.min(rect.height);
    if side == 0 {
        return;
    }
    let rect = Rect::new(rect.x, rect.y, side, side);
    let color = s.resolve(color);
    s.device_mask(rect, (TICK, side.into()), color, || {
        let mut style = Stroke::new(16.);
        style.cap(Cap::Butt).join(Join::Miter);
        let k = side as f32 / 100.;
        Mask::new("M20 50L40 70L80 20")
            .style(style)
            .transform(Some(Transform::scale(k, k)))
            .size(side, side)
            .render()
            .0
    });
}

/// Tells a turned icon's mask from the upright one's.
const TURNED: u64 = 1 << 48;

/// The arrow a browser draws in a closed `<select>`, 10 by 7 px.
pub const FIELD_ARROW: (u32, u32) = (10, 7);
/// Tells its mask from an icon's.
const ARROW: u64 = 1 << 49;

/// The arrow of [`FIELD_ARROW`], whatever the look of the app's own icons.
pub fn field_arrow(s: &mut Surface, x: i32, y: i32, color: Color) {
    let r = s.device(Rect::new(x, y, FIELD_ARROW.0, FIELD_ARROW.1));
    if r.width == 0 || r.height == 0 {
        return;
    }
    let key = (TAG, ARROW | u64::from(r.width) << 16 | u64::from(r.height));
    let color = s.resolve(color);
    s.device_mask(r, key, color, || arrow(r.width, r.height));
}

/// Its mask: a line 2 px wide, cut straight at its ends and sharp where it
/// turns.
fn arrow(w: u32, h: u32) -> Vec<u8> {
    use swash::zeno::{Cap, Join, Mask, Stroke, Transform};
    let mut style = Stroke::new(2.);
    style.cap(Cap::Butt).join(Join::Miter);
    let (across, down) = (FIELD_ARROW.0 as f32, FIELD_ARROW.1 as f32);
    let to_size = Transform::scale(w as f32 / across, h as f32 / down);
    let (mask, _) = Mask::new("M1 1L5 5L9 1")
        .style(style)
        .transform(Some(to_size))
        .size(w, h)
        .render();
    mask
}

/// Tells [`list_arrow`]'s mask from an icon's.
const LISTS: u64 = 1 << 50;
/// How much of the size of a field's words its arrow is wide.
const LIST_ARROW: f32 = 0.66;

/// The arrow a browser draws at the end of a field that offers words, whose
/// own are of `size`.
pub fn list_arrow(s: &mut Surface, x: i32, y: i32, size: u32, color: Color) {
    let (wide, tall) = list_box(size);
    let r = s.device(Rect::new(x, y, wide, tall));
    if r.width == 0 || r.height == 0 {
        return;
    }
    let key = (TAG, LISTS | u64::from(r.width) << 16 | u64::from(r.height));
    let color = s.resolve(color);
    s.device_mask(r, key, color, || list_mask(size, r.width, r.height));
}
/// The whole pixels it takes: its three sides are equal.
fn list_box(size: u32) -> (u32, u32) {
    let side = LIST_ARROW * size as f32;
    (side.ceil() as u32, (side * 0.75_f32.sqrt()).ceil() as u32)
}
fn list_mask(size: u32, w: u32, h: u32) -> Vec<u8> {
    use swash::zeno::{Mask, Transform};
    let ((wide, tall), side) = (list_box(size), LIST_ARROW * size as f32);
    let (middle, foot) = (side / 2., side * 0.75_f32.sqrt());
    let (mask, _) = Mask::new(format!("M0 0H{side}L{middle} {foot}Z").as_str())
        .transform(Some(Transform::scale(
            w as f32 / wide as f32,
            h as f32 / tall as f32,
        )))
        .size(w, h)
        .render();
    mask
}

/// The clock a browser draws at the end of a field for a time, a square.
pub const FIELD_CLOCK: u32 = 15;
/// Tells its mask from an icon's.
const CLOCK: u64 = 1 << 51;

/// The clock of [`FIELD_CLOCK`], whatever the look of the app's own icons.
pub fn field_clock(s: &mut Surface, x: i32, y: i32, color: Color) {
    let r = s.device(Rect::new(x, y, FIELD_CLOCK, FIELD_CLOCK));
    let side = r.width.min(r.height);
    if side == 0 {
        return;
    }
    let color = s.resolve(color);
    let key = (TAG, CLOCK | u64::from(side));
    s.device_mask(Rect::new(r.x, r.y, side, side), key, color, || clock(side));
}
/// Its mask: a ring and the two hands, in a 24-unit box.
fn clock(side: u32) -> Vec<u8> {
    use swash::zeno::{Mask, Transform};
    let k = side as f32 / 24.;
    Mask::new(
        "M12 2C6.48 2 2 6.48 2 12C2 17.52 6.48 22 12 22C17.52 22 22 17.52 22 12C22 6.48 17.52 2 12 2Z\
         M12 20C7.58 20 4 16.42 4 12C4 7.58 7.58 4 12 4C16.42 4 20 7.58 20 12C20 16.42 16.42 20 12 20Z\
         M12.5 7H11V13L16.25 16.15L17 14.92L12.5 12.25Z",
    )
    .transform(Some(Transform::scale(k, k)))
    .size(side, side)
    .render()
    .0
}

/// A square mask turned a quarter against the clock.
fn quarter_back(mask: &[u8], side: usize) -> Vec<u8> {
    (0..side * side)
        .map(|i| mask[(i % side) * side + side - 1 - i / side])
        .collect()
}

/// An icon's place in names.txt.
fn find(name: &str) -> Option<usize> {
    static NAMES: OnceLock<std::collections::HashMap<&str, usize>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        include_str!("art/names.txt")
            .lines()
            .enumerate()
            .map(|(i, k)| (k, i))
            .collect()
    });
    names.get(name).copied()
}

/// An icon's mask as Chrome painted it at `SIZES[rank]`.
fn baked(rank: usize, id: usize) -> &'static [u8] {
    let area = |side: u32| (side * side) as usize;
    let before: usize = SIZES[..rank].iter().map(|&v| area(v)).sum();
    let count = area(SIZES[rank]);
    let start = before * COUNT + id * count;
    &MASKS[start..start + count]
}

/// An icon's mask `side` device pixels square: Chrome's own where one was
/// baked, whose strokes of up to a pixel are fainter than ours, or else ours.
fn mask(id: usize, outline: &str, side: u32) -> Vec<u8> {
    match SIZES.iter().position(|&v| v == side) {
        Some(rank) => baked(rank, id).to_vec(),
        None => stroke(outline, side),
    }
}

/// An icon's strokes, None for the brand's pictures.
fn outline(id: usize) -> Option<&'static str> {
    static LINES: OnceLock<Vec<&str>> = OnceLock::new();
    let lines = LINES.get_or_init(|| lines(PATHS));
    lines.get(id).copied().filter(|line| !line.is_empty())
}

/// paths.txt one icon a line, the empty last ones included. A checkout
/// that ends its lines with CR LF reads the same: a stray CR would make
/// the brand's empty line an outline that strokes nothing.
fn lines(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect()
}

/// Strokes an icon into a coverage mask `side` pixels square as
/// tools/bake-art.mjs does in Chrome: 1.5 units wide in a 24-unit box,
/// round caps and joins, each path drawn over the ones before.
fn stroke(outline: &str, side: u32) -> Vec<u8> {
    use swash::zeno::{Cap, Join, Mask, Stroke, Transform};
    let mut out = vec![0u8; side as usize * side as usize];
    let k = side as f32 / 24.;
    for path in outline.split('|') {
        let mut style = Stroke::new(1.5);
        style.cap(Cap::Round).join(Join::Round);
        let (coverage, _) = Mask::new(path)
            .style(style)
            .transform(Some(Transform::scale(k, k)))
            .size(side, side)
            .render();
        for (o, c) in out.iter_mut().zip(coverage) {
            let (a, b) = (u32::from(*o), u32::from(c));
            *o = (a + (b * (255 - a) + 127) / 255) as u8;
        }
    }
    out
}

/// Size and bytes of every icon mask at every baked size.
#[cfg(test)]
pub(crate) fn every_mask() -> impl Iterator<Item = (u32, u32, &'static [u8])> {
    let names = include_str!("art/names.txt").lines().count();
    let sides = SIZES
        .into_iter()
        .flat_map(move |side| std::iter::repeat_n(side, names));
    sides.scan(0, |start, side| {
        let count = (side * side) as usize;
        *start += count;
        Some((side, side, &MASKS[*start - count..*start]))
    })
}

/// Matches web/src/stellarr/design/identity.ts including JS UTF-16 code units.
pub fn avatar_index(id: &str) -> usize {
    let mut h = "avatar:"
        .encode_utf16()
        .chain(id.encode_utf16())
        .fold(0x811c9dc5u32, |h, c| {
            (h ^ u32::from(c)).wrapping_mul(0x01000193)
        });
    h = (h ^ (h >> 16)).wrapping_mul(0x85ebca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2ae35);
    ((h ^ (h >> 16)) % 20) as usize
}
/// The side the mascots are baked at. One drawn larger than that takes its
/// own file, which the client has.
pub const AVATAR: u32 = 48;
/// A mascot's face, cut round, on nothing.
pub fn avatar(s: &mut Surface, index: usize, x: i32, y: i32, size: u32) {
    let i = (index % 20) as i32;
    let baked = Rect::new(400 + i % 2 * 52, 104 + i / 2 * 48, AVATAR, AVATAR);
    let art = Picture::fixed(ART_WIDTH, ART_HEIGHT, ART);
    s.fitted(Rect::new(x, y, size, size), art, baked, 0);
}
pub fn login_scene(s: &mut Surface, r: Rect) {
    s.picture(r, Rect::new(0, 0, 400, 600));
}
pub fn welcome(s: &mut Surface, r: Rect) {
    s.picture(r, WELCOME);
}
const WELCOME: Rect = Rect::new(400, 0, 104, 104);
/// The picture [welcome] draws, for what needs its shape.
pub fn welcome_picture() -> Picture<'static> {
    static PIXELS: OnceLock<Vec<u8>> = OnceLock::new();
    let pixels = PIXELS.get_or_init(|| crate::paint::artwork(WELCOME));
    Picture::fixed(WELCOME.width, WELCOME.height, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mask_fits_the_atlas_and_keeps_its_cache_slot() {
        let names = include_str!("art/names.txt").lines();
        assert_eq!(names.clone().count(), COUNT);
        let mut list = Surface::recorder(32, 32);
        let mut pass = || {
            for size in SIZES {
                for name in names.clone() {
                    draw(&mut list, name, 0, 0, size, Color::rgb(255, 255, 255));
                }
            }
            list.reset();
            (list.glyph_lookups(), list.atlas_revision())
        };
        let first = pass();
        assert_eq!(first.1 as usize, names.clone().count() * SIZES.len());
        assert_eq!(first.0 as u64, first.1);
        assert_eq!(pass(), first);
    }
    #[test]
    fn a_fields_arrow_is_the_browsers() {
        // As Chrome paints it, in white on black.
        let chrome: [[u8; 10]; 7] = [
            [0, 114, 24, 0, 0, 0, 0, 24, 111, 0],
            [105, 255, 218, 24, 0, 0, 24, 218, 255, 101],
            [24, 221, 255, 218, 24, 24, 218, 255, 218, 24],
            [0, 28, 219, 255, 221, 221, 255, 219, 24, 0],
            [0, 0, 29, 221, 255, 255, 219, 28, 0, 0],
            [0, 0, 0, 28, 226, 221, 28, 0, 0, 0],
            [0, 0, 0, 0, 34, 29, 0, 0, 0, 0],
        ];
        let ours = arrow(FIELD_ARROW.0, FIELD_ARROW.1);
        for (i, (a, b)) in ours.iter().zip(chrome.as_flattened()).enumerate() {
            assert!(a.abs_diff(*b) <= 16, "{i}: {a} {b}");
        }
    }
    /// How much of each row Chrome 159 covered of a field's of 13 px, in
    /// hundredths of a pixel.
    #[test]
    fn the_arrow_of_a_field_with_a_list_is_the_browsers() {
        let chrome = [800, 687, 569, 450, 337, 225, 112, 14];
        let (w, h) = list_box(13);
        assert_eq!((w, h), (9, 8));
        let ours = list_mask(13, w, h);
        for (row, covered) in ours.chunks(w as usize).zip(chrome) {
            let sum: u32 = row.iter().map(|&a| u32::from(a)).sum();
            assert!((sum * 100 / 255).abs_diff(covered) <= 12, "{sum} {covered}");
        }
    }
    #[test]
    fn a_time_fields_clock_is_the_browsers() {
        // As Chrome paints it, in white on black. Our mask lays its curves in
        // straight pieces, so where a pixel is half covered it is a shade off.
        let chrome: [[u8; 15]; 15] = [
            [0; 15],
            [0, 0, 0, 0, 13, 84, 140, 181, 139, 82, 10, 0, 0, 0, 0],
            [0, 0, 0, 93, 240, 244, 141, 128, 141, 242, 237, 82, 0, 0, 0],
            [0, 0, 84, 255, 116, 9, 0, 0, 0, 9, 123, 255, 68, 0, 0],
            [0, 18, 239, 131, 0, 0, 16, 104, 0, 0, 0, 147, 230, 8, 0],
            [0, 115, 221, 0, 0, 0, 31, 206, 0, 0, 0, 0, 236, 90, 0],
            [0, 173, 143, 0, 0, 0, 31, 206, 0, 0, 0, 0, 165, 151, 0],
            [0, 186, 131, 0, 0, 0, 32, 217, 0, 0, 0, 0, 135, 181, 0],
            [0, 163, 156, 0, 0, 0, 8, 150, 215, 89, 0, 0, 161, 159, 0],
            [0, 104, 228, 0, 0, 0, 0, 0, 34, 166, 98, 8, 232, 97, 0],
            [0, 15, 236, 135, 0, 0, 0, 0, 0, 0, 0, 153, 230, 9, 0],
            [0, 0, 82, 255, 117, 8, 0, 0, 0, 11, 134, 255, 69, 0, 0],
            [0, 0, 0, 92, 242, 241, 140, 128, 148, 247, 235, 80, 0, 0, 0],
            [0, 0, 0, 0, 15, 85, 142, 181, 138, 82, 8, 0, 0, 0, 0],
            [0; 15],
        ];
        for (i, (a, b)) in clock(FIELD_CLOCK)
            .iter()
            .zip(chrome.as_flattened())
            .enumerate()
        {
            assert!(a.abs_diff(*b) <= 44, "{i}: {a} {b}");
        }
    }
    #[test]
    fn an_icon_takes_the_size_it_is_given_and_turns_a_quarter_back() {
        assert_eq!(
            quarter_back(&[1, 2, 3, 4], 2),
            [2, 4, 1, 3],
            "the right side goes up"
        );
        // The box of what is drawn: left, top, right and bottom.
        let extent = |size: u32, turned: bool| {
            let mut s = Surface::new(40, 40);
            let white = Color::rgb(255, 255, 255);
            let draw = if turned { draw_turned } else { draw };
            draw(&mut s, "caret", 4, 4, size, white);
            let lit = |i: &usize| s.pixels()[i * 4] > 60;
            let on: Vec<_> = (0..1600).filter(lit).map(|i| (i % 40, i / 40)).collect();
            let x = on.iter().map(|p| p.0);
            let y = on.iter().map(|p| p.1);
            let wide = x.clone().max().unwrap() + 1 - x.min().unwrap();
            let tall = y.clone().max().unwrap() + 1 - y.min().unwrap();
            (wide, tall)
        };
        for size in [10, 13, 15, 17, 26] {
            let (wide, tall) = extent(size, false);
            assert!(wide > tall && wide < size as usize, "{size}: {wide} {tall}");
            assert_eq!(extent(size, true), (tall, wide), "{size}");
        }
        let wide = [10, 14, 17, 26].map(|size| extent(size, false).0);
        assert!(wide.is_sorted_by(|a, b| a < b), "{wide:?}");
    }
    #[test]
    fn strokes_at_baked_sizes_match_the_bakes() {
        let names: Vec<_> = include_str!("art/names.txt").lines().collect();
        assert_eq!(lines(PATHS).len(), names.len(), "paths.txt is out of date");
        let count = names.len();
        let ink = |m: &[u8]| m.iter().map(|&v| f64::from(v)).sum::<f64>();
        // The worst icon at each baked size: its difference from the bake
        // as a share of the bake's ink, its name and its ink to the bake's.
        let mut worst = Vec::new();
        for (rank, &side) in SIZES.iter().enumerate() {
            let base = SIZES[..rank]
                .iter()
                .map(|v| (v * v) as usize)
                .sum::<usize>()
                * count;
            let area = (side * side) as usize;
            let mut size = (side, 0., "", 0.);
            for (id, name) in names.iter().enumerate() {
                let Some(outline) = outline(id) else {
                    assert!(matches!(*name, "brand" | "bars"));
                    continue;
                };
                let baked = &MASKS[base + id * area..base + (id + 1) * area];
                let made = stroke(outline, side);
                let differ = baked
                    .iter()
                    .zip(&made)
                    .map(|(&a, &b)| f64::from(a.abs_diff(b)))
                    .sum::<f64>()
                    / ink(baked).max(1.);
                if differ > size.1 {
                    size = (side, differ, name, ink(&made) / ink(baked).max(1.));
                }
            }
            worst.push(size);
        }
        // The same strokes, rasterized by another engine. Up to 16 px a
        // stroke is a pixel wide or less, and Chrome draws it as a faded
        // hairline with about 30% less ink, so those sizes are left out:
        // they are drawn from the bakes at every scale.
        assert!(
            worst.iter().filter(|w| w.0 > 16).all(|w| w.1 < 0.25),
            "worst by size: {worst:.3?}"
        );
    }

    #[test]
    fn paths_read_the_same_from_a_checkout_with_crlf_endings() {
        // Whichever endings this checkout has, both read as the file does.
        let lf = PATHS.replace("\r\n", "\n");
        let crlf = lf.replace('\n', "\r\n");
        assert_eq!(lines(&crlf), lines(&lf));
        assert_eq!(lines(PATHS), lines(&lf));
        let names: Vec<_> = include_str!("art/names.txt").lines().collect();
        let brand = names.iter().position(|name| *name == "brand").unwrap();
        assert_eq!(outline(brand), None);
    }

    #[test]
    fn avatars_are_visible_and_clipped() {
        for i in 0..20 {
            let mut s = Surface::new(32, 32);
            avatar(&mut s, i, 0, 0, 32);
            assert_eq!(s.pixels()[3], 0);
            assert!(s.pixels().as_chunks::<4>().0.iter().any(|p| p[3] > 240));
        }
    }
}
