//! Pictures the helper paints and the app reads, in one file both processes
//! map (on macOS a shared memory object, see `macos`). The file holds a header
//! page and `SLOTS` slots, each big enough for the largest picture the app
//! allows, as tightly packed BGRA rows.
//!
//! Ownership moves with messages, never with flags in the file: the helper
//! writes a slot nobody reads, then sends `Frame`; the app reads it and sends
//! `Release`. Neither side trusts sizes from the other beyond the slot.

use crate::wire::Rect;
use memmap2::{MmapOptions, MmapRaw};
use std::io;
use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::{open, place, remove};
#[cfg(not(target_os = "macos"))]
use std::fs::{File, remove_file as remove};

pub const SLOTS: u32 = 3;
/// A page of memory. macOS rounds a shared object's size up to whole pages,
/// and Apple silicon's are four times as large.
const PAGE: usize = if cfg!(target_os = "macos") {
    16384
} else {
    4096
};
const HEADER: usize = PAGE;
const MAGIC: &[u8; 8] = b"STLRFRM1";

pub struct Frames {
    map: MmapRaw,
    slot_bytes: usize,
    path: Option<PathBuf>,
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("engine frames: {what}"))
}

#[cfg(not(target_os = "macos"))]
fn place(dir: &Path) -> PathBuf {
    dir.join(format!(
        "stellarr-frames-{}-{:016x}",
        std::process::id(),
        crate::random()
    ))
}

#[cfg(not(target_os = "macos"))]
fn open(path: &Path, new: bool) -> io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create_new(new);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Shared for reading, writing and deleting, kept in memory where it can be.
        options.share_mode(1 | 2 | 4).attributes(0x100);
    }
    options.open(path)
}

impl Frames {
    /// Creates the file in `dir`, which only this user may enter, sized for
    /// pictures up to `max_width` × `max_height`.
    pub fn create(dir: &Path, max_width: u32, max_height: u32) -> io::Result<Self> {
        let pixels = (max_width as usize)
            .checked_mul(max_height as usize)
            .and_then(|n| n.checked_mul(4))
            .filter(|n| *n > 0 && *n <= 64 << 20)
            .ok_or_else(|| invalid("size"))?;
        let slot_bytes = pixels.next_multiple_of(PAGE);
        let path = place(dir);
        let file = open(&path, true)?;
        let total = HEADER + slot_bytes * SLOTS as usize;
        file.set_len(total as u64)?;
        let map = MmapOptions::new().map_raw(&file)?;
        let mut header = [0u8; 32];
        header[..8].copy_from_slice(MAGIC);
        header[8..12].copy_from_slice(&SLOTS.to_le_bytes());
        header[12..16].copy_from_slice(&max_width.to_le_bytes());
        header[16..20].copy_from_slice(&max_height.to_le_bytes());
        header[24..32].copy_from_slice(&(slot_bytes as u64).to_le_bytes());
        // SAFETY: the mapping is at least HEADER bytes long and nobody else has it yet.
        unsafe { std::ptr::copy_nonoverlapping(header.as_ptr(), map.as_mut_ptr(), header.len()) };
        Ok(Self {
            map,
            slot_bytes,
            path: Some(path),
        })
    }

    /// Opens a file the app created.
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = open(path, false)?;
        let map = MmapOptions::new().map_raw(&file)?;
        if map.len() < HEADER {
            return Err(invalid("short file"));
        }
        let mut header = [0u8; 32];
        // SAFETY: the mapping is at least HEADER bytes long.
        unsafe { std::ptr::copy_nonoverlapping(map.as_ptr(), header.as_mut_ptr(), header.len()) };
        let slots = u32::from_le_bytes(header[8..12].try_into().unwrap());
        let slot_bytes = u64::from_le_bytes(header[24..32].try_into().unwrap()) as usize;
        if &header[..8] != MAGIC
            || slots != SLOTS
            || HEADER.checked_add(
                slot_bytes
                    .checked_mul(SLOTS as usize)
                    .ok_or_else(|| invalid("size"))?,
            ) != Some(map.len())
        {
            return Err(invalid("header"));
        }
        Ok(Self {
            map,
            slot_bytes,
            path: None,
        })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The largest picture, in bytes, one slot holds.
    pub fn slot_bytes(&self) -> usize {
        self.slot_bytes
    }

    /// Whether a picture of this size fits a slot.
    pub fn fits(&self, width: u32, height: u32) -> bool {
        (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .is_some_and(|n| n <= self.slot_bytes)
    }

    fn slot(&self, slot: u32) -> io::Result<*mut u8> {
        if slot >= SLOTS {
            return Err(invalid("slot"));
        }
        // SAFETY: the slot lies inside the mapping, checked when it was made.
        Ok(unsafe {
            self.map
                .as_mut_ptr()
                .add(HEADER + slot as usize * self.slot_bytes)
        })
    }

    /// The helper copies `rect` of a BGRA picture with rows of `stride`
    /// bytes into `slot`, laid out `width` pixels wide.
    ///
    /// # Safety
    /// `source` must be valid for reads of `stride * height` bytes.
    pub unsafe fn write(
        &self,
        slot: u32,
        source: *const u8,
        stride: usize,
        width: u32,
        height: u32,
        rect: Rect,
    ) -> io::Result<()> {
        if !self.fits(width, height) || stride < width as usize * 4 {
            return Err(invalid("picture size"));
        }
        let base = self.slot(slot)?;
        let rect = rect.clamp(width, height);
        let row = rect.width as usize * 4;
        for y in rect.y..rect.y + rect.height {
            let from = y as usize * stride + rect.x as usize * 4;
            let to = (y as usize * width as usize + rect.x as usize) * 4;
            // SAFETY: both rows lie inside their buffers: the source by the
            // caller's promise, the slot because the picture fits it.
            unsafe { std::ptr::copy_nonoverlapping(source.add(from), base.add(to), row) };
        }
        Ok(())
    }

    /// The app copies `rect` of the picture in `slot` into an RGBA image of
    /// the same size, swapping blue and red.
    pub fn read_rgba(
        &self,
        slot: u32,
        width: u32,
        height: u32,
        rect: Rect,
        target: &mut [u8],
    ) -> io::Result<()> {
        if !self.fits(width, height) || target.len() != width as usize * height as usize * 4 {
            return Err(invalid("picture size"));
        }
        let base = self.slot(slot)?;
        let rect = rect.clamp(width, height);
        let mut row = vec![0u8; rect.width as usize * 4];
        for y in rect.y..rect.y + rect.height {
            let at = (y as usize * width as usize + rect.x as usize) * 4;
            // SAFETY: the row lies inside the slot because the picture fits it.
            // The helper does not write this slot until it is released.
            unsafe { std::ptr::copy_nonoverlapping(base.add(at), row.as_mut_ptr(), row.len()) };
            for (out, bgra) in target[at..at + row.len()]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(row.as_chunks::<4>().0)
            {
                out.copy_from_slice(&[bgra[2], bgra[1], bgra[0], bgra[3]]);
            }
        }
        Ok(())
    }

    /// Removes the file from its folder once both sides have it mapped; the
    /// memory stays until both unmap it.
    pub fn unlink(&mut self) -> io::Result<()> {
        match self.path.take() {
            Some(path) => remove(&path),
            None => Ok(()),
        }
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        let _ = self.unlink();
    }
}

/// The helper's bookkeeping of the slots: which the app holds, what each
/// slot lacks of the current picture, and what changed since the last frame
/// sent. A paint that finds every slot held is not lost: its damage goes out
/// with the next frame.
pub struct Publisher {
    pub frames: Frames,
    held: [bool; SLOTS as usize],
    missing: [Rect; SLOTS as usize],
    pending: Rect,
    size: (u32, u32),
}

impl Publisher {
    pub fn new(frames: Frames) -> Self {
        Self {
            frames,
            held: [false; SLOTS as usize],
            missing: [Rect::default(); SLOTS as usize],
            pending: Rect::default(),
            size: (0, 0),
        }
    }

    /// The app gave a slot back. True when damage waits for a new paint.
    pub fn release(&mut self, slot: u32) -> bool {
        if let Some(held) = self.held.get_mut(slot as usize) {
            *held = false;
        }
        !self.pending.is_empty()
    }

    /// Publishes a whole BGRA picture whose `dirty` part changed. Returns the
    /// frame to send, or `None` while the app holds every slot.
    ///
    /// # Safety
    /// `source` must be valid for reads of `stride * height` bytes.
    pub unsafe fn paint(
        &mut self,
        source: *const u8,
        stride: usize,
        width: u32,
        height: u32,
        dirty: Rect,
    ) -> io::Result<Option<(u32, Rect)>> {
        if !self.frames.fits(width, height) {
            return Err(invalid("picture larger than a slot"));
        }
        let full = Rect::new(0, 0, width, height);
        let dirty = if self.size != (width, height) {
            self.size = (width, height);
            full
        } else {
            dirty.clamp(width, height)
        };
        self.pending = self.pending.union(dirty);
        for missing in &mut self.missing {
            *missing = if dirty == full {
                full
            } else {
                missing.union(dirty)
            };
        }
        let Some(slot) = (0..SLOTS).find(|s| !self.held[*s as usize]) else {
            return Ok(None);
        };
        let region = self.missing[slot as usize];
        // SAFETY: forwarded from the caller.
        unsafe {
            self.frames
                .write(slot, source, stride, width, height, region)?
        };
        self.missing[slot as usize] = Rect::default();
        self.held[slot as usize] = true;
        let sent = std::mem::take(&mut self.pending);
        Ok(Some((slot, sent)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_crosses_with_its_colours_swapped() {
        let dir = std::env::temp_dir();
        let mut app = Frames::create(&dir, 4, 3).unwrap();
        let helper = Frames::open(app.path().unwrap()).unwrap();
        app.unlink().unwrap();
        let bgra: Vec<u8> = (0..4 * 3).flat_map(|i| [i as u8, 100, 200, 255]).collect();
        // SAFETY: the buffer holds 4 × 3 BGRA pixels.
        unsafe {
            helper
                .write(1, bgra.as_ptr(), 16, 4, 3, Rect::new(0, 0, 4, 3))
                .unwrap();
        }
        let mut rgba = vec![0; 4 * 3 * 4];
        app.read_rgba(1, 4, 3, Rect::new(1, 1, 2, 1), &mut rgba)
            .unwrap();
        assert_eq!(&rgba[..20], &[0; 20]);
        assert_eq!(&rgba[20..28], &[200, 100, 5, 255, 200, 100, 6, 255]);
        assert!(!helper.fits(4096, 2));
        assert!(
            app.read_rgba(3, 4, 3, Rect::new(0, 0, 1, 1), &mut rgba)
                .is_err()
        );
    }

    #[test]
    fn damage_skipped_while_every_slot_is_held_arrives_later() {
        let dir = std::env::temp_dir();
        let app = Frames::create(&dir, 8, 8).unwrap();
        let mut publisher = Publisher::new(Frames::open(app.path().unwrap()).unwrap());
        let mut picture = vec![0u8; 8 * 8 * 4];
        let mut seen = vec![0u8; 8 * 8 * 4];
        let paint = |publisher: &mut Publisher, picture: &[u8], dirty| {
            // SAFETY: the picture holds 8 × 8 BGRA pixels.
            unsafe { publisher.paint(picture.as_ptr(), 32, 8, 8, dirty).unwrap() }
        };
        let (first, all) = paint(&mut publisher, &picture, Rect::new(0, 0, 1, 1)).unwrap();
        assert_eq!(all, Rect::new(0, 0, 8, 8), "a new size sends everything");
        app.read_rgba(first, 8, 8, all, &mut seen).unwrap();
        // The app keeps the first slot and two more; the fourth paint waits.
        let mut held = vec![first];
        for i in 1..3u8 {
            picture[(i as usize * 8 + i as usize) * 4] = i;
            let (slot, dirty) = paint(
                &mut publisher,
                &picture,
                Rect::new(i.into(), i.into(), 1, 1),
            )
            .unwrap();
            app.read_rgba(slot, 8, 8, dirty, &mut seen).unwrap();
            held.push(slot);
        }
        picture[(5 * 8 + 5) * 4] = 9;
        assert!(paint(&mut publisher, &picture, Rect::new(5, 5, 1, 1)).is_none());
        assert!(publisher.release(held[0]));
        picture[(6 * 8 + 6) * 4] = 7;
        let (slot, dirty) = paint(&mut publisher, &picture, Rect::new(6, 6, 1, 1)).unwrap();
        assert_eq!(slot, held[0]);
        assert_eq!(dirty, Rect::new(5, 5, 2, 2));
        app.read_rgba(slot, 8, 8, dirty, &mut seen).unwrap();
        let swapped: Vec<u8> = picture
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect();
        assert_eq!(seen, swapped);
    }
}
