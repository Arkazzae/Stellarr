//! When a received picture is to be seen. The network, the server and the
//! decoder hold each picture back by another time, so pictures drawn as they
//! come stand on the screen for one refresh and then for three, and of two
//! that come within one refresh the first is never seen. The browser times
//! them by the clock they were taken with, and so does this.
use super::*;
use std::collections::VecDeque;

/// The pictures a stream's delay is told from: the last second at 60 a
/// second, the last two at 30.
const SEEN: usize = 64;
/// The longest a picture waits for its time once it is decoded.
const WAIT: Duration = Duration::from_millis(40);
/// The most pictures of a stream that wait. More come only while the window
/// draws nothing.
const WAITING: usize = 4;
/// How late the next picture may be for the one before it to be drawn all
/// the same: a refresh at 60 Hz.
const BEHIND: Duration = Duration::from_millis(17);
/// Two windows drawn for one refresh show the same picture.
const APART: Duration = Duration::from_millis(8);

/// Times a stream's pictures as evenly as they were taken: each as long
/// after it was taken as the slowest of the last ones took to come, but for
/// the very slowest. Almost all are there in time then, and a stream that
/// comes evenly waits for next to nothing.
pub(super) struct Pace {
    began: Instant,
    /// How long after they were taken pictures were decoded, in microseconds.
    /// The sender's clock began at another time, so only how they differ
    /// means something.
    delays: VecDeque<i64>,
}

impl Pace {
    pub fn new() -> Self {
        Self {
            began: Instant::now(),
            delays: VecDeque::with_capacity(SEEN),
        }
    }

    /// When a picture is to be seen that was taken at `taken` microseconds of
    /// the sender's clock and decoded at `came`. It may be past already.
    pub fn due(&mut self, taken: u64, came: Instant) -> Instant {
        let taken = taken as i64;
        let came = came.saturating_duration_since(self.began).as_micros() as i64;
        if self.delays.len() == SEEN {
            self.delays.pop_front();
        }
        self.delays.push_back(came - taken);
        let mut delays: Vec<i64> = self.delays.iter().copied().collect();
        delays.sort_unstable();
        let slow = delays[(delays.len() * 31 / 32).min(delays.len() - 1)];
        // A stream that came to a stop and goes on, or whose clock was set
        // anew, does not have the next ones wait for what was.
        let delay = slow.min(delays[0] + WAIT.as_micros() as i64);
        self.began + Duration::from_micros((taken + delay).max(0) as u64)
    }
}

/// A stream's pictures in the window: the one it shows and those whose time
/// is to come.
#[derive(Debug)]
pub(in crate::voice) struct Reel {
    shown: Arc<Picture>,
    waiting: VecDeque<Arc<Picture>>,
    turned: Option<Instant>,
}

impl Reel {
    /// The first picture shows at once.
    pub fn new(first: Arc<Picture>) -> Self {
        Self {
            shown: first,
            waiting: VecDeque::new(),
            turned: None,
        }
    }

    pub fn shown(&self) -> &Arc<Picture> {
        &self.shown
    }

    /// One without a time shows at once.
    pub fn put(&mut self, picture: Arc<Picture>) {
        if picture.due().is_none() {
            self.waiting.clear();
            self.shown = picture;
            return;
        }
        if self.waiting.len() == WAITING {
            self.waiting.pop_front();
        }
        self.waiting.push_back(picture);
    }

    /// The window draws at `now`. True when another picture shows from then
    /// on. Of two that are due the first is drawn, and the other at the next
    /// refresh: where a stream has as many pictures as the display has
    /// refreshes, each is seen however the two stand to each other.
    pub fn turn(&mut self, now: Instant) -> bool {
        if self.turned.is_some_and(|at| now < at + APART) {
            return false;
        }
        let is = |p: &Arc<Picture>, by: Duration| p.due().is_none_or(|due| due + by <= now);
        while self.waiting.get(1).is_some_and(|p| is(p, BEHIND)) {
            self.waiting.pop_front();
        }
        if !self.waiting.front().is_some_and(|p| is(p, Duration::ZERO)) {
            return false;
        }
        if let Some(next) = self.waiting.pop_front() {
            self.shown = next;
            self.turned = Some(now);
        }
        true
    }

    /// When the next one shows.
    pub fn next(&self) -> Option<Instant> {
        let due = self.waiting.front()?.due()?;
        Some(self.turned.map_or(due, |at| due.max(at + APART)))
    }
}

#[cfg(test)]
mod tests;
