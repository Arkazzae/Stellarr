//! A separate, explicitly authorized output-monitor stream. Never resolve a
//! microphone, inherit the voice input queue, or retry on device changes.
//!
//! What plays goes out as the web sends it (audioProfiles.ts, `music`): in
//! stereo at 160 kb/s, with nothing done to it on the way.
use super::{
    tap::{Queue, queue},
    *,
};
use crate::voice::video::Permit;
#[cfg(windows)]
use cpal::{
    Device, SampleFormat, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::thread;

/// The rate of a shared sound, in bits a second. It stays whatever the link:
/// the web steps only its microphone, and Chrome's own estimate of the uplink
/// leaves it alone.
pub(in crate::voice) const SHARED_RATE: u32 = 160_000;

pub(in crate::voice) struct Share {
    encoder: opus::Encoder,
    samples: Queue,
    failed: Flag,
    sealed: bool,
    loss: i32,
}

impl Share {
    pub fn start(permit: Arc<Permit>) -> ResultWire<Self> {
        if !permit.system || permit.local || permit.revoked() {
            return Err(DEVICE);
        }
        let share = Self::new()?;
        let pcm = share.samples.clone();
        let status = share.failed.clone();
        thread::Builder::new()
            .name("screen-audio".into())
            .spawn(move || {
                if run(&permit, pcm, status.clone()).is_err() {
                    status.store(true, Ordering::Release);
                    permit.stop();
                }
            })
            .map_err(|_| DEVICE)?;
        Ok(share)
    }
    /// The encoder as Chrome sets it for the web's parameters: made for music,
    /// which libwebrtc takes two channels for, and with `useinbandfec=1`.
    fn new() -> ResultWire<Self> {
        let mut encoder =
            opus::Encoder::new(48000, opus::Channels::Stereo, opus::Application::Audio)
                .map_err(|_| DEVICE)?;
        encoder
            .set_bitrate(opus::Bitrate::Bits(SHARED_RATE as i32))
            .and_then(|()| encoder.set_inband_fec(true))
            .map_err(|_| DEVICE)?;
        Ok(Self {
            encoder,
            samples: queue(),
            failed: Flag::default(),
            sealed: false,
            loss: 0,
        })
    }
    /// The next 20 ms, asked for as often, made for a link that loses `loss`
    /// percent. In an encrypted call, `sealed`, neither its size nor its time
    /// tells what plays, as on the web: silence goes out while the system
    /// gives nothing, as when nothing plays.
    pub fn packet(
        &mut self,
        permit: &Permit,
        sealed: bool,
        loss: i32,
    ) -> ResultWire<Option<Vec<u8>>> {
        if !permit.system || permit.revoked() || self.failed.load(Ordering::Acquire) {
            return Err(DEVICE);
        }
        if sealed != self.sealed {
            self.encoder.set_vbr(!sealed).map_err(|_| DEVICE)?;
            self.sealed = sealed;
        }
        if std::mem::replace(&mut self.loss, loss) != loss {
            let _ = self.encoder.set_packet_loss_perc(loss);
        }
        let mut frame = [[0.; 2]; N];
        let mut q = self.samples.lock().unwrap();
        if q.len() >= N {
            for (out, pair) in frame.iter_mut().zip(q.drain(..N)) {
                *out = pair;
            }
        } else if !sealed {
            return Ok(None);
        }
        drop(q);
        let packet = self
            .encoder
            .encode_vec_float(frame.as_flattened(), 1275)
            .map_err(|_| DEVICE)?;
        if permit.revoked() {
            return Err(DEVICE);
        }
        Ok(Some(packet))
    }
}

/// What a device plays, in as many channels as it has and at its own rate,
/// made left and right at 48 kHz.
#[cfg(any(windows, test))]
struct Both {
    shares: Vec<sound::Pair>,
    rate: sound::Rate,
    samples: Vec<f32>,
    pairs: Vec<sound::Pair>,
    out: Vec<sound::Pair>,
}
#[cfg(any(windows, test))]
impl Both {
    fn new(channels: usize, hz: u32) -> Self {
        // 100 ms at any rate, so that a device's callback allocates nothing.
        const ROOM: usize = 19_200;
        Self {
            shares: sound::counted(channels),
            rate: sound::Rate::new(hz),
            samples: Vec::with_capacity(ROOM * channels),
            pairs: Vec::with_capacity(ROOM),
            out: Vec::with_capacity(ROOM),
        }
    }
    /// The left and the right of each instant in turn.
    fn take<T>(&mut self, played: &[T]) -> &[f32]
    where
        T: cpal::Sample,
        f32: cpal::FromSample<T>,
    {
        self.samples.clear();
        self.samples
            .extend(played.iter().map(|x| x.to_sample::<f32>()));
        self.pairs.clear();
        sound::mixdown(&self.shares, &self.samples, &mut self.pairs);
        self.out.clear();
        self.rate.process(&self.pairs, &mut self.out);
        self.out.as_flattened()
    }
}

#[cfg(windows)]
fn run(permit: &Permit, samples: Queue, failed: Flag) -> ResultWire<()> {
    if permit.revoked() {
        return Err(DEVICE);
    }
    // CPAL WASAPI explicitly sets AUDCLNT_STREAMFLAGS_LOOPBACK when
    // building an input stream on a render endpoint. Require output config.
    let output = port::system().default_output_device().ok_or(DEVICE)?;
    let config = output.default_output_config().map_err(|_| DEVICE)?;
    let hz = config.sample_rate().0;
    if permit.revoked() || config.channels() == 0 || !(8_000..=192_000).contains(&hz) {
        return Err(DEVICE);
    }
    // A second of both sides, far more than waits between two looks. The
    // stream stays on this thread, which closes it as it ends.
    let (into, mut ring) = ring::ring(2 * 48_000);
    let stream = match config.sample_format() {
        SampleFormat::F32 => monitor::<f32>,
        SampleFormat::I16 => monitor::<i16>,
        SampleFormat::U16 => monitor::<u16>,
        SampleFormat::I32 => monitor::<i32>,
        _ => return Err(DEVICE),
    }(&output, config.config(), into, failed.clone())?;
    stream.play().map_err(|_| DEVICE)?;
    while !permit.revoked() {
        if failed.load(Ordering::Acquire) {
            return Err(DEVICE);
        }
        if ring.available() > 0 {
            let mut q = samples.lock().unwrap();
            // Whole pairs go in, so whole pairs come out.
            let mut left = None;
            ring.read(usize::MAX, |x| match left.take() {
                None => left = Some(x),
                Some(left) => q.push_back([left, x]),
            });
            let late = q.len().saturating_sub(N * 5);
            q.drain(..late);
        }
        thread::sleep(std::time::Duration::from_millis(5));
    }
    Ok(())
}

#[cfg(windows)]
fn monitor<T>(
    output: &Device,
    config: StreamConfig,
    mut into: ring::Writer,
    failed: Flag,
) -> ResultWire<Stream>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let mut both = Both::new(config.channels.into(), config.sample_rate.0);
    let err = move |_| failed.store(true, Ordering::Release);
    output
        .build_input_stream(
            &config,
            move |played: &[T], _| {
                into.write(both.take(played));
            },
            err,
            None,
        )
        .map_err(|_| DEVICE)
}

#[cfg(target_os = "linux")]
fn run(permit: &Permit, samples: Queue, _failed: Flag) -> ResultWire<()> {
    use std::io::Read;
    let mut pipe = permit.loopback()?;
    // `stellarr-monitor` writes the left and the right as f32 in turn.
    let mut frame = [0u8; N * 8];
    while !permit.revoked() {
        pipe.read_exact(&mut frame).map_err(|_| DEVICE)?;
        let pairs = frame.as_chunks::<8>().0.iter();
        let pairs = pairs
            .map(|&[a, b, c, d, e, f, g, h]| [[a, b, c, d], [e, f, g, h]].map(f32::from_le_bytes));
        let mut q = samples.lock().unwrap();
        let late = q.len().saturating_sub(N * 5);
        q.drain(..late);
        q.extend(pairs);
    }
    Ok(())
}

/// ScreenCaptureKit leaves out what this app plays itself, the call with it.
#[cfg(target_os = "macos")]
fn run(permit: &Arc<Permit>, samples: Queue, _failed: Flag) -> ResultWire<()> {
    let _heard = crate::voice::video::mac::screen::listen(permit, move |pairs| {
        let mut q = samples.lock().unwrap();
        q.extend(pairs);
        let late = q.len().saturating_sub(N * 5);
        q.drain(..late);
    })
    .map_err(|_| DEVICE)?;
    while !permit.revoked() {
        thread::sleep(std::time::Duration::from_millis(20));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    /// A frame of music: 440 Hz on the left and 660 Hz on the right.
    fn music(i: usize) -> impl Iterator<Item = sound::Pair> {
        (i * N..(i + 1) * N)
            .map(|n| [440., 660.].map(|hz| (2. * PI * hz * n as f32 / 48_000.).sin() * 0.3))
    }
    /// How loud `hz` is in `signal`.
    fn tone(signal: &[f32], hz: f32) -> f32 {
        let (mut sine, mut cosine) = (0., 0.);
        for (n, x) in signal.iter().enumerate() {
            let (s, c) = (2. * PI * hz * n as f32 / 48_000.).sin_cos();
            sine += x * s;
            cosine += x * c;
        }
        2. * (sine * sine + cosine * cosine).sqrt() / signal.len() as f32
    }
    /// `seconds` of music as packets of a share.
    fn sent(share: &mut Share, seconds: usize) -> Vec<Vec<u8>> {
        let permit = Permit::publish(true);
        (0..seconds * 50)
            .map(|i| {
                share.samples.lock().unwrap().extend(music(i));
                share.packet(&permit, false, 0).unwrap().unwrap()
            })
            .collect()
    }

    #[test]
    fn muted_monitor_never_opens_and_stop_discards_buffered_audio() {
        assert!(Share::start(Default::default()).is_err());
        let permit = Permit::publish(true);
        permit.stop();
        let mut share = Share::new().unwrap();
        share.samples.lock().unwrap().extend([[0.; 2]; N]);
        assert!(share.packet(&permit, false, 0).is_err());
        assert!(Share::start(Arc::new(permit)).is_err());
    }

    #[test]
    fn a_shared_sound_in_an_encrypted_call_looks_the_same_whatever_plays() {
        let permit = Permit::publish(true);
        let mut share = Share::new().unwrap();
        // Music for a second, then nothing comes from the system.
        let mut sizes = |sealed: bool| {
            (0..100)
                .map(|i| {
                    if i < 50 {
                        share.samples.lock().unwrap().extend(music(i));
                    }
                    let packet = share.packet(&permit, sealed, 0).unwrap();
                    packet.map(|packet| packet.len())
                })
                .collect::<Vec<_>>()
        };
        assert!(sizes(false)[50..].iter().all(Option::is_none));
        // 160 kb/s in 20 ms.
        assert_eq!(sizes(true), [Some(400); 100]);
    }

    #[test]
    fn it_goes_out_in_stereo_at_the_rate_of_the_web() {
        let mut share = Share::new().unwrap();
        let e = &mut share.encoder;
        assert!(e.get_inband_fec().unwrap() && !e.get_dtx().unwrap() && e.get_vbr().unwrap());
        assert_eq!(e.get_bitrate().unwrap(), opus::Bitrate::Bits(160_000));
        assert_eq!(e.get_application().unwrap(), opus::Application::Audio);
        let packets = sent(&mut share, 4);
        for packet in &packets {
            let channels = opus::packet::get_nb_channels(packet).unwrap();
            assert_eq!(channels, opus::Channels::Stereo);
        }
        let bits = packets[50..].iter().map(|p| p.len() * 8).sum::<usize>() / 3;
        assert!((110_000..176_000).contains(&bits), "{bits} b/s");
        // A lossy link is planned for.
        let permit = Permit::publish(true);
        share.samples.lock().unwrap().extend(music(0));
        share.packet(&permit, false, 12).unwrap();
        assert_eq!(share.encoder.get_packet_loss_perc().unwrap(), 12);
    }

    #[test]
    fn each_side_is_heard_on_its_own_side_at_the_persons_level() {
        let packets = sent(&mut Share::new().unwrap(), 2);
        let start = Instant::now();
        let hear = |volume: u8, arrives: fn(usize) -> bool| {
            // Neither a suppressor nor a gate is for a shared sound.
            let person = crate::voice::people::Preference {
                volume,
                screen_volume: 100,
                gated: true,
                suppressed: true,
            };
            let mut mixer = Mixer::new().unwrap();
            let mut out = vec![];
            for (i, payload) in packets.iter().enumerate() {
                let now = start + i as u32 * FRAME_TIME;
                if arrives(i) {
                    let packet = packet(i as u64, now, payload.clone());
                    mixer.push("screen", packet, person, true);
                }
                let frame = mixer.frame(&mut Default::default(), None, now, now, &mut |_| {
                    panic!("nobody speaks")
                });
                out.extend(frame);
            }
            // The last second, once it plays.
            let sides = [0, 1]
                .map(|side| -> Vec<f32> { out[48_000..].iter().map(|pair| pair[side]).collect() });
            sides.map(|side| [440., 660.].map(|hz| tone(&side, hz)))
        };
        let near = |a: f32, b: f32| (a - b).abs() < 0.02;
        for (volume, level) in [(100, 0.3), (50, 0.15), (200, 0.6)] {
            let [[left, bled], [other, right]] = hear(volume, |_| true);
            assert!(near(left, level) && near(right, level), "{left} {right}");
            assert!(bled < 0.01 && other < 0.01, "{bled} {other}");
        }
        // Where packets are lost what stands in for them keeps the sides too.
        let [[left, bled], [other, right]] = hear(100, |i| i % 10 != 7);
        assert!(left > 0.2 && right > 0.2, "{left} {right}");
        assert!(bled < 0.02 && other < 0.02, "{bled} {other}");
    }

    #[test]
    fn a_device_of_any_shape_gives_its_left_and_right() {
        // Two channels keep apart, at the device's rate or another.
        for hz in [48_000, 44_100, 96_000] {
            let played: Vec<f32> = (0..hz)
                .flat_map(|n| {
                    let t = 2. * PI * n as f32 / hz as f32;
                    [(440. * t).sin() * 0.3, (660. * t).sin() * 0.3]
                })
                .collect();
            let mut both = Both::new(2, hz);
            let mut out = vec![];
            for block in played.chunks(2 * 441) {
                out.extend_from_slice(both.take(block));
            }
            let pairs = out.as_chunks::<2>().0;
            assert!(pairs.len().abs_diff(48_000) < 100, "{hz}: {}", pairs.len());
            let sides = [0, 1].map(|side| pairs.iter().map(|p| p[side]).collect::<Vec<_>>());
            let heard = sides.map(|side| [440., 660.].map(|hz| tone(&side, hz)));
            let [[left, bled], [other, right]] = heard;
            assert!(left > 0.28 && right > 0.28, "{hz}: {left} {right}");
            assert!(bled < 0.01 && other < 0.01, "{hz}: {bled} {other}");
        }
        // One plays on both sides, and more join the side they stand on.
        assert_eq!(Both::new(1, 48_000).take(&[0.5f32]), [0.5, 0.5]);
        let mut both = Both::new(8, 48_000);
        let one = |channel: usize| std::array::from_fn::<f32, 8, _>(|i| f32::from(i == channel));
        let half = std::f32::consts::FRAC_1_SQRT_2;
        assert_eq!(both.take(&one(0)), [1., 0.]);
        assert_eq!(both.take(&one(1)), [0., 1.]);
        assert_eq!(both.take(&one(2)), [half, half]);
        assert_eq!(both.take(&one(6)), [half, 0.]);
        assert_eq!(both.take(&one(7)), [0., half]);
        assert!((both.take(&[i16::MIN; 8])[0] + 1. + 4. * half).abs() < 1e-5);
        // Of a device with more than Chrome knows the front pair is heard.
        let ten: Vec<f32> = (1..=10u8).map(f32::from).collect();
        assert_eq!(Both::new(10, 48_000).take(&ten), [1., 2.]);
    }
}
