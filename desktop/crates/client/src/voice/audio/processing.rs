//! 48 kHz mono. CPU work runs on the media loop, outside CPAL callbacks.
use super::N;
use serde::{Deserialize, Serialize};
use sonora::{
    AudioProcessing, Config, StreamConfig,
    config::{GainController2, NoiseSuppression, NoiseSuppressionLevel},
};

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
    /// Listed as on the web, which runs GTCRN in a worklet. It has no engine
    /// here yet, so choosing it runs the built-in suppressor.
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
    /// Whether the built-in suppressor runs: for its own mode, and for GTCRN
    /// in its place.
    fn built_in(self) -> bool {
        matches!(self, Self::Browser | Self::Gtcrn)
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
impl Default for Tuning {
    fn default() -> Self {
        Self {
            output_volume: 100,
            input_gain_db: 0,
            vad_sensitivity: 60,
            input_gate: false,
            auto_gain_control: false,
            echo_cancellation: false,
            noise: Noise::Browser,
            opus: 0,
            profile: 0,
            eq: [0; 4],
            compression: 0,
        }
    }
}
pub(in crate::voice) const RATES: [i32; 6] = [0, 32, 64, 96, 128, 256];
impl Tuning {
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
pub(super) struct Capture {
    processor: Option<Box<AudioProcessing>>,
    gain: f32,
    threshold: f32,
    hold: u8,
}
impl Capture {
    pub fn new(t: Tuning, ptt: bool) -> Self {
        let mut processor = None;
        if t.auto_gain_control || t.echo_cancellation || t.noise.built_in() {
            let config = Config {
                echo_canceller: t.echo_cancellation.then(Default::default),
                gain_controller2: t.auto_gain_control.then(|| GainController2 {
                    adaptive_digital: Some(Default::default()),
                    ..Default::default()
                }),
                noise_suppression: t.noise.built_in().then(|| NoiseSuppression {
                    level: NoiseSuppressionLevel::High,
                    ..Default::default()
                }),
                ..Default::default()
            };
            let format = StreamConfig::new(48000, 1);
            processor = Some(Box::new(
                AudioProcessing::builder()
                    .config(config)
                    .capture_config(format)
                    .render_config(format)
                    .build(),
            ));
        }
        let threshold = if t.input_gate && !ptt {
            10f32.powf((-24. - 0.42 * t.vad_sensitivity as f32) / 20.)
        } else {
            0.
        };
        Self {
            processor,
            gain: 10f32.powf(t.input_gain_db as f32 / 20.),
            threshold,
            hold: 0,
        }
    }
    pub fn reference(&mut self, frame: &[f32; N], delay: i32) {
        if let Some(p) = &mut self.processor {
            let _ = p.set_stream_delay_ms(delay);
            for src in frame.as_chunks::<480>().0 {
                let _ = p.process_render_f32(&[src], &mut [&mut [0.; 480]]);
            }
        }
    }
    pub fn process(&mut self, frame: &mut [f32; N]) -> bool {
        for block in frame.as_chunks_mut::<480>().0 {
            for x in block.iter_mut() {
                *x = if x.is_finite() {
                    (*x * self.gain).clamp(-1., 1.)
                } else {
                    0.
                };
            }
            if let Some(p) = &mut self.processor {
                let mut out = [0.; 480];
                if p.process_capture_f32(&[block], &mut [&mut out]).is_err() {
                    return false;
                }
                block.copy_from_slice(&out);
            }
        }
        let rms = (frame.iter().map(|x| x * x).sum::<f32>() / N as f32).sqrt();
        if rms >= self.threshold {
            self.hold = 10;
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            return false;
        }
        true
    }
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
    #[test]
    fn speech_gate_holds_then_closes_and_ptt_bypasses() {
        let t = Tuning {
            input_gate: true,
            noise: Noise::Off,
            ..Default::default()
        };
        let mut p = Capture::new(t, false);
        assert!(!p.process(&mut [0.; N]));
        assert!(p.process(&mut [0.12; N]));
        for _ in 0..10 {
            assert!(p.process(&mut [0.; N]));
        }
        assert!(!p.process(&mut [0.; N]));
        assert!(Capture::new(t, true).process(&mut [0.; N]));
    }
    fn full() -> Tuning {
        let mut t = Tuning {
            echo_cancellation: true,
            auto_gain_control: true,
            noise: Noise::Browser,
            ..Default::default()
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
            p.reference(&out, 30);
            assert!(p.process(&mut out));
            assert!(out.iter().all(|v| v.is_finite()));
        }
    }
    #[test]
    #[ignore = "release CPU benchmark without devices"]
    fn bench_voice_dsp() {
        let mut c = Capture::new(full(), false);
        let mut eq = Playback::new(full());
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
            c.reference(&pcm, 30);
            assert!(c.process(std::hint::black_box(&mut pcm)));
            if i >= 50 {
                times.push(start.elapsed().as_micros())
            }
        }
        times.sort();
        eprintln!(
            "20ms full DSP, n=500, p50={} p95={} p99={} us",
            times[249], times[474], times[494]
        );
    }
}
