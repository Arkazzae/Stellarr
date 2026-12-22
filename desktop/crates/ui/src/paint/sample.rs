//! Pictures drawn larger or smaller than they are. Each drawn pixel takes
//! the mean of bilinear taps spread evenly over what it covers: one a side,
//! and one more for every time the picture shrinks by two, so no line of it
//! is skipped. At its own size every tap falls on one texel and the picture
//! keeps its pixels. The GPU takes the same taps (see app/src/ui.wgsl and
//! video.wgsl), so no scaled copy is made or kept anywhere.
use super::{Color, Edge, Rect, Surface, blend};

/// The most taps a side: every line still counts at a sixteenth.
const MOST: u32 = 8;

/// One bilinear tap along an axis: the two neighbouring texels, already
/// held to the picture, and the weight of the second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Tap {
    pub a: usize,
    pub b: usize,
    pub f: f32,
}

/// The taps along one axis for a run of drawn pixels, `n` to each.
pub(super) struct Axis {
    n: usize,
    taps: Vec<Tap>,
}

impl Axis {
    /// `size` texels drawn over `drawn` pixels, for the pixels `from` to
    /// `from + count` counted from the picture's first, with up to `most`
    /// taps to each.
    pub(super) fn new(size: u32, drawn: u32, from: i64, count: u32, most: u32) -> Self {
        let n = u64::from(size).div_ceil(2 * u64::from(drawn));
        let n = n.clamp(1, most.into()) as usize;
        let s = size as f32 / drawn as f32;
        let last = i64::from(size) - 1;
        let mut taps = Vec::with_capacity(n * count as usize);
        for l in from..from + i64::from(count) {
            for i in 0..n {
                let t = (l as f32 + (i as f32 + 0.5) / n as f32) * s - 0.5;
                let t0 = t.floor();
                let at = t0 as i64;
                taps.push(Tap {
                    a: at.clamp(0, last) as usize,
                    b: (at + 1).clamp(0, last) as usize,
                    f: t - t0,
                });
            }
        }
        Self { n, taps }
    }

    pub(super) fn at(&self, k: usize) -> &[Tap] {
        &self.taps[k * self.n..(k + 1) * self.n]
    }
}

pub(super) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// `width` by `height` texels of a picture whose rows are `stride` long,
/// from the first one in `rgba`.
pub(super) struct Texels<'a> {
    pub rgba: &'a [u8],
    pub stride: usize,
    pub width: u32,
    pub height: u32,
}

impl Texels<'_> {
    fn texel(&self, x: usize, y: usize) -> [u8; 4] {
        self.rgba.as_chunks::<4>().0[y * self.stride + x]
    }

    /// The mean of the taps. Colours count by their alpha, so what a clear
    /// texel hides never shows at an edge.
    fn mean(&self, columns: &[Tap], lines: &[Tap]) -> Color {
        let soft = |x, y| {
            let c = self.texel(x, y).map(f32::from);
            [c[0] * c[3], c[1] * c[3], c[2] * c[3], c[3]]
        };
        let mut sum = [0f32; 4];
        for line in lines {
            for c in columns {
                let (a, b) = (soft(c.a, line.a), soft(c.b, line.a));
                let (d, e) = (soft(c.a, line.b), soft(c.b, line.b));
                for (k, sum) in sum.iter_mut().enumerate() {
                    *sum += lerp(lerp(a[k], b[k], c.f), lerp(d[k], e[k], c.f), line.f);
                }
            }
        }
        let [r, g, b, a] = sum;
        if a <= 0. {
            return Color::default();
        }
        let [r, g, b] = [r, g, b].map(|v| (v / a).round() as u8);
        let taps = (columns.len() * lines.len()) as f32;
        Color::rgba(r, g, b, (a / taps).round() as u8)
    }
}

impl Surface {
    /// Draws `from` over `r`, in device pixels, with corners rounded by
    /// `radius`, or as a circle when `round`.
    pub(super) fn draw_texels(&mut self, r: Rect, from: &Texels, radius: u32, round: bool) {
        let Some(area) = self.clip.intersection(r) else {
            return;
        };
        let left = i64::from(area.x) - i64::from(r.x);
        let top = i64::from(area.y) - i64::from(r.y);
        let columns = Axis::new(from.width, r.width, left, area.width, MOST);
        let lines = Axis::new(from.height, r.height, top, area.height, MOST);
        let same = (from.width, from.height) == (r.width, r.height);
        let (width, height) = (r.width as usize, r.height as usize);
        self.rows(r, |x, y, row| {
            let edge = Edge::new(y.min(height - 1 - y), radius as usize, 0);
            for (i, pixel) in row.iter_mut().enumerate() {
                let x = x + i;
                if round {
                    let dx = (2 * x + 1) as f32 / width as f32 - 1.;
                    let dy = (2 * y + 1) as f32 / height as f32 - 1.;
                    if dx * dx + dy * dy > 1. {
                        continue;
                    }
                }
                let coverage = edge.coverage(x.min(width - 1 - x));
                if coverage == 0 {
                    continue;
                }
                let color = if same {
                    let [r, g, b, a] = from.texel(x, y);
                    Color::rgba(r, g, b, a)
                } else {
                    from.mean(columns.at(i), lines.at(y - top as usize))
                };
                blend(pixel, color, coverage);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `rgba` drawn over a black surface `to` large, and what it holds.
    fn drawn(rgba: &[u8], (w, h): (u32, u32), to: (u32, u32)) -> Vec<[u8; 4]> {
        let mut s = Surface::new(to.0, to.1);
        s.clear(Color::rgb(0, 0, 0));
        assert!(s.bitmap(Rect::new(0, 0, to.0, to.1), w, h, rgba, false));
        s.pixels().as_chunks::<4>().0.to_vec()
    }

    #[test]
    fn a_picture_at_its_own_size_keeps_every_pixel() {
        let rgba: Vec<u8> = (0..7 * 5)
            .flat_map(|i| [i * 37 % 251, i * 91 % 241, i * 7, 255].map(|v| v as u8))
            .collect();
        assert_eq!(drawn(&rgba, (7, 5), (7, 5)).concat(), rgba);
    }

    #[test]
    fn a_shrunk_picture_counts_every_line_of_it() {
        // One line in four is white. Taken a pixel at a time, a picture at
        // a third of its size would show some of them whole and lose the
        // rest; each drawn line holds about the quarter it should.
        for (side, drawn_at) in [(120, 60), (120, 40), (120, 37), (120, 12), (120, 8)] {
            let rgba: Vec<u8> = (0..side * side)
                .flat_map(|i| {
                    [if i / side % 4 == 0 { 255 } else { 0 }; 3]
                        .into_iter()
                        .chain([255])
                })
                .collect();
            let seen = drawn(&rgba, (side, side), (drawn_at, drawn_at));
            let mean = seen.iter().map(|p| u32::from(p[0])).sum::<u32>() / seen.len() as u32;
            assert!((58..=70).contains(&mean), "{drawn_at}: {mean}");
            if drawn_at < 40 {
                let most = seen.iter().map(|p| p[0]).max().unwrap();
                assert!(most < 128, "{drawn_at}: a line stands out at {most}");
            }
        }
        // Halved, a drawn pixel is the mean of the four it covers.
        let rgba = [
            [10, 0, 0, 255],
            [20, 0, 0, 255],
            [30, 0, 0, 255],
            [40, 0, 0, 255],
        ]
        .concat();
        assert_eq!(drawn(&rgba, (2, 2), (1, 1)), [[25, 0, 0, 255]]);
    }

    #[test]
    fn a_grown_picture_blends_from_pixel_to_pixel() {
        let rgba = [[0, 0, 0, 255], [240, 0, 0, 255]].concat();
        let row: Vec<u8> = drawn(&rgba, (2, 1), (16, 1)).iter().map(|p| p[0]).collect();
        assert!(row.is_sorted(), "{row:?}");
        // Its ends keep their colours, and no step is a jump.
        assert_eq!((row[0], row[15]), (0, 240));
        assert!(row.windows(2).all(|w| w[1] - w[0] <= 30), "{row:?}");
    }

    #[test]
    fn what_a_clear_pixel_hides_never_shows() {
        // Red beside clear green, over black: the edge is a darker red.
        let rgba = [[200, 0, 0, 255], [0, 255, 0, 0]].concat();
        for to in [(9, 3), (1, 1)] {
            let seen = drawn(&rgba, (2, 1), to);
            assert!(seen.iter().all(|p| p[1] == 0), "{seen:?}");
            assert!(seen.iter().any(|p| (60..140).contains(&p[0])), "{seen:?}");
        }
    }
}
