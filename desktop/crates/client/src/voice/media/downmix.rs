//! One channel from a device that records several. The web asks the
//! browser for `channelCount: 1` and takes its mix, the mean of the
//! channels, and so does this by default. A channel that stays far below
//! the loudest one for a while, such as the empty input beside the
//! microphone on a two-input interface, leaves the mix, so the voice keeps
//! its full level instead of half of it; it comes back as soon as it is
//! within reach of the loudest again. Levels and gains move sample by
//! sample, so the output does not depend on how the input is cut.

/// Mean-square smoothing per frame: a time constant of about 200 ms.
const SMOOTH: f32 = 1. / 9_600.;
/// Frames between two decisions about who is in the mix: 10 ms.
const DECIDE: u32 = 480;
/// Decisions a channel must stay quiet for before it leaves: 0.5 s.
const HOLD: u32 = 50;
/// Below the loudest by this much (as a power ratio, 30 dB) a channel leaves.
const LEAVE: f32 = 1e-3;
/// Within this much of the loudest (20 dB) it comes back.
const RETURN: f32 = 1e-2;
/// Below this (−60 dBFS) the loudest is not speaking, and nothing changes.
const FLOOR: f32 = 1e-6;
/// Gain change per frame: a switch fades over 10 ms.
const RAMP: f32 = 1. / 480.;

pub(in crate::voice) struct Downmix {
    channels: usize,
    level: Box<[f32]>,
    live: Box<[bool]>,
    quiet: Box<[u32]>,
    gain: Box<[f32]>,
    frame: u32,
}

impl Downmix {
    pub fn new(channels: usize) -> Self {
        let channels = channels.max(1);
        Self {
            channels,
            level: vec![0.; channels].into_boxed_slice(),
            live: vec![true; channels].into_boxed_slice(),
            quiet: vec![0; channels].into_boxed_slice(),
            gain: vec![1. / channels as f32; channels].into_boxed_slice(),
            frame: 0,
        }
    }
    /// Mixes interleaved frames down, handing each mono sample to `out`.
    pub fn process(&mut self, interleaved: &[f32], mut out: impl FnMut(f32)) {
        if self.channels == 1 {
            interleaved.iter().for_each(|&x| out(x));
            return;
        }
        let mut share = 1. / self.live.iter().filter(|l| **l).count() as f32;
        for frame in interleaved.chunks_exact(self.channels) {
            let mut sum = 0.;
            for (c, &x) in frame.iter().enumerate() {
                self.level[c] += (x * x - self.level[c]) * SMOOTH;
                let target = if self.live[c] { share } else { 0. };
                let g = &mut self.gain[c];
                *g += (target - *g).clamp(-RAMP, RAMP);
                sum += x * *g;
            }
            out(sum);
            self.frame += 1;
            if self.frame == DECIDE {
                self.frame = 0;
                self.decide();
                share = 1. / self.live.iter().filter(|l| **l).count() as f32;
            }
        }
    }
    fn decide(&mut self) {
        let loudest = self.level.iter().copied().fold(0., f32::max);
        if loudest < FLOOR {
            return;
        }
        let channels = self.level.iter().zip(self.live.iter_mut());
        for ((&level, live), quiet) in channels.zip(self.quiet.iter_mut()) {
            if level >= loudest * RETURN {
                (*live, *quiet) = (true, 0);
            } else if level < loudest * LEAVE && *live {
                *quiet += 1;
                *live = *quiet < HOLD;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(n: usize) -> f32 {
        let t = n as f32 / 48_000.;
        0.3 * (t * 2. * std::f32::consts::PI * 180.).sin()
            + 0.1 * (t * 2. * std::f32::consts::PI * 540.).sin()
    }

    fn mix(d: &mut Downmix, frames: impl Iterator<Item = Vec<f32>>) -> Vec<f32> {
        let mut out = Vec::new();
        for frame in frames {
            d.process(&frame, |y| out.push(y));
        }
        out
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn one_channel_passes_and_equal_channels_mix_to_themselves() {
        let mut mono = Downmix::new(1);
        let input: Vec<f32> = (0..960).map(voice).collect();
        assert_eq!(mix(&mut mono, std::iter::once(input.clone())), input);
        // A stereo microphone sends the same voice on both sides.
        let mut stereo = Downmix::new(2);
        let out = mix(&mut stereo, (0..48_000).map(|n| vec![voice(n), voice(n)]));
        assert!(
            out.iter()
                .enumerate()
                .all(|(n, y)| (y - voice(n)).abs() < 1e-5)
        );
    }

    #[test]
    fn a_microphone_on_the_second_input_keeps_its_full_level() {
        let mut d = Downmix::new(2);
        let out = mix(&mut d, (0..96_000).map(|n| vec![0., voice(n)]));
        let full = rms(&(0..4_800).map(voice).collect::<Vec<_>>());
        // At first the web's mean, half the voice; once the empty input has
        // stayed quiet, the voice alone.
        assert!((rms(&out[..4_800]) / full - 0.5).abs() < 0.02);
        assert!((rms(&out[91_200..]) / full - 1.).abs() < 0.01);
        // The switch fades in rather than jumping.
        let steps = out
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0., f32::max);
        assert!(steps < 0.05, "{steps}");
    }

    #[test]
    fn a_hissing_spare_input_leaves_and_a_second_voice_returns() {
        let mut d = Downmix::new(2);
        let hiss = |n: usize| 0.0005 * ((n * 7_919 % 1_000) as f32 / 500. - 1.);
        mix(&mut d, (0..48_000).map(|n| vec![voice(n), hiss(n)]));
        assert_eq!(&*d.live, [true, false]);
        // Someone speaks into the second input: it is mixed in at once.
        let out = mix(&mut d, (0..9_600).map(|n| vec![voice(n), voice(n + 7)]));
        assert_eq!(&*d.live, [true, true]);
        assert!(rms(&out[4_800..]) > 0.2);
    }

    #[test]
    fn blocks_of_any_size_give_the_same_samples() {
        let frames: Vec<f32> = (0..30_000)
            .flat_map(|n| [0.001 * voice(n), voice(n)])
            .collect();
        let mut whole = Downmix::new(2);
        let mut a = Vec::new();
        whole.process(&frames, |y| a.push(y));
        let mut cut = Downmix::new(2);
        let mut b = Vec::new();
        for block in frames.chunks(2 * 333) {
            cut.process(block, |y| b.push(y));
        }
        assert_eq!(a, b);
    }
}
