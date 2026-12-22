//! The shadow a picture casts by its own shape, as CSS
//! `filter: drop-shadow`.
use super::{ART, ART_WIDTH, Color, Picture, Rect, Surface};
use std::hash::{Hash, Hasher};

/// Keeps these masks apart from other makers' in the atlas.
const TAG: u64 = 0x4361_7374 << 32;

impl Surface {
    /// `drop-shadow(0 dy blur color)` of `picture` at `r`, drawn before the
    /// picture itself. A filter's blur is the deviation, so it is twice as
    /// soft as a box shadow's of the same length.
    pub fn drop_shadow(&mut self, r: Rect, picture: &Picture, dy: i32, blur: f32, color: Color) {
        if !picture.valid() || color.a == 0 {
            return;
        }
        let at = self.device(r);
        let sigma = (blur * self.scale).max(0.01);
        let room = (3. * sigma).ceil() as u32;
        let down = (dy as f32 * self.scale).round() as i32;
        let rect = Rect::new(
            at.x - room as i32,
            at.y - room as i32 + down,
            at.width + 2 * room,
            at.height + 2 * room,
        );
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        (picture.id, picture.version).hash(&mut hash);
        (at.width, at.height, sigma.to_bits()).hash(&mut hash);
        self.device_mask(rect, (TAG, hash.finish()), color, || {
            let size = (at.width as usize, at.height as usize);
            blurred(picture, size, room as usize, sigma)
        });
    }
}

/// How opaque `picture` is at `width` by `height` with `room` around it,
/// blurred by `sigma`.
fn blurred(picture: &Picture, (width, height): (usize, usize), room: usize, sigma: f32) -> Vec<u8> {
    let (w, h) = (width + 2 * room, height + 2 * room);
    let mut alpha = vec![0f32; w * h];
    let texel = |p: usize, n: u32, d: usize| (2 * p + 1) * n as usize / (2 * d);
    for y in 0..height {
        let line = texel(y, picture.height, height) * picture.width as usize;
        for x in 0..width {
            let i = 4 * (line + texel(x, picture.width, width));
            alpha[(y + room) * w + x + room] = f32::from(picture.rgba[i + 3]);
        }
    }
    let bell: Vec<f32> = (0..=room)
        .map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp())
        .collect();
    let total = 2. * bell.iter().sum::<f32>() - bell[0];
    // Each pass blurs the rows and lays them down as columns, so the second
    // blurs the other way and turns the picture back.
    for (w, h) in [(w, h), (h, w)] {
        let mut next = vec![0.; w * h];
        for (y, row) in alpha.chunks_exact(w).enumerate() {
            for x in 0..w {
                let first = x.saturating_sub(room);
                let near = &row[first..(x + room + 1).min(w)];
                let sum: f32 = near
                    .iter()
                    .enumerate()
                    .map(|(i, a)| a * bell[(first + i).abs_diff(x)])
                    .sum();
                next[x * h + y] = sum / total;
            }
        }
        alpha = next;
    }
    alpha.iter().map(|a| a.round() as u8).collect()
}

/// A part of the baked artwork as a picture of its own.
pub(crate) fn artwork(part: Rect) -> Vec<u8> {
    let width = 4 * part.width as usize;
    (part.y as usize..part.y as usize + part.height as usize)
        .flat_map(|y| &ART[4 * (y * ART_WIDTH as usize + part.x as usize)..][..width])
        .copied()
        .collect()
}
