//! The web's voice fixtures (`web/bench/voice/fixtures.ts` and `dsp.ts`),
//! rebuilt here sample for sample, for the ones the suppressor records use.
//!
//! The arithmetic follows the TypeScript step by step: numbers are f64, a
//! Float32Array store rounds to f32, operations keep their order, the random
//! source is drawn in the same order, and `js_round` is `Math.round`. The
//! records' input digests say whether a fixture came out as the web's did.

use std::f64::consts::PI;

pub const SAMPLE_RATE: f64 = 48_000.0;
const MS: f64 = SAMPLE_RATE / 1000.0;
const BLOCK: usize = 480;

/// `Math.round`: the nearest integer, halves towards plus infinity.
pub fn js_round(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 { floor + 1.0 } else { floor }
}

fn samples_of(seconds: f64) -> usize {
    js_round(seconds * SAMPLE_RATE) as usize
}

/// mulberry32: uniform in [0, 1).
struct Rng(u32);

impl Rng {
    fn new(seed: u32) -> Self {
        Self(seed)
    }

    fn uniform(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }

    /// Unit variance, triangular: the sum of two uniforms.
    fn gauss(&mut self) -> f64 {
        let a = self.uniform();
        let b = self.uniform();
        (a + b - 1.0) * 6f64.sqrt()
    }

    fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.uniform()
    }
}

fn db_to_gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

fn rms(samples: &[f32], from: usize, to: usize) -> f64 {
    let mut sum = 0.0;
    for &value in &samples[from..to] {
        let value = f64::from(value);
        sum += value * value;
    }
    if to > from {
        (sum / (to - from) as f64).sqrt()
    } else {
        0.0
    }
}

fn peak_abs(samples: &[f32]) -> f64 {
    let mut peak = 0.0;
    for &value in samples {
        let value = f64::from(value).abs();
        if value > peak {
            peak = value;
        }
    }
    peak
}

fn active_rms(samples: &[f32]) -> f64 {
    let blocks = samples.len() / BLOCK;
    let mut energies = Vec::with_capacity(blocks);
    let mut loudest = 0.0;
    for b in 0..blocks {
        let value = rms(samples, b * BLOCK, (b + 1) * BLOCK);
        energies.push(value);
        if value > loudest {
            loudest = value;
        }
    }
    let floor = loudest * db_to_gain(-30.0);
    let mut sum = 0.0;
    let mut count = 0usize;
    for value in energies {
        if value < floor {
            continue;
        }
        sum += value * value;
        count += 1;
    }
    if count > 0 {
        (sum / count as f64).sqrt()
    } else {
        0.0
    }
}

fn scale(samples: &mut [f32], scale: f64) {
    for sample in samples {
        *sample = (f64::from(*sample) * scale) as f32;
    }
}

fn set_active_level(mut samples: Vec<f32>, target_db: f64) -> Vec<f32> {
    let current = active_rms(&samples);
    if current > 0.0 {
        scale(&mut samples, db_to_gain(target_db) / current);
    }
    samples
}

fn set_rms_level(mut samples: Vec<f32>, target_db: f64) -> Vec<f32> {
    let current = rms(&samples, 0, samples.len());
    if current > 0.0 {
        scale(&mut samples, db_to_gain(target_db) / current);
    }
    samples
}

fn mix_into(target: &mut [f32], source: &[f32], at: usize) {
    let end = target.len().min(at + source.len());
    for (to, &from) in target[at.min(end)..end].iter_mut().zip(source) {
        *to = (f64::from(*to) + f64::from(from)) as f32;
    }
}

fn fade_in(samples: &mut [f32], from: usize, length: usize) {
    for (i, sample) in samples.iter_mut().enumerate() {
        if i < from {
            *sample = 0.0;
        } else if i < from + length {
            let shape = 1.0 - (PI * (i - from) as f64 / length as f64).cos();
            *sample = (f64::from(*sample) * 0.5 * shape) as f32;
        }
    }
}

fn sum(parts: &[&[f32]]) -> Vec<f32> {
    let mut out = vec![0.0; parts[0].len()];
    for part in parts {
        mix_into(&mut out, part, 0);
    }
    out
}

/// Klatt's two-pole resonator: unity gain at DC, a peak at the frequency.
struct Resonator {
    a: f64,
    b: f64,
    c: f64,
    y1: f64,
    y2: f64,
}

impl Resonator {
    fn new(frequency: f64, bandwidth: f64) -> Self {
        let mut resonator = Self {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            y1: 0.0,
            y2: 0.0,
        };
        resonator.tune(frequency, bandwidth);
        resonator
    }

    fn tune(&mut self, frequency: f64, bandwidth: f64) {
        let t = 1.0 / SAMPLE_RATE;
        let r = (-PI * bandwidth * t).exp();
        self.c = -(r * r);
        self.b = 2.0 * r * (2.0 * PI * frequency * t).cos();
        self.a = 1.0 - self.b - self.c;
    }

    fn process(&mut self, x: f64) -> f64 {
        let y = self.a * x + self.b * self.y1 + self.c * self.y2;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

struct OnePole {
    y: f64,
    k: f64,
}

impl OnePole {
    fn new(cutoff: f64) -> Self {
        Self {
            y: 0.0,
            k: 1.0 - ((-2.0 * PI * cutoff) / SAMPLE_RATE).exp(),
        }
    }

    fn process(&mut self, x: f64) -> f64 {
        self.y += (x - self.y) * self.k;
        self.y
    }
}

struct Tilt {
    previous: f64,
    amount: f64,
}

impl Tilt {
    fn new(amount: f64) -> Self {
        Self {
            previous: 0.0,
            amount,
        }
    }

    fn process(&mut self, x: f64) -> f64 {
        let y = x - self.amount * self.previous;
        self.previous = x;
        y
    }
}

// ---- speech ----

struct Voice {
    f0_start: f64,
    f0_end: f64,
    formant_scale: f64,
    breath: f64,
}

const LOW_VOICE: Voice = Voice {
    f0_start: 132.0,
    f0_end: 96.0,
    formant_scale: 1.0,
    breath: 0.03,
};
const HIGH_VOICE: Voice = Voice {
    f0_start: 228.0,
    f0_end: 172.0,
    formant_scale: 1.14,
    breath: 0.05,
};

const VOWELS: [[f64; 3]; 7] = [
    [730.0, 1090.0, 2440.0],
    [270.0, 2290.0, 3010.0],
    [300.0, 870.0, 2240.0],
    [530.0, 1840.0, 2480.0],
    [570.0, 840.0, 2410.0],
    [500.0, 1500.0, 2500.0],
    [660.0, 1720.0, 2410.0],
];

#[derive(Clone, Copy, PartialEq)]
enum Onset {
    None,
    S,
    Sz,
    F,
    Plosive,
    Nasal,
}

const ONSETS: [(Onset, f64); 6] = [
    (Onset::None, 0.33),
    (Onset::S, 0.14),
    (Onset::Sz, 0.08),
    (Onset::F, 0.08),
    (Onset::Plosive, 0.22),
    (Onset::Nasal, 0.15),
];

fn pick_onset(rng: &mut Rng) -> Onset {
    let mut roll = rng.uniform();
    for (onset, weight) in ONSETS {
        roll -= weight;
        if roll < 0.0 {
            return onset;
        }
    }
    Onset::None
}

/// Control tracks at one value per millisecond.
struct Tracks {
    length: usize,
    voiced: Vec<f64>,
    /// No fixture here whispers; the track stays because the render reads it.
    whispered: Vec<f64>,
    frication: Vec<f64>,
    frication_hz: Vec<f64>,
    frication_bw: Vec<f64>,
    f1: Vec<f64>,
    f2: Vec<f64>,
    f3: Vec<f64>,
    f0: Vec<f64>,
}

/// Which track a call writes, standing in for the TypeScript's array arguments.
#[derive(Clone, Copy)]
enum Track {
    Voiced,
    Frication,
    FricationHz,
    FricationBw,
    F1,
    F2,
    F3,
}

impl Tracks {
    fn new(length: usize) -> Self {
        Self {
            length,
            voiced: vec![0.0; length],
            whispered: vec![0.0; length],
            frication: vec![0.0; length],
            frication_hz: vec![5000.0; length],
            frication_bw: vec![3000.0; length],
            f1: vec![500.0; length],
            f2: vec![1500.0; length],
            f3: vec![2500.0; length],
            f0: vec![120.0; length],
        }
    }

    fn track(&mut self, track: Track) -> &mut Vec<f64> {
        match track {
            Track::Voiced => &mut self.voiced,
            Track::Frication => &mut self.frication,
            Track::FricationHz => &mut self.frication_hz,
            Track::FricationBw => &mut self.frication_bw,
            Track::F1 => &mut self.f1,
            Track::F2 => &mut self.f2,
            Track::F3 => &mut self.f3,
        }
    }

    /// Raised-cosine attack and release around a hold, merged by maximum.
    fn envelope(
        &mut self,
        track: Track,
        start: f64,
        attack: f64,
        hold: f64,
        release: f64,
        peak: f64,
    ) {
        let length = self.length as f64;
        let track = self.track(track);
        let total = attack + hold + release;
        let mut i = 0.0;
        while i < total {
            let at = js_round(start) + i;
            if (0.0..length).contains(&at) {
                let mut value = peak;
                if i < attack {
                    value = peak * 0.5 * (1.0 - (PI * i / attack).cos());
                } else if i >= attack + hold {
                    value = peak * 0.5 * (1.0 + (PI * (i - attack - hold) / release).cos());
                }
                let slot = &mut track[at as usize];
                *slot = slot.max(value);
            }
            i += 1.0;
        }
    }

    /// Holds `value` over `[from, to)`, gliding in from the value before over `glide` ms.
    fn target(&mut self, track: Track, from: f64, to: f64, value: f64, glide: f64) {
        let length = self.length as f64;
        let track = self.track(track);
        let start = js_round(from).max(0.0);
        let before = track
            .get((start - 1.0).max(0.0) as usize)
            .copied()
            .unwrap_or(value);
        let mut at = start;
        while at < length.min(js_round(to)) {
            let progress = ((at - start) / glide).min(1.0);
            track[at as usize] = before + (value - before) * progress;
            at += 1.0;
        }
    }

    fn fill(&mut self, track: Track, from: f64, to: f64, value: f64) {
        let length = self.length as f64;
        let track = self.track(track);
        let mut at = js_round(from).max(0.0);
        while at < length.min(js_round(to)) {
            track[at as usize] = value;
            at += 1.0;
        }
    }
}

#[derive(Clone, Copy)]
struct Phrase {
    gap: f64,
    words: usize,
}

struct Syllable {
    start: f64,
    end: f64,
    accent: bool,
}

/// Lays out phrases of words of syllables on the control tracks.
fn speak(rng: &mut Rng, voice: &Voice, phrases: &[Phrase], length_ms: usize) -> Tracks {
    let mut tracks = Tracks::new(length_ms);
    let length = length_ms as f64;
    let amplitude = Track::Voiced;
    let scale = voice.formant_scale;

    let mut previous_end = 0.0;
    for phrase in phrases {
        let start_at = previous_end + phrase.gap;
        let mut cursor = start_at;
        let pitch_scale = rng.between(0.95, 1.05);
        let mut syllables: Vec<Syllable> = Vec::new();
        for word in 0..phrase.words {
            let count = 1 + (rng.uniform() * 3.0).floor() as usize;
            for syllable in 0..count {
                let last = word == phrase.words - 1 && syllable == count - 1;
                let onset = pick_onset(rng);
                let mut vowel_start = cursor;
                match onset {
                    Onset::S | Onset::Sz | Onset::F => {
                        let length = rng.between(60.0, 100.0);
                        let (hz, bw) = match onset {
                            Onset::S => (6200.0, 2600.0),
                            Onset::Sz => (3600.0, 1800.0),
                            _ => (5000.0, 7000.0),
                        };
                        let peak = if onset == Onset::F { 0.35 } else { 0.5 };
                        tracks.envelope(Track::Frication, cursor, 15.0, length - 30.0, 15.0, peak);
                        tracks.fill(Track::FricationHz, cursor, cursor + length, hz);
                        tracks.fill(Track::FricationBw, cursor, cursor + length, bw);
                        vowel_start = cursor + length - 10.0;
                    }
                    Onset::Plosive => {
                        let burst = cursor + 30.0;
                        tracks.envelope(Track::Frication, burst, 1.0, 4.0, 8.0, 1.1);
                        tracks.fill(Track::FricationHz, burst, burst + 13.0, 3200.0);
                        tracks.fill(Track::FricationBw, burst, burst + 13.0, 5000.0);
                        tracks.envelope(Track::Frication, burst + 10.0, 5.0, 15.0, 10.0, 0.25);
                        tracks.fill(Track::FricationHz, burst + 13.0, burst + 40.0, 1900.0);
                        tracks.fill(Track::FricationBw, burst + 13.0, burst + 40.0, 2400.0);
                        vowel_start = burst + 30.0;
                    }
                    Onset::Nasal => {
                        let length = rng.between(50.0, 80.0);
                        tracks.envelope(amplitude, cursor, 10.0, length - 10.0, 10.0, 0.25);
                        tracks.target(Track::F1, cursor, cursor + length, 280.0 * scale, 10.0);
                        tracks.target(Track::F2, cursor, cursor + length, 1300.0 * scale, 10.0);
                        tracks.target(Track::F3, cursor, cursor + length, 2500.0 * scale, 10.0);
                        vowel_start = cursor + length - 10.0;
                    }
                    Onset::None => {}
                }
                let vowel = VOWELS[(rng.uniform() * VOWELS.len() as f64).floor() as usize];
                let length = rng.between(110.0, 210.0) * if last { 1.45 } else { 1.0 };
                let accent = rng.uniform() < 0.4;
                let peak = (if accent { 1.0 } else { 0.62 }) * db_to_gain(rng.between(-2.0, 2.0));
                tracks.envelope(amplitude, vowel_start, 22.0, length - 70.0, 48.0, peak);
                tracks.target(
                    Track::F1,
                    vowel_start,
                    vowel_start + length,
                    vowel[0] * scale,
                    40.0,
                );
                tracks.target(
                    Track::F2,
                    vowel_start,
                    vowel_start + length,
                    vowel[1] * scale,
                    40.0,
                );
                tracks.target(
                    Track::F3,
                    vowel_start,
                    vowel_start + length,
                    vowel[2] * scale,
                    40.0,
                );
                syllables.push(Syllable {
                    start: vowel_start,
                    end: vowel_start + length,
                    accent,
                });
                cursor = vowel_start + length - 10.0;
            }
            if word < phrase.words - 1 {
                cursor += rng.between(40.0, 140.0);
            }
        }
        previous_end = cursor + 10.0;

        // A falling pitch line over the phrase, an accent hat on accented
        // syllables and a final fall.
        let from = start_at;
        let to = cursor + 10.0;
        let mut at = js_round(from).max(0.0);
        while at < length.min(js_round(to)) {
            let progress = (at - from) / (to - from).max(1.0);
            tracks.f0[at as usize] =
                pitch_scale * (voice.f0_start + (voice.f0_end - voice.f0_start) * progress);
            at += 1.0;
        }
        for syllable in syllables.iter().filter(|syllable| syllable.accent) {
            let (start, end) = (syllable.start, syllable.end);
            let mut at = js_round(start);
            while at < length.min(js_round(end)) {
                let shape = (PI * (at - start) / (end - start)).sin();
                tracks.f0[at as usize] *= 1.0 + 0.12 * shape;
                at += 1.0;
            }
        }
        if let Some(last) = syllables.last() {
            let mut at = js_round(last.start);
            while at < length.min(js_round(last.end)) {
                let progress = (at - last.start) / (last.end - last.start);
                tracks.f0[at as usize] *= 1.0 - 0.1 * progress;
                at += 1.0;
            }
        }
    }
    tracks
}

fn poly_blep(phase: f64, step: f64) -> f64 {
    if phase < step {
        let t = phase / step;
        return t + t - t * t - 1.0;
    }
    if phase > 1.0 - step {
        let t = (phase - 1.0) / step;
        return t * t + t + t + 1.0;
    }
    0.0
}

/// Turns control tracks into samples.
fn render(rng: &mut Rng, voice: &Voice, tracks: &Tracks, samples: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; samples];
    let scale = voice.formant_scale;
    let mut formants = [
        Resonator::new(500.0, 80.0),
        Resonator::new(1500.0, 90.0),
        Resonator::new(2500.0, 150.0),
        Resonator::new(3300.0 * scale, 250.0),
        Resonator::new(3750.0 * scale, 200.0),
    ];
    let mut fricative = Resonator::new(5000.0, 3000.0);
    let mut fricative_tilt = Tilt::new(0.9);
    let mut radiation = Tilt::new(0.96);
    let mut aspiration_tilt = Tilt::new(0.7);
    let mut phase = 0.0;
    let mut jitter = 1.0;
    let ms_per_sample = MS as usize;
    for (i, sample) in out.iter_mut().enumerate() {
        let ms = (tracks.length - 1).min(i / ms_per_sample);
        if i % ms_per_sample == 0 {
            let whisper = if tracks.whispered[ms] > 0.0 { 1.6 } else { 1.0 };
            formants[0].tune(tracks.f1[ms], 80.0 * whisper);
            formants[1].tune(tracks.f2[ms], 90.0 * whisper);
            formants[2].tune(tracks.f3[ms], 150.0 * whisper);
            fricative.tune(tracks.frication_hz[ms], tracks.frication_bw[ms]);
        }
        let f0 = tracks.f0[ms] * jitter;
        let step = f0 / SAMPLE_RATE;
        phase += step;
        if phase >= 1.0 {
            phase -= 1.0;
            jitter = 1.0 + 0.006 * rng.gauss();
        }
        let saw = 2.0 * phase - 1.0 - poly_blep(phase, step);
        let voiced = tracks.voiced[ms];
        let whispered = tracks.whispered[ms];
        let noise = rng.gauss();
        let mut x = -saw * voiced
            + aspiration_tilt.process(noise) * (voiced * voice.breath + whispered * 0.5);
        for formant in &mut formants {
            x = formant.process(x);
        }
        let excitation = rng.gauss();
        let frication =
            fricative_tilt.process(fricative.process(excitation)) * tracks.frication[ms];
        *sample = (radiation.process(x) + frication * 0.35) as f32;
    }
    out
}

fn speech(seed: u32, voice: &Voice, phrases: &[Phrase], seconds: f64, level_db: f64) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let length_ms = js_round(seconds * 1000.0) as usize;
    let tracks = speak(&mut rng, voice, phrases, length_ms);
    set_active_level(
        render(&mut rng, voice, &tracks, samples_of(seconds)),
        level_db,
    )
}

// ---- the rest of the room ----

/// Microphone self-noise and a quiet room: slightly darkened white noise.
fn room_tone(seed: u32, samples: usize, level_db: f64) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut filter = OnePole::new(6000.0);
    let out = (0..samples)
        .map(|_| filter.process(rng.gauss()) as f32)
        .collect();
    set_rms_level(out, level_db)
}

/// A desk fan: low-passed noise with a slow swell, steady over seconds.
fn fan(seed: u32, samples: usize, level_db: f64) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut body = OnePole::new(900.0);
    let mut rumble = OnePole::new(220.0);
    let out = (0..samples)
        .map(|i| {
            let noise = rng.gauss();
            let swell = 1.0 + 0.06 * (2.0 * PI * 0.45 * i as f64 / SAMPLE_RATE).sin();
            ((body.process(noise) + 1.5 * rumble.process(noise)) * swell) as f32
        })
        .collect();
    set_rms_level(out, level_db)
}

/// A transformer's buzz: 100 Hz and its harmonics, nothing at 50 Hz.
fn buzz(samples: usize, level_db: f64) -> Vec<f32> {
    const FUNDAMENTAL: f64 = 100.0;
    const HARMONICS: [f64; 6] = [1.0, 0.5, 0.35, 0.2, 0.15, 0.1];
    let out = (0..samples)
        .map(|i| {
            let mut value = 0.0;
            for (k, harmonic) in HARMONICS.iter().enumerate() {
                let k = k as f64;
                value += harmonic
                    * ((2.0 * PI * FUNDAMENTAL * (k + 1.0) * i as f64) / SAMPLE_RATE + k * 0.7)
                        .sin();
            }
            value as f32
        })
        .collect();
    set_rms_level(out, level_db)
}

/// One key: a press and, 70-130 ms later, a softer release.
fn keystroke(rng: &mut Rng, peak_db: f64) -> Vec<f32> {
    let mut out = vec![0.0f32; samples_of(0.2)];
    let click = |rng: &mut Rng, out: &mut [f32], at: usize, amplitude: f64| {
        let high = (rng.between(2400.0, 4800.0), rng.between(90.0, 220.0));
        let mut high = Resonator::new(high.0, high.1);
        let mid = (rng.between(900.0, 1600.0), rng.between(150.0, 300.0));
        let mut mid = Resonator::new(mid.0, mid.1);
        let mut low = Resonator::new(rng.between(180.0, 360.0), 70.0);
        let mut i = 0;
        while i < 1500 && at + i < out.len() {
            let excitation = if i < 24 {
                rng.gauss() * (1.0 - i as f64 / 24.0)
            } else {
                0.0
            };
            let value = high.process(excitation) * 3.0
                + mid.process(excitation) * 1.5
                + low.process(excitation) * 0.8;
            out[at + i] = (f64::from(out[at + i]) + value * amplitude) as f32;
            i += 1;
        }
    };
    click(rng, &mut out, 0, 1.0);
    let at = js_round(rng.between(70.0, 130.0) * MS) as usize;
    let amplitude = rng.between(0.45, 0.7);
    click(rng, &mut out, at, amplitude);
    let peak = peak_abs(&out);
    let gain = if peak > 0.0 {
        db_to_gain(peak_db) / peak
    } else {
        0.0
    };
    scale(&mut out, gain);
    out
}

/// Typing from `from_ms` to `to_ms`, 4 to 8 keys a second.
fn typing(seed: u32, target: &mut [f32], from_ms: f64, to_ms: f64, peak_db: f64) {
    let mut rng = Rng::new(seed);
    let mut at = from_ms;
    while at < to_ms {
        let peak = peak_db + rng.between(-4.0, 0.0);
        let key = keystroke(&mut rng, peak);
        mix_into(target, &key, js_round(at * MS) as usize);
        at += rng.between(120.0, 260.0);
    }
}

// ---- the catalogue ----

/// The fixtures the suppressor records run, by name, as `buildFixture` makes them.
pub fn build(name: &str) -> Vec<f32> {
    match name {
        "speech" => {
            let phrases = [
                Phrase {
                    gap: 600.0,
                    words: 3,
                },
                Phrase {
                    gap: 300.0,
                    words: 3,
                },
                Phrase {
                    gap: 800.0,
                    words: 3,
                },
            ];
            let voice = speech(101, &LOW_VOICE, &phrases, 6.72, -26.0);
            let room = room_tone(102, voice.len(), -70.0);
            sum(&[&voice, &room])
        }
        "keyboard" => {
            let mut out = room_tone(501, samples_of(2.56), -70.0);
            typing(502, &mut out, 300.0, 2400.0, -10.0);
            out
        }
        "buzz" => {
            let samples = samples_of(3.84);
            let mut hum = buzz(samples, -36.0);
            fade_in(
                &mut hum,
                js_round(800.0 * MS) as usize,
                js_round(60.0 * MS) as usize,
            );
            let room = room_tone(901, samples, -72.0);
            sum(&[&hum, &room])
        }
        "fan-speech" => {
            let phrases = [
                Phrase {
                    gap: 500.0,
                    words: 4,
                },
                Phrase {
                    gap: 1300.0,
                    words: 3,
                },
            ];
            let voice = speech(1001, &LOW_VOICE, &phrases, 5.12, -26.0);
            let mut noise = fan(1002, voice.len(), -40.0);
            fade_in(
                &mut noise,
                js_round(1500.0 * MS) as usize,
                js_round(200.0 * MS) as usize,
            );
            let room = room_tone(1003, voice.len(), -72.0);
            sum(&[&voice, &noise, &room])
        }
        "speech-over-fan" => {
            let phrases = [
                Phrase {
                    gap: 600.0,
                    words: 3,
                },
                Phrase {
                    gap: 500.0,
                    words: 2,
                },
            ];
            let voice = speech(1501, &LOW_VOICE, &phrases, 4.48, -32.0);
            let noise = fan(1502, voice.len(), -40.0);
            let room = room_tone(1503, voice.len(), -72.0);
            sum(&[&voice, &noise, &room])
        }
        "fan" => {
            let samples = samples_of(4.48);
            let noise = fan(1601, samples, -40.0);
            let room = room_tone(1602, samples, -72.0);
            sum(&[&noise, &room])
        }
        "silence" => {
            let mut out = vec![0.0; samples_of(1.92)];
            let room = room_tone(1101, samples_of(0.96), -85.0);
            mix_into(&mut out, &room, samples_of(0.96));
            out
        }
        "clipping" => {
            let first = speech(
                1201,
                &LOW_VOICE,
                &[Phrase {
                    gap: 300.0,
                    words: 3,
                }],
                4.48,
                -26.0,
            );
            let second = speech(
                1202,
                &HIGH_VOICE,
                &[Phrase {
                    gap: 2400.0,
                    words: 2,
                }],
                4.48,
                -8.0,
            );
            let room = room_tone(1203, first.len(), -60.0);
            let mut out = sum(&[&room]);
            let drive = db_to_gain(20.0);
            let over_range = 1.6 / peak_abs(&second).max(1e-9);
            for (i, sample) in out.iter_mut().enumerate() {
                let driven = f64::from(first[i]) * drive;
                *sample = (f64::from(*sample)
                    + driven.clamp(-1.0, 1.0)
                    + f64::from(second[i]) * over_range) as f32;
            }
            out
        }
        _ => panic!("no fixture called {name}"),
    }
}
