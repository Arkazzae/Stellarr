//! 48 kHz, the microphone mono and what the speaker plays in stereo. CPU
//! work runs on the media loop, outside CPAL callbacks.
use super::{super::link::Quality, N, sound::Pair};
use serde::{Deserialize, Serialize};
use sonora::{
    AudioProcessing, Config, StreamConfig,
    config::{NoiseSuppression, NoiseSuppressionLevel},
};
use std::collections::VecDeque;
use stellarr_denoise::detector::{self, Detector, Options, Post, QUANTUM};
use stellarr_denoise::{Gtcrn, Rnnoise, Speex};

/// Noise suppression, as the web names and stores its modes.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(in crate::voice) enum Noise {
    /// The web's "browser" mode: the suppressor built into the audio
    /// processing, at the level Chrome runs its own for a page that asks for
    /// noise suppression (WebRTC's kHigh, in Chromium's
    /// media/webrtc/helpers.cc).
    #[default]
    Browser,
    Rnnoise,
    Gtcrn,
    Speex,
    Off,
}
impl Noise {
    /// The web's order: the built-in suppressor first, raw sound last.
    pub const ORDER: [Self; 5] = [
        Self::Browser,
        Self::Rnnoise,
        Self::Gtcrn,
        Self::Speex,
        Self::Off,
    ];
    /// The place in [`Noise::ORDER`], which the menus' indices follow.
    pub fn index(self) -> u8 {
        Self::ORDER.iter().position(|n| *n == self).unwrap_or(0) as u8
    }
    pub fn at(index: u8) -> Option<Self> {
        Self::ORDER.get(usize::from(index)).copied()
    }
    /// Whether the built-in suppressor runs.
    fn built_in(self) -> bool {
        self == Self::Browser
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub(in crate::voice) struct Tuning {
    pub output_volume: u8,
    pub input_gain_db: i8,
    pub vad_sensitivity: u8,
    pub input_gate: bool,
    pub auto_gain_control: bool,
    pub echo_cancellation: bool,
    pub noise: Noise,
    pub opus: u8,
    pub profile: u8,
    // Half dB increments for warmth, mud, presence and air.
    pub eq: [i8; 4],
    pub compression: u8,
}
/// The capture starts as the web's does (its DEFAULT_SETTINGS): the
/// browser's suppressor, echo cancellation, automatic gain and the gate on,
/// no input gain, the dial at 60 and voice activity rather than push to talk.
impl Default for Tuning {
    fn default() -> Self {
        Self {
            output_volume: 100,
            input_gain_db: 0,
            vad_sensitivity: 60,
            input_gate: true,
            auto_gain_control: true,
            echo_cancellation: true,
            noise: Noise::Browser,
            opus: 0,
            // Voices play through the studio profile, the web's default
            // (settings.ts PLAYBACK_TUNING_PRESETS.studio), in half dB.
            profile: 2,
            eq: [7, -9, 10, 6],
            compression: 65,
        }
    }
}
/// The most and the least each choice of `Tuning::opus` lets the encoder send,
/// in bits a second, the automatic one first (the web's audioProfiles.ts).
const RATES: [(i32, i32); 6] = [
    (128_000, 16_000),
    (32_000, 16_000),
    (64_000, 24_000),
    (96_000, 32_000),
    (128_000, 64_000),
    (256_000, 96_000),
];
impl Tuning {
    /// What the voice may send over a link of this tier (bitrate.ts): the
    /// automatic choice steps down through the others, and each of those
    /// takes a part of its own most.
    pub fn voice_rate(self, link: Quality) -> i32 {
        let (most, least) = RATES[usize::from(self.opus)];
        let rate = match (self.opus, link) {
            (_, Quality::Unknown | Quality::Good) => most,
            (0, Quality::Fair) => RATES[2].0,
            (0, Quality::Poor) => RATES[1].0,
            (_, Quality::Fair) => most / 10 * 7,
            (_, Quality::Poor) => most / 100 * 45,
        };
        rate.clamp(least, most)
    }
    pub fn preset(&mut self, p: u8) {
        self.profile = p;
        (self.eq, self.compression) = match p {
            1 => ([2, -3, 3, 1], 20),
            2 => ([7, -9, 10, 6], 65),
            3 => ([12, -12, 8, 4], 90),
            _ => ([0; 4], 0),
        };
    }
    pub fn valid(self) -> bool {
        self.output_volume <= 100
            && (-12..=24).contains(&self.input_gain_db)
            && self.vad_sensitivity <= 100
            && self.opus < 6
            && self.profile <= 4
            && self.compression <= 100
            && self.eq.iter().all(|n| (-24..=24).contains(n))
    }
}
/// The microphone's path, in the web's order: the echo canceller and the
/// built-in suppressor on the device's own signal, as the browser runs them
/// before the page sees it; then the input gain; then a compiled suppressor,
/// where the web runs its worklet; then the web's detector with its gate and
/// leveller, where the web runs its detector worklet.
pub(super) struct Capture {
    front: Option<Box<AudioProcessing>>,
    gain: f32,
    rnnoise: Option<Box<Rnnoise>>,
    gtcrn: Option<Box<GtcrnFrames>>,
    quanta: Box<Quanta>,
    sensitivity: u8,
    level: f32,
}
/// The capture failed in a processor and has no frame to give.
#[derive(Debug)]
pub(super) struct Failed;
/// Speex and the detector run on the web's render quanta of 128 samples,
/// which a 20 ms frame does not divide: 960 is 7.5 of them. The detector's
/// gate picks its target once a quantum, as the web's worklet does, so it is
/// fed the same quanta. Cleaned quanta wait in `output`, which starts with
/// the least silence that never leaves a frame short.
struct Quanta {
    speex: Option<Speex>,
    detector: Detector,
    /// What the detector last posted.
    heard: Option<Post>,
    quantum: [f32; QUANTUM],
    cleaned: [f32; QUANTUM],
    filled: usize,
    output: VecDeque<f32>,
}
const _: () = assert!(Speex::FRAME == QUANTUM);
const QUANTA_DELAY: usize = (QUANTUM - N % QUANTUM) % QUANTUM;
impl Quanta {
    fn new(speex: bool, detector: Detector) -> Self {
        let mut output = VecDeque::with_capacity(N + QUANTUM);
        output.extend([0.; QUANTA_DELAY]);
        Self {
            speex: speex.then(|| Speex::new(48000)),
            detector,
            heard: None,
            quantum: [0.; QUANTUM],
            cleaned: [0.; QUANTUM],
            filled: 0,
            output,
        }
    }
    fn process(&mut self, frame: &mut [f32; N]) {
        for &x in frame.iter() {
            self.quantum[self.filled] = x;
            self.filled += 1;
            if self.filled == QUANTUM {
                if let Some(speex) = &mut self.speex {
                    speex.process(&mut self.quantum);
                }
                // Without a gate or a leveller the detector only listens.
                let post = self.detector.process(&self.quantum, &mut self.cleaned);
                self.heard = post.or(self.heard);
                if self.detector.shapes() {
                    self.output.extend(self.cleaned);
                } else {
                    self.output.extend(self.quantum);
                }
                self.filled = 0;
            }
        }
        for y in frame.iter_mut() {
            *y = self.output.pop_front().unwrap_or(0.);
        }
    }
}
/// GTCRN cleans 16 ms frames, of which a 20 ms frame holds 1.25. Each one is
/// cleaned once it is whole, and the cleaned audio waits in `output` behind
/// the least silence that never leaves a 20 ms frame short.
struct GtcrnFrames {
    engine: Gtcrn,
    frame: [f32; Gtcrn::FRAME],
    filled: usize,
    output: VecDeque<f32>,
}
/// The most a run of 20 ms frames leaves waiting in a part-filled GTCRN
/// frame: 576 samples, 12 ms. With the quanta's 64 after it, GTCRN's audio
/// is as late as the web's worklet makes it, five quanta.
const GTCRN_DELAY: usize = {
    let (mut rest, mut most, mut frames) = (0, 0, 0);
    while frames < Gtcrn::FRAME {
        rest = (rest + N) % Gtcrn::FRAME;
        if rest > most {
            most = rest;
        }
        frames += 1;
    }
    most
};
impl GtcrnFrames {
    fn new() -> Self {
        let mut output = VecDeque::with_capacity(GTCRN_DELAY + N + Gtcrn::FRAME);
        output.extend([0.; GTCRN_DELAY]);
        Self {
            engine: Gtcrn::new(),
            frame: [0.; Gtcrn::FRAME],
            filled: 0,
            output,
        }
    }
    fn process(&mut self, frame: &mut [f32; N]) {
        for &x in frame.iter() {
            self.frame[self.filled] = x;
            self.filled += 1;
            if self.filled == Gtcrn::FRAME {
                self.engine.process(&mut self.frame);
                self.output.extend(self.frame);
                self.filled = 0;
            }
        }
        for y in frame.iter_mut() {
            *y = self.output.pop_front().unwrap_or(0.);
        }
    }
}
fn processor(config: Config) -> Box<AudioProcessing> {
    Box::new(
        AudioProcessing::builder()
            .config(config)
            .capture_config(StreamConfig::new(48000, 1))
            .render_config(StreamConfig::new(48000, 2))
            .build(),
    )
}
/// Runs a frame through a processor in its 10 ms blocks.
fn run(p: &mut AudioProcessing, frame: &mut [f32; N]) -> Result<(), Failed> {
    for block in frame.as_chunks_mut::<480>().0 {
        let mut out = [0.; 480];
        p.process_capture_f32(&[block], &mut [&mut out])
            .map_err(|_| Failed)?;
        *block = out;
    }
    Ok(())
}
/// The detector the web builds into the capture graph (gateNode.ts): the
/// gate when the speech gate or push to talk wants one, the leveller for
/// automatic gain, at the dial's thresholds. `meter` posts the level while
/// nobody speaks too, as the web's microphone check asks for.
fn detector(t: Tuning, ptt: bool, meter: bool) -> Detector {
    Detector::new(Options {
        thresholds: Some(detector::thresholds(f64::from(t.vad_sensitivity))),
        publish_silent_levels: meter,
        gate: t.input_gate || ptt,
        leveller: t.auto_gain_control,
    })
}
impl Capture {
    /// The chain for `t`; `ptt` builds the gate push to talk holds.
    pub fn new(t: Tuning, ptt: bool) -> Self {
        Self::made(t, ptt, false)
    }
    /// The chain for the settings' microphone check, whose detector also
    /// says how loud a silence is.
    pub fn listening(t: Tuning) -> Self {
        Self::made(t, false, true)
    }
    /// What the detector last made of the sound before its gate.
    pub fn heard(&self) -> Option<Post> {
        self.quanta.heard
    }
    fn made(t: Tuning, ptt: bool, meter: bool) -> Self {
        let front = (t.echo_cancellation || t.noise.built_in()).then(|| {
            processor(Config {
                echo_canceller: t.echo_cancellation.then(Default::default),
                noise_suppression: t.noise.built_in().then(|| NoiseSuppression {
                    level: NoiseSuppressionLevel::High,
                    ..Default::default()
                }),
                ..Default::default()
            })
        });
        let mut detector = detector(t, ptt, meter);
        // Made for push to talk, the gate starts shut until the key opens it.
        if ptt {
            detector.hold(Some(false));
        }
        let mut capture = Self {
            front,
            gain: 1.,
            rnnoise: (t.noise == Noise::Rnnoise).then(|| Box::new(Rnnoise::new())),
            gtcrn: (t.noise == Noise::Gtcrn).then(|| Box::new(GtcrnFrames::new())),
            quanta: Box::new(Quanta::new(t.noise == Noise::Speex, detector)),
            sensitivity: t.vad_sensitivity,
            level: 0.,
        };
        capture.retune(t);
        capture
    }
    /// Whether a change from `a` to `b`, each with its push to talk, needs a
    /// new chain, as the web recaptures (`needsRecapture`): another
    /// processor, or a gate that has to come or go. The gain and the dial
    /// change in place, without losing what the processors have learnt.
    pub fn rebuilds((a, a_ptt): (Tuning, bool), (b, b_ptt): (Tuning, bool)) -> bool {
        (a.noise, a.echo_cancellation, a.auto_gain_control)
            != (b.noise, b.echo_cancellation, b.auto_gain_control)
            || (a.input_gate || a_ptt) != (b.input_gate || b_ptt)
    }
    pub fn retune(&mut self, t: Tuning) {
        self.gain = 10f32.powf(t.input_gain_db as f32 / 20.);
        // The web moves the dial on the running detector, which keeps the
        // noise floor it has learnt.
        if t.vad_sensitivity != self.sensitivity {
            self.sensitivity = t.vad_sensitivity;
            self.quanta
                .detector
                .configure(detector::thresholds(f64::from(t.vad_sensitivity)));
        }
    }
    /// What the speaker plays, `delay` ms from now. While both sides are
    /// the same, as voices are, the canceller works on one channel as it
    /// would for a mono speaker; once they stay different, on two.
    pub fn reference(&mut self, frame: &[Pair; N], delay: i32) {
        if let Some(p) = &mut self.front {
            let _ = p.set_stream_delay_ms(delay);
            for block in frame.as_chunks::<480>().0 {
                let (left, right) = (block.map(|[l, _]| l), block.map(|[_, r]| r));
                let (mut l, mut r) = ([0.; 480], [0.; 480]);
                let _ = p.process_render_f32(&[&left, &right], &mut [&mut l, &mut r]);
            }
        }
    }
    /// Whether the detector hears speech now: the speaking ring, which
    /// follows the same decision that opens the gate.
    pub fn speaking(&self) -> bool {
        self.quanta.detector.speaking()
    }
    /// How loud the last frame was, 0 to 1, where the browser would hand the
    /// microphone's track to the page.
    pub fn level(&self) -> f32 {
        self.level
    }
    /// Cleans a frame, and says whether it carries anything to send: with a
    /// gate, a frame it shut entirely does not. `held` is push to talk's
    /// hold on the gate, as the web holds its detector's gate rather than
    /// closing the microphone.
    pub fn process(&mut self, frame: &mut [f32; N], held: Option<bool>) -> Result<bool, Failed> {
        for x in frame.iter_mut() {
            if !x.is_finite() {
                *x = 0.;
            }
        }
        if let Some(p) = &mut self.front {
            run(p, frame)?;
        }
        self.level = super::level::loudness(frame);
        // Unclamped, as the web's gain node: the suppressors and the
        // detector clamp on their way in, and the end of the chain clamps
        // for the encoder.
        for x in frame.iter_mut() {
            *x *= self.gain;
        }
        self.after_front(frame, held);
        for x in frame.iter_mut() {
            *x = x.clamp(-1., 1.);
        }
        Ok(!self.quanta.detector.gates() || frame.iter().any(|&x| x != 0.))
    }
    /// What follows the device's own processing, which the web runs on the
    /// microphone's track.
    fn after_front(&mut self, frame: &mut [f32; N], held: Option<bool>) {
        if let Some(r) = &mut self.rnnoise {
            for block in frame.as_chunks_mut::<{ Rnnoise::FRAME }>().0 {
                r.process(block);
            }
        }
        if let Some(g) = &mut self.gtcrn {
            g.process(frame);
        }
        self.quanta.detector.hold(held);
        self.quanta.process(frame);
    }
    /// Runs the chain on `frames` of silence, as the web's runs on behind a
    /// disabled track while the microphone is shut: the gate's lookahead
    /// then holds nothing from before, and the detector has let go.
    pub fn idle(&mut self, frames: usize) {
        for _ in 0..frames {
            self.after_front(&mut [0.; N], None);
        }
    }
}

/// A quiet room, and a voice with a pitch over it from `voice` on.
#[cfg(test)]
pub(in crate::voice) fn room_then_voice(frames: usize, voice: usize) -> Vec<f32> {
    let mut seed = 11u32;
    (0..frames * N)
        .map(|i| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let room = ((seed >> 8) as f32 / (1 << 24) as f32 - 0.5) * 0.002;
            let t = i as f32 / 48000.;
            let vowel = 0.1 * (2. * std::f32::consts::PI * 150. * t).sin()
                + 0.05 * (2. * std::f32::consts::PI * 300. * t).sin();
            room + if i >= voice * N { vowel } else { 0. }
        })
        .collect()
}

// Transposed direct form II. The five biquads use the Web Audio cookbook
// high-pass, shelf and peaking responses at the web client's frequencies.
#[derive(Clone, Copy)]
struct Filter {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}
impl Filter {
    fn new(hz: f32, db: f32) -> Self {
        let (s, c) = (std::f32::consts::TAU * hz / 48000.).sin_cos();
        let k = 10f32.powf(db / 40.);
        let alpha = s * std::f32::consts::FRAC_1_SQRT_2;
        let (p, m, beta) = (k + 1., k - 1., 2. * k.sqrt() * alpha);
        let [b0, b1, b2, a0, a1, a2] = if hz < 100. {
            [
                (1. + c) / 2.,
                -1. - c,
                (1. + c) / 2.,
                1. + alpha,
                -2. * c,
                1. - alpha,
            ]
        } else if hz == 160. {
            [
                k * (p - m * c + beta),
                2. * k * (m - p * c),
                k * (p - m * c - beta),
                p + m * c + beta,
                -2. * (m + p * c),
                p + m * c - beta,
            ]
        } else if hz == 8000. {
            [
                k * (p + m * c + beta),
                -2. * k * (m + p * c),
                k * (p + m * c - beta),
                p - m * c + beta,
                2. * (m - p * c),
                p - m * c - beta,
            ]
        } else {
            [
                1. + alpha * k,
                -2. * c,
                1. - alpha * k,
                1. + alpha / k,
                -2. * c,
                1. - alpha / k,
            ]
        };
        Self {
            b: [b0 / a0, b1 / a0, b2 / a0],
            a: [a1 / a0, a2 / a0],
            z: [0.; 2],
        }
    }
    fn sample(&mut self, x: f32) -> f32 {
        let y = x * self.b[0] + self.z[0];
        self.z = [
            self.b[1] * x + self.z[1] - self.a[0] * y,
            self.b[2] * x - self.a[1] * y,
        ];
        y
    }
}
pub(super) struct Playback {
    filters: [Filter; 5],
    enabled: bool,
    amount: f32,
    attack: f32,
    release: f32,
    level: f32,
}
impl Playback {
    pub fn new(t: Tuning) -> Self {
        let [w, m, p, a] = t.eq.map(|v| v as f32 / 2.);
        let amount = t.compression as f32 / 100.;
        let coef = |seconds: f32| (-1. / (48000. * seconds)).exp();
        let highpass = match t.profile {
            1 => 52.,
            3 => 92.,
            _ => 76.,
        };
        Self {
            filters: [
                Filter::new(highpass, 0.),
                Filter::new(160., w),
                Filter::new(360., m),
                Filter::new(3100., p),
                Filter::new(8000., a),
            ],
            enabled: t.profile != 0,
            amount,
            attack: coef(0.012 - 0.009 * amount),
            release: coef(0.14 + 0.16 * amount),
            level: 0.,
        }
    }
    pub fn process(&mut self, pcm: &mut [f32]) {
        if !self.enabled {
            return;
        }
        let a = self.amount;
        let knee = 6. + 12. * a;
        for x in pcm {
            for f in &mut self.filters {
                *x = f.sample(*x)
            }
            if a > 0. {
                let peak = x.abs();
                let c = if peak > self.level {
                    self.attack
                } else {
                    self.release
                };
                self.level = c * self.level + (1. - c) * peak;
                let over = 20. * self.level.max(1e-8).log10() + 8. + 22. * a;
                let above = if over >= knee / 2. {
                    over
                } else {
                    (over + knee / 2.).max(0.).powi(2) / (2. * knee)
                };
                *x *= 10f32.powf((6. * a - above * (1. - 1. / (1. + 5. * a))) / 20.);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// One suppressor mode and nothing else in the chain.
    fn bare(noise: Noise) -> Tuning {
        Tuning {
            noise,
            input_gate: false,
            auto_gain_control: false,
            echo_cancellation: false,
            ..Default::default()
        }
    }
    #[test]
    fn the_capture_starts_with_the_webs_defaults() {
        let t = Tuning::default();
        assert_eq!(
            (
                t.noise,
                t.echo_cancellation,
                t.auto_gain_control,
                t.input_gate
            ),
            (Noise::Browser, true, true, true)
        );
        assert_eq!((t.input_gain_db, t.vad_sensitivity, t.opus), (0, 60, 0));
    }
    #[test]
    fn a_voice_takes_the_webs_rate_for_its_quality_and_link() {
        let rates = |opus| {
            let t = Tuning {
                opus,
                ..Default::default()
            };
            [
                Quality::Unknown,
                Quality::Good,
                Quality::Fair,
                Quality::Poor,
            ]
            .map(|q| t.voice_rate(q))
        };
        assert_eq!(rates(0), [128_000, 128_000, 64_000, 32_000]);
        // Economy and premium end at their floors.
        assert_eq!(rates(1), [32_000, 32_000, 22_400, 16_000]);
        assert_eq!(rates(2), [64_000, 64_000, 44_800, 28_800]);
        assert_eq!(rates(3), [96_000, 96_000, 67_200, 43_200]);
        assert_eq!(rates(4), [128_000, 128_000, 89_600, 64_000]);
        assert_eq!(rates(5), [256_000, 256_000, 179_200, 115_200]);
    }
    #[test]
    fn voices_play_through_the_studio_profile_as_on_the_web() {
        let t = Tuning::default();
        let mut studio = Tuning::default();
        studio.preset(0);
        studio.preset(2);
        assert_eq!(
            (t.profile, t.eq, t.compression),
            (studio.profile, studio.eq, studio.compression)
        );
        // The web's studio: warmth 3.5, mud -4.5, presence 5, air 3 dB.
        assert_eq!(t.eq.map(|v| f32::from(v) / 2.), [3.5, -4.5, 5., 3.]);
        assert_eq!(t.compression, 65);
    }
    /// What the gate lets out of each frame of `input`.
    fn sends(p: &mut Capture, input: &[f32], held: Option<bool>) -> Vec<bool> {
        input
            .as_chunks::<N>()
            .0
            .iter()
            .map(|chunk| p.process(&mut chunk.clone(), held).unwrap())
            .collect()
    }
    #[test]
    fn the_webs_gate_opens_on_a_voice_and_push_to_talk_holds_it() {
        let gated = Tuning {
            input_gate: true,
            ..bare(Noise::Off)
        };
        let mut p = Capture::new(gated, false);
        // The room alone stays shut; a voice opens the gate once the
        // detector confirms it, and the room after it shuts it again.
        let sent = sends(&mut p, &room_then_voice(40, 20), None);
        assert!(sent[..20].iter().all(|s| !s) && sent[30..].iter().all(|s| *s));
        assert!(p.speaking());
        let sent = sends(&mut p, &room_then_voice(120, 120), None);
        assert!(!sent[119] && !p.speaking());
        // Push to talk: the key, not the voice, decides.
        let mut p = Capture::new(gated, true);
        let sent = sends(&mut p, &room_then_voice(40, 0), Some(false));
        assert!(sent.iter().all(|s| !s));
        let sent = sends(&mut p, &room_then_voice(10, 10), Some(true));
        assert!(sent.iter().all(|s| *s));
        // Without the gate everything goes out.
        let mut open = Capture::new(bare(Noise::Off), false);
        assert!(
            sends(&mut open, &room_then_voice(5, 5), None)
                .iter()
                .all(|s| *s)
        );
    }
    #[test]
    fn idling_clears_the_lookahead_and_lets_the_voice_go() {
        let gated = Tuning {
            input_gate: true,
            ..bare(Noise::Off)
        };
        let mut p = Capture::new(gated, false);
        sends(&mut p, &room_then_voice(40, 20), None);
        assert!(p.speaking());
        // The microphone shut for a second, the chain ran on silence: what
        // it heard before is gone and the detector has let go.
        p.idle(50);
        assert!(!p.speaking());
        let mut frame = [0.; N];
        assert!(!p.process(&mut frame, None).unwrap() && frame.iter().all(|x| *x == 0.));
    }
    fn full() -> Tuning {
        let mut t = Tuning {
            echo_cancellation: true,
            auto_gain_control: true,
            ..bare(Noise::Browser)
        };
        t.preset(2);
        t
    }
    #[test]
    fn full_processing_handles_48k_mono() {
        let mut p = Capture::new(full(), false);
        let mut playback = Playback::new(full());
        for _ in 0..5 {
            let mut out = [0.; N];
            out[0] = 0.5;
            playback.process(&mut out);
            assert!(out[1] != 0.);
            p.reference(&out.map(|x| [x; 2]), 30);
            assert!(p.process(&mut out, None).unwrap());
            assert!(out.iter().all(|v| v.is_finite()));
        }
    }
    /// A seeded hum with noise on it, loud enough for every stage to work.
    fn signal(frames: usize) -> Vec<f32> {
        let mut seed = 7u32;
        (0..frames * N)
            .map(|i| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let noise = (seed >> 8) as f32 / (1 << 24) as f32 - 0.5;
                0.3 * (i as f32 * 0.05).sin() + 0.1 * noise
            })
            .collect()
    }
    #[test]
    fn every_mode_cleans_20ms_frames() {
        for noise in Noise::ORDER {
            let mut p = Capture::new(Tuning { noise, ..full() }, false);
            for chunk in signal(10).as_chunks::<N>().0 {
                let mut frame = *chunk;
                p.reference(&frame.map(|x| [x; 2]), 30);
                assert!(p.process(&mut frame, None).unwrap(), "{noise:?}");
                assert!(frame.iter().all(|v| v.is_finite() && v.abs() <= 1.));
            }
        }
        let full = Capture::new(Tuning::default(), false);
        assert!(full.front.is_some() && full.quanta.detector.gates());
        let off = Capture::new(bare(Noise::Off), false);
        assert!(off.front.is_none() && off.rnnoise.is_none() && off.gtcrn.is_none());
        assert!(off.quanta.speex.is_none() && !off.quanta.detector.shapes());
        let gtcrn = Capture::new(bare(Noise::Gtcrn), false);
        assert!(gtcrn.front.is_none() && gtcrn.gtcrn.is_some() && gtcrn.rnnoise.is_none());
    }
    #[test]
    fn the_engines_put_out_what_they_make_of_the_frames() {
        // With nothing else in the chain, the capture's output is the
        // engine's own, sample for sample, late by the quanta's framing.
        let input = signal(12);
        let only = bare;
        let mut speex = Speex::new(48000);
        let mut expected = vec![0.; QUANTA_DELAY];
        for chunk in input.as_chunks::<{ Speex::FRAME }>().0 {
            let mut quantum = *chunk;
            speex.process(&mut quantum);
            expected.extend(quantum.map(|v| v.clamp(-1., 1.)));
        }
        let mut rnnoise = Rnnoise::new();
        let mut cleaned = vec![0.; QUANTA_DELAY];
        for chunk in input.as_chunks::<{ Rnnoise::FRAME }>().0 {
            let mut block = *chunk;
            rnnoise.process(&mut block);
            cleaned.extend(block.map(|v| v.clamp(-1., 1.)));
        }
        // GTCRN's frames wait behind their own silence, then the quanta's.
        let mut gtcrn = Gtcrn::new();
        let mut network = vec![0.; GTCRN_DELAY + QUANTA_DELAY];
        for chunk in input.as_chunks::<{ Gtcrn::FRAME }>().0 {
            let mut frame = *chunk;
            gtcrn.process(&mut frame);
            network.extend(frame.map(|v| v.clamp(-1., 1.)));
        }
        let engines = [
            (Noise::Speex, expected),
            (Noise::Rnnoise, cleaned),
            (Noise::Gtcrn, network),
        ];
        for (noise, expected) in engines {
            let mut p = Capture::new(only(noise), false);
            let mut out = vec![];
            for chunk in input.as_chunks::<N>().0 {
                let mut frame = *chunk;
                assert!(p.process(&mut frame, None).unwrap());
                out.extend(frame);
            }
            assert!(
                out.iter()
                    .zip(&expected)
                    .all(|(a, b)| a.to_bits() == b.to_bits()),
                "{noise:?}"
            );
        }
    }
    /// Seeded noise: `count` samples of one side of a clip.
    fn hiss(mut seed: u32, count: usize) -> Vec<f32> {
        (0..count)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                ((seed >> 8) as f32 / (1 << 24) as f32 - 0.5) * 0.4
            })
            .collect()
    }
    /// Plays `sides` for a room where the microphone picks up a little of
    /// each, `path` of it, 25 ms later, tells the canceller `told` of every
    /// frame, and gives how much of the echo is left in the last second.
    fn echo_left(sides: [&[f32]; 2], path: Pair, told: fn(Pair) -> Pair) -> f32 {
        const LATE: usize = 1_200;
        let mut p = Capture::new(
            Tuning {
                echo_cancellation: true,
                ..bare(Noise::Off)
            },
            false,
        );
        let frames = sides[0].len() / N;
        let (mut echo, mut left) = (0., 0.);
        for k in 0..frames {
            let at = |i: usize| [sides[0][k * N + i], sides[1][k * N + i]];
            p.reference(&std::array::from_fn(|i| told(at(i))), 25);
            let mut mic: [f32; N] = std::array::from_fn(|i| {
                let Some(from) = (k * N + i).checked_sub(LATE) else {
                    return 0.;
                };
                sides[0][from] * path[0] + sides[1][from] * path[1]
            });
            let energy = |frame: &[f32; N]| frame.iter().map(|x| x * x).sum::<f32>();
            let heard = energy(&mic);
            p.process(&mut mic, None).unwrap();
            if k + 50 >= frames {
                echo += heard;
                left += energy(&mic);
            }
        }
        10. * (left / echo).max(1e-9).log10()
    }
    #[test]
    fn a_stereo_clips_echo_is_cancelled_by_both_its_sides() {
        let (a, b) = (hiss(3, 8 * 48_000), hiss(5, 8 * 48_000));
        // The same sound turned over on the right: its mean is silence, so
        // only a canceller told of both sides knows what the room plays.
        let turned: Vec<f32> = a.iter().map(|x| -x).collect();
        let near_left = [0.5, 0.1];
        let blind = echo_left([&a, &turned], near_left, |[l, r]| [(l + r) * 0.5; 2]);
        assert!(blind > -3., "nothing to go by, {blind} dB left");
        let told = echo_left([&a, &turned], near_left, |pair| pair);
        assert!(told < -20., "{told} dB left");
        // Each side a sound of its own, as music has.
        let apart = echo_left([&a, &b], near_left, |pair| pair);
        assert!(apart < -20., "{apart} dB left");
        // And a voice, the same on both.
        let voice = echo_left([&a, &a], near_left, |pair| pair);
        assert!(voice < -20., "{voice} dB left");
    }
    #[test]
    fn voices_alone_are_cancelled_exactly_as_on_a_mono_speaker() {
        let config = || Config {
            echo_canceller: Some(Default::default()),
            ..Default::default()
        };
        let one = StreamConfig::new(48000, 1);
        let mut mono = AudioProcessing::builder()
            .config(config())
            .capture_config(one)
            .render_config(one)
            .build();
        let mut both = processor(config());
        let near = hiss(9, 100 * N);
        for (far, near) in signal(100)
            .as_chunks::<N>()
            .0
            .iter()
            .zip(near.as_chunks::<N>().0)
        {
            for block in far.as_chunks::<480>().0 {
                let mut out = [[0.; 480]; 2];
                mono.process_render_f32(&[block], &mut [&mut out[0]])
                    .unwrap();
                let [l, r] = &mut out;
                both.process_render_f32(&[block, block], &mut [l, r])
                    .unwrap();
            }
            let mut mic: [f32; N] = std::array::from_fn(|i| far[i] * 0.3 + near[i] * 0.1);
            let mut other = mic;
            run(&mut mono, &mut mic).unwrap();
            run(&mut both, &mut other).unwrap();
            assert!(
                mic.iter()
                    .zip(&other)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
            );
        }
    }
    #[test]
    #[ignore = "release CPU benchmark without devices"]
    fn bench_voice_dsp() {
        for noise in Noise::ORDER {
            let tuning = Tuning { noise, ..full() };
            let mut c = Capture::new(tuning, false);
            let mut eq = Playback::new(tuning);
            let mut pcm = [0.; N];
            let mut seed = 79u32;
            let mut times = vec![];
            for i in 0..550 {
                for v in &mut pcm {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    *v = (seed as i32 as f32) * 1e-10;
                }
                let start = std::time::Instant::now();
                eq.process(&mut pcm);
                c.reference(&pcm.map(|x| [x; 2]), 30);
                assert!(c.process(std::hint::black_box(&mut pcm), None).unwrap());
                if i >= 50 {
                    times.push(start.elapsed().as_micros())
                }
            }
            times.sort();
            eprintln!(
                "20ms full DSP with {noise:?}, n=500, p50={} p95={} p99={} us",
                times[249], times[474], times[494]
            );
        }
    }
}
