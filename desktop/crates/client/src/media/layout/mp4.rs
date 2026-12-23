//! MP4 and QuickTime: boxes in one another, each with its size and a name of
//! four letters. The one named `moov` is the index: where in the file each
//! piece of sound and picture lies and when it plays. Phones and recorders
//! write it last.
use super::{Piece, begins, body};
use std::io::{self, Read, Seek};

/// The most an index takes. An hour of video is a few megabytes of it.
const INDEX: u64 = 32 * 1024 * 1024;
/// More boxes than any file has before its index.
const COUNT: usize = 256;
/// How deep a table of places lies: in `trak`, `mdia`, `minf` and `stbl`.
const DEPTH: usize = 4;
/// More tracks than any film has.
const TRACKS: usize = 64;

/// How long before the wanted second FFmpeg may begin to look for a whole
/// picture, and a sound track before the picture it found.
const RUN_UP: f64 = 0.5;
/// What FFmpeg reads at the front of a file to know what is in it, before it
/// jumps. A part of the file this large stays there, as much of it as is
/// here already, but at least the smaller of the two.
const PROBED: u64 = 2 * 1024 * 1024;
const LEAST: u64 = 64 * 1024;

/// A box's name, and where its contents start and end.
struct Atom {
    name: [u8; 4],
    inside: u64,
    end: u64,
}
fn atom(file: &mut (impl Read + Seek), at: u64, size: u64) -> io::Result<Option<Atom>> {
    if at.checked_add(8).is_none_or(|end| end > size) {
        return Ok(None);
    }
    let head = body(file, at, 8, 8)?;
    let (inside, len) = match be32(&head) {
        0 => (8, size - at),
        1 if size - at < 16 => return Ok(None),
        1 => {
            let long = body(file, at + 8, 8, 8)?;
            (16, long.iter().fold(0, |n, b| n << 8 | u64::from(*b)))
        }
        len => (8, len),
    };
    let end = at.checked_add(len).filter(|end| *end <= size);
    let atom = end.filter(|_| len >= inside).map(|end| Atom {
        name: [head[4], head[5], head[6], head[7]],
        inside: at + inside,
        end,
    });
    Ok(atom)
}
fn be32(bytes: &[u8]) -> u64 {
    bytes[..4].iter().fold(0, |n, b| n << 8 | u64::from(*b))
}

/// The box at `at` of what is in memory.
fn part(bytes: &[u8], at: usize) -> Option<([u8; 4], usize, usize)> {
    let head = bytes.get(at..at.checked_add(8)?)?;
    let name = head[4..].try_into().ok()?;
    let (head, size) = match be32(head) {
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
/// The boxes in one, up to the first broken one.
fn parts(bytes: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let (name, start, end) = part(bytes, at)?;
        at = end;
        Some((name, &bytes[start..end]))
    })
}
fn child<'a>(bytes: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    parts(bytes).find(|(n, _)| n == name).map(|(_, b)| b)
}
/// The rows of a table: version and flags, how many there are, then they.
fn rows<const N: usize>(table: &[u8]) -> Option<&[[u8; N]]> {
    let count = be32(table.get(4..8)?) as usize;
    table[8..].as_chunks().0.get(..count)
}

/// Whether a file calls itself one in its first box.
pub(crate) fn is(file: &mut (impl Read + Seek)) -> io::Result<bool> {
    Ok(begins::<8>(file)?.ends_with(b"ftyp"))
}

/// How to play an MP4 to a decoder that only reads on.
pub(crate) struct Plan {
    pub pieces: Vec<Piece>,
    /// Set when the pieces go on from the wanted second, which the index
    /// leads to: how much may be read of the front before going there.
    pub cut: Option<u64>,
}

/// The MP4 with its index in front and, to play from `from` seconds, without
/// most of what lies before them. `here` says how much of the file is at
/// hand from a place on. None when it is no MP4, or good as it is.
pub(crate) fn plan(
    file: &mut (impl Read + Seek),
    size: u64,
    from: f64,
    here: impl Fn(u64) -> u64,
) -> io::Result<Option<Plan>> {
    if !is(file)? {
        return Ok(None);
    }
    let (mut at, mut media, mut index) = (0, None, None);
    for _ in 0..COUNT {
        let Some(atom) = atom(file, at, size)? else {
            break;
        };
        match &atom.name {
            b"mdat" => media = media.or(Some(at)),
            b"moov" if media.is_none() && from <= 0. => return Ok(None),
            b"moov" => index = Some((at, atom.inside, atom.end)),
            // In fragments, each with an index of its own.
            b"moof" => return Ok(None),
            _ => {}
        }
        at = atom.end;
        if media.is_some() && index.is_some() {
            break;
        }
    }
    let (Some(media), Some((start, inside, end))) = (media, index) else {
        return Ok(None);
    };
    let mut index = body(file, start, end - start, INDEX)?;
    let boxes = (inside - start) as usize;
    // What stays of the front, and where the rest goes on.
    let cut = if from > 0. {
        let need = wanted(&index[boxes..], from).filter(|need| need.rest < size);
        need.and_then(|need| {
            let far = need.rest.checked_sub(media)?;
            let first = need.first.checked_sub(media)?.checked_add(LEAST)?;
            // Also without a gap it goes there by the index.
            let kept = first.max(here(media).min(PROBED)).min(far);
            let probed = kept.checked_sub(first)? + LEAST / 2;
            Some((media + kept..need.rest, probed))
        })
    } else {
        None
    };
    if start < media && cut.is_none() {
        return Ok(None);
    }
    let (gap, probed) = cut.map_or((size..size, None), |(gap, n)| (gap, Some(n)));
    let mut pieces = vec![Piece::Part(0..start.min(media))];
    pieces.push(Piece::Made(vec![0; index.len()]));
    let rest = [start.min(media)..start, end..size];
    for part in rest {
        let ends = [
            part.start..part.end.min(gap.start),
            part.start.max(gap.end)..part.end,
        ];
        pieces.extend(ends.into_iter().filter(|p| !p.is_empty()).map(Piece::Part));
    }
    let to = |place: u64| {
        let mut at = 0;
        for piece in &pieces {
            if let Piece::Part(range) = piece
                && place < range.end
            {
                return at + place.saturating_sub(range.start);
            }
            at += piece.len();
        }
        at
    };
    if shift(&mut index[boxes..], DEPTH, &to).is_none() {
        return Ok(None);
    }
    pieces[1] = Piece::Made(index);
    Ok(Some(Plan {
        pieces,
        cut: probed,
    }))
}

/// Points the index in `boxes` at where the pictures and the sound went.
fn shift(boxes: &mut [u8], depth: usize, to: &impl Fn(u64) -> u64) -> Option<()> {
    let mut at = 0;
    while at < boxes.len() {
        let (name, start, end) = part(boxes, at)?;
        let inside = &mut boxes[start..end];
        match &name {
            b"trak" | b"mdia" | b"minf" | b"stbl" => shift(inside, depth.checked_sub(1)?, to)?,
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

/// What an index says is read to play from a second on.
struct Need {
    /// The end of the last track's first piece.
    first: u64,
    /// The first byte of what is needed for the wanted second.
    rest: u64,
}
fn wanted(moov: &[u8], from: f64) -> Option<Need> {
    if child(moov, b"mvex").is_some() {
        return None;
    }
    let movie = scale(child(moov, b"mvhd")?)?;
    let mut tracks = Vec::new();
    for (_, trak) in parts(moov).filter(|(name, _)| name == b"trak") {
        if tracks.len() == TRACKS {
            return None;
        }
        let media = child(trak, b"mdia")?;
        match child(media, b"hdlr")?.get(8..12)? {
            b"vide" => tracks.insert(0, Track::of(trak, media, movie, true)?),
            b"soun" => tracks.push(Track::of(trak, media, movie, false)?),
            _ => {}
        }
    }
    let mut from = from - RUN_UP;
    let mut need = Need {
        first: 0,
        rest: u64::MAX,
    };
    // Pictures first: the sound begins where the whole picture before the
    // wanted second does.
    for track in &tracks {
        let mut sample = track.sample(from)?;
        if track.pictures {
            sample = track.whole(sample);
            from = from.min(track.seconds(sample)? - RUN_UP);
        }
        need.rest = need.rest.min(track.place(sample)?);
        need.first = need.first.max(track.place(0)?.checked_add(track.first)?);
    }
    (!tracks.is_empty()).then_some(need)
}
/// Ticks a second, from the head of the file or of a track.
fn scale(head: &[u8]) -> Option<f64> {
    let at = if *head.first()? == 0 { 12 } else { 20 };
    let ticks = be32(head.get(at..at + 4)?);
    (ticks > 0).then_some(ticks as f64)
}

/// The tables of one track of pictures or sound.
struct Track<'a> {
    pictures: bool,
    /// Ticks a second.
    scale: f64,
    /// The tick the track plays from, and seconds of nothing before it.
    begins: f64,
    delay: f64,
    /// Samples in a row that take as many ticks each.
    steps: &'a [[u8; 8]],
    /// Chunks in a row that hold as many samples each.
    runs: &'a [[u8; 12]],
    /// Samples that need none before them. None when all are such.
    whole: Option<&'a [[u8; 4]]>,
    places: Places<'a>,
    /// Bytes in the first sample.
    first: u64,
}
enum Places<'a> {
    Short(&'a [[u8; 4]]),
    Long(&'a [[u8; 8]]),
}
impl<'a> Track<'a> {
    fn of(trak: &'a [u8], media: &'a [u8], movie: f64, pictures: bool) -> Option<Self> {
        let tables = child(child(media, b"minf")?, b"stbl")?;
        let places = match child(tables, b"stco") {
            Some(short) => Places::Short(rows(short)?),
            None => Places::Long(rows(child(tables, b"co64")?)?),
        };
        let sizes = child(tables, b"stsz")?;
        let first = match be32(sizes.get(4..8)?) {
            0 => be32(sizes.get(12..16)?),
            each => each,
        };
        let whole = match child(tables, b"stss") {
            Some(table) => Some(rows(table)?),
            None => None,
        };
        let edits = child(trak, b"edts").and_then(|edits| child(edits, b"elst"));
        let (delay, begins) = edits.map_or(Some((0., 0.)), |edits| moved(edits, movie))?;
        Some(Self {
            pictures,
            scale: scale(child(media, b"mdhd")?)?,
            begins,
            delay,
            steps: rows(child(tables, b"stts")?)?,
            runs: rows(child(tables, b"stsc")?)?,
            whole,
            places,
            first,
        })
    }
    /// The last sample that begins by `seconds`.
    fn sample(&self, seconds: f64) -> Option<u64> {
        // Below nothing it is the first.
        let tick = ((seconds - self.delay) * self.scale + self.begins) as u64;
        let (mut sample, mut at) = (0u64, 0u64);
        for step in self.steps {
            let (count, each) = (be32(&step[..4]), be32(&step[4..]));
            let end = at.checked_add(count * each)?;
            if tick < end {
                return Some(sample + (tick - at) / each);
            }
            (sample, at) = (sample + count, end);
        }
        sample.checked_sub(1)
    }
    /// The second at which `sample` begins.
    fn seconds(&self, sample: u64) -> Option<f64> {
        let (mut left, mut at) = (sample, 0u64);
        for step in self.steps {
            let (count, each) = (be32(&step[..4]), be32(&step[4..]));
            let n = left.min(count);
            at = at.checked_add(n * each)?;
            left -= n;
            if left == 0 {
                break;
            }
        }
        Some((at as f64 - self.begins) / self.scale + self.delay)
    }
    /// The last whole picture up to `sample`.
    fn whole(&self, sample: u64) -> u64 {
        let Some(whole) = self.whole else {
            return sample;
        };
        // They are counted from one.
        let next = whole.partition_point(|n| be32(n) <= sample + 1);
        let last = next.checked_sub(1).map_or(1, |n| be32(&whole[n]));
        last.saturating_sub(1)
    }
    /// Where the chunk with `sample` lies in the file.
    fn place(&self, sample: u64) -> Option<u64> {
        let mut before = 0u64;
        for (n, run) in self.runs.iter().enumerate() {
            let (first, each) = (be32(&run[..4]).checked_sub(1)?, be32(&run[4..8]));
            let next = self.runs.get(n + 1).map(|run| be32(&run[..4]));
            let held = match next {
                Some(next) => next.checked_sub(first + 1)? * each,
                None => u64::MAX,
            };
            let inside = sample - before;
            if inside < held {
                let chunk = usize::try_from(first + inside.checked_div(each)?).ok()?;
                return match self.places {
                    Places::Short(all) => all.get(chunk).map(|at| be32(at)),
                    Places::Long(all) => all.get(chunk).map(|at| u64::from_be_bytes(*at)),
                };
            }
            before += held;
        }
        None
    }
}
/// How an edit list moves a track: seconds of nothing before it, and the
/// tick it plays from. None for one that does more than that.
fn moved(edits: &[u8], movie: f64) -> Option<(f64, f64)> {
    let long = |bytes: &[u8]| bytes.iter().fold(0u64, |n, b| n << 8 | u64::from(*b));
    let edits: Vec<(u64, i64)> = if *edits.first()? == 0 {
        let each = |e: &[u8; 12]| (be32(&e[..4]), i64::from(be32(&e[4..8]) as i32));
        rows(edits)?.iter().take(3).map(each).collect()
    } else {
        let each = |e: &[u8; 20]| (long(&e[..8]), long(&e[8..16]) as i64);
        rows(edits)?.iter().take(3).map(each).collect()
    };
    match edits[..] {
        [] => Some((0., 0.)),
        [(_, tick)] if tick >= 0 => Some((0., tick as f64)),
        [(nothing, -1), (_, tick)] if tick >= 0 => Some((nothing as f64 / movie, tick as f64)),
        _ => None,
    }
}
