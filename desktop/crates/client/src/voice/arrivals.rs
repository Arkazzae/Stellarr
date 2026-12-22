//! Whose sound really arrives, told as the web tells it (webrtcSfuHealth.ts):
//! by packets that keep coming on the section the media server gave a
//! person's microphone, looked at every few seconds. Everyone who is not
//! muted sends some, silent or not, and a packet counts before it is
//! decrypted, so neither a quiet person nor one whose keys are missing is
//! taken for lost. A muted person is excused, and a deafened one is muted.
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

/// The web's steady round (webrtcHealth.ts, DEFAULT_STATS_INTERVAL_MS).
const ROUND: Duration = Duration::from_secs(3);
/// How long a person's sound may take to arrive once the connection is up
/// and they are there (webrtcSfu.ts, DEFAULT_ARRIVAL_GRACE_MS). It counts
/// from the end of a mute too: the web is sent a muted person's silence all
/// along, while here their sound is asked for again first.
const GRACE: Duration = Duration::from_secs(3);
/// A section with nothing new is judged again only this long after its last
/// judgement (MIN_JUDGED_GAP_MS): silence comes a packet every 400 ms.
const GAP: Duration = Duration::from_millis(500);

struct Person {
    muted: bool,
    /// Since when their sound is awaited.
    since: Instant,
}

#[derive(Default)]
pub(super) struct Arrivals {
    /// When the connection last came up; none while it is down.
    up: Option<Instant>,
    /// Everyone else in the call.
    people: HashMap<String, Person>,
    /// Packets received on each section, and how many there were when it was
    /// last judged.
    packets: HashMap<String, u64>,
    judged: HashMap<String, (u64, Instant)>,
    /// Whose sound arrived in the last round, or needs not.
    arriving: HashSet<String>,
    /// When the round began, and when it is due to end.
    round: Option<(Instant, Instant)>,
    /// When, late enough in the round, anything at all first came from the
    /// media server.
    carried: Option<Instant>,
    missing: bool,
}

impl Arrivals {
    /// Who else is in the call, and whether they are muted.
    pub fn people<'a>(&mut self, now: Instant, all: impl Iterator<Item = (&'a str, bool)>) {
        let mut before = std::mem::take(&mut self.people);
        for (user, muted) in all {
            let since = match before.remove(user) {
                Some(p) if muted || !p.muted => p.since,
                _ => now,
            };
            self.people.insert(user.into(), Person { muted, since });
        }
        self.arriving.retain(|user| self.people.contains_key(user));
    }
    /// Something came from the media server: media, a report on it, or the
    /// answer to a check of the connection, which is due every three seconds.
    pub fn carried(&mut self, now: Instant) {
        if self.round.is_some_and(|(began, _)| now >= began + GAP) {
            self.carried.get_or_insert(now);
        }
    }
    /// A packet of sound came on the section `mid`, whatever it holds.
    pub fn packet(&mut self, mid: &str) {
        if let Some(n) = self.packets.get_mut(mid) {
            *n += 1
        } else {
            self.packets.insert(mid.into(), 1);
        }
    }
    /// The connection ended: nothing that came on it says anything about
    /// the next.
    pub fn forget(&mut self) {
        (self.up, self.round, self.carried) = (None, None, None);
        self.packets.clear();
        self.judged.clear();
        self.arriving.clear();
    }
    /// Looks at what arrived, when it is time to. `up` says that the
    /// connection stands and carries the call; `microphones` names each
    /// section that carries a person's voice, and the person. Whether
    /// somebody's sound is missing, when that changed, and again each round
    /// for as long as it is.
    pub fn look<'a>(
        &mut self,
        now: Instant,
        up: bool,
        microphones: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> Option<bool> {
        if !up {
            if self.up.is_some() {
                self.forget();
            }
            return std::mem::take(&mut self.missing).then_some(false);
        }
        let up = *self.up.get_or_insert(now);
        let (_, due) = *self.round.get_or_insert((now, now + ROUND));
        // Without anything from the media server it is the connection's fault
        // and nobody's in particular, though that is only found to be lost
        // some twenty seconds on, where a browser takes about five. So a round
        // lasts until something came late enough in it for each sound before
        // that to have been counted, and long enough for each that begins
        // again with it.
        let carried = self.carried.is_some_and(|at| now >= at + GAP);
        if now < due || !carried {
            // Whoever was missing may have left or muted since.
            let over = self.missing && !self.absent(now, up);
            self.missing &= !over;
            return over.then_some(false);
        }
        self.judge(now, microphones);
        // The next round is no later than when somebody's time is up.
        let ends = self.waiting(up).filter(|end| *end > now);
        self.round = Some((now, ends.fold(now + ROUND, Instant::min)));
        self.carried = None;
        let missing = self.absent(now, up);
        (std::mem::replace(&mut self.missing, missing) || missing).then_some(missing)
    }
    fn judge<'a>(&mut self, now: Instant, microphones: impl Iterator<Item = (&'a str, &'a str)>) {
        let before = std::mem::take(&mut self.judged);
        let mut arriving = HashSet::new();
        for (mid, user) in microphones {
            let packets = self.packets.get(mid).copied().unwrap_or(0);
            let last = before.get(mid);
            let more = packets > last.map_or(0, |l| l.0);
            let soon = last.filter(|l| !more && now.saturating_duration_since(l.1) < GAP);
            self.judged
                .insert(mid.into(), soon.copied().unwrap_or((packets, now)));
            if more || (soon.is_some() && self.arriving.contains(user)) {
                arriving.insert(user.to_owned());
            }
        }
        let muted = self.people.iter().filter(|(_, p)| p.muted);
        arriving.extend(muted.map(|(user, _)| user.clone()));
        self.arriving = arriving;
    }
    /// When the time of each person not heard yet is up.
    fn waiting(&self, up: Instant) -> impl Iterator<Item = Instant> {
        self.people
            .iter()
            .filter(|(user, p)| !p.muted && !self.arriving.contains(*user))
            .map(move |(_, p)| p.since.max(up) + GRACE)
    }
    fn absent(&self, now: Instant, up: Instant) -> bool {
        self.waiting(up).any(|end| end <= now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A call watched on a clock of its own, a look every 20 ms. Each person
    /// `x` has their voice on the section `mx`.
    struct Call {
        it: Arrivals,
        start: Instant,
        ms: u64,
        up: bool,
        mics: Vec<&'static str>,
        /// Whose packets come, and every how many ms.
        sending: Vec<(&'static str, u64)>,
        /// The media server answers the checks of the connection.
        answers: bool,
        told: Vec<(u64, bool)>,
    }
    fn call(people: &[(&'static str, bool)]) -> Call {
        let mut call = Call {
            it: Arrivals::default(),
            start: Instant::now(),
            ms: 0,
            up: true,
            mics: people.iter().map(|(user, _)| *user).collect(),
            sending: vec![],
            answers: true,
            told: vec![],
        };
        call.people(people);
        call
    }
    impl Call {
        fn people(&mut self, people: &[(&'static str, bool)]) {
            let now = self.start + Duration::from_millis(self.ms);
            self.it.people(now, people.iter().copied());
        }
        /// Runs for `ms`; what was told of it, without the repeats.
        fn run(&mut self, ms: u64) -> Vec<(u64, bool)> {
            let from = self.told.len();
            for _ in 0..ms / 20 {
                let now = self.start + Duration::from_millis(self.ms);
                if self.answers && self.ms.is_multiple_of(2_900) {
                    self.it.carried(now)
                }
                for (user, every) in &self.sending {
                    if self.ms.is_multiple_of(*every) {
                        self.it.carried(now);
                        self.it.packet(&format!("m{user}"));
                    }
                }
                let mids: Vec<_> = self.mics.iter().map(|u| (format!("m{u}"), *u)).collect();
                let mics = mids.iter().map(|(mid, user)| (mid.as_str(), *user));
                if let Some(missing) = self.it.look(now, self.up, mics)
                    && self.told.last().is_some_and(|(_, m)| *m) != missing
                {
                    self.told.push((self.ms, missing));
                }
                self.ms += 20;
            }
            self.told[from..].to_vec()
        }
    }

    #[test]
    fn a_sound_that_never_comes_is_missed_after_three_seconds() {
        let mut call = call(&[("a", false), ("b", false)]);
        call.sending = vec![("a", 20)];
        assert_eq!(call.run(20_000), [(3_000, true)]);
        // It comes after all: the next round takes the word back.
        call.sending.push(("b", 20));
        let told = call.run(4_000);
        assert!(
            matches!(told[..], [(at, false)] if at <= 23_000),
            "{told:?}"
        );
        // One that stops is missed by the second round after.
        call.sending.pop();
        let told = call.run(7_000);
        assert!(matches!(told[..], [(at, true)] if at <= 30_000), "{told:?}");
        // Somebody the media server names no section for is missing too.
        let mut call = super::tests::call(&[("a", false)]);
        call.mics.clear();
        assert_eq!(call.run(4_000), [(3_400, true)]);
    }
    #[test]
    fn a_silent_person_is_heard_by_their_silence() {
        let mut call = call(&[("a", false), ("b", false)]);
        call.sending = vec![("a", 20), ("b", 400)];
        assert_eq!(call.run(60_000), []);
        // Others come and go meanwhile, each with a round of their own.
        for n in 0..40 {
            call.sending.retain(|(user, _)| *user != "c");
            call.mics.retain(|user| *user != "c");
            if n % 2 == 0 {
                call.people(&[("a", false), ("b", false), ("c", false)]);
                call.mics.push("c");
                call.sending.push(("c", 400));
            } else {
                call.people(&[("a", false), ("b", false)]);
            }
            assert_eq!(call.run(1_140 + n * 20), []);
        }
    }
    #[test]
    fn a_muted_or_deafened_person_is_not_missed() {
        // A deafened person is told of as muted.
        let mut call = call(&[("a", true)]);
        assert_eq!(call.run(20_000), []);
        // Their sound is asked for once they unmute, and may take its time.
        for wait in [0, 1_000, 2_500] {
            call.sending.clear();
            call.mics.clear();
            call.people(&[("a", false)]);
            assert_eq!(call.run(wait), []);
            call.mics.push("a");
            call.sending = vec![("a", 400)];
            assert_eq!(call.run(9_000), []);
            call.people(&[("a", true)]);
            call.sending.clear();
            assert_eq!(call.run(7_500), []);
        }
        // Missed, then muted: the word is taken back at once.
        call.people(&[("a", false)]);
        assert_eq!(call.run(7_000).len(), 1);
        call.people(&[("a", true)]);
        let at = call.ms;
        assert_eq!(call.run(100), [(at, false)]);
        // The same when they leave.
        call.people(&[("a", false)]);
        assert_eq!(call.run(7_000).len(), 1);
        call.people(&[]);
        let at = call.ms;
        assert_eq!(call.run(100), [(at, false)]);
    }
    #[test]
    fn somebody_who_joins_has_time_to_arrive() {
        let mut call = call(&[("a", false)]);
        call.sending = vec![("a", 20)];
        assert_eq!(call.run(10_100), []);
        call.people(&[("a", false), ("b", false)]);
        assert_eq!(call.run(2_500), []);
        call.mics.push("b");
        call.sending.push(("b", 400));
        assert_eq!(call.run(20_000), []);
        // Another never arrives, and is missed when their time is up.
        call.people(&[("a", false), ("b", false), ("c", false)]);
        let at = call.ms;
        assert_eq!(call.run(9_000), [(at + 3_000, true)]);
    }
    #[test]
    fn nothing_is_said_while_the_connection_is_down() {
        let mut call = call(&[("a", false)]);
        call.sending = vec![("a", 20)];
        assert_eq!(call.run(10_000), []);
        // Down for long, then up with sections that count from nothing.
        (call.up, call.sending) = (false, vec![]);
        assert_eq!(call.run(20_000), []);
        call.up = true;
        assert_eq!(call.run(2_500), []);
        call.sending = vec![("a", 400)];
        assert_eq!(call.run(20_000), []);
        // A word already said goes with the connection, and the next one
        // has its own time.
        call.sending.clear();
        assert_eq!(call.run(7_000).len(), 1);
        call.up = false;
        let at = call.ms;
        assert_eq!(call.run(100), [(at, false)]);
        call.up = true;
        let time = call.ms + 3_000..call.ms + 4_000;
        let told = call.run(4_000);
        let missed = matches!(told[..], [(at, true)] if time.contains(&at));
        assert!(missed, "{told:?}");
    }
    #[test]
    fn a_media_server_that_falls_silent_is_nobodys_missing_sound() {
        let mut call = call(&[("a", false), ("b", true)]);
        // Nothing comes any more, at any moment of a round, long before the
        // connection is given up.
        for n in 0..60 {
            (call.sending, call.answers) = (vec![("a", 20 + n % 2 * 380)], true);
            assert_eq!(call.run(10_000 + n * 60), []);
            call.sending.clear();
            call.answers = false;
            assert_eq!(call.run([1_000, 4_000, 25_000][n as usize % 3]), []);
        }
        // It answers and one voice does not come: that one is missed.
        call.answers = true;
        let told = call.run(9_000);
        assert!(matches!(told[..], [(_, true)]), "{told:?}");
        // Silence then takes nothing back.
        call.answers = false;
        assert_eq!(call.run(10_000), []);
    }
    #[test]
    fn a_section_handed_on_is_judged_by_what_comes_next() {
        let mut call = call(&[("a", false)]);
        call.sending = vec![("a", 20)];
        assert_eq!(call.run(10_000), []);
        // The section `ma` is the next person's: what came before is not theirs.
        call.people(&[("b", false)]);
        call.mics.clear();
        call.sending.clear();
        let now = call.start + Duration::from_millis(call.ms);
        let mut told = vec![];
        for ms in (0..9_000).step_by(20) {
            let at = now + Duration::from_millis(ms);
            call.it.carried(at);
            told.extend(call.it.look(at, true, [("ma", "b")].into_iter()));
        }
        assert_eq!(told.first(), Some(&true));
        call.it.packet("ma");
        let late = now + Duration::from_secs(20);
        call.it.carried(late);
        assert_eq!(
            call.it.look(late, true, [("ma", "b")].into_iter()),
            Some(false)
        );
    }
}
