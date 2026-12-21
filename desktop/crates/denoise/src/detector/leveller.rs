//! Automatic volume that learns from vowels and nothing else (leveller.ts):
//! it steers voiced frames towards -20 dBFS a few decibels a second, and a
//! peak guard pulls the gain down before a loud sample leaves the gate.

use super::FrameResult;

/// `LEVELLER_DEFAULTS`, unchanged.
const TARGET_DB: f64 = -20.0;
const MAX_BOOST_DB: f64 = 18.0;
const MAX_CUT_DB: f64 = 6.0;
const LEVEL_ALPHA: f64 = 0.05;
const RISE_DB_PER_SECOND: f64 = 6.0;
const FALL_DB_PER_SECOND: f64 = 40.0;
const PEAK_CEILING: f64 = 0.95;
const MIN_VOICED_FRAMES: u64 = 10;

pub(super) struct Leveller {
    gain: f64,
    target_gain: f64,
    speech_db: Option<f64>,
    voiced_frames: u64,
    rise: f64,
    fall: f64,
    /// The most the peak guard may cut: the cut limit, as a gain.
    min_gain: f64,
}

impl Leveller {
    pub fn new(sample_rate: f64) -> Self {
        let mut leveller = Self {
            gain: 1.0,
            target_gain: 1.0,
            speech_db: None,
            voiced_frames: 0,
            rise: 10f64.powf(RISE_DB_PER_SECOND.max(0.0) / 20.0 / sample_rate),
            fall: 10f64.powf(-FALL_DB_PER_SECOND.max(0.0) / 20.0 / sample_rate),
            min_gain: 10f64.powf(-MAX_CUT_DB.max(0.0) / 20.0),
        };
        leveller.reset();
        leveller
    }

    pub fn reset(&mut self) {
        self.gain = 1.0;
        self.target_gain = 1.0;
        self.speech_db = None;
        self.voiced_frames = 0;
    }

    /// Learns from one detector frame.
    pub fn observe(&mut self, result: &FrameResult) {
        if result.voiced {
            self.voiced_frames += 1;
            let speech = match self.speech_db {
                None => result.dbfs,
                Some(db) => db + (result.dbfs - db) * LEVEL_ALPHA,
            };
            self.speech_db = Some(speech);
            if self.voiced_frames >= MIN_VOICED_FRAMES {
                let wanted = super::clamp(TARGET_DB - speech, -MAX_CUT_DB, MAX_BOOST_DB);
                self.target_gain = 10f64.powf(wanted / 20.0);
            }
        }
        // The frame just analysed is still in the gate's delay line, so
        // pulling the gain down now lands before its loudest sample plays.
        if result.peak > 0.0 {
            let ceiling = self.min_gain.max(PEAK_CEILING / result.peak);
            if self.gain > ceiling {
                self.gain = ceiling;
            }
        }
    }

    /// Applies the gain in place, ramping it towards its target.
    pub fn process(&mut self, samples: &mut [f32]) {
        let target = self.target_gain;
        let mut gain = self.gain;
        for sample in samples {
            if gain < target {
                gain *= self.rise;
                if gain > target {
                    gain = target;
                }
            } else if gain > target {
                gain *= self.fall;
                if gain < target {
                    gain = target;
                }
            }
            *sample = (f64::from(*sample) * gain) as f32;
        }
        self.gain = gain;
    }
}
