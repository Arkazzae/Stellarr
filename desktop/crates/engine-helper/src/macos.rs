//! What macOS takes of the helper beside the engine itself: Chromium's
//! sandbox put around each of the engine's own processes before the engine is
//! loaded there, an application object for the browser process, and the end of
//! that process with the app's.
//!
//! The helper is an application of its own inside the app
//! (`Contents/Frameworks/Stellarr Engine.app`, made by
//! `packaging/engine-pack.mjs`), whose Info.plist keeps it out of the Dock.
//! The engine is the framework inside that. CEF starts its processes from the
//! one executable, as on the other systems: the usual separate applications
//! for renderers and the GPU differ only in the rights a hardened runtime
//! asks for, and this one needs none.

use crate::{browser, cef};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, AnyProtocol};
use objc2::{ClassType, define_class, ffi, msg_send};
use objc2_app_kit::{NSApplication, NSEvent};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
use std::ffi::{c_char, c_int, c_void};
use std::path::Path;
use std::ptr::{NonNull, from_ref, null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};

unsafe extern "C" {
    /// libSystem's question to the kernel, without an operation: whether a
    /// process has a sandbox (1) or none (0).
    fn sandbox_check(pid: c_int, operation: *const c_char, filter: c_int, ...) -> c_int;
}

/// The kernel's word that this process runs in a sandbox.
pub(crate) fn sandboxed() -> bool {
    // SAFETY: a plain question about this process, without an operation.
    unsafe { sandbox_check(libc::getpid(), null(), 0) == 1 }
}

/// What this process is to the engine, as its command line says: `renderer`,
/// or `utility` and the service in it.
fn kind() -> String {
    let given = |name| std::env::args().find_map(|a| Some(a.strip_prefix(name)?.to_owned()));
    let kind = ["--type=", "--utility-sub-type="].map(given);
    kind.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// Chromium's sandbox around this process, until it ends.
pub(crate) struct Sandbox {
    library: libloading::Library,
    context: NonNull<c_void>,
}

impl Sandbox {
    /// Puts the process into the sandbox the browser process chose for it on
    /// its command line, and asks the kernel whether it is in one: a process
    /// that is not does not run, unless the app asked for no sandbox
    /// (`wanted` is false). The engine in `dir` must not be loaded yet.
    pub fn enter(dir: &Path, args: &cef::cef_main_args_t, wanted: bool) -> Result<Self, String> {
        type Enter = unsafe extern "C" fn(c_int, *mut *mut c_char) -> *mut c_void;
        let path = dir.join("Libraries/libcef_sandbox.dylib");
        // SAFETY: the pinned engine's own library, whose function takes the
        // arguments as `main` gets them.
        unsafe {
            let library = libloading::Library::new(&path)
                .map_err(|e| format!("no sandbox in {}: {e}", path.display()))?;
            let enter = library
                .get::<Enter>(b"cef_sandbox_initialize\0")
                .map_err(|e| format!("no sandbox in {}: {e}", path.display()))?;
            let context = NonNull::new(enter(args.argc, args.argv))
                .ok_or("the sandbox did not start for a process of the engine")?;
            let entered = Self { library, context };
            if wanted && !sandboxed() {
                return Err(format!(
                    "a process of the engine has no sandbox: {}",
                    kind()
                ));
            }
            Ok(entered)
        }
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        type Leave = unsafe extern "C" fn(*mut c_void);
        // SAFETY: the context came from this library and is freed once.
        unsafe {
            if let Ok(leave) = self.library.get::<Leave>(b"cef_sandbox_destroy\0") {
                leave(self.context.as_ptr());
            }
        }
    }
}

/// Whether the application is handing out an event, which Chromium asks.
static SENDING: AtomicBool = AtomicBool::new(false);

define_class!(
    // SAFETY: NSApplication may be subclassed; both overridden methods keep
    // its rules, and there is nothing to drop.
    #[unsafe(super(NSApplication))]
    #[name = "StellarrEngineApplication"]
    struct Application;

    impl Application {
        #[unsafe(method(isHandlingSendEvent))]
        fn is_handling_send_event(&self) -> bool {
            SENDING.load(Ordering::Relaxed)
        }

        #[unsafe(method(setHandlingSendEvent:))]
        fn set_handling_send_event(&self, sending: bool) {
            SENDING.store(sending, Ordering::Relaxed);
        }

        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            let outer = SENDING.swap(true, Ordering::Relaxed);
            // SAFETY: the superclass's own method with its own argument.
            let () = unsafe { msg_send![super(self), sendEvent: event] };
            SENDING.store(outer, Ordering::Relaxed);
        }

        /// The person logs out or restarts: the engine closes in order,
        /// where AppKit would end the process under it.
        #[unsafe(method(terminate:))]
        fn terminate(&self, _sender: Option<&AnyObject>) {
            browser::close();
        }
    }
);

/// Makes the process's application object, which Chromium's message loop
/// wants of a class with its own protocol, and has macOS run the process at
/// full speed: it shows no window, and the system slows such programs down.
/// The engine is loaded, on the main thread, and not started yet.
pub(crate) fn application() {
    let class = Application::class();
    match AnyProtocol::get(c"CrAppControlProtocol") {
        // SAFETY: the class has every method of the protocol, and no object
        // of it exists yet.
        Some(protocol) => unsafe {
            ffi::class_addProtocol(from_ref(class).cast_mut(), protocol);
        },
        None => eprintln!("stellarr-engine-helper: the engine has no application protocol"),
    }
    // SAFETY: AppKit's own constructor, called on the main thread.
    let _: Retained<NSApplication> = unsafe { msg_send![class, sharedApplication] };
    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &NSString::from_str("Shows an activity in Stellarr"),
    );
    // It lasts as long as the process.
    std::mem::forget(activity);
}

/// Ends this process as soon as the app's ends, also when the app is killed.
/// The app's stream ends then too, but nobody reads it before the engine
/// runs. False when the app is gone already.
pub(crate) fn follow_app() -> bool {
    // SAFETY: plain system calls on a queue this process makes and keeps,
    // each with one event of ours.
    unsafe {
        let app = libc::getppid();
        let queue = libc::kqueue();
        let end = libc::kevent {
            ident: app as usize,
            filter: libc::EVFILT_PROC,
            flags: libc::EV_ADD | libc::EV_ONESHOT,
            fflags: libc::NOTE_EXIT,
            data: 0,
            udata: null_mut(),
        };
        // Still this process's parent once it is watched: it is the app and
        // no later process with its number.
        if app == 1
            || libc::kevent(queue, &end, 1, null_mut(), 0, null()) != 0
            || libc::getppid() != app
        {
            return false;
        }
        std::thread::spawn(move || {
            let mut event = std::mem::zeroed();
            while libc::kevent(queue, null(), 0, &mut event, 1, null()) != 1 {}
            crate::leave_now()
        });
    }
    true
}
