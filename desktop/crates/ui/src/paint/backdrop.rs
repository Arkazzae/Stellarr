//! What lies behind an element, blurred: CSS `backdrop-filter`.
//!
//! The box behind is shrunk first, each pixel the mean of a square of
//! `side` pixels, then blurred across and down, and drawn back between its
//! pixels. A wide blur costs little that way and looks the same: shrinking
//! and stretching blur a little themselves, which the Gaussian leaves out.
//! A recorder's renderer takes the same steps (see app/src/blur.wgsl).
use super::{Edge, Rect, Surface, layer};

/// `backdrop-filter: blur() saturate()`, the blur in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Backdrop {
    /// The standard deviation, as in CSS.
    pub blur: f32,
    pub saturate: f32,
}

/// A blur the recorder's renderer makes, at the index of its placeholder
/// command. Lengths are in device pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Behind {
    pub command: usize,
    /// The group it is drawn into, by its place in the list; it shows what
    /// lies behind that group. None at rest: what was drawn before it.
    pub within: Option<usize>,
    /// The rectangle the corners round on, where it is drawn.
    pub rect: Rect,
    pub radius: u32,
    pub sigma: f32,
    pub saturate: f32,
    /// The part of the target behind that is read, mirrored at its edges.
    /// Empty when nothing of it shows.
    pub region: Rect,
    /// From where it is drawn to the target behind: `x' = m0 x + m1 y +
    /// moved0`, `y' = m2 x + m3 y + moved1`.
    pub there: [f32; 4],
    pub moved: [f32; 2],
    /// The bytes of the frame's own sprites used up to here.
    pub sprites: usize,
}

impl Behind {
    /// As it is outside a group, on a target with pixels in `bounds`; one
    /// that closes around it says where it goes instead.
    pub(super) fn resting(self, bounds: Rect) -> Self {
        Self {
            within: None,
            region: self.rect.intersection(bounds).unwrap_or_default(),
            there: [1., 0., 0., 1.],
            moved: [0.; 2],
            ..self
        }
    }
}

/// How a blur is made, for the CPU and the GPU alike.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shrunk {
    /// Pixels to a side of the square each small pixel is the mean of.
    pub side: u32,
    /// The standard deviation that is left, in small pixels.
    pub sigma: f32,
    /// Small pixels the blur reaches to each side.
    pub reach: u32,
    /// Small pixels around the region, holding what its edges mirror.
    pub pad: u32,
    /// The small picture's size, its padding included.
    pub width: u32,
    pub height: u32,
}

impl Shrunk {
    /// For a blur of `sigma` pixels over a region of `width` by `height`.
    pub fn new(sigma: f32, width: u32, height: u32) -> Self {
        // Three small pixels of blur are enough for a straight line
        // between two of them to stay within a level of the curve.
        let mut side = 1;
        while side < 16 && sigma >= 2.9 * (2 * side) as f32 {
            side *= 2;
        }
        // The variance of a square's mean and of the way back.
        let own = if side > 1 {
            (side * side) as f32 / 4.
        } else {
            0.
        };
        let sigma = ((sigma * sigma - own).max(0.).sqrt() / side as f32).max(0.05);
        let reach = (3. * sigma).ceil() as u32;
        let pad = reach + 1;
        Self {
            side,
            sigma,
            reach,
            pad,
            width: width.div_ceil(side) + 2 * pad,
            height: height.div_ceil(side) + 2 * pad,
        }
    }
}

/// The pixel a picture `n` wide has at `i` when its edges mirror it.
fn mirror(i: i64, n: u32) -> usize {
    let n = i64::from(n);
    let i = i.rem_euclid(2 * n);
    (if i < n { i } else { 2 * n - 1 - i }) as usize
}

/// A blurred picture with its alpha multiplied in.
struct Small {
    how: Shrunk,
    pixels: Vec<[u8; 4]>,
}

impl Small {
    /// Blurs `region` of `pixels`, which cover `bounds`.
    fn new(pixels: &[u8], bounds: Rect, region: Rect, sigma: f32) -> Self {
        let how = Shrunk::new(sigma, region.width, region.height);
        let source = pixels.as_chunks::<4>().0;
        let (side, pad) = (how.side as usize, i64::from(how.pad) * i64::from(how.side));
        // Where each source column and row of the small picture is read.
        let along = |length: u32, n: u32, from: i32| -> Vec<usize> {
            (0..i64::from(length) * i64::from(how.side))
                .map(|i| from as usize + mirror(i - pad, n))
                .collect()
        };
        let columns = along(how.width, region.width, region.x - bounds.x);
        let lines = along(how.height, region.height, region.y - bounds.y);
        let width = how.width as usize;
        let count = (side * side) as u32;
        let mut pixels = Vec::with_capacity(width * how.height as usize);
        let mut sums = vec![[0u32; 4]; width];
        for lines in lines.chunks_exact(side) {
            sums.fill([0; 4]);
            for &line in lines {
                let row = &source[line * bounds.width as usize..][..bounds.width as usize];
                for (sum, columns) in sums.iter_mut().zip(columns.chunks_exact(side)) {
                    for &column in columns {
                        let [r, g, b, a] = row[column].map(u32::from);
                        let held = |v: u32| if a == 255 { v } else { (v * a + 127) / 255 };
                        for (sum, v) in sum.iter_mut().zip([held(r), held(g), held(b), a]) {
                            *sum += v;
                        }
                    }
                }
            }
            pixels.extend(
                sums.iter()
                    .map(|sum| sum.map(|v| ((v + count / 2) / count) as u8)),
            );
        }
        let mut small = Self { how, pixels };
        small.spread(true);
        small.spread(false);
        small
    }

    /// The Gaussian along one axis. The outermost `reach` pixels, which
    /// lack neighbours, are left as they are: nothing reads them again.
    fn spread(&mut self, across: bool) {
        let Shrunk { sigma, reach, .. } = self.how;
        let (width, height) = (self.how.width as usize, self.how.height as usize);
        let reach = reach as usize;
        let mut weights: Vec<f32> = (0..=2 * reach)
            .map(|i| {
                let d = i as f32 - reach as f32;
                (-0.5 * d * d / (sigma * sigma)).exp()
            })
            .collect();
        let total: f32 = weights.iter().sum();
        weights.iter_mut().for_each(|w| *w /= total);
        let from = std::mem::take(&mut self.pixels);
        let mut to = from.clone();
        if across {
            for (from, to) in from.chunks_exact(width).zip(to.chunks_exact_mut(width)) {
                for (near, to) in from.windows(weights.len()).zip(&mut to[reach..]) {
                    let mut sum = [0f32; 4];
                    for (w, pixel) in weights.iter().zip(near) {
                        for (sum, &v) in sum.iter_mut().zip(pixel) {
                            *sum += w * f32::from(v);
                        }
                    }
                    *to = sum.map(|v| v.round() as u8);
                }
            }
        } else {
            let mut sums = vec![[0f32; 4]; width];
            for y in reach..height - reach {
                sums.fill([0.; 4]);
                for (i, w) in weights.iter().enumerate() {
                    let near = &from[(y - reach + i) * width..][..width];
                    for (sum, pixel) in sums.iter_mut().zip(near) {
                        for (sum, &v) in sum.iter_mut().zip(pixel) {
                            *sum += w * f32::from(v);
                        }
                    }
                }
                for (to, sum) in to[y * width..][..width].iter_mut().zip(&sums) {
                    *to = sum.map(|v| v.round() as u8);
                }
            }
        }
        self.pixels = to;
    }

    /// The four pixels around a point, counted from the first one's middle.
    fn at(&self, x: f32, y: f32) -> [f32; 4] {
        let last = |n: u32| n as f32 - 1.;
        let (x, y) = (
            x.clamp(0., last(self.how.width)),
            y.clamp(0., last(self.how.height)),
        );
        let (left, top) = (x as usize, y as usize);
        let (fx, fy) = (x - left as f32, y - top as f32);
        let width = self.how.width as usize;
        let (right, low) = (
            (left + 1).min(width - 1),
            (top + 1).min(self.how.height as usize - 1),
        );
        let [a, b, c, d] = [(left, top), (right, top), (left, low), (right, low)]
            .map(|(x, y)| self.pixels[y * width + x]);
        std::array::from_fn(|k| {
            let [a, b, c, d] = [a, b, c, d].map(|p| f32::from(p[k]));
            let (top, low) = (a + (b - a) * fx, c + (d - c) * fx);
            top + (low - top) * fy
        })
    }
}

/// CSS `saturate()` of a colour with its alpha multiplied in.
fn saturated(rgb: [f32; 3], alpha: f32, amount: f32) -> [f32; 3] {
    let [r, g, b] = rgb;
    let grey = 0.213 * r + 0.715 * g + 0.072 * b;
    rgb.map(|v| (grey + (v - grey) * amount).clamp(0., alpha))
}

impl Surface {
    /// CSS `backdrop-filter` in `rect`, its corners rounded by `radius`:
    /// what lies behind, blurred. Inside a group that is what the group
    /// covers, so call it first there and it comes and goes with the rest.
    /// It is read up to the rectangle's edges, which mirror it, as in
    /// Chrome.
    pub fn backdrop(&mut self, rect: Rect, radius: u32, how: Backdrop) {
        let (rect, radius) = (self.device(rect), self.device_length(radius));
        if self.clip.intersection(rect).is_none() {
            return;
        }
        let radius = radius.min(rect.width.min(rect.height) / 2);
        let sigma = how.blur.max(0.) * self.scale;
        if self.recording.is_some() {
            let bounds = self.bounds;
            let rec = self.recording.as_mut().expect("just seen");
            let behind = Behind {
                command: rec.commands().len(),
                within: None,
                rect,
                radius,
                sigma,
                saturate: how.saturate,
                region: rect,
                there: [1., 0., 0., 1.],
                moved: [0.; 2],
                sprites: rec.images.len(),
            };
            rec.behinds.push(behind.resting(bounds));
            // A transparent placeholder holds its place in painter's order.
            return self.record(rect, super::Color::default(), 0, None, None);
        }
        let (small, region, there, moved) = match &self.behind {
            Some(below) => {
                let landed = below.map.landed(rect).intersection(below.bounds);
                let Some(region) = landed else { return };
                let small = Small::new(&below.pixels, below.bounds, region, sigma);
                (small, region, below.map.there, below.map.moved)
            }
            None => {
                let Some(region) = rect.intersection(self.bounds) else {
                    return;
                };
                let small = Small::new(&self.pixels, self.bounds, region, sigma);
                (small, region, [1., 0., 0., 1.], [0.; 2])
            }
        };
        let (side, pad) = (small.how.side as f32, small.how.pad as f32);
        let (width, height) = (rect.width as usize, rect.height as usize);
        self.rows(rect, |x, y, row| {
            let edge = Edge::new(y.min(height - 1 - y), radius as usize, 0);
            let py = (i64::from(rect.y) + y as i64) as f32 + 0.5;
            for (i, pixel) in row.iter_mut().enumerate() {
                let x = x + i;
                let coverage = edge.coverage(x.min(width - 1 - x));
                if coverage == 0 {
                    continue;
                }
                let px = (i64::from(rect.x) + x as i64) as f32 + 0.5;
                let tx = there[0] * px + there[1] * py + moved[0] - region.x as f32;
                let ty = there[2] * px + there[3] * py + moved[1] - region.y as f32;
                let [r, g, b, a] = small.at(tx / side + pad - 0.5, ty / side + pad - 0.5);
                let share = f32::from(coverage) / 255.;
                let rgb = saturated([r, g, b], a, how.saturate).map(|v| v * share);
                let a = a / 255. * share;
                if a > 0. {
                    layer::over(pixel, rgb, a);
                }
            }
        });
    }

    /// Recorder only: this frame's blurs, in command order.
    pub fn backdrops(&self) -> &[Behind] {
        self.recording.as_ref().map_or(&[], |rec| &rec.behinds)
    }

    /// Recorder only: changes whenever a place in the atlas or among the
    /// kept pictures may hold something else than before. While it stays,
    /// equal commands draw equal pixels, but for the frame's own sprites
    /// and videos.
    pub fn packing(&self) -> (u64, u64) {
        let rec = self.recording.as_ref();
        rec.map_or((0, 0), |rec| (rec.packed, rec.kept.emptied))
    }
}

#[cfg(test)]
mod tests;
