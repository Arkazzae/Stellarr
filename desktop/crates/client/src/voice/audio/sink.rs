//! The speaker's stream, fed through a lock-free ring at the device's own
//! rate. The call mixes at 48 kHz, resamples into the ring and keeps it at a
//! level learnt from the device; the device's callback only copies out of
//! it, so neither side ever waits for the other, and the device's clock,
//! not a timer, sets the pace of everything the call plays.
//!
//! The call's speaker is mono. The shared one that plays sound beside a
//! call takes left and right apart: its ring holds them in pairs, each side
//! has its own resampler, and they go to the device's first two channels.
use super::{
    super::media::resample::Resampler,
    DEVICE, Flag, N, ResultWire,
    opener::Held,
    ring::{Reader, Writer, ring},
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

/// A stereo sink's right side: its resampler, and its frame at the
/// device's rate before it joins the left's.
struct Right {
    resampler: Resampler,
    scratch: Vec<f32>,
}

pub(in crate::voice) struct Sink {
    /// Its stream stays on the device thread, and closes when this goes.
    _held: Held,
    ring: Writer,
    resampler: Resampler,
    /// The right side, on a stereo sink; the left goes through `resampler`.
    right: Option<Box<Right>>,
    /// A frame at the device's rate, on its way into the ring.
    scratch: Vec<f32>,
    rate: u32,
    shared: Arc<Shared>,
    slack_ms: u32,
    starved: u32,
    calm_since: Instant,
}

impl Sink {
    /// Starts the device's stream, which stays with the caller, and what
    /// the call feeds it through: one channel, or left and right apart.
    pub fn open(
        dev: Device,
        config: cpal::SupportedStreamConfig,
        failed: Flag,
        held: Held,
        stereo: bool,
    ) -> ResultWire<(Stream, Self)> {
        let rate = config.sample_rate().0;
        if config.channels() == 0 || !(8000..=192_000).contains(&rate) {
            return Err(DEVICE);
        }
        let sides = if stereo { 2 } else { 1 };
        let (ring, from) = ring(sides * rate as usize * RING_MS / 1000);
        let shared = Arc::new(Shared::default());
        // A guess until the device first asks: 10 ms.
        shared.request.store(rate as usize / 100, Ordering::Relaxed);
        let stream = match config.sample_format() {
            SampleFormat::F32 => build::<f32>,
            SampleFormat::I16 => build::<i16>,
            SampleFormat::U16 => build::<u16>,
            SampleFormat::I32 => build::<i32>,
            _ => return Err(DEVICE),
        }(&dev, config.config(), from, shared.clone(), failed, sides)?;
        stream.play().map_err(|_| DEVICE)?;
        let sink = Self {
            _held: held,
            ring,
            resampler: Resampler::new(48_000, rate),
            right: stereo.then(|| {
                Box::new(Right {
                    resampler: Resampler::new(48_000, rate),
                    scratch: Vec::with_capacity(N * 4 + 64),
                })
            }),
            scratch: Vec::with_capacity(N * 8 + 128),
            rate,
            shared,
            slack_ms: SLACK_MS,
            starved: 0,
            calm_since: Instant::now(),
        };
        Ok((stream, sink))
    }
    /// Samples waiting to play on each channel, at the device's rate.
    pub fn queued(&self) -> usize {
        self.ring.queued() / self.sides()
    }
    fn sides(&self) -> usize {
        if self.right.is_some() { 2 } else { 1 }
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
            (self.queued() as f64 + self.resampler.delay()) * 1000. / f64::from(self.rate);
        waiting as u32 + self.shared.latency.load(Ordering::Relaxed) / 1000
    }
    /// Hands the device a frame mixed at 48 kHz. A full ring, which a
    /// device that stopped asking leaves, drops what does not fit.
    pub fn push(&mut self, frame: &[f32; N]) {
        if self.right.is_some() {
            let mut both = [0.; 2 * N];
            for (pair, &s) in both.as_chunks_mut::<2>().0.iter_mut().zip(frame) {
                *pair = [s, s];
            }
            return self.push_stereo(&both);
        }
        let scratch = &mut self.scratch;
        scratch.clear();
        self.resampler.process(frame, |s| scratch.push(s));
        self.ring.write(scratch);
    }
    /// The same for a frame of left and right in pairs; a mono sink plays
    /// their mean.
    pub fn push_stereo(&mut self, frame: &[f32; 2 * N]) {
        let Some(right) = &mut self.right else {
            let mut mono = [0.; N];
            for (m, [l, r]) in mono.iter_mut().zip(frame.as_chunks::<2>().0) {
                *m = (l + r) * 0.5;
            }
            return self.push(&mono);
        };
        let Right { resampler, scratch } = &mut **right;
        let sides = [&mut self.resampler, resampler];
        interleave(frame, sides, scratch, &mut self.scratch);
        self.ring.write(&self.scratch);
    }
}

/// A frame of left and right in pairs at 48 kHz, each side through its own
/// resampler to the device's rate, into `out` in pairs again; `other`
/// holds the right side on the way.
fn interleave(
    frame: &[f32; 2 * N],
    [left, right]: [&mut Resampler; 2],
    other: &mut Vec<f32>,
    out: &mut Vec<f32>,
) {
    let (mut left_in, mut right_in) = ([0.; N], [0.; N]);
    for ((l, r), pair) in left_in
        .iter_mut()
        .zip(&mut right_in)
        .zip(frame.as_chunks::<2>().0)
    {
        [*l, *r] = *pair;
    }
    other.clear();
    right.process(&right_in, |s| other.push(s));
    // Both sides take as many samples, so as many come out of each.
    out.clear();
    let mut i = 0;
    left.process(&left_in, |s| {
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
    sides: usize,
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
            if from.available() >= frames * sides {
                primed = true;
            } else if primed {
                shared.starved.fetch_add(1, Ordering::Relaxed);
            }
            fill(&mut from, data, channels, sides);
        },
        err,
        None,
    )
    .map_err(|_| DEVICE)
}

/// Fills `data`, interleaved for `channels`, with what the ring holds: a
/// sample a frame, or left and right in pairs for a stereo sink. What it
/// lacks is silence.
fn fill<T: cpal::Sample + cpal::FromSample<f32>>(
    from: &mut Reader,
    data: &mut [T],
    channels: usize,
    sides: usize,
) {
    let frames = data.len() / channels;
    let mut out = data.chunks_exact_mut(channels);
    let mut left = None;
    from.read(frames * sides, |sample| {
        let sample = sample.clamp(-1., 1.);
        if sides == 1 {
            if let Some(frame) = out.next() {
                frame.fill(T::from_sample(sample));
            }
        } else if let Some(l) = left.take() {
            if let Some(frame) = out.next() {
                spread(frame, l, sample);
            }
        } else {
            left = Some(sample);
        }
    });
    for frame in out {
        frame.fill(T::EQUILIBRIUM);
    }
}

/// One frame of a stereo sink on a device with `frame.len()` channels:
/// left and right on the first two and nothing on the rest, or their mean
/// on a mono device.
fn spread<T: cpal::Sample + cpal::FromSample<f32>>(frame: &mut [T], left: f32, right: f32) {
    match frame {
        [] => {}
        [only] => *only = T::from_sample((left + right) * 0.5),
        [l, r, rest @ ..] => {
            (*l, *r) = (T::from_sample(left), T::from_sample(right));
            rest.fill(T::EQUILIBRIUM);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::ring::ring, *};

    /// 20 ms of a 440 Hz tone on the left only, from frame `at`.
    fn left_only(at: usize) -> [f32; 2 * N] {
        let mut frame = [0.; 2 * N];
        for (i, pair) in frame.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let t = (at + i) as f32 / 48_000.;
            pair[0] = (std::f32::consts::TAU * 440. * t).sin() * 0.5;
        }
        frame
    }

    #[test]
    fn a_stereo_sink_keeps_the_left_on_the_left_through_its_ring() {
        for rate in [48_000, 44_100] {
            let (mut ring, mut from) = ring(rate as usize);
            let (mut left, mut right) =
                (Resampler::new(48_000, rate), Resampler::new(48_000, rate));
            let (mut other, mut out) = (Vec::new(), Vec::new());
            for k in 0..10 {
                interleave(
                    &left_only(k * N),
                    [&mut left, &mut right],
                    &mut other,
                    &mut out,
                );
                assert_eq!(out.len() % 2, 0);
                assert_eq!(ring.write(&out), out.len());
            }
            // A device of two channels, then of one, 10 ms at a time.
            let per = rate as usize / 100;
            let (mut two, mut one) = (vec![1f32; per * 2], vec![1f32; per]);
            let mut peaks = [0f32; 2];
            for _ in 0..8 {
                fill(&mut from, &mut two, 2, 2);
                let [l, r] =
                    [0, 1].map(|c| two.iter().skip(c).step_by(2).copied().collect::<Vec<_>>());
                assert!(r.iter().all(|x| *x == 0.), "{rate} Hz: the right is silent");
                peaks[0] = l.iter().fold(peaks[0], |m, x| m.max(x.abs()));
                fill(&mut from, &mut one, 1, 2);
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
            fill(&mut from, &mut tail, 2, 2);
            assert!(tail[tail.len() - 2..].iter().all(|x| *x == 0.));
        }
    }

    #[test]
    fn a_stereo_frame_takes_the_first_two_channels_or_their_mean() {
        let mut mono = [0f32; 1];
        spread(&mut mono, 0.5, 0.);
        assert_eq!(mono, [0.25]);
        let mut two = [0f32; 2];
        spread(&mut two, 0.5, 0.);
        assert_eq!(two, [0.5, 0.]);
        let mut six = [1f32; 6];
        spread(&mut six, 0.5, -0.5);
        assert_eq!(six, [0.5, -0.5, 0., 0., 0., 0.]);
        let mut ints = [7i16; 3];
        spread(&mut ints, 0.5, -0.5);
        let side = <i16 as cpal::Sample>::from_sample;
        assert_eq!(ints, [side(0.5f32), side(-0.5f32), 0]);
    }
}
