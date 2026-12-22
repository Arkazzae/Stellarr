//! The microphone's stream. Whatever the device records, in any format,
//! rate and number of channels, is mixed down to one channel and resampled
//! to 48 kHz in its own callback, into a lock-free ring the call reads 20 ms
//! at a time, so a slow call never holds up the device, nor the device the
//! call.
use super::{
    super::media::{downmix::Downmix, resample::Resampler},
    DEVICE, Flag, ResultWire, failing,
    opener::Held,
    ring::{Reader, Writer, ring},
};
use cpal::{
    Device, SampleFormat, Stream, StreamConfig,
    traits::{DeviceTrait, StreamTrait},
};
use std::sync::atomic::Ordering;

/// The ring holds a second at 48 kHz: far more than the call lets wait.
const RING: usize = 48_000;

pub(in crate::voice) struct Source {
    /// Its stream stays on the device thread, and closes when this goes.
    _held: Held,
    ring: Reader,
}

impl Source {
    /// Starts the device's stream, which stays with the caller, and what
    /// the call reads it through.
    pub fn open(
        dev: Device,
        config: cpal::SupportedStreamConfig,
        failed: Flag,
        denied: &Flag,
        held: Held,
    ) -> ResultWire<(Stream, Self)> {
        let rate = config.sample_rate().0;
        if config.channels() == 0 || !(8000..=192_000).contains(&rate) {
            return Err(DEVICE);
        }
        let (into, ring) = ring(RING);
        let stream = match config.sample_format() {
            SampleFormat::F32 => build::<f32>,
            SampleFormat::I16 => build::<i16>,
            SampleFormat::U16 => build::<u16>,
            SampleFormat::I32 => build::<i32>,
            _ => return Err(DEVICE),
        }(&dev, config.config(), into, failed, denied)?;
        stream.play().map_err(failing(denied))?;
        Ok((stream, Self { _held: held, ring }))
    }
    /// A microphone that hears what a test puts in the ring.
    #[cfg(test)]
    pub fn spoken(ring: Reader) -> Self {
        let _held = Held::none();
        Self { _held, ring }
    }
    /// What the device has recorded and the call has not read yet.
    pub fn frames(&mut self) -> &mut Reader {
        &mut self.ring
    }
}

fn build<T>(
    dev: &Device,
    config: StreamConfig,
    mut into: Writer,
    failed: Flag,
    denied: &Flag,
) -> ResultWire<Stream>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let channels = usize::from(config.channels);
    let mut downmix = Downmix::new(channels);
    let mut resampler = Resampler::new(config.sample_rate.0, 48_000);
    // Room for one recorded frame, and for samples on their way to the
    // ring, made here so the callback allocates nothing.
    let mut frame = vec![0f32; channels];
    let mut out = [0f32; 256];
    let err = move |_| failed.store(true, Ordering::Relaxed);
    dev.build_input_stream(
        &config,
        move |data: &[T], _| {
            let mut filled = 0;
            for recorded in data.chunks_exact(channels) {
                for (f, x) in frame.iter_mut().zip(recorded) {
                    *f = x.to_sample::<f32>();
                }
                downmix.process(&frame, |mono| {
                    resampler.process(&[mono], |s| {
                        out[filled] = s;
                        filled += 1;
                        if filled == out.len() {
                            // What does not fit is lost; the call keeps
                            // the ring far from full.
                            into.write(&out);
                            filled = 0;
                        }
                    })
                });
            }
            into.write(&out[..filled]);
        },
        err,
        None,
    )
    .map_err(failing(denied))
}
