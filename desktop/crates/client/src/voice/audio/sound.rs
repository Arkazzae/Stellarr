//! Sound files from messages and the soundboard, read as left and right
//! whatever they hold. More than two channels are mixed down as Chrome's
//! `<audio>` does (Chromium's `ChannelMixingMatrix`), and one plays on both
//! sides at its own level.
//!
//! Opus goes through libopus and WAV, MP3, AAC, Vorbis and ALAC through
//! Symphonia, in this process. What neither reads whole, such as HE-AAC or
//! AAC with more than two channels, goes to the FFmpeg that reads videos.
use super::{
    super::{ResultWire, clip, media::resample::Resampler},
    memo,
};
use std::io::Cursor;
use symphonia::core::{
    audio::{Channels, Position},
    codecs::audio::well_known::CODEC_ID_AAC,
    common::Limit,
    formats::{TrackType, probe::Hint},
    io::MediaSourceStream,
    meta::MetadataOptions,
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

/// Any sound this client reads, from `from` seconds on, at 48 kHz. `feed`
/// may stop it with an error of its own.
pub(in crate::voice) fn read(
    bytes: &[u8],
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
pub(in crate::voice) fn decode(bytes: &[u8], from: f64, each: Each) -> ResultWire<()> {
    let from = from.max(0.);
    let mut read = 0;
    let each: Each = &mut |pairs, hz| {
        read += pairs.len();
        if read > LONGEST * hz as usize {
            return Err(BAD);
        }
        each(pairs, hz)
    };
    let whole: Reader = |bytes, each| symphonia(bytes, false, each);
    // Without an FFmpeg a part of HE-AAC is better than none.
    let part: Reader = |bytes, each| symphonia(bytes, true, each);
    for reader in [memo::decode, whole, clip::read_sound, part] {
        let mut skip = None;
        let result = reader(bytes, &mut |pairs, hz| {
            let skip = skip.get_or_insert((from * f64::from(hz)).round() as usize);
            let gone = pairs.len().min(*skip);
            *skip -= gone;
            each(&pairs[gone..], hz)
        });
        if skip.is_some() || result.is_ok() {
            return result;
        }
    }
    Err(BAD)
}

/// Reads a file from the beginning, or gives an error before the first
/// block when it cannot read any of it.
type Reader = fn(&[u8], Each) -> ResultWire<()>;

/// Whether an AAC file's setup says, after that of the plain AAC inside,
/// that it is HE-AAC, as Apple's encoder writes it. Symphonia refuses a file
/// that says so first, but misses this and would play the plain part alone:
/// without the highest frequencies, and version 2 in mono.
fn hides_he_aac(setup: &[u8]) -> bool {
    matches!(setup, [_, _, 0x56, 0xe5, more, ..] if more & 0x80 != 0)
}

/// Everything Symphonia reads; HE-AAC, of which it reads a part, only with
/// `partly`.
fn symphonia(bytes: &[u8], partly: bool, each: Each) -> ResultWire<()> {
    let stream = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let opts = MetadataOptions::default()
        .limit_tag_bytes(Limit::Maximum(8192))
        .limit_visual_bytes(Limit::Maximum(0));
    let mut format = symphonia::default::get_probe()
        .probe(&Hint::new(), stream, Default::default(), opts)
        .map_err(|_| BAD)?;
    let track = format.default_track(TrackType::Audio).ok_or(BAD)?;
    let id = track.id;
    let params = track.codec_params.as_ref().and_then(|p| p.audio());
    let params = params.ok_or(BAD)?;
    let setup = params.extra_data.as_deref().unwrap_or_default();
    if !partly && params.codec == CODEC_ID_AAC && hides_he_aac(setup) {
        return Err(BAD);
    }
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &Default::default())
        .map_err(|_| BAD)?;
    let (mut samples, mut pairs) = (Vec::<f32>::new(), Vec::new());
    let mut rate = None;
    while let Some(packet) = format.next_packet().map_err(|_| BAD)? {
        if packet.track_id != id {
            continue;
        }
        let buf = decoder.decode(&packet).map_err(|_| BAD)?;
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
        if samples.iter().any(|x| !x.is_finite()) {
            return Err(BAD);
        }
        pairs.clear();
        mixdown(&shares, &samples, &mut pairs);
        each(&pairs, hz)?;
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
