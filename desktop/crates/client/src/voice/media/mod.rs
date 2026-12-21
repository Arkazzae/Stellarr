//! The call's sound between the network and the devices: each voice's jitter
//! buffer with loss repair, the resampler and downmix that fit any device to
//! 48 kHz mono, and the rule for which device to open when one fails.
//!
//! The buffer, resampler and downmix go into the call next, and the rule's
//! device watch is not wired yet; until then only their tests use them.
#![allow(dead_code)]

mod downmix;
mod jitter;
mod resample;
pub(super) mod route;
mod stretch;

/// Samples in one 20 ms frame at 48 kHz: what Opus carries and the mixer plays.
pub(super) const FRAME: usize = 960;
