//! Video pictures: 8-bit I420 at the stream's own size, drawn scaled into a
//! rectangle and converted from the colours the stream is in. A recorder keeps
//! the picture for the GPU, which samples and converts it exactly as this CPU
//! path does, step for step in f32 (see app/src/video.wgsl).

use super::sample::{Axis, Tap, lerp};
use super::{Color, Edge, Rect, Surface, blend};
use std::sync::Arc;

/// The most taps a side: every texel row of a screen shared into a small tile
/// still counts towards one.
const MOST: u32 = 3;

/// What the numbers of a picture stand for: the standard that took its colours
/// apart, and whether they use all of 0 to 255 instead of the studio range.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Colours {
    pub matrix: Matrix,
    pub full: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Matrix {
    /// Calls, and most films below 720 lines.
    #[default]
    Bt601,
    Bt709,
    Bt2020,
}
impl Colours {
    /// As the GPU is told, which has the same rows in the same order.
    pub fn code(self) -> u32 {
        self.matrix as u32 + 3 * u32::from(self.full)
    }
    /// What V counts for in red, U and V in green, and U in blue.
    fn row(self) -> [f32; 4] {
        [
            [1.596027, 0.391762, 0.812968, 2.017232],
            [1.792741, 0.213249, 0.532909, 2.112402],
            [1.678674, 0.187326, 0.650424, 2.141772],
            [1.402, 0.344136, 0.714136, 1.772],
            [1.5748, 0.187324, 0.468124, 1.8556],
            [1.4746, 0.164553, 0.571353, 1.8814],
        ][self.code() as usize]
    }
}

/// One video picture: 8-bit I420 at the stream's own size.
#[derive(Clone)]
pub struct Yuv {
    pub width: u32,
    pub height: u32,
    /// Pictures of one stream share one texture set on the GPU.
    pub stream: u64,
    /// Unique per picture: the GPU uploads each serial once.
    pub serial: u64,
    pub colours: Colours,
    /// Y (width*height), then U, then V (each ((width+1)/2)*((height+1)/2)), tightly packed.
    pub data: Arc<[u8]>,
}

impl Yuv {
    /// The Y, U and V planes, or None unless both sides are at least 1 and
    /// `data` holds exactly the three planes.
    pub fn planes(&self) -> Option<[&[u8]; 3]> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let luma = (self.width as usize).checked_mul(self.height as usize)?;
        let chroma =
            (self.width.div_ceil(2) as usize).checked_mul(self.height.div_ceil(2) as usize)?;
        if self.data.len() != luma.checked_add(chroma.checked_mul(2)?)? {
            return None;
        }
        let (y, rest) = self.data.split_at(luma);
        let (u, v) = rest.split_at(chroma);
        Some([y, u, v])
    }
}

// A picture's pixels would fill any log or failed assertion that printed them.
impl std::fmt::Debug for Yuv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Yuv")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("stream", &self.stream)
            .field("serial", &self.serial)
            .field("colours", &self.colours)
            .field("data", &format_args!("{} bytes", self.data.len()))
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// Fills the rectangle, cropped about the picture's middle.
    Cover,
    /// The whole picture, centred, with bars where the shapes differ.
    Contain,
}

/// A video the recorder holds for the GPU, at the index of its placeholder command.
#[derive(Clone, Debug)]
pub struct Video {
    pub command: usize,
    pub frame: Yuv,
    /// The rectangle the corners round on.
    pub rect: Rect,
    /// Where the whole picture lands, scaled: larger than `rect` when
    /// covering, inside it when contained.
    pub dest: Rect,
    /// The corner radius, already within half the rectangle's shorter side.
    pub radius: u32,
}

impl Surface {
    /// Draws `frame` in `rect`. Cover crops it about its middle; Contain keeps it whole, centred.
    /// Corners round by `radius` on `rect`'s edges as `rounded` rounds them, so a contained
    /// picture is cut only where it reaches them. False, with nothing drawn, for a malformed frame.
    /// `rect` and `radius` are logical; the picture is scaled straight to device pixels.
    pub fn video(&mut self, rect: Rect, frame: &Yuv, fit: Fit, radius: u32) -> bool {
        let Some(planes) = frame.planes() else {
            return false;
        };
        let (rect, radius) = (self.device(rect), self.device_length(radius));
        if rect.width == 0 || rect.height == 0 {
            return true;
        }
        let dest = place(rect, frame.width, frame.height, fit);
        let Some(area) = rect
            .intersection(dest)
            .and_then(|a| a.intersection(self.clip))
        else {
            return true;
        };
        let radius = radius.min(rect.width.min(rect.height) / 2);
        // The clip, in device pixels, narrowed to the picture while it draws.
        let previous = self.clip;
        if self.recording.is_some() {
            // A transparent placeholder holds the video's place in
            // painter's order; its clip is the drawn area.
            let command = self.commands().len();
            self.clip = previous.intersection(dest).unwrap_or_default();
            self.record(rect, Color::default(), 0, None, None);
            self.clip = previous;
            debug_assert_eq!(self.commands().get(command).map(|c| c.clip), Some(area));
            let rec = self.recording.as_mut().unwrap();
            rec.videos.push(Video {
                command,
                frame: frame.clone(),
                rect,
                dest,
                radius,
            });
            return true;
        }
        let sizes = {
            let half = (frame.width.div_ceil(2), frame.height.div_ceil(2));
            [(frame.width, frame.height), half, half]
        };
        let left = i64::from(area.x) - i64::from(dest.x);
        let top = i64::from(area.y) - i64::from(dest.y);
        let columns = sizes.map(|(w, _)| Axis::new(w, dest.width, left, area.width, MOST));
        let lines = sizes.map(|(_, h)| Axis::new(h, dest.height, top, area.height, MOST));
        let (first_x, first_y) = (
            (i64::from(area.x) - i64::from(rect.x)) as usize,
            (i64::from(area.y) - i64::from(rect.y)) as usize,
        );
        let (width, height) = (rect.width as usize, rect.height as usize);
        let radius = radius as usize;
        self.clip = previous.intersection(dest).unwrap_or_default();
        self.rows(rect, |x, y, pixels| {
            let edge = Edge::new(y.min(height - 1 - y), radius, 0);
            let line = y - first_y;
            for (i, pixel) in pixels.iter_mut().enumerate() {
                let coverage = edge.coverage((x + i).min(width - 1 - (x + i)));
                if coverage == 0 {
                    continue;
                }
                let column = x + i - first_x;
                let [luma, u, v] = std::array::from_fn(|p| {
                    sample(
                        planes[p],
                        sizes[p].0 as usize,
                        columns[p].at(column),
                        lines[p].at(line),
                    )
                });
                let [r, g, b] = rgb(luma, u, v, frame.colours);
                blend(pixel, Color::rgba(r, g, b, 255), coverage);
            }
        });
        self.clip = previous;
        true
    }

    /// Recorder only: this frame's videos, in command order.
    pub fn videos(&self) -> &[Video] {
        self.recording.as_ref().map_or(&[], |rec| &rec.videos)
    }
}

/// Where a `w` by `h` picture lands for `rect`, in integers, as the GPU
/// takes it from [Video::dest].
fn place(rect: Rect, w: u32, h: u32, fit: Fit) -> Rect {
    let (w, h) = (u64::from(w), u64::from(h));
    let (rw, rh) = (u64::from(rect.width), u64::from(rect.height));
    let wider = w * rh > h * rw;
    let (dw, dh) = match (fit, wider) {
        (Fit::Cover, true) => (rw.max((w * rh + h / 2) / h), rh),
        (Fit::Cover, false) => (rw, rh.max((h * rw + w / 2) / w)),
        (Fit::Contain, true) => (rw, ((h * rw + w / 2) / w).max(1)),
        (Fit::Contain, false) => (((w * rh + h / 2) / h).max(1), rh),
    };
    let (dw, dh) = (dw.min(u64::from(u32::MAX)), dh.min(u64::from(u32::MAX)));
    // Cover grows past the rectangle and Contain stays inside it; either
    // way the picture's middle sits on the rectangle's.
    let offset = |at: i32, outer: u64, inner: u64| {
        let shift = if inner > outer {
            -(((inner - outer) / 2) as i64)
        } else {
            ((outer - inner) / 2) as i64
        };
        (i64::from(at) + shift).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    };
    Rect::new(
        offset(rect.x, rw, dw),
        offset(rect.y, rh, dh),
        dw as u32,
        dh as u32,
    )
}

/// The mean of the bilinear taps, rows outermost, in 0..255.
fn sample(plane: &[u8], stride: usize, columns: &[Tap], lines: &[Tap]) -> f32 {
    let mut sum = 0.0f32;
    for line in lines {
        let (upper, lower) = (&plane[line.a * stride..], &plane[line.b * stride..]);
        for c in columns {
            let top = lerp(f32::from(upper[c.a]), f32::from(upper[c.b]), c.f);
            let bottom = lerp(f32::from(lower[c.a]), f32::from(lower[c.b]), c.f);
            sum += lerp(top, bottom, line.f);
        }
    }
    sum / (columns.len() * lines.len()) as f32
}

/// To RGB, rounded to the nearest step.
fn rgb(y: f32, u: f32, v: f32, colours: Colours) -> [u8; 3] {
    let (u, v) = (u - 128.0, v - 128.0);
    let y = if colours.full {
        y
    } else {
        1.164383 * (y - 16.0)
    };
    let [red, green_u, green_v, blue] = colours.row();
    let channel = |x: f32| x.clamp(0.0, 255.0).round() as u8;
    [
        channel(y + red * v),
        channel(y - green_u * u - green_v * v),
        channel(y + blue * u),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(width: u32, height: u32, luma: impl Fn(u32, u32) -> u8, chroma: (u8, u8)) -> Yuv {
        let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
        let mut data = Vec::new();
        for y in 0..height {
            data.extend((0..width).map(|x| luma(x, y)));
        }
        data.extend(std::iter::repeat_n(chroma.0, (cw * ch) as usize));
        data.extend(std::iter::repeat_n(chroma.1, (cw * ch) as usize));
        Yuv {
            width,
            height,
            stream: 7,
            serial: 1,
            colours: Colours::default(),
            data: data.into(),
        }
    }

    const STUDIO: Colours = Colours {
        matrix: Matrix::Bt601,
        full: false,
    };

    fn grey(y: u8) -> [u8; 4] {
        let [r, g, b] = rgb(f32::from(y), 128.0, 128.0, STUDIO);
        [r, g, b, 255]
    }

    fn pixel(s: &Surface, x: u32, y: u32) -> [u8; 4] {
        s.pixels().as_chunks::<4>().0[(y * s.width() + x) as usize]
    }

    #[test]
    fn studio_range_converts_to_full_range_rgb() {
        assert_eq!(rgb(235.0, 128.0, 128.0, STUDIO), [255, 255, 255]);
        assert_eq!(rgb(16.0, 128.0, 128.0, STUDIO), [0, 0, 0]);
        let red = rgb(81.0, 90.0, 240.0, STUDIO);
        for (got, want) in red.into_iter().zip([255u8, 0, 0]) {
            assert!(got.abs_diff(want) <= 2, "{red:?}");
        }
        // Out of range values are held to it.
        assert_eq!(rgb(255.0, 255.0, 255.0, STUDIO)[0], 255);
        assert_eq!(rgb(0.0, 0.0, 0.0, STUDIO)[0], 0);
    }

    /// Pure red, green, blue and a grey, taken apart by each standard's own
    /// weights, come back whole.
    #[test]
    fn every_standard_and_range_gives_the_colour_it_took_apart() {
        for (matrix, red, blue) in [
            (Matrix::Bt601, 0.299, 0.114),
            (Matrix::Bt709, 0.2126, 0.0722),
            (Matrix::Bt2020, 0.2627, 0.0593),
        ] {
            for full in [false, true] {
                let (black, luma, chroma) = if full {
                    (0.0, 255.0, 255.0)
                } else {
                    (16.0, 219.0, 224.0)
                };
                for want in [[255u8, 0, 0], [0, 255, 0], [0, 0, 255], [90, 90, 90]] {
                    let [r, g, b] = want.map(|c| f32::from(c) / 255.0);
                    let y = red * r + (1.0 - red - blue) * g + blue * b;
                    let u = (b - y) / (2.0 * (1.0 - blue));
                    let v = (r - y) / (2.0 * (1.0 - red));
                    let colours = Colours { matrix, full };
                    let got = rgb(
                        black + luma * y,
                        128.0 + chroma * u,
                        128.0 + chroma * v,
                        colours,
                    );
                    for (got, want) in got.into_iter().zip(want) {
                        assert!(got.abs_diff(want) <= 1, "{colours:?}: {got} for {want}");
                    }
                }
            }
        }
    }

    #[test]
    fn cover_and_contain_place_wide_and_tall_pictures() {
        let rect = Rect::new(10, 20, 100, 100);
        assert_eq!(
            place(rect, 200, 100, Fit::Cover),
            Rect::new(-40, 20, 200, 100)
        );
        assert_eq!(
            place(rect, 200, 100, Fit::Contain),
            Rect::new(10, 45, 100, 50)
        );
        assert_eq!(
            place(rect, 100, 200, Fit::Cover),
            Rect::new(10, -30, 100, 200)
        );
        assert_eq!(
            place(rect, 100, 200, Fit::Contain),
            Rect::new(35, 20, 50, 100)
        );
        // Rounded to the nearest pixel and centred, the odd one left over
        // on the far side.
        let stage = Rect::new(0, 0, 1000, 620);
        assert_eq!(
            place(stage, 1920, 1080, Fit::Cover),
            Rect::new(-51, 0, 1102, 620)
        );
        assert_eq!(
            place(stage, 1920, 1080, Fit::Contain),
            Rect::new(0, 28, 1000, 563)
        );
        // The same shape fills the rectangle either way.
        let same = Rect::new(5, 5, 640, 360);
        assert_eq!(place(same, 1920, 1080, Fit::Cover), same);
        assert_eq!(place(same, 1920, 1080, Fit::Contain), same);
        // A sliver of a picture still lands a pixel wide.
        assert_eq!(place(rect, 1, 4000, Fit::Contain).width, 1);
    }

    #[test]
    fn rounded_corners_leave_the_corner_pixel_unpainted() {
        let white = frame(64, 36, |_, _| 235, (128, 128));
        let mut s = Surface::new(40, 30);
        s.clear(Color::rgb(0, 0, 255));
        assert!(s.video(Rect::new(0, 0, 40, 30), &white, Fit::Cover, 10));
        assert_eq!(pixel(&s, 0, 0), [0, 0, 255, 255]);
        assert_eq!(pixel(&s, 39, 29), [0, 0, 255, 255]);
        assert_eq!(pixel(&s, 20, 15), [255, 255, 255, 255]);
        assert_eq!(pixel(&s, 20, 0), [255, 255, 255, 255]);
        // Coverage as a rounded rectangle of the same radius gives it.
        let mut shape = Surface::new(40, 30);
        shape.clear(Color::rgb(0, 0, 255));
        shape.rounded(Rect::new(0, 0, 40, 30), 10, Color::rgb(255, 255, 255));
        assert_eq!(s.pixels(), shape.pixels());
    }

    #[test]
    fn contain_leaves_the_bars_and_cuts_only_corners_it_reaches() {
        let white = frame(64, 32, |_, _| 235, (128, 128));
        let mut s = Surface::new(40, 40);
        s.clear(Color::rgb(0, 0, 255));
        assert!(s.video(Rect::new(0, 0, 40, 40), &white, Fit::Contain, 8));
        // Drawn 40 by 20 from row 10: the bars keep the background.
        assert_eq!(pixel(&s, 20, 9), [0, 0, 255, 255]);
        assert_eq!(pixel(&s, 20, 30), [0, 0, 255, 255]);
        assert_eq!(pixel(&s, 20, 10), [255, 255, 255, 255]);
        // The picture's own corners lie below the rounded ones: whole.
        assert_eq!(pixel(&s, 0, 10), [255, 255, 255, 255]);
        assert_eq!(pixel(&s, 39, 29), [255, 255, 255, 255]);
    }

    #[test]
    fn a_malformed_frame_draws_nothing() {
        let good = frame(4, 4, |_, _| 100, (128, 128));
        let short = Yuv {
            data: good.data[1..].into(),
            ..good.clone()
        };
        let empty = Yuv {
            width: 0,
            data: Arc::from([]),
            ..good.clone()
        };
        let long = Yuv {
            data: [&good.data[..], &[0u8][..]].concat().into(),
            ..good.clone()
        };
        let mut s = Surface::new(8, 8);
        let mut rec = Surface::recorder(8, 8);
        for bad in [&short, &empty, &long] {
            assert_eq!(bad.planes(), None);
            assert!(!s.video(Rect::new(0, 0, 8, 8), bad, Fit::Cover, 0));
            assert!(!rec.video(Rect::new(0, 0, 8, 8), bad, Fit::Cover, 0));
        }
        assert!(s.pixels().iter().all(|&b| b == 0));
        assert!(rec.commands().is_empty() && rec.videos().is_empty());
        // Odd sides round the chroma planes up.
        let odd = frame(3, 5, |_, _| 50, (128, 128));
        assert_eq!(odd.planes().map(|p| p.map(<[u8]>::len)), Some([15, 6, 6]));
        // An empty rectangle or one clipped away records nothing.
        assert!(rec.video(Rect::new(0, 0, 0, 8), &good, Fit::Cover, 0));
        assert!(rec.video(Rect::new(9, 0, 8, 8), &good, Fit::Cover, 0));
        assert!(rec.commands().is_empty() && rec.videos().is_empty());
        assert!(s.videos().is_empty());
    }

    #[test]
    fn the_recorder_holds_a_placeholder_and_the_picture() {
        let wide = frame(64, 32, |x, _| x as u8 + 16, (128, 128));
        let mut rec = Surface::recorder(100, 100);
        rec.fill(Rect::new(0, 0, 100, 100), Color::rgb(1, 2, 3));
        let rect = Rect::new(10, 10, 60, 60);
        rec.with_clip(Rect::new(0, 0, 50, 100), |s| {
            assert!(s.video(rect, &wide, Fit::Contain, 500));
        });
        rec.fill(Rect::new(20, 20, 5, 5), Color::rgb(9, 9, 9));
        assert_eq!(rec.commands().len(), 3);
        let [video] = rec.videos() else {
            panic!("{:?}", rec.videos());
        };
        assert_eq!(video.command, 1);
        assert_eq!(video.rect, rect);
        assert_eq!(video.dest, Rect::new(10, 25, 60, 30));
        assert_eq!(video.radius, 30);
        assert!(Arc::ptr_eq(&video.frame.data, &wide.data));
        let placeholder = rec.commands()[1];
        assert_eq!(
            placeholder,
            crate::paint::Command {
                rect,
                clip: Rect::new(10, 25, 40, 30),
                color: Color::default(),
                radius: 0,
                stroke: None,
                picture: None,
                mask: None,
                blur: 0,
            }
        );
        assert!(rec.sprites().is_empty());
        rec.reset();
        assert!(rec.videos().is_empty() && rec.commands().is_empty());
    }

    /// At a HiDPI scale the picture lands on device pixels, as every other
    /// op does: the CPU fills each device pixel of the rectangle, and the
    /// recorder holds the device's rectangle and radius.
    #[test]
    fn a_scaled_surface_draws_the_picture_at_device_pixels() {
        let flat = frame(16, 9, |_, _| 180, (128, 128));
        let mut s = Surface::scaled(50, 30, 2.);
        assert!(s.video(Rect::new(3, 5, 40, 20), &flat, Fit::Cover, 0));
        let width = s.device_width();
        let at = |x: u32, y: u32| s.pixels().as_chunks::<4>().0[(y * width + x) as usize];
        assert_eq!(at(6, 10), grey(180));
        assert_eq!(at(85, 49), grey(180));
        assert_eq!(at(86, 49), [0; 4]);
        assert_eq!(at(6, 50), [0; 4]);
        assert_eq!(at(5, 10), [0; 4]);

        let mut rec = Surface::scaled_recorder(100, 100, 1.5, 4096);
        let rect = Rect::new(10, 11, 60, 33);
        assert!(rec.video(rect, &flat, Fit::Contain, 4));
        let device = rec.device(rect);
        assert_eq!(device, Rect::new(15, 17, 90, 49));
        let [video] = rec.videos() else {
            panic!("{:?}", rec.videos());
        };
        assert_eq!((video.rect, video.radius), (device, 6));
        assert_eq!(rec.commands()[video.command].rect, device);
    }

    #[test]
    fn a_full_hd_picture_never_takes_sprite_space() {
        let (w, h) = (1920u32, 1080u32);
        let full = Yuv {
            width: w,
            height: h,
            stream: 1,
            serial: 1,
            colours: Colours::default(),
            data: vec![128; (w * h + 2 * (w / 2) * (h / 2)) as usize].into(),
        };
        let mut rec = Surface::recorder(2560, 1440);
        for _ in 0..4 {
            assert!(rec.video(Rect::new(0, 0, 2560, 1440), &full, Fit::Contain, 0));
        }
        assert_eq!(rec.refused_images(), 0);
        assert!(rec.sprites().is_empty());
        assert_eq!(rec.videos().len(), 4);
    }

    #[test]
    fn halving_a_checker_keeps_its_blocks_and_quartering_averages_them() {
        // Two by two blocks of black and white.
        let checker = frame(
            8,
            8,
            |x, y| if (x / 2 + y / 2) % 2 == 0 { 16 } else { 235 },
            (128, 128),
        );
        let mut half = Surface::new(4, 4);
        assert!(half.video(Rect::new(0, 0, 4, 4), &checker, Fit::Cover, 0));
        for y in 0..4 {
            for x in 0..4 {
                let want = if (x + y) % 2 == 0 { 16 } else { 235 };
                assert_eq!(pixel(&half, x, y), grey(want), "({x}, {y})");
            }
        }
        // A quarter: each pixel holds two blocks of each, the middle grey.
        let mut quarter = Surface::new(2, 2);
        assert!(quarter.video(Rect::new(0, 0, 2, 2), &checker, Fit::Cover, 0));
        let mid = rgb((16.0 + 235.0) / 2.0, 128.0, 128.0, STUDIO);
        for y in 0..2 {
            for x in 0..2 {
                assert_eq!(pixel(&quarter, x, y)[..3], mid, "({x}, {y})");
            }
        }
        // One texel lines on a sixth: three taps a side still see them all.
        let lines = frame(12, 12, |x, _| if x % 2 == 0 { 16 } else { 235 }, (128, 128));
        let columns = Axis::new(12, 2, 0, 2, MOST);
        assert_eq!(columns.at(0).len(), 3);
        let mut sixth = Surface::new(2, 2);
        assert!(sixth.video(Rect::new(0, 0, 2, 2), &lines, Fit::Cover, 0));
        for (got, want) in pixel(&sixth, 1, 1).into_iter().zip(mid) {
            assert!(got.abs_diff(want) <= 1, "{got} {want}");
        }
    }

    #[test]
    fn one_to_one_reproduces_the_luma_exactly() {
        let mut seed = 12345u32;
        let values: Vec<u8> = (0..48 * 27)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                16 + ((seed >> 16) % 220) as u8
            })
            .collect();
        let noise = frame(48, 27, |x, y| values[(y * 48 + x) as usize], (128, 128));
        let mut s = Surface::new(60, 40);
        assert!(s.video(Rect::new(5, 6, 48, 27), &noise, Fit::Cover, 0));
        for y in 0..27 {
            for x in 0..48 {
                let want = grey(values[(y * 48 + x) as usize]);
                assert_eq!(pixel(&s, x + 5, y + 6), want, "({x}, {y})");
            }
        }
        // And each tap lands on a whole texel with nothing of the next.
        let axis = Axis::new(48, 48, 0, 48, MOST);
        assert!((0..48).all(|i| matches!(axis.at(i), [t] if t.a == i && t.f == 0.0)));
    }
}
