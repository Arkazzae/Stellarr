//! The noise suppressors the web client offers besides the browser's own:
//! SpeexDSP's preprocessor, RNNoise and GTCRN, built from the source the
//! web's binaries are built from (see `build.rs`) and driven the way the
//! web's worklets drive them, so that a frame comes out as it does on the web.
//!
//! Each takes frames of a fixed size at 48 kHz, floats at full scale 1, and
//! cleans them in place. Framing the stream is the caller's work.
//!
//! [`detector`] is the web's speech detector, gate and leveller, which run
//! after the suppressor.

pub mod detector;

use std::ffi::{c_int, c_void};
use std::ptr::NonNull;
use std::sync::{Mutex, OnceLock, PoisonError};

#[repr(C)]
struct SpeexPreprocessState {
    _private: [u8; 0],
}

#[repr(C)]
struct DenoiseState {
    _private: [u8; 0],
}

#[repr(C)]
struct RnnModel {
    _private: [u8; 0],
}

#[repr(C)]
struct GtcrnState {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn speex_preprocess_state_init(
        frame_size: c_int,
        sampling_rate: c_int,
    ) -> *mut SpeexPreprocessState;
    fn speex_preprocess_state_destroy(state: *mut SpeexPreprocessState);
    fn speex_preprocess_run(state: *mut SpeexPreprocessState, frame: *mut i16) -> c_int;
    fn speex_preprocess_ctl(
        state: *mut SpeexPreprocessState,
        request: c_int,
        value: *mut c_void,
    ) -> c_int;

    fn rnnoise_model_from_buffer(blob: *const c_void, len: c_int) -> *mut RnnModel;
    fn rnnoise_create(model: *mut RnnModel) -> *mut DenoiseState;
    fn rnnoise_destroy(state: *mut DenoiseState);
    fn rnnoise_process_frame(state: *mut DenoiseState, output: *mut f32, input: *const f32) -> f32;

    fn gtcrn_create() -> *mut GtcrnState;
    fn gtcrn_destroy(state: *mut GtcrnState);
    fn gtcrn_process_48k(state: *mut GtcrnState, input: *const f32, output: *mut f32);
}

/// From speex/speex_preprocess.h. The value it reads is an int behind a pointer.
const SPEEX_PREPROCESS_SET_DENOISE: c_int = 0;

/// SpeexDSP's preprocessor with denoise on and every other setting at the
/// library's default, over frames of [`Speex::FRAME`] samples: the web's
/// Speex mode, as `capture/speex/preprocessor.ts` runs it in the worklet.
pub struct Speex {
    state: NonNull<SpeexPreprocessState>,
    frame: [i16; Speex::FRAME],
}

// The state is plain memory that only this value reaches.
unsafe impl Send for Speex {}

impl Speex {
    /// One Web Audio render quantum, the frame the web's worklet hands the
    /// preprocessor: 2.7 ms at 48 kHz, where the library's time constants
    /// assume 20 ms. That is how Speex sounds on the web, so it is kept.
    pub const FRAME: usize = 128;

    pub fn new(sample_rate: u32) -> Self {
        let rate = c_int::try_from(sample_rate).expect("a sample rate in the int range");
        let state =
            NonNull::new(unsafe { speex_preprocess_state_init(Self::FRAME as c_int, rate) })
                .expect("the Speex state is allocated");
        // A new state already denoises; the web's wrapper sets it all the
        // same, and so does this.
        let mut on: i32 = 1;
        unsafe {
            speex_preprocess_ctl(
                state.as_ptr(),
                SPEEX_PREPROCESS_SET_DENOISE,
                (&raw mut on).cast(),
            )
        };
        Self {
            state,
            frame: [0; Self::FRAME],
        }
    }

    /// Cleans one frame in place. Each sample crosses to int16 and back as
    /// the web's wrapper moves it: times 32767, clamped to the int16 range,
    /// truncated towards zero, and divided by 32767 on the way out.
    pub fn process(&mut self, frame: &mut [f32; Self::FRAME]) {
        for (to, &from) in self.frame.iter_mut().zip(frame.iter()) {
            // `as` saturates at the int16 range and truncates, which is the
            // web's clamp and its Int16Array store; NaN, which the web would
            // store as 0, becomes 0 here too.
            *to = (f64::from(from) * 32767.0) as i16;
        }
        unsafe { speex_preprocess_run(self.state.as_ptr(), self.frame.as_mut_ptr()) };
        for (to, &from) in frame.iter_mut().zip(self.frame.iter()) {
            *to = (f64::from(from) / 32767.0) as f32;
        }
    }
}

impl Drop for Speex {
    fn drop(&mut self) {
        unsafe { speex_preprocess_state_destroy(self.state.as_ptr()) };
    }
}

/// RNNoise's weights, as `tools/bake-denoise.mjs` writes them from the
/// model the web's binary compiles in. The library reads its arrays in place,
/// as floats and ints, so the blob is kept aligned.
#[repr(C, align(64))]
struct Aligned<T: ?Sized>(T);

static WEIGHTS: &Aligned<[u8]> = &Aligned(*include_bytes!("../upstream/rnnoise/model/weights.bin"));

/// The model, made once over the weights and kept for the life of the
/// program: every state points into the weights, and the library's
/// `rnnoise_model_free` must not be called on a model made from a buffer.
struct Model(NonNull<RnnModel>);

// Read only, by `rnnoise_create`, after it is made.
unsafe impl Send for Model {}
unsafe impl Sync for Model {}

fn model() -> *mut RnnModel {
    static MODEL: OnceLock<Model> = OnceLock::new();
    MODEL
        .get_or_init(|| {
            let len = c_int::try_from(WEIGHTS.0.len()).expect("the weights fit an int");
            let model = unsafe { rnnoise_model_from_buffer(WEIGHTS.0.as_ptr().cast(), len) };
            Model(NonNull::new(model).expect("the RNNoise model is allocated"))
        })
        .0
        .as_ptr()
}

/// Xiph's RNNoise over frames of [`Rnnoise::FRAME`] samples: the web's
/// RNNoise mode, as `capture/rnnoise/denoiser.ts` runs it.
///
/// The library gives back the frame it was handed two frames earlier, so
/// the output is `2 * FRAME` samples late.
pub struct Rnnoise {
    state: NonNull<DenoiseState>,
    frame: [f32; Rnnoise::FRAME],
}

// The state is plain memory that only this value reaches; the weights it
// points into are never written.
unsafe impl Send for Rnnoise {}

impl Rnnoise {
    /// The library's frame: 10 ms at 48 kHz, the only rate it is built for.
    pub const FRAME: usize = 480;

    pub fn new() -> Self {
        let state = NonNull::new(unsafe { rnnoise_create(model()) })
            .expect("the RNNoise state is made from the weights");
        Self {
            state,
            frame: [0.0; Self::FRAME],
        }
    }

    /// Cleans one frame in place and returns the network's voice
    /// probability for it. The library works in the int16 range: samples go
    /// in times 32768, clamped to that range as the web's wrapper clamps
    /// them, and come back divided by 32768.
    pub fn process(&mut self, frame: &mut [f32; Self::FRAME]) -> f32 {
        for (to, &from) in self.frame.iter_mut().zip(frame.iter()) {
            // Exact: a power of two. NaN passes through, as on the web.
            *to = (from * 32768.0).clamp(-32768.0, 32767.0);
        }
        let ptr = self.frame.as_mut_ptr();
        let probability = unsafe { rnnoise_process_frame(self.state.as_ptr(), ptr, ptr) };
        for (to, &from) in frame.iter_mut().zip(self.frame.iter()) {
            *to = from / 32768.0;
        }
        probability
    }
}

impl Default for Rnnoise {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Rnnoise {
    fn drop(&mut self) {
        unsafe { rnnoise_destroy(self.state.as_ptr()) };
    }
}

/// The network's C holds its intermediate tensors in static arrays, one set
/// for the whole program, where the web gives every worklet a module of its
/// own. Each [`Gtcrn`] keeps its own caches and buffers; this lets one
/// network run at a time.
static NETWORK: Mutex<()> = Mutex::new(());

/// GTCRN over frames of [`Gtcrn::FRAME`] samples: the web's GTCRN mode, as
/// its published worklet runs gtcrn.wasm. A frame is resampled 3:1 to
/// 16 kHz, cleaned by the network as one 256-sample hop of its STFT and
/// resampled back, so nothing above 8 kHz comes through, as on the web.
///
/// The output is one frame late, the STFT's overlap, plus the resamplers'
/// filters.
pub struct Gtcrn {
    state: NonNull<GtcrnState>,
    output: [f32; Gtcrn::FRAME],
}

// The state is plain memory that only this value reaches; the network's
// shared scratch is behind `NETWORK`.
unsafe impl Send for Gtcrn {}

impl Gtcrn {
    /// 16 ms at 48 kHz, the frame the web's worklet hands the library.
    pub const FRAME: usize = 768;

    pub fn new() -> Self {
        let state = NonNull::new(unsafe { gtcrn_create() }).expect("the GTCRN state is allocated");
        Self {
            state,
            output: [0.0; Self::FRAME],
        }
    }

    /// Cleans one frame in place. The samples go in as they are, neither
    /// scaled nor clamped, as the worklet copies them into the binary.
    pub fn process(&mut self, frame: &mut [f32; Self::FRAME]) {
        let _network = NETWORK.lock().unwrap_or_else(PoisonError::into_inner);
        unsafe {
            gtcrn_process_48k(
                self.state.as_ptr(),
                frame.as_ptr(),
                self.output.as_mut_ptr(),
            )
        };
        *frame = self.output;
    }
}

impl Default for Gtcrn {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Gtcrn {
    fn drop(&mut self) {
        unsafe { gtcrn_destroy(self.state.as_ptr()) };
    }
}
