//! Time-scale steps for the jitter buffer, after NetEq's accelerate and
//! preemptive expand. A 20 ms frame of voice loses or gains one pitch
//! period, found by correlation, and a quiet frame 10 ms, each joined by a
//! crossfade over the part taken out or repeated. The buffer drains or
//! fills that way without a gap, a click or a change of pitch. A voiced
//! frame that does not repeat itself closely enough is left alone. In stereo
//! the period is that of both sides together, which change in step.

use super::{FRAME, Sample};

/// The shortest and longest periods tried: 2.5 and 10 ms.
const SHORTEST: usize = 120;
const LONGEST: usize = FRAME / 2;
/// How closely a voiced frame must repeat itself to be cut or stretched.
const ALIKE: f32 = 0.9;
/// What a quiet frame loses or gains: 10 ms.
const QUIET: usize = FRAME / 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::voice) enum Step {
    Shorten,
    Lengthen,
}

/// Appends `frame` to `out` one period shorter or longer, or 10 ms if
/// `quiet`. Returns how many samples it took out or added; 0 when the frame
/// went in unchanged.
pub(in crate::voice) fn stretch<S: Sample>(
    frame: &[S; FRAME],
    quiet: bool,
    step: Step,
    out: &mut impl Extend<S>,
) -> usize {
    let lag = if quiet {
        QUIET
    } else {
        match period(&frame.map(S::mean)) {
            (lag, likeness) if likeness >= ALIKE => lag,
            _ => {
                out.extend(frame.iter().copied());
                return 0;
            }
        }
    };
    let fade = |i: usize, from: S, to: S| {
        let part = (i as f32 + 0.5) / lag as f32;
        from.with(to, |from, to| from + (to - from) * part)
    };
    match step {
        // One period crossfades into the next, which is then skipped.
        Step::Shorten => {
            out.extend((0..lag).map(|i| fade(i, frame[i], frame[i + lag])));
            out.extend(frame[2 * lag..].iter().copied());
        }
        // The second period crossfades back into the first, which repeats.
        Step::Lengthen => {
            out.extend(frame[..lag].iter().copied());
            out.extend((0..lag).map(|i| fade(i, frame[i + lag], frame[i])));
            out.extend(frame[lag..].iter().copied());
        }
    }
    lag
}

/// The lag between `SHORTEST` and `LONGEST` at which the frame repeats
/// itself best, and how closely, as a normalised correlation. The search
/// runs at a quarter of the rate and is refined at the full one.
fn period(frame: &[f32; FRAME]) -> (usize, f32) {
    let mut coarse = [0f32; FRAME / 4];
    for (c, chunk) in coarse.iter_mut().zip(frame.as_chunks::<4>().0) {
        *c = chunk.iter().sum::<f32>() / 4.;
    }
    let best = |signal: &[f32], lags: std::ops::RangeInclusive<usize>, length: usize| {
        lags.map(|lag| (lag, likeness(&signal[..length], &signal[lag..lag + length])))
            .fold((0, f32::MIN), |a, b| if b.1 > a.1 { b } else { a })
    };
    let (rough, _) = best(&coarse, SHORTEST / 4..=LONGEST / 4, FRAME / 4 - LONGEST / 4);
    let low = (rough * 4).saturating_sub(3).max(SHORTEST);
    let high = (rough * 4 + 3).min(LONGEST);
    best(frame, low..=high, FRAME - LONGEST)
}

fn likeness(a: &[f32], b: &[f32]) -> f32 {
    let (mut ab, mut aa, mut bb) = (0f32, 0f32, 0f32);
    for (x, y) in a.iter().zip(b) {
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    if aa <= f32::MIN_POSITIVE || bb <= f32::MIN_POSITIVE {
        0.
    } else {
        ab / (aa * bb).sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voiced(pitch: f32, phase: usize) -> [f32; FRAME] {
        std::array::from_fn(|i| {
            let t = (i + phase) as f32 / 48_000.;
            let w = 2. * std::f32::consts::PI * pitch * t;
            0.4 * w.sin() + 0.2 * (2. * w).sin() + 0.1 * (3. * w + 0.4).sin()
        })
    }

    #[test]
    fn a_voiced_frame_loses_or_gains_whole_periods_smoothly() {
        for pitch in [100., 160., 250., 380.] {
            let frame = voiced(pitch, 0);
            let (lag, likeness) = period(&frame);
            let true_period = 48_000. / pitch;
            // The lag is a whole number of periods.
            let periods = lag as f32 / true_period;
            assert!((periods - periods.round()).abs() < 0.03 && likeness > 0.99);
            for step in [Step::Shorten, Step::Lengthen] {
                let mut out = Vec::new();
                let changed = stretch(&frame, false, step, &mut out);
                assert_eq!(changed, lag);
                let expected = match step {
                    Step::Shorten => FRAME - lag,
                    Step::Lengthen => FRAME + lag,
                };
                assert_eq!(out.len(), expected);
                // No step inside it, nor where the next frame joins, is
                // steeper than the voice itself.
                let next = voiced(pitch, FRAME);
                let jumps = out
                    .windows(2)
                    .chain(std::iter::once(&[out[out.len() - 1], next[0]][..]))
                    .map(|w| (w[1] - w[0]).abs())
                    .fold(0., f32::max);
                let steepest = 0.7 * 2. * std::f32::consts::PI * pitch * 3. / 48_000.;
                assert!(jumps <= steepest * 1.1, "{pitch} Hz {step:?} jump {jumps}");
            }
        }
    }

    #[test]
    fn both_sides_change_in_step_and_keep_apart() {
        // The left louder than the right, on one pitch.
        let mono = voiced(160., 0);
        let frame = mono.map(|x| [x, 0.25 * x]);
        for step in [Step::Shorten, Step::Lengthen] {
            let (mut alone, mut out) = (Vec::new(), Vec::new());
            let lag = stretch(&mono, false, step, &mut alone);
            assert_eq!(stretch(&frame, false, step, &mut out), lag);
            assert!(lag > 0 && out.len() == alone.len());
            let near = |a: f32, b: f32| (a - b).abs() < 1e-5;
            let kept = |([l, r], x): (&[f32; 2], &f32)| near(*l, *x) && near(*r, 0.25 * x);
            assert!(out.iter().zip(&alone).all(kept));
        }
    }

    #[test]
    fn noise_that_does_not_repeat_stays_unless_quiet() {
        let mut seed = 1u32;
        let noise: [f32; FRAME] = std::array::from_fn(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32 - 0.5
        });
        let mut out = Vec::new();
        assert_eq!(stretch(&noise, false, Step::Shorten, &mut out), 0);
        assert_eq!(out, noise);
        out.clear();
        assert_eq!(stretch(&noise, true, Step::Shorten, &mut out), QUIET);
        assert_eq!(out.len(), FRAME - QUIET);
        out.clear();
        assert_eq!(stretch(&[0.; FRAME], false, Step::Lengthen, &mut out), 0);
    }
}
