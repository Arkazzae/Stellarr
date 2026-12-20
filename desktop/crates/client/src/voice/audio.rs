//! CPAL streams run only for an active, negotiated channel. Audio callbacks
//! never wait on the network and queues are bounded even during stalls.
mod share;
use super::{DEVICE, ResultWire};
use cpal::{
    Device, SampleFormat, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
pub(super) use share::Share;
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) const N: usize = 960;
type Samples = Arc<Mutex<VecDeque<f32>>>;
type Flag = Arc<AtomicBool>;
fn queue() -> Samples {
    Arc::new(Mutex::new(VecDeque::with_capacity(N * 6)))
}
pub(super) struct Devices {
    // Drop capture first on cancellation or loss of the voice seat.
    routes: [Option<String>; 2],
    input_epoch: u64,
    microphone: Option<Stream>,
    speaker: Option<Stream>,
    failed: Flag,
    pub playback: Samples,
    pub capture: Samples,
}
impl Default for Devices {
    fn default() -> Self {
        Self {
            speaker: None,
            routes: Default::default(),
            microphone: None,
            input_epoch: 0,
            failed: Flag::default(),
            playback: queue(),
            capture: queue(),
        }
    }
}
impl Devices {
    pub fn route(&mut self, routes: &super::devices::Routes) {
        if self.routes[0] != routes.selected[0] || self.input_epoch != routes.input_epoch {
            self.input_epoch = routes.input_epoch;
            self.microphone = None;
            self.capture.lock().unwrap().clear();
            self.routes[0].clone_from(&routes.selected[0]);
        }
        if self.routes[1] != routes.selected[1] {
            self.speaker = None;
            self.playback.lock().unwrap().clear();
            self.routes[1].clone_from(&routes.selected[1]);
        }
    }
    pub fn update(&mut self, muted: bool, deaf: bool) -> ResultWire<()> {
        if self.failed.load(Ordering::Relaxed) {
            return Err(DEVICE);
        }
        if muted || deaf {
            self.microphone = None;
            self.capture.lock().unwrap().clear();
        }
        if deaf {
            self.speaker = None;
            self.playback.lock().unwrap().clear();
        } else if self.speaker.is_none() {
            self.speaker = Some(start(
                self.routes[1].as_deref(),
                false,
                self.playback.clone(),
                self.failed.clone(),
            )?);
        }
        if !deaf && !muted && self.microphone.is_none() {
            self.microphone = Some(start(
                self.routes[0].as_deref(),
                true,
                self.capture.clone(),
                self.failed.clone(),
            )?);
        }
        Ok(())
    }
}
fn start(name: Option<&str>, input: bool, samples: Samples, failed: Flag) -> ResultWire<Stream> {
    let host = cpal::default_host();
    let dev = if let Some(name) = name {
        if input {
            host.input_devices()
                .map_err(|_| DEVICE)?
                .find(|d| d.name().is_ok_and(|n| n == name))
        } else {
            host.output_devices()
                .map_err(|_| DEVICE)?
                .find(|d| d.name().is_ok_and(|n| n == name))
        }
    } else if input {
        host.default_input_device()
    } else {
        host.default_output_device()
    }
    .ok_or(DEVICE)?;
    let config = if input {
        dev.default_input_config()
    } else {
        dev.default_output_config()
    }
    .map_err(|_| DEVICE)?;
    open(dev, config, input, samples, failed)
}
fn open(
    dev: Device,
    config: cpal::SupportedStreamConfig,
    input: bool,
    samples: Samples,
    failed: Flag,
) -> ResultWire<Stream> {
    if config.channels() == 0 || !(8000..=192000).contains(&config.sample_rate().0) {
        return Err(DEVICE);
    }
    let stream = match config.sample_format() {
        SampleFormat::F32 => build::<f32>,
        SampleFormat::I16 => build::<i16>,
        SampleFormat::U16 => build::<u16>,
        SampleFormat::I32 => build::<i32>,
        _ => return Err(DEVICE),
    }(&dev, config.config(), input, samples, failed)?;
    stream.play().map_err(|_| DEVICE)?;
    Ok(stream)
}
fn build<T>(
    dev: &Device,
    config: StreamConfig,
    input: bool,
    samples: Samples,
    failed: Flag,
) -> ResultWire<Stream>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
    f32: cpal::FromSample<T>,
{
    let err = move |_| failed.store(true, Ordering::Relaxed);
    let channels = config.channels as usize;
    let rate = config.sample_rate.0;
    let mut phase = 0;
    if input {
        dev.build_input_stream(
            &config,
            move |data: &[T], _| {
                let Ok(mut q) = samples.try_lock() else {
                    return;
                };
                for frame in data.chunks_exact(channels) {
                    phase += 48000;
                    while phase >= rate {
                        phase -= rate;
                        if q.len() == N * 6 {
                            q.pop_front();
                        }
                        q.push_back(frame[0].to_sample::<f32>());
                    }
                }
            },
            err,
            None,
        )
    } else {
        let mut current = 0.;
        dev.build_output_stream(
            &config,
            move |data: &mut [T], _| {
                let Ok(mut q) = samples.try_lock() else {
                    data.fill(T::EQUILIBRIUM);
                    return;
                };
                for frame in data.chunks_exact_mut(channels) {
                    phase += 48000;
                    while phase >= rate {
                        phase -= rate;
                        current = q.pop_front().unwrap_or_default();
                    }
                    frame.fill(T::from_sample(current));
                }
            },
            err,
            None,
        )
    }
    .map_err(|_| DEVICE)
}
pub(super) struct Mixer {
    encoder: opus::Encoder,
    peers: HashMap<String, (opus::Decoder, VecDeque<f32>)>,
}
impl Mixer {
    pub fn new() -> ResultWire<Self> {
        Ok(Self {
            encoder: opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Voip)
                .map_err(|_| DEVICE)?,
            peers: HashMap::new(),
        })
    }
    pub fn decode(&mut self, mid: &str, bytes: &[u8], level: u8) {
        if !self.peers.contains_key(mid)
            && self.peers.len() < 64
            && let Ok(decoder) = opus::Decoder::new(48000, opus::Channels::Mono)
        {
            self.peers.insert(mid.into(), (decoder, VecDeque::new()));
        }
        if let Some((decoder, q)) = self.peers.get_mut(mid) {
            let mut pcm = [0.; 5760];
            if let Ok(n) = decoder.decode_float(bytes, &mut pcm, false) {
                let gain = f32::from(level) / 100.;
                q.extend(pcm[..n].iter().map(|v| v * gain));
                q.drain(..q.len().saturating_sub(N * 6));
            }
        }
    }
    pub fn clear(&mut self) {
        self.peers.clear()
    }
    pub fn play(&mut self, output: &Samples) {
        let mut sum = [0f32; N];
        if self.peers.values().all(|(_, q)| q.is_empty()) {
            return;
        }
        for (_, q) in self.peers.values_mut() {
            for (p, s) in sum.iter_mut().zip(q.drain(..N.min(q.len()))) {
                *p += s;
            }
        }
        let mut q = output.lock().unwrap();
        if q.len() <= N * 4 {
            q.extend(sum.map(|x| x.clamp(-1., 1.)));
        }
    }
    pub fn encode(&mut self, input: &Samples) -> Option<Vec<u8>> {
        let mut pcm = [0.; N];
        let mut q = input.lock().unwrap();
        if q.len() < N {
            return None;
        }
        for dst in &mut pcm {
            *dst = q.pop_front()?;
        }
        drop(q);
        self.encoder.encode_vec_float(&pcm, 1000).ok()
    }
}
#[test]
fn silent_opus_round_trip_without_hardware() {
    let mut mix = Mixer::new().unwrap();
    let input = queue();
    input.lock().unwrap().resize(N, 0.);
    let packet = mix.encode(&input).unwrap();
    mix.decode("mic", &packet, 100);
    let output = queue();
    mix.play(&output);
    let pcm = output.lock().unwrap();
    assert_eq!(pcm.len(), N);
    assert!(pcm.iter().all(|v| v.abs() < 0.01));
}

#[test]
#[ignore = "run in release mode to measure silent 20 ms frames without audio devices"]
fn bench_silent_voice() {
    use std::{hint::black_box, time::Instant};
    for streams in [1, 4, 8] {
        let mut mix = Mixer::new().unwrap();
        let input = queue();
        let output = queue();
        let mut times = Vec::new();
        let mids = (0..streams).map(|i| i.to_string()).collect::<Vec<_>>();
        for i in 0..550 {
            input.lock().unwrap().resize(N, 0.);
            let start = Instant::now();
            let packet = mix.encode(&input).unwrap();
            for mid in &mids {
                mix.decode(mid, black_box(&packet), 100);
            }
            mix.play(&output);
            let elapsed = start.elapsed().as_nanos();
            if i >= 50 {
                times.push(elapsed)
            }
            let mut out = output.lock().unwrap();
            assert_eq!(out.len(), N);
            out.clear();
        }
        times.sort_unstable();
        println!(
            "Opus mono 48 kHz, silent 20 ms, 1 encode + {streams} decode + mix, n=500 p50={} p95={} p99={} ns",
            times[249], times[474], times[494]
        );
    }
}
