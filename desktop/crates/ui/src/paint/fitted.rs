//! Faces scaled to the display's pixels before they are drawn. Every other
//! picture is sampled as it is drawn (see sample.rs), with one tap a side
//! until it shrinks by more than two. Most faces shrink by a little less, to
//! a few lines of an eye or a mouth: here every pixel counts by how much of
//! it is covered, and the GPU keeps a face at the size it has, not its file.
use super::{Edge, Picture, Rect, SPRITE_SIDE, Surface};

/// For each of `to` pixels in a line, the first of the `from` pixels it is
/// made of and the share of each. A pixel counts less the further it lies
/// from the middle: its two neighbours when the line grows, all it covers
/// and half as many again when it shrinks.
fn shares(from: u32, to: u32) -> Vec<(usize, Vec<f32>)> {
    let step = from as f32 / to as f32;
    let reach = step.max(1.);
    (0..to)
        .map(|i| {
            let middle = (i as f32 + 0.5) * step;
            let first = (middle - reach).floor().max(0.) as usize;
            let end = ((middle + reach).ceil() as usize).min(from as usize);
            let mut shares: Vec<f32> = (first..end)
                .map(|p| (1. - (p as f32 + 0.5 - middle).abs() / reach).max(0.))
                .collect();
            let sum: f32 = shares.iter().sum();
            shares.iter_mut().for_each(|share| *share /= sum);
            (first, shares)
        })
        .collect()
}

/// `part` of `picture`, `width` by `height` px large, with its corners
/// rounded by `radius` as [Surface::rounded] rounds them.
pub(super) fn scaled(
    picture: &Picture,
    part: Rect,
    (width, height): (u32, u32),
    radius: u32,
) -> Vec<u8> {
    let (across, down) = (shares(part.width, width), shares(part.height, height));
    let (w, h) = (width as usize, height as usize);
    // Each line at its new width. Colours are multiplied by their alpha, so
    // what a clear pixel hides never shows at an edge.
    let mut lines = vec![[0f32; 4]; w * part.height as usize];
    for (y, line) in lines.chunks_exact_mut(w).enumerate() {
        let start = (part.y as usize + y) * picture.width as usize + part.x as usize;
        let row = &picture.rgba[4 * start..4 * (start + part.width as usize)];
        for (pixel, (first, shares)) in line.iter_mut().zip(&across) {
            for (c, share) in row[4 * first..].as_chunks::<4>().0.iter().zip(shares) {
                let alpha = share * f32::from(c[3]);
                for (sum, &v) in pixel.iter_mut().zip(&c[..3]) {
                    *sum += alpha * f32::from(v);
                }
                pixel[3] += alpha;
            }
        }
    }
    let radius = radius.min(width.min(height) / 2) as usize;
    let mut out = Vec::with_capacity(4 * w * h);
    for (y, (first, shares)) in down.iter().enumerate() {
        let edge = Edge::new(y.min(h - 1 - y), radius, 0);
        for x in 0..w {
            let mut sum = [0f32; 4];
            for (i, share) in shares.iter().enumerate() {
                for (sum, v) in sum.iter_mut().zip(lines[(first + i) * w + x]) {
                    *sum += share * v;
                }
            }
            let [r, g, b, alpha] = sum;
            let colour = |v: f32| if alpha > 0. { v / alpha } else { 0. };
            let corner = f32::from(edge.coverage(x.min(w - 1 - x))) / 255.;
            let pixel = [colour(r), colour(g), colour(b), alpha * corner];
            out.extend(pixel.map(|v| (v + 0.5) as u8));
        }
    }
    out
}

impl Surface {
    /// Draws `part` of `picture` over `r`, scaled smoothly, with its corners
    /// rounded by `radius`. It is scaled once for each size and kept so on
    /// the GPU, as [Surface::kept_bitmap] keeps a picture.
    pub fn fitted(&mut self, r: Rect, picture: Picture, part: Rect, radius: u32) -> bool {
        let whole = Rect::new(0, 0, picture.width, picture.height);
        if !picture.valid() || whole.intersection(part) != Some(part) {
            return false;
        }
        let (r, radius) = (self.device(r), self.device_length(radius));
        if r.width > SPRITE_SIDE || r.height > SPRITE_SIDE {
            return false;
        }
        if r.width == 0 || r.height == 0 || r.intersection(self.clip).is_none() {
            return true;
        }
        let size = (r.width, r.height);
        if let Some(rec) = self.recording.as_mut()
            && let Some(source) = rec.kept.place_scaled(&picture, part, size, radius)
        {
            self.record_image(r, source, 1);
            return true;
        }
        let rgba = scaled(&picture, part, size, radius);
        self.device_bitmap(r, r.width, r.height, &rgba, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::Color;

    fn picture(width: u32, height: u32, rgba: &[u8]) -> Picture<'_> {
        Picture {
            id: 1,
            version: 1,
            width,
            height,
            rgba,
        }
    }
    fn all(p: &Picture) -> Rect {
        Rect::new(0, 0, p.width, p.height)
    }

    #[test]
    fn a_picture_at_its_own_size_keeps_every_pixel() {
        let rgba: Vec<u8> = (0..4 * 6 * 5).map(|i| (i * 37 % 251) as u8 | 1).collect();
        let p = picture(6, 5, &rgba);
        assert_eq!(scaled(&p, all(&p), (6, 5), 0), rgba);
        // And a part of it at its own.
        let part = scaled(&p, Rect::new(2, 1, 3, 2), (3, 2), 0);
        assert_eq!(part[..12], rgba[4 * 8..4 * 11]);
        assert_eq!(part[12..], rgba[4 * 14..4 * 17]);
    }

    #[test]
    fn a_small_face_keeps_lines_the_nearest_pixel_would_lose() {
        // One line in four is white: at a quarter of the size nearest pixels
        // hit either all of them or none.
        let rgba: Vec<u8> = (0..64 * 64)
            .flat_map(|i| [if i % 4 == 1 { 255 } else { 0 }, 0, 0, 255])
            .collect();
        let p = picture(64, 64, &rgba);
        let small = scaled(&p, all(&p), (16, 16), 0);
        for (i, c) in small.as_chunks::<4>().0.iter().enumerate() {
            assert!(c[0].abs_diff(64) <= 24 && c[3] == 255, "{i}: {c:?}");
        }
    }

    #[test]
    fn a_large_face_goes_from_pixel_to_pixel_in_small_steps() {
        let rgba = [[0, 0, 0, 255], [240, 240, 240, 255]].concat();
        let p = picture(2, 1, &rgba);
        let wide = scaled(&p, all(&p), (16, 1), 0);
        let greys: Vec<_> = wide.as_chunks::<4>().0.iter().map(|c| c[0]).collect();
        assert_eq!((greys[0], greys[15]), (0, 240));
        assert!(greys.windows(2).all(|g| g[1] >= g[0] && g[1] - g[0] <= 30));
    }

    #[test]
    fn what_a_clear_pixel_hides_does_not_show_at_the_edge() {
        // White beside a clear pixel that holds black.
        let rgba = [[255, 255, 255, 255], [0, 0, 0, 0]].concat();
        let p = picture(2, 1, &rgba);
        let wide = scaled(&p, all(&p), (8, 1), 0);
        assert!(
            wide.as_chunks::<4>()
                .0
                .iter()
                .all(|c| c[3] == 0 || c[0] == 255)
        );
        let half = scaled(&p, all(&p), (1, 1), 0);
        assert_eq!(half, [255, 255, 255, 128]);
    }

    #[test]
    fn a_round_face_has_the_edge_of_the_disc_under_it() {
        let rgba = [200, 100, 50, 255].repeat(64 * 64);
        let p = picture(64, 64, &rgba);
        let at = Rect::new(2, 2, 40, 40);
        let mut face = Surface::new(44, 44);
        assert!(face.fitted(at, p, all(&p), 20));
        let mut disc = Surface::new(44, 44);
        disc.rounded(at, 20, Color::rgb(200, 100, 50));
        assert_eq!(face.pixels(), disc.pixels());
    }

    #[test]
    fn a_recorder_scales_once_for_each_size_and_draws_pixel_for_pixel() {
        let rgba: Vec<u8> = (0..4 * 32 * 32).map(|i| (i * 7 % 256) as u8).collect();
        let p = picture(32, 32, &rgba);
        let mut s = Surface::scaled_recorder(64, 64, 2., 8192);
        s.reset();
        assert!(s.fitted(Rect::new(0, 0, 20, 20), p, all(&p), 10));
        let source = s.commands()[0].picture.unwrap();
        // The display's pixels, not the view's.
        assert_eq!((source.width, source.height), (40, 40));
        assert_eq!(s.commands()[0].rect, Rect::new(0, 0, 40, 40));
        let (data, ..) = s.kept();
        assert_eq!(data[..4 * 40 * 40], scaled(&p, all(&p), (40, 40), 20));
        let revision = s.kept().3;
        s.reset();
        assert!(s.fitted(Rect::new(30, 0, 20, 20), p, all(&p), 10));
        assert_eq!(s.commands()[0].picture, Some(source));
        assert_eq!(s.kept().3, revision);
        // Another size and another part of the same picture have their own.
        assert!(s.fitted(Rect::new(0, 30, 10, 10), p, all(&p), 5));
        assert!(s.fitted(Rect::new(30, 30, 20, 20), p, Rect::new(0, 0, 9, 9), 10));
        let sources: Vec<_> = s.commands().iter().map(|c| c.picture.unwrap()).collect();
        assert!(sources[1] != source && sources[2] != source && sources[1] != sources[2]);
    }

    #[test]
    fn a_part_outside_the_picture_is_refused() {
        let rgba = [9; 4 * 4 * 4];
        let p = picture(4, 4, &rgba);
        let mut s = Surface::new(8, 8);
        let at = Rect::new(0, 0, 8, 8);
        for part in [
            Rect::new(1, 0, 4, 4),
            Rect::new(-1, 0, 4, 4),
            Rect::new(0, 0, 4, 0),
        ] {
            assert!(!s.fitted(at, p, part, 0), "{part:?}");
        }
        assert!(s.fitted(at, p, Rect::new(1, 1, 3, 3), 0));
    }
}
