//! Pictures kept for the GPU from frame to frame. A picture drawn with
//! [Surface::kept_bitmap] or [Surface::kept_cover] is copied once into the
//! rows below the frame's own sprites and stays there while it is drawn
//! again with the same id and version; only rows written since a frame
//! began are uploaded. Each picture lies in one run of pixels, row after
//! row, as the frame's own sprites do, so the GPU samples both alike.

use super::{Rect, Surface};
use std::{collections::HashMap, ops::Range};

/// The sprite texture's width, and the rows the frame's own sprites take
/// above the kept ones.
pub const SPRITE_SIDE: u32 = 2048;
pub const SPRITE_ROWS: u32 = 2048;
/// Rows the kept space starts with once a picture needs it.
const FIRST_ROWS: u32 = 256;
/// The most rows the kept space grows to, under the GPU's own bound.
const MOST_ROWS: u32 = 4 * SPRITE_SIDE;
/// Frames in a row that draw under an eighth of a grown space before it
/// gives back the rows those frames do not need.
const SHRINK_AFTER: u32 = 600;

/// A picture that keeps its place on the GPU: drawn again with the same
/// `id` and `version`, it is neither copied nor uploaded again. A caller
/// gives a new version when the pixels change.
#[derive(Clone, Copy)]
pub struct Picture<'a> {
    pub id: u64,
    pub version: u64,
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGBA8, `width` × `height`.
    pub rgba: &'a [u8],
}

impl Picture<'_> {
    pub(super) fn valid(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.width <= SPRITE_SIDE
            && self.height <= SPRITE_SIDE
            && self.rgba.len() == 4 * self.width as usize * self.height as usize
    }
}

impl Picture<'static> {
    /// A picture built into the program: its pixels never change or go
    /// away, so where they lie and its size tell it from every other.
    pub fn fixed(width: u32, height: u32, rgba: &'static [u8]) -> Self {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        (rgba.as_ptr() as usize, width, height).hash(&mut hash);
        Self {
            id: hash.finish(),
            version: 0,
            width,
            height,
            rgba,
        }
    }
}

// A picture's pixels would fill any log or failed assertion that printed them.
impl std::fmt::Debug for Picture<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Picture")
            .field("id", &self.id)
            .field("version", &self.version)
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

/// The part of a picture kept: all of it, or the crop a cover drew. Then the
/// width, height and corners it was scaled to, 0 where it was not.
type Key = (u64, [u32; 4], [u32; 3]);

struct Entry {
    version: u64,
    /// The first pixel, counted row after row from the kept space's start.
    start: usize,
    used: u64,
}

pub(super) struct Kept {
    /// RGBA8, [SPRITE_SIDE] pixels a row: what the GPU's copy must hold.
    pixels: Vec<u8>,
    rows: u32,
    most: u32,
    entries: HashMap<Key, Entry>,
    /// How often it was emptied: until then every picture stays in place.
    pub(super) emptied: u64,
    /// The first free pixel.
    next: usize,
    /// Pixels of the pictures this frame drew, each counted once.
    drawn: usize,
    frame: u64,
    revision: u64,
    /// The revision the frame began from, and the rows written since.
    clean: u64,
    dirty: Range<u32>,
    /// Frames in a row that drew under an eighth of the space.
    quiet: u32,
}

impl Kept {
    /// A kept space for a GPU whose largest texture side is `largest`.
    pub(super) fn new(largest: u32) -> Self {
        Self {
            pixels: Vec::new(),
            rows: 0,
            most: largest.saturating_sub(SPRITE_ROWS).min(MOST_ROWS),
            entries: HashMap::new(),
            emptied: 0,
            next: 0,
            drawn: 0,
            frame: 0,
            revision: 0,
            clean: 0,
            dirty: 0..0,
            quiet: 0,
        }
    }

    fn capacity(&self) -> usize {
        self.rows as usize * SPRITE_SIDE as usize
    }

    /// Starts a frame. A space mostly taken is emptied, grown first if the
    /// last frame alone drew more than half of it, so it keeps what the
    /// frames draw now, not what they once drew. A space grown for pictures
    /// no longer drawn shrinks again, emptied, once frames have drawn under
    /// an eighth of it for a while.
    pub(super) fn begin(&mut self) {
        let side = SPRITE_SIDE as usize;
        let first = FIRST_ROWS.min(self.most);
        if self.rows > first && self.drawn * 8 < self.capacity() {
            self.quiet += 1;
        } else {
            self.quiet = 0;
        }
        if self.quiet >= SHRINK_AFTER {
            let mut rows = first;
            while (rows as usize) * side < self.drawn * 2 {
                rows *= 2;
            }
            self.rows = rows.min(self.rows);
            self.pixels.truncate(4 * self.capacity());
            self.pixels.shrink_to_fit();
            self.entries.clear();
            self.emptied += 1;
            self.next = 0;
            // A smaller texture takes what the next frames draw.
            self.revision += 1;
            self.quiet = 0;
        } else if self.next > self.capacity() / 4 * 3 {
            if self.drawn * 2 > self.capacity() {
                self.grow(self.drawn * 2);
            }
            self.entries.clear();
            self.emptied += 1;
            self.next = 0;
        }
        self.frame += 1;
        self.drawn = 0;
        self.clean = self.revision;
        self.dirty = 0..0;
    }

    /// Makes room for `pixels` in all, up to the most rows. False when that
    /// is too few.
    fn grow(&mut self, pixels: usize) -> bool {
        let side = SPRITE_SIDE as usize;
        let mut rows = self.rows.max(FIRST_ROWS.min(self.most));
        while (rows as usize) * side < pixels && rows < self.most {
            rows = (rows * 2).min(self.most);
        }
        if (rows as usize) * side < pixels {
            return false;
        }
        if rows != self.rows {
            self.rows = rows;
            self.pixels.resize(4 * self.capacity(), 0);
            // A larger texture takes all of it again.
            self.revision += 1;
        }
        true
    }

    /// Where `part` of `picture` lies, as a sprite source: copied there
    /// unless it already is, at this version. None when the space is full.
    pub(super) fn place(&mut self, picture: &Picture, part: Rect) -> Option<Rect> {
        let crop = [part.x as u32, part.y as u32, part.width, part.height];
        let key = (picture.id, crop, [0; 3]);
        self.hold(key, picture.version, (part.width, part.height), |to| {
            let (x, y) = (part.x as usize, part.y as usize);
            let (width, row) = (picture.width as usize, 4 * part.width as usize);
            for (line, to) in to.chunks_exact_mut(row).enumerate() {
                let from = 4 * ((y + line) * width + x);
                to.copy_from_slice(&picture.rgba[from..from + row]);
            }
        })
    }

    /// [Kept::place] for `part` scaled to `size` with corners of `radius`:
    /// scaled when it is first drawn so, not again while it stays.
    pub(super) fn place_scaled(
        &mut self,
        picture: &Picture,
        part: Rect,
        size: (u32, u32),
        radius: u32,
    ) -> Option<Rect> {
        let crop = [part.x as u32, part.y as u32, part.width, part.height];
        let key = (picture.id, crop, [size.0, size.1, radius]);
        self.hold(key, picture.version, size, |to| {
            to.copy_from_slice(&super::fitted::scaled(picture, part, size, radius))
        })
    }

    /// Where what `key` names lies, `width` by `height` px; `fill` writes it
    /// unless it is there already, at this version.
    fn hold(
        &mut self,
        key: Key,
        version: u64,
        (width, height): (u32, u32),
        fill: impl FnOnce(&mut [u8]),
    ) -> Option<Rect> {
        let size = width as usize * height as usize;
        let start = match self.entries.get_mut(&key) {
            Some(entry) if entry.version == version => {
                if entry.used != self.frame {
                    entry.used = self.frame;
                    self.drawn += size;
                }
                entry.start
            }
            _ => {
                if self.next + size > self.capacity() && !self.grow(self.next + size) {
                    return None;
                }
                let start = self.next;
                fill(&mut self.pixels[4 * start..4 * (start + size)]);
                let side = SPRITE_SIDE as usize;
                let rows = (start / side) as u32..(start + size).div_ceil(side) as u32;
                self.dirty = if self.dirty.is_empty() {
                    rows
                } else {
                    self.dirty.start.min(rows.start)..self.dirty.end.max(rows.end)
                };
                self.revision += 1;
                self.next += size;
                self.drawn += size;
                let used = self.frame;
                self.entries.insert(
                    key,
                    Entry {
                        version,
                        start,
                        used,
                    },
                );
                start
            }
        };
        let side = SPRITE_SIDE as usize;
        Some(Rect::new(
            (start % side) as i32,
            (SPRITE_ROWS as usize + start / side) as i32,
            width,
            height,
        ))
    }
}

impl Surface {
    /// The kept pictures' pixels, [SPRITE_SIDE] to a row; the rows the
    /// space takes below the frame's own sprites and those holding
    /// pictures; and their revision.
    pub fn kept(&self) -> (&[u8], u32, u32, u64) {
        let kept = &self.recording.as_ref().expect("requires recorder").kept;
        let used = kept.next.div_ceil(SPRITE_SIDE as usize) as u32;
        (&kept.pixels, kept.rows, used, kept.revision)
    }

    /// The kept rows this frame wrote and the revision they were written
    /// over. A copy that holds that revision needs only these rows.
    pub fn kept_rows(&self) -> (u64, Range<u32>) {
        let kept = &self.recording.as_ref().expect("requires recorder").kept;
        (kept.clean, kept.dirty.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::Color;

    fn picture(rgba: &[u8], id: u64, version: u64) -> Picture<'_> {
        Picture {
            id,
            version,
            width: 4,
            height: 2,
            rgba,
        }
    }

    fn pixels(seed: u8) -> Vec<u8> {
        (0..32).map(|i| seed.wrapping_add(i as u8 * 7)).collect()
    }

    /// The pixels a recorded picture's source points at, as the GPU reads
    /// them: one run, row after row.
    fn sampled(s: &Surface, source: Rect) -> Vec<u8> {
        let (data, ..) = s.kept();
        let side = SPRITE_SIDE as usize;
        let start = (source.y as usize - SPRITE_ROWS as usize) * side + source.x as usize;
        let size = (source.width * source.height) as usize;
        data[4 * start..4 * (start + size)].to_vec()
    }

    #[test]
    fn a_kept_picture_is_copied_once_and_again_for_a_new_version() {
        let mut s = Surface::recorder(64, 64);
        let first = pixels(1);
        s.reset();
        assert!(s.kept_bitmap(Rect::new(0, 0, 8, 4), picture(&first, 7, 1), false));
        let source = s.commands()[0].picture.unwrap();
        assert_eq!(sampled(&s, source), first);
        let (_, rows, _, revision) = s.kept();
        assert!(rows > 0);
        assert_eq!(s.kept_rows().1, 0..1);
        assert!(s.sprites().is_empty());
        // Drawn again, twice, elsewhere: nothing to copy or upload.
        s.reset();
        assert!(s.kept_bitmap(Rect::new(10, 0, 8, 4), picture(&first, 7, 1), false));
        assert!(s.kept_bitmap(Rect::new(20, 0, 4, 2), picture(&first, 7, 1), true));
        assert_eq!(s.kept().3, revision);
        assert!(s.kept_rows().1.is_empty());
        assert!(s.commands().iter().all(|c| c.picture == Some(source)));
        // A new version takes new room with its own pixels.
        let second = pixels(90);
        s.reset();
        assert!(s.kept_bitmap(Rect::new(0, 0, 8, 4), picture(&second, 7, 2), false));
        let moved = s.commands()[0].picture.unwrap();
        assert_ne!(moved, source);
        assert_eq!(sampled(&s, moved), second);
        assert!(s.kept().3 > revision);
        assert!(!s.kept_rows().1.is_empty());
    }

    #[test]
    fn a_kept_cover_keeps_the_crop_it_draws() {
        let mut s = Surface::recorder(64, 64);
        let rgba = pixels(3);
        s.reset();
        // A square from a 4 × 2 picture: its middle two columns.
        assert!(s.kept_cover(Rect::new(0, 0, 8, 8), picture(&rgba, 9, 1), 0));
        let source = s.commands()[0].picture.unwrap();
        assert_eq!((source.width, source.height), (2, 2));
        let middle = [&rgba[4..12], &rgba[20..28]].concat();
        assert_eq!(sampled(&s, source), middle);
        // Wide, it is the whole picture: a part of its own.
        assert!(s.kept_cover(Rect::new(0, 10, 16, 8), picture(&rgba, 9, 1), 2));
        let whole = s.commands()[1].picture.unwrap();
        assert_eq!(sampled(&s, whole), rgba);
    }

    #[test]
    fn kept_pictures_draw_as_the_cpu_draws_them() {
        let rgba = pixels(5);
        let draw = |s: &mut Surface| {
            s.clear(Color::rgb(10, 20, 30));
            s.kept_bitmap(Rect::new(1, 1, 9, 5), picture(&rgba, 1, 1), false);
            s.kept_bitmap(Rect::new(12, 1, 6, 6), picture(&rgba, 1, 1), true);
            s.kept_cover(Rect::new(1, 9, 7, 7), picture(&rgba, 1, 1), 3);
        };
        let mut cpu = Surface::new(24, 18);
        draw(&mut cpu);
        let mut kept = Surface::new(24, 18);
        kept.clear(Color::rgb(10, 20, 30));
        kept.bitmap(Rect::new(1, 1, 9, 5), 4, 2, &rgba, false);
        kept.bitmap(Rect::new(12, 1, 6, 6), 4, 2, &rgba, true);
        kept.cover(Rect::new(1, 9, 7, 7), 4, 2, &rgba, 3);
        assert_eq!(cpu.pixels(), kept.pixels());
        // Recorded, each samples the same pixels the transient copy does.
        let mut rec = Surface::recorder(24, 18);
        draw(&mut rec);
        let mut transient = Surface::recorder(24, 18);
        transient.clear(Color::rgb(10, 20, 30));
        transient.bitmap(Rect::new(1, 1, 9, 5), 4, 2, &rgba, false);
        transient.bitmap(Rect::new(12, 1, 6, 6), 4, 2, &rgba, true);
        transient.cover(Rect::new(1, 9, 7, 7), 4, 2, &rgba, 3);
        assert_eq!(rec.commands().len(), transient.commands().len());
        for (a, b) in rec.commands().iter().zip(transient.commands()) {
            let (pa, pb) = (a.picture, b.picture);
            assert_eq!(
                (a.rect, a.clip, a.radius, a.stroke),
                (b.rect, b.clip, b.radius, b.stroke)
            );
            assert_eq!(
                pa.map(|p| (p.width, p.height)),
                pb.map(|p| (p.width, p.height))
            );
            if let (Some(pa), Some(pb)) = (pa, pb) {
                let side = SPRITE_SIDE as usize;
                let start = 4 * (pb.y as usize * side + pb.x as usize);
                let size = 4 * (pb.width * pb.height) as usize;
                assert_eq!(sampled(&rec, pa), transient.sprites()[start..start + size]);
            }
        }
    }

    #[test]
    fn a_full_space_grows_then_starts_over_with_what_frames_draw() {
        // A GPU whose largest side leaves 512 kept rows.
        let mut s = Surface::scaled_recorder(64, 64, 1., SPRITE_ROWS + 512);
        let big = vec![7; 4 * 1024 * 1024];
        let at = |id| Picture {
            id,
            version: 0,
            width: 1024,
            height: 1024,
            rgba: &big,
        };
        s.reset();
        // Each takes 512 rows' worth of pixels: the first fits once grown,
        // the second does not and goes to the frame's own sprites.
        assert!(s.kept_bitmap(Rect::new(0, 0, 8, 8), at(1), false));
        assert_eq!(s.kept().1, 512);
        assert!(s.kept_bitmap(Rect::new(0, 0, 8, 8), at(2), false));
        assert_eq!(s.sprites().len(), big.len());
        let first = s.commands()[0].picture.unwrap();
        assert!(first.y >= SPRITE_ROWS as i32);
        // Full, the next frame starts over: the second now fits, kept.
        s.reset();
        assert!(s.kept_bitmap(Rect::new(0, 0, 8, 8), at(2), false));
        assert!(s.sprites().is_empty());
        assert!(s.commands()[0].picture.unwrap().y >= SPRITE_ROWS as i32);
    }

    #[test]
    fn a_grown_space_shrinks_once_frames_draw_little_of_it() {
        let mut s = Surface::scaled_recorder(64, 64, 1., SPRITE_ROWS + 4096);
        let big = vec![7; 4 * 1024 * 1024];
        let huge = Picture {
            id: 1,
            version: 0,
            width: 1024,
            height: 1024,
            rgba: &big,
        };
        s.reset();
        assert!(s.kept_bitmap(Rect::new(0, 0, 8, 8), huge, false));
        let grown = s.kept().1;
        let small = pixels(4);
        let mut shrank = None;
        for frame in 1..=SHRINK_AFTER + 1 {
            s.reset();
            assert!(s.kept_bitmap(Rect::new(0, 0, 8, 4), picture(&small, 2, 1), false));
            if shrank.is_none() && s.kept().1 < grown {
                shrank = Some(frame);
            }
        }
        // A frame after the big one, its last, grew the space once more;
        // then SHRINK_AFTER frames of one small picture gave it all back.
        assert_eq!(shrank, Some(SHRINK_AFTER + 1));
        let (data, rows, ..) = s.kept();
        assert_eq!(rows, FIRST_ROWS);
        assert_eq!(data.len(), 4 * (FIRST_ROWS * SPRITE_SIDE) as usize);
        let source = s.commands()[0].picture.unwrap();
        assert_eq!(sampled(&s, source), small);
    }

    #[test]
    fn built_in_pictures_are_told_apart_by_where_they_lie() {
        static RED: [u8; 32] = [200; 32];
        static BLUE: [u8; 32] = [40; 32];
        let mut s = Surface::recorder(64, 64);
        s.reset();
        for _ in 0..2 {
            assert!(s.kept_bitmap(Rect::new(0, 0, 4, 2), Picture::fixed(4, 2, &RED), false));
        }
        assert!(s.kept_bitmap(Rect::new(0, 0, 4, 2), Picture::fixed(4, 2, &BLUE), false));
        let sources: Vec<_> = s.commands().iter().map(|c| c.picture.unwrap()).collect();
        assert_eq!(sources[0], sources[1]);
        assert_eq!(sampled(&s, sources[0]), RED);
        assert_eq!(sampled(&s, sources[2]), BLUE);
    }

    #[test]
    fn a_gpu_without_room_draws_kept_pictures_as_sprites() {
        let mut s = Surface::scaled_recorder(64, 64, 1., SPRITE_ROWS);
        let rgba = pixels(8);
        s.reset();
        assert!(s.kept_bitmap(Rect::new(0, 0, 8, 4), picture(&rgba, 1, 1), false));
        assert_eq!(s.kept().1, 0);
        assert_eq!(s.sprites(), rgba);
    }
}
