//! The thread that owns one helper. It starts the helper, sends it all the
//! page is given, takes every picture it paints, answers the bridge, and
//! closes it when the body lets go. It is the only writer to the helper; the
//! UI thread only queues messages for it and reads what it shares, so it
//! never waits for the engine.
use super::setup::Setup;
use super::told::{Line, PageLog};
use sound::Sound;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use stellarr_client::chat_ops::activities::{
    Caller, Device, DeviceAsk, DockAsk, Local, Tile, level_push, local, volume_pushed,
};
use stellarr_client::voice::level::{Meter, Reading};
use stellarr_client::voice::tap::{Kind, Tap};
use stellarr_engine::{Engine, FromHelper, Open, Picture, ToHelper};

mod sound;

/// How long a helper whose body went has to close before it is stopped.
pub(super) const ON_DROP: Duration = Duration::from_secs(5);
/// The same when the body went with a panic: the app is about to say it
/// failed, and a page must not play on behind that.
pub(super) const ON_PANIC: Duration = Duration::from_millis(300);
/// How often a page hears the microphone's level, as on the web.
const LEVEL: Duration = Duration::from_millis(50);
/// The engine's error numbers for a certificate it does not take.
const CERTIFICATES: std::ops::RangeInclusive<i32> = -299..=-200;

/// Pump threads that have not ended yet, each with its helper.
static PUMPS: AtomicUsize = AtomicUsize::new(0);

/// One pump thread in `PUMPS`, for as long as the thread or its start
/// holds it.
struct Counted;

impl Counted {
    fn new() -> Self {
        PUMPS.fetch_add(1, Ordering::AcqRel);
        Counted
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        PUMPS.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Waits up to `patience` for every page's helper to be gone. Gives how
/// many ran when it was called and how many still run.
pub(crate) fn wait_for_pages(patience: Duration) -> (usize, usize) {
    let start = Instant::now();
    let running = PUMPS.load(Ordering::Acquire);
    loop {
        let left = PUMPS.load(Ordering::Acquire);
        if left == 0 || start.elapsed() >= patience {
            return (running, left);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
/// What a page hears when the app has no room to ask for it.
const ENDED: &str = r#"{"error":"The activity has ended.","status":410,"code":"unavailable"}"#;

pub(super) type Waker = Arc<dyn Fn() + Send + Sync>;
/// A picture size in pixels and the scale that keeps the page's own box.
pub(super) type Size = (u32, u32, f32);

pub(super) enum Msg {
    /// The helper said something: read all it said.
    Heard,
    Resize(Size),
    Send(ToHelper),
    /// The page hears this meter's level from now on, or none.
    Meter(Option<Arc<Meter>>),
    /// Close the helper, waiting this long for it.
    Stop(Duration),
}

/// Why a page cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::chat_ops) enum Failure {
    /// The helper did not start or did not say hello in time.
    Start,
    /// The helper crashed or went away.
    Stopped,
    /// The provider's player did not load, or its frame left the provider.
    Load,
    /// The activity's own address has no certificate the engine takes.
    Certificate,
}

/// What the UI hears of once, in order.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Note {
    /// The page's focus left past its last stop (true) or its first.
    Left(bool),
    /// The page asks to see the dock a moment.
    Peek,
    /// A download was saved under this name.
    Saved(String),
    /// The page asks for the pointer (true) or let it go.
    PointerLock(bool),
    /// The page went into its own full screen, or left it.
    Fullscreen(bool),
    /// The page copied this text.
    Copied(String),
    /// A player opened this address in a new window.
    Popup(String),
    /// What the page wants of a device, by its question's number.
    Device(DeviceAsk, Device, u32),
    /// The microphone whose level the page hears opened (true), or did not
    /// open or went.
    Level(bool),
}

/// The page's state as the pump last heard it.
#[derive(Default)]
pub(super) struct Status {
    /// The host page's own document loaded, or the player inside it.
    pub ready: bool,
    pub failure: Option<Failure>,
    /// CEF's cursor number.
    pub cursor: u32,
    /// The page keeps full screen's bottom edge (`shell.dock.hold`).
    pub held: bool,
    pub notes: Vec<Note>,
    /// Every place the page has for a camera, when that changed.
    pub tiles: Option<Vec<Tile>>,
    /// Where in the picture the page has a list open; empty without one.
    pub list: stellarr_engine::wire::Rect,
    /// Something drawn changed since the UI last looked.
    pub changed: bool,
}

/// What the pump and the UI share.
pub(super) struct Shared {
    /// Always whole: every frame changes only its dirty part.
    pub picture: Mutex<Picture>,
    status: Mutex<Status>,
    shown: AtomicBool,
    /// A picture arrived that the UI has not drawn; one wake covers many.
    pub fresh: AtomicBool,
    wake: Option<Waker>,
    /// The taps the page's sound went to, which a test takes from itself.
    #[cfg(test)]
    pub sounds: Mutex<Vec<Tap>>,
    /// The pump's own queue, for a test to speak to the helper.
    #[cfg(test)]
    pub tx: Sender<Msg>,
}

impl Shared {
    fn wake(&self) {
        if let Some(wake) = &self.wake {
            wake()
        }
    }
    pub(super) fn status(&self) -> MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// A change the UI draws; it is woken for it only while it shows the page.
    fn change(&self, change: impl FnOnce(&mut Status) -> bool) {
        let changed = {
            let mut status = self.status();
            let changed = change(&mut status);
            status.changed |= changed;
            changed
        };
        if changed && self.shown.load(Ordering::Relaxed) {
            self.wake()
        }
    }
    /// The host page loaded, or failed to. The app is woken even while it
    /// hides the page: what the page was told before it loaded goes to it
    /// then.
    fn load(&self, ready: bool) {
        {
            let mut status = self.status();
            if std::mem::replace(&mut status.ready, ready) == ready {
                return;
            }
            status.changed = true;
        }
        self.wake()
    }
    pub(super) fn note(&self, note: Note) {
        self.status().notes.push(note);
        self.wake()
    }
    /// Hidden too, a page keeps whose cameras it has.
    fn lay(&self, tiles: Vec<Tile>) {
        self.status().tiles = Some(tiles);
        self.wake()
    }
    fn fail(&self, failure: Failure) {
        {
            let mut status = self.status();
            status.failure.get_or_insert(failure);
            status.changed = true;
        }
        self.wake()
    }
    fn frame(&self) {
        if self.shown.load(Ordering::Relaxed) && !self.fresh.swap(true, Ordering::AcqRel) {
            self.wake()
        }
    }
}

/// One helper start, as the body holds it. Dropping it closes the helper
/// without waiting.
pub(super) struct Run {
    tx: Sender<Msg>,
    pub shared: Arc<Shared>,
    done: Receiver<()>,
}

impl Run {
    /// Starts a pump thread that starts the helper with `open`, at `size`.
    pub(super) fn start(
        setup: Arc<Setup>,
        open: Open,
        size: Size,
        shown: bool,
        caller: Option<Caller>,
        wake: Option<Waker>,
    ) -> Run {
        let (tx, rx) = channel();
        let shared = Arc::new(Shared {
            picture: Mutex::new(Picture::default()),
            status: Mutex::new(Status::default()),
            shown: AtomicBool::new(shown),
            fresh: AtomicBool::new(false),
            wake,
            #[cfg(test)]
            sounds: Mutex::default(),
            #[cfg(test)]
            tx: tx.clone(),
        });
        let (finished, done) = channel();
        let pump = Pump {
            setup,
            shared: shared.clone(),
            tx: tx.clone(),
            caller,
            player: open.player.then(|| open.src.clone()),
            own: open.pass.is_some().then(|| open.src.clone()),
            size: None,
            stopping: false,
            sound: Sound::new(open.volume),
            meter: None,
            log: PageLog::new(&open),
        };
        let counted = Counted::new();
        let started = std::thread::Builder::new()
            .name("activity-page".into())
            .spawn(move || {
                let _counted = counted;
                pump.run(rx, open, size, finished)
            });
        if started.is_err() {
            shared.fail(Failure::Start);
        }
        Run { tx, shared, done }
    }
    pub(super) fn send(&self, message: ToHelper) {
        let _ = self.tx.send(Msg::Send(message));
    }
    pub(super) fn resize(&self, size: Size) {
        let _ = self.tx.send(Msg::Resize(size));
    }
    pub(super) fn meter(&self, meter: Option<Arc<Meter>>) {
        let _ = self.tx.send(Msg::Meter(meter));
    }
    pub(super) fn show(&self, shown: bool) {
        self.shared.shown.store(shown, Ordering::Relaxed);
    }
    /// Closes the helper within `patience`. What it gives back hears once the
    /// helper is gone and its profile removed.
    pub(super) fn stop(mut self, patience: Duration) -> Receiver<()> {
        let _ = self.tx.send(Msg::Stop(patience));
        std::mem::replace(&mut self.done, channel().1)
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let patience = if std::thread::panicking() {
            ON_PANIC
        } else {
            ON_DROP
        };
        let _ = self.tx.send(Msg::Stop(patience));
    }
}

struct Pump {
    setup: Arc<Setup>,
    shared: Arc<Shared>,
    /// Its own queue, for the helper's wake and the room's replies.
    tx: Sender<Msg>,
    caller: Option<Caller>,
    /// The address of the player it shows; None for an activity.
    player: Option<String>,
    /// The address of an activity with an origin of its own.
    own: Option<String>,
    /// The size the helper was told last.
    size: Option<Size>,
    /// The close is ours: the helper going away is no failure.
    stopping: bool,
    sound: Sound,
    /// The microphone's level the page hears: whether it opened yet, and
    /// when the page is told next.
    meter: Option<(Arc<Meter>, bool, Instant)>,
    log: PageLog,
}

impl Pump {
    fn run(mut self, rx: Receiver<Msg>, open: Open, size: Size, finished: Sender<()>) {
        #[cfg(test)]
        self.setup
            .watch
            .runs
            .lock()
            .unwrap()
            .push(self.shared.clone());
        let tx = self.tx.clone();
        let wake = Box::new(move || {
            let _ = tx.send(Msg::Heard);
        });
        self.tell(self.log.opens());
        let profile = self.setup.profile();
        let started = match &profile {
            Ok(profile) => self.setup.spawn(profile, &open, wake),
            Err(error) => Err(std::io::Error::other(error.to_string())),
        };
        let profile = profile.ok();
        let started = started.inspect_err(|error| self.tell(self.log.unstarted(error)));
        let Ok((engine, events)) = started else {
            self.shared.fail(Failure::Start);
            // The body still holds this start; it lets go with a stop.
            for msg in &rx {
                if matches!(msg, Msg::Stop(_)) {
                    break;
                }
            }
            finish(profile);
            let _ = finished.send(());
            return;
        };
        #[cfg(test)]
        {
            use std::sync::atomic::Ordering::Relaxed;
            let watch = &self.setup.watch;
            watch.starts.fetch_add(1, Relaxed);
            *watch.pid.lock().unwrap() = engine.pid();
        }
        // The helper makes the browser on `Open`, at the size it was told.
        self.resize(&engine, size);
        // A player saves nothing.
        let downloads = match self.player {
            Some(_) => None,
            None => self.setup.downloads(),
        };
        let downloads = downloads.map_or_else(String::new, |d| d.to_string_lossy().into_owned());
        let _ = engine.send(&ToHelper::Open(Open { downloads, ..open }));
        self.drain(&engine, &events);
        let mut patience = ON_DROP;
        while let Some(msg) = self.next(&rx, &engine) {
            match msg {
                Msg::Heard => self.drain(&engine, &events),
                Msg::Resize(size) => self.resize(&engine, size),
                Msg::Meter(meter) => self.meter = meter.map(|m| (m, false, Instant::now())),
                Msg::Send(message) => {
                    if let ToHelper::Push { body } = &message
                        && let Some(level) = volume_pushed(body)
                    {
                        self.sound.level(level);
                    }
                    if let Some(line) = self.log.say(&message) {
                        self.tell(line)
                    }
                    let _ = engine.send(&message);
                }
                Msg::Stop(wait) => {
                    patience = wait;
                    break;
                }
            }
        }
        self.stopping = true;
        #[cfg(test)]
        self.setup.watch.stops.lock().unwrap().push(patience);
        engine.close(patience);
        self.tell(self.log.closed());
        drop(engine);
        finish(profile);
        let _ = finished.send(());
    }

    /// The next message, with the microphone's level told in time meanwhile
    /// and a video that waits too long put in the log.
    fn next(&mut self, rx: &Receiver<Msg>, engine: &Engine) -> Option<Msg> {
        loop {
            let level = self.meter.as_ref().map(|(_, _, due)| *due);
            let stall = self.log.due();
            let Some(due) = level.into_iter().chain(stall).min() else {
                return rx.recv().ok();
            };
            let now = Instant::now();
            // A busy queue holds no level up for longer than one message.
            if due <= now {
                if level.is_some_and(|due| due <= now) {
                    self.measure(engine);
                }
                let late = self.log.waiting(now);
                late.into_iter().for_each(|line| self.tell(line));
                continue;
            }
            match rx.recv_timeout(due - now) {
                Ok(msg) => return Some(msg),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    fn tell(&self, line: Line) {
        #[cfg(test)]
        self.setup.watch.told.lock().unwrap().push(line.1.clone());
        line.tell()
    }

    /// Tells the page the microphone's level now.
    fn measure(&mut self, engine: &Engine) {
        let Some((meter, opened, due)) = &mut self.meter else {
            return;
        };
        *due = Instant::now() + LEVEL;
        match meter.read() {
            Reading::Waiting => {}
            Reading::Level(level) => {
                if !std::mem::replace(opened, true) {
                    self.shared.note(Note::Level(true));
                }
                let body = level_push(level);
                let _ = engine.send(&ToHelper::Push { body });
            }
            Reading::Lost => {
                self.meter = None;
                self.shared.note(Note::Level(false));
            }
        }
    }

    fn resize(&mut self, engine: &Engine, size: Size) {
        if self.size != Some(size) {
            self.size = Some(size);
            let (width, height, scale) = size;
            let _ = engine.send(&ToHelper::Resize {
                width,
                height,
                scale,
            });
        }
    }

    fn drain(&mut self, engine: &Engine, events: &Receiver<FromHelper>) {
        while let Ok(message) = events.try_recv() {
            self.hear(engine, message)
        }
    }

    fn hear(&mut self, engine: &Engine, message: FromHelper) {
        if let Some(line) = self.log.hear(&message, Instant::now()) {
            self.tell(line)
        }
        match message {
            FromHelper::Frame {
                slot,
                width,
                height,
                dirty,
            } => {
                // Every frame is taken, shown or not: each changes only its
                // dirty part of the picture.
                #[cfg(test)]
                let started = std::time::Instant::now();
                let taken = self
                    .shared
                    .picture
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take(engine, slot, width, height, dirty);
                #[cfg(test)]
                self.watch_frame(started.elapsed(), (width, height));
                if taken.is_ok() {
                    self.shared.frame()
                }
            }
            // The page around a player is the helper's own; what loads is
            // the player inside it, whatever its provider answered.
            FromHelper::Loaded { url, status, main } => match &self.player {
                None if main => self.shared.load((200..300).contains(&status)),
                Some(src) if !main && origin(&url) == origin(src) => self.shared.load(true),
                _ => {}
            },
            FromHelper::Failed { url, .. } if self.player.as_ref() == Some(&url) => {
                self.shared.fail(Failure::Load)
            }
            // It names no address when there is no page at all.
            FromHelper::Failed { url, .. } if url.is_empty() => self.shared.fail(Failure::Start),
            FromHelper::Failed { url, code, .. }
                if self.own.as_ref() == Some(&url) && CERTIFICATES.contains(&code) =>
            {
                self.shared.fail(Failure::Certificate)
            }
            FromHelper::Popup { url } if self.player.is_some() => {
                self.shared.note(Note::Popup(url))
            }
            // A player has nothing to ask the app.
            FromHelper::Bridge { .. } if self.player.is_some() => {}
            FromHelper::Cursor(kind) => self
                .shared
                .change(|s| std::mem::replace(&mut s.cursor, kind) != kind),
            FromHelper::List(at) => self
                .shared
                .change(|s| std::mem::replace(&mut s.list, at) != at),
            FromHelper::Bridge { id, body } => self.bridge(engine, id, body),
            FromHelper::TakeFocus { next } => self.shared.note(Note::Left(next)),
            FromHelper::Downloaded { name, .. } => self.shared.note(Note::Saved(name)),
            FromHelper::PointerLock(on) => self.shared.note(Note::PointerLock(on)),
            FromHelper::Fullscreen(on) => self.shared.note(Note::Fullscreen(on)),
            FromHelper::Clipboard { text } => self.shared.note(Note::Copied(text)),
            FromHelper::Crashed { .. } => self.shared.fail(Failure::Stopped),
            FromHelper::Closed if !self.stopping => {
                self.shared.fail(Failure::Stopped);
                self.tell(self.log.died(engine.ended()));
            }
            #[cfg(test)]
            FromHelper::Console { text, .. } => {
                let watch = &self.setup.watch;
                let runs = watch.runs.lock().unwrap();
                let at = runs.iter().position(|r| Arc::ptr_eq(r, &self.shared));
                let start = at.map_or(0, |at| at + 1);
                watch.console.lock().unwrap().push((start, text));
            }
            FromHelper::AudioStart { rate, .. } => {
                // A player that is heard has loaded, all of its page or not.
                if self.player.is_some() {
                    self.shared.load(true)
                }
                let tap = self.tap();
                self.sound.start(rate, tap);
            }
            FromHelper::Audio {
                channels, samples, ..
            } => {
                #[cfg(test)]
                self.setup.watch.audio.fetch_add(1, Ordering::Relaxed);
                if !self.sound.playing() {
                    // A stream the helper never announced is at its own rate.
                    let tap = self.tap();
                    self.sound.start(48_000, tap);
                }
                self.sound.play(channels, &samples);
            }
            FromHelper::AudioStop => self.sound.stop(),
            _ => {}
        }
    }

    /// A tap for the page's sound: the shared mixer's, which plays into the
    /// call or on the speaker.
    #[cfg(not(test))]
    fn tap(&self) -> Tap {
        Tap::open(Kind::Game)
    }
    /// A test takes from its tap itself, and no speaker plays it.
    #[cfg(test)]
    fn tap(&self) -> Tap {
        let tap = Tap::detached(Kind::Game);
        self.shared.sounds.lock().unwrap().push(tap.clone());
        tap
    }

    #[cfg(test)]
    fn watch_frame(&self, took: Duration, size: (u32, u32)) {
        let watch = &self.setup.watch;
        watch.frames.fetch_add(1, Ordering::Relaxed);
        watch.takes.lock().unwrap().push(took);
        *watch.size.lock().unwrap() = size;
        watch
            .first
            .lock()
            .unwrap()
            .get_or_insert_with(std::time::Instant::now);
    }

    /// The dock, the devices and the cameras are the app's and answered at
    /// once; every other request goes to the room task, whose answer comes back through
    /// this queue. What the person says of a device follows as a push.
    fn bridge(&self, engine: &Engine, id: u64, body: String) {
        if let Some(asked) = local(&body) {
            match asked {
                Local::Dock(DockAsk::Hold) => self
                    .shared
                    .change(|s| !std::mem::replace(&mut s.held, true)),
                Local::Dock(DockAsk::Release) => self
                    .shared
                    .change(|s| std::mem::replace(&mut s.held, false)),
                Local::Dock(DockAsk::Peek) => self.shared.note(Note::Peek),
                Local::Device(ask, device, id) => self.shared.note(Note::Device(ask, device, id)),
                Local::Tiles(tiles) => self.shared.lay(tiles),
            }
            let body = "{}".into();
            let _ = engine.send(&ToHelper::Reply { id, ok: true, body });
            return;
        }
        let Some(caller) = &self.caller else {
            let body = ENDED.into();
            let _ = engine.send(&ToHelper::Reply {
                id,
                ok: false,
                body,
            });
            return;
        };
        let tx = self.tx.clone();
        caller.call(
            body,
            Box::new(move |ok, body| {
                let _ = tx.send(Msg::Send(ToHelper::Reply { id, ok, body }));
            }),
        );
    }
}

/// The scheme, the host and the port an https address starts with.
pub(super) fn origin(url: &str) -> &str {
    let host = "https://".len();
    let end = url.get(host..).and_then(|rest| rest.find(['/', '?', '#']));
    end.map_or(url, |end| &url[..host + end])
}

/// Removes a profile once its helper is gone.
fn finish(profile: Option<PathBuf>) {
    if let Some(profile) = profile {
        let _ = std::fs::remove_dir_all(profile);
    }
}
