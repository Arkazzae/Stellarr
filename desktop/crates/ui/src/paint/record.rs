//! Painter's-order draw list for an opaque target, in device pixels. Mask
//! coordinates are in a persistent, tightly packed R8 texture. Reset only
//! clears the command list.
use super::{Color, Rect, Surface};
use std::sync::atomic::{AtomicU64, Ordering};
use std::{collections::HashMap, ops::Range};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    pub rect: Rect,
    pub clip: Rect,
    pub color: Color,
    pub radius: u32,
    pub stroke: Option<u32>,
    pub picture: Option<Rect>,
    pub mask: Option<(u32, u32)>,
    /// A shadow's blur in 64ths of a device pixel; 0 for all else. `rect`
    /// then runs past the box that casts it, see [Command::shadow], and a
    /// `stroke` says that it stays outside that box, see [Command::around].
    pub blur: u32,
}

/// The atlas's width, and its rows' length in bytes.
pub(crate) const SIDE: u32 = 2048;
/// Atlas rows at scale 1: room for every baked glyph phase and icon at
/// once, see `every_baked_mask_fits_the_atlas_at_once`.
pub(crate) const ROWS_1X: u32 = 2 * SIDE;

/// Atlas rows for a scale: masks drawn at the device size take the square
/// of the scale's room, which the baked ones, unused off scale 1, leave.
/// The atlas stays within `largest`, the GPU's largest texture side.
fn atlas_rows(scale: f32, largest: u32) -> u32 {
    let share = (f64::from(scale) * f64::from(scale) / 2.).ceil();
    (ROWS_1X * share.clamp(1., 4.) as u32)
        .min(largest)
        .max(SIDE)
}

/// The height of the shelf a mask lies on. Masks share a shelf only with
/// others nearly as tall, so the atlas is nine tenths full before it is out
/// of room; one shelf for all heights left it more than half empty.
fn shelf(height: u32) -> u32 {
    let step = match height {
        0..=16 => 2,
        17..=48 => 4,
        _ => 16,
    };
    height.next_multiple_of(step)
}

/// A mask made while drawing, by whatever made it: its maker's tag and the
/// rest of what tells it apart. See [Surface::device_mask].
pub(crate) type MaskKey = (u64, u64);
/// Every baked mask has its own hot slot, numbered by what it is: the font
/// cuts' come first, cut by cut, then the icons' from here on, size by
/// size. Hits then follow from what is drawn, not from where the binary
/// keeps the bytes.
pub(crate) const ICON_SLOT: u32 = crate::text::SLOTS;
/// The next power of two that holds every slot.
const HOT: usize = (ICON_SLOT as usize + crate::icons::SLOTS).next_power_of_two();

/// A number no atlas was packed under yet.
fn packing() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed)
}

#[derive(Default, Clone, Copy)]
struct CachedGlyph {
    key: (usize, u32, u32),
    at: (u32, u32),
}

pub(super) struct Recorder {
    /// Atlas rows, [SIDE] bytes each.
    rows: u32,
    /// Masks made while drawing, by key, where the atlas holds them.
    keyed: HashMap<MaskKey, (u32, u32)>,
    /// A mask found no room since the last repack.
    overflowed: bool,
    /// Masks that find no room are drawn as fills, see [Surface::draw_frame].
    spill: bool,
    /// The frame repeats an overlay's last picture, and only this packing
    /// holds its masks; see [Surface::again].
    pub(super) leaving: bool,
    pub(super) images: Vec<u8>,
    /// Pictures kept on the GPU between frames, below `images`.
    pub(super) kept: super::kept::Kept,
    /// Pictures this frame left out because the sprite space was full.
    pub(super) refused: usize,
    /// This frame's videos, each at the index of its placeholder command.
    pub(super) videos: Vec<super::Video>,
    /// This frame's blurs of what lies behind, held the same way.
    pub(super) behinds: Vec<super::Behind>,
    /// This frame's groups, inner ones first.
    pub(super) layers: Vec<super::Layer>,
    pub(super) commands: Vec<Command>,
    /// What this frame drew that may be drawn again, and the frame before
    /// it; see [Surface::again].
    pub(super) marks: Vec<super::print::Mark>,
    pub(super) last: super::print::Last,
    /// Tells apart every packing of every atlas.
    pub(super) packed: u64,
    atlas: Vec<u8>,
    hot: Box<[CachedGlyph]>,
    /// Hot slots filled since the last repack, the only ones it must empty.
    filled: Vec<u32>,
    glyphs: HashMap<(usize, u32, u32), (u32, u32)>,
    /// The open shelf of each height: its first free column and its row.
    shelves: HashMap<u32, (u32, u32)>,
    /// The first row under every shelf.
    bottom: u32,
    revision: u64,
    /// Shelves written since the last reset, over the revision it left.
    dirty: Vec<Range<u32>>,
    clean: u64,
    has_custom_masks: bool,
    lookups: usize,
}

impl Recorder {
    fn new(scale: f32, largest: u32) -> Self {
        let rows = atlas_rows(scale, largest);
        Self {
            rows,
            keyed: HashMap::new(),
            overflowed: false,
            spill: false,
            leaving: false,
            images: Vec::new(),
            kept: super::kept::Kept::new(largest),
            refused: 0,
            videos: Vec::new(),
            behinds: Vec::new(),
            layers: Vec::new(),
            commands: Vec::with_capacity(1024),
            marks: Vec::new(),
            last: Default::default(),
            packed: packing(),
            atlas: vec![0; (SIDE * rows) as usize],
            hot: vec![CachedGlyph::default(); HOT].into_boxed_slice(),
            filled: Vec::new(),
            glyphs: HashMap::with_capacity(768),
            shelves: HashMap::new(),
            bottom: 0,
            revision: 0,
            dirty: Vec::new(),
            clean: 0,
            has_custom_masks: false,
            lookups: 0,
        }
    }

    /// Finds a glyph that missed its hot slot in the map, packing it if
    /// it is new, and puts it in the slot. Kept apart so the hit path
    /// stays short.
    #[cold]
    #[inline(never)]
    fn miss(
        &mut self,
        slot: usize,
        key: (usize, u32, u32),
        rect: Rect,
        alpha: &[u8],
    ) -> Option<(u32, u32)> {
        self.lookups += 1;
        let at = if let Some(&cached) = self.glyphs.get(&key) {
            cached
        } else {
            let at = self.insert(rect, alpha)?;
            self.glyphs.insert(key, at);
            at
        };
        if self.hot[slot].key.0 == 0 {
            self.filled.push(slot as u32);
        }
        self.hot[slot] = CachedGlyph { key, at };
        Some(at)
    }

    pub(super) fn commands(&self) -> &[Command] {
        &self.commands
    }

    /// Makes a group of the commands from `from` on, landing by `map` on a
    /// target with pixels in `bounds`. `place` says, for what they cover,
    /// what the group covers once moved and its opacity; None leaves it out.
    pub(super) fn group(
        &mut self,
        from: usize,
        map: &super::layer::Map,
        bounds: Rect,
        place: impl FnOnce(Rect) -> Option<(Rect, f32)>,
    ) {
        let inside = self.layers.partition_point(|l| l.commands.start < from);
        let mut area: Option<Rect> = None;
        let mut cover = |r: Rect| area = Some(area.map_or(r, |a| a.union(r)));
        // A group in this one covers what it was moved to, not what it drew.
        let mut at = from;
        for inner in self.layers[inside..].iter().filter(|l| l.within.is_none()) {
            for command in &self.commands[at..inner.commands.start] {
                cover(command.clip);
            }
            cover(inner.clip);
            at = inner.commands.end;
        }
        for command in &self.commands[at..] {
            cover(command.clip);
        }
        if let Some(area) = area
            && let Some((clip, opacity)) = place(area)
        {
            let this = self.layers.len();
            for behind in self.behinds.iter_mut().rev() {
                if behind.command < from {
                    break;
                }
                if behind.within.is_none() {
                    behind.within = Some(this);
                    behind.region = map
                        .landed(behind.rect)
                        .intersection(bounds)
                        .unwrap_or_default();
                    (behind.there, behind.moved) = (map.there, map.moved);
                }
            }
            for inner in &mut self.layers[inside..] {
                inner.within.get_or_insert(this);
            }
            self.layers.push(super::Layer {
                commands: from..self.commands.len(),
                within: None,
                area,
                clip,
                back: map.back,
                shift: map.shift,
                opacity,
            });
        } else {
            // Nothing of it shows where it goes.
            self.commands.truncate(from);
            self.layers.truncate(inside);
            self.behinds.retain(|b| b.command < from);
            self.videos.retain(|v| v.command < from);
            self.marks.retain(|m| m.before(from));
        }
    }

    pub(super) fn custom(&mut self, rect: Rect, alpha: &[u8]) -> Option<(u32, u32)> {
        self.has_custom_masks = true;
        self.insert(rect, alpha)
    }

    /// Packs a mask on the open shelf of its height, or on a new one. None
    /// with no room left, which [Surface::draw_frame] sees to.
    fn insert(&mut self, rect: Rect, alpha: &[u8]) -> Option<(u32, u32)> {
        let Rect { width, height, .. } = rect;
        let tall = shelf(height).min(self.rows).max(height);
        let (x, y) = match self.shelves.get(&tall) {
            Some(&(x, y)) if width <= SIDE - x => (x, y),
            _ if width <= SIDE && tall <= self.rows - self.bottom => {
                let y = self.bottom;
                self.bottom += tall;
                (0, y)
            }
            _ => {
                self.overflowed = true;
                return None;
            }
        };
        self.shelves.insert(tall, (x + width, y));
        for (dy, line) in alpha
            .chunks_exact(width as usize)
            .take(height as usize)
            .enumerate()
        {
            let start = (y as usize + dy) * SIDE as usize + x as usize;
            self.atlas[start..start + line.len()].copy_from_slice(line);
        }
        let rows = y..y + tall;
        if !self.dirty.contains(&rows) {
            self.dirty.push(rows);
        }
        self.revision += 1;
        Some((x, y))
    }

    /// Forgets where every mask was packed; the next frame packs what it
    /// draws from the top.
    fn repack(&mut self) {
        self.glyphs.clear();
        self.keyed.clear();
        for slot in self.filled.drain(..) {
            self.hot[slot as usize] = CachedGlyph::default();
        }
        self.shelves.clear();
        self.bottom = 0;
        self.has_custom_masks = false;
        self.overflowed = false;
        self.packed = packing();
    }
}

impl Surface {
    /// Gives a recorder a new size at the same scale. Its atlas stays, so
    /// the GPU's copy of it does too and a resize uploads no masks again.
    pub fn resize_recorder(&mut self, width: u32, height: u32) {
        assert!(self.recording.is_some(), "requires recorder");
        let (dw, dh) = (
            super::device_length(width, self.scale),
            super::device_length(height, self.scale),
        );
        self.width = dw;
        self.height = dh;
        self.logical = (width, height);
        self.clip = Rect::new(0, 0, dw, dh);
        self.bounds = self.clip;
    }

    /// Record opaque clears, fills, shapes and masks without a CPU framebuffer.
    /// Every baked glyph and icon fits the atlas at once. Additional custom
    /// masks use frame-local space; [Surface::draw_frame] sees to a frame
    /// whose masks exceed the atlas.
    pub fn recorder(width: u32, height: u32) -> Self {
        Self::scaled_recorder(width, height, 1., ROWS_1X)
    }

    /// A recorder for a view laid out at `width` × `height` logical pixels
    /// and drawn at `scale` device pixels to each, for a GPU whose largest
    /// texture side is `largest`.
    pub fn scaled_recorder(width: u32, height: u32, scale: f32, largest: u32) -> Self {
        let scale = super::usable(scale);
        let (dw, dh) = (
            super::device_length(width, scale),
            super::device_length(height, scale),
        );
        Self {
            width: dw,
            height: dh,
            scale,
            logical: (width, height),
            nudge: (0., 0.),
            pixels: Vec::new(),
            clip: Rect::new(0, 0, dw, dh),
            bounds: Rect::new(0, 0, dw, dh),
            palette: None,
            behind: None,
            motion: Default::default(),
            recording: Some(Box::new(Recorder::new(scale, largest))),
        }
    }

    /// Retain command capacity and the glyph atlas between text-only frames.
    pub fn reset(&mut self) {
        let rec = self.recording.as_mut().expect("requires recorder");
        rec.put_aside();
        rec.commands.clear();
        rec.images.clear();
        rec.kept.begin();
        rec.refused = 0;
        rec.leaving = false;
        rec.videos.clear();
        rec.behinds.clear();
        rec.layers.clear();
        rec.dirty.clear();
        rec.clean = rec.revision;
        // Arbitrary caller-owned mask slices cannot serve as persistent keys.
        // Repack after these frames to avoid accumulating stale custom masks.
        if rec.has_custom_masks {
            rec.repack();
        }
    }

    /// Records one frame that lacks no mask. The atlas keeps what earlier
    /// frames drew; when that leaves a mask of this one no room, `paint`
    /// runs again over an empty atlas, which then holds only what the frame
    /// shows. A mask that finds no room even there is drawn as fills, and so
    /// is one that finds none while an overlay leaves: the atlas is emptied
    /// once that is gone.
    pub fn draw_frame(&mut self, mut paint: impl FnMut(&mut Self)) {
        self.reset();
        paint(self);
        if self.atlas_overflowed() {
            let rec = self.recording.as_mut().expect("requires recorder");
            let leaving = rec.leaving;
            rec.spill = true;
            self.reset();
            if !leaving {
                self.recording.as_mut().expect("requires recorder").repack();
            }
            paint(self);
            self.recording.as_mut().expect("requires recorder").spill = false;
        }
    }

    /// Empties the atlas, as a frame that finds no room does.
    #[cfg(test)]
    pub(super) fn repack(&mut self) {
        self.recording.as_mut().expect("requires recorder").repack();
    }

    /// Whether a mask found no room in the atlas since the last repack.
    pub fn atlas_overflowed(&self) -> bool {
        self.recording.as_ref().is_some_and(|rec| rec.overflowed)
    }

    /// Draws a mask the atlas has no room for as fills, one for each run of
    /// equal coverage in a row: many commands, but the same pixels.
    pub(super) fn spill(&mut self, rect: Rect, alpha: &[u8], color: Color) {
        if !self.recording.as_ref().is_some_and(|rec| rec.spill) {
            return;
        }
        let color = self.resolve(color);
        for (dy, line) in alpha
            .chunks_exact(rect.width as usize)
            .take(rect.height as usize)
            .enumerate()
        {
            let y = rect.y.saturating_add(dy as i32);
            let mut x = rect.x;
            for run in line.chunk_by(|a, b| a == b) {
                let a = ((u32::from(color.a) * u32::from(run[0]) + 127) / 255) as u8;
                if a > 0 {
                    let run = Rect::new(x, y, run.len() as u32, 1);
                    self.record(run, Color { a, ..color }, 0, None, None);
                }
                x = x.saturating_add(run.len() as i32);
            }
        }
    }

    pub fn commands(&self) -> &[Command] {
        &self.recording.as_ref().expect("requires recorder").commands
    }

    /// This frame's groups, inner ones first.
    pub fn layers(&self) -> &[super::Layer] {
        &self.recording.as_ref().expect("requires recorder").layers
    }

    pub fn atlas(&self) -> (&[u8], u32, u32) {
        let rec = self.recording.as_ref().expect("requires recorder");
        (&rec.atlas, SIDE, rec.rows)
    }

    pub fn atlas_revision(&self) -> u64 {
        self.recording.as_ref().expect("requires recorder").revision
    }

    /// The atlas rows this frame wrote, from the top, and the revision they
    /// were written over. A copy that holds that revision needs only these.
    pub fn atlas_rows(&self) -> (u64, Vec<Range<u32>>) {
        let rec = self.recording.as_ref().expect("requires recorder");
        let mut rows = rec.dirty.clone();
        rows.sort_unstable_by_key(|r| r.start);
        rows.dedup_by(|next, last| {
            let touch = next.start == last.end;
            if touch {
                last.end = next.end;
            }
            touch
        });
        (rec.clean, rows)
    }

    /// The first row of the atlas under every mask.
    pub fn atlas_used(&self) -> u32 {
        self.recording.as_ref().expect("requires recorder").bottom
    }

    /// Pictures this frame left out because the sprite space was full.
    pub fn refused_images(&self) -> usize {
        self.recording.as_ref().expect("requires recorder").refused
    }

    /// Glyphs that missed their hot slot and asked the map, counted since
    /// the recorder was made.
    pub fn glyph_lookups(&self) -> usize {
        self.recording.as_ref().expect("requires recorder").lookups
    }

    pub(super) fn record(
        &mut self,
        rect: Rect,
        color: Color,
        radius: u32,
        stroke: Option<u32>,
        mask: Option<(u32, u32)>,
    ) {
        if let Some(clip) = self.clip.intersection(rect) {
            let color = self.resolve(color);
            self.recording.as_mut().unwrap().commands.push(Command {
                rect,
                clip,
                color,
                radius,
                stroke,
                picture: None,
                mask,
                blur: 0,
            });
        }
    }

    pub(super) fn record_shadow(
        &mut self,
        rect: Rect,
        color: Color,
        radius: u32,
        blur: u32,
        around: Option<u32>,
    ) {
        if let Some(clip) = self.clip.intersection(rect) {
            let color = self.resolve(color);
            self.recording.as_mut().unwrap().commands.push(Command {
                rect,
                clip,
                color,
                radius,
                stroke: around,
                picture: None,
                mask: None,
                blur,
            });
        }
    }

    pub(super) fn record_picture(&mut self, rect: Rect, source: Rect) {
        self.record_image(rect, source, 0)
    }
    pub(super) fn record_image(&mut self, rect: Rect, source: Rect, kind: u32) {
        if let Some(clip) = self.clip.intersection(rect) {
            self.recording.as_mut().unwrap().commands.push(Command {
                rect,
                clip,
                color: Color::default(),
                radius: kind,
                stroke: None,
                mask: None,
                picture: Some(source),
                blur: 0,
            });
        }
    }

    /// A sprite clipped to a rounded rectangle; the stroke carries the radius.
    pub(super) fn record_rounded_image(&mut self, rect: Rect, source: Rect, radius: u32) {
        if let Some(clip) = self.clip.intersection(rect) {
            self.recording.as_mut().unwrap().commands.push(Command {
                rect,
                clip,
                color: Color::default(),
                radius: 1,
                stroke: Some(radius),
                mask: None,
                picture: Some(source),
                blur: 0,
            });
        }
    }

    /// `id` is the mask's slot number, see [ICON_SLOT]. Off scale 1 the
    /// mask is stretched to the device size: a stand-in for masks made at
    /// that size.
    pub(crate) fn glyph(&mut self, rect: Rect, id: u32, alpha: &'static [u8], color: Color) {
        if self.scale != 1. {
            let device = self.device(rect);
            let key = (
                alpha.as_ptr() as u64,
                u64::from(rect.width)
                    | u64::from(rect.height) << 16
                    | u64::from(device.width) << 32
                    | u64::from(device.height) << 48,
            );
            return self.device_mask(device, key, color, || {
                super::resample(alpha, rect.width, rect.height, device.width, device.height)
            });
        }
        let Some(rec) = self.recording.as_mut() else {
            return self.mask(rect, alpha, color);
        };
        let Some(clip) = self.clip.intersection(rect) else {
            return;
        };
        if color.a == 0 {
            return;
        }
        // Static baked data keeps this address valid across every frame.
        let key = (alpha.as_ptr() as usize, rect.width, rect.height);
        // Verify the complete key on a hit. Misses use the authoritative map
        // so the same mask is never packed twice.
        let slot = id as usize % HOT;
        let hit = rec.hot[slot];
        let at = if hit.key == key {
            hit.at
        } else {
            let Some(at) = rec.miss(slot, key, rect, alpha) else {
                return self.spill(rect, alpha, color);
            };
            at
        };
        // The text run already resolved the role and clipping above
        // rejected invisible glyphs before touching the mask atlas.
        rec.commands.push(Command {
            rect,
            clip,
            color,
            radius: 0,
            stroke: None,
            picture: None,
            mask: Some(at),
            blur: 0,
        });
    }
}

impl Surface {
    /// A mask at a rectangle in device pixels, made by `make` only when the
    /// atlas lacks the one `key` names. The key must tell apart every mask
    /// its maker can make; the maker's tag keeps makers apart.
    pub(crate) fn device_mask(
        &mut self,
        rect: Rect,
        key: MaskKey,
        color: Color,
        make: impl FnOnce() -> Vec<u8>,
    ) {
        let color = self.resolve(color);
        if color.a == 0 {
            return;
        }
        let Some(clip) = self.clip.intersection(rect) else {
            return;
        };
        let Some(rec) = self.recording.as_mut() else {
            return self.mask_device(rect, &make(), color);
        };
        let at = match rec.keyed.get(&key) {
            Some(&at) => at,
            None => {
                let alpha = make();
                if alpha.len() < rect.width as usize * rect.height as usize {
                    return;
                }
                let Some(at) = rec.insert(rect, &alpha) else {
                    return self.spill(rect, &alpha, color);
                };
                rec.keyed.insert(key, at);
                at
            }
        };
        rec.commands.push(Command {
            rect,
            clip,
            color,
            radius: 0,
            stroke: None,
            picture: None,
            mask: Some(at),
            blur: 0,
        });
    }
}
