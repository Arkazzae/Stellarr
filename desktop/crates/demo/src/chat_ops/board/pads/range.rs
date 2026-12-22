//! The browser's own range input as Chrome draws it in the accent: the web
//! gives the board's volume no look of its own.
use super::*;

/// How much lighter a press makes the accent, and the pointer darker.
const SHADE: f32 = 0.11;

/// `c` with its lightness moved by `by`, its hue and saturation as they are
/// in HSL.
fn shaded(c: Color, by: f32) -> Color {
    let part = [c.r, c.g, c.b].map(|v| f32::from(v) / 255.);
    let most = part[0].max(part[1]).max(part[2]);
    let least = part[0].min(part[1]).min(part[2]);
    let from = (most + least) / 2.;
    let to = (from + by).clamp(0., 1.);
    let spread = |light: f32| (1. - (2. * light - 1.).abs()).max(0.001);
    let more = spread(to) / spread(from);
    let [r, g, b] = part.map(|v| ((to + (v - from) * more) * 255.).round() as u8);
    Color::rgb(r, g, b)
}

/// The range in `r` at `share` of its way, with the thumb inside its ends.
pub(super) fn paint(s: &mut Surface, r: Rect, share: f32, accent: Color, hot: bool, held: bool) {
    let grey = |v: u8, a: u8| Color::rgba(v, v, v, a);
    let (by, rest, line) = match (held, hot) {
        (true, _) => (SHADE, 0xf5, 0x8d),
        (_, true) => (-SHADE, 0xe5, 0x4f),
        _ => (0., 0xef, 0x76),
    };
    let accent = shaded(accent, by);
    let middle = r.y + r.height as i32 / 2;
    let track = Rect::new(r.x + 1, middle - 4, r.width.saturating_sub(2), 8);
    let travel = track.width.saturating_sub(16) as f32;
    let along = (travel * share.clamp(0., 1.)).round() as u32;
    s.rounded(track, 4, grey(rest, 255));
    let done = Rect::new(track.x, track.y, along + 8, 8);
    s.with_clip(done, |s| s.rounded(track, 4, accent));
    s.border(track, 4, 1, grey(line, 128));
    let thumb = Rect::new(track.x + along as i32, middle - 8, 16, 16);
    s.rounded(thumb, 8, accent);
}

#[test]
fn the_accent_shades_as_chrome_shades_it() {
    // Read off the web's pictures, dark and light.
    for (rest, hot, held) in [
        ([111, 101, 209], [71, 58, 196], [151, 144, 222]),
        ([75, 68, 144], [55, 50, 106], [99, 91, 177]),
    ] {
        for (by, want) in [(-SHADE, hot), (SHADE, held)] {
            let got = shaded(Color::rgb(rest[0], rest[1], rest[2]), by);
            let near = [got.r, got.g, got.b]
                .iter()
                .zip(want)
                .all(|(a, b)| a.abs_diff(b) <= 1);
            assert!(near, "{got:?} for {want:?}");
        }
    }
}
