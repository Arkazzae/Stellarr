//! What FFmpeg plays: a file on this disk, or one that is in memory alone.
//! What comes out of an encrypted conversation is the second: it is handed
//! to FFmpeg over its standard input and never becomes a file.
use super::clip::Spool;
use std::{
    io::Write,
    process::{ChildStdin, Command, Stdio},
    sync::Arc,
    thread,
};

#[derive(Clone)]
pub enum Input {
    File(Arc<Spool>),
    Memory(Arc<[u8]>),
}

/// From a pipe FFmpeg reads on from where it is and has decoded what lies
/// before the wanted second to find it. Past this many seconds an MP4 is
/// asked to skip there by its index instead, which it cannot do for a
/// second it has already read by then.
const SKIP: f64 = 30.;

impl Input {
    /// A file that must stay in memory.
    pub fn memory(bytes: Arc<[u8]>) -> Self {
        Self::Memory(indexed_first(&bytes).map_or(bytes, Into::into))
    }
    /// Names the file to `cmd`, to be played from `from` seconds on.
    pub(super) fn after(&self, cmd: &mut Command, from: Option<f64>) {
        let from = from.map(|from| (from, format!("{from:.3}")));
        let from = from.as_ref();
        let seek = |cmd: &mut Command, on: bool| {
            if let Some((_, at)) = from.filter(|_| on) {
                cmd.args(["-ss", at]);
            }
        };
        match self {
            Self::File(file) => {
                seek(cmd, true);
                cmd.arg("-i").arg(file.path());
            }
            Self::Memory(bytes) => {
                let skips = from.is_some_and(|(at, _)| *at >= SKIP) && mp4(bytes);
                seek(cmd, skips);
                // What names other files or addresses opens none of them.
                cmd.args(["-protocol_whitelist", "pipe", "-i", "pipe:0"])
                    .stdin(Stdio::piped());
                seek(cmd, !skips && from.is_some_and(|(at, _)| *at > 0.));
            }
        }
    }
    /// Gives the FFmpeg started with it the file. One that ends before it
    /// read everything, as a stopped one does, ends this as well.
    pub(super) fn pour(&self, to: Option<ChildStdin>) -> Result<(), &'static str> {
        let (Self::Memory(bytes), Some(mut to)) = (self, to) else {
            return Ok(());
        };
        let bytes = bytes.clone();
        let pour = move || drop(to.write_all(&bytes));
        let thread = thread::Builder::new().name("media-in".into()).spawn(pour);
        thread.map(drop).map_err(|_| super::ERROR)
    }
}

fn mp4(bytes: &[u8]) -> bool {
    bytes.get(4..8) == Some(b"ftyp")
}

/// The box at `at`: its name, and where its contents start and end.
fn part(bytes: &[u8], at: usize) -> Option<([u8; 4], usize, usize)> {
    let head = bytes.get(at..at.checked_add(8)?)?;
    let name = head[4..].try_into().ok()?;
    let (head, size) = match u32::from_be_bytes(head[..4].try_into().ok()?) {
        0 => (8, bytes.len() - at),
        1 => {
            let long = bytes.get(at + 8..at + 16)?.try_into().ok()?;
            (16, usize::try_from(u64::from_be_bytes(long)).ok()?)
        }
        size => (8, size as usize),
    };
    let end = at.checked_add(size)?;
    (size >= head && end <= bytes.len()).then_some((name, at + head, end))
}

/// An MP4 whose index lies behind its pictures, with the index before them.
/// Phones and recorders write it last, and from a pipe FFmpeg would only
/// come to it once the pictures it describes had gone by. None when the file
/// is good as it is, or is no such file.
fn indexed_first(bytes: &[u8]) -> Option<Vec<u8>> {
    if !mp4(bytes) {
        return None;
    }
    let (mut at, mut media) = (0, None);
    let (index, end) = loop {
        let (name, _, end) = part(bytes, at)?;
        match &name {
            b"mdat" if media.is_none() => media = Some(at),
            b"moov" => break (at, end),
            _ => {}
        }
        at = end;
    };
    let media = media?;
    let mut moved = bytes[index..end].to_vec();
    let by = moved.len() as u64;
    let (_, inside, _) = part(&moved, 0)?;
    shift(&mut moved[inside..], &|at| {
        if (media as u64..index as u64).contains(&at) {
            at + by
        } else {
            at
        }
    })?;
    Some([&bytes[..media], &moved, &bytes[media..index], &bytes[end..]].concat())
}
/// Points the index in `boxes` at where the pictures and the sound went.
fn shift(boxes: &mut [u8], to: &impl Fn(u64) -> u64) -> Option<()> {
    let mut at = 0;
    while at < boxes.len() {
        let (name, start, end) = part(boxes, at)?;
        let inside = &mut boxes[start..end];
        match &name {
            b"trak" | b"mdia" | b"minf" | b"stbl" => shift(inside, to)?,
            // Version and flags, how many there are, then the places.
            b"stco" => {
                for place in inside.get_mut(8..)?.as_chunks_mut::<4>().0 {
                    let moved = to(u32::from_be_bytes(*place).into());
                    *place = u32::try_from(moved).ok()?.to_be_bytes();
                }
            }
            b"co64" => {
                for place in inside.get_mut(8..)?.as_chunks_mut::<8>().0 {
                    *place = to(u64::from_be_bytes(*place)).to_be_bytes();
                }
            }
            _ => {}
        }
        at = end;
    }
    Some(())
}

#[cfg(test)]
mod tests;
