//! One of a call's two audio devices: its stream, and the web's rule for
//! which device that is (`media::route`) carried out as the call goes. A
//! device that fails gives way or is retried; only a join's first
//! microphone may end the call, as on the web. Opens are asked for and
//! answered later, off the call's loop; an answer to an open the call has
//! since given up on is dropped. The stream there is goes on until another
//! takes its place. On the system's route the call follows the system to
//! another device of its own, as a browser's default device does.
use super::{
    super::{
        devices::Fallback,
        media::route::{Failure, Notice, Route, Step},
    },
    Flag,
    opener::{self, Request, Signs},
};
use crate::voice::told;
use std::{sync::atomic::Ordering, time::Instant};

/// Asks for an open; the answer comes to `Side::opened`.
pub(in crate::voice) type Ask<'a> = &'a mut dyn FnMut(Request);

/// An open asked for and not answered yet.
struct Asked {
    ticket: u64,
    /// By name, rather than the system's own.
    chosen: bool,
    signs: Signs,
}

pub(in crate::voice) struct Side<S> {
    pub route: Route,
    /// It goes on while another device opens.
    pub stream: Option<S>,
    /// The open stream's ticket and the flag its error callback raises.
    ticket: u64,
    failed: Flag,
    asked: Option<Asked>,
    /// The system's own device as last listed, once listed.
    system: Option<Option<String>>,
}

impl<S> Drop for Side<S> {
    fn drop(&mut self) {
        self.give_up()
    }
}
impl<S> Side<S> {
    pub fn new(route: Route) -> Self {
        Self {
            route,
            stream: None,
            ticket: 0,
            failed: Flag::default(),
            asked: None,
            system: None,
        }
    }
    pub fn close(&mut self) {
        self.stream = None;
        self.give_up();
        self.route.close();
    }
    /// The person chose another device: it is asked for at once if the call
    /// wants one now.
    pub fn choose(&mut self, device: Option<String>, ask: Ask<'_>) {
        self.give_up();
        let step = self.route.choose(device);
        let _ = self.settle(step, ask, &mut vec![]);
    }
    /// Keeps the device open while the call wants it: asks for it, asks
    /// again for a failed one, or retries once a pause is over. One that
    /// takes too long to open counts as one that does not. An open
    /// carries a flag the stream's error callback raises later. What the
    /// person is told goes to `changes`; a failure that ends the join comes
    /// back.
    pub fn keep(
        &mut self,
        joining: bool,
        now: Instant,
        ask: Ask<'_>,
        changes: &mut Vec<Fallback>,
    ) -> Option<Failure> {
        let step = if self.stream.is_some() && self.failed.load(Ordering::Relaxed) {
            self.stream = None;
            self.route.lost(self.ticket, now)
        } else if let Some(asked) = self.asked.take_if(|a| a.signs.slow(now)) {
            let input = self.route.required();
            let chosen = asked.chosen;
            told::Asked { input, chosen }.slow(opener::SLOW);
            asked.signs.given_up.store(true, Ordering::Relaxed);
            return self.answered(asked, None, now, ask, changes);
        } else if self.stream.is_some() || self.asked.is_some() {
            return None;
        } else {
            let step = self.route.want(joining);
            if step.open.is_some() {
                step
            } else {
                self.route.tick(now)
            }
        };
        self.settle(step, ask, changes)
    }
    /// The answer to an open: its stream, or none when the device would not
    /// open. One the call no longer waits for is dropped, which closes it.
    pub fn opened(
        &mut self,
        ticket: u64,
        stream: Option<S>,
        now: Instant,
        ask: Ask<'_>,
        changes: &mut Vec<Fallback>,
    ) -> Option<Failure> {
        let asked = self.asked.take_if(|a| a.ticket == ticket)?;
        self.answered(asked, stream, now, ask, changes)
    }
    fn answered(
        &mut self,
        asked: Asked,
        stream: Option<S>,
        now: Instant,
        ask: Ask<'_>,
        changes: &mut Vec<Fallback>,
    ) -> Option<Failure> {
        let Asked { ticket, signs, .. } = asked;
        let denied = stream.is_none() && signs.denied.load(Ordering::Acquire);
        let result = match stream {
            Some(stream) => {
                self.stream = Some(stream);
                (self.ticket, self.failed) = (ticket, signs.failed);
                Ok(())
            }
            // A call under way asks again after a refusal too: access given
            // in the system's settings meanwhile is told to nobody.
            None if self.route.joining() && denied => Err(Failure::Denied),
            None => Err(Failure::Unavailable),
        };
        let step = self.route.opened(ticket, result, now);
        let told = changes.len();
        let ended = self.settle(step, ask, changes);
        // Why is still told, as the web tells the two apart.
        for change in &mut changes[told..] {
            if denied && *change == Fallback::Unavailable {
                *change = Fallback::Denied
            }
        }
        ended
    }
    /// The devices now plugged in, sorted, and the system's own. `steered`
    /// where the system itself moves a stream along with its own device, as a
    /// sound server on Linux does: opening it again would only break it off.
    pub fn inventory(
        &mut self,
        names: Vec<String>,
        system: Option<String>,
        steered: bool,
        ask: Ask<'_>,
        changes: &mut Vec<Fallback>,
    ) {
        let moved = !steered && self.system.as_ref().is_some_and(|s| *s != system);
        self.system = Some(system);
        let mut step = if steered {
            self.route.steered(names)
        } else {
            self.route.inventory(names)
        };
        if step.open.is_none() && moved && self.stream.is_some() && self.route.chosen().is_none() {
            step = self.route.reopen();
        }
        let _ = self.settle(step, ask, changes);
    }
    /// Whether an open was asked for and is not answered yet.
    pub fn waiting(&self) -> bool {
        self.asked.is_some()
    }
    fn give_up(&mut self) {
        if let Some(asked) = self.asked.take() {
            asked.signs.given_up.store(true, Ordering::Relaxed);
        }
    }
    fn settle(&mut self, step: Step, ask: Ask<'_>, changes: &mut Vec<Fallback>) -> Option<Failure> {
        changes.extend(match step.notice {
            Some(Notice::Missing(_) | Notice::Lost(_)) => Some(Fallback::Switched),
            Some(Notice::Unavailable | Notice::Denied) => Some(Fallback::Unavailable),
            Some(Notice::Back) => Some(Fallback::Back),
            Some(Notice::Kept { tried, device }) => Some(Fallback::Kept { tried, device }),
            None if step.forget => Some(Fallback::Forgotten),
            None => None,
        });
        if step.abort.is_some() {
            return step.abort;
        }
        if let Some(open) = step.open {
            if !open.beside {
                self.stream = None;
            }
            self.give_up();
            let chosen = open.device.is_some();
            let mut request = Request::new(open.device, open.ticket);
            request.beside = open.beside;
            self.asked = Some(Asked {
                ticket: open.ticket,
                chosen,
                signs: request.signs.clone(),
            });
            ask(request);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::{HashSet, VecDeque},
        rc::Rc,
        time::Duration,
    };

    /// Devices plugged in, the opens asked for, and the flags of the streams
    /// opened on them.
    #[derive(Default)]
    struct Host {
        plugged: HashSet<Option<String>>,
        /// The system keeps what is not plugged in from the app.
        refuses: bool,
        /// The system moves streams along with its own device.
        steers: bool,
        asked: VecDeque<Request>,
        opened: Vec<(Option<String>, Flag)>,
    }
    impl Host {
        fn with(names: &[Option<&str>]) -> Self {
            Self {
                plugged: names.iter().map(|n| n.map(str::to_string)).collect(),
                ..Self::default()
            }
        }
        /// Keeps a side as the call does, then answers what it asked for as
        /// the device thread does.
        fn keep(
            &mut self,
            side: &mut Side<()>,
            joining: bool,
            now: Instant,
            changes: &mut Vec<Fallback>,
        ) -> Option<Failure> {
            let ended = side.keep(joining, now, &mut |r| self.asked.push_back(r), changes);
            let answered = self.answer(side, now, changes);
            ended.or(answered)
        }
        fn answer(
            &mut self,
            side: &mut Side<()>,
            now: Instant,
            changes: &mut Vec<Fallback>,
        ) -> Option<Failure> {
            let mut ended = None;
            while let Some(r) = self.asked.pop_front() {
                // An open given up on before its turn is not made.
                if r.signs.given_up.load(Ordering::Relaxed) {
                    continue;
                }
                let stream = self
                    .plugged
                    .contains(&r.device)
                    .then(|| self.opened.push((r.device.clone(), r.signs.failed.clone())));
                r.signs.denied.store(self.refuses, Ordering::Release);
                let asked = &mut self.asked;
                let mut ask = |r| asked.push_back(r);
                let failure = side.opened(r.ticket, stream, now, &mut ask, changes);
                ended = ended.or(failure);
            }
            ended
        }
        fn last(&self) -> Option<Option<&str>> {
            self.opened.last().map(|(n, _)| n.as_deref())
        }
        /// Unplugs a device: its open stream fails.
        fn unplug(&mut self, name: Option<&str>) {
            self.plugged.remove(&name.map(str::to_string));
            for (n, flag) in &self.opened {
                if n.as_deref() == name {
                    flag.store(true, Ordering::Relaxed);
                }
            }
        }
    }

    #[test]
    fn a_missing_saved_microphone_does_not_stop_the_join() {
        let t = Instant::now();
        let mut host = Host::with(&[None]);
        let mut mic = Side::<()>::new(Route::microphone(Some("Headset".into())));
        let mut changes = vec![];
        assert_eq!(host.keep(&mut mic, true, t, &mut changes), None);
        assert_eq!(host.last(), Some(None));
        assert!(mic.stream.is_some());
        assert_eq!(changes, [Fallback::Switched]);
        assert_eq!(mic.route.chosen(), None);
        // Open, nothing more happens.
        assert_eq!(host.keep(&mut mic, false, t, &mut changes), None);
        assert_eq!((host.opened.len(), changes.len()), (1, 1));
    }

    #[test]
    fn no_microphone_at_all_ends_the_join_but_not_a_call_under_way() {
        let t = Instant::now();
        let mut host = Host::default();
        let mut mic = Side::<()>::new(Route::microphone(None));
        let mut changes = vec![];
        // Asking ends nothing; the answer that nothing opens does.
        let mut asked = VecDeque::new();
        assert_eq!(
            mic.keep(true, t, &mut |r| asked.push_back(r), &mut changes),
            None
        );
        host.asked = asked;
        let ended = host.answer(&mut mic, t, &mut changes);
        assert_eq!(ended, Some(Failure::Unavailable));
        // Unmuted later in the call, it is told and tried again.
        let mut mic = Side::<()>::new(Route::microphone(None));
        assert_eq!(host.keep(&mut mic, false, t, &mut changes), None);
        assert_eq!(changes, [Fallback::Unavailable]);
        let later = t + Duration::from_secs(1);
        host.plugged.insert(None);
        assert_eq!(host.keep(&mut mic, false, later, &mut changes), None);
        assert!(mic.stream.is_some());
        assert_eq!(changes, [Fallback::Unavailable, Fallback::Back]);
    }

    #[test]
    fn a_refused_microphone_ends_the_join_at_once_and_is_retried_in_a_call() {
        let t = Instant::now();
        // The system's would open: a refusal is not asked about twice.
        let mut host = Host::with(&[None]);
        host.refuses = true;
        let mut mic = Side::<()>::new(Route::microphone(Some("Headset".into())));
        let mut changes = vec![];
        let ended = host.keep(&mut mic, true, t, &mut changes);
        assert_eq!(ended, Some(Failure::Denied));
        assert!(host.opened.is_empty() && changes.is_empty());
        // Under way it is told, and asked for again.
        let mut host = Host {
            refuses: true,
            ..Host::default()
        };
        let mut mic = Side::<()>::new(Route::microphone(None));
        assert_eq!(host.keep(&mut mic, false, t, &mut changes), None);
        assert_eq!(changes, [Fallback::Denied]);
        host.plugged.insert(None);
        let later = t + Duration::from_secs(1);
        assert_eq!(host.keep(&mut mic, false, later, &mut changes), None);
        assert_eq!(changes, [Fallback::Denied, Fallback::Back]);
        // A chosen one gives way first, and the system's is refused as well.
        host.plugged.clear();
        let mut mic = Side::<()>::new(Route::microphone(Some("Headset".into())));
        changes.clear();
        assert_eq!(host.keep(&mut mic, false, t, &mut changes), None);
        assert_eq!(changes, [Fallback::Switched, Fallback::Denied]);
    }

    #[test]
    fn a_device_lost_in_the_call_gives_way_to_the_systems() {
        let t = Instant::now();
        let mut host = Host::with(&[None, Some("Headset")]);
        let mut speaker = Side::<()>::new(Route::speaker(Some("Headset".into())));
        let mut changes = vec![];
        host.keep(&mut speaker, true, t, &mut changes);
        assert_eq!((host.last(), changes.len()), (Some(Some("Headset")), 0));
        host.unplug(Some("Headset"));
        let later = t + Duration::from_secs(30);
        assert_eq!(host.keep(&mut speaker, false, later, &mut changes), None);
        assert_eq!(host.last(), Some(None));
        assert_eq!(changes, [Fallback::Switched]);
        // The system's own device going is reopened at once, and when that
        // fails too the call goes on and keeps trying.
        let later = later + Duration::from_secs(30);
        host.unplug(None);
        assert_eq!(host.keep(&mut speaker, false, later, &mut changes), None);
        assert!(speaker.stream.is_none());
        assert_eq!(changes, [Fallback::Switched, Fallback::Unavailable]);
        assert!(speaker.route.due().is_some());
    }

    #[test]
    fn a_choice_opens_beside_the_one_in_use_without_a_word() {
        let t = Instant::now();
        let mut host = Host::with(&[None, Some("USB")]);
        let mut mic = Side::<()>::new(Route::microphone(None));
        let mut changes = vec![];
        host.keep(&mut mic, true, t, &mut changes);
        // The one in use goes on until the other is open.
        host.choose(&mut mic, Some("USB"));
        assert!(mic.stream.is_some() && mic.waiting() && host.opened.len() == 1);
        host.keep(&mut mic, false, t, &mut changes);
        assert_eq!((host.last(), changes.len()), (Some(Some("USB")), 0));
        // A stream closed for a mute fails no more: its flag is forgotten.
        host.unplug(Some("USB"));
        mic.close();
        host.plugged.insert(Some("USB".into()));
        host.keep(&mut mic, false, t, &mut changes);
        assert_eq!((host.opened.len(), changes.len()), (3, 0));
    }

    #[test]
    fn an_open_given_up_on_is_neither_made_nor_taken() {
        let t = Instant::now();
        let mut mic = Side::<Rc<()>>::new(Route::microphone(None));
        let mut changes = vec![];
        let mut asked = VecDeque::new();
        // Muted while its open waits: it is not made.
        mic.keep(true, t, &mut |r| asked.push_back(r), &mut changes);
        let first = asked.pop_front().unwrap();
        mic.close();
        assert!(first.signs.given_up.load(Ordering::Relaxed));
        // One made all the same, as the thread had begun it, is dropped
        // when it comes, and the join is not ended by it either.
        let late = Rc::new(());
        let ended = mic.opened(
            first.ticket,
            Some(late.clone()),
            t,
            &mut |r| asked.push_back(r),
            &mut changes,
        );
        assert_eq!((ended, Rc::strong_count(&late)), (None, 1));
        assert!(mic.stream.is_none() && asked.is_empty() && changes.is_empty());
        // Nor is one asked for before the person chose another device.
        mic.keep(false, t, &mut |r| asked.push_back(r), &mut changes);
        let before = asked.pop_front().unwrap();
        mic.choose(Some("USB".into()), &mut |r| asked.push_back(r));
        let chosen = asked.pop_front().unwrap();
        assert_eq!(chosen.device.as_deref(), Some("USB"));
        mic.opened(
            before.ticket,
            Some(Rc::new(())),
            t,
            &mut |r| asked.push_back(r),
            &mut changes,
        );
        assert!(mic.stream.is_none());
        let usb = Rc::new(());
        mic.opened(
            chosen.ticket,
            Some(usb.clone()),
            t,
            &mut |r| asked.push_back(r),
            &mut changes,
        );
        assert_eq!(Rc::strong_count(&usb), 2);
        // While one waits, keeping asks for nothing more, and the one in use
        // goes on.
        mic.choose(None, &mut |r| asked.push_back(r));
        mic.keep(false, t, &mut |r| asked.push_back(r), &mut changes);
        assert_eq!((asked.len(), Rc::strong_count(&usb)), (1, 2));
        // It closes as soon as the other is open.
        let system = asked.pop_front().unwrap();
        let mut ask = |r| asked.push_back(r);
        mic.opened(system.ticket, Some(Rc::new(())), t, &mut ask, &mut changes);
        assert_eq!(Rc::strong_count(&usb), 1);
        // Muted, neither the one in use nor the one on its way stays.
        mic.choose(Some("USB".into()), &mut |r| asked.push_back(r));
        mic.close();
        assert!(mic.stream.is_none() && !mic.waiting());
        let given_up = asked.pop_front().unwrap().signs.given_up;
        assert!(given_up.load(Ordering::Relaxed));
        assert!(changes.is_empty());
    }

    #[test]
    fn a_microphone_that_will_not_open_leaves_the_call_on_the_one_before() {
        let t = Instant::now();
        let mut host = Host::with(&[None, Some("USB")]);
        let mut mic = Side::<()>::new(Route::microphone(Some("USB".into())));
        let mut changes = vec![];
        host.keep(&mut mic, true, t, &mut changes);
        host.choose(&mut mic, Some("gone"));
        host.keep(&mut mic, false, t, &mut changes);
        assert_eq!((host.last(), host.opened.len()), (Some(Some("USB")), 1));
        assert!(mic.stream.is_some());
        let kept = Fallback::Kept {
            tried: Some("gone".into()),
            device: Some("USB".into()),
        };
        assert_eq!(changes, [kept]);
        assert_eq!(mic.route.chosen(), Some("USB"));
        // Its own trouble is noticed as before, also while another opens.
        host.choose(&mut mic, Some("gone"));
        host.unplug(Some("USB"));
        host.keep(&mut mic, false, t, &mut changes);
        assert_eq!(
            (host.last(), &changes[1..]),
            (Some(None), &[Fallback::Switched][..])
        );
    }

    #[test]
    fn a_device_that_does_not_answer_is_given_up_on() {
        let t = Instant::now();
        let late = t + opener::SLOW;
        let mut changes = vec![];
        let mut asked = VecDeque::new();
        let mut mic = Side::<()>::new(Route::microphone(Some("Headset".into())));
        let mut keep = |mic: &mut Side<()>, now, changes: &mut _| {
            let ended = mic.keep(false, now, &mut |r| asked.push_back(r), changes);
            assert_eq!(ended, None);
            asked.pop_front()
        };
        let first = keep(&mut mic, t, &mut changes).unwrap();
        // Its turn, or the person's leave, is waited for.
        assert!(keep(&mut mic, late, &mut changes).is_none() && mic.waiting());
        first.signs.begun.set(t).unwrap();
        assert!(keep(&mut mic, late - Duration::from_millis(1), &mut changes).is_none());
        // Past that the system's takes its place, and the late answer is let
        // go of.
        let system = keep(&mut mic, late, &mut changes).unwrap();
        assert_eq!(
            (&system.device, &changes[..]),
            (&None, &[Fallback::Switched][..])
        );
        assert!(first.signs.given_up.load(Ordering::Relaxed));
        let mut ask = |r| asked.push_back(r);
        mic.opened(first.ticket, Some(()), late, &mut ask, &mut changes);
        assert!(mic.stream.is_none());
        mic.opened(system.ticket, Some(()), late, &mut ask, &mut changes);
        assert!(mic.stream.is_some() && asked.is_empty());
        // In place of one that works it changes nothing.
        mic.choose(Some("USB".into()), &mut |r| asked.push_back(r));
        asked[0].signs.begun.set(late).unwrap();
        let later = late + opener::SLOW;
        mic.keep(false, later, &mut |r| asked.push_back(r), &mut changes);
        assert!(mic.stream.is_some() && !mic.waiting() && asked.len() == 1);
        assert!(matches!(changes[1..], [Fallback::Kept { .. }]));
    }

    impl Host {
        fn choose(&mut self, side: &mut Side<()>, name: Option<&str>) {
            side.choose(name.map(str::to_owned), &mut |r| self.asked.push_back(r));
        }
        /// Lists the devices to a side as the device thread does, then
        /// answers what it asked for.
        fn inventory(
            &mut self,
            side: &mut Side<()>,
            names: &[&str],
            system: Option<&str>,
            changes: &mut Vec<Fallback>,
        ) {
            let names = names.iter().map(|n| n.to_string()).collect();
            let system = system.map(str::to_string);
            let mut ask = |r| self.asked.push_back(r);
            side.inventory(names, system, self.steers, &mut ask, changes);
            self.answer(side, Instant::now(), changes);
        }
    }

    #[test]
    fn a_system_that_moves_streams_itself_is_left_to_it() {
        let t = Instant::now();
        let mut host = Host::with(&[None, Some("USB")]);
        host.steers = true;
        let mut speaker = Side::<()>::new(Route::speaker(None));
        let mut changes = vec![];
        host.keep(&mut speaker, true, t, &mut changes);
        // Neither another device of the system's own nor one plugged in
        // breaks the stream off, which has gone along by itself.
        for (names, system) in [
            (&["Built-in"][..], "Built-in"),
            (&["Built-in", "Dock"], "Dock"),
            (&["Dock"], "Dock"),
        ] {
            host.inventory(&mut speaker, names, Some(system), &mut changes);
        }
        assert_eq!((host.opened.len(), changes.len()), (1, 0));
        // A chosen one that goes gives way as anywhere.
        host.choose(&mut speaker, Some("USB"));
        host.keep(&mut speaker, false, t, &mut changes);
        host.inventory(&mut speaker, &["Dock", "USB"], Some("Dock"), &mut changes);
        assert_eq!((host.opened.len(), changes.len()), (2, 0));
        host.inventory(&mut speaker, &["Dock"], Some("Dock"), &mut changes);
        assert_eq!(
            (host.last(), &changes[..]),
            (Some(None), &[Fallback::Switched][..])
        );
        // With nothing open a device plugged in is tried at once.
        host.unplug(None);
        let later = t + Duration::from_secs(30);
        host.keep(&mut speaker, false, later, &mut changes);
        assert!(speaker.stream.is_none());
        host.plugged.insert(None);
        host.inventory(&mut speaker, &["Dock", "USB"], Some("Dock"), &mut changes);
        assert!(speaker.stream.is_some());
        assert_eq!(changes[1..], [Fallback::Unavailable, Fallback::Back]);
    }

    #[test]
    fn the_systems_route_follows_the_system_and_a_named_choice_stays() {
        let t = Instant::now();
        let mut host = Host::with(&[None, Some("USB")]);
        let mut speaker = Side::<()>::new(Route::speaker(None));
        let mut changes = vec![];
        host.keep(&mut speaker, true, t, &mut changes);
        // The first list is only learnt.
        host.inventory(&mut speaker, &["Built-in"], Some("Built-in"), &mut changes);
        assert_eq!(host.opened.len(), 1);
        // The system moving to another device of its own moves the call, and
        // the stream it leaves goes on until the next is open.
        let mut asked = VecDeque::new();
        let (names, system) = (vec!["Built-in".to_string()], Some("Dock".to_string()));
        let mut ask = |r| asked.push_back(r);
        speaker.inventory(names, system, false, &mut ask, &mut changes);
        assert!(speaker.stream.is_some() && asked.len() == 1);
        host.asked = asked;
        host.answer(&mut speaker, t, &mut changes);
        assert!(speaker.stream.is_some());
        // So does a device plugged in, which may have become the system's.
        host.inventory(
            &mut speaker,
            &["Built-in", "USB"],
            Some("Dock"),
            &mut changes,
        );
        assert_eq!((host.opened.len(), changes.len()), (3, 0));
        // A named choice is left alone.
        let mut mic = Side::<()>::new(Route::microphone(Some("USB".into())));
        host.keep(&mut mic, true, t, &mut changes);
        host.inventory(
            &mut mic,
            &["Built-in", "USB"],
            Some("Built-in"),
            &mut changes,
        );
        host.inventory(&mut mic, &["Built-in", "USB"], Some("Dock"), &mut changes);
        host.inventory(
            &mut mic,
            &["Built-in", "Dock", "USB"],
            Some("Dock"),
            &mut changes,
        );
        assert_eq!(host.last(), Some(Some("USB")));
        assert_eq!((host.opened.len(), changes.len()), (4, 0));
    }

    #[test]
    fn a_choice_gone_while_unused_is_forgotten_without_a_word() {
        let t = Instant::now();
        let mut host = Host::with(&[None, Some("USB")]);
        let mut mic = Side::<()>::new(Route::microphone(Some("USB".into())));
        let mut changes = vec![];
        host.keep(&mut mic, true, t, &mut changes);
        host.inventory(
            &mut mic,
            &["Built-in", "USB"],
            Some("Built-in"),
            &mut changes,
        );
        // Muted, it goes: the choice is forgotten and nothing is opened.
        mic.close();
        host.inventory(&mut mic, &["Built-in"], Some("Built-in"), &mut changes);
        assert_eq!(changes, [Fallback::Forgotten]);
        assert_eq!((mic.route.chosen(), host.opened.len()), (None, 1));
        // In use, its going is told, and the system's takes its place.
        let mut mic = Side::<()>::new(Route::microphone(Some("USB".into())));
        host.plugged.insert(Some("USB".into()));
        host.keep(&mut mic, true, t, &mut changes);
        host.inventory(
            &mut mic,
            &["Built-in", "USB"],
            Some("Built-in"),
            &mut changes,
        );
        host.inventory(&mut mic, &["Built-in"], Some("Built-in"), &mut changes);
        assert_eq!(changes, [Fallback::Forgotten, Fallback::Switched]);
        assert_eq!(host.last(), Some(None));
    }
}
