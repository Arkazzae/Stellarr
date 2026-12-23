//! A file laid out anew for a decoder that only reads on: what describes it
//! first, then its sound and pictures from the wanted second. Each container
//! says in its own way where that second lies, and a file that does not say,
//! or says it wrongly, is read from its beginning instead.
//!
//! The files are strangers'. Nothing here goes deeper than the containers
//! do, and what is read whole into memory has a limit.
pub(crate) mod mp4;
pub(crate) mod ogg;
pub(crate) mod webm;

use std::{
    io::{self, Read, Seek, SeekFrom},
    ops::Range,
};

pub(crate) enum Piece {
    Made(Vec<u8>),
    /// A part of the file itself.
    Part(Range<u64>),
}
impl Piece {
    fn len(&self) -> u64 {
        match self {
            Self::Made(bytes) => bytes.len() as u64,
            Self::Part(range) => range.end - range.start,
        }
    }
}

/// Where a file goes on after what describes it.
pub(crate) struct Jump {
    pub pieces: Vec<Piece>,
    /// The second the rest begins at.
    pub at: f64,
}

/// The pieces of `file` one after another, as a file of their own.
pub(crate) struct Laid<R> {
    file: R,
    /// Each with where it begins.
    pieces: Vec<(u64, Piece)>,
    size: u64,
    at: u64,
}
impl<R: Read + Seek> Laid<R> {
    pub fn new(file: R, pieces: Vec<Piece>) -> Self {
        let mut size = 0;
        let place = |piece: Piece| {
            let at = size;
            size += piece.len();
            (at, piece)
        };
        Self {
            file,
            pieces: pieces.into_iter().map(place).collect(),
            size,
            at: 0,
        }
    }
}
impl<R: Read + Seek> Read for Laid<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        // The last piece that begins here or before: an empty one has the
        // place of the next.
        let next = self.pieces.partition_point(|(start, _)| *start <= self.at);
        let Some((start, piece)) = next.checked_sub(1).and_then(|n| self.pieces.get(n)) else {
            return Ok(0);
        };
        let inside = self.at - start;
        let most = piece.len().saturating_sub(inside).min(out.len() as u64) as usize;
        if most == 0 {
            return Ok(0);
        }
        let n = match piece {
            Piece::Made(bytes) => {
                let from = inside as usize;
                out[..most].copy_from_slice(&bytes[from..from + most]);
                most
            }
            Piece::Part(range) => {
                self.file.seek(SeekFrom::Start(range.start + inside))?;
                self.file.read(&mut out[..most])?
            }
        };
        self.at += n as u64;
        Ok(n)
    }
}
impl<R: Read + Seek> Seek for Laid<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.size.checked_add_signed(by),
        };
        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

/// The first bytes of a file, fewer when it has no more. It is read from its
/// beginning after that.
pub(crate) fn begins<const N: usize>(file: &mut (impl Read + Seek)) -> io::Result<[u8; N]> {
    file.seek(SeekFrom::Start(0))?;
    let mut head = [0; N];
    let mut n = 0;
    while n < N {
        match file.read(&mut head[n..])? {
            0 => break,
            more => n += more,
        }
    }
    file.seek(SeekFrom::Start(0))?;
    Ok(head)
}
/// `len` bytes from `at` on, unless there are fewer or it is more than
/// `most`.
fn body(file: &mut (impl Read + Seek), at: u64, len: u64, most: u64) -> io::Result<Vec<u8>> {
    if len > most {
        return Err(io::ErrorKind::InvalidData.into());
    }
    file.seek(SeekFrom::Start(at))?;
    let mut bytes = vec![0; len as usize];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests;
