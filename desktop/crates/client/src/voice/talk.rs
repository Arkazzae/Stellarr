//! Push to talk as the web runs it (webrtcMicrophone.ts): the microphone is
//! open from the moment you join, and stays open between presses with the
//! capture's gate held shut, so the suppressor keeps hearing the room and a
//! press opens the gate rather than the device. The others are told of the
//! mute alone and of no press: their rings show the voice when it arrives.
//! Letting go of the key keeps the gate open for the web's
//! `TALK_RELEASE_TAIL_MS`; leaving the app cuts it at once.
use super::Target;
use std::time::{Duration, Instant};

/// How long the gate stays open after the key comes up.
pub(super) const TAIL: Duration = Duration::from_millis(200);

/// What the media loop keeps of the key between targets: the end of the tail.
#[derive(Default)]
pub(super) struct Talk {
    tail: Option<Instant>,
}

impl Talk {
    /// Follows the key from a target in which it was held, or not, to `now`.
    pub fn follow(&mut self, was_held: bool, now: &Target, at: Instant) {
        if !now.routes.ptt || now.held || now.cut || now.muted {
            self.tail = None;
        } else if was_held {
            self.tail = Some(at + TAIL);
        }
    }
    /// Push to talk's hold on the gate; none in voice activity mode.
    pub fn hold(&self, t: &Target, at: Instant) -> Option<bool> {
        t.routes
            .ptt
            .then(|| !t.muted && (t.held || self.tail.is_some_and(|end| at < end)))
    }
    /// Whether what the microphone hears goes out: unmuted, and in push to
    /// talk the key down or its tail running.
    pub fn transmits(&self, t: &Target, at: Instant) -> bool {
        self.hold(t, at).unwrap_or(!t.muted)
    }
}
