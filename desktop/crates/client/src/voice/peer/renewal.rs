//! When a call whose media session was lost opens the next one, as the
//! web's replacements (webrtcSfu.ts `replace`): the lost connection closes
//! at once, and a new session opens after a pause that doubles each time,
//! at most three times in a row. A session that stays up ends the run.
use std::time::{Duration, Instant};

/// Replacements in a row before the call gives up (MAX_REPLACEMENTS).
const MOST: u32 = 3;
/// The first pause (DEFAULT_REPLACEMENT_PAUSE_MS): 2 s, 4 s, then 8 s, each
/// stretched by up to half again at random, so that the calls a restarted
/// media server closed at once do not all come back in the same instant.
#[cfg(not(test))]
pub(super) const PAUSE: Duration = Duration::from_secs(2);
#[cfg(test)]
pub(super) const PAUSE: Duration = Duration::from_millis(200);
#[cfg(test)]
thread_local! {
    /// The first pause of the losses that follow, in place of the call's
    /// own, while a test on this thread sets it: one no machine outlasts,
    /// so that a session that opens at all shows the wait was dropped.
    pub(in crate::voice) static TEST_PAUSE: std::cell::Cell<Option<Duration>> =
        const { std::cell::Cell::new(None) };
    /// The pause the latest loss on this thread was given, for tests to
    /// read in place of how long the machine took to come back.
    pub(in crate::voice) static GIVEN_PAUSE: std::cell::Cell<Duration> =
        const { std::cell::Cell::new(Duration::ZERO) };
}
/// A session asked for that is not up by then is lost too, as a call's
/// first one is given up after as long.
const ATTEMPT: Duration = Duration::from_secs(18);
/// A session up this long has proven itself, and the run of replacements
/// ends. The web waits for both directions to carry audio; here, as the
/// call cannot tell a quiet room from a dead link, for the link to hold.
const STEADY: Duration = Duration::from_secs(10);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Ask the hub for the next session now.
    Open,
    /// The session asked for did not come up in time.
    Lost,
}

#[derive(Clone)]
pub(super) struct Renewal {
    pause: Duration,
    attempts: u32,
    /// When the next session is asked for.
    due: Option<Instant>,
    /// When the session being opened was asked for, until it is up.
    asked: Option<Instant>,
    /// When the session came up, until it has proven itself.
    up: Option<Instant>,
    exhausted: bool,
}

impl Renewal {
    pub fn new(pause: Duration) -> Self {
        Self {
            pause,
            attempts: 0,
            due: None,
            asked: None,
            up: None,
            exhausted: false,
        }
    }
    /// The session was lost: the next one waits its pause. True only when
    /// the call has just given up, for it to say so once.
    pub fn lost(&mut self, now: Instant, random: f64) -> bool {
        (self.asked, self.up) = (None, None);
        if self.due.is_some() || self.exhausted {
            return false;
        }
        if self.attempts >= MOST {
            self.exhausted = true;
            return true;
        }
        self.attempts += 1;
        let stretch = f64::from(1u32 << (self.attempts - 1)) * (1. + random.clamp(0., 1.) / 2.);
        #[cfg(test)]
        let pause = TEST_PAUSE.get().unwrap_or(self.pause);
        #[cfg(not(test))]
        let pause = self.pause;
        let pause = pause.mul_f64(stretch);
        #[cfg(test)]
        GIVEN_PAUSE.set(pause);
        self.due = Some(now + pause);
        false
    }
    /// The call changed how it is protected: the next session opens now,
    /// with a fresh run of replacements, and a wait under way is dropped
    /// (webrtcSfu.ts `renew`).
    pub fn fresh(&mut self, now: Instant) {
        *self = Self {
            due: Some(now),
            ..Self::new(self.pause)
        };
    }
    pub fn connected(&mut self, now: Instant) {
        self.asked = None;
        self.up = Some(now);
    }
    pub fn tick(&mut self, now: Instant) -> Option<Step> {
        if self
            .up
            .is_some_and(|at| now.saturating_duration_since(at) >= STEADY)
        {
            (self.up, self.attempts) = (None, 0);
        }
        if self.due.is_some_and(|at| now >= at) {
            (self.due, self.asked) = (None, Some(now));
            return Some(Step::Open);
        }
        if self
            .asked
            .is_some_and(|at| now.saturating_duration_since(at) >= ATTEMPT)
        {
            self.asked = None;
            return Some(Step::Lost);
        }
        None
    }
    /// A lost session is being replaced, or the call gave up on it.
    pub fn renewing(&self) -> bool {
        self.attempts > 0 || self.due.is_some() || self.asked.is_some() || self.exhausted
    }
}

/// A number in [0, 1) to spread the pauses with.
pub(in crate::voice) fn random() -> f64 {
    let mut bytes = [0; 2];
    let _ = ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes);
    f64::from(u16::from_le_bytes(bytes)) / 65_536.
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(1);

    // Loses the session and waits for the next to be asked for: how long
    // that took, or None when the call gave up instead.
    fn lose_and_open(r: &mut Renewal, now: &mut Instant, random: f64) -> Option<Duration> {
        let start = *now;
        if r.lost(*now, random) {
            return None;
        }
        while r.tick(*now) != Some(Step::Open) {
            *now += Duration::from_millis(10);
            assert!(*now - start < 20 * S, "it never opened");
        }
        Some(*now - start)
    }

    #[test]
    fn the_pauses_double_and_the_fourth_loss_in_a_row_gives_up_once() {
        let mut r = Renewal::new(2 * S);
        let mut now = Instant::now();
        assert!(!r.renewing());
        assert_eq!(lose_and_open(&mut r, &mut now, 0.), Some(2 * S));
        // Up to half again at random.
        assert_eq!(lose_and_open(&mut r, &mut now, 0.5), Some(5 * S));
        assert_eq!(lose_and_open(&mut r, &mut now, 0.), Some(8 * S));
        assert!(r.renewing());
        assert!(r.lost(now, 0.));
        // Said once; nothing more opens.
        assert!(!r.lost(now, 0.));
        for _ in 0..100 {
            now += S;
            assert_eq!(r.tick(now), None);
        }
        assert!(r.renewing());
    }

    #[test]
    fn a_session_that_holds_ends_the_run_and_one_that_never_comes_up_is_lost() {
        let mut r = Renewal::new(2 * S);
        let mut now = Instant::now();
        for _ in 0..3 {
            lose_and_open(&mut r, &mut now, 0.).unwrap();
            // Up, but not for long enough to count.
            r.connected(now);
            now += 9 * S;
            assert_eq!(r.tick(now), None);
        }
        // A fourth loss in a row would give up.
        assert!(r.clone().lost(now, 0.));
        // Ten seconds up: the next loss starts a new run at 2 s.
        now += S;
        assert_eq!(r.tick(now), None);
        assert!(!r.renewing());
        assert_eq!(lose_and_open(&mut r, &mut now, 0.), Some(2 * S));
        // Asked for and never up: lost after 18 s, and the next waits 4 s.
        now += 17 * S;
        assert_eq!(r.tick(now), None);
        now += S;
        assert_eq!(r.tick(now), Some(Step::Lost));
        assert_eq!(lose_and_open(&mut r, &mut now, 0.), Some(4 * S));
    }

    #[test]
    fn a_change_of_protection_opens_at_once_with_a_fresh_run() {
        let mut r = Renewal::new(2 * S);
        let mut now = Instant::now();
        for _ in 0..2 {
            lose_and_open(&mut r, &mut now, 0.).unwrap();
        }
        // Lost a third time, and waiting 8 s: the change opens now.
        assert!(!r.lost(now, 0.));
        r.fresh(now);
        assert_eq!(r.tick(now), Some(Step::Open));
        r.connected(now);
        // The wait it dropped never opens another.
        for _ in 0..20 {
            now += S;
            assert_eq!(r.tick(now), None);
        }
        // It did not count: three replacements again before giving up.
        for pause in [2, 4, 8] {
            assert_eq!(lose_and_open(&mut r, &mut now, 0.), Some(pause * S));
        }
        assert!(r.lost(now, 0.));
        // Even a call that gave up starts over.
        r.fresh(now);
        assert_eq!(r.tick(now), Some(Step::Open));
        assert_eq!(lose_and_open(&mut r, &mut now, 0.), Some(2 * S));
    }

    #[test]
    fn the_spread_stays_below_one() {
        for _ in 0..100 {
            assert!((0. ..1.).contains(&random()));
        }
    }
}
