//! Narrow MediaRecorder WebM reader. Borrow only checked slices, no seeking,
//! recursion or allocation from element sizes. Only one unlaced Opus track.
use super::*;

const SEGMENT: u64 = 0x18538067;
const CLUSTER: u64 = 0x1f43b675;
const TRACKS: u64 = 0x1654ae6b;

fn vint(bytes: &mut &[u8], id: bool) -> ResultWire<Option<u64>> {
    let first = *bytes.first().ok_or(INVALID)?;
    let len = first.leading_zeros() as usize + 1;
    if len > if id { 4 } else { 8 } {
        return Err(INVALID);
    }
    let (value, rest) = bytes.split_at_checked(len).ok_or(INVALID)?;
    *bytes = rest;
    let mut n = value.iter().fold(0u64, |n, b| n * 256 + u64::from(*b));
    if !id {
        let mask = (1u64 << (7 * len)) - 1;
        n &= mask;
        if n == mask {
            return Ok(None);
        }
    }
    Ok(Some(n))
}
fn element<'a>(bytes: &mut &'a [u8]) -> ResultWire<(u64, &'a [u8])> {
    let id = vint(bytes, true)?.ok_or(INVALID)?;
    let n = match vint(bytes, false)? {
        None if matches!(id, SEGMENT | CLUSTER) => bytes.len(),
        None => return Err(INVALID),
        Some(n) => usize::try_from(n).map_err(|_| INVALID)?,
    };
    let (value, rest) = bytes.split_at_checked(n).ok_or(INVALID)?;
    *bytes = rest;
    Ok((id, value))
}
fn field(mut bytes: &[u8], id: u64) -> ResultWire<&[u8]> {
    let mut found = None;
    while !bytes.is_empty() {
        let (key, value) = element(&mut bytes)?;
        if key == id && found.replace(value).is_some() {
            return Err(INVALID);
        }
    }
    found.ok_or(INVALID)
}
pub(super) fn decode(mut bytes: &[u8], each: Each) -> ResultWire<()> {
    let (id, header) = element(&mut bytes)?;
    if id != 0x1a45dfa3 || field(header, 0x4282)? != b"webm" {
        return Err(INVALID);
    }
    let mut segment = field(bytes, SEGMENT)?;
    let track = field(field(segment, TRACKS)?, 0xae)?;
    let [index] = field(track, 0xd7)? else {
        return Err(INVALID);
    };
    let head = field(track, 0x63a2)?;
    if *index == 0 || field(track, 0x83)? != [2] || field(track, 0x86)? != b"A_OPUS" {
        return Err(INVALID);
    }
    let mut stream = Stream::open(head)?;
    let mut skip = stream.skip;
    let mut heard = false;
    while !segment.is_empty() {
        let (key, mut cluster) = element(&mut segment)?;
        if key != CLUSTER {
            continue;
        }
        while !cluster.is_empty() {
            let (id, data) = element(&mut cluster)?;
            let mut packet = match id {
                0xa3 => data,
                0xa0 => field(data, 0xa1)?,
                // Open-ended, streaming clusters can follow each other.
                CLUSTER => {
                    cluster = data;
                    continue;
                }
                _ => continue,
            };
            if vint(&mut packet, false)? != Some(u64::from(*index))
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
    }
    if heard { Ok(()) } else { Err(INVALID) }
}

#[test]
fn chromium_media_recorder() {
    // Chromium 156 MediaRecorder(audio/webm;codecs=opus), Web Audio
    // ConstantSourceNode with offset zero, no physical input or output.
    let bytes = include_bytes!("chromium-silence.webm");
    let mut count = 0;
    super::decode(bytes, &mut |pcm, _| {
        assert!(pcm.as_flattened().iter().all(|v| v.abs() < 0.01));
        count += pcm.len();
        Ok(())
    })
    .unwrap();
    assert_eq!(count, 7 * 2880);
    for end in 0..bytes.len() {
        assert!(super::decode(&bytes[..end], &mut |_, _| Ok(())).is_err());
    }
    let mut altered = *bytes;
    let id = bytes.windows(6).position(|w| w == b"A_OPUS").unwrap();
    altered[id] = b'V';
    assert!(decode(&altered, &mut |_, _| Ok(())).is_err());
}
