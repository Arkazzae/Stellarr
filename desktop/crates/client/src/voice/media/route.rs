//! Which microphone or speaker a call uses, and what happens when one fails,
//! as the web decides it. A saved device that is not there at join is tried
//! once more on the system's route and forgotten; a refusal is not, since
//! asking again cannot undo it. A device lost during the call gives way to the
//! system's and the call goes on; when nothing opens, the call carries on
//! without it and keeps trying. Plugging devices in or out reopens the system's
//! route, whose endpoint may have moved under the same name.
//!
//! Unlike the web, which forgets a vanished device without a word, every
//! switch the person did not make is told: nobody should find out from the
//! others that they are talking into another microphone.
//!
//! Nothing here touches a device. Each call returns what to do; opens carry a
//! ticket so an answer or an error from an older open is not taken for the
//! current one.

use std::time::{Duration, Instant};

/// How long an open device must have worked before losing it is a fresh
/// trouble rather than the same one again.
const STEADY: Duration = Duration::from_secs(10);
/// Pauses between attempts while nothing opens, in seconds; the last repeats.
const PAUSES: [u64; 4] = [1, 2, 4, 5];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::voice) enum Failure {
    /// Not there, busy, or failed while open.
    Unavailable,
    /// The system refused access.
    Denied,
}

/// What the person is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::voice) enum Notice {
    /// The named device would not open; the system's took its place.
    Missing(String),
    /// The named device went away during the call; the system's took its place.
    Lost(String),
    /// Nothing opens; the call goes on without it and keeps trying.
    Unavailable,
    /// The system refused access; nothing is tried until the person chooses.
    Denied,
    /// A device opens again after `Unavailable` or `Denied`.
    Back,
}

/// A device to open: a name, or the system's for none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::voice) struct Open {
    pub device: Option<String>,
    pub ticket: u64,
}

/// What to do after an event.
#[derive(Debug, Default, PartialEq, Eq)]
pub(in crate::voice) struct Step {
    pub open: Option<Open>,
    /// The saved choice is gone: save the system's route instead.
    pub forget: bool,
    pub notice: Option<Notice>,
    /// The join cannot go on.
    pub abort: Option<Failure>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    Idle,
    Opening {
        device: Option<String>,
        joining: bool,
    },
    Open {
        device: Option<String>,
        since: Instant,
    },
    Waiting {
        until: Instant,
    },
    Refused,
}

#[derive(Debug)]
pub(in crate::voice) struct Route {
    /// A call cannot be joined without it: the microphone, not the speaker.
    required: bool,
    chosen: Option<String>,
    known: Option<Vec<String>>,
    state: State,
    ticket: u64,
    /// Failures in a row, for the pause before the next attempt.
    tries: usize,
    problem: Option<Failure>,
}

impl Route {
    pub fn microphone(chosen: Option<String>) -> Self {
        Self::new(chosen, true)
    }
    pub fn speaker(chosen: Option<String>) -> Self {
        Self::new(chosen, false)
    }
    fn new(chosen: Option<String>, required: bool) -> Self {
        Self {
            required,
            chosen,
            known: None,
            state: State::Idle,
            ticket: 0,
            tries: 0,
            problem: None,
        }
    }
    /// The saved choice; none is the system's route.
    pub fn chosen(&self) -> Option<&str> {
        self.chosen.as_deref()
    }
    /// Whether what is being opened is the microphone a call begins with.
    pub fn joining(&self) -> bool {
        matches!(self.state, State::Opening { joining: true, .. })
    }
    /// What is wrong now, for as long as it lasts.
    pub fn problem(&self) -> Option<Failure> {
        self.problem
    }
    /// When `tick` next has something to do.
    pub fn due(&self) -> Option<Instant> {
        match self.state {
            State::Waiting { until } => Some(until),
            _ => None,
        }
    }

    /// The call wants the device: opens it unless it is open or being
    /// retried. Only a join's first open may end the call.
    pub fn want(&mut self, joining: bool) -> Step {
        if self.state != State::Idle {
            return Step::default();
        }
        self.tries = 0;
        self.open(self.chosen.clone(), joining)
    }
    /// The call no longer wants it: muted, deafened or left. A trouble
    /// stands until a device opens again, which then says so.
    pub fn close(&mut self) {
        self.state = State::Idle;
        self.ticket += 1;
    }
    /// The person's own choice: opened at once in a call, and not announced.
    pub fn choose(&mut self, device: Option<String>) -> Step {
        self.chosen = device;
        if self.state == State::Idle {
            return Step::default();
        }
        self.tries = 0;
        self.open(self.chosen.clone(), false)
    }

    pub fn opened(&mut self, ticket: u64, result: Result<(), Failure>, now: Instant) -> Step {
        if ticket != self.ticket {
            return Step::default();
        }
        let State::Opening { device, joining } = std::mem::replace(&mut self.state, State::Idle)
        else {
            return Step::default();
        };
        match result {
            Ok(()) => {
                self.state = State::Open { device, since: now };
                Step {
                    notice: self.problem.take().map(|_| Notice::Back),
                    ..Step::default()
                }
            }
            Err(failure) => self.failed(device, joining, failure, now, Notice::Missing),
        }
    }

    /// The open device stopped: unplugged, or its stream failed.
    pub fn lost(&mut self, ticket: u64, now: Instant) -> Step {
        if ticket != self.ticket {
            return Step::default();
        }
        let State::Open { device, since } = std::mem::replace(&mut self.state, State::Idle) else {
            return Step::default();
        };
        let steady = now.saturating_duration_since(since) >= STEADY;
        if steady {
            self.tries = 0;
        }
        // A stream fails for more than a device going: it is reopened at
        // once, and only a device that will not open again gives way. One
        // that has just failed the same way gives way, or waits, at once.
        if steady {
            self.open(device, false)
        } else {
            self.failed(device, false, Failure::Unavailable, now, Notice::Lost)
        }
    }

    /// The devices now plugged in, sorted.
    pub fn inventory(&mut self, names: Vec<String>) -> Step {
        let Some(before) = self.known.replace(names) else {
            return Step::default();
        };
        let names = self.known.as_deref().unwrap_or_default();
        if names == before {
            return Step::default();
        }
        let vanished = self
            .chosen
            .clone()
            .filter(|c| before.contains(c) && !names.contains(c));
        match (&self.state, vanished) {
            (
                State::Open {
                    device: Some(open), ..
                },
                Some(name),
            ) if *open == name => {
                self.chosen = None;
                Step {
                    forget: true,
                    notice: Some(Notice::Lost(name)),
                    ..self.open(None, false)
                }
            }
            // Its open fails or its stream does, and says so then.
            (_, Some(_)) => {
                self.chosen = None;
                Step {
                    forget: true,
                    ..Step::default()
                }
            }
            (State::Open { device: None, .. } | State::Waiting { .. }, None) => {
                self.open(None, false)
            }
            _ => Step::default(),
        }
    }

    /// The same where the system itself moves a stream along with its own
    /// device: one open on that is left alone.
    pub fn steered(&mut self, names: Vec<String>) -> Step {
        if matches!(self.state, State::Open { device: None, .. }) {
            self.known = Some(names);
            return Step::default();
        }
        self.inventory(names)
    }

    /// Tries again once a pause is over.
    pub fn tick(&mut self, now: Instant) -> Step {
        match self.state {
            State::Waiting { until } if now >= until => self.open(None, false),
            _ => Step::default(),
        }
    }

    fn open(&mut self, device: Option<String>, joining: bool) -> Step {
        self.ticket += 1;
        self.state = State::Opening {
            device: device.clone(),
            joining,
        };
        Step {
            open: Some(Open {
                device,
                ticket: self.ticket,
            }),
            ..Step::default()
        }
    }

    fn failed(
        &mut self,
        device: Option<String>,
        joining: bool,
        failure: Failure,
        now: Instant,
        said: fn(String) -> Notice,
    ) -> Step {
        // Joining, only a named device that is not there is tried again.
        if joining && self.required && (failure == Failure::Denied || device.is_none()) {
            self.state = State::Idle;
            self.problem = Some(failure);
            return Step {
                abort: Some(failure),
                ..Step::default()
            };
        }
        match (device, failure) {
            (_, Failure::Denied) => {
                self.state = State::Refused;
                self.problem = Some(Failure::Denied);
                Step {
                    notice: Some(Notice::Denied),
                    ..Step::default()
                }
            }
            (Some(name), Failure::Unavailable) => {
                let forget = self.chosen.as_ref() == Some(&name);
                if forget {
                    self.chosen = None;
                }
                Step {
                    forget,
                    notice: Some(said(name)),
                    ..self.open(None, joining)
                }
            }
            (None, Failure::Unavailable) => {
                let pause = PAUSES[self.tries.min(PAUSES.len() - 1)];
                self.tries += 1;
                self.state = State::Waiting {
                    until: now + Duration::from_secs(pause),
                };
                let first = self.problem.replace(Failure::Unavailable).is_none();
                Step {
                    notice: first.then_some(Notice::Unavailable),
                    ..Step::default()
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opens(step: &Step) -> Option<Option<&str>> {
        step.open.as_ref().map(|o| o.device.as_deref())
    }
    fn ticket(step: &Step) -> u64 {
        step.open.as_ref().unwrap().ticket
    }
    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn a_saved_device_opens_and_a_missing_one_gives_way_to_the_systems_once() {
        let t = Instant::now();
        let mut mic = Route::microphone(Some("Headset".into()));
        let step = mic.want(true);
        assert_eq!(opens(&step), Some(Some("Headset")));
        assert_eq!(mic.opened(ticket(&step), Ok(()), t), Step::default());
        assert_eq!(mic.problem(), None);

        let mut mic = Route::microphone(Some("Headset".into()));
        let step = mic.want(true);
        let step = mic.opened(ticket(&step), Err(Failure::Unavailable), t);
        assert_eq!(opens(&step), Some(None));
        assert!(step.forget && step.abort.is_none());
        assert_eq!(step.notice, Some(Notice::Missing("Headset".into())));
        assert_eq!(mic.chosen(), None);
        // The system's route failing too ends the join, as on the web.
        let step = mic.opened(ticket(&step), Err(Failure::Unavailable), t);
        assert_eq!(step.abort, Some(Failure::Unavailable));
        assert_eq!(opens(&step), None);
    }

    #[test]
    fn a_refusal_ends_the_join_and_is_never_retried_elsewhere() {
        let t = Instant::now();
        for chosen in [Some("Headset".to_string()), None] {
            let mut mic = Route::microphone(chosen.clone());
            let step = mic.want(true);
            let step = mic.opened(ticket(&step), Err(Failure::Denied), t);
            assert_eq!(step.abort, Some(Failure::Denied));
            assert_eq!((opens(&step), step.forget), (None, false));
            assert_eq!(mic.chosen(), chosen.as_deref());
        }
        // A speaker is not needed to join: the call goes on without one.
        let mut out = Route::speaker(None);
        let step = out.want(true);
        let step = out.opened(ticket(&step), Err(Failure::Unavailable), t);
        assert_eq!((step.abort, step.notice), (None, Some(Notice::Unavailable)));
        assert_eq!(out.due(), Some(t + Duration::from_secs(1)));
    }

    #[test]
    fn a_device_lost_in_a_call_gives_way_and_the_call_goes_on() {
        let t = Instant::now();
        let mut mic = Route::microphone(Some("Headset".into()));
        let step = mic.want(true);
        mic.opened(ticket(&step), Ok(()), t);
        // Its stream failing is first tried on the same device, without a word.
        let step = mic.lost(ticket(&step), t + Duration::from_secs(30));
        assert_eq!((opens(&step), &step.notice), (Some(Some("Headset")), &None));
        // Gone, it gives way to the system's, and the call is told.
        let step = mic.opened(ticket(&step), Err(Failure::Unavailable), t);
        assert_eq!(opens(&step), Some(None));
        assert!(step.forget && step.abort.is_none());
        assert_eq!(step.notice, Some(Notice::Missing("Headset".into())));
        // The system's route failing mid-call does not end it either.
        let step = mic.opened(ticket(&step), Err(Failure::Unavailable), t);
        assert_eq!((step.abort, step.notice), (None, Some(Notice::Unavailable)));
        assert_eq!(mic.problem(), Some(Failure::Unavailable));
    }

    #[test]
    fn nothing_opening_is_retried_with_growing_pauses_and_told_once() {
        let t = Instant::now();
        let mut mic = Route::microphone(None);
        let step = mic.want(true);
        mic.opened(ticket(&step), Ok(()), t);
        // Lost after working a while: reopened at once, without a word.
        let at = t + Duration::from_secs(60);
        let step = mic.lost(ticket(&step), at);
        assert_eq!((opens(&step), &step.notice), (Some(None), &None));
        let mut step = mic.opened(ticket(&step), Err(Failure::Unavailable), at);
        assert_eq!(step.notice, Some(Notice::Unavailable));
        let mut now = at;
        let mut pauses = vec![];
        for _ in 0..5 {
            let due = mic.due().unwrap();
            assert_eq!(mic.tick(due - Duration::from_millis(1)), Step::default());
            pauses.push((due - now).as_secs());
            now = due;
            let again = mic.tick(now);
            step = mic.opened(ticket(&again), Err(Failure::Unavailable), now);
            assert_eq!(step.notice, None);
        }
        assert_eq!(pauses, [1, 2, 4, 5, 5]);
        // Something plugged in is tried at once, and working clears the trouble.
        let step = mic.inventory(names(&["Built-in"]));
        assert_eq!(step, Step::default());
        let step = mic.inventory(names(&["Built-in", "Headset"]));
        assert_eq!(opens(&step), Some(None));
        let step = mic.opened(ticket(&step), Ok(()), now);
        assert_eq!(step.notice, Some(Notice::Back));
        assert_eq!((mic.problem(), mic.due()), (None, None));
    }

    #[test]
    fn a_device_that_keeps_failing_as_it_opens_is_not_reopened_in_a_loop() {
        let t = Instant::now();
        let mut mic = Route::microphone(None);
        let step = mic.want(true);
        mic.opened(ticket(&step), Ok(()), t);
        let step = mic.lost(ticket(&step), t + Duration::from_secs(60));
        let now = t + Duration::from_secs(60);
        mic.opened(ticket(&step), Ok(()), now);
        // Lost again straight after opening: wait before the next try.
        let step = mic.lost(ticket(&step), now + Duration::from_millis(50));
        assert_eq!(opens(&step), None);
        assert_eq!(step.notice, Some(Notice::Unavailable));
        assert!(mic.due().is_some());
    }

    #[test]
    fn answers_from_an_older_open_are_ignored() {
        let t = Instant::now();
        let mut mic = Route::microphone(Some("Headset".into()));
        let first = mic.want(true);
        let second = mic.choose(Some("USB".into()));
        assert_eq!(
            mic.opened(ticket(&first), Err(Failure::Unavailable), t),
            Step::default()
        );
        mic.opened(ticket(&second), Ok(()), t);
        assert_eq!(mic.lost(ticket(&first), t), Step::default());
        assert_eq!(mic.chosen(), Some("USB"));
        mic.close();
        assert_eq!(mic.lost(ticket(&second), t), Step::default());
        assert_eq!(mic.opened(ticket(&second), Ok(()), t), Step::default());
    }

    #[test]
    fn plugging_devices_follows_the_web() {
        let t = Instant::now();
        let mut mic = Route::microphone(Some("Headset".into()));
        // The first list is only learnt; outside a call a vanished choice is
        // forgotten quietly, as nothing was switched under anybody.
        assert_eq!(
            mic.inventory(names(&["Built-in", "Headset"])),
            Step::default()
        );
        let step = mic.inventory(names(&["Built-in"]));
        assert_eq!(
            (step.forget, &step.notice, opens(&step)),
            (true, &None, None)
        );

        let mut mic = Route::microphone(Some("Headset".into()));
        mic.inventory(names(&["Built-in", "Headset"]));
        let step = mic.want(true);
        let held = ticket(&step);
        mic.opened(held, Ok(()), t);
        // Another device coming leaves a named choice alone.
        assert_eq!(
            mic.inventory(names(&["Built-in", "Headset", "USB"])),
            Step::default()
        );
        // The chosen one going is told and gives way; its stream's own error
        // after that is from an older open.
        let step = mic.inventory(names(&["Built-in", "USB"]));
        assert_eq!(opens(&step), Some(None));
        assert_eq!(step.notice, Some(Notice::Lost("Headset".into())));
        assert_eq!(mic.lost(held, t), Step::default());
        mic.opened(ticket(&step), Ok(()), t);
        // On the system's route any change reopens it, without a word.
        let step = mic.inventory(names(&["Built-in"]));
        assert_eq!((opens(&step), &step.notice), (Some(None), &None));
    }

    #[test]
    fn the_persons_own_choice_is_not_announced_and_lifts_a_refusal() {
        let t = Instant::now();
        let mut mic = Route::microphone(None);
        assert_eq!(mic.choose(Some("USB".into())), Step::default());
        let step = mic.want(true);
        assert_eq!(opens(&step), Some(Some("USB")));
        mic.opened(ticket(&step), Ok(()), t);
        let step = mic.choose(Some("Headset".into()));
        assert_eq!((opens(&step), &step.notice), (Some(Some("Headset")), &None));
        // Refused mid-call: told, and nothing is tried until the person
        // chooses again.
        let step = mic.opened(ticket(&step), Err(Failure::Denied), t);
        assert_eq!((step.notice, step.abort), (Some(Notice::Denied), None));
        assert_eq!(mic.due(), None);
        assert_eq!(mic.inventory(names(&["Built-in"])), Step::default());
        assert_eq!(mic.inventory(names(&["Built-in", "USB"])), Step::default());
        let step = mic.choose(None);
        assert_eq!(opens(&step), Some(None));
        let step = mic.opened(ticket(&step), Ok(()), t);
        assert_eq!((step.notice, mic.problem()), (Some(Notice::Back), None));
        // A chosen device that will not open mid-call is told as missing.
        let step = mic.choose(Some("USB".into()));
        let step = mic.opened(ticket(&step), Err(Failure::Unavailable), t);
        assert_eq!(step.notice, Some(Notice::Missing("USB".into())));
        assert_eq!((opens(&step), step.forget), (Some(None), true));
    }
}
