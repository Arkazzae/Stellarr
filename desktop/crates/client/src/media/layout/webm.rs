//! WebM and Matroska: elements in one another, each with its id and size.
//! The Cues say in which cluster a second lies; players write them at either
//! end, and a recorder that streams writes none.
use super::{Jump, Piece, body};
use std::io::{self, Read, Seek, SeekFrom};

pub(crate) const EBML: u32 = 0x1a45_dfa3;
pub(crate) const SEGMENT: u32 = 0x1853_8067;
pub(crate) const CLUSTER: u32 = 0x1f43_b675;
pub(crate) const TRACKS: u32 = 0x1654_ae6b;
const SEEK_HEAD: u32 = 0x114d_9b74;
const INFO: u32 = 0x1549_a966;
const CUES: u32 = 0x1c53_bb6b;
const CHECKSUM: u32 = 0xbf;

/// The most a head, and the Cues of a long film, take.
const MOST: u64 = 4 * 1024 * 1024;
/// More elements than any file has before its first cluster.
const COUNT: usize = 256;

/// A number of one to `most` bytes, whose first says how many. With `whole`
/// that mark stays in it, as it does in an id.
fn vint(first: u8, most: usize, whole: bool, mut rest: impl FnMut() -> Option<u8>) -> Option<u64> {
    let len = first.leading_zeros() as usize + 1;
    if len > most {
        return None;
    }
    let mut n = u64::from(first);
    for _ in 1..len {
        n = n << 8 | u64::from(rest()?);
    }
    Some(if whole { n } else { n & ones(len) })
}
fn ones(len: usize) -> u64 {
    (1 << (7 * len)) - 1
}
/// A size or a track's number, taken off the front of `bytes`. None within
/// is a size left open.
pub(crate) fn number(bytes: &mut &[u8]) -> Option<Option<u64>> {
    let all = *bytes;
    let (first, mut rest) = all.split_first()?;
    let n = vint(*first, 8, false, || {
        let (byte, after) = rest.split_first()?;
        rest = after;
        Some(*byte)
    })?;
    *bytes = rest;
    Some((n != ones(first.leading_zeros() as usize + 1)).then_some(n))
}
/// The next element of a body that is in memory whole.
pub(crate) fn element<'a>(bytes: &mut &'a [u8]) -> Option<(u32, &'a [u8])> {
    let mut rest = *bytes;
    let mut byte = || {
        let (byte, after) = rest.split_first()?;
        rest = after;
        Some(*byte)
    };
    let first = byte()?;
    let id = vint(first, 4, true, byte)? as u32;
    let size = usize::try_from(number(&mut rest)??).ok()?;
    let (inside, rest) = rest.split_at_checked(size)?;
    *bytes = rest;
    Some((id, inside))
}
/// The elements of a body, up to the first broken one.
pub(crate) fn elements(mut bytes: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    std::iter::from_fn(move || element(&mut bytes))
}
pub(crate) fn child(bytes: &[u8], id: u32) -> Option<&[u8]> {
    elements(bytes).find(|(key, _)| *key == id).map(|(_, b)| b)
}
/// A whole number, as many bytes as it needs.
pub(crate) fn unsigned(bytes: &[u8]) -> Option<u64> {
    (bytes.len() <= 8).then(|| bytes.iter().fold(0, |n, b| n << 8 | u64::from(*b)))
}

/// An element's id and its size, none when that is left open.
pub(crate) type Head = (u32, Option<u64>);
/// Reads an element's head, or none at the file's end.
pub(crate) fn head(file: &mut impl Read) -> io::Result<Option<Head>> {
    let mut failed = None;
    let mut byte = |file: &mut dyn Read| {
        let mut byte = [0];
        match file.read_exact(&mut byte) {
            Ok(()) => Some(byte[0]),
            Err(e) => {
                failed = Some(e);
                None
            }
        }
    };
    let bad = || io::Error::from(io::ErrorKind::InvalidData);
    let Some(first) = byte(file) else {
        return match failed {
            Some(e) if e.kind() != io::ErrorKind::UnexpectedEof => Err(e),
            _ => Ok(None),
        };
    };
    let id = vint(first, 4, true, || byte(file));
    let size = id.and_then(|_| {
        let first = byte(file)?;
        let n = vint(first, 8, false, || byte(file))?;
        Some((n != ones(first.leading_zeros() as usize + 1)).then_some(n))
    });
    match (id, size, failed) {
        (Some(id), Some(size), _) => Ok(Some((id as u32, size))),
        (_, _, Some(e)) => Err(e),
        _ => Err(bad()),
    }
}

/// Where to go on in `file` to play from `from` seconds, by its Cues. None
/// when it has none, or is not far enough in to be worth it.
pub(crate) fn jump(
    file: &mut (impl Read + Seek),
    size: u64,
    from: f64,
) -> io::Result<Option<Jump>> {
    file.seek(SeekFrom::Start(0))?;
    let Some((EBML, Some(len))) = head(file)? else {
        return Ok(None);
    };
    file.seek(SeekFrom::Current(len.min(size) as i64))?;
    let Some((SEGMENT, _)) = head(file)? else {
        return Ok(None);
    };
    // Every place in the file is counted from here.
    let start = file.stream_position()?;
    let (mut cues, mut info, mut tracks, mut places) = (None, None, None, None);
    let mut first = None;
    for _ in 0..COUNT {
        let at = file.stream_position()?;
        let Some((id, len)) = head(file)? else {
            break;
        };
        if id == CLUSTER {
            first = Some(at);
            break;
        }
        let Some(len) = len else {
            return Ok(None);
        };
        let inside = file.stream_position()?;
        let Some(end) = inside.checked_add(len).filter(|end| *end <= size) else {
            return Ok(None);
        };
        let kept = match id {
            SEEK_HEAD => Some(&mut places),
            INFO => Some(&mut info),
            TRACKS => Some(&mut tracks),
            CUES => Some(&mut cues),
            _ => None,
        };
        if let Some(kept) = kept {
            *kept = Some(body(file, inside, len, MOST)?);
        }
        file.seek(SeekFrom::Start(end))?;
    }
    let (Some(first), Some(tracks)) = (first, tracks) else {
        return Ok(None);
    };
    if cues.is_none() {
        let Some(at) = places.as_deref().and_then(cues_at) else {
            return Ok(None);
        };
        let Some(at) = start.checked_add(at).filter(|at| *at < size) else {
            return Ok(None);
        };
        file.seek(SeekFrom::Start(at))?;
        let Some((CUES, Some(len))) = head(file)? else {
            return Ok(None);
        };
        let inside = file.stream_position()?;
        cues = Some(body(file, inside, len, MOST)?);
    }
    // Nanoseconds in a tick, a millisecond unless it says otherwise.
    let tick = info.as_deref().and_then(|info| child(info, 0x2a_d7b1));
    let tick = tick.map_or(Some(1_000_000), unsigned).unwrap_or(0) as f64 / 1e9;
    if tick <= 0. {
        return Ok(None);
    }
    let place = cues
        .as_deref()
        .and_then(|cues| cluster(cues, main_track(&tracks)?, from / tick));
    let Some(at) = place
        .and_then(|at| start.checked_add(at))
        .filter(|at| (first + 1..size).contains(at))
    else {
        return Ok(None);
    };
    // The cluster itself says when it begins, first of all but for a
    // checksum, which FFmpeg writes.
    file.seek(SeekFrom::Start(at))?;
    let Some((CLUSTER, _)) = head(file)? else {
        return Ok(None);
    };
    let mut time = head(file)?;
    if let Some((CHECKSUM, Some(len))) = time {
        file.seek(SeekFrom::Current(len.min(size) as i64))?;
        time = head(file)?;
    }
    let Some((0xe7, Some(len))) = time else {
        return Ok(None);
    };
    let inside = file.stream_position()?;
    let begins = unsigned(&body(file, inside, len, 8)?).unwrap_or(u64::MAX) as f64 * tick;
    Ok((begins <= from).then(|| Jump {
        pieces: vec![Piece::Part(0..first), Piece::Part(at..size)],
        at: begins,
    }))
}
/// Where the SeekHead says the Cues are.
fn cues_at(places: &[u8]) -> Option<u64> {
    let seeks = elements(places).filter(|(id, _)| *id == 0x4dbb);
    let names_cues = |seek| child(seek, 0x53ab).is_some_and(|id| id == CUES.to_be_bytes());
    let mut cues = seeks.filter(|(_, seek)| names_cues(seek));
    unsigned(child(cues.next()?.1, 0x53ac)?)
}
/// The number of the first track of pictures, or without one of sound.
fn main_track(tracks: &[u8]) -> Option<u64> {
    let numbered = |kind: u8| {
        let of_kind = move |track: &&[u8]| child(track, 0x83).is_some_and(|k| k == [kind]);
        let mut tracks = elements(tracks).filter(|(id, _)| *id == 0xae);
        let track = tracks.by_ref().map(|(_, track)| track).find(of_kind)?;
        unsigned(child(track, 0xd7)?)
    };
    numbered(1).or_else(|| numbered(2))
}
/// Where the Cues put the last point of `track` up to `tick`.
fn cluster(cues: &[u8], track: u64, tick: f64) -> Option<u64> {
    let mut best: Option<(u64, u64)> = None;
    for (_, point) in elements(cues).filter(|(id, _)| *id == 0xbb) {
        let time = child(point, 0xb3).and_then(unsigned)?;
        if time as f64 > tick || best.is_some_and(|(t, _)| t > time) {
            continue;
        }
        let mut places = elements(point).filter(|(id, _)| *id == 0xb7);
        let own = places.find(|(_, p)| child(p, 0xf7).and_then(unsigned) == Some(track));
        if let Some(at) = own.and_then(|(_, p)| child(p, 0xf1)).and_then(unsigned) {
            best = Some((time, at));
        }
    }
    best.map(|(_, at)| at)
}
