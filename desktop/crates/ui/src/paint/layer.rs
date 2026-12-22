//! Groups drawn as one picture with an opacity and a place of their own.
use super::{Rect, Surface, blend};
use crate::motion::Pose;
use std::ops::Range;

/// A group's place on its target, in device pixels, and the way back from
/// there to where its commands were drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Map {
    /// Back: x, then y, from a target's point, then what to add to each.
    pub(super) back: [f32; 4],
    pub(super) shift: [f32; 2],
    /// There, the same way.
    pub(super) there: [f32; 4],
    pub(super) moved: [f32; 2],
}

/// What a group is drawn over while its own pixels are drawn: the target's
/// pixels, what they cover, and how the group lands on them.
pub(super) struct Below {
    pub(super) pixels: Vec<u8>,
    pub(super) bounds: Rect,
    pub(super) map: Map,
}

/// How far `r` reaches once taken through a map: left, top, right, bottom.
fn reach(r: Rect, m: [f32; 4], add: [f32; 2]) -> [f32; 4] {
    let (x, y) = (r.x as f32, r.y as f32);
    let (right, bottom) = (x + r.width as f32, y + r.height as f32);
    let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
    for (x, y) in [(x, y), (right, y), (x, bottom), (right, bottom)] {
        let to = [m[0] * x + m[1] * y + add[0], m[2] * x + m[3] * y + add[1]];
        for i in 0..2 {
            low[i] = low[i].min(to[i]);
            high[i] = high[i].max(to[i]);
        }
    }
    [low[0], low[1], high[0], high[1]].map(|v| v.clamp(-1e6, 1e6))
}

/// The bounds of `r` taken through a map, with a pixel to spare for the
/// edges that fall between pixels.
fn bounds(r: Rect, m: [f32; 4], add: [f32; 2]) -> Rect {
    let [left, top, right, bottom] = reach(r, m, add);
    let (x, y) = (left.floor() as i32 - 1, top.floor() as i32 - 1);
    let (right, bottom) = (right.ceil() as i32 + 1, bottom.ceil() as i32 + 1);
    Rect::new(x, y, (right - x) as u32, (bottom - y) as u32)
}

impl Map {
    /// `pose` about `origin`, in device pixels. None where it squeezes the
    /// group to nothing.
    fn new(pose: &Pose, origin: [f32; 2], scale: f32) -> Option<Self> {
        let (sx, sy) = pose.scale;
        if !(sx.abs() > 1e-4 && sy.abs() > 1e-4) {
            return None;
        }
        // Quarter turns stay exact.
        let (sin, cos) = match pose.turn.rem_euclid(360.) {
            0. => (0., 1.),
            90. => (1., 0.),
            180. => (0., -1.),
            270. => (-1., 0.),
            turn => turn.to_radians().sin_cos(),
        };
        let [ox, oy] = origin;
        let there = [cos * sx, -sin * sy, sin * sx, cos * sy];
        let at = [ox + pose.x * scale, oy + pose.y * scale];
        let back = [cos / sx, sin / sx, -sin / sy, cos / sy];
        Some(Self {
            back,
            shift: [
                ox - back[0] * at[0] - back[1] * at[1],
                oy - back[2] * at[0] - back[3] * at[1],
            ],
            there,
            moved: [
                at[0] - there[0] * ox - there[1] * oy,
                at[1] - there[2] * ox - there[3] * oy,
            ],
        })
    }

    /// Where a rectangle of the group lands on the target, to the nearest
    /// whole pixels.
    pub(super) fn landed(&self, r: Rect) -> Rect {
        let edges = reach(r, self.there, self.moved);
        let [x, y, right, bottom] = edges.map(|v| (v + 0.5).floor() as i32);
        Rect::new(x, y, (right - x) as u32, (bottom - y) as u32)
    }
}

/// A group of commands a recorder's renderer draws into a picture of its
/// own first, and then that picture where the group goes. They come inner
/// groups first.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// Its commands, those of the groups inside it among them.
    pub commands: Range<usize>,
    /// The group it is drawn into, by its place in the list; None for the
    /// window.
    pub within: Option<usize>,
    /// What its commands cover, before it is moved, in device pixels.
    pub area: Rect,
    /// What it covers of its target, in device pixels.
    pub clip: Rect,
    /// From a target's point to the group's: `x' = m0 x + m1 y + shift0`,
    /// `y' = m2 x + m3 y + shift1`.
    pub back: [f32; 4],
    pub shift: [f32; 2],
    pub opacity: f32,
}

impl Surface {
    /// Draws a group as one picture with `opacity` and `transform` of its
    /// own, about the middle of `area`, the element's box. At rest it is
    /// drawn as if there were no group.
    pub fn group<T>(&mut self, pose: Pose, area: Rect, draw: impl FnOnce(&mut Self) -> T) -> T {
        self.group_about(pose, area, (0.5, 0.5), draw)
    }

    /// [Surface::group] of what a box with clipped edges holds, a scroller's
    /// content for one: the content moves, the edges stay.
    pub fn group_in<T>(&mut self, clip: Rect, pose: Pose, draw: impl FnOnce(&mut Self) -> T) -> T {
        self.with_clip(clip, |s| s.group(pose, clip, draw))
    }

    /// [Surface::group] with a `transform-origin` in shares of the box:
    /// (0, 0) its top left, (0.5, 1) the middle of its bottom edge.
    pub fn group_about<T>(
        &mut self,
        pose: Pose,
        area: Rect,
        origin: (f32, f32),
        draw: impl FnOnce(&mut Self) -> T,
    ) -> T {
        if pose == Pose::REST {
            return draw(self);
        }
        let origin = [
            (area.x as f32 + area.width as f32 * origin.0) * self.scale + self.nudge.0 as f32,
            (area.y as f32 + area.height as f32 * origin.1) * self.scale + self.nudge.1 as f32,
        ];
        let map = (pose.opacity > 0.)
            .then(|| Map::new(&pose, origin, self.scale))
            .flatten();
        let outer = (self.clip, self.bounds);
        let Some(map) = map.filter(|_| outer.0.width > 0 && outer.0.height > 0) else {
            // Nothing shows, but what moves inside still does.
            self.clip = Rect::default();
            let out = draw(self);
            self.clip = outer.0;
            return out;
        };
        // What the clip shows of the group, before it is moved. Squeezed
        // small it could show much more than was ever laid out: half a
        // window past each edge is plenty.
        let (width, height) = (self.width, self.height);
        let around = Rect::new(
            -((width / 2) as i32),
            -((height / 2) as i32),
            2 * width,
            2 * height,
        );
        let inner = bounds(outer.0, map.back, map.shift)
            .intersection(around)
            .unwrap_or_default();
        let from = self.recording.as_ref().map(|rec| rec.commands().len());
        let further = from.is_none().then(|| {
            let size = 4 * inner.width as usize * inner.height as usize;
            let pixels = std::mem::replace(&mut self.pixels, vec![0; size]);
            let bounds = outer.1;
            self.behind.replace(Below {
                pixels,
                bounds,
                map,
            })
        });
        (self.clip, self.bounds) = (inner, inner);
        let out = draw(self);
        (self.clip, self.bounds) = outer;
        let opacity = pose.opacity.min(1.);
        if let Some(from) = from {
            let rec = self.recording.as_mut().expect("still a recorder");
            rec.group(from, &map, outer.1, |area| {
                let clip = bounds(area, map.there, map.moved).intersection(outer.0)?;
                Some((clip, opacity))
            });
        } else if let Some(further) = further {
            let below = std::mem::replace(&mut self.behind, further);
            let below = below.expect("put there above").pixels;
            let group = std::mem::replace(&mut self.pixels, below);
            let clip = bounds(inner, map.there, map.moved);
            self.compose(&group, inner, clip, &map, opacity);
        }
        out
    }

    /// Draws a group's picture where it goes, as layer.wgsl does: the four
    /// pixels around each point, mixed with their alpha multiplied in.
    fn compose(&mut self, group: &[u8], area: Rect, clip: Rect, map: &Map, opacity: f32) {
        let pixels = group.as_chunks::<4>().0;
        let texel = |x: i64, y: i64| -> [f32; 4] {
            if x < 0 || y < 0 || x >= area.width.into() || y >= area.height.into() {
                return [0.; 4];
            }
            let [r, g, b, a] = pixels[y as usize * area.width as usize + x as usize];
            let a = f32::from(a) / 255.;
            [f32::from(r) * a, f32::from(g) * a, f32::from(b) * a, a]
        };
        let (m, add) = (map.back, map.shift);
        self.rows(clip, |x, y, row| {
            let py = (i64::from(clip.y) + y as i64) as f32 + 0.5;
            for (i, pixel) in row.iter_mut().enumerate() {
                let px = (i64::from(clip.x) + (x + i) as i64) as f32 + 0.5;
                let sx = m[0] * px + m[1] * py + add[0] - area.x as f32 - 0.5;
                let sy = m[2] * px + m[3] * py + add[1] - area.y as f32 - 0.5;
                let (x0, y0) = (sx.floor(), sy.floor());
                let (fx, fy) = (sx - x0, sy - y0);
                let (x0, y0) = (x0 as i64, y0 as i64);
                let (a, b) = (texel(x0, y0), texel(x0 + 1, y0));
                let (c, d) = (texel(x0, y0 + 1), texel(x0 + 1, y0 + 1));
                let [r, g, b, a]: [f32; 4] = std::array::from_fn(|k| {
                    let top = a[k] + (b[k] - a[k]) * fx;
                    let low = c[k] + (d[k] - c[k]) * fx;
                    (top + (low - top) * fy) * opacity
                });
                if a > 0. {
                    over(pixel, [r, g, b], a);
                }
            }
        });
    }
}

/// Puts a colour with its alpha multiplied in over a pixel.
pub(super) fn over(pixel: &mut [u8; 4], rgb: [f32; 3], a: f32) {
    if pixel[3] == 255 {
        for (d, s) in pixel[..3].iter_mut().zip(rgb) {
            *d = (s + f32::from(*d) * (1. - a)).round().min(255.) as u8;
        }
        return;
    }
    let [r, g, b] = rgb.map(|v| (v / a).round().min(255.) as u8);
    let alpha = (a * 255.).round() as u8;
    blend(pixel, super::Color::rgba(r, g, b, 255), alpha);
}

#[cfg(test)]
mod tests;
