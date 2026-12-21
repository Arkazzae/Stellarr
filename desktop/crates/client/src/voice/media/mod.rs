//! The call's sound between the network and the devices: each voice's jitter
//! buffer with loss repair, the resampler and downmix that fit any device to
//! 48 kHz mono, and the rule for which device to open when one fails.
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
