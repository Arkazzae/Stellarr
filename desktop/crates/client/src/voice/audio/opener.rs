//! The threads a call's microphone and speaker are opened, held and listed
//! on. Opening a device, or asking the system which are plugged in, can take
//! it a good while, and the call's loop, which plays and sends every few
//! milliseconds, must not wait for it. Nor does one device wait for another:
//! each has a thread of its own, which opens it, keeps the stream it made, as
//! CPAL asks, and closes it once the call lets go of the ring it was handed
//! to feed or read. Two things do wait. An open lets what was let go of before
//! it close first, as some devices are only one stream's at a time, and a
//! device that is still being opened is not opened once more meanwhile, so
//! one that hangs has one thread. The lists come from a thread beside them.
use super::{
    Flag,
    plugged::{Listing, tidy, watched},
    port::{Port, Stream},
    sink::Sink,
    source::Source,
};
#[cfg(any(target_os = "macos", test))]
use crate::voice::permission::{Keeper, Leave, allowed};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

/// How often the devices are listed while a call watches them, to follow
/// devices plugged in or out.
const EVERY: Duration = Duration::from_secs(2);

/// How long an open waits for what was let go of before it to close. A
/// driver that takes longer is not waited for again.
const CLOSING: Duration = Duration::from_secs(1);
/// How often an open that waits looks whether it is still wanted.
const LOOK: Duration = Duration::from_millis(50);
/// How long a device may take to open. It is given up on then.
pub(in crate::voice) const SLOW: Duration = Duration::from_secs(5);

/// How long a microphone that takes the place of another may stay quiet.
const QUIET: Duration = Duration::from_secs(2);

/// An open a call asks for.
pub(in crate::voice) struct Request {
    /// A device by name, or the system's for none.
    pub device: Option<String>,
    pub ticket: u64,
    /// Another is in use until this one is open.
    pub beside: bool,
    pub signs: Signs,
}
impl Request {
    pub fn new(device: Option<String>, ticket: u64) -> Self {
        Self {
            device,
            ticket,
            beside: false,
            signs: Signs::default(),
        }
    }
}

/// What the one who asks for a device and its thread let each other know.
#[derive(Clone, Default)]
pub(in crate::voice) struct Signs {
    /// Raised by the stream's error callback once it is open.
    pub failed: Flag,
    /// Raised when the system keeps the device from the app, before the
    /// answer that it did not open.
    pub denied: Flag,
    /// Raised by whoever stops waiting for it: an open given up on before
    /// its turn is not made at all.
    pub given_up: Flag,
    /// When the system was asked for the device. The person's leave and
    /// another device's close are waited for before that.
    pub begun: Arc<OnceLock<Instant>>,
}
impl Signs {
    /// Whether the system has been at it for too long by `now`.
    pub fn slow(&self, now: Instant) -> bool {
        let begun = self.begun.get();
        begun.is_some_and(|at| now.saturating_duration_since(*at) >= SLOW)
    }
}

pub(in crate::voice) struct Ask {
    pub input: bool,
    /// A speaker that plays the mean on the device's channels past the
    /// first two, as the call's always has; the one beside the call leaves
    /// them silent, as a browser does.
    pub everywhere: bool,
    pub request: Request,
}

/// What the thread tells a call.
pub(in crate::voice) enum Answer<O> {
    Opened {
        input: bool,
        ticket: u64,
        opened: Option<O>,
    },
    Listed(Listing),
    /// The system could not list them just now. Said so that a call that is
    /// gone is noticed.
    Unlisted,
}

/// What a call is handed for an open device.
pub(in crate::voice) enum Opened {
    Speaker(Sink),
    Microphone(Source),
}

impl Opened {
    pub fn speaker(self) -> Option<Sink> {
        match self {
            Self::Speaker(sink) => Some(sink),
            Self::Microphone(_) => None,
        }
    }
    pub fn microphone(self) -> Option<Source> {
        match self {
            Self::Microphone(source) => Some(source),
            Self::Speaker(_) => None,
        }
    }
}

/// Has its stream closed, on the thread that keeps it, when dropped.
pub(in crate::voice) struct Held {
    id: u64,
    close: Option<Box<dyn FnOnce(u64) + Send>>,
}

impl Held {
    /// For a test without a stream: dropping this closes nothing.
    #[cfg(test)]
    pub fn none() -> Self {
        Self { id: 0, close: None }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(close) = self.close.take() {
            close(self.id);
        }
    }
}

/// How devices are opened: the system's, or a stand-in in tests.
pub(in crate::voice) trait Backend {
    /// What stays on the thread while the device is open.
    type Stream;
    type Opened: Send + 'static;
    fn open(&mut self, ask: &Ask, held: Held) -> Option<(Self::Stream, Self::Opened)>;
    /// None when the system could not say, which is not the same as none.
    fn list(&mut self) -> Option<Listing>;
}

/// How far a device is on its thread.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// It waits for its turn.
    Asked,
    Opening,
    Open,
    /// The call let go of it.
    Closing,
}
/// A device on a thread of its own.
struct Used {
    id: u64,
    input: bool,
    device: Option<String>,
    stage: Stage,
    signs: Signs,
}

/// Opens devices, each on a thread of its own, and lists them on another.
pub(in crate::voice) struct Opener<O, M> {
    used: Mutex<Vec<Used>>,
    /// Told of every change in `used` that another thread may wait for.
    changed: Condvar,
    ids: AtomicU64,
    /// Makes the backend, on the thread that uses it.
    make: M,
    /// The calls that watch the devices, on their way to the thread that
    /// lists them, once it is started.
    watching: Mutex<Option<Sender<Watcher<O>>>>,
    /// How often devices are listed for a call that watches them.
    every: Duration,
}
/// Where the lists go.
type Watcher<O> = Sender<Answer<O>>;

/// What every call's devices open through.
pub(in crate::voice) static DEVICES: Opener<Opened, fn() -> Hardware> =
    Opener::new(system as fn() -> Hardware, EVERY);

/// Asks for a device. On macOS the person first says whether the app may hear
/// a microphone.
pub(in crate::voice) fn open(ask: Ask, answer: &Sender<Answer<Opened>>) {
    #[cfg(target_os = "macos")]
    with_leave(
        crate::voice::permission::MICROPHONE,
        ask,
        answer,
        |a, to| DEVICES.open(a, to),
    );
    #[cfg(not(target_os = "macos"))]
    DEVICES.open(ask, answer)
}
/// Opens a microphone once the person lets the app hear it, or answers that
/// it was denied. Their answer is waited for beside everything else.
#[cfg(any(target_os = "macos", test))]
fn with_leave<O: Send + 'static>(
    keeper: impl Keeper + Send + 'static,
    ask: Ask,
    answer: &Sender<Answer<O>>,
    open: impl FnOnce(Ask, &Sender<Answer<O>>) + Send + 'static,
) {
    if !ask.input || keeper.leave() == Leave::Given {
        return open(ask, answer);
    }
    let ticket = ask.request.ticket;
    let refused = move |answer: &Sender<Answer<O>>| {
        let _ = answer.send(Answer::Opened {
            input: true,
            ticket,
            opened: None,
        });
    };
    let later = answer.clone();
    let asking = std::thread::Builder::new()
        .name("microphone-leave".into())
        .spawn(move || {
            let signs = &ask.request.signs;
            if allowed(&keeper, || !signs.given_up.load(Ordering::Relaxed)) {
                open(ask, &later)
            } else {
                signs.denied.store(true, Ordering::Release);
                refused(&later)
            }
        });
    if asking.is_err() {
        refused(answer)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<O, M> Opener<O, M> {
    pub const fn new(make: M, every: Duration) -> Self {
        Self {
            used: Mutex::new(Vec::new()),
            changed: Condvar::new(),
            ids: AtomicU64::new(0),
            make,
            watching: Mutex::new(None),
            every,
        }
    }
    /// The call let go of a device: its thread closes it.
    fn let_go(&self, id: u64) {
        let mut used = lock(&self.used);
        if let Some(one) = used.iter_mut().find(|u| u.id == id) {
            one.stage = Stage::Closing;
        }
        self.changed.notify_all();
    }
    fn gone(&self, id: u64) {
        lock(&self.used).retain(|u| u.id != id);
        self.changed.notify_all();
    }
    /// Waits for `id`'s turn: for what is closing, and for an earlier open of
    /// the same device to end. False if it is given up on.
    fn turn(&self, id: u64) -> bool {
        let until = Instant::now() + CLOSING;
        let given_up = |u: &Used| u.signs.given_up.load(Ordering::Relaxed);
        let mut used = lock(&self.used);
        loop {
            if Instant::now() >= until {
                used.retain(|u| u.stage != Stage::Closing);
            }
            let Some(at) = used.iter().position(|u| u.id == id) else {
                return false;
            };
            let one = &used[at];
            if given_up(one) {
                return false;
            }
            // One that opened after all and is given up on closes next.
            let same = |u: &Used| {
                (u.input, &u.device) == (one.input, &one.device)
                    && (u.stage != Stage::Open || given_up(u))
            };
            let closing = used.iter().any(|u| u.stage == Stage::Closing);
            if !closing && !used[..at].iter().any(same) {
                used[at].stage = Stage::Opening;
                return true;
            }
            let waited = self.changed.wait_timeout(used, LOOK);
            used = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
    }
    /// The device is open, unless the call has let go of it already.
    fn opened(&self, id: u64) {
        let mut used = lock(&self.used);
        let one = used.iter_mut().find(|u| u.id == id);
        if let Some(one) = one.filter(|u| u.stage == Stage::Opening) {
            one.stage = Stage::Open;
        }
    }
    /// Waits until the call lets go of a device.
    fn held(&self, id: u64) {
        let mut used = lock(&self.used);
        while used.iter().any(|u| u.id == id && u.stage != Stage::Closing) {
            let woken = self.changed.wait(used);
            used = woken.unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl<O, M, B> Opener<O, M>
where
    O: Send + 'static,
    M: Fn() -> B + Send + Sync + 'static,
    B: Backend<Opened = O>,
{
    /// Asks for a device. The answer comes on `answer`: from its thread, or
    /// at once, as a device that does not open, when no thread can be had.
    pub fn open(&'static self, ask: Ask, answer: &Sender<Answer<O>>) {
        let id = self.ids.fetch_add(1, Ordering::Relaxed);
        let (input, ticket) = (ask.input, ask.request.ticket);
        lock(&self.used).push(Used {
            id,
            input,
            device: ask.request.device.clone(),
            stage: Stage::Asked,
            signs: ask.request.signs.clone(),
        });
        let to = answer.clone();
        let started = std::thread::Builder::new()
            .name("stellarr-audio".into())
            .spawn(move || {
                if self.turn(id) {
                    self.keep(id, &ask, &to)
                }
                self.gone(id)
            });
        if started.is_err() {
            self.gone(id);
            let _ = answer.send(Answer::Opened {
                input,
                ticket,
                opened: None,
            });
        }
    }
    /// Opens a device, answers, and keeps its stream until the call lets go
    /// of it. A call that is gone has done so by not taking the answer.
    fn keep(&'static self, id: u64, ask: &Ask, answer: &Sender<Answer<O>>) {
        let held = Held {
            id,
            close: Some(Box::new(move |id| self.let_go(id))),
        };
        let _ = ask.request.signs.begun.set(Instant::now());
        let mut backend = (self.make)();
        // A driver that panics is a device that does not open.
        let made = catch_unwind(AssertUnwindSafe(|| backend.open(ask, held)));
        let (stream, opened) = made.ok().flatten().unzip();
        if stream.is_some() {
            self.opened(id);
        } else {
            self.gone(id);
        }
        let _ = answer.send(Answer::Opened {
            input: ask.input,
            ticket: ask.request.ticket,
            opened,
        });
        self.held(id);
        let _ = catch_unwind(AssertUnwindSafe(|| drop(stream)));
    }
    /// Lists the devices on `answer` every little while, for as long as it
    /// is answered. The first list is sent at once.
    pub fn watch(&'static self, answer: &Sender<Answer<O>>) {
        let mut watching = lock(&self.watching);
        if watching.is_none() {
            let (send, receive) = channel();
            let started = std::thread::Builder::new()
                .name("sound-devices".into())
                .spawn(move || self.list(&receive));
            *watching = started.is_ok().then_some(send);
        }
        if let Some(watchers) = &*watching {
            let _ = watchers.send(answer.clone());
        }
    }
    /// Lists the devices for the calls that watch them.
    fn list(&self, coming: &Receiver<Watcher<O>>) {
        let mut backend = (self.make)();
        let mut watchers: Vec<Watcher<O>> = Vec::new();
        let mut due = Instant::now();
        loop {
            let come = if watchers.is_empty() {
                coming.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                coming.recv_timeout(due.saturating_duration_since(Instant::now()))
            };
            match come {
                Ok(watcher) => {
                    watchers.push(watcher);
                    due = Instant::now();
                }
                Err(RecvTimeoutError::Timeout) => {
                    let listed = catch_unwind(AssertUnwindSafe(|| backend.list()));
                    due = Instant::now() + self.every;
                    let Ok(Some(mut listing)) = listed else {
                        watchers.retain(|w| w.send(Answer::Unlisted).is_ok());
                        continue;
                    };
                    // A device held open is plugged in, though a busy one may
                    // not be listed. A sound server lists the busy ones too.
                    if !listing.known.server {
                        for one in lock(&self.used).iter() {
                            if let (Stage::Open, Some(name)) = (one.stage, &one.device) {
                                listing.names[usize::from(!one.input)].push(name.clone());
                            }
                        }
                    }
                    listing.names.iter_mut().for_each(tidy);
                    // Sent every time, so a call that is gone is noticed and
                    // the listing stops with the last one.
                    watchers.retain(|w| w.send(Answer::Listed(listing.clone())).is_ok());
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    }
}

/// Waits for the first of a microphone's sound, as the one in use is heard
/// until then: a Bluetooth one takes a while to give any after it is open. One
/// that stays quiet is taken all the same, but not one that breaks off.
fn sounds(source: &mut Source, signs: &Signs) -> bool {
    let until = Instant::now() + QUIET;
    let given_up = || signs.given_up.load(Ordering::Relaxed);
    while source.frames().available() == 0 && Instant::now() < until && !given_up() {
        if signs.failed.load(Ordering::Relaxed) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

/// The system's own devices.
pub(in crate::voice) struct Hardware;

fn system() -> Hardware {
    Hardware
}

impl Backend for Hardware {
    type Stream = Stream;
    type Opened = Opened;
    fn open(&mut self, ask: &Ask, held: Held) -> Option<(Stream, Opened)> {
        let request = &ask.request;
        let Signs { failed, denied, .. } = &request.signs;
        let port = Port::find(request.device.as_deref(), ask.input, denied).ok()?;
        let failed = failed.clone();
        if ask.input {
            let (stream, mut source) = Source::open(port, failed, denied, held).ok()?;
            if request.beside && !sounds(&mut source, &request.signs) {
                return None;
            }
            Some((stream, Opened::Microphone(source)))
        } else {
            let (stream, sink) = Sink::open(port, failed, held, ask.everywhere).ok()?;
            Some((stream, Opened::Speaker(sink)))
        }
    }
    fn list(&mut self) -> Option<Listing> {
        watched()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::HashMap,
        sync::atomic::AtomicUsize,
        thread::{ThreadId, current},
    };

    /// What the stand-in devices did, as the test sees it.
    #[derive(Clone, Default)]
    struct World {
        opened: Arc<Mutex<Vec<(String, ThreadId)>>>,
        closed: Arc<Mutex<Vec<(String, ThreadId)>>>,
        /// Devices whose next open, or whose next close under the name with
        /// "'s end" to it, lasts until the test says so.
        gates: Arc<Mutex<HashMap<String, Receiver<()>>>>,
        /// What the system lists, or none when it cannot say.
        listing: Arc<Mutex<Option<Listing>>>,
        lists: Arc<AtomicUsize>,
    }

    impl World {
        /// Makes a device hang until this is told or dropped.
        fn hang(&self, name: &str) -> Sender<()> {
            let (release, gate) = channel();
            self.gates.lock().unwrap().insert(name.into(), gate);
            release
        }
        fn pass(&self, name: &str) {
            let gate = self.gates.lock().unwrap().remove(name);
            if let Some(gate) = gate {
                let _ = gate.recv();
            }
        }
        fn opened(&self) -> Vec<String> {
            let opened = self.opened.lock().unwrap();
            opened.iter().map(|(name, _)| name.clone()).collect()
        }
    }

    struct Fake(World);

    struct Stream {
        name: String,
        world: World,
    }

    impl Drop for Stream {
        fn drop(&mut self) {
            self.world.pass(&format!("{}'s end", self.name));
            let ended = (self.name.clone(), current().id());
            self.world.closed.lock().unwrap().push(ended);
        }
    }

    impl Backend for Fake {
        type Stream = Stream;
        type Opened = (String, Held);
        fn open(&mut self, ask: &Ask, held: Held) -> Option<(Stream, (String, Held))> {
            let name = ask.request.device.clone()?;
            assert_ne!(name, "faulty", "a driver fault");
            self.0.pass(&name);
            let begun = (name.clone(), current().id());
            self.0.opened.lock().unwrap().push(begun);
            let stream = Stream {
                name: name.clone(),
                world: self.0.clone(),
            };
            Some((stream, (name, held)))
        }
        fn list(&mut self) -> Option<Listing> {
            let listing = self.0.listing.lock().unwrap().clone();
            self.0.lists.fetch_add(1, Ordering::Relaxed);
            listing
        }
    }

    fn opener(
        world: &World,
    ) -> &'static Opener<(String, Held), impl Fn() -> Fake + Send + Sync + use<>> {
        let world = world.clone();
        let make = move || Fake(world.clone());
        Box::leak(Box::new(Opener::new(make, Duration::from_millis(5))))
    }

    fn ask(device: Option<&str>, ticket: u64) -> Ask {
        Ask {
            input: true,
            everywhere: false,
            request: Request::new(device.map(str::to_string), ticket),
        }
    }

    fn opened(answer: Answer<(String, Held)>) -> (u64, Option<(String, Held)>) {
        match answer {
            Answer::Opened { ticket, opened, .. } => (ticket, opened),
            Answer::Listed(_) | Answer::Unlisted => panic!("listed unasked"),
        }
    }

    fn until(what: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !what() {
            assert!(Instant::now() < end, "the device thread never got to it");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn a_device_that_hangs_holds_up_no_other_and_closes_where_it_opened() {
        let world = World::default();
        *world.listing.lock().unwrap() = Some(Listing::default());
        let release = world.hang("slow");
        let devices = opener(&world);
        let (answer, answers) = channel();
        let slow = ask(Some("slow"), 1);
        let signs = slow.request.signs.clone();
        devices.open(slow, &answer);
        until(|| signs.begun.get().is_some());
        // Another opens and closes meanwhile, and the devices are listed.
        devices.open(ask(Some("USB"), 2), &answer);
        let next = || answers.recv_timeout(Duration::from_secs(10)).unwrap();
        let (ticket, usb) = opened(next());
        assert_eq!((ticket, usb.is_some()), (2, true));
        drop(usb);
        until(|| world.closed.lock().unwrap().len() == 1);
        let (listed, lists) = channel();
        devices.watch(&listed);
        assert!(matches!(lists.recv(), Ok(Answer::Listed(_))));
        assert_eq!(world.opened(), ["USB"]);
        // How long it has been at it can be told.
        let begun = *signs.begun.get().unwrap();
        assert!(!signs.slow(begun + SLOW / 2) && signs.slow(begun + SLOW));
        release.send(()).unwrap();
        let (ticket, slow) = opened(next());
        let name = slow.as_ref().map(|s| s.0.as_str());
        assert_eq!((ticket, name), (1, Some("slow")));
        // Letting go of what was handed closes the stream on its own thread.
        drop(slow);
        until(|| world.closed.lock().unwrap().len() == 2);
        let opened_on = world.opened.lock().unwrap()[1].clone();
        assert_eq!(world.closed.lock().unwrap()[1], opened_on);
        assert_ne!(opened_on.1, current().id());
    }

    #[test]
    fn an_open_given_up_on_is_skipped_and_a_faulty_one_fails_alone() {
        let world = World::default();
        let devices = opener(&world);
        let (answer, answers) = channel();
        let given_up = ask(Some("Headset"), 1);
        given_up
            .request
            .signs
            .given_up
            .store(true, Ordering::Relaxed);
        devices.open(given_up, &answer);
        devices.open(ask(Some("faulty"), 2), &answer);
        devices.open(ask(None, 3), &answer);
        devices.open(ask(Some("USB"), 4), &answer);
        let mut answered: Vec<_> = (0..3)
            .map(|_| {
                let (ticket, opened) = opened(answers.recv().unwrap());
                (ticket, opened.map(|o| o.0))
            })
            .collect();
        answered.sort();
        assert_eq!(answered, [(2, None), (3, None), (4, Some("USB".into()))]);
        assert_eq!(world.opened(), ["USB"]);
        until(|| lock(&devices.used).is_empty());
    }

    #[test]
    fn a_device_that_hangs_is_not_opened_once_more_meanwhile() {
        let world = World::default();
        let release = world.hang("USB");
        let devices = opener(&world);
        let (answer, answers) = channel();
        let first = ask(Some("USB"), 1);
        let signs = first.request.signs.clone();
        devices.open(first, &answer);
        until(|| signs.begun.get().is_some());
        signs.given_up.store(true, Ordering::Relaxed);
        // Asked for again it waits, for as long as somebody waits for it.
        let again = [2, 3].map(|ticket| {
            let ask = ask(Some("USB"), ticket);
            let signs = ask.request.signs.clone();
            devices.open(ask, &answer);
            signs
        });
        again[0].given_up.store(true, Ordering::Relaxed);
        until(|| lock(&devices.used).len() == 2);
        assert!(world.opened().is_empty());
        assert!(again.iter().all(|signs| signs.begun.get().is_none()));
        release.send(()).unwrap();
        // What came too late closes before the device opens again.
        let (ticket, late) = opened(answers.recv().unwrap());
        assert_eq!((ticket, late.is_some()), (1, true));
        std::thread::sleep(LOOK * 2);
        assert_eq!(world.opened().len(), 1);
        drop(late);
        let (ticket, usb) = opened(answers.recv().unwrap());
        assert_eq!((ticket, usb.is_some()), (3, true));
        assert_eq!(world.closed.lock().unwrap().len(), 1);
    }

    #[test]
    fn an_open_waits_for_a_close_before_it_but_not_for_one_that_hangs() {
        let world = World::default();
        let devices = opener(&world);
        let (answer, answers) = channel();
        let open = |ticket| {
            devices.open(ask(Some("USB"), ticket), &answer);
            opened(answers.recv().unwrap()).1.unwrap()
        };
        let first = open(1);
        let release = world.hang("USB's end");
        drop(first);
        devices.open(ask(Some("Headset"), 2), &answer);
        std::thread::sleep(LOOK * 2);
        assert_eq!(world.opened(), ["USB"]);
        release.send(()).unwrap();
        let _headset = opened(answers.recv().unwrap()).1.unwrap();
        assert_eq!(world.closed.lock().unwrap().len(), 1);
        // One that never ends is waited for once.
        let second = open(3);
        let _hangs = world.hang("USB's end");
        drop(second);
        let asked = Instant::now();
        let _third = open(4);
        assert!(asked.elapsed() >= CLOSING);
        let asked = Instant::now();
        let _fourth = open(5);
        assert!(asked.elapsed() < CLOSING);
    }

    #[test]
    fn a_microphone_takes_over_with_its_first_sound() {
        let signs = Signs::default();
        let (mut into, ring) = super::super::ring(48);
        let mut source = Source::spoken(ring);
        let begun = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(60));
                into.write(&[0.5]);
            });
            assert!(sounds(&mut source, &signs));
        });
        assert!((60..1_000).contains(&begun.elapsed().as_millis()));
        // One that breaks off instead does not, and nobody waits for a quiet
        // one for good, or once it is given up on.
        source.frames().read(1, |_| ());
        signs.failed.store(true, Ordering::Relaxed);
        assert!(!sounds(&mut source, &signs));
        let begun = Instant::now();
        assert!(sounds(&mut source, &Signs::default()));
        assert!(begun.elapsed() >= QUIET);
        let begun = Instant::now();
        signs.given_up.store(true, Ordering::Relaxed);
        assert!(sounds(&mut source, &signs) && begun.elapsed() < QUIET);
    }

    #[test]
    fn a_microphone_waits_for_the_persons_leave_and_a_speaker_does_not() {
        use crate::voice::permission::stand_in::person;
        let world = World::default();
        let devices = opener(&world);
        let (answer, answers) = channel();
        let open = |leave, ask: Ask| {
            let person = person(leave);
            with_leave(person, ask, &answer, |a, to| devices.open(a, to));
            person
        };
        let next = || opened(answers.recv_timeout(Duration::from_secs(10)).unwrap());
        let microphone = ask(Some("USB"), 1);
        let unasked = open(Leave::Unasked, microphone);
        let speaker = Ask {
            input: false,
            ..ask(Some("Speakers"), 2)
        };
        open(Leave::Unasked, speaker);
        // The speaker opens while the question is still up.
        assert_eq!(next().0, 2);
        until(|| unasked.asked.lock().unwrap().is_some());
        let question = unasked.asked.lock().unwrap().take().unwrap();
        question.send(true).unwrap();
        let (ticket, usb) = next();
        assert_eq!((ticket, usb.map(|u| u.0)), (1, Some("USB".into())));
        // A refusal opens nothing and is told apart from a device that fails.
        let microphone = ask(Some("Headset"), 3);
        let denied = microphone.request.signs.denied.clone();
        open(Leave::Refused, microphone);
        let (ticket, none) = next();
        assert!(ticket == 3 && none.is_none() && denied.load(Ordering::Acquire));
        assert_eq!(world.opened.lock().unwrap().len(), 2);
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|n| n.to_string()).collect()
    }

    /// Waits for the next list, taking what comes before it.
    fn listed(
        answers: &Receiver<Answer<(String, Held)>>,
        kept: &mut Vec<(String, Held)>,
    ) -> Listing {
        loop {
            match answers.recv_timeout(Duration::from_secs(10)).unwrap() {
                Answer::Listed(listing) => return listing,
                Answer::Opened { opened, .. } => kept.extend(opened),
                Answer::Unlisted => {}
            }
        }
    }

    #[test]
    fn a_watching_call_is_listed_to_with_its_held_devices_until_it_goes() {
        let world = World::default();
        let system = Listing {
            names: [names(&["Built-in"]), names(&["Speakers"])],
            defaults: [Some("Built-in".into()), Some("Speakers".into())],
            ..Listing::default()
        };
        *world.listing.lock().unwrap() = Some(system.clone());
        let devices = opener(&world);
        let (answer, answers) = channel();
        let mut kept = vec![];
        devices.watch(&answer);
        assert_eq!(listed(&answers, &mut kept), system);
        // A device held open counts as plugged in, though a busy one may not
        // be listed.
        devices.open(ask(Some("USB"), 1), &answer);
        let with_usb = loop {
            let listing = listed(&answers, &mut kept);
            if !kept.is_empty() {
                break listing;
            }
        };
        assert_eq!(with_usb.names[0], names(&["Built-in", "USB"]));
        assert_eq!(with_usb.names[1], names(&["Speakers"]));
        // A list the system could not give is told as that, not as empty.
        *world.listing.lock().unwrap() = None;
        let lists = |n| {
            let at = world.lists.load(Ordering::Relaxed) + n;
            until(|| world.lists.load(Ordering::Relaxed) >= at);
        };
        // Two more lists, so the last one read before is out.
        lists(2);
        while answers.try_recv().is_ok() {}
        lists(2);
        let mut told = answers.try_iter().peekable();
        assert!(told.peek().is_some() && told.all(|a| matches!(a, Answer::Unlisted)));
        // A call that is gone stops the listing once it is noticed, also
        // while there is nothing to list.
        drop(answers);
        lists(1);
        let after = world.lists.load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(60));
        assert!(world.lists.load(Ordering::Relaxed) <= after + 1);
    }

    #[test]
    fn a_servers_list_is_whole_and_a_held_device_it_leaves_out_is_gone() {
        let world = World::default();
        let mut server = Listing {
            names: [names(&["Built-in"]), names(&["Speakers"])],
            ..Listing::default()
        };
        server.known.server = true;
        *world.listing.lock().unwrap() = Some(server.clone());
        let devices = opener(&world);
        let (answer, answers) = channel();
        let mut kept = vec![];
        devices.open(ask(Some("USB"), 1), &answer);
        devices.watch(&answer);
        while kept.is_empty() {
            listed(&answers, &mut kept);
        }
        assert_eq!(listed(&answers, &mut kept), server);
    }
}

/// A Mac shows an orange light for as long as any app keeps a microphone
/// open, so one let go of has to stop.
#[cfg(all(test, target_os = "macos"))]
mod system {
    use super::*;
    use crate::voice::permission::MICROPHONE;
    use std::ffi::c_void;

    /// What a property of the system's sound is asked by: its name in four
    /// letters, everywhere, on the main element.
    #[repr(C)]
    struct Address([u32; 3]);
    #[link(name = "CoreAudio", kind = "framework")]
    unsafe extern "C" {
        fn AudioObjectGetPropertyData(
            object: u32,
            address: *const Address,
            of_what: u32,
            what: *const c_void,
            size: *mut u32,
            into: *mut u32,
        ) -> i32;
    }
    fn property<const N: usize>(object: u32, name: &[u8; 4]) -> Vec<u32> {
        let address = Address([*name, *b"glob", [0; 4]].map(u32::from_be_bytes));
        let (mut into, mut size) = ([0; N], 4 * N as u32);
        // SAFETY: `into` has room for as many bytes as `size` says, and both
        // outlive the call.
        let told = unsafe {
            let into = into.as_mut_ptr();
            AudioObjectGetPropertyData(object, &address, 0, std::ptr::null(), &mut size, into)
        };
        assert_eq!(told, 0, "{}", String::from_utf8_lossy(name));
        into[..size as usize / 4].to_vec()
    }
    /// The devices some app has running: kAudioHardwarePropertyDevices, then
    /// kAudioDevicePropertyDeviceIsRunningSomewhere of each.
    fn running() -> Vec<u32> {
        let mut devices = property::<64>(1, b"dev#");
        devices.retain(|d| property::<1>(*d, b"gone") != [0]);
        devices
    }

    #[test]
    #[ignore = "opens the Mac's microphones"]
    fn a_microphone_let_go_of_stops() {
        // A question on the screen would be waited for without an end.
        assert_eq!(MICROPHONE.leave(), Leave::Given);
        let quiet = running();
        let listing = system().list().unwrap();
        // A call lists them every two seconds.
        assert_eq!(running(), quiet, "a listing left one open");
        println!("microphones: {listing:?}");
        let named = listing.names[0].iter().cloned().map(Some);
        for device in std::iter::once(None).chain(named) {
            let (tell, told) = channel();
            let ask = Ask {
                input: true,
                everywhere: false,
                request: Request::new(device.clone(), 1),
            };
            open(ask, &tell);
            let answer = told.recv_timeout(Duration::from_secs(10)).unwrap();
            let Answer::Opened { opened, .. } = answer else {
                panic!("not what was asked");
            };
            let microphone = opened.and_then(Opened::microphone);
            let mut microphone = microphone.unwrap_or_else(|| panic!("{device:?} did not open"));
            std::thread::sleep(Duration::from_millis(500));
            let now = running();
            assert_eq!(now.len(), quiet.len() + 1, "{device:?}: {quiet:?} {now:?}");
            assert!(microphone.frames().available() > 0, "{device:?} is silent");
            drop(microphone);
            let due = Instant::now() + Duration::from_secs(3);
            while running() != quiet {
                assert!(Instant::now() < due, "{device:?} still runs");
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}
