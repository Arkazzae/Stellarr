//! The speaker's stream, fed through a lock-free ring at the device's own
//! rate. The call mixes at 48 kHz, resamples into the ring and keeps it at a
//! level learnt from the device; the device's callback only copies out of
//! it, so neither side ever waits for the other, and the device's clock,
//! not a timer, sets the pace of everything the call plays.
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

pub(in crate::voice) struct Sink {
    /// Its stream stays on the device thread, and closes when this goes.
    _held: Held,
    ring: Writer,
    resampler: Resampler,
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
    /// the call feeds it through.
    pub fn open(
        dev: Device,
        config: cpal::SupportedStreamConfig,
        failed: Flag,
        held: Held,
    ) -> ResultWire<(Stream, Self)> {
        let rate = config.sample_rate().0;
        if config.channels() == 0 || !(8000..=192_000).contains(&rate) {
            return Err(DEVICE);
        }
        let (ring, from) = ring(rate as usize * RING_MS / 1000);
        let shared = Arc::new(Shared::default());
        // A guess until the device first asks: 10 ms.
        shared.request.store(rate as usize / 100, Ordering::Relaxed);
        let stream = match config.sample_format() {
            SampleFormat::F32 => build::<f32>,
            SampleFormat::I16 => build::<i16>,
            SampleFormat::U16 => build::<u16>,
            SampleFormat::I32 => build::<i32>,
            _ => return Err(DEVICE),
        }(&dev, config.config(), from, shared.clone(), failed)?;
        stream.play().map_err(|_| DEVICE)?;
        let sink = Self {
            _held: held,
            ring,
            resampler: Resampler::new(48_000, rate),
            scratch: Vec::with_capacity(N * 4 + 64),
            rate,
            shared,
            slack_ms: SLACK_MS,
            starved: 0,
            calm_since: Instant::now(),
        };
        Ok((stream, sink))
    }
    /// Samples waiting to play, at the device's rate.
    pub fn queued(&self) -> usize {
        self.ring.queued()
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
        let scratch = &mut self.scratch;
        scratch.clear();
        self.resampler.process(frame, |s| scratch.push(s));
        self.ring.write(scratch);
    }
}

fn build<T>(
    dev: &Device,
    config: StreamConfig,
    mut from: Reader,
    shared: Arc<Shared>,
    failed: Flag,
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
            if from.available() >= frames {
                primed = true;
            } else if primed {
                shared.starved.fetch_add(1, Ordering::Relaxed);
            }
            let mut out = data.chunks_exact_mut(channels);
            from.read(frames, |sample| {
                if let Some(frame) = out.next() {
                    frame.fill(T::from_sample(sample.clamp(-1., 1.)));
                }
            });
            for frame in out {
                frame.fill(T::EQUILIBRIUM);
            }
        },
        err,
        None,
    )
    .map_err(|_| DEVICE)
}
