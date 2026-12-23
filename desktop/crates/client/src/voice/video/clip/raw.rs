//! Pictures as FFmpeg hands them over: I420 as it is, in a Matroska stream
//! that says once how large they are and which colours they are in, and of
//! each picture when it is to be seen. Only FFmpeg's own words come this way,
//! yet nothing is taken for granted: a stranger's file decided them.
use crate::{
    media::layout::webm::{CLUSTER, SEGMENT, TRACKS, child, elements, head, unsigned},
    voice::video::picture::{Colours, Matrix, Picture, SIDE},
};
use std::{
    io::{self, Read},
    sync::Arc,
};

const INFO: u32 = 0x1549_a966;
const SCALE: u32 = 0x2a_d7b1;
const TRACK: u32 = 0xae;
const DURATION: u32 = 0x23_e383;
const VIDEO: u32 = 0xe0;
const WIDTH: u32 = 0xb0;
const HEIGHT: u32 = 0xba;
const COLOUR: u32 = 0x55b0;
const MATRIX: u32 = 0x55b1;
const RANGE: u32 = 0x55b9;
const TRANSFER: u32 = 0x55ba;
const TIME: u32 = 0xe7;
const GROUP: u32 = 0xa0;
const BLOCK: u32 = 0xa1;
const SIMPLE: u32 = 0xa3;
const LASTS: u32 = 0x9b;

/// The most each of the elements around the pictures takes.
const MOST: u64 = 64 * 1024;

/// What the stream says of its colours, by the numbers of H.273.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Tags {
    matrix: Option<u64>,
    transfer: Option<u64>,
    /// 1 for the studio range, 2 for all of it.
    range: Option<u64>,
}
/// How a film is kept in its file, which decides what its colours are taken
/// for where it does not name them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Kept {
    /// FFmpeg's name of it, as `h264`.
    pub codec: String,
    pub lines: u32,
}
impl Tags {
    /// The colours Chrome takes them for.
    pub fn colours(self, kept: &Kept) -> Colours {
        let codec = kept.codec.as_str();
        let matrix = match (codec, self.transfer) {
            // FFmpeg names one for every VP8, whatever the file says. The
            // rest comes from the file.
            ("vp8", Some(1)) => Some(1),
            ("vp8", Some(4..=6)) => Some(6),
            ("vp8", _) => None,
            _ => self.matrix,
        };
        let full = self.range == Some(2);
        let (matrix, full) = match matrix {
            Some(1 | 7) => (Matrix::Bt709, full),
            Some(4..=6) => (Matrix::Bt601, full),
            Some(9 | 10) => (Matrix::Bt2020, full),
            _ if matches!(codec, "vp9" | "av1") => (Matrix::Bt601, false),
            // As a JPEG is.
            _ if full => (Matrix::Bt601, true),
            _ if kept.lines >= 720 => (Matrix::Bt709, false),
            _ => (Matrix::Bt601, false),
        };
        Colours { matrix, full }
    }
}

/// What comes next.
pub(super) enum Next {
    /// A picture and its second.
    Picture(f64, Arc<[u8]>),
    /// From this second on the film has another size.
    Other(f64),
    End,
}

/// The pictures of one stream, in order.
pub(super) struct Raw<R> {
    from: R,
    pub size: (u32, u32),
    /// Its last line is left out, which tells an upright picture from one of
    /// as many bytes that lies on its side.
    short: bool,
    pub tags: Tags,
    /// Seconds in one step of the stream's clock.
    step: f64,
    /// The time the blocks of a cluster count from.
    base: u64,
    /// How long a picture lasts that does not say so itself.
    each: f64,
    at: f64,
    /// When the last picture read is over.
    pub end: f64,
}

fn bad() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

impl<R: Read> Raw<R> {
    /// Reads up to the first picture; none when there is no picture at all.
    pub fn open(mut from: R) -> io::Result<Option<Self>> {
        let (mut step, mut track) = (1e-3, None);
        loop {
            let Some((id, size)) = head(&mut from)? else {
                return Ok(None);
            };
            match id {
                SEGMENT => {}
                CLUSTER => break,
                INFO => {
                    let info = whole(&mut from, size)?;
                    if let Some(scale) = child(&info, SCALE).and_then(unsigned) {
                        step = scale as f64 / 1e9;
                    }
                }
                TRACKS => track = Some(described(&whole(&mut from, size)?).ok_or_else(bad)?),
                _ => pass(&mut from, size)?,
            }
        }
        let ((width, height), tags, each) = track.ok_or_else(bad)?;
        let short = height > width;
        Ok(Some(Self {
            from,
            size: (width, height + u32::from(short)),
            short,
            tags,
            step,
            base: 0,
            each,
            at: 0.,
            end: 0.,
        }))
    }

    pub fn next(&mut self) -> io::Result<Next> {
        while let Some((id, size)) = head(&mut self.from)? {
            match id {
                CLUSTER | GROUP => {}
                TIME => self.base = unsigned(&whole(&mut self.from, size)?).ok_or_else(bad)?,
                // Of the picture before it.
                LASTS => {
                    let lasts = unsigned(&whole(&mut self.from, size)?).ok_or_else(bad)?;
                    self.end = self.at + lasts as f64 * self.step;
                }
                SIMPLE | BLOCK => return self.block(size.ok_or_else(bad)?),
                _ => pass(&mut self.from, size)?,
            }
        }
        Ok(Next::End)
    }
    /// A block: its track, its time after the cluster's, and the picture.
    fn block(&mut self, size: u64) -> io::Result<Next> {
        let mut front = [0; 4];
        self.from.read_exact(&mut front)?;
        // The one track there is, in the one byte that takes.
        if front[0] != 0x81 {
            return Err(bad());
        }
        let after = i16::from_be_bytes([front[1], front[2]]);
        self.at = (self.base as f64 + f64::from(after)) * self.step;
        let (width, height) = self.size;
        let lines = height - u32::from(self.short);
        if size != Picture::size(width, lines) as u64 + 4 {
            return Ok(Next::Other(self.at));
        }
        self.end = self.at + self.each;
        let bytes = Picture::size(width, height);
        // Zeroed by the allocator in one go, as a call's pictures are.
        // SAFETY: zero bytes are valid `u8`s.
        let mut data = unsafe { Arc::<[u8]>::new_zeroed_slice(bytes).assume_init() };
        let mut left = Arc::get_mut(&mut data).ok_or_else(bad)?;
        let chroma = [width, lines, height].map(|side| side.div_ceil(2));
        for plane in [[width, lines, height], chroma, chroma] {
            let [line, there, all] = plane.map(|side| side as usize);
            let (plane, rest) = left.split_at_mut(line * all);
            self.from.read_exact(&mut plane[..line * there])?;
            // The line above stands in for the one left out.
            if there < all {
                plane.copy_within(line * (there - 1)..line * there, line * there);
            }
            left = rest;
        }
        Ok(Next::Picture(self.at, data))
    }
}

/// An element's body, which is a small one.
fn whole(from: &mut impl Read, size: Option<u64>) -> io::Result<Vec<u8>> {
    let size = size.filter(|size| *size <= MOST).ok_or_else(bad)?;
    let mut body = vec![0; size as usize];
    from.read_exact(&mut body)?;
    Ok(body)
}
/// Leaves an element out.
fn pass(from: &mut impl Read, size: Option<u64>) -> io::Result<()> {
    let size = size.filter(|size| *size <= MOST).ok_or_else(bad)?;
    let passed = io::copy(&mut from.take(size), &mut io::sink())?;
    if passed == size { Ok(()) } else { Err(bad()) }
}

/// What the only track says of its pictures: their size, their colours and
/// how long each lasts, if it says so.
fn described(tracks: &[u8]) -> Option<((u32, u32), Tags, f64)> {
    let track = child(tracks, TRACK)?;
    let video = child(track, VIDEO)?;
    let side = |id| {
        let side = u32::try_from(unsigned(child(video, id)?)?).ok()?;
        (1..=SIDE).contains(&side).then_some(side)
    };
    let size = (side(WIDTH)?, side(HEIGHT)?);
    let mut tags = Tags::default();
    for (id, value) in elements(child(video, COLOUR).unwrap_or_default()) {
        match id {
            MATRIX => tags.matrix = unsigned(value),
            RANGE => tags.range = unsigned(value),
            TRANSFER => tags.transfer = unsigned(value),
            _ => {}
        }
    }
    let each = child(track, DURATION).and_then(unsigned).unwrap_or(0);
    Some((size, tags, each as f64 / 1e9))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::made::{broken, element};

    /// One of 2 × 2 has six bytes.
    fn stream(size: (u8, u8), colour: &[(u32, u8)], clusters: &[Vec<u8>]) -> Vec<u8> {
        let colour: Vec<u8> = colour
            .iter()
            .flat_map(|(id, n)| element(*id, &[&[*n]]))
            .collect();
        let video = [
            element(WIDTH, &[&[size.0]]),
            element(HEIGHT, &[&[size.1]]),
            element(COLOUR, &[&colour]),
        ];
        // Twenty-five a second.
        let lasts = element(DURATION, &[&40_000_000_u32.to_be_bytes()]);
        let track = [
            element(0xd7, &[&[1]]),
            lasts,
            element(VIDEO, &[&video.concat()]),
        ];
        let info = element(INFO, &[&element(SCALE, &[&1_000_000_u32.to_be_bytes()])]);
        let tracks = element(TRACKS, &[&element(TRACK, &[&track.concat()])]);
        let clusters: Vec<u8> = clusters
            .iter()
            .flat_map(|inside| element(CLUSTER, &[inside]))
            .collect();
        [
            element(0x1a45_dfa3, &[&[0x42, 0x86, 0x81, 1]]),
            element(SEGMENT, &[&info, &tracks, &clusters]),
        ]
        .concat()
    }
    fn block(id: u32, after: i16, picture: &[u8]) -> Vec<u8> {
        element(id, &[&[0x81], &after.to_be_bytes(), &[0x80], picture])
    }
    fn time(ms: u16) -> Vec<u8> {
        element(TIME, &[&ms.to_be_bytes()])
    }

    #[test]
    fn pictures_come_with_their_seconds_and_the_last_with_its_end() {
        let grouped = [
            block(BLOCK, -20, &[7; 6]),
            element(LASTS, &[&2000_u16.to_be_bytes()]),
        ];
        let clusters = [
            [time(0), block(SIMPLE, 0, &[1, 2, 3, 4, 5, 6])].concat(),
            [
                time(1000),
                block(SIMPLE, 33, &[9; 6]),
                element(GROUP, &[&grouped.concat()]),
            ]
            .concat(),
        ];
        let bytes = stream((2, 2), &[(MATRIX, 1), (RANGE, 2)], &clusters);
        let mut raw = Raw::open(&bytes[..]).unwrap().unwrap();
        assert_eq!(raw.size, (2, 2));
        let mut seen = vec![];
        while let Next::Picture(at, data) = raw.next().unwrap() {
            seen.push(((at * 1000.).round(), data[0], (raw.end * 1000.).round()));
        }
        assert_eq!(seen, [(0., 1, 40.), (1033., 9, 1073.), (980., 7, 1020.)]);
        assert_eq!((raw.end * 1000.).round(), 2980.);
        let colours = raw.tags.colours(&Kept::default());
        assert_eq!((colours.matrix, colours.full), (Matrix::Bt709, true));
    }

    /// Both have as many bytes, so the upright one comes without a line.
    #[test]
    fn an_upright_picture_is_told_from_one_on_its_side() {
        let upright = [time(0), block(SIMPLE, 0, &[1, 1, 2, 2, 3, 3, 4, 5, 6, 7])].concat();
        let turned = [time(40), block(SIMPLE, 0, &[8; 12])].concat();
        let bytes = stream((2, 3), &[], &[upright, turned]);
        let mut raw = Raw::open(&bytes[..]).unwrap().unwrap();
        assert_eq!(raw.size, (2, 4));
        let Next::Picture(_, data) = raw.next().unwrap() else {
            panic!("no picture")
        };
        assert_eq!(*data, [1, 1, 2, 2, 3, 3, 3, 3, 4, 5, 6, 7]);
        assert!(matches!(raw.next().unwrap(), Next::Other(at) if (at - 0.04).abs() < 1e-9));
        // Of an odd height the colours went without their last line too.
        let odd = block(SIMPLE, 0, &[1, 1, 2, 2, 3, 3, 4, 4, 5, 6, 7, 8]);
        let bytes = stream((2, 4), &[], &[[time(0), odd].concat()]);
        let mut raw = Raw::open(&bytes[..]).unwrap().unwrap();
        assert_eq!(raw.size, (2, 5));
        let Next::Picture(_, data) = raw.next().unwrap() else {
            panic!("no picture")
        };
        let (luma, chroma) = data.split_at(10);
        assert_eq!(luma, [1, 1, 2, 2, 3, 3, 4, 4, 4, 4]);
        assert_eq!(chroma, [5, 6, 6, 7, 8, 8]);
    }

    #[test]
    fn a_stream_without_pictures_or_with_broken_ones_ends() {
        assert!(Raw::open(&b""[..]).unwrap().is_none());
        assert!(Raw::open(&stream((2, 2), &[], &[])[..]).unwrap().is_none());
        assert!(Raw::open(&stream((0, 2), &[], &[time(0)])[..]).is_err());
        let picture = |n: u8| [time(u16::from(n) * 40), block(SIMPLE, 0, &[n; 6])].concat();
        let whole = stream((2, 2), &[(MATRIX, 9)], &[0, 1, 2, 3].map(picture));
        for seed in 0..2000 {
            let bytes = broken(&whole, seed);
            let Ok(Some(mut raw)) = Raw::open(&bytes[..]) else {
                continue;
            };
            // Whatever it is, there is no more of it than there are bytes.
            let mut count = 0;
            while let Ok(Next::Picture(..)) = raw.next() {
                count += 1;
                assert!(count <= bytes.len(), "seed {seed}");
            }
        }
    }

    /// As Chrome 158 showed them on Linux.
    #[test]
    fn colours_a_film_does_not_name_are_taken_as_chrome_takes_them() {
        let (sd, hd, wide) = (Matrix::Bt601, Matrix::Bt709, Matrix::Bt2020);
        for (codec, lines, matrix, transfer, range, taken, full) in [
            ("h264", 480, None, None, None, sd, false),
            ("h264", 720, None, None, None, hd, false),
            ("h264", 720, None, None, Some(1), hd, false),
            ("h264", 1080, None, None, Some(2), sd, true),
            ("h264", 1080, Some(6), Some(6), Some(1), sd, false),
            ("h264", 1080, Some(5), Some(5), Some(2), sd, true),
            ("h264", 480, Some(1), Some(1), Some(2), hd, true),
            ("h264", 1080, Some(9), Some(14), Some(1), wide, false),
            // FFmpeg calls every VP8 BT.601 in studio range.
            ("vp8", 480, Some(5), None, Some(1), sd, false),
            ("vp8", 720, Some(5), None, Some(1), hd, false),
            ("vp8", 1080, Some(5), Some(6), Some(1), sd, false),
            ("vp8", 480, Some(5), Some(1), Some(1), hd, false),
            ("vp9", 1080, None, None, Some(1), sd, false),
            ("vp9", 1080, None, None, Some(2), sd, false),
            ("vp9", 1080, Some(1), Some(1), Some(1), hd, false),
            ("av1", 1080, None, None, Some(1), sd, false),
            ("av1", 1080, Some(1), Some(1), Some(2), hd, true),
        ] {
            let tags = Tags {
                matrix,
                transfer,
                range,
            };
            let codec = codec.to_owned();
            let kept = Kept { codec, lines };
            let colours = tags.colours(&kept);
            assert_eq!(
                (colours.matrix, colours.full),
                (taken, full),
                "{kept:?} {tags:?}"
            );
        }
    }
}
