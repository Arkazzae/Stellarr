//! Whether the system asks for less motion, which browsers tell pages as
//! `prefers-reduced-motion`. Read at the start and followed while the app
//! runs.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use winit::event_loop::EventLoopProxy;

#[cfg(target_os = "linux")]
#[path = "calm/linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "calm/macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "calm/windows.rs"]
mod platform;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod platform {
    pub(super) struct Watch;
    pub(super) fn watch(_: super::Tell) -> Option<Watch> {
        None
    }
    impl Watch {
        pub(super) fn read(&self) -> Option<bool> {
            None
        }
    }
}

/// The system's setting as last heard. The default asks for nothing and
/// follows nothing.
#[derive(Default)]
pub struct Calm {
    on: Arc<AtomicBool>,
    watch: Option<platform::Watch>,
}

impl Calm {
    /// Follows the setting; a change wakes the windows.
    pub fn follow(wake: EventLoopProxy<crate::Wake>) -> Self {
        let on = Arc::<AtomicBool>::default();
        let watch = platform::watch(Tell {
            on: on.clone(),
            wake,
        });
        Self { on, watch }
    }

    pub fn on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    /// Reads it again where a change may have gone unheard: when a window
    /// gets the focus, as after a visit to the system's settings.
    pub fn refresh(&self) {
        if let Some(on) = self.watch.as_ref().and_then(platform::Watch::read) {
            self.on.store(on, Ordering::Relaxed);
        }
    }
}

/// Where a platform says what the setting is now.
struct Tell {
    on: Arc<AtomicBool>,
    wake: EventLoopProxy<crate::Wake>,
}

impl Tell {
    #[cfg_attr(
        not(any(windows, target_os = "linux", target_os = "macos")),
        expect(dead_code)
    )]
    fn say(&self, on: bool) {
        if self.on.swap(on, Ordering::Relaxed) != on {
            let _ = self.wake.send_event(crate::Wake::Calm);
        }
    }
}
