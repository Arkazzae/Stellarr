//! Native coverage masks and artwork baked by desktop/tools/bake-art.mjs.
use crate::paint::{Color, Rect, Surface};
use std::sync::OnceLock;
const SIZES: [u32; 8] = [12, 14, 16, 18, 20, 22, 24, 32];
const MASKS: &[u8] = include_bytes!("art/icons.bin");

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
    let side = *SIZES.iter().min_by_key(|v| v.abs_diff(size)).unwrap();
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
        s.glyph(r, &MASKS[start..start + count], s.resolve(c));
    };
    if name == "brand" {
        stamp(id, Color::rgb(243, 244, 246));
        stamp(id + 1, Color::rgb(111, 101, 209));
    } else {
        stamp(id, color)
    }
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
    fn every_mask_fits_the_atlas() {
        let mut list = Surface::recorder(32, 32);
        for size in SIZES {
            for name in include_str!("art/names.txt").lines() {
                draw(&mut list, name, 0, 0, size, Color::rgb(255, 255, 255));
            }
        }
        let rev = list.atlas_revision();
        assert_eq!(
            rev as usize,
            include_str!("art/names.txt").lines().count() * SIZES.len()
        );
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
