//! One remote voice's own stages in front of the shared EQ: the suppressor
//! and the noise gate the web puts on a person's strip
//! (`playback/remoteStrip.ts`, `remoteMixer.ts`), in its order, each
//! switched on or off inside a short fade.
use std::collections::VecDeque;
use stellarr_denoise::Gtcrn;

/// The web's `REWIRE_FADE_MS`, 18 ms at 48 kHz. Adding or removing a stage
/// joins two waveforms that need not line up, and a suppressor settles at
/// another level than the raw voice: the strip falls silent for the change
/// and ramps back, so both are heard as a short dip, not a click.
const FADE: usize = 48 * 18;
/// The web's `REMOTE_GATE_SENSITIVITY`.
const SENSITIVITY: f32 = 40.;
/// The web's render quantum: the detector decides once per quantum and the
/// gate follows that decision sample by sample.
const QUANTUM: usize = 128;

/// The stages a strip runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Switches {
    pub suppress: bool,
    pub gate: bool,
}

pub(super) struct Strip {
    on: Switches,
    /// The fade's gain: 1 while nothing changes.
    trim: f32,
    suppressor: Option<Box<Suppressor>>,
    gate: Option<Box<Gate>>,
}
impl Strip {
    /// A new strip starts with its stages in place, as the web adds them
    /// while the person's sound is still arriving.
    pub fn new(on: Switches) -> Self {
        let mut strip = Self {
            on: Switches::default(),
            trim: 1.,
            suppressor: None,
            gate: None,
        };
        strip.rewire(on);
        strip
    }
    /// The stages it runs now, which trail the wanted ones while it fades.
    #[cfg(test)]
    pub fn on(&self) -> Switches {
        self.on
    }
    /// Only the stages that change are built or dropped; one left on keeps
    /// what it has learnt of the voice.
    fn rewire(&mut self, on: Switches) {
        if on.suppress != self.suppressor.is_some() {
            self.suppressor = on.suppress.then(|| Box::new(Suppressor::new()));
        }
        if on.gate != self.gate.is_some() {
            self.gate = on.gate.then(|| Box::new(Gate::new()));
        }
        self.on = on;
    }
    /// Runs the decoded voice through the stages. A change of `wanted` fades
    /// the strip out, is made between two packets once it is silent, and
    /// fades back in; wanting the old stages again before then fades back
    /// without a change.
    pub fn process(&mut self, pcm: &mut [f32], wanted: Switches) {
        if self.trim == 0. && wanted != self.on {
            self.rewire(wanted);
        }
        if let Some(s) = &mut self.suppressor {
            s.process(pcm);
        }
        if let Some(g) = &mut self.gate {
            g.process(pcm);
        }
        let target = if wanted == self.on { 1. } else { 0. };
        if self.trim == target {
            return;
        }
        let step = 1. / FADE as f32;
        for x in pcm {
            self.trim = if target > self.trim {
                (self.trim + step).min(1.)
            } else {
                (self.trim - step).max(0.)
            };
            *x *= self.trim;
        }
    }
}

/// The suppressor on a remote strip: GTCRN, the web's `REMOTE_SUPPRESSOR`.
/// Every GTCRN in the program takes turns on one set of the network's
/// scratch; the strips and the microphone's chain all run on the call's
/// loop, one after another, so none of them waits for another.
type Engine = Gtcrn;

/// The engine over packets of any length: whole engine frames go in and
/// come out one frame late, so the delay stays the same whatever the
/// packets' sizes.
struct Suppressor {
    engine: Engine,
    frame: [f32; Engine::FRAME],
    filled: usize,
    out: VecDeque<f32>,
}
impl Suppressor {
    fn new() -> Self {
        Self {
            engine: Engine::new(),
            frame: [0.; Engine::FRAME],
            filled: 0,
            out: VecDeque::from(vec![0.; Engine::FRAME]),
        }
    }
    fn process(&mut self, pcm: &mut [f32]) {
        for x in pcm {
            self.frame[self.filled] = *x;
            self.filled += 1;
            if self.filled == Engine::FRAME {
                self.engine.process(&mut self.frame);
                self.out.extend(self.frame);
                self.filled = 0;
            }
            *x = self.out.pop_front().unwrap_or(0.);
        }
    }
}

/// The web's remote gate, `buildGateNode(context, 40, { gate: true })`: a
/// detector decides each quantum whether the voice speaks, and the smoother
/// opens and closes behind a lookahead.
struct Gate {
    detector: Detector,
    smoother: Smoother,
}
impl Gate {
    fn new() -> Self {
        Self {
            detector: Detector::new(SENSITIVITY),
            smoother: Smoother::new(),
        }
    }
    fn process(&mut self, pcm: &mut [f32]) {
        for quantum in pcm.chunks_mut(QUANTUM) {
            self.smoother.open = self.detector.speaking(quantum);
            self.smoother.process(quantum);
        }
    }
}

/// Whether a voice is speaking, from 10 ms frames: open after three loud
/// frames in a row, held for 450 ms after the last, the web's attack and
/// hangover. Loud is a fixed level, the capture gate's at the same
/// sensitivity. A stand-in for the web's adaptive detector
/// (`capture/detector/vad.ts`), which learns the room's noise floor and
/// listens for voicing; `speaking` is the one call to swap for it.
struct Detector {
    threshold: f32,
    sum: f32,
    count: usize,
    run: u32,
    hangover: u32,
    speaking: bool,
}
impl Detector {
    const FRAME: usize = 480;
    const ATTACK: u32 = 3;
    const HANGOVER: u32 = 45;
    fn new(sensitivity: f32) -> Self {
        Self {
            threshold: 10f32.powf((-24. - 0.42 * sensitivity) / 20.),
            sum: 0.,
            count: 0,
            run: 0,
            hangover: 0,
            speaking: false,
        }
    }
    fn speaking(&mut self, quantum: &[f32]) -> bool {
        for x in quantum {
            self.sum += x * x;
            self.count += 1;
            if self.count == Self::FRAME {
                let loud = (self.sum / Self::FRAME as f32).sqrt() >= self.threshold;
                (self.sum, self.count) = (0., 0);
                self.run = if loud { self.run + 1 } else { 0 };
                if self.run >= Self::ATTACK || (self.speaking && loud) {
                    (self.speaking, self.hangover) = (true, Self::HANGOVER);
                } else if self.hangover > 0 {
                    self.hangover -= 1;
                } else {
                    self.speaking = false;
                }
            }
        }
        self.speaking
    }
}

/// The web's `GateSmoother` with its defaults: 80 ms of lookahead, so a
/// word's first consonant is let through, a 6 ms attack, a 90 ms release
/// and fully closed between words. It starts closed.
struct Smoother {
    open: bool,
    gain: f32,
    buffer: Vec<f32>,
    position: usize,
    attack: f32,
    release: f32,
}
impl Smoother {
    fn new() -> Self {
        let coefficient = |ms: f32| 1. - (-1. / (ms * 48.)).exp();
        Self {
            open: false,
            gain: 0.,
            buffer: vec![0.; 80 * 48],
            position: 0,
            attack: coefficient(6.),
            release: coefficient(90.),
        }
    }
    fn process(&mut self, quantum: &mut [f32]) {
        let target = if self.open { 1. } else { 0. };
        let coefficient = if target > self.gain {
            self.attack
        } else {
            self.release
        };
        let mut gain = self.gain;
        for x in quantum {
            let delayed = self.buffer[self.position];
            self.buffer[self.position] = *x;
            self.position = (self.position + 1) % self.buffer.len();
            gain += (target - gain) * coefficient;
            *x = delayed * gain;
        }
        // Snapped once inaudibly close, so a closed gate is silent.
        self.gain = if (target - gain).abs() < 1e-4 {
            target
        } else {
            gain
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(len: usize, level: f32, seed: u32) -> Vec<f32> {
        let mut state = seed;
        (0..len)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 8) as f32 / (1 << 24) as f32 * 2. - 1.
            })
            .map(|x| x * level)
            .collect()
    }
    /// The packets a call might bring: 20 ms, 10 ms, and sizes no engine
    /// frame divides.
    const SIZES: [usize; 6] = [960, 480, 333, 1000, 2880, 127];

    #[test]
    fn the_suppressor_runs_the_engine_one_frame_late_on_any_packet() {
        let input = noise(SIZES.iter().sum::<usize>() * 2, 0.2, 7);
        let mut reference = Engine::new();
        let mut expected = vec![0.; Engine::FRAME];
        for chunk in input.as_chunks::<{ Engine::FRAME }>().0 {
            let mut frame = *chunk;
            reference.process(&mut frame);
            expected.extend(frame);
        }
        let mut strip = Strip::new(Switches {
            suppress: true,
            gate: false,
        });
        let mut got = Vec::new();
        let mut rest = &input[..];
        for size in SIZES.iter().cycle() {
            if rest.is_empty() {
                break;
            }
            let (packet, tail) = rest.split_at((*size).min(rest.len()));
            let mut packet = packet.to_vec();
            strip.process(&mut packet, strip.on());
            got.extend(packet);
            rest = tail;
        }
        assert_eq!(got.len(), input.len());
        assert!(
            got.iter()
                .zip(&expected)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
    }

    #[test]
    fn the_gate_shuts_out_quiet_noise_and_opens_for_a_voice() {
        let mut strip = Strip::new(Switches {
            suppress: false,
            gate: true,
        });
        let wanted = strip.on();
        let run = |strip: &mut Strip, pcm: &[f32]| {
            let mut out = Vec::new();
            for packet in pcm.chunks(960) {
                let mut packet = packet.to_vec();
                strip.process(&mut packet, wanted);
                out.extend(packet);
            }
            out
        };
        // Room noise at -60 dBFS never opens it.
        let hiss = run(&mut strip, &noise(48_000, 0.001, 3));
        assert!(hiss.iter().all(|x| *x == 0.));
        // A voice at -20 dBFS opens it, behind the lookahead.
        let voice: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.03).sin() * 0.1).collect();
        let heard = run(&mut strip, &voice);
        let rms = |pcm: &[f32]| (pcm.iter().map(|x| x * x).sum::<f32>() / pcm.len() as f32).sqrt();
        assert!(rms(&heard[24_000..]) > 0.06, "{}", rms(&heard[24_000..]));
        // Quiet again: held for the hangover, then released until silent.
        let after = run(&mut strip, &noise(96_000, 0.001, 5));
        assert!(after[..9_600].iter().any(|x| *x != 0.));
        assert!(after[72_000..].iter().all(|x| *x == 0.));
    }

    #[test]
    fn a_switch_fades_out_changes_between_packets_and_fades_back() {
        let voice: Vec<f32> = (0..960).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        let mut strip = Strip::new(Switches::default());
        let mut packet = voice.clone();
        strip.process(&mut packet, Switches::default());
        assert_eq!(packet, voice);
        let wanted = Switches {
            suppress: true,
            gate: false,
        };
        // The first packet only fades: the suppressor waits for silence.
        let mut packet = voice.clone();
        strip.process(&mut packet, wanted);
        assert!(strip.suppressor.is_none());
        assert!(packet[FADE..].iter().all(|x| *x == 0.));
        assert!(
            packet[..FADE / 2]
                .iter()
                .zip(&voice)
                .any(|(a, b)| a != b && *a != 0.)
        );
        // The next one runs it, rising from silence.
        let mut packet = voice.clone();
        strip.process(&mut packet, wanted);
        assert_eq!(strip.on(), wanted);
        assert!(strip.suppressor.is_some() && strip.trim > 0.);
        // Wanting the old stages back mid-fade only fades back up.
        let mut strip = Strip::new(Switches::default());
        let mut packet = voice[..480].to_vec();
        strip.process(&mut packet, wanted);
        let mut packet = voice[..480].to_vec();
        strip.process(&mut packet, Switches::default());
        assert!(strip.suppressor.is_none() && strip.trim > 0.);
    }
}
