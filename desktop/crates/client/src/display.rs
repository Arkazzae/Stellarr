//! The refreshes of a window's display and what it makes of the window's
//! frames, on macOS.
use block2::RcBlock;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, class, define_class, ffi, msg_send,
    rc::Retained,
    runtime::{AnyObject, Imp, NSObject, NSObjectProtocol, Sel},
    sel,
};
use objc2_app_kit::{
    NSApplication, NSView, NSWindow, NSWindowCollectionBehavior, NSWindowOcclusionState,
};
use objc2_foundation::{NSArray, NSProcessInfo, NSRunLoop, NSRunLoopCommonModes};
use std::{
    ptr::NonNull,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// The view at the address `at`, if a window of the app shows it.
fn view(at: usize) -> Option<Retained<NSView>> {
    let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
    let mut views = app.windows().into_iter().filter_map(|w| w.contentView());
    views.find(|view| Retained::as_ptr(view).addr() == at)
}

fn window(at: usize) -> Option<Retained<NSWindow>> {
    view(at)?.window()
}

/// Whether the system shows any of the window whose view is at the address
/// `at`, whether that has the keyboard, and whether the app is the active one.
pub fn stands(at: usize) -> Option<[bool; 3]> {
    let window = window(at)?;
    let shown = window.occlusionState();
    Some([
        shown.contains(NSWindowOcclusionState::Visible),
        window.isKeyWindow(),
        NSApplication::sharedApplication(window.mtm()).isActive(),
    ])
}

/// Brings that window to the front on whichever space is shown, over another
/// app's full screen too, also when the app was started from a shell, which
/// macOS does not let to the front by itself. For a measurement: the app
/// leaves the Dock for it.
pub fn raise(at: usize) {
    let Some(window) = window(at) else { return };
    let app = NSApplication::sharedApplication(window.mtm());
    /// `NSApplicationActivationPolicyAccessory`, whose windows may stand over
    /// another app's full screen.
    const ACCESSORY: isize = 1;
    // SAFETY: the method takes that number and tells whether it did.
    let _: bool = unsafe { msg_send![&*app, setActivationPolicy: ACCESSORY] };
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    window.orderFrontRegardless();
    // SAFETY: as winit does when the app starts.
    let _: () = unsafe { msg_send![&*app, activateIgnoringOtherApps: true] };
    window.makeKeyWindow();
}

/// Asks for the calling thread to be woken when it said, and not up to tens
/// of milliseconds later together with others to save power.
pub fn prompt() {
    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(class: u32, less: i32) -> i32;
    }
    const USER_INTERACTIVE: u32 = 0x21;
    // SAFETY: a function of the system's C library with that signature.
    unsafe { pthread_set_qos_class_self_np(USER_INTERACTIVE, 0) };
}

/// One moment on both clocks: the display's counts the seconds the computer
/// has been awake, as `Instant` does.
struct Clock(Instant, f64);
impl Clock {
    fn now() -> Self {
        Self(Instant::now(), NSProcessInfo::processInfo().systemUptime())
    }
    fn at(&self, seconds: f64) -> Instant {
        let ahead = seconds - self.1;
        let by = Duration::try_from_secs_f64(ahead.abs()).unwrap_or_default();
        let at = if ahead < 0. {
            self.0.checked_sub(by)
        } else {
            self.0.checked_add(by)
        };
        at.unwrap_or(self.0)
    }
}

struct Heard {
    clock: Clock,
    told: Box<dyn Fn(Instant)>,
}

define_class!(
    // SAFETY: NSObject asks nothing of a subclass, and this one has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "StellarrDisplayBeat"]
    #[ivars = Heard]
    struct Hearer;

    // SAFETY: NSObjectProtocol asks for nothing.
    unsafe impl NSObjectProtocol for Hearer {}

    impl Hearer {
        // SAFETY: a display link calls its target with itself.
        #[unsafe(method(refreshed:))]
        fn refreshed(&self, link: &AnyObject) {
            // SAFETY: a CADisplayLink says when the refresh was.
            let at: f64 = unsafe { msg_send![link, timestamp] };
            let heard = self.ivars();
            (heard.told)(heard.clock.at(at));
        }
    }
);

/// Tells each refresh of the display a window is on, also once it is on
/// another. It rests until it is asked to run, and while nobody can see the
/// window.
pub struct Link(Retained<AnyObject>);

impl Link {
    /// For the window whose view is at the address `at`: `told` hears on the
    /// main thread when the refresh was. None before macOS 14.
    pub fn new(at: usize, told: impl Fn(Instant) + 'static) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let view = view(at)?;
        if !view.respondsToSelector(sel!(displayLinkWithTarget:selector:)) {
            return None;
        }
        let hearer = Hearer::alloc(main).set_ivars(Heard {
            clock: Clock::now(),
            told: Box::new(told),
        });
        // SAFETY: NSObject's `init`, on the main thread as the class asks.
        let hearer: Retained<Hearer> = unsafe { msg_send![super(hearer), init] };
        // SAFETY: the target has that method, and the link keeps it. A link
        // is paused and taken into a run loop on the thread of that loop.
        unsafe {
            let link: Retained<AnyObject> = msg_send![
                &*view,
                displayLinkWithTarget: &*hearer,
                selector: sel!(refreshed:),
            ];
            let _: () = msg_send![&*link, setPaused: true];
            let _: () = msg_send![
                &*link,
                addToRunLoop: &*NSRunLoop::mainRunLoop(),
                forMode: NSRunLoopCommonModes,
            ];
            Some(Self(link))
        }
    }

    pub fn run(&self, on: bool) {
        // SAFETY: as above; the link stays on its thread, being no Send.
        unsafe { msg_send![&*self.0, setPaused: !on] }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // SAFETY: takes it out of the run loop, which lets go of it and of
        // its target.
        unsafe { msg_send![&*self.0, invalidate] }
    }
}

/// When the frames of one window came up on the display, for a measurement:
/// each by its number, and None for one that never did.
pub struct Shown(mpsc::Receiver<(u64, Option<Instant>)>);

struct Told {
    clock: Clock,
    /// How many frames the window has asked for.
    asked: AtomicU64,
    tell: Mutex<mpsc::Sender<(u64, Option<Instant>)>>,
}
static TOLD: OnceLock<Told> = OnceLock::new();

/// `nextDrawable`, asking of every frame to be told when it was shown.
extern "C-unwind" fn next_drawable(layer: &AnyObject, _: Sel) -> *mut AnyObject {
    // SAFETY: the method of the class this one is added below; it gives a
    // drawable or nil, for the caller to keep.
    let drawable: *mut AnyObject =
        unsafe { msg_send![super(layer, class!(CAMetalLayer)), nextDrawable] };
    if let Some(told) = TOLD.get().filter(|_| !drawable.is_null()) {
        let number = told.asked.fetch_add(1, Ordering::Relaxed) + 1;
        let handler = RcBlock::new(move |drawable: NonNull<AnyObject>| {
            // SAFETY: the block is given the drawable it was added to.
            let at: f64 = unsafe { msg_send![drawable.as_ptr(), presentedTime] };
            if let Ok(tell) = told.tell.lock() {
                let _ = tell.send((number, (at > 0.).then(|| told.clock.at(at))));
            }
        });
        // SAFETY: a drawable takes such a block until it is presented, and
        // copies it.
        unsafe { msg_send![drawable, addPresentedHandler: &*handler] }
    }
    drawable
}

impl Shown {
    /// Follows the window whose view is at the address `at`, once it has a
    /// surface to draw on; one window for as long as the app runs.
    pub fn follow(at: usize) -> Option<Self> {
        let view = view(at)?;
        // SAFETY: a view's layer and that one's sublayers, or nil.
        let layers: Option<Retained<NSArray<AnyObject>>> = unsafe {
            let root: Option<Retained<AnyObject>> = msg_send![&*view, layer];
            msg_send![&*root?, sublayers]
        };
        let metal = class!(CAMetalLayer);
        let layer = layers?.iter().find(|layer| {
            // SAFETY: every object answers this.
            unsafe { msg_send![&**layer, isKindOfClass: metal] }
        })?;
        let (tell, heard) = mpsc::channel();
        TOLD.set(Told {
            clock: Clock::now(),
            asked: AtomicU64::new(0),
            tell: Mutex::new(tell),
        })
        .ok()?;
        let class = std::ptr::from_ref(layer.class()).cast_mut();
        type Next = extern "C-unwind" fn(&AnyObject, Sel) -> *mut AnyObject;
        // SAFETY: the surface's layer is of a class of its own below
        // CAMetalLayer, which gets the method with the signature it has
        // there. One that has it already stays as it is.
        let added = unsafe {
            let next = std::mem::transmute::<Next, Imp>(next_drawable);
            ffi::class_addMethod(class, sel!(nextDrawable), next, c"@@:".as_ptr())
        };
        added.as_bool().then_some(Self(heard))
    }

    /// The number of the frame asked for last.
    pub fn last(&self) -> u64 {
        TOLD.get().map_or(0, |t| t.asked.load(Ordering::Relaxed))
    }

    /// What has been told since the last look.
    pub fn told(&self) -> impl Iterator<Item = (u64, Option<Instant>)> {
        self.0.try_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_clocks_name_the_same_moment() {
        let clock = Clock::now();
        std::thread::sleep(Duration::from_millis(20));
        let (now, then) = (Instant::now(), NSProcessInfo::processInfo().systemUptime());
        let apart = clock.at(then).max(now) - clock.at(then).min(now);
        assert!(apart < Duration::from_millis(2), "{apart:?}");
        assert!(clock.at(clock.1 - 1.) < clock.0);
    }
}
