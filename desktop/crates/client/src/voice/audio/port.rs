//! A microphone or a speaker of the system, found and opened: through the
//! sound server on Linux where there is one, and through CPAL otherwise.
use super::{DEVICE, Flag, ResultWire, failing};
use cpal::{
    Device, FromSample, SampleFormat, SizedSample, StreamConfig, SupportedStreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{sync::atomic::Ordering, time::Duration};

/// What a speaker's stream takes its sound from, in the device's callback.
pub(in crate::voice) trait Plays: Send + 'static {
    /// Fills `data`, frames of all the device's channels. They are heard
    /// after `latency`, where the system knows it.
    fn fill<T: SizedSample + FromSample<f32>>(&mut self, data: &mut [T], latency: Option<Duration>);
}
/// What a microphone's stream hands its sound to, in the device's callback.
pub(in crate::voice) trait Records: Send + 'static {
    fn take<T: SizedSample>(&mut self, data: &[T])
    where
        f32: FromSample<T>;
}

/// An open stream, which closes when dropped.
pub(in crate::voice) enum Stream {
    Cpal {
        _stream: cpal::Stream,
    },
    #[cfg(target_os = "linux")]
    Server {
        _stream: super::pulse::Stream,
    },
}

/// A device ready to be opened, and the form its sound takes.
pub(in crate::voice) struct Port {
    way: Way,
    pub rate: u32,
    pub channels: usize,
}
enum Way {
    Cpal(Device, SupportedStreamConfig),
    #[cfg(target_os = "linux")]
    Server(Option<String>),
}
impl Port {
    /// A device by name, or the system's, in its default form. `denied` is
    /// raised when the system keeps it from the app.
    pub fn find(name: Option<&str>, input: bool, denied: &Flag) -> ResultWire<Self> {
        #[cfg(target_os = "linux")]
        if super::pulse::reached() {
            return Ok(Self {
                way: Way::Server(name.map(str::to_owned)),
                rate: super::pulse::RATE,
                channels: super::pulse::CHANNELS,
            });
        }
        let host = cpal::default_host();
        let named = |d: &Device| d.name().is_ok_and(|n| Some(n.as_str()) == name);
        let dev = match (name, input) {
            (Some(_), true) => host.input_devices().map_err(|_| DEVICE)?.find(named),
            (Some(_), false) => host.output_devices().map_err(|_| DEVICE)?.find(named),
            (None, true) => host.default_input_device(),
            (None, false) => host.default_output_device(),
        }
        .ok_or(DEVICE)?;
        let config = if input {
            dev.default_input_config()
        } else {
            dev.default_output_config()
        }
        .map_err(failing(denied))?;
        let (rate, channels) = (config.sample_rate().0, usize::from(config.channels()));
        if channels == 0 || !(8000..=192_000).contains(&rate) {
            return Err(DEVICE);
        }
        Ok(Self {
            way: Way::Cpal(dev, config),
            rate,
            channels,
        })
    }
    /// Starts it as a speaker that plays what `from` fills. `failed` is
    /// raised when the stream breaks off.
    pub fn play(self, from: impl Plays, failed: Flag) -> ResultWire<Stream> {
        let (dev, config) = match self.way {
            Way::Cpal(dev, config) => (dev, config),
            #[cfg(target_os = "linux")]
            Way::Server(name) => {
                let mut from = from;
                let plays = super::pulse::Sound::Plays(Box::new(move |data, latency| {
                    from.fill(data, latency)
                }));
                let _stream = super::pulse::open(name.as_deref(), plays, failed).ok_or(DEVICE)?;
                return Ok(Stream::Server { _stream });
            }
        };
        let _stream = match config.sample_format() {
            SampleFormat::F32 => playing::<f32, _>,
            SampleFormat::I16 => playing::<i16, _>,
            SampleFormat::U16 => playing::<u16, _>,
            SampleFormat::I32 => playing::<i32, _>,
            _ => return Err(DEVICE),
        }(&dev, &config.config(), from, failed)?;
        _stream.play().map_err(|_| DEVICE)?;
        Ok(Stream::Cpal { _stream })
    }
    /// Starts it as a microphone that `to` listens to. `denied` is as above.
    pub fn record(self, to: impl Records, failed: Flag, denied: &Flag) -> ResultWire<Stream> {
        let (dev, config) = match self.way {
            Way::Cpal(dev, config) => (dev, config),
            #[cfg(target_os = "linux")]
            Way::Server(name) => {
                let mut to = to;
                let records = super::pulse::Sound::Records(Box::new(move |data| to.take(data)));
                let _stream = super::pulse::open(name.as_deref(), records, failed).ok_or(DEVICE)?;
                return Ok(Stream::Server { _stream });
            }
        };
        let _stream = match config.sample_format() {
            SampleFormat::F32 => recording::<f32, _>,
            SampleFormat::I16 => recording::<i16, _>,
            SampleFormat::U16 => recording::<u16, _>,
            SampleFormat::I32 => recording::<i32, _>,
            _ => return Err(DEVICE),
        }(&dev, &config.config(), to, failed, denied)?;
        _stream.play().map_err(failing(denied))?;
        Ok(Stream::Cpal { _stream })
    }
}

fn playing<T: SizedSample + FromSample<f32>, P: Plays>(
    dev: &Device,
    config: &StreamConfig,
    mut from: P,
    failed: Flag,
) -> ResultWire<cpal::Stream> {
    dev.build_output_stream(
        config,
        move |data: &mut [T], info: &cpal::OutputCallbackInfo| {
            let stamp = info.timestamp();
            from.fill(data, stamp.playback.duration_since(&stamp.callback));
        },
        move |_| failed.store(true, Ordering::Relaxed),
        None,
    )
    .map_err(|_| DEVICE)
}
fn recording<T: SizedSample, R: Records>(
    dev: &Device,
    config: &StreamConfig,
    mut to: R,
    failed: Flag,
    denied: &Flag,
) -> ResultWire<cpal::Stream>
where
    f32: FromSample<T>,
{
    dev.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| to.take(data),
        move |_| failed.store(true, Ordering::Relaxed),
        None,
    )
    .map_err(failing(denied))
}
