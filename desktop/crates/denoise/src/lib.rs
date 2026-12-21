//! The noise suppressors the web client offers besides the browser's own,
//! built from the source the web's binaries are built from (see `build.rs`)
//! and driven the way the web's worklets drive them, so that a frame comes
//! out as it does on the web. So far SpeexDSP's preprocessor.
//!
//! Each takes frames of a fixed size at 48 kHz, floats at full scale 1, and
//! cleans them in place. Framing the stream is the caller's work.

use std::ffi::{c_int, c_void};
use std::ptr::NonNull;

#[repr(C)]
struct SpeexPreprocessState {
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
