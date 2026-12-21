//! One of a call's two audio devices: its stream, and the web's rule for
//! which device that is (`media::route`) carried out as the call goes. A
//! device that fails gives way or is retried; only a join's first
//! microphone may end the call, as on the web.
use super::{
    super::{
        devices::Fallback,
        media::route::{Failure, Notice, Route, Step},
    },
    Flag,
};
use std::{sync::atomic::Ordering, time::Instant};

pub(in crate::voice) struct Side<S> {
    pub route: Route,
    pub stream: Option<S>,
    /// The open stream's ticket and the flag its error callback raises.
    ticket: u64,
    failed: Flag,
}

impl<S> Side<S> {
    pub fn new(route: Route) -> Self {
        Self {
            route,
            stream: None,
            ticket: 0,
            failed: Flag::default(),
        }
    }
    pub fn close(&mut self) {
        self.stream = None;
        self.route.close();
    }
    /// The person chose another device: the next `keep` opens it.
    pub fn choose(&mut self, device: Option<String>) {
        self.close();
        let _ = self.route.choose(device);
    }
    /// Keeps the device open while the call wants it: opens it, reopens a
    /// failed one, or retries once a pause is over. `open` starts a stream
    /// on a device, none for the system's, and raises the flag it is handed
    /// when the stream fails later. What the person is told goes to
    /// `changes`; a failure that ends the join comes back.
    pub fn keep(
        &mut self,
        joining: bool,
        now: Instant,
        open: &mut dyn FnMut(Option<&str>, Flag) -> Option<S>,
        changes: &mut Vec<Fallback>,
    ) -> Option<Failure> {
        let step = if self.stream.is_some() {
            if !self.failed.load(Ordering::Relaxed) {
                return None;
            }
            self.stream = None;
            self.route.lost(self.ticket, now)
        } else {
            let step = self.route.want(joining);
            if step.open.is_some() {
                step
            } else {
                self.route.tick(now)
            }
        };
        self.settle(step, now, open, changes)
    }
    fn settle(
        &mut self,
        mut step: Step,
        now: Instant,
        open: &mut dyn FnMut(Option<&str>, Flag) -> Option<S>,
        changes: &mut Vec<Fallback>,
    ) -> Option<Failure> {
        loop {
            changes.extend(match step.notice {
                Some(Notice::Missing(_) | Notice::Lost(_)) => Some(Fallback::Switched),
                Some(Notice::Unavailable | Notice::Denied) => Some(Fallback::Unavailable),
                Some(Notice::Back) => Some(Fallback::Back),
                None => None,
            });
            if step.abort.is_some() {
                return step.abort;
            }
            let next = step.open?;
            let failed = Flag::default();
            self.stream = open(next.device.as_deref(), failed.clone());
            let result = match self.stream {
                Some(_) => {
                    (self.ticket, self.failed) = (next.ticket, failed);
                    Ok(())
                }
                None => Err(Failure::Unavailable),
            };
            step = self.route.opened(next.ticket, result, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::HashSet, time::Duration};

    /// Devices plugged in, and the flags of the streams opened on them.
    #[derive(Default)]
    struct Host {
        plugged: HashSet<Option<String>>,
        opened: Vec<(Option<String>, Flag)>,
    }
    impl Host {
        fn with(names: &[Option<&str>]) -> Self {
            Self {
                plugged: names.iter().map(|n| n.map(str::to_string)).collect(),
                opened: vec![],
            }
        }
        fn open(&mut self) -> impl FnMut(Option<&str>, Flag) -> Option<()> + '_ {
            |name: Option<&str>, flag: Flag| {
                let name = name.map(str::to_string);
                self.plugged.contains(&name).then(|| {
                    self.opened.push((name, flag));
                })
            }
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
        assert_eq!(mic.keep(true, t, &mut host.open(), &mut changes), None);
        assert_eq!(host.last(), Some(None));
        assert!(mic.stream.is_some());
        assert_eq!(changes, [Fallback::Switched]);
        assert_eq!(mic.route.chosen(), None);
        // Open, nothing more happens.
        assert_eq!(mic.keep(false, t, &mut host.open(), &mut changes), None);
        assert_eq!((host.opened.len(), changes.len()), (1, 1));
    }

    #[test]
    fn no_microphone_at_all_ends_the_join_but_not_a_call_under_way() {
        let t = Instant::now();
        let mut host = Host::default();
        let mut mic = Side::<()>::new(Route::microphone(None));
        let mut changes = vec![];
        let ended = mic.keep(true, t, &mut host.open(), &mut changes);
        assert_eq!(ended, Some(Failure::Unavailable));
        // Unmuted later in the call, it is told and tried again.
        let mut mic = Side::<()>::new(Route::microphone(None));
        assert_eq!(mic.keep(false, t, &mut host.open(), &mut changes), None);
        assert_eq!(changes, [Fallback::Unavailable]);
        let later = t + Duration::from_secs(1);
        host.plugged.insert(None);
        assert_eq!(mic.keep(false, later, &mut host.open(), &mut changes), None);
        assert!(mic.stream.is_some());
        assert_eq!(changes, [Fallback::Unavailable, Fallback::Back]);
    }

    #[test]
    fn a_device_lost_in_the_call_gives_way_to_the_systems() {
        let t = Instant::now();
        let mut host = Host::with(&[None, Some("Headset")]);
        let mut speaker = Side::<()>::new(Route::speaker(Some("Headset".into())));
        let mut changes = vec![];
        speaker.keep(true, t, &mut host.open(), &mut changes);
        assert_eq!((host.last(), changes.len()), (Some(Some("Headset")), 0));
        host.unplug(Some("Headset"));
        let later = t + Duration::from_secs(30);
        assert_eq!(
            speaker.keep(false, later, &mut host.open(), &mut changes),
            None
        );
        assert_eq!(host.last(), Some(None));
        assert_eq!(changes, [Fallback::Switched]);
        // The system's own device going is reopened at once, and when that
        // fails too the call goes on and keeps trying.
        let later = later + Duration::from_secs(30);
        host.unplug(None);
        assert_eq!(
            speaker.keep(false, later, &mut host.open(), &mut changes),
            None
        );
        assert!(speaker.stream.is_none());
        assert_eq!(changes, [Fallback::Switched, Fallback::Unavailable]);
        assert!(speaker.route.due().is_some());
    }

    #[test]
    fn a_choice_opens_on_the_next_keep_without_a_word() {
        let t = Instant::now();
        let mut host = Host::with(&[None, Some("USB")]);
        let mut mic = Side::<()>::new(Route::microphone(None));
        let mut changes = vec![];
        mic.keep(true, t, &mut host.open(), &mut changes);
        mic.choose(Some("USB".into()));
        assert!(mic.stream.is_none());
        mic.keep(false, t, &mut host.open(), &mut changes);
        assert_eq!((host.last(), changes.len()), (Some(Some("USB")), 0));
        // A stream closed for a mute fails no more: its flag is forgotten.
        host.unplug(Some("USB"));
        mic.close();
        host.plugged.insert(Some("USB".into()));
        mic.keep(false, t, &mut host.open(), &mut changes);
        assert_eq!((host.opened.len(), changes.len()), (3, 0));
    }
}
