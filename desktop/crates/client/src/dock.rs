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
use objc2_app_kit::{NSApplication, NSWindowDidExitFullScreenNotification};
use objc2_foundation::{
    NSAppleEventManager, NSKeyValueObservingOptions, NSNotification, NSNotificationCenter,
    NSObjectNSKeyValueObserverRegistration, NSString, ns_string,
};
use std::{cell::OnceCell, ffi::c_void, ptr::NonNull, rc::Rc};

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

thread_local! {
    static EAR: OnceCell<Retained<Ear>> = const { OnceCell::new() };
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
    let left = RcBlock::new(move |note: NonNull<NSNotification>| {
        // SAFETY: the centre's own notification, alive during the call.
        if let Some(window) = unsafe { note.as_ref() }.object() {
            // winit knows a window by its address.
            told(Told::Left(Retained::as_ptr(&window).addr() as u64))
        }
    });
    // SAFETY: a constant of the framework. Windows say this on the main
    // thread, and the centre keeps the block.
    unsafe {
        let name = NSWindowDidExitFullScreenNotification;
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(name),
            None,
            None,
            &left,
        );
    }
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
