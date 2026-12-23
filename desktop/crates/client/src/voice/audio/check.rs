//! The settings' microphone and speaker checks. The microphone opens on the
//! thread the calls' devices open on, and what it hears goes through the
//! call's own chain and stops there: the meter shows what the call's
//! detector makes of it, and nothing is sent or played back.
use super::{
    player::{self, Feed, Route as Way},
    processing::{Capture, Playback},
    ring::Reader,
    sound::Pair,
    source::Source,
    *,
};
use crate::voice::check::{Check, Reading, Trouble};
use std::sync::mpsc::RecvTimeoutError;

/// How often the peak's marker falls back towards the level, and by how
/// much, as the web's (useMicTest.ts).
const FALL: Duration = Duration::from_millis(90);
const DROP: f32 = 0.06;
/// A microphone that gives nothing for this long has failed.
const SILENT: Duration = Duration::from_secs(3);
/// The clip the web plays (public/sounds), over and over. It has one side.
const CLIP: &[u8] = include_bytes!("../../../../../../web/public/sounds/voice-playback-test.mp3");

/// What a check listens with; it follows the settings while it runs.
#[derive(Debug, Clone, Default, PartialEq)]
struct Wanted {
    tuning: Tuning,
    device: Option<String>,
}
#[derive(Debug, Default)]
struct Shared {
    stop: AtomicBool,
    wanted: Mutex<Wanted>,
    state: Mutex<Check<Reading>>,
}
impl Shared {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
    /// Whether another device than this one is chosen now.
    fn moved(&self, device: &Option<String>) -> bool {
        self.wanted.lock().unwrap().device != *device
    }
    fn tell(&self, state: Check<Reading>) {
        *self.state.lock().unwrap() = state;
    }
}
/// A microphone check under way; it lets the device go when dropped.
#[derive(Debug)]
pub(in crate::voice) struct Microphone(Arc<Shared>);
impl Drop for Microphone {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::Release);
    }
}
impl Microphone {
    pub fn start(tuning: Tuning, device: Option<String>) -> Option<Self> {
        let shared = Arc::new(Shared {
            wanted: Mutex::new(Wanted { tuning, device }),
            state: Mutex::new(Check::Opening),
            ..Default::default()
        });
        let heard = shared.clone();
        std::thread::Builder::new()
            .name("microphone-check".into())
            .spawn(move || listen(&heard, |device| open(device, &heard)))
            .ok()?;
        Some(Self(shared))
    }
    /// What the check goes on with. The gain and the dial move in place;
    /// another device or processor is opened or made anew.
    pub fn follow(&self, tuning: Tuning, device: &Option<String>) {
        let mut wanted = self.0.wanted.lock().unwrap();
        wanted.tuning = tuning;
        wanted.device.clone_from(device);
    }
    pub fn state(&self) -> Check<Reading> {
        self.0.state.lock().unwrap().clone()
    }
}
/// Opens a microphone as a call does. It gives up on one that takes too long,
/// and once stopped or another is chosen.
fn open(device: Option<String>, shared: &Shared) -> Result<(Source, Flag), Trouble> {
    let (answer, answers) = channel();
    let ask = Ask {
        input: true,
        everywhere: false,
        request: Request::new(device.clone(), 0),
    };
    let signs = ask.request.signs.clone();
    opener::open(ask, &answer);
    let waits = || !shared.stopped() && !shared.moved(&device) && !signs.slow(Instant::now());
    loop {
        match answers.recv_timeout(Duration::from_millis(20)) {
            Ok(Answer::Opened { opened, .. }) => {
                return opened
                    .and_then(Opened::microphone)
                    .map(|source| (source, signs.failed.clone()))
                    .ok_or(if signs.denied.load(Ordering::Acquire) {
                        Trouble::Denied
                    } else {
                        Trouble::Failed
                    });
            }
            Ok(Answer::Listed(_) | Answer::Unlisted) => {}
            Err(RecvTimeoutError::Timeout) if waits() => {}
            Err(_) => {
                signs.given_up.store(true, Ordering::Release);
                return Err(Trouble::Failed);
            }
        }
    }
}
/// An open microphone's sound, as it comes.
trait Hears {
    fn heard(&mut self) -> &mut Reader;
}
impl Hears for Source {
    fn heard(&mut self) -> &mut Reader {
        self.frames()
    }
}
/// The level, its peak, and whether the call would take it for speech.
struct Meter {
    chain: Capture,
    tuning: Tuning,
    peak: f32,
    fell: Instant,
}
impl Meter {
    fn new(tuning: Tuning) -> Self {
        Self {
            chain: Capture::listening(tuning),
            tuning,
            peak: 0.,
            fell: Instant::now(),
        }
    }
    fn retune(&mut self, tuning: Tuning) {
        if tuning == self.tuning {
            return;
        }
        if Capture::rebuilds((self.tuning, false), (tuning, false)) {
            self.chain = Capture::listening(tuning);
        } else {
            self.chain.retune(tuning);
        }
        self.tuning = tuning;
    }
    fn hear(&mut self, frame: &mut [f32; N], now: Instant) -> Option<Reading> {
        self.chain.process(frame, None).ok()?;
        let post = self.chain.heard()?;
        let level = f32::from(post.eighths) / 8.;
        while now.duration_since(self.fell) >= FALL {
            self.fell += FALL;
            self.peak -= DROP;
        }
        self.peak = self.peak.max(level);
        Some(Reading {
            level,
            peak: self.peak,
            speaking: post.speaking,
        })
    }
}
/// Listens until stopped. A microphone that fails says so, and is tried
/// again only once another is chosen or the check is started anew.
fn listen<S: Hears>(
    shared: &Shared,
    mut open: impl FnMut(Option<String>) -> Result<(S, Flag), Trouble>,
) {
    while !shared.stopped() {
        let Wanted { tuning, device } = shared.wanted.lock().unwrap().clone();
        let changed = || shared.moved(&device);
        shared.tell(Check::Opening);
        let trouble = match open(device.clone()) {
            Err(trouble) => trouble,
            Ok((mut source, failed)) => {
                let mut meter = Meter::new(tuning);
                let mut last = Instant::now();
                loop {
                    if shared.stopped() || changed() {
                        break;
                    }
                    if failed.load(Ordering::Acquire) || last.elapsed() > SILENT {
                        break;
                    }
                    meter.retune(shared.wanted.lock().unwrap().tuning);
                    while source.heard().available() >= N {
                        let (mut frame, mut filled) = ([0.; N], 0);
                        source.heard().read(N, |s| {
                            frame[filled] = s;
                            filled += 1;
                        });
                        last = Instant::now();
                        if let Some(reading) = meter.hear(&mut frame, last) {
                            shared.tell(Check::On(reading));
                        }
                    }
                    std::thread::sleep(Duration::from_millis(8));
                }
                Trouble::Failed
            }
        };
        if shared.stopped() || changed() {
            continue;
        }
        shared.tell(Check::Failed(trouble));
        while !shared.stopped() && !changed() {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// The speaker's check: the web's clip, in a loop, through what the call
/// plays voices through. It plays on the chosen speaker, and into the call's
/// own mixer in one.
pub(in crate::voice) struct Speaker {
    feed: Feed,
    tuning: Arc<Mutex<Tuning>>,
    failed: bool,
}
impl std::fmt::Debug for Speaker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Speaker").finish_non_exhaustive()
    }
}
fn level(tuning: Tuning) -> f32 {
    f32::from(tuning.output_volume) / 100.
}
impl Speaker {
    pub fn start(tuning: Tuning) -> Option<Self> {
        Self::on(Way::Tap, tuning)
    }
    fn on(way: Way, tuning: Tuning) -> Option<Self> {
        let live = Arc::new(Mutex::new(tuning));
        let heard = live.clone();
        let feed = Feed::start(way, 0., level(tuning), move |feed| {
            let mut clip = Vec::new();
            player::decode(CLIP, 0., |block| {
                clip.extend(block.iter().map(|[left, _]| *left));
                Ok(())
            })?;
            over_and_over(&clip, &heard, feed)
        })
        .ok()?;
        Some(Self {
            feed,
            tuning: live,
            failed: false,
        })
    }
    pub fn follow(&self, tuning: Tuning) {
        *self.tuning.lock().unwrap() = tuning;
        self.feed.level(level(tuning));
    }
    pub fn poll(&mut self) {
        // It never ends of itself, so an end is a speaker that would not open.
        self.failed |= self.feed.poll().is_some();
    }
    pub fn state(&self) -> Check<()> {
        if self.failed {
            Check::Failed(Trouble::Failed)
        } else {
            Check::On(())
        }
    }
}
fn over_and_over(
    clip: &[f32],
    tuning: &Mutex<Tuning>,
    feed: &mut dyn FnMut(&[Pair]) -> ResultWire<()>,
) -> ResultWire<()> {
    if clip.is_empty() {
        return Err(player::UNREADABLE);
    }
    let curve = |t: Tuning| (t.profile, t.eq, t.compression);
    let mut now = *tuning.lock().unwrap();
    let mut chain = Playback::new(now);
    loop {
        for block in clip.chunks(N) {
            let next = *tuning.lock().unwrap();
            if curve(next) != curve(now) {
                chain = Playback::new(next);
            }
            now = next;
            let mut pcm = block.to_vec();
            chain.process(&mut pcm);
            let pairs: Vec<Pair> = pcm.into_iter().map(|s| [s; 2]).collect();
            feed(&pairs)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{processing::room_then_voice, ring::ring, *};

    struct Fake(Reader);
    impl Hears for Fake {
        fn heard(&mut self) -> &mut Reader {
            &mut self.0
        }
    }
    fn until(shared: &Shared, what: impl Fn(&Check<Reading>) -> bool) {
        let started = Instant::now();
        while !what(&shared.state.lock().unwrap()) {
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "still {:?}",
                shared.state.lock().unwrap()
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn the_meter_shows_a_quiet_room_and_a_voice_apart() {
        let mut meter = Meter::new(Tuning::default());
        let mut now = Instant::now();
        let mut readings = vec![];
        for chunk in room_then_voice(100, 50).as_chunks::<N>().0 {
            now += Duration::from_millis(20);
            readings.extend(meter.hear(&mut chunk.clone(), now));
        }
        let room = readings[40];
        let voice = *readings.last().unwrap();
        assert!(!room.speaking && voice.speaking);
        assert!(voice.level > room.level, "{voice:?} over {room:?}");
        // The room again: the marker stays above the level and falls to it.
        let quiet: Vec<_> = room_then_voice(100, 100)
            .as_chunks::<N>()
            .0
            .iter()
            .filter_map(|chunk| {
                now += Duration::from_millis(20);
                meter.hear(&mut chunk.clone(), now)
            })
            .collect();
        assert!(quiet.iter().all(|r| r.peak >= r.level));
        assert!(quiet.iter().any(|r| r.peak > r.level + 0.1));
        assert!(!quiet.last().unwrap().speaking);
    }
    #[test]
    fn a_check_follows_the_device_and_says_when_one_fails() {
        let shared = Arc::new(Shared::default());
        let (opened, opens) = channel();
        let heard = shared.clone();
        let job = std::thread::spawn(move || {
            listen(&heard, |device| {
                let (mut writer, reader) = ring(48_000);
                let failed = Flag::default();
                let _ = opened.send((device.clone(), failed.clone()));
                if device.as_deref() == Some("Taken") {
                    return Err(Trouble::Denied);
                }
                writer.write(&room_then_voice(50, 20));
                Ok((Fake(reader), failed))
            })
        });
        until(&shared, |s| matches!(s, Check::On(r) if r.speaking));
        let (device, unplugged) = opens.recv().unwrap();
        assert_eq!(device, None);
        // Unplugged, it says so and does not try by itself.
        unplugged.store(true, Ordering::Release);
        until(&shared, |s| *s == Check::Failed(Trouble::Failed));
        std::thread::sleep(Duration::from_millis(60));
        assert!(opens.try_recv().is_err());
        // Another chosen is opened at once, and why it will not open is told.
        for (name, end) in [
            ("Taken", Check::Failed(Trouble::Denied)),
            ("USB", Check::On(Reading::default())),
        ] {
            shared.wanted.lock().unwrap().device = Some(name.into());
            until(&shared, |s| {
                std::mem::discriminant(s) == std::mem::discriminant(&end)
            });
            assert_eq!(opens.recv().unwrap().0.as_deref(), Some(name));
        }
        shared.stop.store(true, Ordering::Release);
        job.join().unwrap();
    }
    #[test]
    fn the_clip_loops_and_follows_the_volume() {
        let queue = super::super::tap::queue();
        let loud = Tuning {
            output_volume: 100,
            ..Default::default()
        };
        let mut speaker = Speaker::on(Way::Held(queue.clone()), loud).unwrap();
        let take = |samples: usize| {
            let (mut taken, mut peak) = (0, 0f32);
            let started = Instant::now();
            while taken < samples && started.elapsed() < Duration::from_secs(20) {
                for [left, right] in queue.lock().unwrap().drain(..) {
                    assert_eq!(left, right);
                    taken += 1;
                    peak = peak.max(left.abs());
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(taken >= samples, "only {taken}");
            peak
        };
        let mut clip = 0;
        player::decode(CLIP, 0., |b| {
            clip += b.len();
            Ok(())
        })
        .unwrap();
        assert!(clip > 48_000);
        assert!(take(clip + N * 20) > 0.05);
        speaker.follow(Tuning {
            output_volume: 0,
            ..loud
        });
        take(N * 10);
        assert_eq!(take(N * 10), 0.);
        speaker.poll();
        assert_eq!(speaker.state(), Check::On(()));
    }
}
