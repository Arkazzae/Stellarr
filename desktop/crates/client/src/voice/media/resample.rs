//! Band-limited sample rate conversion for devices that do not run at
//! 48 kHz. A Kaiser-windowed sinc is tabulated at 512 phases between two
//! input samples and interpolated between neighbouring phases, so any pair
//! of rates works. The filter keeps its own history and works sample by
//! sample, so the output is the same however the input is cut into blocks,
//! and nothing is allocated after it is built: a device callback can run it.

/// Phases tabulated between two input samples.
const PHASES: usize = 512;
/// Zero crossings of the sinc on each side, counted at the lower rate.
const ZEROS: f64 = 24.;
/// The cutoff as a share of the lower rate's Nyquist frequency. With the
/// window below the passband is flat to about 0.8 of Nyquist (18 kHz at
/// 44.1 kHz) and everything past Nyquist is at least 80 dB down.
const ROLLOFF: f64 = 0.92;
/// The Kaiser window's shape.
const BETA: f64 = 8.6;
/// One input sample in the 32.32 fixed point the position is kept in.
const ONE: i64 = 1 << 32;

pub(in crate::voice) struct Resampler {
    /// Input samples per output sample, in 32.32 fixed point.
    step: i64,
    /// The next output's time, in 32.32 fixed point, from the input sample
    /// that brings its last tap.
    at: i64,
    /// Taps per output sample, an even number.
    taps: usize,
    /// `PHASES + 1` rows of `taps` weights; row `p` is for an output
    /// `p / PHASES` of a sample past its centre.
    table: Box<[f32]>,
    /// The last `taps` input samples, stored twice so the newest `taps`
    /// always sit side by side.
    ring: Box<[f32]>,
    head: usize,
    /// Both rates are the same: samples pass untouched.
    same: bool,
    from: u32,
    to: u32,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        let (from, to) = (from.max(1), to.max(1));
        // Downsampling lowers the cutoff to the output's Nyquist and widens
        // the filter in input samples to match.
        let scale = (f64::from(to) / f64::from(from)).min(1.);
        let cutoff = 0.5 * scale * ROLLOFF;
        let half = (ZEROS / (2. * cutoff)).ceil() as usize;
        let taps = 2 * half;
        let mut table = vec![0f32; (PHASES + 1) * taps].into_boxed_slice();
        let norm = bessel_i0(BETA);
        for (p, row) in table.chunks_exact_mut(taps).enumerate() {
            let frac = p as f64 / PHASES as f64;
            let mut weights = vec![0f64; taps];
            let mut sum = 0.;
            for (j, w) in weights.iter_mut().enumerate() {
                // Distance from the output to input sample `j` of the window.
                let u = frac + half as f64 - 1. - j as f64;
                let edge = u / half as f64;
                let window = if edge.abs() >= 1. {
                    0.
                } else {
                    bessel_i0(BETA * (1. - edge * edge).sqrt()) / norm
                };
                *w = 2. * cutoff * sinc(2. * cutoff * u) * window;
                sum += *w;
            }
            // Every phase passes a constant level untouched.
            for (out, w) in row.iter_mut().zip(weights.iter()) {
                *out = (w / sum) as f32;
            }
        }
        Self {
            step: ((i128::from(from) << 32) / i128::from(to)) as i64,
            at: half as i64 * ONE,
            taps,
            table,
            ring: vec![0.; 2 * taps].into_boxed_slice(),
            head: 0,
            same: from == to,
            from,
            to,
        }
    }
    /// How far the output lags the input, in output samples: what the echo
    /// canceller's reference must allow for.
    pub fn delay(&self) -> f64 {
        if self.same {
            0.
        } else {
            (self.taps / 2) as f64 * f64::from(self.to) / f64::from(self.from)
        }
    }
    /// Converts `input`, handing each output sample to `out` in order.
    pub fn process(&mut self, input: &[f32], mut out: impl FnMut(f32)) {
        if self.same {
            input.iter().for_each(|&x| out(x));
            return;
        }
        let taps = self.taps;
        for &x in input {
            self.ring[self.head] = x;
            self.ring[self.head + taps] = x;
            self.head = (self.head + 1) % taps;
            // The newest `taps` samples, oldest first.
            let window = &self.ring[self.head..self.head + taps];
            while self.at < ONE {
                // Below one sample, so the product fits easily.
                let scaled = self.at as u64 * PHASES as u64;
                let p = (scaled >> 32) as usize;
                let q = (scaled & 0xffff_ffff) as f32 / 4_294_967_296.;
                let row = |p: usize| &self.table[p * taps..(p + 1) * taps];
                let a = dot(row(p), window);
                let b = dot(row(p + 1), window);
                out(a + (b - a) * q);
                self.at += self.step;
            }
            self.at -= ONE;
        }
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.
    } else {
        let px = std::f64::consts::PI * x;
        px.sin() / px
    }
}

/// The zeroth-order modified Bessel function of the first kind.
fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, half) = (1., 1., x / 2.);
    for k in 1..64 {
        term *= (half / k as f64) * (half / k as f64);
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The amplitude of `f` Hz in `signal` and what is left once that tone
    /// is taken out, both as RMS, by a least-squares fit.
    fn tone(signal: &[f32], rate: u32, f: f64) -> (f64, f64) {
        let w = 2. * std::f64::consts::PI * f / f64::from(rate);
        let (mut ss, mut cc, mut sc, mut xs, mut xc) = (0., 0., 0., 0., 0.);
        for (n, &x) in signal.iter().enumerate() {
            let (s, c) = (w * n as f64).sin_cos();
            ss += s * s;
            cc += c * c;
            sc += s * c;
            xs += f64::from(x) * s;
            xc += f64::from(x) * c;
        }
        let det = ss * cc - sc * sc;
        let (a, b) = ((xs * cc - xc * sc) / det, (xc * ss - xs * sc) / det);
        let mut residual = 0.;
        for (n, &x) in signal.iter().enumerate() {
            let (s, c) = (w * n as f64).sin_cos();
            residual += (f64::from(x) - a * s - b * c).powi(2);
        }
        let len = signal.len() as f64;
        (((a * a + b * b) / 2.).sqrt(), (residual / len).sqrt())
    }

    fn sine(rate: u32, f: f64, seconds: f64) -> Vec<f32> {
        let w = 2. * std::f64::consts::PI * f / f64::from(rate);
        (0..(f64::from(rate) * seconds) as usize)
            .map(|n| (0.5 * (w * n as f64).sin()) as f32)
            .collect()
    }

    fn convert(from: u32, to: u32, input: &[f32]) -> Vec<f32> {
        let mut r = Resampler::new(from, to);
        let mut out = Vec::new();
        r.process(input, |y| out.push(y));
        // The filter's own delay and settling are not part of the response.
        let skip = r.delay() as usize + r.taps;
        out.split_off(skip.min(out.len()))
    }

    fn db(x: f64) -> f64 {
        20. * x.log10()
    }

    #[test]
    fn the_passband_is_flat_and_clean_at_every_device_rate() {
        for (from, to) in [
            (44_100, 48_000),
            (48_000, 44_100),
            (16_000, 48_000),
            (48_000, 16_000),
            (96_000, 48_000),
            (48_000, 96_000),
            (22_050, 48_000),
            (47_999, 48_000),
        ] {
            let nyquist = f64::from(from.min(to)) / 2.;
            for f in [100., 1_000., 0.35 * nyquist, 0.7 * nyquist] {
                let out = convert(from, to, &sine(from, f, 0.4));
                let (amplitude, residual) = tone(&out, to, f);
                let gain = db(amplitude / (0.5 / 2f64.sqrt()));
                assert!(gain.abs() < 0.05, "{from}->{to} {f} Hz gain {gain:.3} dB");
                // Images, aliases and interpolation noise left over.
                let floor = db(residual / amplitude);
                assert!(floor < -70., "{from}->{to} {f} Hz floor {floor:.1} dB");
            }
        }
    }

    #[test]
    fn nothing_above_the_lower_nyquist_comes_through() {
        for (from, to) in [(48_000, 44_100), (48_000, 16_000), (96_000, 48_000)] {
            let nyquist = f64::from(to) / 2.;
            // Only tones the input can carry: above its Nyquist a tone is
            // already folded into the band.
            let tones = [1.05 * nyquist, 1.3 * nyquist, 0.95 * f64::from(from) / 2.];
            for f in tones.into_iter().filter(|f| *f < f64::from(from) / 2.) {
                let out = convert(from, to, &sine(from, f, 0.4));
                let rms = (out.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>()
                    / out.len() as f64)
                    .sqrt();
                let level = db(rms / (0.5 / 2f64.sqrt()));
                assert!(level < -75., "{from}->{to} {f} Hz leaks {level:.1} dB");
            }
        }
    }

    #[test]
    fn blocks_of_any_size_give_the_same_samples() {
        let input = sine(44_100, 997., 0.2);
        let whole = {
            let mut r = Resampler::new(44_100, 48_000);
            let mut out = Vec::new();
            r.process(&input, |y| out.push(y));
            out
        };
        let mut r = Resampler::new(44_100, 48_000);
        let mut out = Vec::new();
        let mut rest = &input[..];
        for size in [1, 7, 480, 1, 1023, 2, 4096].into_iter().cycle() {
            if rest.is_empty() {
                break;
            }
            let (block, tail) = rest.split_at(size.min(rest.len()));
            r.process(block, |y| out.push(y));
            rest = tail;
        }
        assert!(whole.len() == out.len() && whole.iter().zip(&out).all(|(a, b)| a == b));
        // The count follows the ratio, less what the filter still holds.
        let expected = input.len() as f64 * 48_000. / 44_100.;
        assert!((out.len() as f64 - (expected - r.delay())).abs() <= 2.);
    }

    #[test]
    fn the_same_rate_passes_samples_untouched() {
        let input = sine(48_000, 440., 0.05);
        let mut r = Resampler::new(48_000, 48_000);
        let mut out = Vec::new();
        r.process(&input, |y| out.push(y));
        assert_eq!(out, input);
        assert_eq!(r.delay(), 0.);
    }
}
