//! Sound that plays beside the call's voices: an activity page's game and
//! whatever plays in a message. Each source has a tap, a short queue at
//! 48 kHz that one mixer takes from 20 ms at a time: a page's in stereo, a
//! message's in mono, as the client decodes it.
//!
//! During a call the call's own mixer adds the taps after its output level,
//! beside its own sounds, as the mean of left and right, since the call is
//! mono. So the call volume never touches them, the chosen speaker plays
//! them, deafening keeps them, as the web's deafen leaves a frame's sound
//! alone, and echo cancellation hears them. Outside a call one shared
//! speaker plays them on the chosen output, left and right apart. A source
//! that runs across a join moves from one to the other without being routed
//! again.
use super::{
    super::media::{resample::Resampler, route::Route},
    Flag, MOST_FRAMES, N, Samples,
    opener::{Answer, Ask, DEVICES, Request},
    queue,
    side::Side,
    sink::Sink,
};
use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, Weak,
        atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

/// Samples in one 20 ms frame, as the mixer takes them.
pub const FRAME: usize = N;
/// Samples a second on every tap.
const HZ: u32 = 48_000;
/// Left and right, in pairs, as the shared speaker takes them.
const STEREO: usize = 2 * N;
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

/// Takes a lock even when a thread panicked holding it: a panicking source
/// must not take the call's loop down with it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where a tap's sound comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An activity page, whose helper hands its sound over 10 ms at a time
    /// as it plays, in stereo.
    Game,
    /// A message's sound, decoded ahead of time, in mono.
    Media,
}

struct Inner {
    kind: Kind,
    /// 48 kHz, oldest first: one sample a frame, or left and right in pairs.
    queue: Samples,
    /// Channels in the queue: 2 for a game, 1 for a message.
    sides: usize,
    /// The gain asked for, as `f32` bits.
    gain: AtomicU32,
    /// Only `push` takes this: a converter for each side, for the rate last
    /// pushed.
    input: Mutex<Option<(u32, Vec<Resampler>)>>,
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
    fn new(kind: Kind, queue: Samples, taps: Option<&'static Taps>) -> Arc<Self> {
        Arc::new(Self {
            kind,
            queue,
            sides: match kind {
                Kind::Game => 2,
                Kind::Media => 1,
            },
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
    /// Adds the next 20 ms to `frame`, left and right in pairs, ramping a
    /// new gain over it; true when it was heard. Mono plays on both sides.
    fn mix(&self, frame: &mut [f32; STEREO]) -> bool {
        let mut out = lock(&self.output);
        let mut q = lock(&self.queue);
        let sides = self.sides;
        if self.kind == Kind::Game {
            if !out.playing {
                if q.len() < PRIME * sides && !self.ended.load(Ordering::Acquire) {
                    return false;
                }
                out.playing = true;
            }
            if q.len() > LATE * sides {
                let late = q.len() - PRIME * sides;
                q.drain(..late);
            }
        }
        let n = N.min(q.len() / sides);
        // A game that ran dry waits to fill again.
        out.playing &= n == N;
        if n == 0 {
            return false;
        }
        let (from, to) = (out.applied, self.gain());
        let mut taken = q.drain(..n * sides);
        for (i, pair) in frame.as_chunks_mut::<2>().0.iter_mut().take(n).enumerate() {
            let gain = from + (to - from) * (i + 1) as f32 / n as f32;
            let left = taken.next().unwrap_or(0.);
            let right = if sides == 2 {
                taken.next().unwrap_or(0.)
            } else {
                left
            };
            pair[0] += left * gain;
            pair[1] += right * gain;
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
            Kind::Game => {
                out.playing || q.len() >= PRIME * self.sides || self.ended.load(Ordering::Acquire)
            }
            Kind::Media => true,
        };
        (self.gain() > 0. || out.applied > 0.) && ready && !q.is_empty()
    }
}

/// Folds a frame of left and right into `mono` as their mean.
fn fold(stereo: &[f32; STEREO], mono: &mut [f32; N]) {
    for (m, [l, r]) in mono.iter_mut().zip(stereo.as_chunks::<2>().0) {
        *m += (l + r) * 0.5;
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
    /// Interleaved samples at `rate`, made 48 kHz in the tap's channels:
    /// a stereo tap keeps a stereo source's left and right and plays any
    /// other on both sides; a mono one takes the mean. Past 200 ms waiting
    /// the oldest go. A rate or channel count no device has is ignored.
    pub fn push(&self, rate: u32, channels: u16, interleaved: &[f32]) {
        let channels = usize::from(channels);
        if channels == 0 || !(8_000..=192_000).contains(&rate) {
            return;
        }
        let sides = self.0.sides;
        // Each side at the source's rate.
        let frames = interleaved.len() / channels;
        let mut planes: Vec<Vec<f32>> = (0..sides).map(|_| Vec::with_capacity(frames)).collect();
        for frame in interleaved.chunks_exact(channels) {
            if sides == 2 && channels == 2 {
                planes[0].push(frame[0]);
                planes[1].push(frame[1]);
            } else {
                let mean = frame.iter().sum::<f32>() / channels as f32;
                planes.iter_mut().for_each(|p| p.push(mean));
            }
        }
        let mut input = lock(&self.0.input);
        if rate == HZ {
            *input = None;
        } else {
            let converters = match &mut *input {
                Some((at, converters)) if *at == rate => converters,
                slot => {
                    let made = (0..sides).map(|_| Resampler::new(rate, HZ)).collect();
                    &mut slot.insert((rate, made)).1
                }
            };
            for (plane, converter) in planes.iter_mut().zip(converters) {
                let mut out = Vec::with_capacity(plane.len() * 6 + 64);
                converter.process(plane, |y| out.push(y));
                *plane = out;
            }
        }
        drop(input);
        // Every side takes as many samples, so as many come out of each.
        let n = planes.iter().map(Vec::len).min().unwrap_or(0);
        let tidy = |x: f32| if x.is_finite() { x.clamp(-1., 1.) } else { 0. };
        let mut q = lock(&self.0.queue);
        for i in 0..n {
            q.extend(planes.iter().map(|p| tidy(p[i])));
        }
        let over = q.len().saturating_sub(MOST * sides);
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
        let frames = lock(&self.0.queue).len() / self.0.sides;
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
    /// Adds its next 20 ms to `frame` as the call's mixer does, in mono;
    /// true when heard. For a detached tap's holder.
    pub fn mix(&self, frame: &mut [f32; FRAME]) -> bool {
        let mut both = [0.; STEREO];
        let heard = self.0.mix(&mut both);
        fold(&both, frame);
        heard
    }
    /// The same as the shared speaker does, left and right in pairs.
    pub fn mix_stereo(&self, frame: &mut [f32; 2 * FRAME]) -> bool {
        self.0.mix(frame)
    }
    /// The queue a decoder fills directly, as the player's: 48 kHz, in the
    /// tap's channels, which for a message's tap is mono.
    pub(in crate::voice) fn queue(&self) -> &Samples {
        &self.0.queue
    }
}

/// What the shared speaker plays into: a speaker stream as the call's,
/// which keeps its own level. It stays on the thread that opened it.
trait Out {
    /// Whether it is below the level it is kept at.
    fn wants(&mut self, now: Instant) -> bool;
    /// Left and right in pairs.
    fn push(&mut self, frame: &[f32; STEREO]);
    /// Samples it still has to play on each channel.
    fn queued(&self) -> usize;
}
impl Out for Sink {
    fn wants(&mut self, now: Instant) -> bool {
        Sink::wants(self, now)
    }
    fn push(&mut self, frame: &[f32; STEREO]) {
        Sink::push_stereo(self, frame)
    }
    fn queued(&self) -> usize {
        Sink::queued(self)
    }
}
type Device = Box<dyn Out>;
type Open = fn(Option<&str>, Flag) -> Option<Device>;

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
}

static SHARED: Taps = Taps::new(device);

/// Opens the speaker on the device thread, which holds every stream, and
/// waits for it: this thread has nothing else to do meanwhile.
fn device(name: Option<&str>, failed: Flag) -> Option<Device> {
    let (answer, answers) = std::sync::mpsc::channel();
    let request = Request {
        device: name.map(str::to_owned),
        ticket: 0,
        failed,
        wanted: Arc::new(true.into()),
    };
    let ask = Ask {
        input: false,
        stereo: true,
        request,
    };
    DEVICES.open(ask, &answer);
    match answers.recv().ok()? {
        Answer::Opened { opened, .. } => Some(Box::new(opened?.speaker()?)),
        Answer::Listed(_) => None,
    }
}

impl Taps {
    const fn new(device: Open) -> Self {
        Self {
            list: Mutex::new(List {
                open: Vec::new(),
                ending: Vec::new(),
                speaking: false,
            }),
            calls: AtomicUsize::new(0),
            chosen: Mutex::new(None),
            device,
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
    /// Adds the next 20 ms of every tap, as the mean of left and right for
    /// the call's mono mix; false when none was heard.
    pub(in crate::voice) fn mix(&self, frame: &mut [f32; N]) -> bool {
        let mut both = [0.; STEREO];
        let heard = self.mix_stereo(&mut both);
        fold(&both, frame);
        heard
    }
    /// The same, left and right in pairs, for the shared speaker.
    fn mix_stereo(&self, frame: &mut [f32; STEREO]) -> bool {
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
            side: Side::new(Route::speaker(chosen.clone())),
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
        let chosen = lock(&self.taps.chosen).clone();
        if chosen != self.chosen {
            self.side.choose(chosen.clone());
            self.chosen = chosen;
        }
        // Nothing to tell anyone outside a call: a missing choice gives way
        // to the system's speaker and stays saved. Each open is answered
        // before the next look.
        let mut asked = Vec::new();
        self.side
            .keep(false, now, &mut |r| asked.push(r), &mut vec![]);
        while let Some(r) = asked.pop() {
            let stream = (self.taps.device)(r.device.as_deref(), r.failed);
            self.side
                .opened(r.ticket, stream, now, &mut |r| asked.push(r), &mut vec![]);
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
                let mut frame = [0.; STEREO];
                self.taps.mix_stereo(&mut frame);
                out.push(&frame.map(|x| x.clamp(-1., 1.)));
            }
        }
        true
    }
}

#[cfg(test)]
impl Taps {
    /// Taps of a test's own, whose speaker opens any device but `gone`,
    /// and panics on `broken`.
    pub(in crate::voice) fn testing() -> &'static Self {
        fn device(name: Option<&str>, _: Flag) -> Option<Device> {
            OPENED.with(|opened| opened.borrow_mut().push(name.map(str::to_owned)));
            assert_ne!(name, Some("broken"), "a driver that panics");
            (name != Some("gone")).then(|| Box::new(Fake(PLAYED.with(Clone::clone))) as Device)
        }
        Box::leak(Box::new(Self::new(device)))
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
/// device that takes 10 ms at a time: that and 15 ms more. It holds left
/// and right in pairs.
#[cfg(test)]
struct Fake(Samples);
#[cfg(test)]
const FAKE_LEVEL: usize = 1_200;
#[cfg(test)]
impl Out for Fake {
    fn wants(&mut self, _: Instant) -> bool {
        self.queued() < FAKE_LEVEL
    }
    fn push(&mut self, frame: &[f32; STEREO]) {
        self.0.lock().unwrap().extend(frame)
    }
    fn queued(&self) -> usize {
        self.0.lock().unwrap().len() / 2
    }
}
#[cfg(test)]
impl Speaker {
    /// What the speakers opened on this thread were handed to play, which
    /// the test takes as a device would.
    pub(in crate::voice) fn playback(&self) -> Samples {
        PLAYED.with(Clone::clone)
    }
}

#[cfg(test)]
thread_local! {
    /// The devices a test's speakers tried on this thread, in order.
    static OPENED: std::cell::RefCell<Vec<Option<String>>> =
        const { std::cell::RefCell::new(Vec::new()) };
    static PLAYED: Samples = queue();
}

#[cfg(test)]
mod tests;
