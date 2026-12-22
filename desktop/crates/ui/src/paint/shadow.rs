//! Drop shadows as the browser draws them: the box with its round corners,
//! blurred by a normal curve of half the blur's length. Every pixel's share
//! is worked out by itself, so one command draws the whole shadow and it
//! falls off without a step at any size.
//!
//! A straight strip blurs into the product of two one-dimensional blurs. The
//! box is cut into nine of them: the part between its corners, and eight that
//! follow the arcs, each as wide as its piece of the arc on average. The
//! result is within a fifth of one of 255 steps of the exact blur for the
//! cards here, and within three for a slider's knob. The shader does the same
//! sum (app/src/ui.wgsl, `shadow`).
use super::{Color, Command, Edge, Rect, Surface, blend};
use std::f32::consts::FRAC_1_SQRT_2;

/// How far up the arc each strip ends, and its mean half width there, for a
/// radius of 1: the sines of eight equal steps of a quarter turn, and the
/// mean cosine over each step's height.
const RISE: [f32; 8] = [
    0.1950903,
    0.3826834,
    0.5555702,
    FRAC_1_SQRT_2,
    0.8314696,
    0.9238795,
    0.9807853,
    1.,
];
const SPAN: [f32; 8] = [
    0.9936199, 0.9556887, 0.8813163, 0.773443, 0.6364012, 0.4759401, 0.299951, 0.1303122,
];

/// The error function, to five parts in ten thousand at worst.
fn erf(x: f32) -> f32 {
    // Past 4 it is 1, and the power below would leave the shader's range.
    let a = x.abs().min(4.);
    let d = 1. + a * (0.278393 + a * (0.230389 + a * (0.000972 + a * 0.078108)));
    (1. - 1. / (d * d * d * d)).copysign(x)
}

/// A blur's standard deviation and how far a shadow of it is drawn past its
/// box, where less than one part in seven hundred of it is left, for
/// [Command::blur].
fn lengths(blur: u32) -> (f32, u32) {
    (blur as f32 / 128., (3 * blur).div_ceil(128))
}

impl Command {
    /// The standard deviation of a shadow's blur and how far `rect` runs past
    /// the box that casts it on each side, in device pixels; none for
    /// anything that is not a shadow.
    pub fn shadow(&self) -> Option<(f32, u32)> {
        (self.blur != 0).then(|| lengths(self.blur))
    }
    /// How far below its box a shadow falls that stays outside it, in device
    /// pixels; none for one that also lies under its box.
    pub fn around(&self) -> Option<u32> {
        self.stroke.filter(|_| self.blur != 0)
    }
}

struct Shape {
    /// Half the grown rectangle, and half the box between its corners.
    middle: [f32; 2],
    straight: [f32; 2],
    radius: f32,
    /// 1 / (σ√2)
    k: f32,
}
impl Shape {
    fn new(rect: Rect, radius: u32, blur: u32) -> Self {
        let (sigma, reach) = lengths(blur);
        let middle = [rect.width, rect.height].map(|side| side as f32 / 2.);
        Self {
            middle,
            straight: middle.map(|half| half - (reach + radius) as f32),
            radius: radius as f32,
            k: FRAC_1_SQRT_2 / sigma,
        }
    }
    /// What a strip `half` to either side of the middle leaves at `v`.
    fn strip(&self, v: f32, half: f32) -> f32 {
        (erf((v + half) * self.k) - erf((v - half) * self.k)) / 2.
    }
    /// Each strip's share across, for the column `x` of the rectangle.
    fn across(&self, x: usize) -> [f32; 9] {
        let v = x as f32 + 0.5 - self.middle[0];
        std::array::from_fn(|i| {
            let out = if i == 0 { 1. } else { SPAN[i - 1] };
            self.strip(v, self.straight[0] + self.radius * out)
        })
    }
    /// Each strip's share down, for the row `y`.
    fn down(&self, y: usize) -> [f32; 9] {
        let v = y as f32 + 0.5 - self.middle[1];
        let up_to = |i: usize| {
            let rise = if i == 0 { 0. } else { RISE[i - 1] };
            self.strip(v, self.straight[1] + self.radius * rise)
        };
        let mut last = 0.;
        std::array::from_fn(|i| {
            let edge = up_to(i);
            edge - std::mem::replace(&mut last, edge)
        })
    }
}

impl Surface {
    /// A soft drop shadow, as CSS `box-shadow: 0 dy blur color` under an
    /// opaque shape. The colour is a literal: a role would replace its alpha.
    pub fn shadow(&mut self, rect: Rect, radius: u32, dy: i32, blur: u32, color: Color) {
        self.cast_shadow(rect, radius, (dy, blur), color, false)
    }
    /// The same under a shape one sees through: as CSS cuts it, nothing of
    /// it lies inside the shape. It falls down, never up.
    pub fn shadow_around(&mut self, rect: Rect, radius: u32, dy: u32, blur: u32, color: Color) {
        self.cast_shadow(rect, radius, (dy as i32, blur), color, true)
    }
    fn cast_shadow(
        &mut self,
        rect: Rect,
        radius: u32,
        (dy, blur): (i32, u32),
        color: Color,
        around: bool,
    ) {
        let bare = self.device(rect);
        let mut rect = bare;
        rect.y += (f64::from(dy) * f64::from(self.scale)).round() as i32;
        let around = around.then_some((rect.y - bare.y) as u32);
        let radius = self.device_length(radius);
        let blur = (f64::from(blur) * f64::from(self.scale) * 64.).round() as u32;
        if blur == 0 {
            return self.rounded_device(rect, radius, color);
        }
        let short = rect.width.min(rect.height);
        if color.a == 0 || short == 0 {
            return;
        }
        let radius = radius.min(short / 2);
        let reach = lengths(blur).1;
        let grown = Rect::new(
            rect.x - reach as i32,
            rect.y - reach as i32,
            rect.width + 2 * reach,
            rect.height + 2 * reach,
        );
        if self.recording.is_some() {
            return self.record_shadow(grown, color, radius, blur, around);
        }
        let Some(area) = self.clip.intersection(grown) else {
            return;
        };
        let color = self.resolve(color);
        let shape = Shape::new(grown, radius, blur);
        let left = (area.x - grown.x) as usize;
        let columns: Vec<_> = (left..left + area.width as usize)
            .map(|x| shape.across(x))
            .collect();
        // How far into the bare box a line is, from the nearer of its edges.
        let inside = |at: i32, length: u32| {
            let far = length as i32 - 1 - at;
            usize::try_from(at.min(far)).ok()
        };
        self.rows(grown, |_, y, row| {
            let down = shape.down(y);
            let depth = around.and_then(|_| inside(grown.y + y as i32 - bare.y, bare.height));
            let edge = depth.map(|depth| Edge::new(depth, radius as usize, 0));
            for ((pixel, across), x) in row.iter_mut().zip(&columns).zip(area.x..) {
                let share: f32 = down.iter().zip(across).map(|(a, b)| a * b).sum();
                let mut share = (share * 255. + 0.5) as u32;
                if let Some((edge, x)) = edge.as_ref().zip(inside(x - bare.x, bare.width)) {
                    share = (share * u32::from(255 - edge.coverage(x)) + 127) / 255;
                }
                blend(pixel, color, share as u8);
            }
        });
    }
}
