//! Ogg: pages, each with how far the sound has come by its end. There is no
//! index, so the page of a second is found by asking how far a page about
//! there has come, and going nearer by what it answers.
use super::{Jump, Piece, body};
use std::io::{self, Read, Seek};

/// What a page's own head and its table of pieces take at most, and the
/// whole page with them.
const HEAD: usize = 27;
const PAGE: u64 = 27 + 255 + 255 * 255;
/// How often to ask before settling for what was found.
const ASKS: usize = 12;
/// Reading on by this many bytes is quicker than asking again.
const CLOSE: u64 = PAGE;
/// The most the head of a file takes. Vorbis keeps names and pictures there.
const FRONT: u64 = 8 * 1024 * 1024;

struct Page {
    serial: u32,
    /// Samples up to the end of the last packet that ends here, if one does.
    sample: Option<u64>,
    starts_inside: bool,
    /// Packets that end here.
    ends: usize,
    at: u64,
    end: u64,
}
/// The page at `at`, or none when there is none.
fn page(file: &mut (impl Read + Seek), at: u64, size: u64) -> io::Result<Option<Page>> {
    if at.saturating_add(HEAD as u64) > size {
        return Ok(None);
    }
    let head = body(file, at, HEAD as u64, HEAD as u64)?;
    if !head.starts_with(b"OggS\0") {
        return Ok(None);
    }
    let table = u64::from(head[26]);
    let start = at + HEAD as u64 + table;
    if start > size {
        return Ok(None);
    }
    let table = body(file, at + HEAD as u64, table, 255)?;
    let sample = head[6..14].try_into().map_or(u64::MAX, u64::from_le_bytes);
    let end = start + table.iter().map(|n| u64::from(*n)).sum::<u64>();
    Ok((end <= size).then(|| Page {
        serial: u32::from_le_bytes([head[14], head[15], head[16], head[17]]),
        sample: (sample != u64::MAX).then_some(sample),
        starts_inside: head[5] & 1 != 0,
        ends: table.iter().filter(|n| **n < 255).count(),
        at,
        end,
    }))
}
/// The first page of `serial` that a packet ends on, from `at` on.
fn next(
    file: &mut (impl Read + Seek),
    mut at: u64,
    size: u64,
    serial: u32,
) -> io::Result<Option<Page>> {
    let until = at.saturating_add(4 * PAGE).min(size);
    while at < until {
        match page(file, at, size)? {
            Some(page) if page.serial == serial && page.sample.is_some() => {
                return Ok(Some(page));
            }
            Some(page) if page.serial == serial => at = page.end,
            _ => {
                // Somewhere within a page: on to the next one's first letters.
                let window = body(file, at, PAGE.min(size - at), PAGE)?;
                let mut letters = window.windows(4).skip(1);
                match letters.position(|w| w == b"OggS") {
                    Some(n) => at += n as u64 + 1,
                    None => at += window.len().saturating_sub(3).max(1) as u64,
                }
            }
        }
    }
    Ok(None)
}

/// Where to go on in `file` to play from `from` seconds. None when it is not
/// Opus or Vorbis alone, or the second is near the beginning.
pub(crate) fn jump(
    file: &mut (impl Read + Seek),
    size: u64,
    from: f64,
) -> io::Result<Option<Jump>> {
    let Some(first) = page(file, 0, size)? else {
        return Ok(None);
    };
    let head = body(file, first.at, first.end, PAGE)?;
    let head = head.get(HEAD + usize::from(head[26])..).unwrap_or_default();
    // Samples a second its pages count, and how many packets say what it is.
    let (rate, packets) = if head.starts_with(b"OpusHead") {
        (48_000, 2)
    } else if head.starts_with(b"\x01vorbis")
        && let Some(rate) = head.get(12..16).and_then(<[u8]>::first_chunk)
    {
        (u32::from_le_bytes(*rate), 3)
    } else {
        return Ok(None);
    };
    if rate == 0 {
        return Ok(None);
    }
    let goal = (from * f64::from(rate)) as u64;
    let (mut front, mut seen) = (first.end, first.ends);
    while seen < packets {
        match page(file, front, size)? {
            Some(page) if page.serial == first.serial && page.end < FRONT => {
                seen += page.ends;
                front = page.end;
            }
            _ => return Ok(None),
        }
    }
    // The sound has come to `low.1` samples by the byte `low.0`, and past the
    // goal by the page at `high.0`.
    let mut low = (front, 0);
    let mut high = (size, None);
    let mut guess = front;
    for _ in 0..ASKS {
        let Some(page) = next(file, guess, high.0, first.serial)? else {
            if guess <= low.0 {
                break;
            }
            high.0 = guess;
            guess = low.0;
            continue;
        };
        let sample = page.sample.unwrap_or_default();
        if sample <= goal {
            // One that says less than an earlier one did says it wrongly.
            if sample < low.1 {
                return Ok(None);
            }
            low = (page.end, sample);
        } else {
            high = (page.at, Some(sample));
        }
        if high.0 <= low.0.saturating_add(CLOSE) || goal - low.1 < u64::from(rate) {
            break;
        }
        // As far on as the sound took so far, or between the two.
        let (bytes, samples) = match high {
            (at, Some(sample)) => (at - low.0, sample - low.1),
            (_, None) => (low.0 - front, low.1),
        };
        let on = bytes as f64 / samples.max(1) as f64 * (goal - low.1) as f64;
        let last = high.0 - CLOSE;
        guess = (low.0 + on as u64).saturating_sub(PAGE / 8);
        guess = guess.clamp(low.0, last.max(low.0));
    }
    // Page by page to the last one that ends before the goal and has a
    // packet begin right after it.
    let mut found = None;
    let mut on = low;
    while let Some(page) = page(file, on.0, size)? {
        if page.serial != first.serial {
            return Ok(None);
        }
        if !page.starts_inside && on.1 <= goal {
            found = Some(on);
        }
        match page.sample {
            Some(sample) if sample > goal => break,
            Some(sample) => on = (page.end, sample),
            None => on.0 = page.end,
        }
    }
    let far = |(at, _): &(u64, u64)| *at > front;
    Ok(found.filter(far).map(|(at, sample)| Jump {
        pieces: vec![Piece::Part(0..front), Piece::Part(at..size)],
        at: sample as f64 / f64::from(rate),
    }))
}
