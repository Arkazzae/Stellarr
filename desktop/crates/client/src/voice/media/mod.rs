//! The call's sound between the network and the devices: the resampler and
//! downmix that fit any device to 48 kHz mono, and the rule for which device
//! to open when one fails.
//!
//! The resampler and downmix go into the device streams next, and the rule's
//! device watch is not wired yet; until then only their tests use them.
#![allow(dead_code)]

mod downmix;
mod resample;
pub(super) mod route;
