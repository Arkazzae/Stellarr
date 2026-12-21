//! Sound from messages: voice notes, audio files and the sound of videos.
//! Each clip under way has its own queue. Outside a call, its queue feeds a
//! stream of its own on the chosen speaker. During a call, the call's mixer
//! sums the queues after its output level, as it does the call's own sounds,
//! so the chosen speaker plays them and echo cancellation hears them.
use super::*;
use std::{
    sync::{
        Weak,
        atomic::{AtomicU32, AtomicU64},
    },
    thread::{self, JoinHandle},
};

/// Samples a second on every route.
pub const HZ: f64 = 48_000.;
/// What an unreadable or unsupported file reports.
pub const UNREADABLE: &str = "Nie można odtworzyć tego pliku.";
/// A stop that was asked for, not a failure.
const STOPPED: &str = "";

/// Where a clip's samples go.
#[derive(Clone, Debug)]
pub enum Route {
    /// A stream of its own on this output, or on the default one.
    Speaker(Option<String>),
    /// The call's mixer.
    Call,
    /// Nowhere: the queue is drained by whoever holds it, as a test does.
    Held(Samples),
}

/// The queues of clips routed through the call.
static CALL: Mutex<Vec<Weak<Mutex<VecDeque<f32>>>>> = Mutex::new(Vec::new());

/// Adds the next 20 ms of every clip routed through the call; false when
/// none had any.
pub(in crate::voice) fn mix_call(frame: &mut [f32; N]) -> bool {
    let mut taps = CALL.lock().unwrap();
    taps.retain(|tap| tap.strong_count() > 0);
    sum(taps.iter().filter_map(Weak::upgrade), frame)
}
fn sum(taps: impl Iterator<Item = Samples>, frame: &mut [f32; N]) -> bool {
    let mut sounding = false;
    for tap in taps {
        // A clip busy filling its queue is taken at the next frame.
        let Ok(mut q) = tap.try_lock() else { continue };
        sounding |= !q.is_empty();
        let n = N.min(q.len());
        for (out, s) in frame.iter_mut().zip(q.drain(..n)) {
            *out += s;
        }
    }
    sounding
}

/// Whether a clip routed through the call has sound waiting, so a deafened
/// seat keeps its speaker open for it.
pub(in crate::voice) fn call_sounding() -> bool {
    CALL.lock()
        .unwrap()
        .iter()
        .filter_map(Weak::upgrade)
        .any(|tap| tap.try_lock().is_ok_and(|q| !q.is_empty()))
}

impl crate::voice::Controller {
    /// Where a message's sound goes now: into the call while one is up, so
    /// echo cancellation hears it, otherwise to the chosen speaker.
    pub fn media_route(&self) -> Route {
        if self.current.is_some() && self.connected && !self.tx.is_closed() {
            Route::Call
        } else {
            Route::Speaker(self.routes.selected[1].clone())
        }
    }
}

/// Any sound this client reads, from `from` seconds on, as mono at 48 kHz.
pub fn decode(
    bytes: &[u8],
    from: f64,
    mut feed: impl FnMut(&[f32]) -> ResultWire<()>,
) -> ResultWire<()> {
    let mut skip = (from.max(0.) * HZ) as usize;
    crate::voice::board::sound_stream(bytes, |block| {
        let start = skip.min(block.len());
        skip -= start;
        // An empty block while skipping still lets a stop end the decoding.
        feed(&block[start..])
    })
}

/// One clip under way on its route.
pub struct Feed {
    shared: Arc<Shared>,
    from: f64,
    job: Option<JoinHandle<ResultWire<()>>>,
}
struct Shared {
    stop: AtomicBool,
    paused: AtomicBool,
    /// The level as `f32` bits.
    level: AtomicU32,
    /// Samples put on the queue so far.
    pushed: AtomicU64,
    queue: Samples,
    /// What was queued when the clip paused, put back when it resumes, so
    /// a pause is heard at once and loses nothing.
    held: Mutex<Vec<f32>>,
}
impl Drop for Feed {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
    }
}
impl Feed {
    /// Starts `produce` on its own thread. Its samples begin `from` seconds
    /// into the clip and are scaled by `level`.
    pub fn start(
        route: Route,
        from: f64,
        level: f32,
        produce: impl FnOnce(&mut dyn FnMut(&[f32]) -> ResultWire<()>) -> ResultWire<()>
        + Send
        + 'static,
    ) -> ResultWire<Self> {
        let queue = match &route {
            Route::Held(queue) => queue.clone(),
            _ => queue(),
        };
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            level: AtomicU32::new(level.to_bits()),
            pushed: AtomicU64::new(0),
            queue,
            held: Mutex::new(Vec::new()),
        });
        if matches!(route, Route::Call) {
            CALL.lock().unwrap().push(Arc::downgrade(&shared.queue));
        }
        let state = shared.clone();
        let job = thread::Builder::new()
            .name("media-sound".into())
            .spawn(move || run(&state, route, produce))
            .map_err(|_| DEVICE)?;
        Ok(Self {
            shared,
            from,
            job: Some(job),
        })
    }
    /// Seconds into the clip that the route has taken.
    pub fn position(&self) -> f64 {
        let queue = self.shared.queue.lock().unwrap();
        let waiting = (queue.len() + self.shared.held.lock().unwrap().len()) as u64;
        let taken = self
            .shared
            .pushed
            .load(Ordering::Acquire)
            .saturating_sub(waiting);
        self.from + taken as f64 / HZ
    }
    /// Pausing takes back what the route has not played yet; resuming puts
    /// it in front of what comes next.
    pub fn pause(&self, paused: bool) {
        let s = &self.shared;
        if paused {
            // The flag goes first: the producer checks it under the queue's
            // lock, so nothing lands on the queue after this.
            s.paused.store(true, Ordering::Release);
            let mut queue = s.queue.lock().unwrap();
            s.held.lock().unwrap().extend(queue.drain(..));
        } else {
            let mut queue = s.queue.lock().unwrap();
            let held = std::mem::take(&mut *s.held.lock().unwrap());
            for x in held.into_iter().rev() {
                queue.push_front(x);
            }
            s.paused.store(false, Ordering::Release);
        }
    }
    pub fn level(&self, level: f32) {
        self.shared.level.store(level.to_bits(), Ordering::Release)
    }
    /// Done: played to its end, or failed.
    pub fn poll(&mut self) -> Option<ResultWire<()>> {
        if !self.job.as_ref()?.is_finished() {
            return None;
        }
        Some(self.job.take()?.join().unwrap_or(Err(DEVICE)))
    }
}

/// Waits for room on the queue. A paused clip waits without a deadline; a
/// route that takes nothing for three seconds has failed.
fn room(s: &Shared, failed: &Flag, limit: usize) -> ResultWire<()> {
    let mut since = Instant::now();
    loop {
        if s.stop.load(Ordering::Acquire) {
            return Err(STOPPED);
        }
        if failed.load(Ordering::Acquire) {
            return Err(DEVICE);
        }
        if s.paused.load(Ordering::Acquire) {
            since = Instant::now();
        } else if s.queue.lock().unwrap().len() <= limit {
            return Ok(());
        } else if since.elapsed() > Duration::from_secs(3) {
            return Err(DEVICE);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn run(
    s: &Shared,
    route: Route,
    produce: impl FnOnce(&mut dyn FnMut(&[f32]) -> ResultWire<()>) -> ResultWire<()>,
) -> ResultWire<()> {
    let failed = Flag::default();
    // A CPAL stream stays on the thread that opened it.
    let mut stream = None;
    let result = produce(&mut |pcm| {
        if s.stop.load(Ordering::Acquire) {
            return Err(STOPPED);
        }
        for block in pcm.chunks(N) {
            room(s, &failed, N * 4)?;
            if let Route::Speaker(name) = &route
                && stream.is_none()
            {
                stream = Some(start(
                    name.as_deref(),
                    false,
                    s.queue.clone(),
                    failed.clone(),
                )?);
            }
            loop {
                let mut queue = s.queue.lock().unwrap();
                if s.stop.load(Ordering::Acquire) {
                    return Err(STOPPED);
                }
                if s.paused.load(Ordering::Acquire) {
                    drop(queue);
                    room(s, &failed, N * 4)?;
                    continue;
                }
                let gain = f32::from_bits(s.level.load(Ordering::Acquire));
                queue.extend(block.iter().map(|x| (x * gain).clamp(-1., 1.)));
                s.pushed.fetch_add(block.len() as u64, Ordering::AcqRel);
                break;
            }
        }
        Ok(())
    });
    match result {
        Err(e) if e == STOPPED => return Ok(()),
        Err(e) => return Err(e),
        Ok(()) => {}
    }
    // What is queued plays out before the clip counts as ended.
    match room(s, &failed, 0) {
        Err(e) if e == STOPPED => return Ok(()),
        other => other?,
    }
    if stream.is_some() {
        std::thread::sleep(Duration::from_millis(60));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Drains a held queue as a speaker would, 20 ms at a time.
    fn drain(queue: &Samples, mut until: impl FnMut() -> bool) -> usize {
        let mut taken = 0;
        let started = Instant::now();
        while !until() && started.elapsed() < Duration::from_secs(5) {
            let mut q = queue.lock().unwrap();
            let n = N.min(q.len());
            q.drain(..n);
            taken += n;
            drop(q);
            std::thread::sleep(Duration::from_millis(2));
        }
        taken
    }

    #[test]
    fn a_held_clip_plays_from_its_start_scaled_and_ends() {
        let queue = queue();
        let mut feed = Feed::start(Route::Held(queue.clone()), 1.5, 0.5, |feed| {
            feed(&[0.8; N * 10])
        })
        .unwrap();
        assert_eq!(feed.position(), 1.5);
        let peek = queue.clone();
        let first = loop {
            if let Some(x) = peek.lock().unwrap().front().copied() {
                break x;
            }
        };
        assert_eq!(first, 0.4, "scaled by the level");
        let mut done = None;
        let taken = drain(&queue, || {
            if done.is_none() {
                done = feed.poll();
            }
            done.is_some()
        });
        assert_eq!(done, Some(Ok(())));
        assert_eq!(taken, N * 10);
        assert!((feed.position() - (1.5 + 0.2)).abs() < 1e-9);
    }

    #[test]
    fn a_paused_clip_waits_and_a_dropped_one_stops_quietly() {
        let queue = queue();
        let feed = Feed::start(Route::Held(queue.clone()), 0., 1., |feed| {
            feed(&[0.1; N * 50])
        })
        .unwrap();
        while queue.lock().unwrap().len() < N * 4 {
            std::thread::sleep(Duration::from_millis(1));
        }
        let before = feed.position();
        feed.pause(true);
        assert!(queue.lock().unwrap().is_empty(), "a pause is heard at once");
        std::thread::sleep(Duration::from_millis(50));
        assert!(
            queue.lock().unwrap().is_empty(),
            "nothing more while paused"
        );
        assert_eq!(feed.position(), before, "the clock holds while paused");
        feed.pause(false);
        assert!(
            queue.lock().unwrap().len() >= N * 4,
            "resuming gives back what was waiting"
        );
        assert_eq!(feed.position(), before, "and loses nothing");
        let mut feed = feed;
        assert!(feed.poll().is_none());
        drop(feed);
    }

    #[test]
    fn decoding_from_a_point_skips_what_came_before() {
        let mut wave = b"RIFF\x24\x7d\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data\0\x7d\0\0".to_vec();
        wave.resize(44 + 32000, 0);
        let mut whole = 0;
        decode(&wave, 0., |b| {
            whole += b.len();
            Ok(())
        })
        .unwrap();
        assert_eq!(whole, 48_000);
        let mut rest = 0;
        decode(&wave, 0.25, |b| {
            rest += b.len();
            Ok(())
        })
        .unwrap();
        assert_eq!(rest, 36_000);
        assert!(decode(b"not a sound", 0., |_| Ok(())).is_err());
    }

    #[test]
    fn clips_in_a_call_are_summed_and_leave_when_dropped() {
        let (a, b) = (queue(), queue());
        a.lock().unwrap().extend([0.25; N * 2]);
        b.lock().unwrap().extend([0.5; N]);
        let mut frame = [0.; N];
        assert!(sum([a.clone(), b.clone()].into_iter(), &mut frame));
        assert!(frame.iter().all(|x| (x - 0.75).abs() < 1e-6));
        assert_eq!((a.lock().unwrap().len(), b.lock().unwrap().len()), (N, 0));
        let mut frame = [0.; N];
        assert!(
            !sum([b].into_iter(), &mut frame),
            "an empty queue is silent"
        );
        // Other tests may mix the call at the same time, so only this clip's
        // own registration is checked.
        let feed = Feed::start(Route::Call, 0., 1., |_| Ok(())).unwrap();
        let mine = |list: &Vec<Weak<Mutex<VecDeque<f32>>>>| {
            list.iter()
                .filter_map(Weak::upgrade)
                .any(|tap| Arc::ptr_eq(&tap, &feed.shared.queue))
        };
        assert!(mine(&CALL.lock().unwrap()));
        let weak = Arc::downgrade(&feed.shared.queue);
        drop(feed);
        let started = Instant::now();
        while weak.strong_count() > 0 {
            assert!(started.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut frame = [0.; N];
        mix_call(&mut frame);
        assert!(
            CALL.lock().unwrap().iter().all(|tap| !tap.ptr_eq(&weak)),
            "a dropped clip leaves the mixer"
        );
    }
}
