//! The call's sound between the network and the devices: each voice's jitter
//! buffer with loss repair, the resampler and downmix that fit any device to
//! 48 kHz mono, and the rule for which device to open when one fails. A
//! shared screen's sound goes through the same buffer in stereo.
//!
//! Every voice plays through its buffer and the speaker's resampler, the
//! microphone comes in through the downmix and the resampler, and the rule
//! follows the devices the device thread lists.
#![allow(dead_code)]

pub(super) mod downmix;
pub(super) mod jitter;
pub(super) mod resample;
pub(super) mod route;
mod stretch;

/// Samples in one 20 ms frame at 48 kHz: what Opus carries and the mixer plays.
pub(super) const FRAME: usize = 960;

/// One instant of what a jitter buffer plays: a voice's sample, or the left
/// and the right of a shared screen's sound.
pub(super) trait Sample: Copy {
    const SILENT: Self;
    /// Its value on each side.
    fn sides(&self) -> &[f32];
    /// `each` of this and `other`, side by side.
    fn with(self, other: Self, each: impl Fn(f32, f32) -> f32) -> Self;
    /// Samples as a decoder writes them, the sides of each together.
    fn flat(samples: &mut [Self]) -> &mut [f32];
    /// The mean of its sides, which a voice is itself.
    fn mean(self) -> f32 {
        let sides = self.sides();
        sides.iter().sum::<f32>() / sides.len() as f32
    }
}
impl Sample for f32 {
    const SILENT: Self = 0.;
    fn sides(&self) -> &[f32] {
        std::slice::from_ref(self)
    }
    fn with(self, other: Self, each: impl Fn(f32, f32) -> f32) -> Self {
        each(self, other)
    }
    fn flat(samples: &mut [Self]) -> &mut [f32] {
        samples
    }
}
impl Sample for [f32; 2] {
    const SILENT: Self = [0.; 2];
    fn sides(&self) -> &[f32] {
        self
    }
    fn with(self, other: Self, each: impl Fn(f32, f32) -> f32) -> Self {
        [each(self[0], other[0]), each(self[1], other[1])]
    }
    fn flat(samples: &mut [Self]) -> &mut [f32] {
        samples.as_flattened_mut()
    }
}
