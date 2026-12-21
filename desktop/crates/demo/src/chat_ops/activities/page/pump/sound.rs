//! A page's sound on its way to the shared mixer, as its helper streams it:
//! a stream's start opens a tap and its stop lets the tap play out. The page
//! sets its own level from what it is told, as on the web, so the tap only
//! mutes: it is silent while the page is told 0.
use stellarr_client::voice::tap::Tap;

pub(super) struct Sound {
    /// The stream under way and its rate.
    tap: Option<(Tap, u32)>,
    /// What the page was last told.
    level: f32,
}

impl Sound {
    pub(super) fn new(level: f32) -> Self {
        Self { tap: None, level }
    }
    fn gain(&self) -> f32 {
        if self.level > 0. { 1. } else { 0. }
    }
    /// The page was told this level.
    pub(super) fn level(&mut self, level: f32) {
        self.level = level;
        if let Some((tap, _)) = &self.tap {
            tap.set_gain(self.gain())
        }
    }
    pub(super) fn playing(&self) -> bool {
        self.tap.is_some()
    }
    /// A stream starts at `rate` into `tap`; one under way ends.
    pub(super) fn start(&mut self, rate: u32, tap: Tap) {
        self.stop();
        tap.set_gain(self.gain());
        self.tap = Some((tap, rate));
    }
    /// Interleaved samples, `channels` a frame.
    pub(super) fn play(&self, channels: u32, samples: &[f32]) {
        if let Some((tap, rate)) = &self.tap {
            tap.push(*rate, u16::try_from(channels).unwrap_or(0), samples)
        }
    }
    /// The stream ended: what its tap holds plays out.
    pub(super) fn stop(&mut self) {
        if let Some((tap, _)) = self.tap.take() {
            tap.finish()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use stellarr_client::voice::tap::{FRAME, Kind};

    /// `n` stereo frames of `level`.
    fn packet(n: usize, level: f32) -> Vec<f32> {
        vec![level; n * 2]
    }

    #[test]
    fn a_stream_opens_a_tap_that_plays_out_when_it_stops() {
        let mut sound = Sound::new(0.6);
        assert!(!sound.playing());
        sound.play(2, &packet(480, 0.5));
        let tap = Tap::detached(Kind::Game);
        sound.start(48_000, tap.clone());
        // The page sets its own level, so the tap plays at full.
        assert_eq!(tap.gain(), 1.);
        for _ in 0..4 {
            sound.play(2, &packet(480, 0.5));
        }
        assert_eq!(tap.queued(), Duration::from_millis(40));
        let mut frame = [0.; FRAME];
        assert!(tap.mix(&mut frame));
        assert!(frame.iter().all(|x| (x - 0.5).abs() < 1e-6));
        sound.stop();
        assert!(tap.ended() && !sound.playing());
        // What a stopped stream sends goes nowhere.
        sound.play(2, &packet(480, 0.5));
        assert_eq!(tap.queued(), Duration::from_millis(20));
        // A new stream at another rate opens a new tap, and ends the old.
        let next = Tap::detached(Kind::Game);
        sound.start(44_100, next.clone());
        sound.play(1, &[0.5; 441]);
        assert!(next.queued() > Duration::from_millis(5));
        let old = Tap::detached(Kind::Game);
        sound.start(48_000, old.clone());
        assert!(next.ended() && !old.ended());
        // A broken channel count is dropped.
        sound.play(u32::MAX, &packet(480, 0.5));
        assert_eq!(old.queued(), Duration::ZERO);
    }

    #[test]
    fn a_page_keeps_its_left_and_right() {
        let mut sound = Sound::new(1.);
        let tap = Tap::detached(Kind::Game);
        sound.start(48_000, tap.clone());
        let left: Vec<f32> = (0..1_920).flat_map(|_| [0.5, 0.]).collect();
        sound.play(2, &left);
        let mut frame = [0.; 2 * FRAME];
        assert!(tap.mix_stereo(&mut frame));
        assert!(
            frame
                .as_chunks::<2>()
                .0
                .iter()
                .all(|pair| *pair == [0.5, 0.])
        );
    }

    #[test]
    fn a_muted_page_or_one_at_zero_is_silent_and_comes_back() {
        let mut sound = Sound::new(0.);
        let tap = Tap::detached(Kind::Game);
        sound.start(48_000, tap.clone());
        assert_eq!(tap.gain(), 0.);
        sound.level(0.2);
        assert_eq!(tap.gain(), 1.);
        sound.level(0.);
        assert_eq!(tap.gain(), 0.);
        // A level told between streams holds for the next.
        sound.stop();
        sound.level(1.);
        let next = Tap::detached(Kind::Game);
        sound.start(44_100, next.clone());
        assert_eq!(next.gain(), 1.);
    }
}
