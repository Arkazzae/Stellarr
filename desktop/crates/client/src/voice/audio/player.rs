//! Sound from messages: voice notes, audio files and the sound of videos.
//! Each clip under way decodes ahead into a tap of the shared mixer, which
//! plays it into the call while one is up, so the chosen speaker plays it
//! and echo cancellation hears it, and on the chosen speaker otherwise. A
//! clip that plays across a join or a leave moves with the mixer.
use super::{
    sound::{self, Pair},
    tap::{Kind, Queue, Tap},
    *,
};
use crate::media::Reading;
use std::{
    sync::atomic::{AtomicU32, AtomicU64},
    thread::{self, JoinHandle},
};

pub(crate) use super::sound::Bytes;

/// Samples a second on every route.
pub const HZ: f64 = 48_000.;
/// What an unreadable or unsupported file reports.
pub const UNREADABLE: &str = "Nie można odtworzyć tego pliku.";
/// A stop that was asked for, not a failure.
const STOPPED: &str = "";

/// Where a clip's samples go.
#[derive(Clone, Debug)]
pub enum Route {
    /// A tap of the shared mixer: the call's while one is up, else the
    /// chosen speaker.
    Tap,
    /// Nowhere: the queue is drained by whoever holds it, as a test does.
    Held(Queue),
}

impl crate::voice::Controller {
    /// Where a message's sound goes: the shared mixer, which follows the
    /// call and the chosen speaker by itself.
    pub fn media_route(&self) -> Route {
        Route::Tap
    }
}

/// Any sound this client reads, from `from` seconds on, left and right at
/// 48 kHz.
pub fn decode(
    bytes: &[u8],
    from: f64,
    feed: impl FnMut(&[Pair]) -> ResultWire<()>,
) -> ResultWire<()> {
    sound::read(Bytes::Here(bytes), from, feed)
}
/// The same of a file that may still be on its way, as it comes. One that
/// cannot be played so may be once it is whole, as a browser waits for some.
pub(crate) fn follow(
    file: &Reading,
    from: f64,
    mut feed: impl FnMut(&[Pair]) -> ResultWire<()>,
) -> ResultWire<()> {
    let (whole, mut heard) = (file.whole(), false);
    let result = sound::read(Bytes::Coming(file), from, |pairs| {
        heard |= !pairs.is_empty();
        feed(pairs)
    });
    if result.is_ok() || whole || heard || file.stopped() || file.broke().is_some() {
        return result;
    }
    file.all()?;
    sound::read(Bytes::Coming(file), from, feed)
}

/// The left side of a sound file, a block at a time at the file's own
/// rate, which `each` is told, for its waveform.
pub(crate) fn survey(bytes: Bytes, mut each: impl FnMut(&[f32], u32)) -> ResultWire<()> {
    let mut left = Vec::new();
    sound::decode(bytes, 0., &mut |block, hz| {
        left.clear();
        left.extend(block.iter().map(|[l, _]| *l));
        each(&left, hz);
        Ok(())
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
    /// Frames put on the queue so far.
    pushed: AtomicU64,
    queue: Queue,
    /// What was queued when the clip paused, put back when it resumes, so
    /// a pause is heard at once and loses nothing.
    held: Mutex<Vec<Pair>>,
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
        produce: impl FnOnce(&mut dyn FnMut(&[Pair]) -> ResultWire<()>) -> ResultWire<()>
        + Send
        + 'static,
    ) -> ResultWire<Self> {
        match route {
            Route::Held(queue) => Self::on(queue, None, from, level, produce),
            Route::Tap => Self::through(Tap::open(Kind::Media), from, level, produce),
        }
    }
    /// The same through a tap, which whoever mixes it plays.
    pub(super) fn through(
        tap: Tap,
        from: f64,
        level: f32,
        produce: impl FnOnce(&mut dyn FnMut(&[Pair]) -> ResultWire<()>) -> ResultWire<()>
        + Send
        + 'static,
    ) -> ResultWire<Self> {
        Self::on(tap.queue().clone(), Some(tap), from, level, produce)
    }
    /// Starts `produce` filling `queue`, which `tap`, if any, plays.
    fn on(
        queue: Queue,
        tap: Option<Tap>,
        from: f64,
        level: f32,
        produce: impl FnOnce(&mut dyn FnMut(&[Pair]) -> ResultWire<()>) -> ResultWire<()>
        + Send
        + 'static,
    ) -> ResultWire<Self> {
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            level: AtomicU32::new(level.to_bits()),
            pushed: AtomicU64::new(0),
            queue,
            held: Mutex::new(Vec::new()),
        });
        let state = shared.clone();
        let job = thread::Builder::new()
            .name("media-sound".into())
            // The mixer's way to the queue goes with the job, not with the
            // clip: one that ended and is still held keeps no speaker open.
            .spawn(move || run(&state, tap, produce))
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
            for pair in held.into_iter().rev() {
                queue.push_front(pair);
            }
            s.paused.store(false, Ordering::Release);
        }
    }
    pub fn level(&self, level: f32) {
        self.shared.level.store(level.to_bits(), Ordering::Release)
    }
    /// Whether there is more of it to come.
    pub fn sounds(&self) -> bool {
        self.job.as_ref().is_some_and(|job| !job.is_finished())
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
/// route that takes nothing for three seconds has failed, as a speaker that
/// will not open.
fn room(s: &Shared, limit: usize) -> ResultWire<()> {
    let mut since = Instant::now();
    loop {
        if s.stop.load(Ordering::Acquire) {
            return Err(STOPPED);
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
    tap: Option<Tap>,
    produce: impl FnOnce(&mut dyn FnMut(&[Pair]) -> ResultWire<()>) -> ResultWire<()>,
) -> ResultWire<()> {
    let result = produce(&mut |pcm| {
        if s.stop.load(Ordering::Acquire) {
            return Err(STOPPED);
        }
        for block in pcm.chunks(N) {
            room(s, N * 4)?;
            loop {
                let mut queue = s.queue.lock().unwrap();
                if s.stop.load(Ordering::Acquire) {
                    return Err(STOPPED);
                }
                if s.paused.load(Ordering::Acquire) {
                    drop(queue);
                    room(s, N * 4)?;
                    continue;
                }
                let gain = f32::from_bits(s.level.load(Ordering::Acquire));
                queue.extend(
                    block
                        .iter()
                        .map(|pair| pair.map(|x| (x * gain).clamp(-1., 1.))),
                );
                s.pushed.fetch_add(block.len() as u64, Ordering::AcqRel);
                break;
            }
        }
        Ok(())
    });
    match result {
        // One that waited for its file is told so by an error of its own.
        Err(_) if s.stop.load(Ordering::Acquire) => return Ok(()),
        Err(e) => return Err(e),
        Ok(()) => {}
    }
    // What is queued plays out before the clip counts as ended, and what
    // the speaker holds ahead of it too.
    match room(s, 0) {
        Err(e) if e == STOPPED => return Ok(()),
        other => other?,
    }
    if tap.is_some() {
        std::thread::sleep(Duration::from_millis(60));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{super::tap::queue, *};

    /// Drains a held queue as a speaker would, 20 ms at a time.
    fn drain(queue: &Queue, mut until: impl FnMut() -> bool) -> usize {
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
            feed(&[[0.8, 0.4]; N * 10])
        })
        .unwrap();
        assert_eq!(feed.position(), 1.5);
        let peek = queue.clone();
        let first = loop {
            if let Some(x) = peek.lock().unwrap().front().copied() {
                break x;
            }
        };
        assert_eq!(first, [0.4, 0.2], "scaled by the level");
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
            feed(&[[0.1; 2]; N * 50])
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
    fn a_new_level_and_a_mute_reach_both_sides_and_keep_the_place() {
        let queue = queue();
        let feed = Feed::start(Route::Held(queue.clone()), 0., 1., |feed| {
            feed(&[[0.8, -0.4]; N * 100])
        })
        .unwrap();
        let mut taken = 0;
        for (level, expected) in [(1., [0.8, -0.4]), (0.5, [0.4, -0.2]), (0., [0., -0.])] {
            feed.level(level);
            // What was queued before it plays at the old level.
            for look in 0..8 {
                let started = Instant::now();
                while queue.lock().unwrap().len() < N * 4 {
                    assert!(started.elapsed() < Duration::from_secs(5), "no sound");
                    std::thread::sleep(Duration::from_millis(1));
                }
                let frame: Vec<Pair> = queue.lock().unwrap().drain(..N).collect();
                taken += N;
                assert!(look < 7 || frame.iter().all(|pair| *pair == expected));
            }
            assert!((feed.position() - taken as f64 / HZ).abs() < 1e-9);
        }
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
    fn a_clip_plays_on_the_speaker_moves_into_a_call_and_back_and_ends() {
        let taps = super::super::tap::Taps::testing();
        let tap = taps.open(Kind::Media);
        let mut feed = Feed::on(tap.queue().clone(), Some(tap), 0., 0.5, |feed| {
            feed(&[[0.5, 0.25]; N * 60])
        })
        .unwrap();
        let mut speaker = taps.speaker();
        let played = speaker.playback();
        let mut draining = None;
        let mut heard = 0;
        let started = Instant::now();
        let mut look = 0;
        let done = loop {
            assert!(started.elapsed() < Duration::from_secs(10), "no end");
            // A call is up for a while in the middle.
            match look {
                10 => draining = Some(taps.draining()),
                30 => draining = None,
                _ => {}
            }
            speaker.step(Instant::now());
            if draining.is_some() {
                let mut frame = [[0.; 2]; N];
                taps.mix(&mut frame);
                let sound = frame.iter().filter(|pair| **pair != [0.; 2]);
                heard += sound.clone().count();
                assert!(sound.clone().all(|pair| *pair == [0.25, 0.125]));
            }
            {
                let mut q = played.lock().unwrap();
                let n = q.len().min(N);
                let sound: Vec<_> = q.drain(..n).filter(|pair| *pair != [0.; 2]).collect();
                assert!(sound.iter().all(|pair| *pair == [0.25, 0.125]));
                heard += sound.len();
            }
            if let Some(done) = feed.poll() {
                break done;
            }
            look += 1;
            std::thread::sleep(Duration::from_millis(2));
        };
        assert_eq!(done, Ok(()));
        // What the speaker still held when the clip ended.
        heard += played
            .lock()
            .unwrap()
            .iter()
            .filter(|pair| **pair != [0.; 2])
            .count();
        assert!(look > 30, "the clip outlasted the call");
        assert_eq!(heard, N * 60, "every sample once, wherever it went");
        assert!((feed.position() - 1.2).abs() < 1e-9);
        drop(feed);
        assert_eq!(taps.count(), 0, "an ended clip leaves the mixer");
    }

    #[test]
    fn a_clip_nothing_takes_fails_as_a_dead_speaker() {
        let taps = super::super::tap::Taps::testing();
        let tap = taps.open(Kind::Media);
        let mut feed = Feed::on(tap.queue().clone(), Some(tap), 0., 1., |feed| {
            feed(&[[0.5; 2]; N * 10])
        })
        .unwrap();
        let started = Instant::now();
        let failed = loop {
            assert!(started.elapsed() < Duration::from_secs(10), "no failure");
            if let Some(result) = feed.poll() {
                break result;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(failed, Err(DEVICE));
    }
}
