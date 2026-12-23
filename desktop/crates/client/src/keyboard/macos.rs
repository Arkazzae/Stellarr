//! macOS says of one key at a time whether it is down. Its leave for that,
//! "Input Monitoring", is the one for listening to the whole keyboard: it
//! has no smaller one. Whether this question needs it is written nowhere,
//! so the app asks for it and goes by the answer.
use super::{Held, Leave};
use objc2_core_graphics::{
    CGEventFlags, CGEventSource, CGEventSourceStateID, CGPreflightListenEventAccess,
    CGRequestListenEventAccess,
};
use std::{
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// The keyboard itself, without what programs pretend to press.
const HARDWARE: CGEventSourceStateID = CGEventSourceStateID::HIDSystemState;

pub fn leave(_: bool) -> Leave {
    Leave::Asked(CGPreflightListenEventAccess())
}
/// macOS asks once for each app; after a refusal this does nothing.
pub fn ask() {
    CGRequestListenEventAccess();
}
/// Opens the system's settings where the person allows it.
pub fn open_settings() {
    const PANE: &str =
        "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent";
    let _ = thread::Builder::new().spawn(|| {
        let _ = Command::new("/usr/bin/open")
            .arg(PANE)
            .stdin(Stdio::null())
            .status();
    });
}

pub struct Keyboard {
    /// When the leave was last seen given.
    allowed: Instant,
}
impl Keyboard {
    pub fn open() -> Option<Self> {
        CGPreflightListenEventAccess().then(|| Self {
            allowed: Instant::now(),
        })
    }
    pub fn down(&mut self, keys: &[Option<u32>]) -> Option<Vec<bool>> {
        if self.allowed.elapsed() > Duration::from_secs(1) {
            *self = Self::open()?;
        }
        let down = |key: &Option<u32>| {
            let key = key.and_then(|key| u16::try_from(key).ok());
            key.is_some_and(|key| CGEventSource::key_state(HARDWARE, key))
        };
        Some(keys.iter().map(down).collect())
    }
    pub fn held(&mut self) -> Option<Held> {
        let flags = CGEventSource::flags_state(HARDWARE);
        Some(Held {
            ctrl: flags.contains(CGEventFlags::MaskControl),
            alt: flags.contains(CGEventFlags::MaskAlternate),
            shift: flags.contains(CGEventFlags::MaskShift),
            meta: flags.contains(CGEventFlags::MaskCommand),
        })
    }
}
