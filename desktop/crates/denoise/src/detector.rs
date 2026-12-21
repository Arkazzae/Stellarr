//! The web's speech detector (`web/src/stellarr/lib/voice/capture/detector/`):
//! the adaptive voice activity detector, the pitch test it opens on, the gate
//! with its lookahead, the leveller that learns from vowels, and the readings
//! it posts, driven as its worklet drives them (`processor.ts`).
//!
//! The arithmetic follows the TypeScript step by step, so that a run comes
//! out as the web's capture record (`web/bench/voice/records/capture/`) has
//! it: numbers are f64, a Float32Array store rounds to f32, operations keep
//! their order, and `js_round` is `Math.round`. The tuned constants are the
//! web's, unchanged.
//!
//! Feed it in the web's render quanta of 128 samples: the gate picks its
//! target once per call, as the worklet does once per quantum.

mod gate;
mod leveller;
mod publisher;
mod vad;
mod voicing;

pub use publisher::Post;
pub use vad::{FrameResult, Thresholds};

use gate::Gate;
use leveller::Leveller;
use publisher::Publisher;
use vad::Vad;

/// The sample rate the detector runs at, as the web's audio context does.
pub const SAMPLE_RATE: f64 = 48_000.0;

/// The web's render quantum, which the detector is meant to be fed in.
pub const QUANTUM: usize = 128;

/// `Math.round`: the nearest integer, halves towards plus infinity.
pub fn js_round(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// `clamp` in frame.ts: NaN passes through, and no order is asserted.
fn clamp(value: f64, min: f64, max: f64) -> f64 {
    if value < min {
        min
    } else if value > max {
        max
    } else {
        value
    }
}

/// The detector the web builds: its `processorOptions`, as far as the native
/// capture and the record use them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// The dial's thresholds; none keeps the detector's defaults, as the
    /// detector behind a remote participant's ring does.
    pub thresholds: Option<Thresholds>,
    /// Post levels while nobody speaks, as the local meter does.
    pub publish_silent_levels: bool,
    /// Build the gate, at the web's lookahead and ramps.
    pub gate: bool,
    /// Build the leveller, applied after the gate.
    pub leveller: bool,
}

/// One detector, as one `stellarr-vad` worklet node runs it.
pub struct Detector {
    vad: Vad,
    publisher: Publisher,
    gate: Option<Gate>,
    leveller: Option<Leveller>,
    /// Push to talk's hold on the gate; none while the detector opens it.
    held: Option<bool>,
    alive: bool,
}

impl Detector {
    pub fn new(options: Options) -> Self {
        Self {
            vad: Vad::new(options.thresholds),
            publisher: Publisher::new(options.publish_silent_levels),
            gate: options.gate.then(|| Gate::new(SAMPLE_RATE)),
            leveller: options.leveller.then(|| Leveller::new(SAMPLE_RATE)),
            held: None,
            alive: true,
        }
    }

    /// The `reset` message: everything learnt is forgotten.
    pub fn reset(&mut self) {
        self.vad.reset();
        self.publisher.reset();
        if let Some(gate) = &mut self.gate {
            gate.reset();
        }
        if let Some(leveller) = &mut self.leveller {
            leveller.reset();
        }
    }

    /// The `stop` message: the node goes quiet for good.
    pub fn stop(&mut self) {
        self.alive = false;
    }

    /// Whether `stop` has not come yet.
    pub fn alive(&self) -> bool {
        self.alive
    }

    /// The `config` message: new thresholds, applied in place so the
    /// learnt noise floor stays.
    pub fn configure(&mut self, thresholds: Thresholds) {
        self.vad.configure(thresholds);
    }

    /// The `hold` message: push to talk holds the gate open or shut, or
    /// hands it back to the detector with none.
    pub fn hold(&mut self, open: Option<bool>) {
        self.held = open;
    }

    /// Whether the node is in the audible path: with neither stage it only
    /// listens, and writes no output.
    pub fn shapes(&self) -> bool {
        self.gate.is_some() || self.leveller.is_some()
    }

    /// Whether the gate is built.
    pub fn gates(&self) -> bool {
        self.gate.is_some()
    }

    /// Whether the detector hears speech now, hangover included.
    pub fn speaking(&self) -> bool {
        self.vad.speaking
    }

    /// One render quantum: analyses `input` and, when the node shapes the
    /// sound, writes the gated and levelled samples to `output`, which may
    /// hold a copy of the input. Returns what the node posts for it. A chunk
    /// no longer than an analysis frame completes one frame at most.
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) -> Option<Post> {
        assert!(input.len() <= self.vad.frame_size() && output.len() == input.len());
        if !self.alive {
            return None;
        }
        let Self {
            vad,
            publisher,
            leveller,
            ..
        } = self;
        let mut post = None;
        vad.push(input, |result| {
            if let Some(leveller) = leveller.as_mut() {
                leveller.observe(result);
            }
            if let Some(payload) = publisher.consider(result.speaking, result.level) {
                post = Some(payload);
            }
        });
        if self.shapes() {
            if let Some(gate) = &mut self.gate {
                // `speaking` includes the hangover, so pauses between words
                // stay open; push to talk, when it holds the gate, decides.
                gate.set_open(self.held.unwrap_or(self.vad.speaking));
                gate.process(input, output);
            } else {
                output.copy_from_slice(input);
            }
            if let Some(leveller) = &mut self.leveller {
                leveller.process(output);
            }
        }
        post
    }
}

/// The dial's 0..100 sensitivity as the detector's thresholds
/// (`sensitivityToThresholds`).
pub fn thresholds(sensitivity: f64) -> Thresholds {
    vad::sensitivity_to_thresholds(sensitivity)
}
