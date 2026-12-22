//! Keeps macOS from slowing a call or a recording down. Both take and give
//! sound every 5 to 20 ms, by timers, and the system may put off the timers
//! of an app whose windows are covered or hidden.
use objc2::{
    rc::{Retained, autoreleasepool},
    runtime::{NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, ns_string};

/// Held for as long as the work lasts. It asks for exact timers and keeps the
/// Mac awake, as Chrome does while a call is connected, but not its display.
pub(super) struct Exact(Retained<ProtocolObject<dyn NSObjectProtocol>>);
impl Exact {
    pub fn keep() -> Self {
        let work = NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical;
        let why = ns_string!("Stellarr call or recording");
        autoreleasepool(|_| {
            Self(NSProcessInfo::processInfo().beginActivityWithOptions_reason(work, why))
        })
    }
}
impl Drop for Exact {
    fn drop(&mut self) {
        // SAFETY: what the call above gave, handed back once.
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
    }
}
