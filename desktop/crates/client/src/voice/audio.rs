//! CPAL streams for negotiated calls and explicit local capture. Audio callbacks
//! never wait on the network and queues are bounded even during stalls.
pub mod memo;
pub(super) mod probe;
mod processing;
mod share;
use super::{DEVICE, ResultWire};
use cpal::{
    Device, SampleFormat, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
pub(super) use processing::{Noise, RATES, Tuning};
pub(super) use share::Share;
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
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
    /// Opens and closes the devices for the seat's state. A deafened seat
    /// keeps the speaker only while a call sound plays, as the web's sounds
    /// ignore deafening.
    pub fn update(&mut self, muted: bool, deaf: bool, sounding: bool) -> ResultWire<()> {
        if self.failed.load(Ordering::Relaxed) {
            return Err(DEVICE);
        }
        if muted || deaf {
            self.microphone = None;
            self.capture.lock().unwrap().clear();
        }
        if deaf && !sounding {
            // The last sound plays out before the speaker closes.
            if self.speaker.is_none() || self.playback.lock().unwrap().is_empty() {
                self.speaker = None;
                self.playback.lock().unwrap().clear();
            }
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
fn active_voice(samples: &[f32]) -> bool {
    samples.iter().map(|x| x * x).sum::<f32>() > 0.0001 * samples.len() as f32
}
struct TrackAudio {
    decoder: opus::Decoder,
    samples: VecDeque<f32>,
    eq: processing::Playback,
}
/// How long a new noise mode must stay chosen before the capture takes it,
/// as the web's NOISE_SETTLE_MS: running through the list builds no engine
/// for the modes passed on the way.
const NOISE_SETTLE: Duration = Duration::from_millis(700);
pub(super) struct Mixer {
    pub speaking: bool,
    tuning: Tuning,
    ptt: bool,
    /// The noise mode the capture runs, and a newer choice while it settles.
    noise: Noise,
    pending: Option<(Noise, Instant)>,
    /// The microphone the capture was built for.
    input: Option<String>,
    capture: processing::Capture,
    epoch: u64,
    encoder: opus::Encoder,
    peers: HashMap<String, TrackAudio>,
}
impl Mixer {
    pub fn new() -> ResultWire<Self> {
        Ok(Self {
            speaking: false,
            tuning: Tuning::default(),
            ptt: false,
            noise: Noise::default(),
            pending: None,
            input: None,
            capture: processing::Capture::new(Tuning::default(), false),
            epoch: u64::MAX,
            encoder: opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Voip)
                .map_err(|_| DEVICE)?,
            peers: HashMap::new(),
        })
    }
    /// The tuning the capture runs: the chosen one with the settled noise mode.
    fn capture_tuning(&self) -> Tuning {
        Tuning {
            noise: self.noise,
            ..self.tuning
        }
    }
    pub fn configure(&mut self, r: &super::devices::Routes) -> ResultWire<()> {
        let before = self.capture_tuning();
        // The first settings a call starts with apply at once; a later
        // choice waits to settle.
        if self.epoch == u64::MAX || r.tuning.noise == self.noise {
            (self.noise, self.pending) = (r.tuning.noise, None);
        } else if self.pending.is_none_or(|(mode, _)| mode != r.tuning.noise) {
            self.pending = Some((r.tuning.noise, Instant::now()));
        }
        self.settle();
        let reopened = self.epoch != r.input_epoch;
        if self.tuning != r.tuning || reopened || self.ptt != r.ptt {
            self.tuning = r.tuning;
            self.epoch = r.input_epoch;
            self.ptt = r.ptt;
            self.encoder.reset_state().map_err(|_| DEVICE)?;
            self.encoder
                .set_bitrate(match RATES[self.tuning.opus as usize] {
                    0 => opus::Bitrate::Auto,
                    n => opus::Bitrate::Bits(n * 1000),
                })
                .map_err(|_| DEVICE)?;
            for t in self.peers.values_mut() {
                t.eq = processing::Playback::new(self.tuning);
            }
        }
        // Another microphone starts the chain afresh, as the web builds a new
        // capture for it. A mute or a press of the talk key closes and
        // reopens the same one, and the chain carries on with what it has
        // learnt of the room, as the web's runs on behind its track switch
        // and its gate. Otherwise only a change of processors rebuilds it;
        // gain and gate change in place.
        let now = self.capture_tuning();
        if self.input != r.selected[0] || processing::Capture::rebuilds(before, now) {
            self.input.clone_from(&r.selected[0]);
            self.capture = processing::Capture::new(now, self.ptt);
        } else {
            self.capture.retune(now, self.ptt);
        }
        Ok(())
    }
    /// Hands the capture a noise mode that has stayed chosen long enough.
    fn settle(&mut self) {
        if let Some((mode, since)) = self.pending
            && since.elapsed() >= NOISE_SETTLE
        {
            (self.noise, self.pending) = (mode, None);
        }
    }
    pub fn decode(&mut self, mid: &str, bytes: &[u8], level: u8, screen: bool) -> bool {
        if !self.peers.contains_key(mid)
            && self.peers.len() < 64
            && let Ok(decoder) = opus::Decoder::new(48000, opus::Channels::Mono)
        {
            self.peers.insert(
                mid.into(),
                TrackAudio {
                    decoder,
                    samples: VecDeque::new(),
                    eq: processing::Playback::new(self.tuning),
                },
            );
        }
        if let Some(TrackAudio {
            decoder,
            samples: q,
            eq,
        }) = self.peers.get_mut(mid)
        {
            let mut pcm = [0.; 5760];
            if let Ok(n) = decoder.decode_float(bytes, &mut pcm, false) {
                if !screen {
                    eq.process(&mut pcm[..n]);
                }
                let gain = f32::from(level) / 100.;
                q.extend(pcm[..n].iter().map(|v| v * gain));
                q.drain(..q.len().saturating_sub(N * 6));
                return !screen && active_voice(&pcm[..n]);
            }
        }
        false
    }
    pub fn clear(&mut self) {
        self.peers.clear()
    }
    #[cfg(test)]
    pub fn play(&mut self, output: &Samples) {
        self.room_audio(output, &mut Default::default(), &mut Default::default())
    }
    /// The next 20 ms for the speaker: voices and soundboard at the output
    /// level, then the call's own sounds at theirs.
    pub fn room_audio(
        &mut self,
        output: &Samples,
        board: &mut super::board::Stage,
        sounds: &mut super::fx::Player,
    ) {
        let mut sum = [0f32; N];
        let mut silent = !board.mix(&mut sum, std::time::Instant::now())
            && self.peers.values().all(|t| t.samples.is_empty());
        for TrackAudio { samples: q, .. } in self.peers.values_mut() {
            for (p, s) in sum.iter_mut().zip(q.drain(..N.min(q.len()))) {
                *p += s;
            }
        }
        let mut out = sum.map(|x| x * self.tuning.output_volume as f32 / 100.);
        silent &= !sounds.mix(&mut out);
        let out = out.map(|x| x.clamp(-1., 1.));
        let mut q = output.lock().unwrap();
        let delay = 20 + (q.len() / 48) as i32;
        let sent = !silent && q.len() <= N * 4;
        if sent {
            q.extend(out);
        }
        drop(q);
        if self.tuning.echo_cancellation {
            self.capture
                .reference(if sent { &out } else { &[0.; N] }, delay);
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
        let before = self.capture_tuning();
        self.settle();
        if before.noise != self.noise {
            self.capture = processing::Capture::new(self.capture_tuning(), self.ptt);
        }
        if !self.capture.process(&mut pcm) {
            return None;
        }
        self.speaking = active_voice(&pcm);
        self.encoder.encode_vec_float(&pcm, 1275).ok()
    }
}
#[test]
fn silent_opus_round_trip_without_hardware() {
    let mut mix = Mixer::new().unwrap();
    let input = queue();
    input.lock().unwrap().resize(N, 0.);
    let packet = mix.encode(&input).unwrap();
    mix.decode("mic", &packet, 100, false);
    let output = queue();
    mix.play(&output);
    let pcm = output.lock().unwrap();
    assert_eq!(pcm.len(), N);
    assert!(pcm.iter().all(|v| v.abs() < 0.01));
}

#[test]
fn a_noise_choice_reaches_the_capture_once_it_settles() {
    let mut mix = Mixer::new().unwrap();
    let mut r = super::devices::Routes::default();
    r.tuning.noise = Noise::Speex;
    mix.configure(&r).unwrap();
    // A call starts with the mode already chosen.
    assert_eq!((mix.noise, mix.pending), (Noise::Speex, None));
    // A later choice waits; going back to the running mode drops the wait.
    r.tuning.noise = Noise::Rnnoise;
    mix.configure(&r).unwrap();
    assert!(mix.noise == Noise::Speex && matches!(mix.pending, Some((Noise::Rnnoise, _))));
    r.tuning.noise = Noise::Speex;
    mix.configure(&r).unwrap();
    assert_eq!((mix.noise, mix.pending), (Noise::Speex, None));
    // Other settings pass straight through while a choice waits.
    r.tuning.noise = Noise::Off;
    r.tuning.input_gain_db = 6;
    mix.configure(&r).unwrap();
    assert!(mix.noise == Noise::Speex && mix.tuning.input_gain_db == 6);
    // Once it has stayed chosen for the settle time, the next frame takes it.
    let since = Instant::now().checked_sub(NOISE_SETTLE).unwrap();
    mix.pending = Some((Noise::Off, since));
    let input = queue();
    input.lock().unwrap().resize(N, 0.);
    mix.encode(&input);
    assert_eq!((mix.noise, mix.pending), (Noise::Off, None));
}

#[test]
fn a_reopened_microphone_carries_the_chain_on() {
    let mut mix = Mixer::new().unwrap();
    let mut r = super::devices::Routes::default();
    r.tuning.noise = Noise::Speex;
    mix.configure(&r).unwrap();
    // What the chain makes of the frames with the microphone never closed.
    let mut straight = processing::Capture::new(mix.capture_tuning(), false);
    let mut same = |mix: &mut Mixer, i: usize| {
        let mut a: [f32; N] = std::array::from_fn(|j| ((i * N + j) as f32 * 0.05).sin() * 0.3);
        let mut b = a;
        mix.capture.process(&mut a);
        straight.process(&mut b);
        a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits())
    };
    assert!((0..3).all(|i| same(&mut mix, i)));
    // Unmuting, or pressing the talk key, reopens the same microphone.
    r.input_epoch += 1;
    r.ptt = true;
    mix.configure(&r).unwrap();
    assert!((3..6).all(|i| same(&mut mix, i)));
    // Another microphone starts afresh.
    r.selected[0] = Some("USB".into());
    mix.configure(&r).unwrap();
    assert!(!same(&mut mix, 6));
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
                mix.decode(mid, black_box(&packet), 100, false);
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
