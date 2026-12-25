//! The breaker: what the instance does about a worker that keeps its
//! connection and its pongs and answers nothing (`sdk/BOT-CONTRACT.md`,
//! section 5, *A bot that stops answering*).
//!
//! It is held in memory, per application, and a restart forgets it (a restart
//! closes the worker's connection too). After `threshold` (5) interactions in a
//! row that end `timeout`, with any reply or decline starting the count again,
//! the application is *open*: for the pause (60 seconds) no invocation of it is
//! accepted. When the pause is over one invocation is accepted as a *trial*.
//! Its answer closes the breaker; its timeout doubles the pause, up to the
//! longest (10 minutes), and opens it again.
//!
//! Three questions are asked of it, and they differ:
//!
//! - [`Breaker::answering`], for Cockpit: is the breaker closed. It stays false
//!   from the moment it opened until an answer closes it, the pause being over
//!   or not, so the catalog says "not answering" throughout.
//! - [`Breaker::may_dispatch`], for an invocation: is one let in now. True when
//!   closed, and when the pause is over and no trial is under way. Asking
//!   claims nothing, so a refusal further on (a limit, slow mode) cannot use a
//!   trial up.
//! - [`Breaker::claim`], once an invocation has been accepted, in the same write
//!   transaction that accepted it: that interaction is the trial.
//!
//! What counts is told by [`Breaker::ended`], which `endings::finished` calls for
//! every interaction that ends, whatever ended it:
//!
//! - `answered` and `declined` close the breaker and start the count again;
//! - `timeout` counts, unless the interaction was left pending by a connection
//!   that was lost or superseded before the expiry (section 5: "A timeout of an
//!   interaction left pending by a lost or superseded connection is not
//!   counted"). For that the breaker notes, when the frame is queued, which
//!   connection of the registry it went to ([`Breaker::sent`]), and the timeout
//!   counts only if that connection is still the application's live one. An
//!   interaction the breaker was never told of (the frame was not sent, or the
//!   instance restarted) does not count;
//! - `invalid` changes no count.
//!
//! A trial that ends in any way but an answer or a counted timeout lets the next
//! invocation be the trial, so the breaker cannot stay half open. A trial whose
//! end is never heard of lapses at its own deadline for the same reason.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use tokio::time::Instant;

use super::interactions::State;
use crate::settings::BotDispatchLimits;
use crate::values::Id;

/// How far past the window a trial is kept before it is taken as lost.
const TRIAL_SLACK: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Closed,
    /// No invocation is accepted until `until`; then the next one is a trial.
    Open { until: Instant },
    /// `interaction` is the trial, and there is no other until it ends or
    /// `lapses`.
    Trial { interaction: Id, lapses: Instant },
}

#[derive(Debug)]
struct Watch {
    /// Timeouts in a row that counted.
    streak: u32,
    /// The pause that the next opening uses.
    pause: Duration,
    phase: Phase,
}

#[derive(Default)]
struct Inner {
    apps: HashMap<Id, Watch>,
    /// The connection each pending interaction's frame was queued on.
    sent: HashMap<Id, (Id, u64)>,
}

#[derive(Default)]
pub struct Breaker {
    inner: Mutex<Inner>,
}

impl Breaker {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Whether the breaker is closed: what Cockpit calls the application
    /// answering.
    pub fn answering(&self, app: Id) -> bool {
        self.lock()
            .apps
            .get(&app)
            .is_none_or(|watch| watch.phase == Phase::Closed)
    }

    /// Whether an invocation of the application is let in now.
    pub fn may_dispatch(&self, app: Id, now: Instant) -> bool {
        match self.lock().apps.get(&app).map(|watch| watch.phase) {
            None | Some(Phase::Closed) => true,
            Some(Phase::Open { until }) => now >= until,
            Some(Phase::Trial { lapses, .. }) => now >= lapses,
        }
    }

    /// An invocation was accepted, with `window` to be answered in: when the
    /// breaker is open (and the pause is over, as [`Breaker::may_dispatch`]
    /// said), it is the trial.
    pub fn claim(&self, app: Id, interaction: Id, window: Duration, now: Instant) {
        let mut inner = self.lock();
        if let Some(watch) = inner.apps.get_mut(&app)
            && watch.phase != Phase::Closed
        {
            watch.phase = Phase::Trial {
                interaction,
                lapses: now + window + TRIAL_SLACK,
            };
        }
    }

    /// The frame of `interaction` was queued on the live connection
    /// `connection` of `app`.
    pub fn sent(&self, app: Id, interaction: Id, connection: u64) {
        self.lock().sent.insert(interaction, (app, connection));
    }

    /// `interaction` of `app` has ended as `state`. `live` is the connection the
    /// application has now, if any.
    pub fn ended(
        &self,
        app: Id,
        interaction: Id,
        state: State,
        live: Option<u64>,
        limits: &BotDispatchLimits,
        now: Instant,
    ) {
        let mut inner = self.lock();
        let on = inner.sent.remove(&interaction).map(|(_, connection)| connection);
        let watch = inner.apps.entry(app).or_insert_with(|| Watch {
            streak: 0,
            pause: limits.breaker_pause,
            phase: Phase::Closed,
        });
        let trial = matches!(watch.phase, Phase::Trial { interaction: id, .. } if id == interaction);
        match state {
            State::Answered | State::Declined => {
                watch.streak = 0;
                watch.pause = limits.breaker_pause;
                watch.phase = Phase::Closed;
            }
            State::Timeout if on.is_some() && on == live => {
                watch.streak = watch.streak.saturating_add(1);
                if trial {
                    watch.pause = (watch.pause * 2).min(limits.breaker_longest);
                    watch.phase = Phase::Open { until: now + watch.pause };
                } else if watch.phase == Phase::Closed && watch.streak >= limits.breaker_threshold {
                    watch.pause = limits.breaker_pause;
                    watch.phase = Phase::Open { until: now + watch.pause };
                }
            }
            // A timeout that does not count, an invalidation, and whatever
            // else: only a trial is affected, and it is simply tried again.
            _ => {
                if trial {
                    watch.phase = Phase::Open { until: now };
                }
            }
        }
        if watch.streak == 0 && watch.phase == Phase::Closed {
            inner.apps.remove(&app);
        }
    }

    /// The application has gone from the catalog.
    pub fn forget(&self, app: Id) {
        let mut inner = self.lock();
        inner.apps.remove(&app);
        inner.sent.retain(|_, (owner, _)| *owner != app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> BotDispatchLimits {
        BotDispatchLimits {
            window: Duration::from_secs(15),
            call_window: Duration::from_secs(300),
            rate: 5,
            rate_window: Duration::from_secs(10),
            pending_per_installation: 64,
            pending_per_application: 256,
            receipt: Duration::from_secs(300),
            breaker_threshold: 5,
            breaker_pause: Duration::from_secs(60),
            breaker_longest: Duration::from_secs(600),
            message_rate: 30,
            message_window: Duration::from_secs(60),
            read_rate: 600,
            read_window: Duration::from_secs(60),
            read_bytes: 100 * 1024 * 1024,
        }
    }

    struct Scene {
        breaker: Breaker,
        app: Id,
        limits: BotDispatchLimits,
        start: Instant,
    }

    impl Scene {
        fn new() -> Scene {
            Scene { breaker: Breaker::default(), app: Id::random(), limits: limits(), start: Instant::now() }
        }

        fn at(&self, seconds: u64) -> Instant {
            self.start + Duration::from_secs(seconds)
        }

        /// An interaction sent on connection 1 and ended as `state` at `seconds`,
        /// the live connection being `live`.
        fn end(&self, state: State, seconds: u64, live: Option<u64>) -> Id {
            let id = Id::random();
            self.breaker.sent(self.app, id, 1);
            self.breaker.ended(self.app, id, state, live, &self.limits, self.at(seconds));
            id
        }

        fn time_out(&self, times: usize, seconds: u64) {
            for _ in 0..times {
                self.end(State::Timeout, seconds, Some(1));
            }
        }
    }

    #[test]
    fn five_timeouts_in_a_row_open_it_for_the_pause_and_the_next_invocation_is_the_trial() {
        let s = Scene::new();
        s.time_out(4, 15);
        assert!(s.breaker.answering(s.app) && s.breaker.may_dispatch(s.app, s.at(15)));
        s.time_out(1, 15);
        assert!(!s.breaker.answering(s.app));
        assert!(!s.breaker.may_dispatch(s.app, s.at(15)));
        assert!(!s.breaker.may_dispatch(s.app, s.at(74)));
        // The pause is over: one is let in, and while it is under way no other.
        assert!(s.breaker.may_dispatch(s.app, s.at(75)));
        assert!(!s.breaker.answering(s.app), "Cockpit still says it answers nothing");
        let trial = Id::random();
        s.breaker.claim(s.app, trial, s.limits.window, s.at(76));
        assert!(!s.breaker.may_dispatch(s.app, s.at(77)));
        s.breaker.sent(s.app, trial, 1);
        s.breaker.ended(s.app, trial, State::Answered, Some(1), &s.limits, s.at(78));
        assert!(s.breaker.answering(s.app) && s.breaker.may_dispatch(s.app, s.at(78)));
    }

    #[test]
    fn a_trial_that_times_out_doubles_the_pause_up_to_the_longest() {
        let s = Scene::new();
        s.time_out(5, 0);
        let mut now = 60;
        for pause in [120, 240, 480, 600, 600] {
            assert!(s.breaker.may_dispatch(s.app, s.at(now)));
            let trial = Id::random();
            s.breaker.claim(s.app, trial, s.limits.window, s.at(now));
            s.breaker.sent(s.app, trial, 1);
            now += 15;
            s.breaker.ended(s.app, trial, State::Timeout, Some(1), &s.limits, s.at(now));
            assert!(!s.breaker.may_dispatch(s.app, s.at(now + pause - 1)), "{pause}");
            assert!(s.breaker.may_dispatch(s.app, s.at(now + pause)), "{pause}");
            now += pause;
        }
    }

    #[test]
    fn a_reply_or_a_decline_starts_the_count_again() {
        for answer in [State::Answered, State::Declined] {
            let s = Scene::new();
            s.time_out(4, 15);
            s.end(answer, 16, Some(1));
            s.time_out(4, 31);
            assert!(s.breaker.answering(s.app), "{answer:?}");
            s.time_out(1, 31);
            assert!(!s.breaker.answering(s.app), "{answer:?}");
        }
    }

    #[test]
    fn a_timeout_after_the_connection_was_lost_or_superseded_is_not_counted() {
        let s = Scene::new();
        s.time_out(4, 15);
        s.end(State::Timeout, 15, None);
        s.end(State::Timeout, 15, Some(2));
        assert!(s.breaker.answering(s.app), "neither counted");
        // One the breaker was never told of (never sent, or sent before a
        // restart) does not count either.
        s.breaker.ended(s.app, Id::random(), State::Timeout, Some(1), &s.limits, s.at(15));
        assert!(s.breaker.answering(s.app));
        s.time_out(1, 15);
        assert!(!s.breaker.answering(s.app));
    }

    #[test]
    fn an_invalid_end_changes_no_count_and_a_trial_that_ends_so_is_tried_again() {
        let s = Scene::new();
        s.time_out(4, 15);
        s.end(State::Invalid, 15, Some(1));
        s.time_out(1, 15);
        assert!(!s.breaker.answering(s.app), "the invalid one did not reset the count");

        let trial = Id::random();
        s.breaker.claim(s.app, trial, s.limits.window, s.at(75));
        s.breaker.sent(s.app, trial, 1);
        s.breaker.ended(s.app, trial, State::Invalid, Some(1), &s.limits, s.at(76));
        assert!(s.breaker.may_dispatch(s.app, s.at(76)), "another trial, at once");
        // The same for a trial the connection was lost under.
        let again = Id::random();
        s.breaker.claim(s.app, again, s.limits.window, s.at(77));
        s.breaker.sent(s.app, again, 1);
        s.breaker.ended(s.app, again, State::Timeout, None, &s.limits, s.at(92));
        assert!(s.breaker.may_dispatch(s.app, s.at(92)));
        assert!(!s.breaker.answering(s.app));
    }

    #[test]
    fn a_trial_nobody_hears_of_again_lapses_and_an_old_timeout_during_the_pause_changes_nothing() {
        let s = Scene::new();
        s.time_out(5, 15);
        s.breaker.claim(s.app, Id::random(), s.limits.window, s.at(75));
        assert!(!s.breaker.may_dispatch(s.app, s.at(90)));
        assert!(s.breaker.may_dispatch(s.app, s.at(75 + 16)));

        let s = Scene::new();
        s.time_out(5, 15);
        s.time_out(3, 20);
        assert!(!s.breaker.may_dispatch(s.app, s.at(74)), "the pause did not move");
        assert!(s.breaker.may_dispatch(s.app, s.at(75)));
    }

    #[test]
    fn an_application_is_independent_of_another() {
        let s = Scene::new();
        s.time_out(5, 15);
        assert!(s.breaker.may_dispatch(Id::random(), s.at(15)));
        s.breaker.forget(s.app);
        assert!(s.breaker.answering(s.app));
    }
}
