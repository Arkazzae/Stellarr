//! libpulse.so.0, the client library of PulseAudio, which PipeWire's sound
//! server answers as well. It is loaded when sound is first needed and never
//! linked, so the app starts on a system without it. Only what the app uses
//! is declared here, as in the library's own headers, whose layout has stood
//! since version 0.9.
// Fields nobody reads hold the others in their places.
#![allow(dead_code)]
use libloading::Library as Loaded;
use std::{
    ffi::{c_char, c_int, c_void},
    sync::OnceLock,
};

pub enum Mainloop {}
pub enum Api {}
pub enum Context {}
pub enum Stream {}
pub enum Operation {}
pub enum Properties {}

/// `pa_sample_spec`.
#[repr(C)]
pub struct Spec {
    pub format: c_int,
    pub rate: u32,
    pub channels: u8,
}
/// `PA_SAMPLE_FLOAT32NE`.
pub const FLOAT: c_int = if cfg!(target_endian = "little") { 5 } else { 6 };

/// `pa_buffer_attr`, in bytes.
#[repr(C)]
pub struct Buffer {
    pub maxlength: u32,
    pub tlength: u32,
    pub prebuf: u32,
    pub minreq: u32,
    pub fragsize: u32,
}
/// Leaves a number, or a device's index, to nobody.
pub const NONE: u32 = u32::MAX;

/// `pa_sink_port_info` and `pa_source_port_info` as far as they are read.
/// They are handed out by pointer alone, so what newer versions add after
/// these fields changes nothing.
#[repr(C)]
pub struct Port {
    pub name: *const c_char,
    pub description: *const c_char,
    pub priority: u32,
    pub available: c_int,
}
/// `PA_PORT_AVAILABLE_NO`: the system knows that nothing is plugged in.
pub const EMPTY: c_int = 1;

/// `pa_channel_map` and `pa_cvolume`: a count of channels and 32 numbers.
#[repr(C)]
pub struct PerChannel {
    pub channels: u8,
    pub values: [u32; 32],
}
/// `pa_sink_info` and `pa_source_info`, which have the same fields.
#[repr(C)]
pub struct Node {
    pub name: *const c_char,
    pub index: u32,
    pub description: *const c_char,
    pub spec: Spec,
    pub map: PerChannel,
    pub module: u32,
    pub volume: PerChannel,
    pub mute: c_int,
    /// A sink's monitor source, or the sink a source is the monitor of.
    pub monitor: u32,
    pub monitor_name: *const c_char,
    pub latency: u64,
    pub driver: *const c_char,
    pub flags: c_int,
    pub properties: *mut Properties,
    pub configured_latency: u64,
    pub base_volume: u32,
    pub state: c_int,
    pub volume_steps: u32,
    pub card: u32,
    pub ports_count: u32,
    pub ports: *const *const Port,
    pub active_port: *const Port,
}
/// `pa_server_info` up to what is read of it.
#[repr(C)]
pub struct Told {
    pub user: *const c_char,
    pub host: *const c_char,
    pub version: *const c_char,
    pub name: *const c_char,
    pub spec: Spec,
    pub sink: *const c_char,
    pub source: *const c_char,
}

/// `pa_context_state_t`.
pub const CONTEXT_READY: c_int = 4;
pub const CONTEXT_FAILED: c_int = 5;
/// `pa_stream_state_t`.
pub const STREAM_CREATING: c_int = 1;
pub const STREAM_READY: c_int = 2;
pub const STREAM_FAILED: c_int = 3;
/// `pa_operation_state_t`.
pub const RUNNING: c_int = 0;
pub const DONE: c_int = 1;
/// `PA_CONTEXT_NOAUTOSPAWN`: an app never starts a second server beside one
/// that is only on its way back.
pub const NO_SPAWN: c_int = 1;
/// `PA_SUBSCRIPTION_MASK_SINK | PA_SUBSCRIPTION_MASK_SOURCE`.
pub const DEVICES: c_int = 3;
/// `PA_STREAM_INTERPOLATE_TIMING | PA_STREAM_AUTO_TIMING_UPDATE`: how long a
/// sample still takes is known without asking the server.
pub const TIMED: c_int = 1 << 1 | 1 << 3;
/// `PA_STREAM_ADJUST_LATENCY`: the buffer asked for is all there is, the
/// device's own included.
pub const WHOLE_LATENCY: c_int = 1 << 13;

pub type OnNode = unsafe extern "C" fn(*mut Context, *const Node, c_int, *mut c_void);
pub type OnTold = unsafe extern "C" fn(*mut Context, *const Told, *mut c_void);
pub type OnChange = unsafe extern "C" fn(*mut Context, c_int, u32, *mut c_void);
pub type OnState = unsafe extern "C" fn(*mut Stream, *mut c_void);
pub type OnDone = unsafe extern "C" fn(*mut Stream, c_int, *mut c_void);
pub type OnBytes = unsafe extern "C" fn(*mut Stream, usize, *mut c_void);

macro_rules! functions {
    ($($name:ident($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        pub struct Library {
            $(pub $name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
            _loaded: Loaded,
        }
        impl Library {
            /// SAFETY: the signatures below are the library's own.
            unsafe fn load() -> Option<Self> {
                // SAFETY: opening it runs no more than its own set-up.
                let loaded = unsafe { Loaded::new("libpulse.so.0") }.ok()?;
                Some(Self {
                    $($name: {
                        let symbol = concat!("pa_", stringify!($name), "\0");
                        // SAFETY: as above. The library is kept beside them.
                        *unsafe { loaded.get(symbol.as_bytes()) }.ok()?
                    },)*
                    _loaded: loaded,
                })
            }
        }
    };
}
functions! {
    mainloop_new() -> *mut Mainloop;
    mainloop_get_api(*mut Mainloop) -> *const Api;
    mainloop_prepare(*mut Mainloop, c_int) -> c_int;
    mainloop_poll(*mut Mainloop) -> c_int;
    mainloop_dispatch(*mut Mainloop) -> c_int;
    mainloop_wakeup(*mut Mainloop);

    proplist_new() -> *mut Properties;
    proplist_free(*mut Properties);
    proplist_sets(*mut Properties, *const c_char, *const c_char) -> c_int;

    context_new_with_proplist(*const Api, *const c_char, *const Properties) -> *mut Context;
    context_connect(*mut Context, *const c_char, c_int, *const c_void) -> c_int;
    context_disconnect(*mut Context);
    context_unref(*mut Context);
    context_get_state(*const Context) -> c_int;
    context_errno(*const Context) -> c_int;
    context_set_subscribe_callback(*mut Context, Option<OnChange>, *mut c_void);
    context_subscribe(*mut Context, c_int, *const c_void, *mut c_void) -> *mut Operation;
    context_get_sink_info_list(*mut Context, Option<OnNode>, *mut c_void) -> *mut Operation;
    context_get_source_info_list(*mut Context, Option<OnNode>, *mut c_void) -> *mut Operation;
    context_get_server_info(*mut Context, Option<OnTold>, *mut c_void) -> *mut Operation;

    operation_get_state(*const Operation) -> c_int;
    operation_cancel(*mut Operation);
    operation_unref(*mut Operation);

    stream_new(*mut Context, *const c_char, *const Spec, *const PerChannel) -> *mut Stream;
    stream_unref(*mut Stream);
    stream_get_state(*const Stream) -> c_int;
    stream_set_state_callback(*mut Stream, Option<OnState>, *mut c_void);
    stream_set_write_callback(*mut Stream, Option<OnBytes>, *mut c_void);
    stream_set_read_callback(*mut Stream, Option<OnBytes>, *mut c_void);
    stream_set_underflow_callback(*mut Stream, Option<OnState>, *mut c_void);
    stream_set_buffer_attr(*mut Stream, *const Buffer, Option<OnDone>, *mut c_void) -> *mut Operation;
    stream_connect_playback(*mut Stream, *const c_char, *const Buffer, c_int, *const PerChannel, *mut Stream) -> c_int;
    stream_connect_record(*mut Stream, *const c_char, *const Buffer, c_int) -> c_int;
    stream_set_name(*mut Stream, *const c_char, Option<OnDone>, *mut c_void) -> *mut Operation;
    stream_disconnect(*mut Stream) -> c_int;
    stream_begin_write(*mut Stream, *mut *mut c_void, *mut usize) -> c_int;
    stream_cancel_write(*mut Stream) -> c_int;
    stream_write(*mut Stream, *const c_void, usize, *const c_void, i64, c_int) -> c_int;
    stream_peek(*mut Stream, *mut *const c_void, *mut usize) -> c_int;
    stream_drop(*mut Stream) -> c_int;
    stream_get_latency(*mut Stream, *mut u64, *mut c_int) -> c_int;
}

/// The library, looked for once; none where the system has none.
pub fn library() -> Option<&'static Library> {
    static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
    LIBRARY
        // SAFETY: the declarations above follow the library's headers.
        .get_or_init(|| unsafe { Library::load() })
        .as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    /// Where the headers' own structures have these fields on a 64-bit
    /// system, as `offsetof` gives them.
    #[test]
    #[cfg(target_pointer_width = "64")]
    fn the_structures_are_laid_out_as_the_headers_lay_them_out() {
        let node = [
            offset_of!(Node, description),
            offset_of!(Node, spec),
            offset_of!(Node, monitor),
            offset_of!(Node, ports_count),
            offset_of!(Node, ports),
            offset_of!(Node, active_port),
        ];
        assert_eq!(node, [16, 24, 308, 376, 384, 392]);
        assert_eq!(offset_of!(Port, available), 20);
        assert_eq!(offset_of!(Told, sink), 48);
        assert_eq!(offset_of!(Told, source), 56);
    }
}
