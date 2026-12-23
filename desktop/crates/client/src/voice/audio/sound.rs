//! Sound files from messages and the soundboard, read as left and right
//! whatever they hold. More than two channels are mixed down as Chrome's
//! `<audio>` does (Chromium's `ChannelMixingMatrix`), and one plays on both
//! sides at its own level.
//!
//! Opus goes through libopus and WAV, MP3, AAC, Vorbis and ALAC through
//! Symphonia, in this process. What neither reads whole, such as HE-AAC or
//! AAC with more than two channels, goes to the FFmpeg that reads videos.
//!
//! A file still on its way is read as it comes. From a later second it is
//! read through what is here if that goes so far, and else from near there.
use super::{
    super::{ResultWire, clip, input::Input, media::resample::Resampler},
    memo,
};
use crate::media::{
    Reading,
    incoming::Reader,
    layout::{self, Laid, Piece},
};
use std::{
    io::{self, Cursor, Read, Seek, SeekFrom},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use symphonia::core::{
    audio::{Channels, Position},
    codecs::audio::well_known::CODEC_ID_AAC,
    common::Limit,
    formats::{SeekMode, SeekTo, TrackType, probe::Hint},
    io::{MediaSource, MediaSourceStream, ReadOnlySource},
    meta::MetadataOptions,
    units::Time,
};

/// One sample of the left and one of the right.
pub(in crate::voice) type Pair = [f32; 2];
/// Takes the sound a block at a time, and may stop it with an error.
pub(in crate::voice) type Each<'a> = &'a mut dyn FnMut(&[Pair], u32) -> ResultWire<()>;

/// Samples a second everything plays at.
const HZ: u32 = 48_000;
const BAD: &str = "Nieobsługiwany lub uszkodzony dźwięk.";
/// Samples past this are no sound: a float file may go over 1, which the
/// player's level can bring back, but not by any amount.
const LOUDEST: f32 = 16.;
/// Seconds of a file that are read, a day. A real one holds less; one made
/// to hold more would keep its reader busy for good.
const LONGEST: usize = 24 * 3600;
/// How long a decoder needs before the wanted second to sound right.
const RUN_UP: f64 = 0.1;

/// A sound file: in memory whole, or still on its way.
#[derive(Clone, Copy)]
pub(crate) enum Bytes<'a> {
    Here(&'a [u8]),
    Coming(&'a Reading),
}
impl<'a> From<&'a [u8]> for Bytes<'a> {
    fn from(bytes: &'a [u8]) -> Self {
        Self::Here(bytes)
    }
}
impl Bytes<'_> {
    fn whole(&self) -> bool {
        match self {
            Self::Here(_) => true,
            Self::Coming(file) => file.whole(),
        }
    }
    pub(super) fn size(&self) -> u64 {
        match self {
            Self::Here(bytes) => bytes.len() as u64,
            Self::Coming(file) => file.size(),
        }
    }
    /// Why no reader gets any further: the file does not come, or its player
    /// went.
    fn ended(&self) -> Option<&'static str> {
        match self {
            Self::Here(_) => None,
            Self::Coming(file) => file.broke().or(file.stopped().then_some(BAD)),
        }
    }
}

/// How to come to the wanted second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Way {
    /// Through all that lies before it.
    Through,
    /// The same, if all of that is here already.
    Held,
    /// From near it, where the file can say what that is.
    Jump,
}

/// A file's bytes as one reader sees them.
pub(super) enum Source<'a> {
    Here(Cursor<&'a [u8]>),
    Coming(Reader),
}
impl Read for Source<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Here(bytes) => bytes.read(out),
            Self::Coming(file) => file.read(out),
        }
    }
}
impl Seek for Source<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        match self {
            Self::Here(bytes) => bytes.seek(to),
            Self::Coming(file) => file.seek(to),
        }
    }
}
impl MediaSource for Source<'_> {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        match self {
            Self::Here(bytes) => Some(bytes.get_ref().len() as u64),
            Self::Coming(file) => Some(file.size()),
        }
    }
}

/// One attempt at a file, and where its sound goes from the wanted second
/// on.
pub(super) struct Job<'a> {
    pub bytes: Bytes<'a>,
    way: Way,
    from: f64,
    /// The second the sound that comes first begins at.
    pub begins: f64,
    /// How much of what comes lies before the wanted second.
    skip: Option<usize>,
    /// Some sound went on, or was not wanted any more.
    heard: bool,
    /// Whether to wait for what is not here yet.
    patient: Arc<AtomicBool>,
    each: Each<'a>,
}
impl<'a> Job<'a> {
    fn new(bytes: Bytes<'a>, way: Way, from: f64, each: Each<'a>) -> Self {
        Self {
            bytes,
            way,
            from,
            begins: 0.,
            skip: None,
            heard: false,
            patient: Arc::new(AtomicBool::new(way != Way::Held)),
            each,
        }
    }
    pub fn source(&self) -> Source<'a> {
        match self.bytes {
            Bytes::Here(bytes) => Source::Here(Cursor::new(bytes)),
            Bytes::Coming(file) => Source::Coming(file.reader(self.patient.clone())),
        }
    }
    /// An Ogg or a WebM for a reader that only reads on.
    pub fn laid(&mut self, mut source: Source<'a>) -> ResultWire<Laid<Source<'a>>> {
        let size = self.bytes.size();
        if self.way != Way::Jump {
            return Ok(Laid::new(source, vec![Piece::Part(0..size)]));
        }
        let from = (self.from - RUN_UP).max(0.);
        let ogg = layout::begins(&mut source).is_ok_and(|head| head == *b"OggS");
        let jump = if ogg {
            layout::ogg::jump(&mut source, size, from)
        } else {
            layout::webm::jump(&mut source, size, from)
        };
        let jump = jump.ok().flatten().ok_or(BAD)?;
        self.begins = jump.at;
        Ok(Laid::new(source, jump.pieces))
    }
    /// Takes the next block of sound.
    pub fn give(&mut self, pairs: &[Pair], hz: u32) -> ResultWire<()> {
        let before = (self.from - self.begins).max(0.) * f64::from(hz);
        let skip = self.skip.get_or_insert(before.round() as usize);
        let gone = pairs.len().min(*skip);
        *skip -= gone;
        if *skip == 0 {
            // It came to where it plays, and from here on it waits.
            self.patient.store(true, Ordering::Release);
        }
        let taken = (self.each)(&pairs[gone..], hz);
        self.heard |= gone < pairs.len() || taken.is_err();
        taken
    }
}

/// Any sound this client reads, from `from` seconds on, at 48 kHz. `feed`
/// may stop it with an error of its own.
pub(in crate::voice) fn read(
    bytes: Bytes,
    from: f64,
    mut feed: impl FnMut(&[Pair]) -> ResultWire<()>,
) -> ResultWire<()> {
    let mut rate: Option<Rate> = None;
    let mut out = Vec::new();
    decode(bytes, from, &mut |pairs, hz| {
        let rate = rate.get_or_insert_with(|| Rate::new(hz));
        out.clear();
        rate.process(pairs, &mut out);
        // An empty block while seeking still lets a stop end the decoding.
        feed(&out)
    })?;
    out.clear();
    if let Some(mut rate) = rate {
        rate.finish(&mut out);
    }
    if out.is_empty() { Ok(()) } else { feed(&out) }
}

/// The same at the file's own rate, which `each` is told with every block
/// and which stays the same through the file.
pub(in crate::voice) fn decode(bytes: Bytes, from: f64, each: Each) -> ResultWire<()> {
    let from = from.max(0.);
    let mut read = 0;
    let each: Each = &mut |pairs, hz| {
        read += pairs.len();
        if read > LONGEST * hz as usize {
            return Err(BAD);
        }
        each(pairs, hz)
    };
    let whole: Reads = |job| symphonia(job, false);
    // Without an FFmpeg a part of HE-AAC is better than none.
    let part: Reads = |job| match job.way {
        Way::Through => symphonia(job, true),
        _ => Err(BAD),
    };
    let ways: &[Way] = if from > 0. && !bytes.whole() {
        &[Way::Held, Way::Jump, Way::Through]
    } else {
        &[Way::Through]
    };
    for way in ways {
        for reads in [memo::decode, whole, outside, part] {
            let mut job = Job::new(bytes, *way, from, &mut *each);
            let result = reads(&mut job);
            let begun = job.heard || job.skip.is_some() && *way == Way::Through;
            if let Some(why) = bytes.ended() {
                return Err(why);
            }
            if begun || result.is_ok() {
                return result;
            }
        }
    }
    Err(BAD)
}

/// Reads a file the job's way, or gives an error before the first block when
/// it cannot read any of it so.
type Reads = fn(&mut Job) -> ResultWire<()>;

/// What only FFmpeg reads. It starts at the beginning and goes through.
fn outside(job: &mut Job) -> ResultWire<()> {
    let file = match job.bytes {
        _ if job.way != Way::Through => return Err(BAD),
        Bytes::Here(bytes) => Input::Memory(bytes.into()),
        Bytes::Coming(file) => Input::Coming(file.clone()),
    };
    clip::read_sound(&file, &mut |pairs, hz| job.give(pairs, hz))
}

/// Whether an AAC file is HE-AAC, or may be. Symphonia refuses a file whose
/// setup says so first, but not one that says it after that of the plain
/// AAC inside, as Apple's encoder does, or nowhere, as a raw one. It would
/// play the plain part alone: without the highest frequencies, and version 2
/// in mono. The plain part has half the rate, which is never over 24 kHz.
fn may_be_he_aac(setup: &[u8], hz: Option<u32>) -> bool {
    match setup {
        [_, _, 0x56, 0xe5, more, ..] => more & 0x80 != 0,
        // The rate's place in the list of rates, which begins with 96 kHz.
        [a, b, ..] => (6..=12).contains(&((a & 7) << 1 | b >> 7)),
        _ => hz.is_some_and(|hz| hz <= 24_000),
    }
}

/// Everything Symphonia reads; HE-AAC, of which it reads a part, only with
/// `partly`.
fn symphonia(job: &mut Job, partly: bool) -> ResultWire<()> {
    let mut source = job.source();
    let head = layout::begins(&mut source).map_err(|_| BAD)?;
    // These two it would first follow to their ends and back.
    let reads_on = head == *b"OggS" || head == layout::webm::EBML.to_be_bytes();
    let jumps = job.way == Way::Jump;
    let stream: Box<dyn MediaSource + '_> = if reads_on && !job.bytes.whole() {
        Box::new(ReadOnlySource::new(job.laid(source)?))
    } else {
        Box::new(source)
    };
    let stream = MediaSourceStream::new(stream, Default::default());
    let opts = MetadataOptions::default()
        .limit_tag_bytes(Limit::Maximum(8192))
        .limit_visual_bytes(Limit::Maximum(0));
    let mut format = symphonia::default::get_probe()
        .probe(&Hint::new(), stream, Default::default(), opts)
        .map_err(|_| BAD)?;
    let track = format.default_track(TrackType::Audio).ok_or(BAD)?;
    let (id, ticks) = (track.id, track.time_base);
    if jumps && !reads_on {
        let time = Time::try_from_secs_f64((job.from - RUN_UP).max(0.)).ok_or(BAD)?;
        let track_id = Some(id);
        format
            .seek(SeekMode::Coarse, SeekTo::Time { time, track_id })
            .map_err(|_| BAD)?;
    }
    let track = format.default_track(TrackType::Audio).ok_or(BAD)?;
    let params = track.codec_params.as_ref().and_then(|p| p.audio());
    let params = params.ok_or(BAD)?;
    let setup = params.extra_data.as_deref().unwrap_or_default();
    if !partly && params.codec == CODEC_ID_AAC && may_be_he_aac(setup, params.sample_rate) {
        return Err(BAD);
    }
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &Default::default())
        .map_err(|_| BAD)?;
    let (mut samples, mut pairs) = (Vec::<f32>::new(), Vec::new());
    let mut rate = None;
    // After a jump the first packets may need ones that were left out.
    let mut lost = if jumps { 16 } else { 0 };
    let mut placed = !jumps;
    while let Some(packet) = format.next_packet().map_err(|_| BAD)? {
        if packet.track_id != id {
            continue;
        }
        let buf = match decoder.decode(&packet) {
            Ok(buf) => buf,
            Err(_) if lost > 0 => {
                lost -= 1;
                continue;
            }
            Err(_) => return Err(BAD),
        };
        let hz = buf.spec().rate();
        if !(8_000..=192_000).contains(&hz)
            || *rate.get_or_insert(hz) != hz
            || buf.samples_interleaved() > 384_000
        {
            return Err(BAD);
        }
        let shares = shares(buf.spec().channels()).ok_or(BAD)?;
        samples.resize(buf.samples_interleaved(), 0.);
        buf.copy_to_slice_interleaved(&mut samples);
        if samples.is_empty() {
            continue;
        }
        if !placed {
            let at = ticks.and_then(|ticks| ticks.calc_time(packet.pts));
            job.begins = at.ok_or(BAD)?.as_secs_f64();
            (placed, lost) = (true, 0);
        }
        if samples.iter().any(|x| !x.is_finite()) {
            return Err(BAD);
        }
        pairs.clear();
        mixdown(&shares, &samples, &mut pairs);
        job.give(&pairs, hz)?;
    }
    Ok(())
}

/// What a channel beside the front pair adds to the sides it is on.
const HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// How much each kind of channel gives the left and the right.
const ALONE: Pair = [1., 1.];
const LEFT: Pair = [1., 0.];
const RIGHT: Pair = [0., 1.];
const BOTH: Pair = [HALF, HALF];
const BY_LEFT: Pair = [HALF, 0.];
const BY_RIGHT: Pair = [0., HALF];

/// The channels of Vorbis and Opus files, in their order, by their count.
pub(super) const VORBIS: [&[Pair]; 8] = [
    &[ALONE],
    &[LEFT, RIGHT],
    &[LEFT, BOTH, RIGHT],
    &[LEFT, RIGHT, BY_LEFT, BY_RIGHT],
    &[LEFT, BOTH, RIGHT, BY_LEFT, BY_RIGHT],
    &[LEFT, BOTH, RIGHT, BY_LEFT, BY_RIGHT, BOTH],
    &[LEFT, BOTH, RIGHT, BY_LEFT, BY_RIGHT, BOTH, BOTH],
    &[
        LEFT, BOTH, RIGHT, BY_LEFT, BY_RIGHT, BY_LEFT, BY_RIGHT, BOTH,
    ],
];
/// The channels of a file that only says how many it has, as Chrome guesses
/// them (`GuessChannelLayout`).
const COUNTED: [&[Pair]; 8] = [
    &[ALONE],
    &[LEFT, RIGHT],
    &[LEFT, RIGHT, BOTH],
    &[LEFT, RIGHT, BY_LEFT, BY_RIGHT],
    &[LEFT, RIGHT, BOTH, BY_LEFT, BY_RIGHT],
    &[LEFT, RIGHT, BOTH, BOTH, BY_LEFT, BY_RIGHT],
    &[LEFT, RIGHT, BOTH, BOTH, BOTH, BY_LEFT, BY_RIGHT],
    &[
        LEFT, RIGHT, BOTH, BOTH, BY_LEFT, BY_RIGHT, BY_LEFT, BY_RIGHT,
    ],
];

/// What each of a device's channels gives the left and the right. Past the
/// eight Chrome knows only the front pair is heard.
#[cfg(any(windows, test))]
pub(super) fn counted(channels: usize) -> Vec<Pair> {
    let known = channels.checked_sub(1).and_then(|i| COUNTED.get(i));
    known.map_or_else(
        || {
            let front = [LEFT, RIGHT].into_iter();
            front
                .chain(std::iter::repeat([0.; 2]))
                .take(channels)
                .collect()
        },
        |shares| shares.to_vec(),
    )
}

/// What each of a frame's channels gives the left and the right, in the
/// order Symphonia interleaves them, which is that of their positions.
fn shares(channels: &Channels) -> Option<Vec<Pair>> {
    let count = channels.count();
    let positions = match channels {
        // Without a layout of its own, a WAV file is given the first ones.
        Channels::Positioned(p) if Position::from_count(count as u32) != Some(*p) => p,
        Channels::Positioned(_) | Channels::Discrete(_) => {
            return Some(COUNTED.get(count.checked_sub(1)?)?.to_vec());
        }
        _ => return None,
    };
    if count == 1 {
        return Some(vec![ALONE]);
    }
    let left = Position::REAR_LEFT
        | Position::FRONT_LEFT_CENTER
        | Position::SIDE_LEFT
        | Position::TOP_FRONT_LEFT
        | Position::TOP_REAR_LEFT
        | Position::TOP_SIDE_LEFT
        | Position::BOTTOM_FRONT_LEFT
        | Position::FRONT_LEFT_WIDE;
    let right = Position::REAR_RIGHT
        | Position::FRONT_RIGHT_CENTER
        | Position::SIDE_RIGHT
        | Position::TOP_FRONT_RIGHT
        | Position::TOP_REAR_RIGHT
        | Position::TOP_SIDE_RIGHT
        | Position::BOTTOM_FRONT_RIGHT
        | Position::FRONT_RIGHT_WIDE;
    let share = |p| match p {
        Position::FRONT_LEFT => LEFT,
        Position::FRONT_RIGHT => RIGHT,
        p if left.contains(p) => BY_LEFT,
        p if right.contains(p) => BY_RIGHT,
        _ => BOTH,
    };
    Some(positions.iter().map(share).collect())
}

/// Mixes interleaved frames of as many channels as there are `shares` down
/// to left and right.
pub(super) fn mixdown(shares: &[Pair], interleaved: &[f32], out: &mut Vec<Pair>) {
    out.extend(interleaved.chunks_exact(shares.len()).map(|frame| {
        let mut pair = [0.; 2];
        for (x, share) in frame.iter().zip(shares) {
            let x = x.clamp(-LOUDEST, LOUDEST);
            pair[0] += x * share[0];
            pair[1] += x * share[1];
        }
        pair
    }));
}

/// Another rate made 48 kHz, both sides in step.
pub(super) struct Rate {
    hz: u32,
    /// None at 48 kHz already.
    sides: Option<[Resampler; 2]>,
    /// Frames taken and given so far.
    taken: u64,
    given: u64,
}
impl Rate {
    pub fn new(hz: u32) -> Self {
        let side = || Resampler::new(hz, HZ);
        Self {
            hz,
            sides: (hz != HZ).then(|| [side(), side()]),
            taken: 0,
            given: 0,
        }
    }
    /// The rate it takes.
    pub fn hz(&self) -> u32 {
        self.hz
    }
    pub fn process(&mut self, pairs: &[Pair], out: &mut Vec<Pair>) {
        self.taken += pairs.len() as u64;
        self.convert(pairs, out);
    }
    fn convert(&mut self, pairs: &[Pair], out: &mut Vec<Pair>) {
        let Some([left, right]) = &mut self.sides else {
            return out.extend(pairs);
        };
        let start = out.len();
        for pair in pairs {
            left.process(&pair[..1], |l| out.push([l, 0.]));
        }
        // Both sides take as many samples, so as many come out of each.
        let mut at = start;
        for pair in pairs {
            right.process(&pair[1..], |r| {
                if let Some(pair) = out.get_mut(at) {
                    pair[1] = r;
                }
                at += 1;
            });
        }
        self.given += (out.len() - start) as u64;
    }
    /// The filter's tail, so that the sound is as long as it was.
    fn finish(&mut self, out: &mut Vec<Pair>) {
        if self.sides.is_none() {
            return;
        }
        let due = (self.taken * u64::from(HZ)).div_ceil(u64::from(self.hz));
        while self.given < due {
            self.convert(&[[0.; 2]; 64], out);
        }
        let over = (self.given - due) as usize;
        out.truncate(out.len().saturating_sub(over));
    }
}

#[cfg(test)]
pub(in crate::voice) mod tests;
