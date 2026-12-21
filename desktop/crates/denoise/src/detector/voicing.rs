//! How periodic the last 30 ms were (voicing.ts): the peak normalised
//! autocorrelation over the pitch range, on an 8 kHz copy of the input.

/// Window energy under which periodicity is meaningless (about -95 dBFS).
const VOICING_SILENCE: f64 = 1e-9;
const ANALYSIS_RATE: f64 = 8000.0;
const WINDOW_MS: f64 = 30.0;
const MIN_PITCH_HZ: f64 = 60.0;
const MAX_PITCH_HZ: f64 = 400.0;
const LOWPASS_HZ: f64 = 3200.0;

/// Second-order section in transposed direct form II.
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    /// RBJ cookbook low-pass, normalised so the section applies directly.
    fn lowpass(sample_rate: f64, cutoff: f64, q: f64) -> Self {
        let w0 = (2.0 * std::f64::consts::PI * cutoff) / sample_rate;
        let cos = w0.cos();
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: (1.0 - cos) / 2.0 / a0,
            b1: (1.0 - cos) / a0,
            b2: (1.0 - cos) / 2.0 / a0,
            a1: (-2.0 * cos) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

pub(super) struct Voicing {
    decimation: usize,
    window: usize,
    lag_min: usize,
    lag_max: usize,
    size: usize,
    ring: Vec<f32>,
    linear: Vec<f32>,
    prefix: Vec<f64>,
    stages: [Biquad; 2],
    position: usize,
    filled: usize,
    phase: usize,
}

impl Voicing {
    pub fn new(sample_rate: f64) -> Self {
        let decimation = super::js_round(sample_rate / ANALYSIS_RATE).max(1.0) as usize;
        let rate = sample_rate / decimation as f64;
        let window = super::js_round((rate * WINDOW_MS) / 1000.0).max(8.0) as usize;
        let lag_min = super::js_round(rate / MAX_PITCH_HZ).max(1.0) as usize;
        let lag_max = super::js_round(rate / MIN_PITCH_HZ).max(lag_min as f64 + 1.0) as usize;
        let size = window + lag_max;
        let cutoff = LOWPASS_HZ.min(rate * 0.45);
        let mut voicing = Self {
            decimation,
            window,
            lag_min,
            lag_max,
            size,
            ring: vec![0.0; size],
            linear: vec![0.0; size],
            prefix: vec![0.0; size + 1],
            // Fourth-order Butterworth as two sections.
            stages: [
                Biquad::lowpass(sample_rate, cutoff, 0.5412),
                Biquad::lowpass(sample_rate, cutoff, 1.3066),
            ],
            position: 0,
            filled: 0,
            phase: 0,
        };
        voicing.reset();
        voicing
    }

    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.position = 0;
        self.filled = 0;
        self.phase = 0;
        for stage in &mut self.stages {
            stage.reset();
        }
    }

    /// Filters and decimates one chunk into the history.
    pub fn push(&mut self, frame: &[f32]) {
        for &sample in frame {
            let sample = f64::from(sample);
            let sample = if sample.is_finite() {
                sample.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            let [first, second] = &mut self.stages;
            let filtered = second.process(first.process(sample));
            if self.phase == 0 {
                self.ring[self.position] = filtered as f32;
                self.position += 1;
                if self.position == self.size {
                    self.position = 0;
                }
                if self.filled < self.size {
                    self.filled += 1;
                }
            }
            self.phase += 1;
            if self.phase == self.decimation {
                self.phase = 0;
            }
        }
    }

    /// Peak normalised autocorrelation of the newest window against its own
    /// past over the pitch lags, 0..1; 0 until the history is full or when
    /// the window is silent.
    pub fn peak(&mut self) -> f64 {
        if self.filled < self.size {
            return 0.0;
        }
        let size = self.size;
        // Unroll the ring oldest-first so every window is a contiguous slice.
        let mut position = self.position;
        for slot in &mut self.linear {
            *slot = self.ring[position];
            position += 1;
            if position == size {
                position = 0;
            }
        }
        let x = &self.linear;
        let prefix = &mut self.prefix;
        prefix[0] = 0.0;
        for (i, &value) in x.iter().enumerate() {
            let value = f64::from(value);
            prefix[i + 1] = prefix[i] + value * value;
        }
        let window = self.window;
        let start = size - window;
        let energy = prefix[size] - prefix[start];
        if energy < VOICING_SILENCE {
            return 0.0;
        }
        let mut best = 0.0;
        for lag in self.lag_min..=self.lag_max {
            let from = start - lag;
            let lagged = prefix[size - lag] - prefix[from];
            if lagged < VOICING_SILENCE {
                continue;
            }
            let mut dot = 0.0;
            for (&a, &b) in x[start..].iter().zip(&x[from..from + window]) {
                dot += f64::from(a) * f64::from(b);
            }
            let r = dot / (energy * lagged).sqrt();
            if r > best {
                best = r;
            }
        }
        if best > 1.0 { 1.0 } else { best }
    }
}
