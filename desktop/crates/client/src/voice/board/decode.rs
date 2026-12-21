//! Short room sounds only. Decode off the RTC loop, downmix to mono,
//! and retain only the requested window on the 48 kHz call timeline.
use super::*;
use std::io::Cursor;
use symphonia::core::{
    common::Limit,
    formats::{TrackType, probe::Hint},
    io::MediaSourceStream,
    meta::MetadataOptions,
};

const HZ: usize = 48_000;
pub(super) const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_FRAMES: usize = 60 * HZ;
const BAD: &str = "Nieobsługiwany lub uszkodzony dźwięk. Limit to 60 s i 8 MiB.";

#[derive(Clone)]
pub struct Pcm(pub(in crate::voice) Arc<[f32]>);
impl std::fmt::Debug for Pcm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Frames").field(&self.0.len()).finish()
    }
}
impl Pcm {
    pub fn seconds(&self) -> f64 {
        self.0.len() as f64 / HZ as f64
    }
    /// A clip from samples at 48 kHz, one channel.
    pub fn from_samples(samples: Vec<f32>) -> Self {
        Self(samples.into())
    }
    /// The stretch between two times in seconds, or none when it is empty.
    pub fn cut(&self, start: f64, end: f64) -> Option<Self> {
        let at = |t: f64| ((t.max(0.) * HZ as f64).round() as usize).min(self.0.len());
        let (a, b) = (at(start), at(end));
        (a < b).then(|| Self(Arc::from(&self.0[a..b])))
    }
    /// The loudest sample in each of `bars` equal stretches, against the
    /// loudest of them, and never under 0.04 so that silence is still
    /// drawn. Long clips are sampled, about 64 samples a bar.
    pub fn peaks(&self, bars: usize) -> Vec<f32> {
        let len = self.0.len();
        let peaks: Vec<f32> = (0..bars)
            .map(|bar| {
                let from = bar * len / bars.max(1);
                let to = ((bar + 1) * len / bars.max(1)).max(from + 1).min(len);
                let stride = ((to.saturating_sub(from)) / 64).max(1);
                (from..to)
                    .step_by(stride)
                    .map(|i| self.0[i].abs())
                    .fold(0., f32::max)
            })
            .collect();
        let loudest = peaks.iter().copied().fold(0.001, f32::max);
        peaks.iter().map(|p| (p / loudest).max(0.04)).collect()
    }
    pub(super) fn window(&self, sound: &Sound) -> ResultWire<Self> {
        let start = (sound.trim_start_seconds * HZ as f64).round() as usize;
        let end = (sound.trim_end_seconds * HZ as f64).round() as usize;
        if !sound.valid() || start >= end.min(self.0.len()) {
            return Err(BAD);
        }
        Ok(Self(Arc::from(&self.0[start..end.min(self.0.len())])))
    }
}

pub(super) fn decode(bytes: Vec<u8>) -> ResultWire<Pcm> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err(BAD);
    }
    let mut mono = Vec::new();
    stream(&bytes, |block| {
        if mono.len() + block.len() > MAX_FRAMES {
            return Err(BAD);
        }
        mono.extend_from_slice(block);
        Ok(())
    })
    .map_err(|_| BAD)?;
    if mono.is_empty() || mono.iter().any(|v| !v.is_finite()) {
        return Err(BAD);
    }
    Ok(Pcm(mono.into()))
}

/// Any sound this client reads, as mono at 48 kHz, a packet at a time:
/// Opus in Ogg or WebM through the voice messages' decoder, the rest
/// through Symphonia. `feed` may stop it with an error of its own.
pub(in crate::voice) fn stream(
    bytes: &[u8],
    mut feed: impl FnMut(&[f32]) -> ResultWire<()>,
) -> ResultWire<()> {
    if bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3])
        || (bytes.starts_with(b"OggS") && bytes.get(28..36) == Some(b"OpusHead"))
    {
        return memo::decode(bytes, feed);
    }
    let stream = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let opts = MetadataOptions::default()
        .limit_tag_bytes(Limit::Maximum(8192))
        .limit_visual_bytes(Limit::Maximum(0));
    let mut format = symphonia::default::get_probe()
        .probe(&Hint::new(), stream, Default::default(), opts)
        .map_err(|_| BAD)?;
    let t = format.default_track(TrackType::Audio).ok_or(BAD)?;
    let id = t.id;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(
            t.codec_params.as_ref().and_then(|p| p.audio()).ok_or(BAD)?,
            &Default::default(),
        )
        .map_err(|_| BAD)?;
    let mut samples = Vec::<f32>::new();
    let mut mono = Vec::<f32>::new();
    let mut rate = None;
    let mut phase = 0usize;
    let mut previous = None;
    while let Some(packet) = format.next_packet().map_err(|_| BAD)? {
        if packet.track_id != id {
            continue;
        }
        let buf = decoder.decode(&packet).map_err(|_| BAD)?;
        let hz = buf.spec().rate() as usize;
        let channels = buf.spec().channels().count();
        if !(8000..=192000).contains(&hz)
            || *rate.get_or_insert(hz) != hz
            || !(1..=2).contains(&channels)
            || buf.samples_interleaved() > 384000
        {
            return Err(BAD);
        }
        samples.resize(buf.samples_interleaved(), 0.);
        buf.copy_to_slice_interleaved(&mut samples);
        mono.clear();
        for frame in samples.chunks_exact(channels) {
            let next = (frame.iter().sum::<f32>() / channels as f32).clamp(-1., 1.);
            let prev = previous.replace(next).unwrap_or(next);
            while phase < HZ {
                mono.push(if hz == HZ {
                    next
                } else {
                    prev + (next - prev) * (phase as f32 / HZ as f32)
                });
                phase += hz;
            }
            phase -= HZ;
        }
        if mono.iter().any(|v| !v.is_finite()) {
            return Err(BAD);
        }
        if !mono.is_empty() {
            feed(&mono)?;
        }
    }
    Ok(())
}

#[test]
fn clips_cut_and_draw_their_peaks() {
    let pcm = Pcm((0..HZ).map(|i| if i < HZ / 2 { 0.5 } else { 0. }).collect());
    let peaks = pcm.peaks(96);
    assert_eq!(peaks.len(), 96);
    assert_eq!(peaks[0], 1.);
    assert_eq!(peaks[95], 0.04, "silence is still drawn");
    assert_eq!(pcm.cut(0.25, 0.75).unwrap().seconds(), 0.5);
    assert_eq!(pcm.cut(0.9, 3.).unwrap().seconds(), 0.1, "kept to the clip");
    assert!(pcm.cut(0.5, 0.5).is_none() && pcm.cut(2., 3.).is_none());
    assert_eq!(Pcm(Arc::from([0.; 10])).peaks(96).len(), 96);
}
#[test]
fn silent_wave_and_opus_are_normalized_and_bounded() {
    let mut wave=b"RIFF\x24\x7d\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data\0\x7d\0\0".to_vec();
    wave.resize(44 + 32000, 0);
    let pcm = decode(wave).unwrap();
    assert_eq!(pcm.seconds(), 1.);
    assert!(pcm.0.iter().all(|v| *v == 0.));
    assert!(decode(vec![0; 128]).is_err());
    assert!(decode(vec![0; MAX_BYTES + 1]).is_err());
    assert!(
        decode(include_bytes!("../audio/memo/chromium-silence.webm").to_vec())
            .unwrap()
            .seconds()
            > 0.3
    );
}
#[test]
#[ignore = "reads generated silence from STELLARR_CODEC_DIR"]
fn silent_formats() {
    let dir = PathBuf::from(std::env::var_os("STELLARR_CODEC_DIR").unwrap());
    for ext in ["mp3", "ogg", "m4a", "aac", "wav", "webm"] {
        let audio = std::fs::read(dir.join(format!("silent.{ext}"))).unwrap();
        let pcm = decode(audio).unwrap_or_else(|e| panic!("{ext}: {e}"));
        assert!(
            (0.39..0.6).contains(&pcm.seconds()),
            "{ext}: {}",
            pcm.seconds()
        );
        assert!(pcm.0.iter().all(|sample| sample.abs() < 0.001), "{ext}");
    }
}
