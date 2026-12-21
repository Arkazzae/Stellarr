//! Adaptive voice activity detection (vad.ts and frame.ts): the noise floor
//! is tracked continuously and speech is decided on the ratio above it, with
//! a pitch test for onsets, a transient test for clicks, a hangover across
//! word gaps and a limit on voiceless stretches.

use super::voicing::Voicing;
use super::{SAMPLE_RATE, clamp, js_round};

/// Smallest amplitude counted as signal: -180 dBFS.
const SILENCE_FLOOR: f64 = 1e-9;

/// The thresholds the sensitivity dial moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thresholds {
    pub snr_on_db: f64,
    pub snr_off_db: f64,
    pub hangover_frames: i64,
    pub absolute_floor_db: f64,
    pub voicing_on: f64,
}

/// `VAD_DEFAULTS`, unchanged.
#[derive(Clone, Copy)]
struct Config {
    frame_ms: f64,
    snr_on_db: f64,
    snr_off_db: f64,
    absolute_floor_db: f64,
    attack_frames: i64,
    transient_rise_db: f64,
    transient_crest_db: f64,
    transient_block_frames: i64,
    transient_release_quiet_frames: i64,
    hangover_frames: i64,
    voicing_on: f64,
    voiced_hold_frames: i64,
    max_unvoiced_frames: i64,
    noise_down_alpha: f64,
    noise_up_alpha: f64,
    noise_up_alpha_active: f64,
    noise_up_alpha_stationary: f64,
    stationary_after_frames: i64,
    stationary_delta_db: f64,
    warmup_frames: i64,
    noise_warmup_alpha: f64,
    noise_floor_init_db: f64,
    noise_floor_min_db: f64,
    tracking_floor_db: f64,
    noise_floor_max_db: f64,
    level_min_db: f64,
    level_max_db: f64,
    level_attack: f64,
    level_release: f64,
}

const DEFAULTS: Config = Config {
    frame_ms: 10.0,
    snr_on_db: 7.5,
    snr_off_db: 3.5,
    absolute_floor_db: -68.0,
    attack_frames: 3,
    transient_rise_db: 9.0,
    transient_crest_db: 10.5,
    transient_block_frames: 5,
    transient_release_quiet_frames: 8,
    hangover_frames: 45,
    voicing_on: 0.6,
    voiced_hold_frames: 8,
    max_unvoiced_frames: 60,
    noise_down_alpha: 0.35,
    noise_up_alpha: 0.025,
    noise_up_alpha_active: 0.00008,
    noise_up_alpha_stationary: 0.08,
    stationary_after_frames: 90,
    stationary_delta_db: 0.55,
    warmup_frames: 12,
    noise_warmup_alpha: 0.45,
    noise_floor_init_db: -70.0,
    noise_floor_min_db: -90.0,
    tracking_floor_db: -96.0,
    noise_floor_max_db: -20.0,
    level_min_db: -60.0,
    level_max_db: -12.0,
    level_attack: 0.6,
    level_release: 0.15,
};

impl Config {
    fn with(mut self, thresholds: Thresholds) -> Self {
        self.snr_on_db = thresholds.snr_on_db;
        self.snr_off_db = thresholds.snr_off_db;
        self.hangover_frames = thresholds.hangover_frames;
        self.absolute_floor_db = thresholds.absolute_floor_db;
        self.voicing_on = thresholds.voicing_on;
        self
    }
}

/// What one 10 ms frame came to.
#[derive(Clone, Copy, Debug)]
pub struct FrameResult {
    pub speaking: bool,
    /// Smoothed 0..1 level for the meter.
    pub level: f64,
    pub dbfs: f64,
    /// Largest absolute sample in the frame, 0..1.
    pub peak: f64,
    /// The frame cleared the energy test and had a pitch.
    pub voiced: bool,
}

/// Mean-square energy, clipping- and NaN-safe.
fn frame_mean_square(frame: &[f32]) -> f64 {
    let mut sum = 0.0;
    for &sample in frame {
        let sample = f64::from(sample);
        let sample = if sample.is_finite() {
            sample.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        sum += sample * sample;
    }
    if frame.is_empty() {
        0.0
    } else {
        sum / frame.len() as f64
    }
}

fn frame_peak_abs(frame: &[f32]) -> f64 {
    let mut peak = 0.0;
    for &sample in frame {
        let mut sample = f64::from(sample);
        if !sample.is_finite() {
            sample = 0.0;
        }
        let absolute = sample.abs().min(1.0);
        if absolute > peak {
            peak = absolute;
        }
    }
    peak
}

fn mean_square_to_dbfs(mean_square: f64) -> f64 {
    10.0 * mean_square.max(SILENCE_FLOOR * SILENCE_FLOOR).log10()
}

pub(super) struct Vad {
    config: Config,
    frame_size: usize,
    pub speaking: bool,
    level: f64,
    noise_floor_db: f64,
    frame: Vec<f32>,
    filled: usize,
    voicing: Voicing,
    attack_count: i64,
    hangover_count: i64,
    transient_block_count: i64,
    quiet_frames: i64,
    frames_seen: i64,
    previous_dbfs: f64,
    smoothed_db: f64,
    modulation_db: f64,
    stationary_frames: i64,
    voiced_hold: i64,
    frames_since_voiced: i64,
}

impl Vad {
    /// The detector's defaults with the dial's thresholds over them, as
    /// the constructor merges its options: unvalidated.
    pub fn new(thresholds: Option<Thresholds>) -> Self {
        let config = match thresholds {
            Some(thresholds) => DEFAULTS.with(thresholds),
            None => DEFAULTS,
        };
        let frame_size = js_round((SAMPLE_RATE * config.frame_ms) / 1000.0).max(1.0) as usize;
        let mut vad = Self {
            config,
            frame_size,
            speaking: false,
            level: 0.0,
            noise_floor_db: 0.0,
            frame: vec![0.0; frame_size],
            filled: 0,
            voicing: Voicing::new(SAMPLE_RATE),
            attack_count: 0,
            hangover_count: 0,
            transient_block_count: 0,
            quiet_frames: 0,
            frames_seen: 0,
            previous_dbfs: 0.0,
            smoothed_db: 0.0,
            modulation_db: 0.0,
            stationary_frames: 0,
            voiced_hold: 0,
            frames_since_voiced: 0,
        };
        vad.reset();
        vad
    }

    pub fn frame_size(&self) -> usize {
        self.frame_size
    }

    pub fn reset(&mut self) {
        let c = &self.config;
        self.filled = 0;
        self.speaking = false;
        self.level = 0.0;
        self.attack_count = 0;
        self.hangover_count = 0;
        self.transient_block_count = 0;
        self.quiet_frames = 0;
        self.frames_seen = 0;
        self.noise_floor_db = c.noise_floor_init_db;
        self.previous_dbfs = c.noise_floor_init_db;
        self.smoothed_db = c.noise_floor_init_db;
        self.modulation_db = 0.0;
        self.stationary_frames = 0;
        self.voiced_hold = 0;
        self.frames_since_voiced = 0;
        self.voicing.reset();
    }

    /// New thresholds without losing state, validated as `configure` does.
    pub fn configure(&mut self, thresholds: Thresholds) {
        let mut next = self.config;
        let finite = |value: f64, old: f64| if value.is_finite() { value } else { old };
        next.snr_on_db = finite(thresholds.snr_on_db, next.snr_on_db);
        next.snr_off_db = finite(thresholds.snr_off_db, next.snr_off_db);
        next.hangover_frames = thresholds.hangover_frames;
        next.absolute_floor_db = finite(thresholds.absolute_floor_db, next.absolute_floor_db);
        next.voicing_on = finite(thresholds.voicing_on, next.voicing_on);
        // Keep the hysteresis ordering no matter what was asked for.
        if next.snr_off_db >= next.snr_on_db {
            next.snr_off_db = next.snr_on_db - 1.0;
        }
        next.attack_frames = next.attack_frames.max(1);
        next.hangover_frames = next.hangover_frames.max(1);
        next.transient_block_frames = next.transient_block_frames.max(0);
        next.transient_release_quiet_frames = next.transient_release_quiet_frames.max(0);
        next.voicing_on = clamp(next.voicing_on, 0.0, 1.0);
        next.voiced_hold_frames = next.voiced_hold_frames.max(1);
        next.max_unvoiced_frames = next.max_unvoiced_frames.max(1);
        self.config = next;
        // A tightened hangover must not leave a longer countdown running.
        if self.hangover_count > next.hangover_frames {
            self.hangover_count = next.hangover_frames;
        }
    }

    /// Feeds a chunk and hands `each` the result of every frame it completes.
    pub fn push(&mut self, chunk: &[f32], mut each: impl FnMut(&FrameResult)) {
        for &sample in chunk {
            self.frame[self.filled] = sample;
            self.filled += 1;
            if self.filled == self.frame_size {
                self.filled = 0;
                let result = self.process_frame();
                each(&result);
            }
        }
    }

    /// Advances the state machine by the frame now held.
    fn process_frame(&mut self) -> FrameResult {
        let c = self.config;
        let frame = &self.frame;
        let mean_square = frame_mean_square(frame);
        let dbfs = mean_square_to_dbfs(mean_square);
        let rms = mean_square.max(SILENCE_FLOOR * SILENCE_FLOOR).sqrt();
        let peak = frame_peak_abs(frame);
        let crest_db = 20.0 * (peak / rms).max(1.0).log10();
        let warming = self.frames_seen < c.warmup_frames;
        if warming {
            self.frames_seen += 1;
        }

        // Digital silence teaches the floor nothing.
        let informative = dbfs > c.tracking_floor_db;

        let held = self.speaking || self.attack_count > 0;
        if informative {
            let delta = (dbfs - self.smoothed_db).abs();
            self.smoothed_db += (dbfs - self.smoothed_db) * 0.12;
            self.modulation_db += (delta - self.modulation_db) * 0.08;
            if held && self.modulation_db <= c.stationary_delta_db {
                self.stationary_frames += 1;
            } else {
                self.stationary_frames = 0;
            }
        } else {
            self.stationary_frames = 0;
        }

        if !informative {
            // Leave the floor where it is.
        } else if warming {
            self.noise_floor_db += (dbfs - self.noise_floor_db) * c.noise_warmup_alpha;
        } else if dbfs < self.noise_floor_db {
            self.noise_floor_db += (dbfs - self.noise_floor_db) * c.noise_down_alpha;
        } else {
            let alpha = if self.stationary_frames >= c.stationary_after_frames {
                c.noise_up_alpha_stationary
            } else if held {
                c.noise_up_alpha_active
            } else {
                c.noise_up_alpha
            };
            self.noise_floor_db += (dbfs - self.noise_floor_db) * alpha;
        }
        self.noise_floor_db = clamp(
            self.noise_floor_db,
            c.noise_floor_min_db,
            c.noise_floor_max_db,
        );

        let snr_db = dbfs - self.noise_floor_db;
        let threshold = if self.speaking {
            c.snr_off_db
        } else {
            c.snr_on_db
        };
        let energy_active = !warming && dbfs > c.absolute_floor_db && snr_db >= threshold;

        // A sudden rise with a high crest is a mechanical hit, not a voice.
        let transient = !warming
            && dbfs > c.absolute_floor_db
            && dbfs - self.previous_dbfs >= c.transient_rise_db
            && crest_db >= c.transient_crest_db;
        let quiet_before_frame = self.quiet_frames;
        if energy_active && !transient {
            self.quiet_frames = 0;
        } else {
            self.quiet_frames += 1;
        }

        if transient {
            self.transient_block_count = self.transient_block_count.max(c.transient_block_frames);
            self.attack_count = 0;
            if self.speaking && quiet_before_frame >= c.transient_release_quiet_frames {
                self.speaking = false;
                self.hangover_count = 0;
            }
        }

        let transient_blocked = self.transient_block_count > 0;
        if transient_blocked {
            self.transient_block_count -= 1;
        }
        let active = energy_active && !transient_blocked;
        self.previous_dbfs = dbfs;

        self.voicing.push(&self.frame);
        let voicing_wanted = c.voicing_on > 0.0 && (energy_active || self.speaking);
        let voicing = if voicing_wanted {
            self.voicing.peak()
        } else {
            0.0
        };
        let voiced = energy_active && !transient && voicing >= c.voicing_on;
        if voiced {
            self.voiced_hold = c.voiced_hold_frames;
            self.frames_since_voiced = 0;
        } else {
            if self.voiced_hold > 0 {
                self.voiced_hold -= 1;
            }
            self.frames_since_voiced += 1;
        }

        if active {
            self.hangover_count = c.hangover_frames;
            if !self.speaking {
                // Capped, so a long voiceless run waits at the brink.
                self.attack_count = (self.attack_count + 1).min(c.attack_frames);
                if self.attack_count >= c.attack_frames
                    && (c.voicing_on <= 0.0 || self.voiced_hold > 0)
                {
                    self.speaking = true;
                    self.attack_count = 0;
                }
            }
        } else {
            self.attack_count = 0;
            if self.speaking {
                self.hangover_count -= 1;
                if self.hangover_count <= 0 {
                    self.speaking = false;
                }
            }
        }
        // Loud but voiceless for too long: the sentence has ended.
        if self.speaking && c.voicing_on > 0.0 && self.frames_since_voiced > c.max_unvoiced_frames {
            self.speaking = false;
            self.hangover_count = 0;
        }

        let target = clamp(
            (dbfs - c.level_min_db) / (c.level_max_db - c.level_min_db),
            0.0,
            1.0,
        );
        let alpha = if target > self.level {
            c.level_attack
        } else {
            c.level_release
        };
        self.level += (target - self.level) * alpha;

        FrameResult {
            speaking: self.speaking,
            level: self.level,
            dbfs,
            peak,
            voiced,
        }
    }
}

fn round1(value: f64) -> f64 {
    js_round(value * 10.0) / 10.0
}

fn round2(value: f64) -> f64 {
    js_round(value * 100.0) / 100.0
}

/// `sensitivityToThresholds`: 0 is only clear speech above the room, 100 a
/// whisper.
pub(super) fn sensitivity_to_thresholds(sensitivity: f64) -> Thresholds {
    let value = if sensitivity.is_finite() {
        clamp(sensitivity, 0.0, 100.0)
    } else {
        50.0
    };
    let t = value / 100.0;
    let snr_on_db = round1(14.0 - t * 11.0);
    Thresholds {
        snr_on_db,
        snr_off_db: round1(1.5f64.max(snr_on_db - (3.0 + t * 2.0))),
        hangover_frames: js_round(25.0 + t * 20.0) as i64,
        absolute_floor_db: round1(-45.0 - t * 23.0),
        voicing_on: round2(if t <= 0.7 {
            0.6
        } else {
            0.6 * (1.0 - (t - 0.7) / 0.3)
        })
        .max(0.0),
    }
}
