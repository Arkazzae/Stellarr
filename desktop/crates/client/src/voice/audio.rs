//! CPAL streams for negotiated calls and explicit local capture. Audio callbacks
//! never wait on the network and queues are bounded even during stalls.
pub mod memo;
pub mod player;
pub(super) mod probe;
mod processing;
mod share;
mod side;
mod strip;
use super::{
    DEVICE, ResultWire,
    devices::{DeviceKind, Fallback},
    media::route::Route,
};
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
    microphone: side::Side<Stream>,
    speaker: side::Side<Stream>,
    /// The person's choices as last routed, to tell a new one from the
    /// call's own switch, which the choices catch up with after.
    chosen: [Option<String>; 2],
    input_epoch: u64,
    /// Whether the call has asked for its devices yet: only the first
    /// microphone it opens is the join's, which no microphone at all ends.
    started: bool,
    changes: Vec<(DeviceKind, Fallback)>,
    pub playback: Samples,
    pub capture: Samples,
}
impl Default for Devices {
    fn default() -> Self {
        Self {
            speaker: side::Side::new(Route::speaker(None)),
            microphone: side::Side::new(Route::microphone(None)),
            chosen: Default::default(),
            input_epoch: 0,
            started: false,
            changes: vec![],
            playback: queue(),
            capture: queue(),
        }
    }
}
impl Devices {
    /// Follows the person's choices. A choice the call has already made
    /// itself, by giving way to the system's device, opens nothing again.
    pub fn route(&mut self, routes: &super::devices::Routes) {
        let reopen =
            std::mem::replace(&mut self.input_epoch, routes.input_epoch) != routes.input_epoch;
        let sides = [
            (&mut self.microphone, &self.capture, reopen),
            (&mut self.speaker, &self.playback, false),
        ];
        for (i, (side, samples, reopen)) in sides.into_iter().enumerate() {
            let selected = &routes.selected[i];
            let chose = self.chosen[i] != *selected && selected.as_deref() != side.route.chosen();
            self.chosen[i].clone_from(selected);
            if chose {
                side.choose(selected.clone());
            } else if reopen {
                side.close();
            } else {
                continue;
            }
            samples.lock().unwrap().clear();
        }
    }
    /// Opens and closes the devices for the seat's state: the microphone
    /// unless `closed` or deafened. A deafened seat keeps the speaker only
    /// while a call sound plays, as the web's sounds ignore deafening. A
    /// device that fails gives way or is retried while the call goes on;
    /// only a join with no microphone at all ends it, as on the web.
    pub fn update(&mut self, closed: bool, deaf: bool, sounding: bool) -> ResultWire<()> {
        let now = Instant::now();
        let joining = !std::mem::replace(&mut self.started, true);
        let mut changes = vec![];
        if closed || deaf {
            self.microphone.close();
            self.capture.lock().unwrap().clear();
        }
        if deaf && !sounding {
            // The last sound plays out before the speaker closes.
            if self.speaker.stream.is_none() || self.playback.lock().unwrap().is_empty() {
                self.speaker.close();
                self.playback.lock().unwrap().clear();
            }
        } else {
            let samples = self.playback.clone();
            let mut open =
                |name: Option<&str>, failed: Flag| start(name, false, samples.clone(), failed).ok();
            self.speaker.keep(false, now, &mut open, &mut changes);
            self.changes
                .extend(changes.drain(..).map(|c| (DeviceKind::Speaker, c)));
        }
        if !deaf && !closed {
            let samples = self.capture.clone();
            let mut open =
                |name: Option<&str>, failed: Flag| start(name, true, samples.clone(), failed).ok();
            let ended = self.microphone.keep(joining, now, &mut open, &mut changes);
            self.changes
                .extend(changes.drain(..).map(|c| (DeviceKind::Microphone, c)));
            if ended.is_some() {
                return Err(DEVICE);
            }
        }
        Ok(())
    }
    /// What the call did about its devices since last asked.
    pub fn changes(&mut self) -> std::vec::Drain<'_, (DeviceKind, Fallback)> {
        self.changes.drain(..)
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
    /// The person's own suppressor and gate, on a voice only.
    strip: strip::Strip,
    eq: processing::Playback,
    /// The person's level, and the one the last 20 ms ended at: a change
    /// ramps over the next 20 ms instead of waiting for what is queued.
    volume: f32,
    applied: f32,
}
/// How long a new noise mode must stay chosen before the capture takes it,
/// as the web's NOISE_SETTLE_MS: running through the list builds no engine
/// for the modes passed on the way.
const NOISE_SETTLE: Duration = Duration::from_millis(700);
/// A pause between frames this long means the microphone was shut.
const SHUT: Duration = Duration::from_millis(200);
/// The most silence the capture catches up on after it: enough for the
/// longest hangover and the gate's lookahead to run out.
const IDLE_MOST: Duration = Duration::from_millis(1500);
pub(super) struct Mixer {
    /// The capture's detector hears speech in the frame just sent.
    pub speaking: bool,
    tuning: Tuning,
    /// Push to talk, which the capture's gate is built for.
    ptt: bool,
    /// The noise mode the capture runs, and a newer choice while it settles.
    noise: Noise,
    pending: Option<(Noise, Instant)>,
    /// The microphone the capture was built for.
    input: Option<String>,
    capture: processing::Capture,
    /// When the capture last had a frame from the microphone.
    heard: Option<Instant>,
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
            heard: None,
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
        if self.tuning != r.tuning || reopened {
            self.tuning = r.tuning;
            self.epoch = r.input_epoch;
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
        // capture for it. A mute closes and reopens the same one, and the
        // chain carries on with what it has learnt of the room, as the web's
        // runs on behind its track switch. Otherwise only a change of
        // processors, or a gate that comes or goes, rebuilds it; the gain
        // and the dial change in place.
        let now = self.capture_tuning();
        let was_ptt = std::mem::replace(&mut self.ptt, r.ptt);
        if self.input != r.selected[0]
            || processing::Capture::rebuilds((before, was_ptt), (now, r.ptt))
        {
            self.input.clone_from(&r.selected[0]);
            self.capture = processing::Capture::new(now, r.ptt);
        } else {
            self.capture.retune(now);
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
    /// Decodes a person's packet into their strip. A voice runs through the
    /// stages they have on, then the shared EQ, as the web's strip; a shared
    /// screen's sound takes only the level. Whether they speak is read from
    /// the sound as it arrives, as the web's ring listens to the stream.
    pub fn decode(
        &mut self,
        mid: &str,
        bytes: &[u8],
        person: super::people::Preference,
        screen: bool,
    ) -> bool {
        let wanted = strip::Switches {
            suppress: person.suppressed && !screen,
            gate: person.gated && !screen,
        };
        let volume = f32::from(person.volume) / 100.;
        if !self.peers.contains_key(mid)
            && self.peers.len() < 64
            && let Ok(decoder) = opus::Decoder::new(48000, opus::Channels::Mono)
        {
            self.peers.insert(
                mid.into(),
                TrackAudio {
                    decoder,
                    samples: VecDeque::new(),
                    strip: strip::Strip::new(wanted),
                    eq: processing::Playback::new(self.tuning),
                    volume,
                    applied: volume,
                },
            );
        }
        if let Some(t) = self.peers.get_mut(mid) {
            t.volume = volume;
            let mut pcm = [0.; 5760];
            if let Ok(n) = t.decoder.decode_float(bytes, &mut pcm, false) {
                let pcm = &mut pcm[..n];
                let speaking = !screen && active_voice(pcm);
                if !screen {
                    t.strip.process(pcm, wanted);
                    t.eq.process(pcm);
                }
                let q = &mut t.samples;
                q.extend(pcm.iter());
                q.drain(..q.len().saturating_sub(N * 6));
                return speaking;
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
        for t in self.peers.values_mut() {
            let n = N.min(t.samples.len());
            let (from, to) = (t.applied, t.volume);
            for (i, (p, s)) in sum.iter_mut().zip(t.samples.drain(..n)).enumerate() {
                *p += s * (from + (to - from) * (i + 1) as f32 / n as f32);
            }
            t.applied = to;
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
    /// Cleans the next frame of the microphone and encodes it when the gate
    /// lets it out; `held` is push to talk's hold on that gate.
    pub fn encode(&mut self, input: &Samples, held: Option<bool>) -> Option<Vec<u8>> {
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
        // While the microphone is shut the web's chain runs on behind a
        // disabled track, on silence. Catch up on it, so that the gate's
        // lookahead lets out nothing heard before and the detector has let
        // go of a voice the mute cut off.
        let now = Instant::now();
        if let Some(gap) = self.heard.replace(now).map(|last| now - last)
            && gap > SHUT
        {
            let frames = gap.min(IDLE_MOST).as_millis() / 20;
            self.capture.idle(frames as usize);
        }
        let sends = self.capture.process(&mut pcm, held).ok()?;
        self.speaking = self.capture.speaking();
        if !sends {
            return None;
        }
        self.encoder.encode_vec_float(&pcm, 1275).ok()
    }
}
#[cfg(test)]
impl Mixer {
    /// A capture with the gate off, for tests that send silence: the gate,
    /// on by default as on the web, would rightly send nothing.
    pub fn ungated() -> Self {
        let mut mix = Self::new().unwrap();
        let mut r = super::devices::Routes::default();
        r.tuning.input_gate = false;
        mix.configure(&r).unwrap();
        mix
    }
}
#[test]
fn silent_opus_round_trip_without_hardware() {
    let mut mix = Mixer::ungated();
    let input = queue();
    input.lock().unwrap().resize(N, 0.);
    let packet = mix.encode(&input, None).unwrap();
    mix.decode("mic", &packet, Default::default(), false);
    let output = queue();
    mix.play(&output);
    let pcm = output.lock().unwrap();
    assert_eq!(pcm.len(), N);
    assert!(pcm.iter().all(|v| v.abs() < 0.01));
}

#[test]
fn each_persons_stages_run_on_their_own_voice_alone() {
    use super::people::Preference;
    let mut mix = Mixer::new().unwrap();
    let mut encoder =
        opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Voip).unwrap();
    let packets: Vec<Vec<u8>> = (0..20)
        .map(|i| {
            let pcm: Vec<f32> = (0..N)
                .map(|j| ((i * N + j) as f32 * 0.02).sin() * 0.2)
                .collect();
            encoder.encode_vec_float(&pcm, 1275).unwrap()
        })
        .collect();
    // What arrives, and what a voice with no stages makes of it.
    let mut decoder = opus::Decoder::new(48000, opus::Channels::Mono).unwrap();
    let decoded: Vec<Vec<f32>> = packets
        .iter()
        .map(|p| {
            let mut pcm = [0.; 5760];
            let n = decoder.decode_float(p, &mut pcm, false).unwrap();
            pcm[..n].to_vec()
        })
        .collect();
    let after = |stages: strip::Switches| {
        let mut strip = strip::Strip::new(stages);
        let mut eq = processing::Playback::new(mix.tuning);
        decoded
            .iter()
            .flat_map(|pcm| {
                let mut pcm = pcm.clone();
                strip.process(&mut pcm, stages);
                eq.process(&mut pcm);
                pcm
            })
            .collect::<Vec<f32>>()
    };
    let plain = after(strip::Switches::default());
    let cleaned = after(strip::Switches {
        suppress: true,
        gate: false,
    });
    let suppressed = Preference {
        suppressed: true,
        ..Default::default()
    };
    let mut heard: HashMap<String, Vec<f32>> = HashMap::new();
    for (i, p) in packets.iter().enumerate() {
        // Mira also gates halfway; Emil's strip never notices, and a shared
        // screen's sound takes no stages.
        let mira = Preference {
            gated: i >= 10,
            ..suppressed
        };
        mix.decode("mira", p, mira, false);
        mix.decode("emil", p, Default::default(), false);
        mix.decode("screen", p, suppressed, true);
        for (mid, t) in &mut mix.peers {
            heard
                .entry(mid.clone())
                .or_default()
                .extend(t.samples.drain(..));
        }
    }
    let same = |a: &[f32], b: &[f32]| {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
    };
    assert!(same(&heard["emil"], &plain));
    assert!(same(&heard["screen"], &decoded.concat()));
    assert!(same(&heard["mira"][..10 * N], &cleaned[..10 * N]));
    assert!(!same(&heard["mira"][..10 * N], &plain[..10 * N]));
    assert_eq!(
        mix.peers["mira"].strip.on(),
        strip::Switches {
            suppress: true,
            gate: true
        }
    );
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
    mix.encode(&input, None);
    assert_eq!((mix.noise, mix.pending), (Noise::Off, None));
}

#[test]
fn a_reopened_microphone_carries_the_chain_on() {
    let mut mix = Mixer::new().unwrap();
    let mut r = super::devices::Routes::default();
    r.tuning.noise = Noise::Speex;
    // Without the gate, which would shut on this steady tone.
    r.tuning.input_gate = false;
    mix.configure(&r).unwrap();
    // What the chain makes of the frames with the microphone never closed.
    let mut straight = processing::Capture::new(mix.capture_tuning(), false);
    let mut same = |mix: &mut Mixer, i: usize| {
        let mut a: [f32; N] = std::array::from_fn(|j| ((i * N + j) as f32 * 0.05).sin() * 0.3);
        let mut b = a;
        mix.capture.process(&mut a, None).unwrap();
        straight.process(&mut b, None).unwrap();
        a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits())
    };
    assert!((0..3).all(|i| same(&mut mix, i)));
    // Unmuting reopens the same microphone.
    r.input_epoch += 1;
    mix.configure(&r).unwrap();
    assert!((3..6).all(|i| same(&mut mix, i)));
    // Another microphone starts afresh.
    r.selected[0] = Some("USB".into());
    mix.configure(&r).unwrap();
    assert!(!same(&mut mix, 6));
}

#[test]
fn a_microphone_shut_a_while_lets_out_nothing_from_before() {
    let mut mix = Mixer::new().unwrap();
    let mut r = super::devices::Routes::default();
    (r.tuning.noise, r.tuning.echo_cancellation) = (Noise::Off, false);
    mix.configure(&r).unwrap();
    let input = queue();
    let mut sent = 0;
    for chunk in processing::room_then_voice(40, 20).chunks(N) {
        input.lock().unwrap().extend(chunk);
        sent += usize::from(mix.encode(&input, None).is_some());
    }
    assert!(sent > 0 && mix.speaking);
    // Muted mid-word for a second, then open on silence: the gate's
    // lookahead holds nothing of the word.
    mix.heard = Instant::now().checked_sub(Duration::from_secs(1));
    input.lock().unwrap().extend([0.; N]);
    assert!(mix.encode(&input, None).is_none() && !mix.speaking);
}

#[test]
#[ignore = "run in release mode to measure silent 20 ms frames without audio devices"]
fn bench_silent_voice() {
    use std::{hint::black_box, time::Instant};
    for streams in [1, 4, 8] {
        let mut mix = Mixer::ungated();
        let input = queue();
        let output = queue();
        let mut times = Vec::new();
        let mids = (0..streams).map(|i| i.to_string()).collect::<Vec<_>>();
        for i in 0..550 {
            input.lock().unwrap().resize(N, 0.);
            let start = Instant::now();
            let packet = mix.encode(&input, None).unwrap();
            for mid in &mids {
                mix.decode(mid, black_box(&packet), Default::default(), false);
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
