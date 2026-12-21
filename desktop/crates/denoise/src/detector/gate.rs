//! The input gate (gate.ts): a sample-accurate gain follower behind a
//! lookahead delay, so that opening on a confirmed vowel reaches back to the
//! consonant before it.

/// `GATE_DEFAULTS`: 80 ms lookahead, 6 ms attack, 90 ms release, fully shut.
const LOOKAHEAD_MS: f64 = 80.0;
const ATTACK_MS: f64 = 6.0;
const RELEASE_MS: f64 = 90.0;
const CLOSED_GAIN: f64 = 0.0;

fn coefficient_for(ms: f64, sample_rate: f64) -> f64 {
    let samples = (ms.max(0.0) * sample_rate) / 1000.0;
    if samples < 1.0 {
        return 1.0;
    }
    1.0 - (-1.0 / samples).exp()
}

pub(super) struct Gate {
    gain: f64,
    open: bool,
    buffer: Vec<f32>,
    position: usize,
    attack: f64,
    release: f64,
}

impl Gate {
    pub fn new(sample_rate: f64) -> Self {
        let delay = super::js_round((LOOKAHEAD_MS.max(0.0) * sample_rate) / 1000.0).max(0.0);
        Self {
            gain: CLOSED_GAIN,
            open: false,
            buffer: vec![0.0; (delay as usize).max(1)],
            position: 0,
            attack: coefficient_for(ATTACK_MS, sample_rate),
            release: coefficient_for(RELEASE_MS, sample_rate),
        }
    }

    /// The gain the follower is heading towards now.
    fn target(&self) -> f64 {
        if self.open { 1.0 } else { CLOSED_GAIN }
    }

    pub fn set_open(&mut self, open: bool) {
        self.open = open;
    }

    pub fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.position = 0;
        self.gain = self.target();
    }

    /// Delays `input` by the lookahead into `output`, under the gain.
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) {
        let target = self.target();
        let coefficient = if target > self.gain {
            self.attack
        } else {
            self.release
        };
        let mut gain = self.gain;
        let size = self.buffer.len();
        let mut position = self.position;
        for (&x, y) in input.iter().zip(output.iter_mut()) {
            let delayed = self.buffer[position];
            self.buffer[position] = x;
            position += 1;
            if position == size {
                position = 0;
            }
            gain += (target - gain) * coefficient;
            *y = (f64::from(delayed) * gain) as f32;
        }
        self.position = position;
        // Snap once the ramp is inaudibly close, so a shut gate is silent.
        self.gain = if (target - gain).abs() < 1e-4 {
            target
        } else {
            gain
        };
    }
}
