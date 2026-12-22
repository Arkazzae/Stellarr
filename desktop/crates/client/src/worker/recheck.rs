//! Asks again what the viewer sees on the server: once the connection is back
//! after a loss, and when the hub says that it changed.
//!
//! Only a refusal ends the session. An answer that is lost is asked for again
//! after a growing delay, as the connection itself is, and until one comes the
//! client counts as disconnected: the hub's events are left out and everything
//! is read anew afterwards. What a change may have taken from the viewer is
//! withheld meanwhile (`Chat::withhold`).
use super::*;
use crate::{chat_ops::admin::order::Layout, http::Bootstrap};
use std::pin::Pin;

/// Longest wait between two attempts, in seconds, as between connections.
const LONGEST: u64 = 30;

#[derive(Default)]
pub(super) struct Recheck {
    read: Option<Pin<Box<dyn Future<Output = ResultWire<Bootstrap>>>>>,
    /// When the next attempt starts, while one waits.
    at: Option<Instant>,
    delay: u64,
    /// An answer was just lost, and the worker is yet to hear of it.
    failed: bool,
    /// The channel the hub joined last on this connection.
    pub room: Option<String>,
    /// What is sure to be the viewer's still, once a change was heard of.
    pub sure: Option<Layout>,
}

impl Recheck {
    pub fn begin(&mut self, api: &Api) {
        let mut api = api.clone();
        self.at = None;
        self.read = Some(Box::pin(async move { api.bootstrap().await }));
    }
    pub fn reading(&self) -> bool {
        self.read.is_some()
    }
    pub async fn answer(&mut self) -> ResultWire<Bootstrap> {
        let Some(read) = &mut self.read else {
            return std::future::pending().await;
        };
        let answer = read.await;
        self.read = None;
        answer
    }
    /// The next attempt, while one waits for its time.
    pub fn next(&self) -> Option<Instant> {
        self.at
    }
    pub fn waiting(&self) -> bool {
        self.at.is_some()
    }
    /// Something waits for the answer: the attempt moves up to a second
    /// after the last one, and the delay grows from there again.
    pub fn hurry(&mut self) {
        if let Some(at) = &mut self.at {
            *at -= Duration::from_secs(self.delay.saturating_sub(1));
            self.delay = 1;
        }
    }

    /// The answer did not come. The worker hears of it as of a lost connection.
    pub fn lost(&mut self) -> Update {
        self.read = None;
        self.at = None;
        self.failed = true;
        self.delay = (self.delay * 2).clamp(1, LONGEST);
        Update::Retrying
    }
    /// What a lost connection does here. After a lost answer the hub is still
    /// there and the next attempt gets its time; true then. Without the hub
    /// everything waits until it is joined again.
    pub fn disconnected(&mut self) -> bool {
        self.read = None;
        self.at = None;
        if std::mem::take(&mut self.failed) {
            self.at = Some(Instant::now() + Duration::from_secs(self.delay));
            return true;
        }
        self.room = None;
        false
    }
    pub fn settled(&mut self) {
        self.delay = 0;
    }

    /// The hub told of a change that leaves only `sure` beyond doubt.
    pub fn doubt(&mut self, sure: Layout) {
        match &mut self.sure {
            Some(before) => keep(before, &sure),
            none => *none = Some(sure),
        }
    }
}

/// Leaves in `layout` only what `sure` has too.
pub(super) fn keep(layout: &mut Layout, sure: &Layout) {
    layout
        .rooms
        .retain(|r| sure.rooms.iter().any(|s| s.id == r.id));
    layout
        .sections
        .retain(|r| sure.sections.iter().any(|s| s.id == r.id));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds until the next attempt.
    fn wait(recheck: &mut Recheck) -> u64 {
        recheck.lost();
        assert!(!recheck.waiting());
        let now = Instant::now();
        assert!(recheck.disconnected());
        (recheck.next().unwrap() - now).as_secs()
    }

    #[test]
    fn attempts_grow_apart_until_one_is_answered() {
        let mut recheck = Recheck::default();
        for seconds in [1, 2, 4, 8, 16, 30, 30] {
            assert_eq!(wait(&mut recheck), seconds);
        }
        let now = Instant::now();
        recheck.hurry();
        assert!(recheck.next().unwrap() - now <= Duration::from_secs(1));
        // Asked for again it comes no sooner.
        let at = recheck.next();
        recheck.hurry();
        assert_eq!(recheck.next(), at);
        assert_eq!(wait(&mut recheck), 2);
        recheck.settled();
        assert_eq!(wait(&mut recheck), 1);
        // Without the hub there is nothing to repeat until it is back.
        recheck.room = Some("general".into());
        assert!(!recheck.disconnected());
        assert!(!recheck.waiting() && !recheck.reading() && recheck.room.is_none());
    }
}
