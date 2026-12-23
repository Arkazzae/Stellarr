//! Microphones and speakers through the computer's sound server, PulseAudio
//! or PipeWire answering as one. Both tell of their devices in words for
//! people and take a stream for a device of one's choice, which ALSA's way
//! to them does not.
//!
//! The connection, its streams and everything asked of the server live on
//! one thread, which waits in the library's own loop and lets go of the
//! server once nothing has used it for a while. The others hand it jobs. A
//! stream that is slow to begin, and a device that is waited for, hold up
//! only whoever asked for them. A stream's sound is taken and given in the
//! loop's callbacks: they copy, and never wait for anybody.
mod library;
#[cfg(test)]
mod live;
mod names;
use super::{
    super::told::{self, Asked},
    Flag,
    plugged::Listing,
};
use crate::{language, tr};
use library::*;
use names::{Node as Device, Survey};
use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, CString, c_char, c_int, c_void},
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::{null, null_mut},
    rc::Rc,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SendError, Sender, channel},
    },
    time::{Duration, Instant},
};

/// Every stream is stereo at 48 kHz in floats, which the call works in: the
/// server fits it to the device.
pub(super) const RATE: u32 = 48_000;
pub(super) const CHANNELS: usize = 2;
const FRAME: usize = CHANNELS * size_of::<f32>();
/// The most a speaker is ahead of its device, and how much it asks for at a
/// time; a microphone hands over as much at a time.
const AHEAD: Duration = Duration::from_millis(40);
const PIECE: Duration = Duration::from_millis(10);
/// A speaker that ran out goes further ahead by this from then on, up to
/// the most: a computer that is slow to come back to it has more time.
const FURTHER: Duration = Duration::from_millis(20);
const AHEAD_MOST: Duration = Duration::from_millis(100);

/// How long the server may take to let the app in, to answer a question and
/// to make a stream.
const ENTRY: Duration = Duration::from_secs(5);
const ANSWER: Duration = Duration::from_secs(2);
/// How long a server that was just lost, and a device on it, is waited for:
/// one that starts again has its devices back a moment after itself.
const RETURN: Duration = Duration::from_secs(3);
/// How long a stream's device may be gone before the stream has lost it. A
/// Bluetooth headset goes and comes back each time its microphone is opened
/// or closed.
const GONE: Duration = Duration::from_millis(1500);
/// How soon a stream's device is looked at once some device changed, and
/// again while it is gone.
const LOOK: Duration = Duration::from_millis(250);
/// How long the connection is kept with nothing to do.
const IDLE: Duration = Duration::from_secs(20);

/// What a stream does: fills what plays next, to be heard after so long, or
/// takes what was recorded, always in whole frames.
pub(super) enum Sound {
    Plays(Box<Fill>),
    Records(Box<Take>),
}
type Fill = dyn FnMut(&mut [f32], Option<Duration>) + Send;
type Take = dyn FnMut(&[f32]) + Send;

enum Job {
    /// Whether sound goes through a server.
    Reach(Sender<bool>),
    List(Sender<Option<Listing>>),
    Open(Order),
    Close(u64),
}
/// A stream asked for.
struct Order {
    /// A device by the server's name for it, or the system's for none.
    device: Option<String>,
    sound: Sound,
    /// Raised when the stream has lost its device or the server.
    failed: Flag,
    answer: Answer,
}
/// Where the number of a stream goes, or why there is none.
type Answer = Sender<Result<u64, String>>;

/// An open stream; it closes when dropped.
pub(in crate::voice) struct Stream(u64);
impl Drop for Stream {
    fn drop(&mut self) {
        send(Job::Close(self.0));
    }
}

/// Whether a sound server is there: one answers now, or one has answered
/// since the app started. After that ALSA is never turned to, as it could
/// take the very devices the server is about to come back for.
pub(super) fn reached() -> bool {
    ask(Job::Reach).unwrap_or(false)
}
/// Whether one has answered since the app started, without asking now.
pub(super) fn known() -> bool {
    KNOWN.load(Ordering::Relaxed)
}
/// The server's devices, or none when it does not answer now.
pub(super) fn list() -> Option<Listing> {
    ask(Job::List).flatten()
}
/// Which server it is, once a device was looked for on it.
pub(super) fn called() -> String {
    let called = CALLED.lock().unwrap_or_else(PoisonError::into_inner);
    called.clone().unwrap_or_else(|| "a sound server".into())
}
/// Opens the device of this name, or the system's. An error is for the log.
pub(super) fn open(device: Option<&str>, sound: Sound, failed: Flag) -> Result<Stream, String> {
    let device = device.map(str::to_owned);
    ask(|answer| {
        Job::Open(Order {
            device,
            sound,
            failed,
            answer,
        })
    })
    .unwrap_or_else(|| Err(UNANSWERED.into()))
    .map(Stream)
}

/// The way to the thread: its jobs, and the bell that ends its wait.
struct Hand {
    jobs: Sender<Job>,
    bell: Bell,
}
/// The loop of a thread. It is never freed, so whoever holds this may ring.
#[derive(Clone, Copy)]
struct Bell(&'static Library, *mut Mainloop);
// SAFETY: `pa_mainloop_wakeup` is the one call the library allows from other
// threads, and the only one made through a bell there.
unsafe impl Send for Bell {}

static HAND: Mutex<Option<Hand>> = Mutex::new(None);

fn ask<T>(job: impl FnOnce(Sender<T>) -> Job) -> Option<T> {
    let (answer, told) = channel();
    send(job(answer)).then(|| told.recv().ok()).flatten()
}
/// Hands the thread a job, starting it on first use and again if it is ever
/// gone. False without the library.
fn send(mut job: Job) -> bool {
    let Some(library) = library() else {
        return false;
    };
    let mut hand = HAND.lock().unwrap_or_else(PoisonError::into_inner);
    for _ in 0..2 {
        if hand.is_none() {
            *hand = start(library);
        }
        let Some(Hand { jobs, bell }) = &*hand else {
            return false;
        };
        match jobs.send(job) {
            Ok(()) => {
                // SAFETY: the loop is never freed.
                unsafe { (bell.0.mainloop_wakeup)(bell.1) };
                return true;
            }
            Err(SendError(back)) => job = back,
        }
        *hand = None;
    }
    false
}
fn start(library: &'static Library) -> Option<Hand> {
    // SAFETY: makes a loop of its own.
    let bell = Bell(library, unsafe { (library.mainloop_new)() });
    if bell.1.is_null() {
        return None;
    }
    let (jobs, asked) = channel();
    std::thread::Builder::new()
        .name("sound-server".into())
        .spawn(move || Desk::new(bell).serve(&asked))
        .ok()?;
    Some(Hand { jobs, bell })
}

/// The thread's side: the connection and the streams on it.
struct Desk {
    lib: &'static Library,
    turning: *mut Mainloop,
    // The streams go before the server they are on.
    voices: Vec<Voice>,
    /// Streams asked for just after the server was lost, whose device has yet
    /// to come back, and when it is looked for next.
    orders: Vec<Order>,
    retry: Option<Instant>,
    server: Option<Server>,
    /// When the server last went away by itself, and whether it still is.
    lost: Option<Instant>,
    away: bool,
    /// When the devices of the streams are looked at next.
    look: Option<Instant>,
    /// When the server was last needed.
    used: Instant,
    /// The loop failed, and is no good for another turn.
    broken: Cell<bool>,
}
/// A server has answered since the app started.
static KNOWN: AtomicBool = AtomicBool::new(false);
/// What the server last called itself.
static CALLED: Mutex<Option<String>> = Mutex::new(None);
/// The streams opened so far, by any thread there was.
static OPENED: AtomicU64 = AtomicU64::new(0);

const UNANSWERED: &str = "no sound server answers";

/// A step of the library's loop that failed: the connection is no good.
struct Broken;

impl Desk {
    fn new(bell: Bell) -> Self {
        let Bell(lib, turning) = bell;
        Self {
            lib,
            turning,
            voices: Vec::new(),
            orders: Vec::new(),
            retry: None,
            server: None,
            lost: None,
            away: false,
            look: None,
            used: Instant::now(),
            broken: Cell::new(false),
        }
    }
    fn serve(mut self, jobs: &Receiver<Job>) {
        // A loop that broke is never turned again: the next job finds this
        // thread gone and starts one with a loop of its own.
        while !self.broken.get() {
            let job = if self.server.is_none() {
                let next = match self.retry {
                    Some(at) => jobs.recv_timeout(at.saturating_duration_since(Instant::now())),
                    None => jobs.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };
                match next {
                    Ok(job) => Some(job),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                let idle = self.voices.is_empty().then(|| self.used + IDLE);
                let coming = self.voices.iter().filter_map(|v| v.coming.as_ref());
                let until = coming.map(|c| c.until).chain(self.look);
                let until = until.chain(self.retry).chain(idle).min();
                match self.turn(until, Some(jobs)) {
                    Ok(job) => job,
                    Err(Broken) => {
                        self.lose();
                        None
                    }
                }
            };
            if language::follow() {
                for voice in &self.voices {
                    voice.raw.call(title(voice.ear.records()));
                }
            }
            if let Some(job) = job {
                self.used = Instant::now();
                self.answer(job);
            }
            self.attend();
        }
    }
    fn answer(&mut self, job: Job) {
        match job {
            Job::Reach(answer) => {
                let _ = answer.send(self.reach() || known());
            }
            Job::List(answer) => {
                let _ = answer.send(self.list());
            }
            Job::Open(order) => self.open(order),
            Job::Close(id) => self.voices.retain(|v| v.id != id),
        }
    }
    /// What there is to do between jobs.
    fn attend(&mut self) {
        let now = Instant::now();
        if self.retry.take_if(|at| *at <= now).is_some() {
            for order in std::mem::take(&mut self.orders) {
                self.open(order);
            }
        }
        let Some(server) = &self.server else { return };
        if !server.stands() {
            return self.lose();
        }
        if server.stirred.take() && !self.voices.is_empty() {
            self.look.get_or_insert(now + LOOK);
        }
        self.settle(now);
        if self.look.is_some_and(|at| at <= now) {
            self.look = None;
            self.look_after(now);
        }
        if self.voices.is_empty() && now.duration_since(self.used) >= IDLE {
            self.server = None;
        }
    }
    /// The server went away, and its streams with it.
    fn lose(&mut self) {
        let open = self.voices.len();
        told::server(&format!("{} went away, streams open: {open}", called()));
        self.voices.clear();
        self.server = None;
        self.look = None;
        self.lost = Some(Instant::now());
        self.away = true;
    }

    /// One turn of the loop: waits for the server, a bell or `until`, then
    /// runs the callbacks that are due. Hands back a job that came, if asked
    /// to look for one.
    fn turn(
        &self,
        until: Option<Instant>,
        jobs: Option<&Receiver<Job>>,
    ) -> Result<Option<Job>, Broken> {
        if self.broken.get() {
            return Err(Broken);
        }
        let failed = |step: c_int| {
            self.broken.set(step < 0);
            if step < 0 { Err(Broken) } else { Ok(()) }
        };
        // Rounded up, so the last wait does not end just short of it.
        let left = until.map(|at| at.saturating_duration_since(Instant::now()).as_micros() + 1);
        let wait = left.map_or(-1, |micros| micros.min(60_000_000) as c_int);
        // SAFETY: the loop is this thread's, and steps in the order asked.
        unsafe {
            failed((self.lib.mainloop_prepare)(self.turning, wait))?;
            // Preparing takes the bells rung before it, so a job is looked
            // for after: one that comes later rings into the wait itself.
            let job = jobs.and_then(|jobs| jobs.try_recv().ok());
            if job.is_some() {
                (self.lib.mainloop_wakeup)(self.turning);
            }
            failed((self.lib.mainloop_poll)(self.turning))?;
            failed((self.lib.mainloop_dispatch)(self.turning))?;
            Ok(job)
        }
    }
    /// Turns the loop until `done`; false when that takes too long.
    fn until(&self, most: Duration, mut done: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + most;
        while !done() {
            if Instant::now() >= end || self.turn(Some(end), None).is_err() {
                return false;
            }
        }
        true
    }

    /// Whether a server answers, connecting to it if need be.
    fn reach(&mut self) -> bool {
        if self.server.as_ref().is_some_and(|s| !s.stands()) {
            self.lose();
        }
        if self.server.is_none() {
            self.server = Server::enter(self);
            KNOWN.fetch_or(self.server.is_some(), Ordering::Relaxed);
            if self.away
                && self.server.is_some()
                && let Some(lost) = self.lost
            {
                self.away = false;
                let away = lost.elapsed().as_secs_f32();
                told::server(&format!("one answers again after {away:.1} s"));
            }
        }
        self.server.is_some()
    }
    /// What the server has now.
    fn survey(&self) -> Option<Survey> {
        let server = self.server.as_ref()?;
        let nodes: [Gathered<Vec<Device>>; 2] = Default::default();
        let defaults = Gathered::<[Option<String>; 2]>::default();
        let into = |place: *const c_void| place.cast_mut();
        // SAFETY: each answer goes into its own place above, which outlives
        // the question: `Question` calls off one that is still open.
        let asked = unsafe {
            [
                (self.lib.context_get_source_info_list)(
                    server.raw,
                    Some(on_source),
                    into((&raw const nodes[0]).cast()),
                ),
                (self.lib.context_get_sink_info_list)(
                    server.raw,
                    Some(on_sink),
                    into((&raw const nodes[1]).cast()),
                ),
                (self.lib.context_get_server_info)(
                    server.raw,
                    Some(on_told),
                    into((&raw const defaults).cast()),
                ),
            ]
        }
        .map(|raw| Question(self.lib, raw));
        let answered = self.until(ANSWER, || asked.iter().all(|q| !q.open()));
        if !answered || !asked.iter().all(Question::answered) {
            return None;
        }
        drop(asked);
        let [sources, sinks] = nodes;
        Some(Survey {
            nodes: [sources.whole()?, sinks.whole()?],
            defaults: defaults.whole()?,
        })
    }

    /// The devices, as a person may choose them. One a stream still counts on
    /// is among them: it is only away for a moment.
    fn list(&mut self) -> Option<Listing> {
        if !self.reach() {
            return None;
        }
        let mut survey = self.survey()?;
        let counted = self.voices.iter().filter(|v| !v.ear.lost());
        for (voice, on) in counted.filter_map(|v| Some((v, v.on.as_ref()?))) {
            let input = voice.ear.records();
            if survey.find(input, &on.name).is_none() {
                survey.nodes[usize::from(!input)].push(on.clone());
            }
        }
        Some(survey.listing())
    }

    /// Begins a stream, which `settle` answers for once it runs. Just after
    /// the server was lost its device is waited for.
    fn open(&mut self, order: Order) {
        let input = matches!(order.sound, Sound::Records(_));
        let on = match self.found(order.device.as_deref(), input) {
            Ok(on) => on,
            Err(why) if self.lost.is_none_or(|at| at.elapsed() >= RETURN) => {
                let _ = order.answer.send(Err(why.into()));
                return;
            }
            Err(_) => {
                self.orders.push(order);
                self.retry.get_or_insert_with(|| Instant::now() + LOOK);
                return;
            }
        };
        let Order {
            device,
            sound,
            failed,
            answer,
        } = order;
        let chosen = device.is_some();
        let ear = Rc::new(Ear {
            lib: self.lib,
            asked: Asked { input, chosen },
            sound: RefCell::new(sound),
            failed,
            opened: Cell::new(false),
            begun: Cell::new(false),
            ahead: Cell::new(AHEAD),
        });
        match self.connect(device.as_deref(), &ear) {
            Ok(raw) => self.voices.push(Voice {
                id: OPENED.fetch_add(1, Ordering::Relaxed),
                raw,
                ear,
                on,
                gone: None,
                coming: Some(Coming::new(Some(answer))),
            }),
            Err(why) => {
                let _ = answer.send(Err(why));
            }
        }
    }
    /// The device of this name, or none in particular for the system's own.
    fn found(&mut self, device: Option<&str>, input: bool) -> Result<Option<Device>, &'static str> {
        if !self.reach() {
            return Err(UNANSWERED);
        }
        let survey = self.survey().ok_or(UNANSWERED)?;
        match device {
            Some(name) => survey.find(input, name).cloned().map(Some),
            None if input && !survey.has_microphone() => None,
            None => Some(None),
        }
        .ok_or("there is none")
    }
    /// Answers for the streams that run by now, or never will.
    fn settle(&mut self, now: Instant) {
        if self.voices.iter().all(|voice| voice.coming.is_none()) {
            return;
        }
        let refused = self.refused();
        self.voices.retain_mut(|voice| {
            let state = voice.raw.state();
            let Some(coming) = voice
                .coming
                .take_if(|c| state >= STREAM_READY || c.until <= now)
            else {
                return true;
            };
            let end = match state {
                STREAM_READY => Ok(voice.id),
                state if state > STREAM_READY => Err(refused.clone()),
                _ => Err("the server took too long".to_owned()),
            };
            match (end, coming.answer) {
                (Ok(id), answer) => {
                    voice.ear.opened.set(true);
                    // Whoever has stopped waiting for it lets it close.
                    answer.is_none_or(|answer| answer.send(Ok(id)).is_ok())
                }
                (Err(why), Some(answer)) => {
                    let _ = answer.send(Err(why));
                    false
                }
                (Err(why), None) => {
                    voice.ear.broke(&format!("it came back, but {why}"));
                    true
                }
            }
        });
    }
    /// Why the server took no stream last.
    fn refused(&self) -> String {
        let error = self.server.as_ref().map_or(0, |server| {
            // SAFETY: the context is good until the server goes.
            unsafe { (self.lib.context_errno)(server.raw) }
        });
        format!("the server refused, with error {error}")
    }
    /// Makes a stream for `ear`, which runs in a moment.
    fn connect(&self, device: Option<&str>, ear: &Rc<Ear>) -> Result<Running, String> {
        let server = self.server.as_ref().ok_or(UNANSWERED)?;
        let device = device.map(CString::new).transpose();
        let device = device.map_err(|_| "its name has a zero in it")?;
        let device = device.as_deref().map_or(null(), CStr::as_ptr);
        let input = ear.records();
        ear.begun.set(false);
        let form = Spec {
            format: FLOAT,
            rate: RATE,
            channels: CHANNELS as u8,
        };
        let buffer = buffer(input, ear.ahead.get());
        let flags = TIMED | WHOLE_LATENCY;
        let name = title(input);
        // SAFETY: the context stands. The caller holds `ear` for as long as
        // the stream has callbacks, which `Running` takes from it first.
        unsafe {
            let raw = (self.lib.stream_new)(server.raw, name.as_ptr(), &form, null());
            if raw.is_null() {
                return Err(self.refused());
            }
            let stream = Running {
                lib: self.lib,
                raw,
                ended: Cell::new(false),
            };
            let to = Rc::as_ptr(ear).cast_mut().cast::<c_void>();
            (self.lib.stream_set_state_callback)(raw, Some(on_state), to);
            let asked = if input {
                (self.lib.stream_set_read_callback)(raw, Some(on_recorded), to);
                (self.lib.stream_connect_record)(raw, device, &buffer, flags)
            } else {
                (self.lib.stream_set_write_callback)(raw, Some(on_wanted), to);
                (self.lib.stream_set_underflow_callback)(raw, Some(on_empty), to);
                let same = null();
                (self.lib.stream_connect_playback)(raw, device, &buffer, flags, same, null_mut())
            };
            if asked < 0 {
                return Err(self.refused());
            }
            Ok(stream)
        }
    }
    /// Follows the devices of the streams through a change. The server moves
    /// a stream whose device goes to another one, and does not always bring
    /// it back; the app takes a device for gone only once it stays so. A
    /// stream somebody moved in the system's mixer stays where they put it.
    fn look_after(&mut self, now: Instant) {
        let Some(survey) = self.survey() else {
            self.look = Some(now + LOOK);
            return;
        };
        for mut voice in std::mem::take(&mut self.voices) {
            let input = voice.ear.records();
            let there = match &voice.on {
                Some(on) => survey.find(input, &on.name),
                // The system's own the server follows by itself. With no
                // microphone left it would go on to what the speakers play.
                None if input && !survey.has_microphone() => None,
                None => {
                    voice.gone = None;
                    self.voices.push(voice);
                    continue;
                }
            };
            match there {
                Some(node) if voice.on.as_ref().is_some_and(|on| on.index == node.index) => {
                    voice.gone = None
                }
                // The same device, back again: the stream begins anew on it.
                Some(node) => {
                    voice.raw.stop();
                    match self.connect(Some(&node.name), &voice.ear) {
                        Ok(raw) => {
                            (voice.raw, voice.on, voice.gone) = (raw, Some(node.clone()), None);
                            let answer = voice.coming.take().and_then(|c| c.answer);
                            voice.coming = Some(Coming::new(answer));
                        }
                        Err(why) => voice.ear.broke(&format!("it came back, but {why}")),
                    }
                }
                None if now.duration_since(*voice.gone.get_or_insert(now)) >= GONE => {
                    voice.ear.broke("it is gone")
                }
                None => self.look = Some(now + LOOK),
            }
            self.voices.push(voice);
        }
    }
}

/// What the system's mixer calls a stream, beside the app's name.
fn title(input: bool) -> &'static CStr {
    if input {
        tr!(c"Mikrofon", c"Microphone", c"Mikrofon")
    } else {
        tr!(c"Odtwarzanie", c"Playback", c"Wiedergabe")
    }
}

/// What a stream asks to have between it and the device, both ways: the
/// server lowers the device's own to fit.
fn buffer(input: bool, ahead: Duration) -> Buffer {
    let bytes = |time: Duration| (RATE as usize / 1000 * time.as_millis() as usize * FRAME) as u32;
    let play = |time| if input { NONE } else { bytes(time) };
    Buffer {
        maxlength: NONE,
        tlength: play(ahead),
        prebuf: NONE,
        minreq: play(PIECE),
        fragsize: if input { bytes(PIECE) } else { NONE },
    }
}

/// A connection the server has let in.
struct Server {
    lib: &'static Library,
    raw: *mut Context,
    /// Raised when a device comes, goes or changes.
    stirred: Rc<Cell<bool>>,
}
impl Server {
    fn enter(desk: &Desk) -> Option<Self> {
        let lib = desk.lib;
        // SAFETY: the loop is this thread's; `server` lets go of the context
        // on every way out.
        let server = unsafe {
            let about = (lib.proplist_new)();
            let icon = c"online.stellarr.Stellarr".as_ptr();
            for key in [c"application.id", c"application.icon_name"] {
                (lib.proplist_sets)(about, key.as_ptr(), icon);
            }
            let api = (lib.mainloop_get_api)(desk.turning);
            let raw = (lib.context_new_with_proplist)(api, c"Stellarr".as_ptr(), about);
            (lib.proplist_free)(about);
            if raw.is_null() {
                return None;
            }
            let stirred = Rc::new(Cell::new(false));
            Server { lib, raw, stirred }
        };
        // SAFETY: the context is good until `server` goes.
        let state = || unsafe { (lib.context_get_state)(server.raw) };
        // SAFETY: as above.
        if unsafe { (lib.context_connect)(server.raw, null(), NO_SPAWN, null()) } < 0
            || !desk.until(ENTRY, || state() >= CONTEXT_READY)
            || state() != CONTEXT_READY
        {
            return None;
        }
        // SAFETY: the callback goes before `stirred` does.
        unsafe {
            let to = Rc::as_ptr(&server.stirred).cast_mut().cast();
            (lib.context_set_subscribe_callback)(server.raw, Some(on_change), to);
            let told = (lib.context_subscribe)(server.raw, DEVICES, null(), null_mut());
            if !told.is_null() {
                (lib.operation_unref)(told);
            }
        }
        Some(server)
    }
    fn stands(&self) -> bool {
        // SAFETY: the context is good until this goes.
        unsafe { (self.lib.context_get_state)(self.raw) == CONTEXT_READY }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        // SAFETY: the last use of the context on this side.
        unsafe {
            (self.lib.context_set_subscribe_callback)(self.raw, None, null_mut());
            (self.lib.context_disconnect)(self.raw);
            (self.lib.context_unref)(self.raw);
        }
    }
}
unsafe extern "C" fn on_change(_: *mut Context, _: c_int, _: u32, stirred: *mut c_void) {
    // SAFETY: the cell `Server::enter` gave, on the thread that owns it.
    unsafe { &*stirred.cast::<Cell<bool>>() }.set(true);
}

/// A question to the server, called off when dropped before its answer.
struct Question(&'static Library, *mut Operation);
impl Question {
    fn state(&self) -> Option<c_int> {
        // SAFETY: the operation is held until this goes.
        (!self.1.is_null()).then(|| unsafe { (self.0.operation_get_state)(self.1) })
    }
    fn open(&self) -> bool {
        self.state() == Some(RUNNING)
    }
    fn answered(&self) -> bool {
        self.state() == Some(DONE)
    }
}
impl Drop for Question {
    fn drop(&mut self) {
        if self.1.is_null() {
            return;
        }
        // SAFETY: once called off, no callback of it runs any more.
        unsafe {
            if self.open() {
                (self.0.operation_cancel)(self.1);
            }
            (self.0.operation_unref)(self.1);
        }
    }
}
/// Where a question's answer is gathered, and whether it broke off.
#[derive(Default)]
struct Gathered<T> {
    what: RefCell<T>,
    broken: Cell<bool>,
}
impl<T> Gathered<T> {
    fn whole(self) -> Option<T> {
        (!self.broken.get()).then(|| self.what.into_inner())
    }
}
unsafe extern "C" fn on_source(_: *mut Context, node: *const Node, end: c_int, to: *mut c_void) {
    // SAFETY: the place `Desk::survey` gave for the sources.
    unsafe { gather(node, end, true, &*to.cast()) }
}
unsafe extern "C" fn on_sink(_: *mut Context, node: *const Node, end: c_int, to: *mut c_void) {
    // SAFETY: the place `Desk::survey` gave for the sinks.
    unsafe { gather(node, end, false, &*to.cast()) }
}
/// SAFETY: `node` is null or a device as the library describes it, good for
/// as long as this runs.
unsafe fn gather(node: *const Node, end: c_int, input: bool, into: &Gathered<Vec<Device>>) {
    if end < 0 {
        into.broken.set(true);
    }
    // SAFETY: by the caller's word.
    let Some(node) = (unsafe { node.as_ref() }).filter(|_| end == 0) else {
        return;
    };
    // SAFETY: as above; `ports` holds as many as `ports_count` says.
    let device = unsafe {
        let ports: &[*const Port] = if node.ports.is_null() {
            &[]
        } else {
            std::slice::from_raw_parts(node.ports, node.ports_count as usize)
        };
        let empty = |port: &*const Port| (*port).as_ref().is_some_and(|p| p.available == EMPTY);
        Device {
            name: text(node.name),
            description: text(node.description),
            index: node.index,
            monitor: Some(node.monitor).filter(|of| input && *of != NONE),
            unplugged: !ports.is_empty() && ports.iter().all(empty),
        }
    };
    into.what.borrow_mut().push(device);
}
unsafe extern "C" fn on_told(_: *mut Context, told: *const Told, to: *mut c_void) {
    // SAFETY: the place `Desk::survey` gave for this, and null or an answer
    // that is good for as long as this runs.
    unsafe {
        let into = &*to.cast::<Gathered<[Option<String>; 2]>>();
        match told.as_ref() {
            Some(told) => {
                let called = names::called(&text(told.name), &text(told.version));
                *CALLED.lock().unwrap_or_else(PoisonError::into_inner) = Some(called);
                let named = |name| Some(text(name)).filter(|n| !n.is_empty());
                *into.what.borrow_mut() = [named(told.source), named(told.sink)];
            }
            None => into.broken.set(true),
        }
    }
}
/// SAFETY: `words` is null or ends in a zero.
unsafe fn text(words: *const c_char) -> String {
    if words.is_null() {
        return String::new();
    }
    // SAFETY: by the caller's word.
    let words = unsafe { CStr::from_ptr(words) };
    words.to_string_lossy().into_owned()
}

/// A stream somebody holds.
struct Voice {
    id: u64,
    // The stream lets go of the ear before the ear goes.
    raw: Running,
    ear: Rc<Ear>,
    /// The device it was opened on, unless that is the system's own.
    on: Option<Device>,
    /// Since when that device is not there.
    gone: Option<Instant>,
    /// It does not run yet.
    coming: Option<Coming>,
}
/// A stream on its way.
struct Coming {
    /// When it is given up on.
    until: Instant,
    /// Who asked for it, unless it takes the place of one that ran.
    answer: Option<Answer>,
}
impl Coming {
    fn new(answer: Option<Answer>) -> Self {
        Self {
            until: Instant::now() + ENTRY,
            answer,
        }
    }
}
impl Drop for Voice {
    fn drop(&mut self) {
        // Whoever still holds it hears no more of it; nobody is left to mind
        // when they let go of it themselves.
        self.ear.lose();
    }
}
/// The library's own stream.
struct Running {
    lib: &'static Library,
    raw: *mut library::Stream,
    /// Its end was asked for. Once is enough: the server may have given its
    /// number to the next stream by a second time, which would end that one.
    ended: Cell<bool>,
}
impl Running {
    fn state(&self) -> c_int {
        // SAFETY: the stream is held until this goes.
        unsafe { (self.lib.stream_get_state)(self.raw) }
    }
    /// Gives it another name in the system's mixer.
    fn call(&self, name: &CStr) {
        // SAFETY: as above. The name is copied.
        unsafe {
            let told = (self.lib.stream_set_name)(self.raw, name.as_ptr(), None, null_mut());
            if !told.is_null() {
                (self.lib.operation_unref)(told);
            }
        }
    }
    fn stop(&self) {
        // SAFETY: as above. Without its callbacks it reaches no ear.
        unsafe {
            (self.lib.stream_set_state_callback)(self.raw, None, null_mut());
            (self.lib.stream_set_write_callback)(self.raw, None, null_mut());
            (self.lib.stream_set_underflow_callback)(self.raw, None, null_mut());
            (self.lib.stream_set_read_callback)(self.raw, None, null_mut());
            if self.state() == STREAM_READY && !self.ended.replace(true) {
                (self.lib.stream_disconnect)(self.raw);
            }
        }
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        self.stop();
        if self.state() == STREAM_CREATING {
            // The server may still make it, and it can be ended only then.
            let lib = std::ptr::from_ref(self.lib).cast_mut().cast();
            // SAFETY: the stream goes on to `on_late`, which lets go of it.
            unsafe { (self.lib.stream_set_state_callback)(self.raw, Some(on_late), lib) }
        } else {
            // SAFETY: the last use of the stream on this side.
            unsafe { (self.lib.stream_unref)(self.raw) }
        }
    }
}
/// A stream nobody waits for any more came after all, or its connection went.
unsafe extern "C" fn on_late(stream: *mut library::Stream, lib: *mut c_void) {
    // SAFETY: the library `Running` gave, which is never unloaded.
    let lib = unsafe { &*lib.cast::<Library>() };
    // SAFETY: the stream that calls, held until it has ended.
    unsafe {
        match (lib.stream_get_state)(stream) {
            STREAM_READY => {
                (lib.stream_disconnect)(stream);
            }
            STREAM_FAILED.. => (lib.stream_unref)(stream),
            _ => {}
        }
    }
}
/// What a stream's callbacks reach.
struct Ear {
    lib: &'static Library,
    /// What the log knows it by.
    asked: Asked,
    sound: RefCell<Sound>,
    failed: Flag,
    /// It was open once, so its end is one the log tells of.
    opened: Cell<bool>,
    /// A speaker's stream begins on silence as long as its buffer, so that
    /// the call is asked for one piece at a time from the first.
    begun: Cell<bool>,
    /// How far a speaker is ahead of its device.
    ahead: Cell<Duration>,
}
impl Ear {
    fn records(&self) -> bool {
        self.asked.input
    }
    fn lose(&self) {
        self.failed.store(true, Ordering::Release)
    }
    /// It is lost for a reason of the server's or the device's.
    fn broke(&self, why: &str) {
        if !self.failed.swap(true, Ordering::AcqRel) && self.opened.get() {
            self.asked.broke(why)
        }
    }
    fn lost(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }
}
unsafe extern "C" fn on_state(stream: *mut library::Stream, ear: *mut c_void) {
    // SAFETY: the ear `Desk::connect` gave, which outlives the callbacks.
    let ear = unsafe { &*ear.cast::<Ear>() };
    // SAFETY: the stream that calls.
    if unsafe { (ear.lib.stream_get_state)(stream) } >= STREAM_FAILED {
        ear.broke("the server ended it");
    }
}
unsafe extern "C" fn on_wanted(stream: *mut library::Stream, bytes: usize, ear: *mut c_void) {
    // SAFETY: as in `on_state`.
    let ear = unsafe { &*ear.cast::<Ear>() };
    let Ok(mut sound) = ear.sound.try_borrow_mut() else {
        return;
    };
    let Sound::Plays(fill) = &mut *sound else {
        return;
    };
    let (mut micros, mut negative) = (0, 0);
    // SAFETY: the stream that calls.
    let known = unsafe { (ear.lib.stream_get_latency)(stream, &mut micros, &mut negative) } == 0;
    let latency = (known && negative == 0).then(|| Duration::from_micros(micros));
    let mut left = bytes / FRAME * FRAME;
    while left > 0 {
        let (mut data, mut room) = (null_mut(), left);
        // SAFETY: the library lends `room` bytes at `data` until they are
        // written or called off.
        let samples = unsafe {
            if (ear.lib.stream_begin_write)(stream, &mut data, &mut room) < 0 || data.is_null() {
                return ear.lose();
            }
            room = room.min(left) / FRAME * FRAME;
            if room == 0 || !data.cast::<f32>().is_aligned() {
                (ear.lib.stream_cancel_write)(stream);
                return;
            }
            std::slice::from_raw_parts_mut(data.cast::<f32>(), room / size_of::<f32>())
        };
        if !ear.begun.get() {
            samples.fill(0.);
        } else if catch_unwind(AssertUnwindSafe(|| fill(samples, latency))).is_err() {
            ear.lose();
        }
        // SAFETY: what was lent, filled.
        unsafe { (ear.lib.stream_write)(stream, data, room, null(), 0, 0) };
        left -= room;
    }
    ear.begun.set(true);
}
/// The speaker ran out of what it was given.
unsafe extern "C" fn on_empty(stream: *mut library::Stream, ear: *mut c_void) {
    // SAFETY: as in `on_state`.
    let ear = unsafe { &*ear.cast::<Ear>() };
    let ahead = (ear.ahead.get() + FURTHER).min(AHEAD_MOST);
    told::ran_out("the server", ahead.as_millis());
    if ear.ahead.replace(ahead) == ahead {
        return;
    }
    // SAFETY: the stream that calls; nobody waits for the answer.
    unsafe {
        let attr = buffer(false, ahead);
        let told = (ear.lib.stream_set_buffer_attr)(stream, &attr, None, null_mut());
        if !told.is_null() {
            (ear.lib.operation_unref)(told);
        }
    }
}
unsafe extern "C" fn on_recorded(stream: *mut library::Stream, _: usize, ear: *mut c_void) {
    // SAFETY: as in `on_state`.
    let ear = unsafe { &*ear.cast::<Ear>() };
    let Ok(mut sound) = ear.sound.try_borrow_mut() else {
        return;
    };
    let Sound::Records(take) = &mut *sound else {
        return;
    };
    let mut take = |samples: &[f32]| {
        let _ = catch_unwind(AssertUnwindSafe(|| take(samples)));
    };
    loop {
        let (mut data, mut bytes) = (null(), 0);
        // SAFETY: the library lends `bytes` at `data` until they are dropped.
        unsafe {
            if (ear.lib.stream_peek)(stream, &mut data, &mut bytes) < 0 || bytes == 0 {
                return;
            }
            let count = bytes / FRAME * CHANNELS;
            if data.is_null() {
                // A hole in the recording is as long as what is missing.
                let nothing = [0f32; 512];
                for at in (0..count).step_by(nothing.len()) {
                    take(&nothing[..nothing.len().min(count - at)]);
                }
            } else if data.cast::<f32>().is_aligned() {
                take(std::slice::from_raw_parts(data.cast(), count));
            }
            (ear.lib.stream_drop)(stream);
        }
    }
}
