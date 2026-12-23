//! What MediaRecorder writes: WebM with one track of Opus, each packet in a
//! block of its own. It is read as it comes, and nothing is kept but the
//! element being read, whose size has a limit.
use super::*;
use crate::media::layout::webm::{CLUSTER, EBML, Head, SEGMENT, TRACKS, element, head, number};
use std::io::{BufReader, Read};

/// The most what describes the track takes, and a group of one block.
const MOST: u64 = 64 * 1024;

/// The file, and how far it was read.
struct Elements<R> {
    file: BufReader<R>,
    at: u64,
}
impl<R: Read> Read for Elements<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let n = self.file.read(out)?;
        self.at += n as u64;
        Ok(n)
    }
}
impl<R: Read> Elements<R> {
    fn next(&mut self) -> ResultWire<Option<Head>> {
        head(self).map_err(|_| INVALID)
    }
    fn body(&mut self, size: Option<u64>) -> ResultWire<Vec<u8>> {
        let size = size.filter(|size| *size <= MOST).ok_or(INVALID)?;
        let mut body = vec![0; size as usize];
        self.read_exact(&mut body).map_err(|_| INVALID)?;
        Ok(body)
    }
    fn skip(&mut self, size: Option<u64>) -> ResultWire<()> {
        let size = size.ok_or(INVALID)?;
        let gone = std::io::copy(&mut self.by_ref().take(size), &mut std::io::sink());
        (gone.map_err(|_| INVALID)? == size)
            .then_some(())
            .ok_or(INVALID)
    }
}
/// The one element with this id, and an error when there are more.
fn field(mut bytes: &[u8], id: u32) -> ResultWire<&[u8]> {
    let mut found = None;
    while !bytes.is_empty() {
        let (key, value) = element(&mut bytes).ok_or(INVALID)?;
        if key == id && found.replace(value).is_some() {
            return Err(INVALID);
        }
    }
    found.ok_or(INVALID)
}
/// The number of the only track, and its decoder.
fn track(tracks: &[u8]) -> ResultWire<(u64, Stream)> {
    let track = field(tracks, 0xae)?;
    let [index] = field(track, 0xd7)? else {
        return Err(INVALID);
    };
    let head = field(track, 0x63a2)?;
    if *index == 0 || field(track, 0x83)? != [2] || field(track, 0x86)? != b"A_OPUS" {
        return Err(INVALID);
    }
    Ok((u64::from(*index), Stream::open(head)?))
}
/// `size` is the file's own, which one that was cut short falls behind.
pub(super) fn decode(file: impl Read, size: u64, each: Each) -> ResultWire<()> {
    let mut file = Elements {
        file: BufReader::new(file),
        at: 0,
    };
    let Some((EBML, about)) = file.next()? else {
        return Err(INVALID);
    };
    if field(&file.body(about)?, 0x4282)? != b"webm" {
        return Err(INVALID);
    }
    let Some((SEGMENT, inside)) = file.next()? else {
        return Err(INVALID);
    };
    let end = file.at.saturating_add(inside.unwrap_or(0));
    if end > size {
        return Err(INVALID);
    }
    let end = inside.map_or(u64::MAX, |_| end);
    let mut opened: Option<(u64, Stream)> = None;
    let (mut skip, mut heard) = (0, false);
    while file.at < end
        && let Some((id, len)) = file.next()?
    {
        let data = match id {
            // What is in a cluster comes next, also in one left open.
            CLUSTER => continue,
            TRACKS if opened.is_none() => {
                let (index, stream) = track(&file.body(len)?)?;
                skip = stream.skip;
                opened = Some((index, stream));
                continue;
            }
            TRACKS => return Err(INVALID),
            0xa0 | 0xa3 => file.body(len)?,
            _ => {
                file.skip(len)?;
                continue;
            }
        };
        let (index, stream) = opened.as_mut().ok_or(INVALID)?;
        let mut packet = if id == 0xa0 {
            field(&data, 0xa1)?
        } else {
            &data[..]
        };
        if number(&mut packet) != Some(Some(*index))
            || !(4..=8195).contains(&packet.len())
            || packet[2] & 6 != 0
        {
            return Err(INVALID);
        }
        let frames = stream.decode(&packet[3..])?;
        let trim = frames.len().min(skip);
        skip -= trim;
        if frames.len() > trim {
            heard = true;
            each(&frames[trim..], 48_000)?
        }
    }
    if heard { Ok(()) } else { Err(INVALID) }
}

#[test]
fn chromium_media_recorder() {
    // Chromium 156 MediaRecorder(audio/webm;codecs=opus), Web Audio
    // ConstantSourceNode with offset zero, no physical input or output.
    let bytes = include_bytes!("chromium-silence.webm");
    let decode = |bytes: &[u8], each: Each| self::decode(bytes, bytes.len() as u64, each);
    let mut count = 0;
    decode(bytes, &mut |pcm, _| {
        assert!(pcm.as_flattened().iter().all(|v| v.abs() < 0.01));
        count += pcm.len();
        Ok(())
    })
    .unwrap();
    assert_eq!(count, 7 * 2880);
    for end in 0..bytes.len() {
        assert!(decode(&bytes[..end], &mut |_, _| Ok(())).is_err());
    }
    let mut altered = *bytes;
    let id = bytes.windows(6).position(|w| w == b"A_OPUS").unwrap();
    altered[id] = b'V';
    assert!(decode(&altered, &mut |_, _| Ok(())).is_err());
}
