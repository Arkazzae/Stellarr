//! The microphone's stream. Whatever the device records, in any format,
//! rate and number of channels, is mixed down to one channel and resampled
//! to 48 kHz in its own callback, into a lock-free ring the call reads 20 ms
//! at a time, so a slow call never holds up the device, nor the device the
//! call.
use super::{
    super::media::{downmix::Downmix, resample::Resampler},
    Flag, ResultWire,
    opener::Held,
    port::{Port, Records, Stream},
    ring::{Reader, Writer, ring},
};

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
    pub fn open(port: Port, failed: Flag, denied: &Flag, held: Held) -> ResultWire<(Stream, Self)> {
        let (into, ring) = ring(RING);
        let intake = Intake::new(port.rate, port.channels, into);
        let stream = port.record(intake, failed, denied)?;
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

/// The device's end of the ring, which its callback writes.
struct Intake {
    downmix: Downmix,
    resampler: Resampler,
    // Room for one recorded frame, and for samples on their way to the
    // ring, made beforehand so the callback allocates nothing.
    frame: Vec<f32>,
    out: [f32; 256],
    into: Writer,
}
impl Intake {
    fn new(rate: u32, channels: usize, into: Writer) -> Self {
        Self {
            downmix: Downmix::new(channels),
            resampler: Resampler::new(rate, 48_000),
            frame: vec![0.; channels],
            out: [0.; 256],
            into,
        }
    }
}
impl Records for Intake {
    fn take<T: cpal::SizedSample>(&mut self, data: &[T])
    where
        f32: cpal::FromSample<T>,
    {
        let Self {
            downmix,
            resampler,
            frame,
            out,
            into,
        } = self;
        let mut filled = 0;
        for recorded in data.chunks_exact(frame.len()) {
            for (f, x) in frame.iter_mut().zip(recorded) {
                *f = x.to_sample::<f32>();
            }
            downmix.process(&frame[..], |mono| {
                resampler.process(&[mono], |s| {
                    out[filled] = s;
                    filled += 1;
                    if filled == out.len() {
                        // What does not fit is lost; the call keeps the
                        // ring far from full.
                        into.write(&out[..]);
                        filled = 0;
                    }
                })
            });
        }
        into.write(&out[..filled]);
    }
}
