//! Our own bindings to CEF's C API: the generated declarations for this
//! platform, the library they are resolved from at run time, and the few
//! helpers every caller needs (strings, references, objects we implement).

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
#[allow(
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    dead_code,
    unsafe_op_in_unsafe_fn,
    clippy::all,
    clippy::pedantic
)]
mod sys;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
#[allow(
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    dead_code,
    unsafe_op_in_unsafe_fn,
    clippy::all,
    clippy::pedantic
)]
mod sys;
#[cfg(windows)]
#[path = "windows.rs"]
#[allow(
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    dead_code,
    unsafe_op_in_unsafe_fn,
    clippy::all,
    clippy::pedantic
)]
mod sys;

use std::ffi::{CStr, c_int};
use std::path::Path;
use std::ptr::NonNull;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering, fence};
pub use sys::*;

#[cfg(target_os = "linux")]
const LIBRARY: &str = "libcef.so";
#[cfg(target_os = "macos")]
const LIBRARY: &str = "Chromium Embedded Framework";
#[cfg(windows)]
const LIBRARY: &str = "libcef.dll";

static LIB: OnceLock<Library> = OnceLock::new();

/// The loaded engine. Only valid after [`load`] succeeded.
pub fn lib() -> &'static Library {
    LIB.get().expect("the engine library is loaded first")
}

/// Loads libcef from the engine folder, resolves every function the helper
/// uses and configures the API version, which must be the first call into
/// the library in every process. A library whose API hash differs from the
/// one these bindings were generated for is refused.
pub fn load(dir: &Path) -> Result<&'static Library, String> {
    let path = dir.join(LIBRARY);
    // SAFETY: loading a library runs its initialisers; libcef is the engine
    // we pinned, and its exports are checked below before any other call.
    let library = unsafe { open(&path, dir) }.map_err(|e| {
        format!(
            "The activity engine could not be loaded from {}: {e}",
            path.display()
        )
    })?;
    // SAFETY: cef_api_hash takes plain integers and returns a static string.
    let hash = unsafe { CStr::from_ptr((library.cef_api_hash)(API_VERSION, 0)) };
    let hash = hash.to_string_lossy();
    if hash != API_HASH {
        // SAFETY: cef_version_info takes an index and returns a number.
        let version: Vec<String> = (0..4)
            .map(|i| unsafe { (library.cef_version_info)(i) }.to_string())
            .collect();
        return Err(format!(
            "The activity engine in {} is CEF {} with API hash {hash}; this helper was built for CEF {CEF_VERSION} (API {API_VERSION}, hash {API_HASH}). Install the matching engine pack.",
            dir.display(),
            version.join(".")
        ));
    }
    Ok(LIB.get_or_init(|| library))
}

/// Opens libcef at `path` in the engine folder `dir`.
///
/// # Safety
/// Loading a library runs its initialisers.
#[cfg(not(windows))]
unsafe fn open(path: &Path, _dir: &Path) -> Result<Library, libloading::Error> {
    // SAFETY: forwarded from the caller.
    unsafe { Library::new(path) }
}

/// Opens libcef at `path` in the engine folder `dir`. On Windows the DLLs
/// libcef needs (chrome_elf.dll, the graphics ones) sit beside it in the
/// engine folder, not beside the helper, and Windows looks for a library's
/// DLLs beside the executable: the engine folder joins the search, for
/// libcef's own imports and for what it loads later.
///
/// # Safety
/// Loading a library runs its initialisers.
#[cfg(windows)]
unsafe fn open(path: &Path, dir: &Path) -> Result<Library, libloading::Error> {
    use libloading::os::windows::{LOAD_WITH_ALTERED_SEARCH_PATH, Library as Raw};
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: a NUL-terminated path, copied by the call; only this process's
    // DLL search changes, and the helper loads nothing else from elsewhere.
    unsafe { windows_sys::Win32::System::LibraryLoader::SetDllDirectoryW(wide.as_ptr()) };
    // SAFETY: forwarded from the caller; the path is absolute, as the
    // altered search needs.
    let raw = unsafe { Raw::load_with_flags(path, LOAD_WITH_ALTERED_SEARCH_PATH) }?;
    // SAFETY: the library is libcef, which the bindings describe.
    unsafe { Library::from_library(raw) }
}

/// A UTF-16 string we own, lent to CEF as a `cef_string_t` it copies.
pub struct Text(Vec<u16>);

impl Text {
    pub fn new(value: &str) -> Self {
        Self(value.encode_utf16().collect())
    }
    /// Valid while `self` lives and is not changed.
    pub fn cef(&self) -> cef_string_t {
        cef_string_t {
            str_: self.0.as_ptr().cast_mut(),
            length: self.0.len(),
            dtor: None,
        }
    }
}

/// Reads a string CEF lent us.
///
/// # Safety
/// `value` is null or points to a valid `cef_string_t`.
pub unsafe fn read(value: *const cef_string_t) -> String {
    // SAFETY: by the caller's promise.
    let Some(value) = (unsafe { value.as_ref() }) else {
        return String::new();
    };
    if value.str_.is_null() {
        return String::new();
    }
    // SAFETY: CEF strings hold `length` UTF-16 units at `str_`.
    let units = unsafe { std::slice::from_raw_parts(value.str_, value.length) };
    String::from_utf16_lossy(units)
}

/// Reads and frees a string CEF handed over.
///
/// # Safety
/// `value` is null or a `cef_string_userfree_t` nobody else frees.
pub unsafe fn take(value: cef_string_userfree_t) -> String {
    if value.is_null() {
        return String::new();
    }
    // SAFETY: by the caller's promise; freed exactly once here.
    unsafe {
        let text = read(value);
        (lib().cef_string_userfree_utf16_free)(value);
        text
    }
}

/// Every CEF object starts with its reference counting functions.
///
/// # Safety
/// Implementors are `repr(C)` CEF structs whose first field is
/// `cef_base_ref_counted_t`.
pub unsafe trait Counted {}

macro_rules! counted {
    ($($t:ty),* $(,)?) => { $(unsafe impl Counted for $t {})* };
}
counted!(
    cef_app_t,
    cef_audio_handler_t,
    cef_before_download_callback_t,
    cef_browser_host_t,
    cef_browser_process_handler_t,
    cef_browser_t,
    cef_callback_t,
    cef_client_t,
    cef_command_line_t,
    cef_context_menu_handler_t,
    cef_cookie_manager_t,
    cef_dialog_handler_t,
    cef_display_handler_t,
    cef_download_handler_t,
    cef_download_item_callback_t,
    cef_download_item_t,
    cef_drag_data_t,
    cef_drag_handler_t,
    cef_file_dialog_callback_t,
    cef_focus_handler_t,
    cef_frame_t,
    cef_jsdialog_callback_t,
    cef_jsdialog_handler_t,
    cef_life_span_handler_t,
    cef_load_handler_t,
    cef_media_access_callback_t,
    cef_menu_model_t,
    cef_permission_handler_t,
    cef_permission_prompt_callback_t,
    cef_post_data_element_t,
    cef_post_data_t,
    cef_render_handler_t,
    cef_request_context_handler_t,
    cef_request_context_t,
    cef_request_handler_t,
    cef_request_t,
    cef_resource_handler_t,
    cef_resource_read_callback_t,
    cef_resource_request_handler_t,
    cef_resource_skip_callback_t,
    cef_response_t,
    cef_scheme_handler_factory_t,
    cef_set_cookie_callback_t,
    cef_task_t,
    cef_context_menu_params_t,
    cef_sslinfo_t,
);

fn base<C: Counted>(this: *mut C) -> *mut cef_base_ref_counted_t {
    this.cast()
}

/// One reference to a CEF object, released on drop.
pub struct Ref<C: Counted>(NonNull<C>);

// SAFETY: CEF objects are reference counted atomically and may be held on
// any thread; which thread may call a method is each method's own rule.
unsafe impl<C: Counted> Send for Ref<C> {}
unsafe impl<C: Counted> Sync for Ref<C> {}

impl<C: Counted> Ref<C> {
    /// Takes over a reference CEF handed us (an argument or a return value).
    ///
    /// # Safety
    /// `this` is null or a live object whose reference is ours to release.
    pub unsafe fn adopt(this: *mut C) -> Option<Self> {
        NonNull::new(this).map(Self)
    }
    /// Adds a reference of our own to an object somebody else keeps.
    ///
    /// # Safety
    /// `this` is null or a live object.
    pub unsafe fn share(this: *mut C) -> Option<Self> {
        let this = NonNull::new(this)?;
        // SAFETY: a live object's add_ref.
        unsafe {
            if let Some(add) = (*base(this.as_ptr())).add_ref {
                add(base(this.as_ptr()));
            }
        }
        Some(Self(this))
    }
    pub fn ptr(&self) -> *mut C {
        self.0.as_ptr()
    }
    /// Hands our reference to a CEF call that takes it.
    pub fn into_raw(self) -> *mut C {
        let ptr = self.0.as_ptr();
        std::mem::forget(self);
        ptr
    }
}

impl<C: Counted> Clone for Ref<C> {
    fn clone(&self) -> Self {
        // SAFETY: self holds a reference, so the object lives.
        unsafe { Self::share(self.ptr()) }.expect("non-null")
    }
}

impl<C: Counted> Drop for Ref<C> {
    fn drop(&mut self) {
        // SAFETY: we hold this reference.
        unsafe {
            if let Some(release) = (*base(self.ptr())).release {
                release(base(self.ptr()));
            }
        }
    }
}

/// Calls a method of a CEF object: `call!(ptr.method(args))`.
macro_rules! call {
    ($this:ident . $method:ident ( $($arg:expr),* $(,)? )) => {{
        let this = $this;
        ((*this).$method.expect(concat!("CEF method ", stringify!($method))))(this, $($arg),*)
    }};
}
pub(crate) use call;

/// An object we implement: the CEF struct of function pointers, our
/// reference count and our data, in one allocation CEF knows by its first
/// field.
#[repr(C)]
pub struct Object<C, T> {
    cef: C,
    refs: AtomicUsize,
    data: T,
}

unsafe extern "C" fn add_ref<C, T>(this: *mut cef_base_ref_counted_t) {
    // SAFETY: CEF passes back the pointer we gave it, the start of an Object.
    unsafe {
        (*this.cast::<Object<C, T>>())
            .refs
            .fetch_add(1, Ordering::Relaxed)
    };
}

unsafe extern "C" fn release<C, T>(this: *mut cef_base_ref_counted_t) -> c_int {
    let object = this.cast::<Object<C, T>>();
    // SAFETY: as in add_ref; the last release frees the allocation.
    unsafe {
        if (*object).refs.fetch_sub(1, Ordering::Release) == 1 {
            fence(Ordering::Acquire);
            drop(Box::from_raw(object));
            1
        } else {
            0
        }
    }
}

unsafe extern "C" fn has_one_ref<C, T>(this: *mut cef_base_ref_counted_t) -> c_int {
    // SAFETY: as in add_ref.
    unsafe { ((*this.cast::<Object<C, T>>()).refs.load(Ordering::Acquire) == 1) as c_int }
}

unsafe extern "C" fn has_at_least_one_ref<C, T>(this: *mut cef_base_ref_counted_t) -> c_int {
    // SAFETY: as in add_ref.
    unsafe { ((*this.cast::<Object<C, T>>()).refs.load(Ordering::Acquire) >= 1) as c_int }
}

impl<C: Counted, T: Send + Sync> Object<C, T> {
    /// Makes an object from its filled function table; one reference is ours.
    pub fn create(mut cef: C, data: T) -> Ref<C> {
        // SAFETY: C is a CEF struct whose first field is the base (Counted).
        let b = unsafe { &mut *base(&mut cef) };
        b.size = std::mem::size_of::<C>();
        b.add_ref = Some(add_ref::<C, T>);
        b.release = Some(release::<C, T>);
        b.has_one_ref = Some(has_one_ref::<C, T>);
        b.has_at_least_one_ref = Some(has_at_least_one_ref::<C, T>);
        let object = Box::into_raw(Box::new(Object {
            cef,
            refs: AtomicUsize::new(1),
            data,
        }));
        // SAFETY: just allocated, so non-null; our one reference.
        unsafe { Ref::adopt(object.cast::<C>()) }.expect("allocated")
    }

    /// Our data behind a `self_` pointer CEF passes to a callback.
    ///
    /// # Safety
    /// `this` is an object made by `create` with the same `C` and `T`.
    pub unsafe fn data<'a>(this: *mut C) -> &'a T {
        // SAFETY: by the caller's promise.
        unsafe { &(*this.cast::<Object<C, T>>()).data }
    }
}

/// A zeroed CEF struct: every field is a number, a pointer or an empty
/// function slot, for which all-zero bytes are valid.
pub fn zeroed<C>() -> C {
    // SAFETY: only used with plain C structs from the bindings.
    unsafe { std::mem::zeroed() }
}
