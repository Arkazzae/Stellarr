//! Sound that plays beside the call's voices: an activity page's game and
//! whatever plays in a message. Each source has a tap, a short queue of left
//! and right at 48 kHz that one mixer takes from 20 ms at a time.
//!
//! During a call the call's own mixer adds the taps after its output level,
//! beside its own sounds. So the call volume never touches them, the chosen
//! speaker plays them, deafening keeps them, as the web's deafen leaves a
//! frame's sound alone, and echo cancellation hears them. Outside a call one
//! shared speaker plays them on the chosen output. A source that runs across
//! a join moves from one to the other without being routed again.
use super::{
    super::media::route::{Clash, Route},
    MOST_FRAMES, N,
    opener::{Answer, Ask, DEVICES, Opened, Request},
    port,
    side::Side,
    sink::Sink,
    sound::{Pair, Rate},
};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, Weak,
        atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
        mpsc::{TryRecvError, channel},
    },
    task::Poll,
    time::{Duration, Instant},
};

/// Samples in one 20 ms frame, as the mixer takes them.
pub const FRAME: usize = N;
/// Samples a second on every tap.
const HZ: u32 = 48_000;
/// The most a tap holds, 200 ms; past it the oldest goes.
const MOST: usize = N * 10;
/// A game starts, and starts again after it ran dry, only once it has
/// 40 ms: packets a little late from the helper then never break its sound.
const PRIME: usize = N * 2;
/// A game this far behind, 100 ms, skips to `PRIME`: a call loop that missed
/// ticks would leave it late for good otherwise.
const LATE: usize = N * 5;
/// How long a finished tap may take to play out beyond what it holds.
const PLAY_OUT: Duration = Duration::from_secs(1);
/// How long the shared speaker stays open after the last tap goes.
const LINGER: Duration = Duration::from_secs(1);
/// How often the shared speaker looks at its device and the taps.
const LOOK: Duration = Duration::from_millis(5);

/// Left and right at 48 kHz, oldest first, between whoever makes the sound
/// and whoever plays it.
pub(super) type Queue = Arc<Mutex<VecDeque<Pair>>>;
pub(super) fn queue() -> Queue {
    Arc::new(Mutex::new(VecDeque::with_capacity(N * 6)))
}

/// Takes a lock even when a thread panicked holding it: a panicking source
/// must not take the call's loop down with it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where a tap's sound comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An activity page, whose helper hands its sound over 10 ms at a time
    /// as it plays.
    Game,
    /// A message's sound, decoded ahead of time.
    Media,
}

struct Inner {
    kind: Kind,
    queue: Queue,
    /// The gain asked for, as `f32` bits.
    gain: AtomicU32,
    /// Only `push` takes this: the converter from the rate last pushed.
    input: Mutex<Option<Rate>>,
    /// Only the mixer takes this.
    output: Mutex<Output>,
    /// Finished: what is left plays without waiting to fill.
    ended: AtomicBool,
    /// The mixer that takes from it; none for a detached tap.
    taps: Option<&'static Taps>,
}

struct Output {
    /// The gain the last frame ended at.
    applied: f32,
    /// A game plays; it waits to fill again after it ran dry.
    playing: bool,
}

impl Inner {
    fn new(kind: Kind, queue: Queue, taps: Option<&'static Taps>) -> Arc<Self> {
        Arc::new(Self {
            kind,
            queue,
            gain: AtomicU32::new(1f32.to_bits()),
            input: Mutex::new(None),
            output: Mutex::new(Output {
                applied: 1.,
                playing: false,
            }),
            ended: AtomicBool::new(false),
            taps,
        })
    }
    fn gain(&self) -> f32 {
        f32::from_bits(self.gain.load(Ordering::Acquire))
    }
    /// Adds the next 20 ms to `frame`, ramping a new gain over it; true
    /// when it was heard.
    fn mix(&self, frame: &mut [Pair; N]) -> bool {
        let mut out = lock(&self.output);
        let mut q = lock(&self.queue);
        if self.kind == Kind::Game {
            if !out.playing {
                if q.len() < PRIME && !self.ended.load(Ordering::Acquire) {
                    return false;
                }
                out.playing = true;
            }
            if q.len() > LATE {
                let late = q.len() - PRIME;
                q.drain(..late);
            }
        }
        let n = N.min(q.len());
        // A game that ran dry waits to fill again.
        out.playing &= n == N;
        if n == 0 {
            return false;
        }
        let (from, to) = (out.applied, self.gain());
        for (i, (pair, taken)) in frame.iter_mut().zip(q.drain(..n)).enumerate() {
            let gain = from + (to - from) * (i + 1) as f32 / n as f32;
            pair[0] += taken[0] * gain;
            pair[1] += taken[1] * gain;
        }
        out.applied = to;
        from > 0. || to > 0.
    }
    /// Has sound waiting that would be heard. A game that stalled short of
    /// starting has none: it keeps no deafened seat's speaker open.
    fn sounding(&self) -> bool {
        let out = lock(&self.output);
        let q = lock(&self.queue);
        let ready = match self.kind {
            Kind::Game => out.playing || q.len() >= PRIME || self.ended.load(Ordering::Acquire),
            Kind::Media => true,
        };
        (self.gain() > 0. || out.applied > 0.) && ready && !q.is_empty()
    }
}

/// One source's way into the mixer. It plays while a handle is held; the
/// last handle dropped takes it out at once, and [`Tap::finish`] lets it
/// play out first.
#[derive(Clone)]
pub struct Tap(Arc<Inner>);

impl Tap {
    /// A tap of the shared mixer: the call's while one is up, else the
    /// shared speaker on the chosen output.
    pub fn open(kind: Kind) -> Tap {
        let tap = SHARED.open(kind);
        SHARED.wake();
        tap
    }
    /// A tap no mixer takes from, for a test: whoever holds it takes the
    /// sound with [`Tap::mix`].
    pub fn detached(kind: Kind) -> Tap {
        Tap(Inner::new(kind, queue(), None))
    }
    /// Interleaved samples at `rate`, made 48 kHz: stereo keeps its left
    /// and right, and any other plays on both sides as the mean. Past 200 ms
    /// waiting the oldest go. A rate or channel count no device has is
    /// ignored.
    pub fn push(&self, rate: u32, channels: u16, interleaved: &[f32]) {
        let channels = usize::from(channels);
        if channels == 0 || !(8_000..=192_000).contains(&rate) {
            return;
        }
        let pairs: Vec<Pair> = interleaved
            .chunks_exact(channels)
            .map(|frame| match frame {
                [left, right] => [*left, *right],
                _ => [frame.iter().sum::<f32>() / channels as f32; 2],
            })
            .collect();
        let mut out = Vec::with_capacity(pairs.len() * 6 + 64);
        let mut input = lock(&self.0.input);
        match &mut *input {
            Some(converter) if converter.hz() == rate => converter,
            slot => slot.insert(Rate::new(rate)),
        }
        .process(&pairs, &mut out);
        drop(input);
        let tidy = |x: f32| if x.is_finite() { x.clamp(-1., 1.) } else { 0. };
        let mut q = lock(&self.0.queue);
        q.extend(out.iter().map(|pair| pair.map(tidy)));
        let over = q.len().saturating_sub(MOST);
        q.drain(..over);
    }
    /// The level it plays at, from the next frame on, ramped over it.
    pub fn set_gain(&self, gain: f32) {
        let gain = if gain.is_finite() { gain.max(0.) } else { 0. };
        self.0.gain.store(gain.to_bits(), Ordering::Release)
    }
    pub fn gain(&self) -> f32 {
        self.0.gain()
    }
    /// What waits to be played.
    pub fn queued(&self) -> Duration {
        let frames = lock(&self.0.queue).len();
        Duration::from_secs_f64(frames as f64 / f64::from(HZ))
    }
    /// The source is done: what it holds plays out, then the tap goes.
    pub fn finish(self) {
        self.0.ended.store(true, Ordering::Release);
        if let Some(taps) = self.0.taps {
            let until = Instant::now() + self.queued() + PLAY_OUT;
            let mut list = lock(&taps.list);
            list.ending.push((self.0.clone(), until));
        }
    }
    /// Whether it was finished.
    pub fn ended(&self) -> bool {
        self.0.ended.load(Ordering::Acquire)
    }
    /// Adds its next 20 ms to `frame`, left and right, as the mixer does;
    /// true when heard. For a detached tap's holder.
    pub fn mix(&self, frame: &mut [[f32; 2]; FRAME]) -> bool {
        self.0.mix(frame)
    }
    /// The queue a decoder fills directly, as the player's.
    pub(in crate::voice) fn queue(&self) -> &Queue {
        &self.0.queue
    }
}

/// What the shared speaker plays into: a speaker stream as the call's,
/// which keeps its own level. It stays on the thread that opened it.
trait Out {
    /// Whether it is below the level it is kept at.
    fn wants(&mut self, now: Instant) -> bool;
    fn push(&mut self, frame: &[Pair; N]);
    /// Samples it still has to play on each channel.
    fn queued(&self) -> usize;
}
impl Out for Sink {
    fn wants(&mut self, now: Instant) -> bool {
        Sink::wants(self, now)
    }
    fn push(&mut self, frame: &[Pair; N]) {
        Sink::push(self, frame)
    }
    fn queued(&self) -> usize {
        Sink::queued(self)
    }
}
type Device = Box<dyn Out>;
type Open = fn(Request) -> Coming;
/// A speaker on its way: asked for it until it is there, or does not open.
type Coming = Box<dyn FnMut() -> Poll<Option<Device>>>;

struct List {
    open: Vec<Weak<Inner>>,
    /// Finished taps playing out, and when they go all the same.
    ending: Vec<(Arc<Inner>, Instant)>,
    /// The shared speaker's thread runs.
    speaking: bool,
}

impl List {
    /// Lets go of taps that are gone or have played out, and lists the rest.
    fn live(&mut self, now: Instant) -> Vec<Arc<Inner>> {
        self.ending
            .retain(|(tap, until)| now < *until && !lock(&tap.queue).is_empty());
        self.open.retain(|tap| tap.strong_count() > 0);
        self.open.iter().filter_map(Weak::upgrade).collect()
    }
}

/// The taps one mixer takes from: the app has one; tests make their own.
pub(in crate::voice) struct Taps {
    list: Mutex<List>,
    /// Call loops that take the taps now; the shared speaker stands aside.
    calls: AtomicUsize,
    /// The chosen speaker; none for the system's.
    chosen: Mutex<Option<String>>,
    device: Open,
    clash: Clash,
}

static SHARED: Taps = Taps::new(device, port::one_at_a_time);

/// Asks for a speaker as a call does. A choice made while it opens, and the
/// one that still plays, are not held up by it.
fn device(request: Request) -> Coming {
    let (answer, answers) = channel();
    let ask = Ask {
        input: false,
        everywhere: false,
        request,
    };
    DEVICES.open(ask, &answer);
    Box::new(move || match answers.try_recv() {
        Ok(Answer::Opened { opened, .. }) => {
            let sink = opened.and_then(Opened::speaker);
            Poll::Ready(sink.map(|sink| Box::new(sink) as Device))
        }
        Ok(Answer::Listed(_) | Answer::Unlisted) | Err(TryRecvError::Empty) => Poll::Pending,
        Err(TryRecvError::Disconnected) => Poll::Ready(None),
    })
}

impl Taps {
    const fn new(device: Open, clash: Clash) -> Self {
        Self {
            list: Mutex::new(List {
                open: Vec::new(),
                ending: Vec::new(),
                speaking: false,
            }),
            calls: AtomicUsize::new(0),
            chosen: Mutex::new(None),
            device,
            clash,
        }
    }
    pub(in crate::voice) fn open(&'static self, kind: Kind) -> Tap {
        let inner = Inner::new(kind, queue(), Some(self));
        lock(&self.list).open.push(Arc::downgrade(&inner));
        Tap(inner)
    }
    /// Starts the shared speaker's thread unless it runs.
    fn wake(&'static self) {
        let mut list = lock(&self.list);
        if std::mem::replace(&mut list.speaking, true) {
            return;
        }
        let started = std::thread::Builder::new()
            .name("media-speaker".into())
            .spawn(move || {
                let _awake = Awake(self);
                let mut speaker = Speaker::new(self);
                while speaker.step(Instant::now()) {
                    std::thread::sleep(LOOK);
                }
            });
        list.speaking = started.is_ok();
    }
    /// Adds the next 20 ms of every tap; false when none was heard.
    pub(in crate::voice) fn mix(&self, frame: &mut [Pair; N]) -> bool {
        let live = lock(&self.list).live(Instant::now());
        let mut heard = false;
        for tap in live {
            heard |= tap.mix(frame);
        }
        heard
    }
    /// Whether a tap has sound waiting that would be heard, so a deafened
    /// seat keeps its speaker for it.
    pub(in crate::voice) fn sounding(&self) -> bool {
        let live = lock(&self.list).live(Instant::now());
        live.iter().any(|tap| tap.sounding())
    }
    fn choose(&self, name: Option<&str>) {
        let mut chosen = lock(&self.chosen);
        if chosen.as_deref() != name {
            *chosen = name.map(str::to_owned);
        }
    }
    pub(in crate::voice) fn draining(&'static self) -> Draining {
        self.calls.fetch_add(1, Ordering::AcqRel);
        Draining(self)
    }
}

/// The app's taps, which a call's mixer takes.
pub(in crate::voice) fn shared() -> &'static Taps {
    &SHARED
}
/// The speaker chosen for the call, which the shared speaker follows.
pub(in crate::voice) fn choose_speaker(name: Option<&str>) {
    SHARED.choose(name)
}

/// Held by a call's sounds once its speaker is open: the call takes the
/// taps into its own mix, and the shared speaker stands aside until it goes.
pub(in crate::voice) struct Draining(&'static Taps);
impl Drop for Draining {
    fn drop(&mut self) {
        self.0.calls.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Held by the shared speaker's thread: one that panics is no longer
/// speaking, so the next tap starts another. A thread that ends as it
/// should has said so itself, under the lock that a new one starts under.
struct Awake(&'static Taps);
impl Drop for Awake {
    fn drop(&mut self) {
        if std::thread::panicking() {
            lock(&self.0.list).speaking = false;
        }
    }
}

/// The shared speaker: plays the taps on the chosen output while no call
/// takes them, through the same kind of stream as the call's speaker, so
/// it goes at the device's own pace and keeps as little queued.
pub(in crate::voice) struct Speaker {
    taps: &'static Taps,
    side: Side<Device>,
    /// The device being opened, and the ticket of its open.
    coming: Option<(u64, Coming)>,
    /// The choice it last followed.
    chosen: Option<String>,
    /// Since when no tap has been open.
    idle: Option<Instant>,
    /// Since when a call has taken the taps.
    aside: Option<Instant>,
}

impl Speaker {
    fn new(taps: &'static Taps) -> Self {
        let chosen = lock(&taps.chosen).clone();
        Self {
            taps,
            side: Side::new(Route::speaker(chosen.clone()).exclusive(taps.clash)),
            coming: None,
            chosen,
            idle: None,
            aside: None,
        }
    }
    /// One look at the taps and the device; false once no tap has been
    /// open for a while, when the thread ends and the device closes.
    pub(in crate::voice) fn step(&mut self, now: Instant) -> bool {
        {
            let mut list = lock(&self.taps.list);
            if list.live(now).is_empty() {
                let since = *self.idle.get_or_insert(now);
                if now.duration_since(since) >= LINGER {
                    list.speaking = false;
                    return false;
                }
            } else {
                self.idle = None;
            }
        }
        if self.taps.calls.load(Ordering::Acquire) > 0 {
            // The call takes the taps; what is queued here plays out first,
            // unless the device stopped taking it.
            let since = *self.aside.get_or_insert(now);
            if self.side.stream.as_ref().is_none_or(|s| s.queued() == 0)
                || now.duration_since(since) >= PLAY_OUT
            {
                self.side.close();
            }
            return true;
        }
        self.aside = None;
        let mut asked = None;
        let chosen = lock(&self.taps.chosen).clone();
        if chosen != self.chosen {
            self.side.choose(chosen.clone(), &mut |r| asked = Some(r));
            self.chosen = chosen;
        }
        // Nothing to tell anyone outside a call: a missing choice gives way
        // to the system's speaker and stays saved.
        self.side
            .keep(false, now, &mut |r| asked = Some(r), &mut vec![]);
        loop {
            if let Some(request) = asked.take() {
                self.coming = Some((request.ticket, (self.taps.device)(request)));
            }
            let coming = self.coming.as_mut();
            let Some((ticket, Poll::Ready(stream))) =
                coming.map(|(ticket, answer)| (*ticket, answer()))
            else {
                break;
            };
            self.coming = None;
            let mut ask = |r| asked = Some(r);
            self.side.opened(ticket, stream, now, &mut ask, &mut vec![]);
        }
        // With no device nothing takes the taps: they wait, and a clip
        // waiting too long fails as a dead speaker should.
        if let Some(out) = &mut self.side.stream {
            // Silence too, while a game fills up, so the stream never runs
            // dry and keeps its level low.
            for _ in 0..MOST_FRAMES {
                if !out.wants(now) {
                    break;
                }
                let mut frame = [[0.; 2]; N];
                self.taps.mix(&mut frame);
                out.push(&frame.map(|pair| pair.map(|x| x.clamp(-1., 1.))));
            }
        }
        true
    }
}

#[cfg(test)]
impl Taps {
    /// Taps of a test's own, whose speaker opens any device but `gone`,
    /// waits for `slow` for good, and panics on `broken`.
    pub(in crate::voice) fn testing() -> &'static Self {
        fn device(request: Request) -> Coming {
            let name = request.device;
            OPENED.with(|opened| opened.borrow_mut().push(name.clone()));
            let name = name.unwrap_or_default();
            assert_ne!(name, "broken", "a driver that panics");
            Box::new(move || {
                let fake = || Box::new(Fake(PLAYED.with(Clone::clone))) as Device;
                match name.as_str() {
                    "slow" => Poll::Pending,
                    name => Poll::Ready((name != "gone").then(fake)),
                }
            })
        }
        Box::leak(Box::new(Self::new(device, |_, _| false)))
    }
    /// Its shared speaker, which the test steps.
    pub(in crate::voice) fn speaker(&'static self) -> Speaker {
        Speaker::new(self)
    }
    /// Taps open now, finished ones playing out included.
    pub(in crate::voice) fn count(&self) -> usize {
        lock(&self.list).live(Instant::now()).len()
    }
}
/// A test's speaker stream, kept at the level a call's speaker keeps for a
/// device that takes 10 ms at a time: that and 15 ms more.
#[cfg(test)]
struct Fake(Queue);
#[cfg(test)]
const FAKE_LEVEL: usize = 1_200;
#[cfg(test)]
impl Out for Fake {
    fn wants(&mut self, _: Instant) -> bool {
        self.queued() < FAKE_LEVEL
    }
    fn push(&mut self, frame: &[Pair; N]) {
        self.0.lock().unwrap().extend(frame)
    }
    fn queued(&self) -> usize {
        self.0.lock().unwrap().len()
    }
}
#[cfg(test)]
impl Speaker {
    /// What the speakers opened on this thread were handed to play, which
    /// the test takes as a device would.
    pub(in crate::voice) fn playback(&self) -> Queue {
        PLAYED.with(Clone::clone)
    }
}

#[cfg(test)]
thread_local! {
    /// The devices a test's speakers tried on this thread, in order.
    static OPENED: std::cell::RefCell<Vec<Option<String>>> =
        const { std::cell::RefCell::new(Vec::new()) };
    static PLAYED: Queue = queue();
}

#[cfg(test)]
mod tests;
