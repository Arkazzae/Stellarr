//! An activity that keeps the display on. The computer needs none here: a
//! call holds one of its own for its timers, which keeps the Mac awake too,
//! and the system does the same for whatever plays sound.
use super::What;
use objc2::{
    rc::{Retained, autoreleasepool},
    runtime::{NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

pub(super) struct Guard(Retained<ProtocolObject<dyn NSObjectProtocol>>);
impl Guard {
    pub fn hold(what: What) -> Option<Self> {
        (what == What::Display).then(|| {
            autoreleasepool(|_| {
                let on = NSActivityOptions::IdleDisplaySleepDisabled;
                let why = NSString::from_str(what.reason());
                Self(NSProcessInfo::processInfo().beginActivityWithOptions_reason(on, &why))
            })
        })
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        // SAFETY: what the call above gave, handed back once.
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many times the system lists this process as keeping the display on.
    fn listed() -> usize {
        let out = std::process::Command::new("pmset")
            .args(["-g", "assertions"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let said = String::from_utf8_lossy(&out.stdout);
        let ours = format!("pid {}(", std::process::id());
        let on = |line: &&str| line.contains(&ours) && line.contains("DisplaySleep");
        said.lines().filter(on).count()
    }

    #[test]
    fn the_system_lists_the_display_while_it_is_held() {
        assert_eq!(listed(), 0);
        assert!(Guard::hold(What::Computer).is_none());
        let guard = Guard::hold(What::Display);
        assert_eq!(listed(), 1);
        drop(guard);
        assert_eq!(listed(), 0);
    }
}
