//! The waveform of a sound file, measured from the file, as the web's
//! `peaks.ts`. The server decodes nothing, so the shape is measured here or
//! not drawn at all: until then the bars are a flat placeholder that does
//! not pass for a measurement.

/// How many bars a waveform has.
pub const BAR_COUNT: usize = 56;
/// The placeholder's height, flat and quiet on purpose.
pub const PLACEHOLDER: f32 = 0.22;

/// Samples a bucket holds, a millisecond. A bar spans whole buckets and
/// parts of two, so a long file is measured without keeping its samples:
/// 25 MiB of compressed sound is at most a few megabytes of buckets.
const BUCKET: usize = 48;

/// Energy of a sound in fixed slices, gathered as it decodes.
#[derive(Default)]
pub struct Meter {
    squares: Vec<f64>,
    current: f64,
    filled: usize,
    total: usize,
}

impl Meter {
    pub fn push(&mut self, samples: &[f32]) {
        for s in samples {
            self.current += f64::from(*s) * f64::from(*s);
            self.filled += 1;
            if self.filled == BUCKET {
                self.squares.push(self.current);
                (self.current, self.filled) = (0., 0);
            }
        }
        self.total += samples.len();
    }
    /// Samples measured.
    pub fn len(&self) -> usize {
        self.total
    }
    pub fn is_empty(&self) -> bool {
        self.total == 0
    }
    /// The web's `peaksFrom`: each bar the RMS of its slice, scaled so the
    /// loudest is 1. RMS draws what the ear calls loudness, where a peak
    /// detector would draw one door slam as a spike over a flat line.
    pub fn peaks(&self, bars: usize) -> Vec<f32> {
        let size = self.total / bars.max(1);
        if size < 1 {
            return vec![0.; bars];
        }
        let mut sums = Vec::with_capacity(self.squares.len() + 1);
        sums.push(0.);
        for square in &self.squares {
            sums.push(sums.last().copied().unwrap_or(0.) + square);
        }
        // Sum of squares before sample `i`, a part of a bucket counted in
        // proportion.
        let before = |i: usize| -> f64 {
            let (whole, part) = (i / BUCKET, i % BUCKET);
            if whole < self.squares.len() {
                sums[whole] + self.squares[whole] * part as f64 / BUCKET as f64
            } else {
                sums[self.squares.len()] + self.current * part as f64 / self.filled.max(1) as f64
            }
        };
        let levels: Vec<f64> = (0..bars)
            .map(|bar| {
                let energy = (before((bar + 1) * size) - before(bar * size)).max(0.);
                (energy / size as f64).sqrt()
            })
            .collect();
        let loudest = levels.iter().copied().fold(0., f64::max);
        levels
            .iter()
            .map(|l| (if loudest == 0. { *l } else { l / loudest }) as f32)
            .collect()
    }
}

/// The web's reduction over samples already in memory.
pub fn peaks_from(samples: &[f32], bars: usize) -> Vec<f32> {
    let mut meter = Meter::default();
    meter.push(samples);
    meter.peaks(bars)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The web's own arithmetic, sample by sample.
    fn exact(channel: &[f32], bars: usize) -> Vec<f32> {
        let size = channel.len() / bars;
        let levels: Vec<f64> = (0..bars)
            .map(|bar| {
                let sum: f64 = channel[bar * size..(bar + 1) * size]
                    .iter()
                    .map(|s| f64::from(*s) * f64::from(*s))
                    .sum();
                (sum / size as f64).sqrt()
            })
            .collect();
        let loudest = levels.iter().copied().fold(0., f64::max);
        levels.iter().map(|l| (l / loudest) as f32).collect()
    }

    #[test]
    fn bars_are_the_rms_of_their_slice_against_the_loudest() {
        // A quiet half and a loud half: the loud bars reach 1.
        let samples: Vec<f32> = (0..48_000)
            .map(|i| if i < 24_000 { 0.1 } else { 0.4 })
            .collect();
        let bars = peaks_from(&samples, BAR_COUNT);
        assert_eq!(bars.len(), BAR_COUNT);
        assert!((bars[0] - 0.25).abs() < 1e-3);
        assert!((bars[BAR_COUNT - 1] - 1.).abs() < 1e-6);
        // Uneven content matches the web's per-sample sums closely.
        let wave: Vec<f32> = (0..100_003)
            .map(|i| ((i as f32) * 0.001).sin() * (i % 7) as f32 / 7.)
            .collect();
        for (a, b) in peaks_from(&wave, BAR_COUNT)
            .iter()
            .zip(exact(&wave, BAR_COUNT))
        {
            assert!((a - b).abs() < 0.02, "{a} against {b}");
        }
    }

    #[test]
    fn silence_and_short_files_stay_flat() {
        assert!(peaks_from(&[0.; 4800], BAR_COUNT).iter().all(|b| *b == 0.));
        assert_eq!(peaks_from(&[0.5; 10], BAR_COUNT), vec![0.; BAR_COUNT]);
        let mut meter = Meter::default();
        meter.push(&[0.5; 30]);
        meter.push(&[0.5; 30]);
        assert_eq!(meter.len(), 60);
    }
}
