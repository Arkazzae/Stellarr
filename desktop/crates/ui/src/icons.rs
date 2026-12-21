//! Native coverage masks and artwork baked by desktop/tools/bake-art.mjs.
use crate::paint::{Color, ICON_SOURCE, PER_SOURCE, Rect, Surface};
use std::sync::OnceLock;
const SIZES: [u32; 8] = [12, 14, 16, 18, 20, 22, 24, 32];
const MASKS: &[u8] = include_bytes!("art/icons.bin");
/// Each icon's strokes, one icon a line in names.txt order, paths split by
/// `|`; the brand's pictures have none. From tools/bake-art.mjs.
const PATHS: &str = include_str!("art/paths.txt");
/// Keeps these masks apart from other makers' in the atlas.
const TAG: u64 = 0x4963_6f6e << 32;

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
/// @stellarr/icons names in the web client's default broken style. The brand
/// mark from website/src/images/logo/small.svg keeps its original two colours.
pub fn draw(s: &mut Surface, name: &str, x: i32, y: i32, size: u32, color: Color) {
    static NAMES: OnceLock<std::collections::HashMap<&str, usize>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        include_str!("art/names.txt")
            .lines()
            .enumerate()
            .map(|(i, k)| (k, i))
            .collect()
    });
    let Some(&id) = names.get(name) else { return };
    // Off scale 1 an icon is stroked at the device size, as the browser
    // draws an SVG; the brand's pictures stretch their nearest bake.
    if s.scale() != 1.
        && let Some(outline) = outline(id)
    {
        let rect = s.device(Rect::new(x, y, size, size));
        let side = rect.width.min(rect.height);
        if side > 0 {
            let rect = Rect::new(rect.x, rect.y, side, side);
            let key = (TAG, id as u64 | u64::from(side) << 16);
            let color = s.resolve(color);
            s.device_mask(rect, key, color, || stroke(outline, side));
        }
        return;
    }
    let (rank, &side) = SIZES
        .iter()
        .enumerate()
        .min_by_key(|(_, v)| v.abs_diff(size))
        .unwrap();
    let count = (side * side) as usize;
    let base = SIZES
        .iter()
        .take_while(|&&v| v < side)
        .map(|v| (v * v) as usize)
        .sum::<usize>()
        * names.len();
    let offset = (size as i32 - side as i32) / 2;
    let r = Rect::new(x + offset, y + offset, side, side);
    let mut stamp = |id: usize, c| {
        let start = base + id * count;
        let slot = (ICON_SOURCE + rank as u32) * PER_SOURCE + id as u32;
        s.glyph(r, slot, &MASKS[start..start + count], s.resolve(c));
    };
    if name == "brand" {
        stamp(id, Color::rgb(243, 244, 246));
        stamp(id + 1, Color::rgb(111, 101, 209));
    } else {
        stamp(id, color)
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
pub fn avatar(s: &mut Surface, index: usize, x: i32, y: i32, size: u32) {
    let i = (index % 20) as i32;
    s.picture(
        Rect::new(x, y, size, size),
        Rect::new(400 + i % 2 * 52, 104 + i / 2 * 48, 48, 48),
    );
}
pub fn login_scene(s: &mut Surface, r: Rect) {
    s.picture(r, Rect::new(0, 0, 400, 600));
}
pub fn welcome(s: &mut Surface, r: Rect) {
    s.picture(r, Rect::new(400, 0, 104, 104));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mask_fits_the_atlas_and_keeps_its_cache_slot() {
        let names = include_str!("art/names.txt").lines();
        assert_eq!(names.clone().count(), COUNT);
        assert!(COUNT as u32 <= PER_SOURCE);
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
        // hairline with about 30% less ink, so those sizes are left out;
        // off scale 1 only 12 px icons at 125% stroke that thin.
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
