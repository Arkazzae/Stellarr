//! The call's sound between the network and the devices: each voice's jitter
//! buffer with loss repair, the resampler and downmix that fit any device to
//! 48 kHz mono, and the rule for which device to open when one fails.
//!
//! Every voice plays through its buffer and the speaker's resampler; the
//! downmix goes into the capture next, and the rule's device watch is not
//! wired yet.
#![allow(dead_code)]

mod downmix;
pub(super) mod jitter;
pub(super) mod resample;
pub(super) mod route;
mod stretch;

/// Samples in one 20 ms frame at 48 kHz: what Opus carries and the mixer plays.
pub(super) const FRAME: usize = 960;
