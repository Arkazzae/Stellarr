//! What macOS tells an app itself and not one of its windows: that it was
//! opened while it runs, that a window has left the full screen, and that
//! the system has turned light or dark.
use block2::RcBlock;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, NSObjectProtocol},
    sel,
};
use objc2_app_kit::{
    NSApplication, NSWindow, NSWindowDidExitFullScreenNotification,
    NSWindowWillEnterFullScreenNotification,
};
use objc2_foundation::{
    NSAppleEventManager, NSKeyValueObservingOptions, NSNotification, NSNotificationCenter,
    NSNotificationName, NSObjectNSKeyValueObserverRegistration, NSRect, NSString, ns_string,
};
use std::{
    cell::{OnceCell, RefCell},
    ffi::c_void,
    ptr::NonNull,
    rc::Rc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    /// The person opened the app again, in the Dock or like any other.
    Opened,
    /// They chose the main window in the menu bar.
    Front,
    /// This window is back from the full screen.
    Left(u64),
    /// The system may show apps light now, or dark.
    Scheme,
}

/// Where a window stood when it went to fill the screen, and that screen.
struct Stood {
    window: u64,
    frame: NSRect,
    screen: Option<NSRect>,
}

thread_local! {
    static EAR: OnceCell<Retained<Ear>> = const { OnceCell::new() };
    static STOOD: RefCell<Vec<Stood>> = const { RefCell::new(vec![]) };
}

/// winit knows a window by its address.
fn id(window: &NSWindow) -> u64 {
    std::ptr::from_ref(window).addr() as u64
}
fn screen(window: &NSWindow) -> Option<NSRect> {
    window.screen().map(|screen| screen.frame())
}

/// Calls `told` with the window each time one says this.
fn hear(name: &NSNotificationName, told: impl Fn(&NSWindow) + 'static) {
    let heard = RcBlock::new(move |note: NonNull<NSNotification>| {
        // SAFETY: the centre's own notification, alive during the call.
        let from = unsafe { note.as_ref() }.object();
        if let Some(Ok(window)) = from.map(|from| from.downcast::<NSWindow>()) {
            told(&window)
        }
    });
    // SAFETY: windows say this on the main thread, and the centre keeps the
    // block.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(name),
            None,
            None,
            &heard,
        );
    }
}

/// Says so from now on, on the main thread, for as long as the app runs. To
/// be called there once the app has started: AppKit has an answer of its own
/// to being opened, whose place this takes.
pub fn watch(told: impl Fn(Told) + 'static) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let told: Rc<dyn Fn(Told)> = Rc::new(told);
    let ear = Ear::alloc(main).set_ivars(told.clone());
    // SAFETY: NSObject's `init`, on the main thread as the class asks.
    let ear: Retained<Ear> = unsafe { msg_send![super(ear), init] };
    let code = |name: &[u8; 4]| u32::from_be_bytes(*name);
    let events = NSAppleEventManager::sharedAppleEventManager();
    // SAFETY: the method takes the event and the answer to it, as a handler
    // does, and `EAR` keeps it. The codes are kCoreEventClass and
    // kAEReopenApplication.
    unsafe {
        let _: () = msg_send![
            &events,
            setEventHandler: &*ear,
            andSelector: sel!(opened:answer:),
            forEventClass: code(b"aevt"),
            andEventID: code(b"rapp"),
        ];
    }
    let app = NSApplication::sharedApplication(main);
    // SAFETY: `Ear` answers for the one path it is given, wants no context
    // and is never let go of.
    unsafe {
        app.addObserver_forKeyPath_options_context(
            &ear,
            ns_string!("effectiveAppearance"),
            NSKeyValueObservingOptions::empty(),
            std::ptr::null_mut(),
        );
    }
    // SAFETY: constants of the framework.
    let (fills, left) = unsafe {
        (
            NSWindowWillEnterFullScreenNotification,
            NSWindowDidExitFullScreenNotification,
        )
    };
    hear(fills, |window| {
        let stood = Stood {
            window: id(window),
            frame: window.frame(),
            screen: screen(window),
        };
        STOOD.with_borrow_mut(|all| {
            all.retain(|one| one.window != stood.window);
            all.push(stood)
        })
    });
    hear(left, move |window| told(Told::Left(id(window))));
    EAR.with(|kept| {
        let _ = kept.set(ear);
    })
}

pub(crate) fn tell(told: Told) {
    let ear = EAR.with(|kept| kept.get().cloned());
    if let Some(ear) = ear {
        (ear.ivars())(told)
    }
}

/// Has a window that is back from the full screen stand where it did before,
/// at the size it had. It may come back at another, which would then be kept
/// as the person's. On a screen that has changed it stays as it came.
pub fn restore(window: u64) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let stood = STOOD.with_borrow_mut(|all| {
        let i = all.iter().position(|one| one.window == window)?;
        Some(all.swap_remove(i))
    });
    let windows = NSApplication::sharedApplication(main).windows();
    let window = windows.iter().find(|one| id(one) == window);
    if let (Some(stood), Some(window)) = (stood, window)
        && stood.screen == screen(&window)
        && stood.frame != window.frame()
    {
        window.setFrame_display(stood.frame, true)
    }
}

/// Takes back what ⌘H did: an app that is hidden shows no window.
pub fn unhide() {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(main);
    if app.isHidden() {
        app.unhide(None)
    }
}

define_class!(
    // SAFETY: NSObject asks nothing of a subclass, and this one has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "StellarrDockEar"]
    #[ivars = Rc<dyn Fn(Told)>]
    struct Ear;

    // SAFETY: NSObjectProtocol asks for nothing.
    unsafe impl NSObjectProtocol for Ear {}

    impl Ear {
        // SAFETY: a handler of Apple events takes the event and the answer.
        #[unsafe(method(opened:answer:))]
        fn opened(&self, _: Option<&AnyObject>, _: Option<&AnyObject>) {
            (self.ivars())(Told::Opened)
        }

        // SAFETY: the signature is NSObject's.
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn changed(
            &self,
            _: Option<&NSString>,
            _: Option<&AnyObject>,
            _: Option<&AnyObject>,
            _: *mut c_void,
        ) {
            (self.ivars())(Told::Scheme)
        }
    }
);
