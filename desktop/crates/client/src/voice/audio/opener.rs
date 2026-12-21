//! The thread a call's microphone and speaker are opened and held on.
//! Opening a device can take the system a good while, and the call's loop,
//! which plays and sends every few milliseconds, must not wait for it. The
//! streams stay on this thread, which made them, as CPAL asks; the call
//! feeds and reads them through the rings it is handed, and a stream closes
//! here once the call lets go of what it was handed. One thread serves every
//! call in turn, so one call's devices close before the next call's open.
use super::{Flag, sink::Sink, source::Source};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, SendError, Sender, channel},
    },
};

/// An open a call asks for.
pub(in crate::voice) struct Request {
    /// A device by name, or the system's for none.
    pub device: Option<String>,
    pub ticket: u64,
    /// Raised by the stream's error callback once it is open.
    pub failed: Flag,
    /// Lowered when the call stops waiting for it: an open given up on
    /// before its turn is not made at all.
    pub wanted: Flag,
}

pub(in crate::voice) struct Ask {
    pub input: bool,
    pub request: Request,
}

/// What the thread tells a call.
pub(in crate::voice) enum Answer<O> {
    Opened {
        input: bool,
        ticket: u64,
        opened: Option<O>,
    },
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

/// Closes its stream, on the thread that holds it, when dropped.
pub(in crate::voice) struct Held {
    id: u64,
    close: Option<Box<dyn FnOnce(u64) + Send>>,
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
}

enum Job<O> {
    Open {
        ask: Ask,
        held: Held,
        answer: Sender<Answer<O>>,
    },
    Close(u64),
}

/// The thread, started on first use and again if it is ever gone.
pub(in crate::voice) struct Opener<O, M> {
    jobs: Mutex<Option<Sender<Job<O>>>>,
    /// Makes the backend, on the thread itself.
    make: M,
    ids: AtomicU64,
}

/// The thread every call's devices open on.
pub(in crate::voice) static DEVICES: Opener<Opened, fn() -> Cpal> =
    Opener::new(system as fn() -> Cpal);

impl<O, M> Opener<O, M> {
    pub const fn new(make: M) -> Self {
        Self {
            jobs: Mutex::new(None),
            make,
            ids: AtomicU64::new(0),
        }
    }
}

impl<O, M, B> Opener<O, M>
where
    O: Send + 'static,
    M: Fn() -> B + Clone + Send + 'static,
    B: Backend<Opened = O>,
{
    /// Asks for a device. The answer comes on `answer`: from the thread, or
    /// at once, as a device that does not open, when no thread can be had.
    pub fn open(&self, mut ask: Ask, answer: &Sender<Answer<O>>) {
        // A thread that is gone is started again, once.
        for _ in 0..2 {
            let Some(jobs) = self.jobs() else { break };
            let close = jobs.clone();
            let held = Held {
                id: self.ids.fetch_add(1, Ordering::Relaxed),
                close: Some(Box::new(move |id| {
                    let _ = close.send(Job::Close(id));
                })),
            };
            let job = Job::Open {
                ask,
                held,
                answer: answer.clone(),
            };
            match jobs.send(job) {
                Ok(()) => return,
                Err(SendError(Job::Open { ask: back, .. })) => {
                    ask = back;
                    *self.lock() = None;
                }
                Err(SendError(Job::Close(_))) => return,
            }
        }
        let _ = answer.send(Answer::Opened {
            input: ask.input,
            ticket: ask.request.ticket,
            opened: None,
        });
    }
    fn lock(&self) -> MutexGuard<'_, Option<Sender<Job<O>>>> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn jobs(&self) -> Option<Sender<Job<O>>> {
        let mut jobs = self.lock();
        if jobs.is_none() {
            let (send, receive) = channel();
            let make = self.make.clone();
            std::thread::Builder::new()
                .name("stellarr-audio".into())
                .spawn(move || serve(make(), receive))
                .ok()?;
            *jobs = Some(send);
        }
        jobs.clone()
    }
}

/// Opens and closes in the order asked, until nothing can ask any more.
fn serve<B: Backend>(mut backend: B, jobs: Receiver<Job<B::Opened>>) {
    let mut held = Vec::new();
    while let Ok(job) = jobs.recv() {
        match job {
            Job::Open {
                ask,
                held: hold,
                answer,
            } => {
                if !ask.request.wanted.load(Ordering::Relaxed) {
                    continue;
                }
                let id = hold.id;
                // A driver that panics is a device that does not open.
                let opened = catch_unwind(AssertUnwindSafe(|| backend.open(&ask, hold)))
                    .ok()
                    .flatten()
                    .map(|(stream, opened)| {
                        held.push((id, stream));
                        opened
                    });
                // A call gone meanwhile drops what it was sent, which closes
                // the stream on the next turn.
                let _ = answer.send(Answer::Opened {
                    input: ask.input,
                    ticket: ask.request.ticket,
                    opened,
                });
            }
            Job::Close(id) => {
                let _ = catch_unwind(AssertUnwindSafe(|| held.retain(|(h, _)| *h != id)));
            }
        }
    }
}

/// The system's devices, through CPAL.
pub(in crate::voice) struct Cpal;

fn system() -> Cpal {
    Cpal
}

impl Backend for Cpal {
    type Stream = cpal::Stream;
    type Opened = Opened;
    fn open(&mut self, ask: &Ask, held: Held) -> Option<(cpal::Stream, Opened)> {
        let request = &ask.request;
        let (dev, config) = super::device(request.device.as_deref(), ask.input).ok()?;
        let failed = request.failed.clone();
        if ask.input {
            let (stream, source) = Source::open(dev, config, failed, held).ok()?;
            Some((stream, Opened::Microphone(source)))
        } else {
            let (stream, sink) = Sink::open(dev, config, failed, held).ok()?;
            Some((stream, Opened::Speaker(sink)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{Arc, atomic::AtomicBool},
        thread::ThreadId,
        time::{Duration, Instant},
    };

    /// What the stand-in devices did, as the test sees it.
    #[derive(Clone, Default)]
    struct World {
        opened: Arc<Mutex<Vec<(String, ThreadId)>>>,
        closed: Arc<Mutex<Vec<(String, ThreadId)>>>,
        /// Holds a "slow" device's open until the test lets it go.
        gate: Arc<Mutex<Option<Receiver<()>>>>,
    }

    struct Fake(World);

    struct Stream {
        name: String,
        world: World,
    }

    impl Drop for Stream {
        fn drop(&mut self) {
            let at = std::thread::current().id();
            self.world
                .closed
                .lock()
                .unwrap()
                .push((self.name.clone(), at));
        }
    }

    impl Backend for Fake {
        type Stream = Stream;
        type Opened = (String, Held);
        fn open(&mut self, ask: &Ask, held: Held) -> Option<(Stream, (String, Held))> {
            let name = ask.request.device.clone()?;
            match name.as_str() {
                "faulty" => panic!("a driver fault"),
                "slow" => {
                    let gate = self.0.gate.lock().unwrap().take().unwrap();
                    gate.recv().unwrap();
                }
                _ => {}
            }
            let at = std::thread::current().id();
            self.0.opened.lock().unwrap().push((name.clone(), at));
            let stream = Stream {
                name: name.clone(),
                world: self.0.clone(),
            };
            Some((stream, (name, held)))
        }
    }

    fn opener(world: World) -> Opener<(String, Held), impl Fn() -> Fake + Clone + Send> {
        Opener::new(move || Fake(world.clone()))
    }

    fn ask(device: Option<&str>, ticket: u64) -> Ask {
        Ask {
            input: true,
            request: Request {
                device: device.map(str::to_string),
                ticket,
                failed: Flag::default(),
                wanted: Arc::new(AtomicBool::new(true)),
            },
        }
    }

    fn opened(answer: Answer<(String, Held)>) -> (u64, Option<(String, Held)>) {
        let Answer::Opened { ticket, opened, .. } = answer;
        (ticket, opened)
    }

    fn until(what: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !what() {
            assert!(Instant::now() < end, "the device thread never got to it");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn a_slow_open_holds_up_nobody_and_streams_close_where_they_opened() {
        let world = World::default();
        let (release, gate) = channel();
        *world.gate.lock().unwrap() = Some(gate);
        let devices = opener(world.clone());
        let (answer, answers) = channel();
        // Asking returns while the device takes its time.
        devices.open(ask(Some("slow"), 1), &answer);
        devices.open(ask(Some("USB"), 2), &answer);
        assert!(answers.recv_timeout(Duration::from_millis(50)).is_err());
        release.send(()).unwrap();
        let (ticket, slow) = opened(answers.recv().unwrap());
        assert_eq!(
            (ticket, slow.as_ref().map(|s| s.0.as_str())),
            (1, Some("slow"))
        );
        let (ticket, usb) = opened(answers.recv().unwrap());
        assert_eq!((ticket, usb.is_some()), (2, true));
        // Letting go of what was handed closes the stream on its own thread.
        drop(slow);
        until(|| world.closed.lock().unwrap().len() == 1);
        let opened_on = world.opened.lock().unwrap()[0].1;
        let closed = world.closed.lock().unwrap()[0].clone();
        assert_eq!(closed, ("slow".to_string(), opened_on));
        assert_ne!(opened_on, std::thread::current().id());
        drop(usb);
        until(|| world.closed.lock().unwrap().len() == 2);
    }

    #[test]
    fn an_open_given_up_on_is_skipped_and_a_faulty_one_fails_alone() {
        let world = World::default();
        let devices = opener(world.clone());
        let (answer, answers) = channel();
        let given_up = ask(Some("Headset"), 1);
        given_up.request.wanted.store(false, Ordering::Relaxed);
        devices.open(given_up, &answer);
        devices.open(ask(Some("faulty"), 2), &answer);
        devices.open(ask(None, 3), &answer);
        devices.open(ask(Some("USB"), 4), &answer);
        let answered: Vec<_> = (0..3)
            .map(|_| {
                let (ticket, opened) = opened(answers.recv().unwrap());
                (ticket, opened.map(|o| o.0))
            })
            .collect();
        assert_eq!(answered, [(2, None), (3, None), (4, Some("USB".into()))]);
        let names: Vec<_> = world
            .opened
            .lock()
            .unwrap()
            .iter()
            .map(|o| o.0.clone())
            .collect();
        assert_eq!(names, ["USB"]);
    }

    #[test]
    fn a_thread_that_is_gone_is_started_again() {
        let world = World::default();
        let devices = opener(world.clone());
        let (gone, _) = channel();
        *devices.lock() = Some(gone);
        let (answer, answers) = channel();
        devices.open(ask(Some("USB"), 1), &answer);
        let (ticket, usb) = opened(answers.recv().unwrap());
        assert_eq!((ticket, usb.map(|u| u.0)), (1, Some("USB".into())));
    }
}
