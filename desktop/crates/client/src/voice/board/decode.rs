//! Short room sounds only. Decode off the RTC loop and retain only the
//! requested window on the 48 kHz call timeline, left and right.
use super::*;
use crate::voice::audio::sound::{self, Bytes, Pair};

const HZ: usize = 48_000;
pub(super) const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_FRAMES: usize = 60 * HZ;
const BAD: &str = "Nieobsługiwany lub uszkodzony dźwięk. Limit to 60 s i 8 MiB.";

#[derive(Clone)]
pub struct Pcm(pub(in crate::voice) Arc<[Pair]>);
impl std::fmt::Debug for Pcm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Frames").field(&self.0.len()).finish()
    }
}
impl Pcm {
    pub fn seconds(&self) -> f64 {
        self.0.len() as f64 / HZ as f64
    }
    /// A clip from samples at 48 kHz of one channel, which plays on both
    /// sides.
    pub fn from_samples(samples: Vec<f32>) -> Self {
        Self(samples.into_iter().map(|x| [x; 2]).collect())
    }
    /// The stretch between two times in seconds, or none when it is empty.
    pub fn cut(&self, start: f64, end: f64) -> Option<Self> {
        let at = |t: f64| ((t.max(0.) * HZ as f64).round() as usize).min(self.0.len());
        let (a, b) = (at(start), at(end));
        (a < b).then(|| Self(Arc::from(&self.0[a..b])))
    }
    /// The loudest sample of either side in each of `bars` equal stretches,
    /// against the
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
                    .map(|i| self.0[i][0].abs().max(self.0[i][1].abs()))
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
    let mut frames = Vec::new();
    sound::read(Bytes::Here(&bytes), 0., |block| {
        if frames.len() + block.len() > MAX_FRAMES {
            return Err(BAD);
        }
        frames.extend_from_slice(block);
        Ok(())
    })
    .map_err(|_| BAD)?;
    if frames.is_empty() {
        return Err(BAD);
    }
    Ok(Pcm(frames.into()))
}

#[test]
fn clips_cut_and_draw_their_peaks() {
    // The first half sounds on the right alone, which the bars show too.
    let loud = |i| if i < HZ / 2 { [0., -0.5] } else { [0.; 2] };
    let pcm = Pcm((0..HZ).map(loud).collect());
    let peaks = pcm.peaks(96);
    assert_eq!(peaks.len(), 96);
    assert_eq!(peaks[0], 1.);
    assert_eq!(peaks[95], 0.04, "silence is still drawn");
    assert_eq!(pcm.cut(0.25, 0.75).unwrap().seconds(), 0.5);
    assert_eq!(pcm.cut(0.9, 3.).unwrap().seconds(), 0.1, "kept to the clip");
    assert!(pcm.cut(0.5, 0.5).is_none() && pcm.cut(2., 3.).is_none());
    assert_eq!(Pcm(Arc::from([[0.; 2]; 10])).peaks(96).len(), 96);
}
#[test]
fn silent_wave_and_opus_are_normalized_and_bounded() {
    let mut wave=b"RIFF\x24\x7d\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data\0\x7d\0\0".to_vec();
    wave.resize(44 + 32000, 0);
    let pcm = decode(wave).unwrap();
    assert_eq!(pcm.seconds(), 1.);
    assert!(pcm.0.iter().all(|pair| *pair == [0.; 2]));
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
fn a_stereo_clip_keeps_its_sides_and_a_mono_one_plays_on_both() {
    let pcm = decode(include_bytes!("../audio/sound/stereo-vorbis.webm").to_vec()).unwrap();
    assert!((0.38..0.42).contains(&pcm.seconds()));
    // 440 Hz at 0.5 on the left, 1000 Hz at 0.25 on the right.
    let peak = |side: usize| pcm.0.iter().fold(0f32, |m, pair| m.max(pair[side].abs()));
    assert!((peak(0) - 0.5).abs() < 0.05, "left {}", peak(0));
    assert!((peak(1) - 0.25).abs() < 0.05, "right {}", peak(1));
    assert!(
        Pcm::from_samples(vec![0.25; 4])
            .0
            .iter()
            .all(|pair| *pair == [0.25; 2])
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
        assert!(
            pcm.0
                .as_flattened()
                .iter()
                .all(|sample| sample.abs() < 0.001),
            "{ext}"
        );
    }
}
