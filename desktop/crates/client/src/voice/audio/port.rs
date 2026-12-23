//! A microphone or a speaker of the system, found and opened: through the
//! sound server on Linux where there is one, and through CPAL otherwise.
use super::{super::told::Asked, DEVICE, Flag, ResultWire, failing};
use cpal::{
    BuildStreamError, Device, FromSample, SampleFormat, SizedSample, StreamConfig, StreamError,
    SupportedStreamConfig,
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
    asked: Asked,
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
        let chosen = name.is_some();
        let asked = Asked { input, chosen };
        #[cfg(target_os = "linux")]
        if super::pulse::reached() {
            return Ok(Self {
                way: Way::Server(name.map(str::to_owned)),
                asked,
                rate: super::pulse::RATE,
                channels: super::pulse::CHANNELS,
            });
        }
        let (dev, config) = Self::without_server(name, input, denied).map_err(|why| {
            asked.failed(&host(), &why);
            DEVICE
        })?;
        Ok(Self {
            rate: config.sample_rate().0,
            channels: config.channels().into(),
            way: Way::Cpal(dev, config),
            asked,
        })
    }
    fn without_server(
        name: Option<&str>,
        input: bool,
        denied: &Flag,
    ) -> Result<(Device, SupportedStreamConfig), String> {
        let host = system();
        let named = |d: &Device| d.name().is_ok_and(|n| Some(n.as_str()) == name);
        let dev = match (name, input) {
            (Some(_), true) => host.input_devices().map_err(said)?.find(named),
            (Some(_), false) => host.output_devices().map_err(said)?.find(named),
            (None, true) => host.default_input_device(),
            (None, false) => host.default_output_device(),
        }
        .ok_or("there is none")?;
        let config = if input {
            dev.default_input_config()
        } else {
            dev.default_output_config()
        }
        .map_err(failing(denied))?;
        let (rate, channels) = (config.sample_rate().0, config.channels());
        if channels == 0 || !(8000..=192_000).contains(&rate) {
            return Err(format!("{rate} Hz, {channels} channels do not fit a call"));
        }
        Ok((dev, config))
    }
    /// Starts it as a speaker that plays what `from` fills. `failed` is
    /// raised when the stream breaks off.
    pub fn play(self, from: impl Plays, failed: Flag) -> ResultWire<Stream> {
        let asked = self.asked;
        self.told(|way| way.play(from, asked, failed))
    }
    /// Starts it as a microphone that `to` listens to. `denied` is as above.
    pub fn record(self, to: impl Records, failed: Flag, denied: &Flag) -> ResultWire<Stream> {
        let asked = self.asked;
        self.told(|way| way.record(to, asked, failed, denied))
    }
    /// Opens it, and tells the log how that went. The calls tell one error.
    fn told(self, open: impl FnOnce(Way) -> Result<Stream, String>) -> ResultWire<Stream> {
        // A server says which one it is while a device opens on it.
        let (way, format): (fn() -> String, _) = match &self.way {
            Way::Cpal(_, config) => (host, config.sample_format()),
            #[cfg(target_os = "linux")]
            Way::Server(_) => (super::pulse::called, SampleFormat::F32),
        };
        match open(self.way) {
            Ok(stream) => {
                self.asked.opened(&way(), self.rate, self.channels, format);
                Ok(stream)
            }
            Err(why) => {
                self.asked.failed(&way(), &why);
                Err(DEVICE)
            }
        }
    }
}
/// Whether two names, none being the system's own, may be one device that
/// only one stream at a time can have open. Windows, macOS and a sound server
/// share a device out. ALSA by itself does so with some of them.
pub(in crate::voice) fn one_at_a_time(a: Option<&str>, b: Option<&str>) -> bool {
    #[cfg(target_os = "linux")]
    if !super::pulse::known() {
        return super::cards::may_be_one(a, b);
    }
    let _ = (a, b);
    false
}
/// The system's devices as CPAL finds them, for any thread that asks.
pub(super) fn system() -> cpal::Host {
    #[cfg(windows)]
    lasting();
    cpal::default_host()
}
/// Keeps Windows' COM up for good. CPAL holds on to the first object it asks
/// for devices with, and Windows takes the code behind it away as soon as no
/// thread uses COM, which the threads here do only for as long as they live.
#[cfg(windows)]
fn lasting() {
    use windows::Win32::System::Com::CoIncrementMTAUsage;
    static KEPT: std::sync::Once = std::sync::Once::new();
    // SAFETY: it takes nothing, and what it adds is never taken back. Where
    // it fails COM is as it was.
    KEPT.call_once(|| drop(unsafe { CoIncrementMTAUsage() }));
}
/// How sound goes where no sound server takes it.
fn host() -> String {
    let name = system().id().name();
    if cfg!(target_os = "linux") {
        format!("{name} without a sound server")
    } else {
        name.into()
    }
}
fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}
fn unknown(format: SampleFormat) -> String {
    format!("its samples are {format}")
}
/// Raises `failed` for a stream that breaks off, and tells the log why, once.
fn breaks(asked: Asked, failed: Flag) -> impl FnMut(StreamError) + Send + 'static {
    move |error| {
        if !failed.swap(true, Ordering::Relaxed) {
            asked.broke(&error.to_string())
        }
    }
}

impl Way {
    fn play(self, from: impl Plays, asked: Asked, failed: Flag) -> Result<Stream, String> {
        let (dev, config) = match self {
            Way::Cpal(dev, config) => (dev, config),
            #[cfg(target_os = "linux")]
            Way::Server(name) => {
                let mut from = from;
                let plays = super::pulse::Sound::Plays(Box::new(move |data, latency| {
                    from.fill(data, latency)
                }));
                let _stream = super::pulse::open(name.as_deref(), plays, failed)?;
                return Ok(Stream::Server { _stream });
            }
        };
        let _stream = match config.sample_format() {
            SampleFormat::F32 => playing::<f32, _, _>,
            SampleFormat::I16 => playing::<i16, _, _>,
            SampleFormat::U16 => playing::<u16, _, _>,
            SampleFormat::I32 => playing::<i32, _, _>,
            other => return Err(unknown(other)),
        }(&dev, &config.config(), from, breaks(asked, failed))
        .map_err(said)?;
        _stream.play().map_err(said)?;
        Ok(Stream::Cpal { _stream })
    }
    fn record(
        self,
        to: impl Records,
        asked: Asked,
        failed: Flag,
        denied: &Flag,
    ) -> Result<Stream, String> {
        let (dev, config) = match self {
            Way::Cpal(dev, config) => (dev, config),
            #[cfg(target_os = "linux")]
            Way::Server(name) => {
                let mut to = to;
                let records = super::pulse::Sound::Records(Box::new(move |data| to.take(data)));
                let _stream = super::pulse::open(name.as_deref(), records, failed)?;
                return Ok(Stream::Server { _stream });
            }
        };
        let _stream = match config.sample_format() {
            SampleFormat::F32 => recording::<f32, _, _>,
            SampleFormat::I16 => recording::<i16, _, _>,
            SampleFormat::U16 => recording::<u16, _, _>,
            SampleFormat::I32 => recording::<i32, _, _>,
            other => return Err(unknown(other)),
        }(&dev, &config.config(), to, breaks(asked, failed))
        .map_err(failing(denied))?;
        _stream.play().map_err(failing(denied))?;
        Ok(Stream::Cpal { _stream })
    }
}

fn playing<T, P, B>(
    dev: &Device,
    config: &StreamConfig,
    mut from: P,
    breaks: B,
) -> Result<cpal::Stream, BuildStreamError>
where
    T: SizedSample + FromSample<f32>,
    P: Plays,
    B: FnMut(StreamError) + Send + 'static,
{
    dev.build_output_stream(
        config,
        move |data: &mut [T], info: &cpal::OutputCallbackInfo| {
            let stamp = info.timestamp();
            from.fill(data, stamp.playback.duration_since(&stamp.callback));
        },
        breaks,
        None,
    )
}
fn recording<T, R, B>(
    dev: &Device,
    config: &StreamConfig,
    mut to: R,
    breaks: B,
) -> Result<cpal::Stream, BuildStreamError>
where
    T: SizedSample,
    f32: FromSample<T>,
    R: Records,
    B: FnMut(StreamError) + Send + 'static,
{
    dev.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| to.take(data),
        breaks,
        None,
    )
}

#[cfg(all(test, windows))]
mod tests {
    use super::super::plugged::plugged;

    #[test]
    fn devices_are_found_after_the_thread_that_first_asked_is_gone() {
        for _ in 0..3 {
            assert!(std::thread::spawn(plugged).join().is_ok());
        }
    }
}
