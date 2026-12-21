//! The call stage as stage 0 draws it: the activity's picture through the UI
//! crate's own image path inside a rectangle with rounded corners, and native
//! controls drawn over it. Shared by the fake and the real engine tests.
#![allow(dead_code)]

use stellarr_engine::Picture;
use stellarr_ui::paint::{Color, Rect, Surface};

pub const BACKGROUND: Color = Color::rgb(21, 19, 39);
pub const BAR: Color = Color::rgba(12, 11, 24, 230);
pub const MENU: Color = Color::rgb(43, 39, 72);
pub const TEXT: Color = Color::rgb(243, 244, 246);

/// The largest side `Surface::bitmap` takes; bigger pictures go in tiles.
const TILE: u32 = 2048;

/// Draws `picture` scaled into `rect`, tile by tile.
pub fn picture(surface: &mut Surface, rect: Rect, picture: &Picture) {
    let (w, h) = (picture.width, picture.height);
    if w == 0 || h == 0 {
        return;
    }
    let mut ty = 0;
    while ty < h {
        let th = (h - ty).min(TILE);
        let mut tx = 0;
        while tx < w {
            let tw = (w - tx).min(TILE);
            let mut tile = Vec::with_capacity((tw * th * 4) as usize);
            for row in ty..ty + th {
                let start = ((row * w + tx) * 4) as usize;
                tile.extend_from_slice(&picture.rgba[start..start + (tw * 4) as usize]);
            }
            let x0 = rect.x + (tx as u64 * rect.width as u64 / w as u64) as i32;
            let x1 = rect.x + ((tx + tw) as u64 * rect.width as u64 / w as u64) as i32;
            let y0 = rect.y + (ty as u64 * rect.height as u64 / h as u64) as i32;
            let y1 = rect.y + ((ty + th) as u64 * rect.height as u64 / h as u64) as i32;
            let target = Rect::new(x0, y0, (x1 - x0) as u32, (y1 - y0) as u32);
            assert!(surface.bitmap(target, tw, th, &tile, false));
            tx += tw;
        }
        ty += th;
    }
}

/// Covers the outside of each rounded corner with `color`: the image path
/// draws rectangles only, and the stage behind the frame is one colour.
pub fn round_corners(surface: &mut Surface, rect: Rect, radius: u32, color: Color) {
    let r = radius.min(rect.width / 2).min(rect.height / 2);
    if r == 0 {
        return;
    }
    // Coverage of the area outside a quarter circle, eight samples a side.
    let mut mask = vec![0u8; (r * r) as usize];
    for y in 0..r {
        for x in 0..r {
            let mut outside = 0u32;
            for sy in 0..8 {
                for sx in 0..8 {
                    let dx = r as f32 - (x as f32 + (sx as f32 + 0.5) / 8.0);
                    let dy = r as f32 - (y as f32 + (sy as f32 + 0.5) / 8.0);
                    if dx * dx + dy * dy > (r * r) as f32 {
                        outside += 1;
                    }
                }
            }
            mask[(y * r + x) as usize] = (outside * 255 / 64) as u8;
        }
    }
    let flip = |horizontal: bool, vertical: bool| {
        let mut m = vec![0u8; mask.len()];
        for y in 0..r {
            for x in 0..r {
                let sx = if horizontal { r - 1 - x } else { x };
                let sy = if vertical { r - 1 - y } else { y };
                m[(y * r + x) as usize] = mask[(sy * r + sx) as usize];
            }
        }
        m
    };
    let right = rect.x + rect.width as i32 - r as i32;
    let bottom = rect.y + rect.height as i32 - r as i32;
    surface.mask(Rect::new(rect.x, rect.y, r, r), &mask, color);
    surface.mask(Rect::new(right, rect.y, r, r), &flip(true, false), color);
    surface.mask(Rect::new(rect.x, bottom, r, r), &flip(false, true), color);
    surface.mask(Rect::new(right, bottom, r, r), &flip(true, true), color);
}

/// The whole stage at device `scale`: background, the activity in `rect`
/// with rounded corners, an activity bar over its bottom edge and an open
/// menu over its top right corner.
pub fn stage(surface: &mut Surface, rect: Rect, scale: f32, frame: &Picture, title: &str) {
    let px = |v: f32| (v * scale).round() as u32;
    surface.clear(BACKGROUND);
    picture(surface, rect, frame);
    round_corners(surface, rect, px(12.0), BACKGROUND);
    let bar_h = px(44.0);
    let bar = Rect::new(
        rect.x + px(12.0) as i32,
        rect.y + rect.height as i32 - bar_h as i32 - px(12.0) as i32,
        rect.width - px(24.0),
        bar_h,
    );
    surface.rounded(bar, px(10.0), BAR);
    let size = if scale >= 1.5 { 20 } else { 15 };
    stellarr_ui::icons::draw(
        surface,
        "speaker",
        bar.x + px(12.0) as i32,
        bar.y + ((bar_h - px(20.0)) / 2) as i32,
        px(20.0),
        TEXT,
    );
    stellarr_ui::text::draw(
        surface,
        bar.x + px(44.0) as i32,
        bar.y + ((bar_h - size) / 2) as i32,
        title,
        size,
        TEXT,
    );
    stellarr_ui::icons::draw(
        surface,
        "maximize",
        bar.x + bar.width as i32 - px(32.0) as i32,
        bar.y + ((bar_h - px(20.0)) / 2) as i32,
        px(20.0),
        TEXT,
    );
    let menu = Rect::new(
        rect.x + rect.width as i32 - px(212.0) as i32,
        rect.y + px(16.0) as i32,
        px(196.0),
        px(96.0),
    );
    surface.rounded(menu, px(8.0), MENU);
    for (i, label) in ["Głośność gry", "Pełny ekran", "Zakończ"]
        .iter()
        .enumerate()
    {
        stellarr_ui::text::draw(
            surface,
            menu.x + px(14.0) as i32,
            menu.y + px(10.0 + 28.0 * i as f32) as i32,
            label,
            size,
            TEXT,
        );
    }
}

/// Writes a binary PPM, which the snapshot tools turn into PNG, creating
/// its directory.
pub fn save(surface: &Surface, path: &std::path::Path) {
    use std::io::Write;
    let mut out = Vec::with_capacity((surface.width() * surface.height() * 3) as usize + 32);
    write!(out, "P6\n{} {}\n255\n", surface.width(), surface.height()).unwrap();
    for px in surface.pixels().as_chunks::<4>().0 {
        out.extend_from_slice(&px[..3]);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(path, out).unwrap();
}
