//! Whether a window that the system takes to be shown can be seen, for the
//! systems on which winit does not say that others cover it. It is looked
//! into only while a video plays in a window without the focus.
use std::time::Instant;
use winit::window::Window;

/// How long a look holds.
#[cfg(any(windows, target_os = "linux", test))]
const EVERY: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(Default)]
pub struct Sight {
    covered: bool,
    due: Option<Instant>,
    #[cfg(any(target_os = "linux", test))]
    asked: Asked,
}
/// The frames a window had drawn when it was last looked at, and whether it
/// has been asked for one more since.
#[cfg(any(target_os = "linux", test))]
#[derive(Default)]
struct Asked {
    frames: usize,
    waits: bool,
}

impl Sight {
    pub fn covered(&self) -> bool {
        self.covered
    }
    /// Looks when it is time to, at a window that has drawn `frames` so far.
    /// Gives when to look again.
    pub fn look(&mut self, window: &Window, frames: usize, now: Instant) -> Option<Instant> {
        // The window with the focus is in front.
        if window.has_focus() {
            *self = Self::default();
        } else {
            self.follow(window, frames, now)
        }
        self.due
    }
    #[cfg(windows)]
    fn follow(&mut self, window: &Window, _: usize, now: Instant) {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if self.due.is_some_and(|due| now < due) {
            return;
        }
        if let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|h| h.as_raw()) {
            self.covered = stellarr_client::cover::covered(handle.hwnd.get());
            self.due = Some(now + EVERY);
        }
    }
    #[cfg(target_os = "linux")]
    fn follow(&mut self, window: &Window, frames: usize, now: Instant) {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let handle = window.window_handle().map(|h| h.as_raw());
        if matches!(handle, Ok(RawWindowHandle::Wayland(_))) && self.count(frames, now) {
            window.request_redraw()
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    fn follow(&mut self, _: &Window, _: usize, _: Instant) {}

    /// Wayland lets a window that nobody sees wait for its next frame. So one
    /// that has drawn nothing for a while is asked for a frame, and is
    /// covered when that does not come. True to ask.
    #[cfg(any(target_os = "linux", test))]
    fn count(&mut self, frames: usize, now: Instant) -> bool {
        if self.asked.frames != frames || self.due.is_none() && !self.covered {
            let waits = false;
            self.asked = Asked { frames, waits };
            self.covered = false;
            self.due = Some(now + EVERY);
            return false;
        }
        if self.due.is_none_or(|due| now < due) {
            return false;
        }
        if self.asked.waits {
            // The frame comes by itself once the window is seen again.
            self.covered = true;
            self.due = None;
            return false;
        }
        self.asked.waits = true;
        self.due = Some(now + EVERY);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_window_whose_frame_does_not_come_is_covered_until_one_does() {
        let mut sight = Sight::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        // While it draws, nothing is asked of it.
        for i in 0..100 {
            assert!(!sight.count(i, at(i as u64 * 33)) && !sight.covered());
        }
        let last = 99 * 33;
        assert_eq!(sight.due, Some(at(last + 2000)));
        assert!(!sight.count(99, at(last + 1999)));
        // At rest, it is asked for a frame, which a window in sight draws.
        assert!(sight.count(99, at(last + 2000)));
        assert!(!sight.count(99, at(last + 2001)));
        assert!(!sight.count(100, at(last + 2016)) && !sight.covered());
        // Out of sight it does not, and nothing more is asked.
        assert!(sight.count(100, at(last + 4016)));
        assert!(!sight.count(100, at(last + 6015)) && !sight.covered());
        assert!(!sight.count(100, at(last + 6016)) && sight.covered());
        assert_eq!(sight.due, None);
        assert!(!sight.count(100, at(60_000)) && sight.covered());
        // The first frame drawn says that it is back.
        assert!(!sight.count(101, at(60_001)) && !sight.covered());
        assert_eq!(sight.due, Some(at(62_001)));
    }
}
