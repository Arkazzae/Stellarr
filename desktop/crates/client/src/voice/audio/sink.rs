//! The speaker's stream, fed through a lock-free ring at the device's own
//! rate. The call mixes at 48 kHz, resamples into the ring and keeps it at a
//! level learnt from the device; the device's callback only copies out of
//! it, so neither side ever waits for the other, and the device's clock,
//! not a timer, sets the pace of everything the call plays.
//!
//! The ring holds left and right in pairs, each through a resampler of its
//! own. They go to the device's first two channels, or their mean to a mono
//! device.
use super::{
    super::media::resample::Resampler,
    DEVICE, Flag, N, ResultWire,
    opener::Held,
    ring::{Reader, Writer, ring},
    sound::Pair,
};
use cpal::{
    Device, SampleFormat, Stream, StreamConfig,
    traits::{DeviceTrait, StreamTrait},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

/// How long the call may take to come back to the ring, in ms, beyond the
/// most the device asks for at once: the play timer and a little slack. A
/// ring found empty raises it, a quiet while lowers it again.
const SLACK_MS: u32 = 15;
const SLACK_MOST_MS: u32 = 60;
/// How long the ring must not run dry before the slack comes down a step.
const CALM: Duration = Duration::from_secs(10);
/// The ring holds half a second at the device's rate.
const RING_MS: usize = 500;

/// What the callback tells the call.
#[derive(Default)]
struct Shared {
    /// The most frames the device has asked for at once.
    request: AtomicUsize,
    /// How long a sample takes from the callback to the speaker, in µs.
    latency: AtomicU32,
    /// Callbacks that found the ring short.
    starved: AtomicU32,
}

pub(in crate::voice) struct Sink {
    /// Its stream stays on the device thread, and closes when this goes.
    _held: Held,
    ring: Writer,
    /// Left and right.
    resamplers: Box<[Resampler; 2]>,
    /// The right side at the device's rate, before it joins the left's.
    right: Vec<f32>,
    /// A frame at the device's rate, on its way into the ring.
    scratch: Vec<f32>,
    rate: u32,
    channels: usize,
    shared: Arc<Shared>,
    slack_ms: u32,
    starved: u32,
    calm_since: Instant,
}

impl Sink {
    /// Starts the device's stream, which stays with the caller, and what
    /// the call feeds it through. With `everywhere`, a device's channels
    /// past the first two play the mean instead of nothing.
    pub fn open(
        dev: Device,
        config: cpal::SupportedStreamConfig,
        failed: Flag,
        held: Held,
        everywhere: bool,
    ) -> ResultWire<(Stream, Self)> {
        let rate = config.sample_rate().0;
        let channels = usize::from(config.channels());
        if channels == 0 || !(8000..=192_000).contains(&rate) {
            return Err(DEVICE);
        }
        let (ring, from) = ring(2 * rate as usize * RING_MS / 1000);
        let shared = Arc::new(Shared::default());
        // A guess until the device first asks: 10 ms.
        shared.request.store(rate as usize / 100, Ordering::Relaxed);
        let stream = match config.sample_format() {
            SampleFormat::F32 => build::<f32>,
            SampleFormat::I16 => build::<i16>,
            SampleFormat::U16 => build::<u16>,
            SampleFormat::I32 => build::<i32>,
            _ => return Err(DEVICE),
        }(
            &dev,
            config.config(),
            from,
            shared.clone(),
            failed,
            everywhere,
        )?;
        stream.play().map_err(|_| DEVICE)?;
        Ok((stream, Self::new(held, ring, shared, rate, channels)))
    }
    fn new(held: Held, ring: Writer, shared: Arc<Shared>, rate: u32, channels: usize) -> Self {
        Self {
            _held: held,
            ring,
            resamplers: Box::new([(); 2].map(|()| Resampler::new(48_000, rate))),
            right: Vec::with_capacity(N * 4 + 64),
            scratch: Vec::with_capacity(N * 8 + 128),
            rate,
            channels,
            shared,
            slack_ms: SLACK_MS,
            starved: 0,
            calm_since: Instant::now(),
        }
    }
    /// One without a device, which takes 10 ms of left and right at once,
    /// and what it is given to play.
    #[cfg(test)]
    pub fn testing() -> (Self, Reader) {
        let (ring, from) = ring(2 * 48 * RING_MS);
        let shared = Arc::new(Shared::default());
        shared.request.store(480, Ordering::Relaxed);
        (Self::new(Held::none(), ring, shared, 48_000, 2), from)
    }
    /// Samples waiting to play on each channel, at the device's rate.
    pub fn queued(&self) -> usize {
        self.ring.queued() / 2
    }
    /// Whether the ring is below the level it is kept at, which follows how
    /// much the device takes at once and how often it ran short lately.
    pub fn wants(&mut self, now: Instant) -> bool {
        let starved = self.shared.starved.load(Ordering::Relaxed);
        if starved != self.starved {
            self.starved = starved;
            self.slack_ms = (self.slack_ms + 5).min(SLACK_MOST_MS);
            self.calm_since = now;
        } else if now.duration_since(self.calm_since) >= CALM {
            self.slack_ms = self.slack_ms.saturating_sub(1).max(SLACK_MS);
            self.calm_since = now;
        }
        let level = self.shared.request.load(Ordering::Relaxed)
            + self.rate as usize * self.slack_ms as usize / 1000;
        self.queued() < level
    }
    /// How long from now until the first sample pushed next is heard, in
    /// ms: what waits in the ring, the resampler's lag and the device's own.
    pub fn delay_ms(&self) -> u32 {
        let waiting =
            (self.queued() as f64 + self.resamplers[0].delay()) * 1000. / f64::from(self.rate);
        waiting as u32 + self.shared.latency.load(Ordering::Relaxed) / 1000
    }
    /// What the device plays of a frame: all of it, or the mean on both
    /// sides when it is mono. The echo canceller must hear the same.
    pub fn plays(&self, frame: &[Pair; N]) -> [Pair; N] {
        plays(self.channels, frame)
    }
    /// Hands the device a frame mixed at 48 kHz. A full ring, which a
    /// device that stopped asking leaves, drops what does not fit.
    pub fn push(&mut self, frame: &[Pair; N]) {
        interleave(
            frame,
            &mut self.resamplers,
            &mut self.right,
            &mut self.scratch,
        );
        self.ring.write(&self.scratch);
    }
}

pub(super) fn plays(channels: usize, frame: &[Pair; N]) -> [Pair; N] {
    if channels == 1 {
        frame.map(|[l, r]| [(l + r) * 0.5; 2])
    } else {
        *frame
    }
}

/// A frame of left and right at 48 kHz, each side through its own resampler
/// to the device's rate, into `out` in pairs again; `other` holds the right
/// side on the way.
fn interleave(
    frame: &[Pair; N],
    [left, right]: &mut [Resampler; 2],
    other: &mut Vec<f32>,
    out: &mut Vec<f32>,
) {
    other.clear();
    right.process(&frame.map(|[_, r]| r), |s| other.push(s));
    // Both sides take as many samples, so as many come out of each.
    out.clear();
    let mut i = 0;
    left.process(&frame.map(|[l, _]| l), |s| {
        out.extend([s, other.get(i).copied().unwrap_or(0.)]);
        i += 1;
    });
}

fn build<T>(
    dev: &Device,
    config: StreamConfig,
    mut from: Reader,
    shared: Arc<Shared>,
    failed: Flag,
    everywhere: bool,
) -> ResultWire<Stream>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let channels = config.channels as usize;
    let err = move |_| failed.store(true, Ordering::Relaxed);
    // The ring is short only once it was ever full enough: the start is not.
    let mut primed = false;
    dev.build_output_stream(
        &config,
        move |data: &mut [T], info: &cpal::OutputCallbackInfo| {
            let frames = data.len() / channels;
            shared.request.fetch_max(frames, Ordering::Relaxed);
            let stamp = info.timestamp();
            if let Some(latency) = stamp.playback.duration_since(&stamp.callback) {
                let micros = latency.as_micros().min(u128::from(u32::MAX)) as u32;
                shared.latency.store(micros, Ordering::Relaxed);
            }
            if from.available() >= frames * 2 {
                primed = true;
            } else if primed {
                shared.starved.fetch_add(1, Ordering::Relaxed);
            }
            fill(&mut from, data, channels, everywhere);
        },
        err,
        None,
    )
    .map_err(|_| DEVICE)
}

/// Fills `data`, interleaved for `channels`, with what the ring holds. What
/// it lacks is silence.
fn fill<T: cpal::Sample + cpal::FromSample<f32>>(
    from: &mut Reader,
    data: &mut [T],
    channels: usize,
    everywhere: bool,
) {
    let frames = data.len() / channels;
    let mut out = data.chunks_exact_mut(channels);
    let mut left = None;
    from.read(frames * 2, |sample| {
        let sample = sample.clamp(-1., 1.);
        if let Some(l) = left.take() {
            if let Some(frame) = out.next() {
                spread(frame, l, sample, everywhere);
            }
        } else {
            left = Some(sample);
        }
    });
    for frame in out {
        frame.fill(T::EQUILIBRIUM);
    }
}

/// One frame on a device with `frame.len()` channels: left and right on the
/// first two, and on the rest their mean when it plays `everywhere`. A mono
/// device plays the mean.
fn spread<T: cpal::Sample + cpal::FromSample<f32>>(
    frame: &mut [T],
    left: f32,
    right: f32,
    everywhere: bool,
) {
    let mean = T::from_sample((left + right) * 0.5);
    match frame {
        [] => {}
        [only] => *only = mean,
        [l, r, rest @ ..] => {
            (*l, *r) = (T::from_sample(left), T::from_sample(right));
            rest.fill(if everywhere { mean } else { T::EQUILIBRIUM });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::ring::ring, *};

    /// 20 ms of a 440 Hz tone on the left only, from frame `at`.
    fn left_only(at: usize) -> [Pair; N] {
        std::array::from_fn(|i| {
            let t = (at + i) as f32 / 48_000.;
            [(std::f32::consts::TAU * 440. * t).sin() * 0.5, 0.]
        })
    }

    #[test]
    fn the_left_stays_on_the_left_through_the_ring() {
        for rate in [48_000, 44_100] {
            let (mut ring, mut from) = ring(rate as usize);
            let mut resamplers = [(); 2].map(|()| Resampler::new(48_000, rate));
            let (mut other, mut out) = (Vec::new(), Vec::new());
            for k in 0..10 {
                interleave(&left_only(k * N), &mut resamplers, &mut other, &mut out);
                assert_eq!(out.len() % 2, 0);
                assert_eq!(ring.write(&out), out.len());
            }
            // A device of two channels, then of one, 10 ms at a time.
            let per = rate as usize / 100;
            let (mut two, mut one) = (vec![1f32; per * 2], vec![1f32; per]);
            let mut peaks = [0f32; 2];
            for _ in 0..8 {
                fill(&mut from, &mut two, 2, false);
                let [l, r] =
                    [0, 1].map(|c| two.iter().skip(c).step_by(2).copied().collect::<Vec<_>>());
                assert!(r.iter().all(|x| *x == 0.), "{rate} Hz: the right is silent");
                peaks[0] = l.iter().fold(peaks[0], |m, x| m.max(x.abs()));
                fill(&mut from, &mut one, 1, false);
                peaks[1] = one.iter().fold(peaks[1], |m, x| m.max(x.abs()));
            }
            assert!(
                (0.48..=0.52).contains(&peaks[0]),
                "{rate} Hz: left {}",
                peaks[0]
            );
            assert!(
                (0.24..=0.26).contains(&peaks[1]),
                "{rate} Hz: mono {}",
                peaks[1]
            );
            // Past what the ring holds, the rest is silence.
            let mut tail = vec![1f32; rate as usize / 10 * 2];
            fill(&mut from, &mut tail, 2, false);
            assert!(tail[tail.len() - 2..].iter().all(|x| *x == 0.));
        }
    }

    #[test]
    fn a_frame_takes_the_first_two_channels_or_their_mean() {
        let mut mono = [0f32; 1];
        spread(&mut mono, 0.5, 0., false);
        assert_eq!(mono, [0.25]);
        let mut two = [0f32; 2];
        spread(&mut two, 0.5, 0., true);
        assert_eq!(two, [0.5, 0.]);
        let mut six = [1f32; 6];
        spread(&mut six, 0.5, -0.5, false);
        assert_eq!(six, [0.5, -0.5, 0., 0., 0., 0.]);
        // The call's speaker: a voice, the same on both sides, is heard on
        // every channel of the device.
        spread(&mut six, 0.5, 0.5, true);
        assert_eq!(six, [0.5; 6]);
        spread(&mut six, 0.5, 0., true);
        assert_eq!(six, [0.5, 0., 0.25, 0.25, 0.25, 0.25]);
        let mut ints = [7i16; 3];
        spread(&mut ints, 0.5, -0.5, false);
        let side = <i16 as cpal::Sample>::from_sample;
        assert_eq!(ints, [side(0.5f32), side(-0.5f32), 0]);
    }

    #[test]
    fn the_canceller_is_told_what_a_device_plays() {
        let frame = left_only(0);
        assert_eq!(plays(2, &frame), frame);
        assert_eq!(plays(6, &frame), frame);
        let mono = plays(1, &frame);
        for ([l, r], [left, _]) in mono.iter().zip(&frame) {
            assert_eq!((*l, *r), (left * 0.5, left * 0.5));
            // As the device's own callback folds it.
            let mut only = [0f32; 1];
            spread(&mut only, *left, 0., true);
            assert_eq!(only, [*l]);
        }
    }
}
