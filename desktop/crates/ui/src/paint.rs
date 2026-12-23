//! CPU reference renderer. Drawing takes logical coordinates with a
//! top-left origin and lands on device pixels, `scale` of them to a logical
//! one, as a browser lays a page out in CSS pixels and paints it at the
//! display's own resolution. Compositing operates directly on straight
//! RGBA8 channel values.

use std::ops::Range;
mod backdrop;
mod cast;
mod fitted;
mod kept;
mod layer;
mod print;
mod record;
mod sample;
pub use backdrop::{Backdrop, Behind, Shrunk};
pub(crate) use cast::artwork;
pub use kept::{Picture, SPRITE_ROWS, SPRITE_SIDE};
pub use layer::Layer;
pub(crate) use print::Print;
pub use record::Command;
pub(crate) use record::ICON_SLOT;
use sample::Texels;
mod shadow;
mod video;
pub use video::{Colours, Fit, Matrix, Video, Yuv};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// How tall a border of one pixel is laid out at `scale`, in 1/64 px: as many
/// whole device pixels as a browser draws it with, and one at least.
pub fn border_tall(scale: f32) -> i32 {
    let scale = f64::from(scale);
    (64. * (scale + 1e-3).floor().max(1.) / scale).round() as i32
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Half-open bounds. Touching edges have no area.
    pub fn intersection(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = (self.x as i64 + self.width as i64).min(other.x as i64 + other.width as i64);
        let bottom = (self.y as i64 + self.height as i64).min(other.y as i64 + other.height as i64);
        (right > x as i64 && bottom > y as i64)
            .then(|| Self::new(x, y, (right - x as i64) as u32, (bottom - y as i64) as u32))
    }

    /// The smallest rectangle around both.
    pub fn union(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let end = |at: i32, size: u32| i64::from(at) + i64::from(size);
        let right = end(self.x, self.width).max(end(other.x, other.width));
        let bottom = end(self.y, self.height).max(end(other.y, other.height));
        Self::new(
            x,
            y,
            (right - i64::from(x)) as u32,
            (bottom - i64::from(y)) as u32,
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
    role: Option<u8>,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::rgba(r, g, b, 255)
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r,
            g,
            b,
            a,
            role: None,
        }
    }

    /// A named slot resolved once per primitive, retaining this colour as
    /// the fallback on a surface outside a palette scope.
    pub const fn role(self, index: u8) -> Self {
        assert!(index < 16);
        Self {
            role: Some(index),
            ..self
        }
    }
    /// The palette slot this colour stands for, if it is a role.
    pub const fn role_slot(self) -> Option<u8> {
        self.role
    }
    fn bytes(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

/// Immutable RGBA texture. Keep this separate from the dynamic R8 glyph cache.
pub const ART_WIDTH: u32 = 504;
pub const ART_HEIGHT: u32 = 600;
pub static ART: &[u8; (ART_WIDTH * ART_HEIGHT * 4) as usize] = include_bytes!("art/mascot.rgba");

pub struct Surface {
    /// The size in device pixels, of the framebuffer or the recording.
    width: u32,
    height: u32,
    /// Device pixels to a logical one.
    scale: f32,
    /// The size the view lays out at, in logical pixels.
    logical: (u32, u32),
    /// How far right and down of its place everything lands, in device
    /// pixels and parts of one.
    nudge: (f64, f64),
    pixels: Vec<u8>,
    recording: Option<Box<record::Recorder>>,
    /// In device pixels.
    clip: Rect,
    /// What `pixels` cover, in device pixels: the whole surface, or inside
    /// a group what shows of it.
    bounds: Rect,
    palette: Option<[Color; 16]>,
    /// What the group being drawn lies over; None for a recorder, whose
    /// renderer has it.
    behind: Option<layer::Below>,
    /// What the elements drawn here are in the middle of.
    pub(crate) motion: crate::motion::Store,
}

/// A scale the surface can draw at: positive and finite, else 1.
fn usable(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0. {
        scale
    } else {
        1.
    }
}

/// Where a logical rectangle lands on a display of `scale` device pixels
/// to a logical one. Each edge goes to the nearest device pixel, as the
/// browser snaps a box, so boxes that touch still touch and never overlap.
pub fn device_rect(r: Rect, scale: f32) -> Rect {
    nudged_rect(r, usable(scale), (0., 0.))
}

/// [device_rect] with every edge `by` device pixels further before it goes to
/// the nearest one.
fn nudged_rect(r: Rect, scale: f32, by: (f64, f64)) -> Rect {
    if scale == 1. && by == (0., 0.) {
        return r;
    }
    let scale = f64::from(scale);
    let edge = |v: i64, by: f64| {
        ((v as f64 * scale + by + 0.5).floor() as i64).clamp(i32::MIN.into(), i32::MAX.into())
    };
    let side = |at: i32, long: u32, by: f64| {
        let from = edge(at.into(), by);
        let end = edge(i64::from(at) + i64::from(long), by);
        // A line drawn smaller than it is keeps a pixel, as a browser's
        // border.
        (from as i32, (end - from).max(i64::from(long > 0)) as u32)
    };
    let ((x, width), (y, height)) = (side(r.x, r.width, by.0), side(r.y, r.height, by.1));
    Rect::new(x, y, width, height)
}

/// A logical length in whole device pixels, the nearest.
fn device_length(length: u32, scale: f32) -> u32 {
    if scale == 1. {
        return length;
    }
    (f64::from(length) * f64::from(scale))
        .round()
        .min(f64::from(u32::MAX)) as u32
}

impl Surface {
    /// Allocates a transparent framebuffer. Its byte count must fit in isize.
    pub fn new(width: u32, height: u32) -> Self {
        Self::scaled(width, height, 1.)
    }

    /// A framebuffer for a view laid out at `width` × `height` logical
    /// pixels and drawn at `scale` device pixels to each.
    pub fn scaled(width: u32, height: u32, scale: f32) -> Self {
        let scale = usable(scale);
        let (dw, dh) = (device_length(width, scale), device_length(height, scale));
        let size = (dw as usize)
            .checked_mul(dh as usize)
            .and_then(|n| n.checked_mul(4))
            .expect("surface size overflow");
        Self {
            width: dw,
            height: dh,
            scale,
            logical: (width, height),
            nudge: (0., 0.),
            pixels: vec![0; size],
            recording: None,
            palette: None,
            clip: Rect::new(0, 0, dw, dh),
            bounds: Rect::new(0, 0, dw, dh),
            behind: None,
            motion: Default::default(),
        }
    }

    /// Device pixels to a logical one.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// The width in device pixels.
    pub fn device_width(&self) -> u32 {
        self.width
    }

    /// The height in device pixels.
    pub fn device_height(&self) -> u32 {
        self.height
    }

    /// Where a logical rectangle lands in device pixels: [device_rect] at
    /// this surface's scale, and [Surface::nudged] from there.
    pub fn device(&self, r: Rect) -> Rect {
        nudged_rect(r, self.scale, self.nudge)
    }

    /// Draws everything `by` device pixels right and down of its place, for
    /// what a browser lays out on a fraction no logical rectangle can say.
    /// The parts of a pixel are added before anything goes to the nearest
    /// one: the edges of boxes, pictures and clips, and lines of text by the
    /// rule of their [LineBox](crate::text::LineBox). At scale 1 nothing
    /// lies on a fraction, and `by` has to be zero.
    pub fn nudged<T>(&mut self, by: (f64, f64), draw: impl FnOnce(&mut Self) -> T) -> T {
        debug_assert!(self.scale != 1. || by == (0., 0.));
        let outer = self.nudge;
        self.nudge = (outer.0 + by.0, outer.1 + by.1);
        let out = draw(self);
        self.nudge = outer;
        out
    }

    /// How much less than a pixel a border of one takes here, in device
    /// pixels: half of one at 150 %.
    pub fn spare(&self) -> f64 {
        f64::from(self.scale) - f64::from(self.device_stroke(1))
    }
    /// Draws what a box with a border of a pixel holds. As the border may be
    /// thinner, it stands that much further up and to the left, or right and
    /// down where it is counted from the `right` or the `foot`.
    pub fn inside<T>(
        &mut self,
        (right, foot): (bool, bool),
        draw: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let from = |end| if end { self.spare() } else { -self.spare() };
        let by = (from(right), from(foot));
        self.nudged(by, draw)
    }

    /// How far [Surface::nudged] moves what is drawn now.
    pub(crate) fn nudge(&self) -> (f64, f64) {
        self.nudge
    }

    /// A logical length, such as a radius or a blur, in device pixels.
    pub(crate) fn device_length(&self, length: u32) -> u32 {
        device_length(length, self.scale)
    }

    /// A line's thickness in whole device pixels and never thinner than
    /// one, as the browser draws borders, so equal lines stay equal.
    pub(crate) fn device_stroke(&self, thickness: u32) -> u32 {
        if self.scale == 1. || thickness == 0 {
            return thickness;
        }
        ((f64::from(thickness) * f64::from(self.scale) + 1e-3).floor() as u32).max(1)
    }

    pub(crate) fn picture(&mut self, rect: Rect, source: Rect) {
        let rect = self.device(rect);
        if self.recording.is_some() {
            return self.record_picture(rect, source);
        }
        let stride = ART_WIDTH as usize;
        let from = Texels {
            rgba: &ART[4 * (source.y as usize * stride + source.x as usize)..],
            stride,
            width: source.width,
            height: source.height,
        };
        self.draw_texels(rect, &from, 0, false);
    }

    /// Dynamic RGBA sprites packed consecutively into the transient GPU texture.
    pub fn sprites(&self) -> &[u8] {
        &self.recording.as_ref().unwrap().images
    }

    pub fn bitmap(&mut self, r: Rect, w: u32, h: u32, rgba: &[u8], round: bool) -> bool {
        let r = self.device(r);
        self.device_bitmap(r, w, h, rgba, round)
    }

    /// [Surface::bitmap] for a picture made at the display's pixels: drawn
    /// one to one from the top left of where `r` lands and cut to it, so a
    /// picture a pixel larger than the box keeps every pixel in place rather
    /// than losing a row or a column to a squeeze.
    pub fn bitmap_at_pixels(&mut self, r: Rect, w: u32, h: u32, rgba: &[u8]) -> bool {
        let at = self.device(r);
        let at = Rect::new(at.x, at.y, w, h);
        self.with_clip(r, |s| s.device_bitmap(at, w, h, rgba, false))
    }

    /// Draws `part` of a picture again where it landed when the whole was
    /// drawn over `whole`, in device pixels, and cut to `r`: for what has to
    /// lie over something drawn since. The rest is not kept a second time.
    pub fn bitmap_part(
        &mut self,
        r: Rect,
        whole: Rect,
        (w, h): (u32, u32),
        rgba: &[u8],
        part: Rect,
    ) -> bool {
        if rgba.len() != 4 * w as usize * h as usize {
            return false;
        }
        let Some(part) = part.intersection(Rect::new(0, 0, w, h)) else {
            return true;
        };
        let (x, y) = (part.x as usize, part.y as usize);
        let edge = |at: usize, of: u32, drawn: u32| {
            (at as f64 * f64::from(drawn) / f64::from(of)).round() as i32
        };
        let (left, right) = (
            edge(x, w, whole.width),
            edge(x + part.width as usize, w, whole.width),
        );
        let (top, bottom) = (
            edge(y, h, whole.height),
            edge(y + part.height as usize, h, whole.height),
        );
        let at = Rect::new(
            whole.x + left,
            whole.y + top,
            (right - left) as u32,
            (bottom - top) as u32,
        );
        let row = 4 * part.width as usize;
        let rows: Vec<u8> = rgba
            .chunks_exact(4 * w as usize)
            .skip(y)
            .take(part.height as usize)
            .flat_map(|line| &line[4 * x..4 * x + row])
            .copied()
            .collect();
        self.with_clip(r, |s| {
            s.device_bitmap(at, part.width, part.height, &rows, false)
        })
    }

    /// [Surface::bitmap] at a rectangle already in device pixels.
    pub(crate) fn device_bitmap(
        &mut self,
        r: Rect,
        w: u32,
        h: u32,
        rgba: &[u8],
        round: bool,
    ) -> bool {
        if w == 0 || h == 0 || w > 2048 || h > 2048 || rgba.len() != (4 * w * h) as usize {
            return false;
        }
        if r.intersection(self.clip).is_none() {
            return true;
        }
        if let Some(rec) = self.recording.as_mut() {
            if rec.images.len() + rgba.len() > 2048 * 2048 * 4 {
                rec.refused += 1;
                return false;
            }
            let start = rec.images.len() / 4;
            rec.images.extend_from_slice(rgba);
            self.record_image(
                r,
                Rect::new((start % 2048) as i32, (start / 2048) as i32, w, h),
                1 + u32::from(round),
            );
        } else {
            let from = Texels {
                rgba,
                stride: w as usize,
                width: w,
                height: h,
            };
            self.draw_texels(r, &from, 0, round);
        }
        true
    }

    /// [Surface::bitmap] for a picture kept on the GPU between frames.
    pub fn kept_bitmap(&mut self, r: Rect, picture: Picture, round: bool) -> bool {
        if !picture.valid() {
            return false;
        }
        let r = self.device(r);
        if r.intersection(self.clip).is_some()
            && let Some(rec) = self.recording.as_mut()
        {
            let whole = Rect::new(0, 0, picture.width, picture.height);
            if let Some(source) = rec.kept.place(&picture, whole) {
                self.record_image(r, source, 1 + u32::from(round));
                return true;
            }
        }
        self.device_bitmap(r, picture.width, picture.height, picture.rgba, round)
    }

    /// [Surface::cover] for a picture kept on the GPU between frames; the
    /// crop is kept, so one picture covering two shapes is kept twice.
    pub fn kept_cover(&mut self, r: Rect, picture: Picture, radius: u32) -> bool {
        if !picture.valid() {
            return false;
        }
        let (w, h, rgba) = (picture.width, picture.height, picture.rgba);
        self.cover_from(r, w, h, rgba, radius, Some(&picture))
    }

    /// Draws `rgba`, `w` by `h`, so that it covers `r`: cropped about its
    /// middle to `r`'s shape, never stretched beyond a squeeze under 1/64
    /// of its width, with corners rounded by `radius` as `rounded` rounds
    /// them. Only the cropped part is copied.
    pub fn cover(&mut self, r: Rect, w: u32, h: u32, rgba: &[u8], radius: u32) -> bool {
        self.cover_from(r, w, h, rgba, radius, None)
    }

    fn cover_from(
        &mut self,
        r: Rect,
        w: u32,
        h: u32,
        rgba: &[u8],
        radius: u32,
        kept: Option<&Picture>,
    ) -> bool {
        if w == 0 || h == 0 || w > 2048 || h > 2048 || rgba.len() != (4 * w * h) as usize {
            return false;
        }
        let (r, radius) = (self.device(r), self.device_length(radius));
        if r.width == 0 || r.height == 0 || r.intersection(self.clip).is_none() {
            return true;
        }
        // The largest part of the picture with the rectangle's shape. A
        // side cut of under 1/64 is let go: the picture keeps whole rows,
        // copied at once, for a squeeze nobody sees.
        let (rw, rh) = (u64::from(r.width), u64::from(r.height));
        let (cw, ch) = if u64::from(w) * rh > u64::from(h) * rw {
            (((u64::from(h) * rw) / rh).clamp(1, u64::from(w)) as u32, h)
        } else {
            (w, ((u64::from(w) * rh) / rw).clamp(1, u64::from(h)) as u32)
        };
        let cw = if w - cw < w.div_ceil(64) { w } else { cw };
        let (cx, cy) = ((w - cw) / 2, (h - ch) / 2);
        let row = |y: u32| {
            let start = 4 * ((cy + y) * w + cx) as usize;
            &rgba[start..start + 4 * cw as usize]
        };
        let radius = radius.min(r.width.min(r.height) / 2);
        if let Some(rec) = self.recording.as_mut() {
            let part = Rect::new(cx as i32, cy as i32, cw, ch);
            if let Some(source) = kept.and_then(|picture| rec.kept.place(picture, part)) {
                self.record_rounded_image(r, source, radius);
                return true;
            }
            let size = (4 * cw * ch) as usize;
            if rec.images.len() + size > 2048 * 2048 * 4 {
                rec.refused += 1;
                return false;
            }
            let start = rec.images.len() / 4;
            if cw == w {
                // Whole rows lie together: one copy.
                let from = 4 * (cy * w) as usize;
                rec.images.extend_from_slice(&rgba[from..from + size]);
            } else {
                for y in 0..ch {
                    rec.images.extend_from_slice(row(y));
                }
            }
            let source = Rect::new((start % 2048) as i32, (start / 2048) as i32, cw, ch);
            self.record_rounded_image(r, source, radius);
            return true;
        }
        let from = Texels {
            rgba: &rgba[4 * (cy * w + cx) as usize..],
            stride: w as usize,
            width: cw,
            height: ch,
        };
        self.draw_texels(r, &from, radius, false);
        true
    }

    /// The width the view lays out at, in logical pixels.
    pub fn width(&self) -> u32 {
        self.logical.0
    }

    /// The height the view lays out at, in logical pixels.
    pub fn height(&self) -> u32 {
        self.logical.1
    }

    /// Tightly packed, row-major RGBA8 at the device size. Empty for
    /// recorders.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Runs even for an empty intersection, with all drawing clipped out.
    pub fn with_clip<T>(&mut self, rect: Rect, draw: impl FnOnce(&mut Self) -> T) -> T {
        struct Restore<'a>(&'a mut Surface, Rect);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                self.0.clip = self.1.intersection(self.0.bounds).unwrap_or_default();
            }
        }
        let previous = self.clip;
        self.clip = previous.intersection(self.device(rect)).unwrap_or_default();
        let guard = Restore(self, previous);
        draw(guard.0)
    }

    // Pass original shape-relative coordinates so damage never moves a corner or mask.
    fn rows(&mut self, rect: Rect, mut draw: impl FnMut(usize, usize, &mut [[u8; 4]])) {
        let Some(area) = self.clip.intersection(rect) else {
            return;
        };
        let x = (area.x as i64 - rect.x as i64) as usize;
        let y = (area.y as i64 - rect.y as i64) as usize;
        let stride = self.bounds.width as usize;
        let mut start =
            (area.y - self.bounds.y) as usize * stride + (area.x - self.bounds.x) as usize;
        let pixels = self.pixels.as_chunks_mut::<4>().0;
        for dy in 0..area.height as usize {
            draw(x, y + dy, &mut pixels[start..start + area.width as usize]);
            start += stride;
        }
    }

    /// Scope colour roles to one scene, including partial redraws.
    pub fn with_palette<T>(&mut self, colors: [Color; 16], draw: impl FnOnce(&mut Self) -> T) -> T {
        struct Restore<'a>(&'a mut Surface, Option<[Color; 16]>);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                self.0.palette = self.1;
            }
        }
        let old = self.palette.replace(colors);
        let guard = Restore(self, old);
        draw(guard.0)
    }
    pub(crate) fn resolve(&self, color: Color) -> Color {
        if let (Some(i), Some(p)) = (color.role, &self.palette) {
            p[i as usize]
        } else {
            color
        }
    }
    /// Replaces pixels inside the current clip, including alpha.
    pub fn clear(&mut self, color: Color) {
        if self.recording.is_some() {
            assert_eq!(color.a, 255, "recorders require opaque clears");
            return self.fill_device(self.clip, color);
        }
        let color = self.resolve(color);
        self.rows(self.clip, |_, _, row| row.fill(color.bytes()));
    }

    /// Moves pixels within the clipped rectangle. Negative deltas move content up.
    /// The returned strip retains its old pixels until the caller repaints it.
    #[must_use]
    pub fn scroll_y(&mut self, rect: Rect, delta: i32) -> Option<Rect> {
        if self.scale != 1. {
            // A logical step is no whole number of device rows: the
            // caller repaints the whole rectangle.
            self.clip.intersection(self.device(rect))?;
            return (delta != 0).then_some(rect);
        }
        let area = self.clip.intersection(rect)?;
        let distance = delta.unsigned_abs();
        if distance == 0 {
            return None;
        }
        let whole = Rect::new(0, 0, self.width, self.height);
        if self.recording.is_some() || distance >= area.height || self.bounds != whole {
            return Some(area);
        }
        let count = area.height - distance;
        let mut damage = Rect {
            height: distance,
            ..area
        };
        if delta < 0 {
            let Ok(y) = i32::try_from(area.y as i64 + count as i64) else {
                return Some(area);
            };
            damage.y = y;
        }

        let stride = self.width as usize * 4;
        let len = area.width as usize * 4;
        let start = area.y as usize * stride + area.x as usize * 4;
        let shifted = start + distance as usize * stride;
        let (src, dst) = if delta < 0 {
            (shifted, start)
        } else {
            (start, shifted)
        };
        if len == stride {
            self.pixels
                .copy_within(src..src + count as usize * stride, dst);
        } else {
            // Copy downwards from the bottom to avoid overwriting unread rows.
            for i in 0..count {
                let row = if delta < 0 { i } else { count - 1 - i };
                let offset = row as usize * stride;
                self.pixels
                    .copy_within(src + offset..src + offset + len, dst + offset);
            }
        }
        Some(damage)
    }

    pub fn fill(&mut self, rect: Rect, color: Color) {
        let rect = self.device(rect);
        self.fill_device(rect, color)
    }

    /// The border on the side a box begins at, `border-top` or `border-left`,
    /// over `r`, a logical pixel thin. It takes as many whole device pixels
    /// as a browser gives a border and never one more, where a
    /// [fill](Surface::fill) of that pixel may cover two of them at 150 %.
    pub fn border_start(&mut self, r: Rect, color: Color) {
        let rect = self.device_border(r, false);
        self.fill_device(rect, color)
    }

    /// The same on the side a box ends at, `border-bottom` or `border-right`,
    /// against the box's edge. That is for a box of a set size; one as tall
    /// as what it holds has its line where that ends, as
    /// [Surface::border_start] draws it.
    pub fn border_end(&mut self, r: Rect, color: Color) {
        let rect = self.device_border(r, true);
        self.fill_device(rect, color)
    }

    fn device_border(&self, r: Rect, end: bool) -> Rect {
        let (at, thick) = (self.device(r), self.device_stroke(r.width.min(r.height)));
        let from = |at: i32, long: u32| {
            if end {
                at + long as i32 - thick as i32
            } else {
                at
            }
        };
        if r.height <= r.width {
            Rect::new(at.x, from(at.y, at.height), at.width, thick)
        } else {
            Rect::new(from(at.x, at.width), at.y, thick, at.height)
        }
    }

    fn fill_device(&mut self, rect: Rect, color: Color) {
        if color.a != 0 {
            if self.recording.is_some() {
                return self.record(rect, color, 0, None, None);
            }
            let color = self.resolve(color);
            self.rows(rect, |_, _, row| solid(row, color));
        }
    }

    pub fn rounded(&mut self, rect: Rect, radius: u32, color: Color) {
        let (rect, radius) = (self.device(rect), self.device_length(radius));
        self.rounded_device(rect, radius, color)
    }

    /// Paints `color` outside the rounded top corners of `r`, `radius`
    /// deep: what lies behind a card whose picture runs to its edges. Each
    /// corner is made at the display's pixels once and stays in the mask
    /// atlas, so a frame that draws it again packs and uploads nothing.
    pub fn outside_top_corners(&mut self, r: Rect, radius: u32, color: Color) {
        self.outside_corner(r, radius, color, (false, false));
        self.outside_corner(r, radius, color, (true, false));
    }

    /// [Surface::outside_top_corners] at all four corners.
    pub fn outside_corners(&mut self, r: Rect, radius: u32, color: Color) {
        self.outside_top_corners(r, radius, color);
        self.outside_corner(r, radius, color, (false, true));
        self.outside_corner(r, radius, color, (true, true));
    }

    fn outside_corner(&mut self, r: Rect, radius: u32, color: Color, (right, low): (bool, bool)) {
        let x = r.x
            + if right {
                r.width as i32 - radius as i32
            } else {
                0
            };
        let y = r.y
            + if low {
                r.height as i32 - radius as i32
            } else {
                0
            };
        let corner = self.device(Rect::new(x, y, radius, radius));
        let side = corner.width.min(corner.height);
        if side == 0 {
            return;
        }
        let x = corner.x + if right { corner.width - side } else { 0 } as i32;
        let y = corner.y + if low { corner.height - side } else { 0 } as i32;
        let which = u64::from(right) | u64::from(low) << 1;
        let key = (CORNER | which, u64::from(side));
        let at = Rect::new(x, y, side, side);
        self.device_mask(at, key, color, || outside_corner(side, right, low));
    }

    fn rounded_device(&mut self, rect: Rect, radius: u32, color: Color) {
        if radius == 0 {
            self.fill_device(rect, color);
        } else {
            self.shape(rect, radius, None, color);
        }
    }

    /// Draws an inward stroke. An oversized stroke fills the entire shape.
    pub fn border(&mut self, rect: Rect, radius: u32, thickness: u32, color: Color) {
        if thickness != 0 {
            let (rect, radius) = (self.device(rect), self.device_length(radius));
            self.shape(rect, radius, Some(self.device_stroke(thickness)), color);
        }
    }

    fn shape(&mut self, rect: Rect, radius: u32, stroke: Option<u32>, color: Color) {
        if color.a == 0 {
            return;
        }
        let short = rect.width.min(rect.height);
        let radius = radius.min(short / 2) as usize;
        let width = rect.width as usize;
        let stroke = stroke.filter(|&t| t < short.div_ceil(2));
        if self.recording.is_some() {
            return self.record(rect, color, radius as u32, stroke, None);
        }
        let color = self.resolve(color);
        self.rows(rect, |x, y, row| {
            let depth = y.min(rect.height as usize - 1 - y);
            let outer = Edge::new(depth, radius, 0);
            let inner = stroke
                .map(|t| t as usize)
                .filter(|&t| t <= depth)
                .map(|t| Edge::new(depth - t, radius.saturating_sub(t), t));

            // Subtract the hole before blending, including where both arcs touch
            // the same pixel. Skip its fully transparent middle in constant time.
            let mut span = |range: Range<usize>, uniform: bool| {
                let left = range.start.max(x);
                let right = range.end.min(x + row.len());
                if left >= right {
                    return;
                }
                let slice = &mut row[left - x..right - x];
                if uniform {
                    solid(slice, color);
                } else {
                    for (i, pixel) in (left..right).zip(slice) {
                        let d = i.min(width - 1 - i);
                        let coverage =
                            outer.coverage(d) - inner.as_ref().map_or(0, |e| e.coverage(d));
                        blend(pixel, color, coverage);
                    }
                }
            };
            if let Some(hole) = inner.as_ref() {
                let mut sides = |a, b, uniform| {
                    span(a..b, uniform);
                    span(width - b..width - a, uniform);
                };
                if outer.full < hole.first {
                    sides(outer.first, outer.full, false);
                    sides(outer.full, hole.first, true);
                    sides(hole.first, hole.full, false);
                } else {
                    sides(outer.first, hole.full, false);
                }
            } else {
                span(outer.first..outer.full, false);
                span(outer.full..width - outer.full, true);
                span(width - outer.full..width - outer.first, false);
            }
        });
    }

    /// Tightly packed, one coverage byte per pixel. Incomplete masks are
    /// ignored. Off scale 1 the mask is resampled to the device size.
    pub fn mask(&mut self, rect: Rect, alpha: &[u8], color: Color) {
        if color.a == 0 || rect.width as u64 * rect.height as u64 > alpha.len() as u64 {
            return;
        }
        if self.scale != 1. {
            let device = self.device(rect);
            if self.clip.intersection(device).is_none() {
                return;
            }
            let alpha = resample(alpha, rect.width, rect.height, device.width, device.height);
            return self.mask_device(device, &alpha, color);
        }
        self.mask_device(rect, alpha, color)
    }

    fn mask_device(&mut self, rect: Rect, alpha: &[u8], color: Color) {
        if let Some(rec) = self.recording.as_mut() {
            if self.clip.intersection(rect).is_some() {
                match rec.custom(rect, alpha) {
                    Some(at) => self.record(rect, color, 0, None, Some(at)),
                    None => self.spill(rect, alpha, color),
                }
            }
            return;
        }
        let color = self.resolve(color);
        self.rows(rect, |x, y, row| {
            let start = y * rect.width as usize + x;
            for (pixel, &coverage) in row.iter_mut().zip(&alpha[start..]) {
                blend(pixel, color, coverage);
            }
        });
    }
}

/// Keeps the masks of [Surface::outside_top_corners] apart from other
/// makers' in the atlas.
const CORNER: u64 = 0x436f_726e << 32;

/// The coverage outside a quarter circle filling a `side` square, its
/// centre at the square's bottom right; on the left for a `right` one and on
/// top for a `low` one.
fn outside_corner(side: u32, right: bool, low: bool) -> Vec<u8> {
    let r = side as f32;
    let mut out = Vec::with_capacity((side * side) as usize);
    for y in 0..side {
        let y = if low { side - 1 - y } else { y };
        for x in 0..side {
            let x = if right { side - 1 - x } else { x };
            let d = ((x as f32 + 0.5 - r).powi(2) + (y as f32 + 0.5 - r).powi(2)).sqrt();
            out.push(((d - r + 0.5).clamp(0.0, 1.0) * 255.0) as u8);
        }
    }
    out
}

/// A coverage mask `w` × `h` stretched to `dw` × `dh`, sampled at pixel
/// centres between the four nearest.
pub(crate) fn resample(alpha: &[u8], w: u32, h: u32, dw: u32, dh: u32) -> Vec<u8> {
    let at = |x: i64, y: i64| {
        let (x, y) = (x.clamp(0, i64::from(w) - 1), y.clamp(0, i64::from(h) - 1));
        f32::from(alpha[(y * i64::from(w) + x) as usize])
    };
    let mut out = Vec::with_capacity(dw as usize * dh as usize);
    for y in 0..dh {
        let sy = (y as f32 + 0.5) * h as f32 / dh as f32 - 0.5;
        let (y0, fy) = (sy.floor(), sy - sy.floor());
        for x in 0..dw {
            let sx = (x as f32 + 0.5) * w as f32 / dw as f32 - 0.5;
            let (x0, fx) = (sx.floor(), sx - sx.floor());
            let (x0, y0) = (x0 as i64, y0 as i64);
            let top = at(x0, y0) * (1. - fx) + at(x0 + 1, y0) * fx;
            let bottom = at(x0, y0 + 1) * (1. - fx) + at(x0 + 1, y0 + 1) * fx;
            out.push((top * (1. - fy) + bottom * fy).round() as u8);
        }
    }
    out
}

// Each corner scanline has a transparent prefix, a short transition and a
// solid center. Integrate exact horizontal coverage at eight vertical midpoints.
struct Edge {
    first: usize,
    full: usize,
    insets: [f64; 8],
}

impl Edge {
    fn new(depth: usize, radius: usize, offset: usize) -> Self {
        if depth >= radius {
            return Self {
                first: offset,
                full: offset,
                insets: [offset as f64; 8],
            };
        }
        let r = radius as f64;
        let insets = std::array::from_fn(|i| {
            let y = depth as f64 + (i as f64 + 0.5) / 8.0;
            offset as f64 + r - (y * (2.0 * r - y)).sqrt()
        });
        Self {
            first: insets[7].floor() as usize,
            full: insets[0].ceil() as usize,
            insets,
        }
    }

    fn coverage(&self, d: usize) -> u8 {
        if d < self.first {
            return 0;
        }
        if d >= self.full {
            return 255;
        }
        let sum: f64 = self
            .insets
            .iter()
            .map(|&v| (d as f64 + 1.0 - v).clamp(0.0, 1.0))
            .sum();
        (sum * (255.0 / 8.0) + 0.5) as u8
    }
}

fn solid(row: &mut [[u8; 4]], color: Color) {
    if color.a == 255 {
        row.fill(color.bytes());
    } else {
        for pixel in row {
            blend(pixel, color, 255);
        }
    }
}

#[inline]
fn blend(dst: &mut [u8; 4], color: Color, coverage: u8) {
    let a = (color.a as u32 * coverage as u32 + 127) / 255;
    if a == 0 {
        return;
    }
    if a == 255 || dst[3] == 0 {
        *dst = [color.r, color.g, color.b, a as u8];
    } else if dst[3] == 255 {
        for (d, s) in dst[..3].iter_mut().zip([color.r, color.g, color.b]) {
            *d = ((s as u32 * a + *d as u32 * (255 - a) + 127) / 255) as u8;
        }
    } else {
        let front = a * 255;
        let back = dst[3] as u32 * (255 - a);
        let total = front + back;
        for (d, s) in dst[..3].iter_mut().zip([color.r, color.g, color.b]) {
            *d = ((s as u32 * front + *d as u32 * back + total / 2) / total) as u8;
        }
        dst[3] = ((total + 127) / 255) as u8;
    }
}

#[cfg(test)]
mod tests;
#[test]
fn palette_matches_recorded_primitives_without_recolouring_literals() {
    let base = Color::rgb(10, 20, 30);
    let bright = Color::rgb(245, 246, 247);
    let role = base.role(4);
    let draw = |s: &mut Surface| {
        s.with_palette([bright; 16], |s| {
            s.clear(role);
            s.mask(Rect::new(1, 0, 1, 1), &[255], role);
            s.rounded(Rect::new(2, 0, 1, 1), 1, role);
            s.fill(Rect::new(3, 0, 1, 1), base);
        });
        s.fill(Rect::new(4, 0, 1, 1), role)
    };
    let mut cpu = Surface::new(5, 1);
    let mut gpu = Surface::recorder(5, 1);
    draw(&mut cpu);
    draw(&mut gpu);
    assert_eq!(gpu.commands().len(), 5);
    for (pixel, command) in cpu.pixels().as_chunks::<4>().0.iter().zip(gpu.commands()) {
        assert_eq!(*pixel, command.color.bytes())
    }
    assert_eq!(&cpu.pixels()[12..], &[10, 20, 30, 255, 10, 20, 30, 255]);
}
