//! One frame a refresh, begun in step with the display.
//!
//! macOS shows a window's frames one after another, one a refresh. A window
//! that draws whenever something asks for it fills that queue within a
//! moment and then stands in it, inside acquire: the first frames of a
//! motion all show its beginning, each comes three refreshes late, and the
//! input that arrives meanwhile is seen in lumps. So where the display tells
//! its refreshes, a frame wanted soon after another waits for the next one,
//! takes in all that came until then, and is given that refresh's time. One
//! that comes alone, such as a caret's blink, is drawn at once, and the
//! display is not listened to for it.
//!
//! Elsewhere every frame is drawn when it is asked for.
use std::time::{Duration, Instant};

/// A frame this long after the last one comes alone: one and a half
/// refreshes at 60 Hz.
const ALONE: Duration = Duration::from_millis(25);
/// How long the display is listened to after the last frame. A finger that
/// scrolls slowly leaves refreshes out.
const QUIET: Duration = Duration::from_millis(100);
/// How long a frame waits for a refresh before it goes without one, and how
/// many in a row do before the display is not asked again.
const LATE: Duration = Duration::from_millis(100);
const SILENT: u32 = 5;

/// What a request for a frame comes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Now,
    /// In step with the display, whose refresh was then.
    At(Instant),
    /// The next refresh draws it.
    Wait,
}

#[derive(Default)]
pub struct Beat {
    /// Listens to the display, or stops; None where it does not tell.
    listen: Option<Box<dyn Fn(bool)>>,
    listening: bool,
    /// When the frame that waits for a refresh was asked for.
    wanted: Option<Instant>,
    /// The refresh that has come for it.
    come: Option<Instant>,
    last: Option<Instant>,
    /// The window changed its size, and its frame goes with it.
    at_once: bool,
    missed: u32,
}

impl Beat {
    #[cfg(any(target_os = "macos", test))]
    pub fn new(listen: Option<Box<dyn Fn(bool)>>) -> Self {
        Self {
            listen,
            ..Default::default()
        }
    }

    /// The window is asked for a frame.
    pub fn turn(&mut self, now: Instant) -> Turn {
        if self.listen.is_none() {
            return Turn::Now;
        }
        let come = self.come.take();
        let alone = !self.listening && self.last.is_none_or(|last| now - last > ALONE);
        if std::mem::take(&mut self.at_once) || come.is_some() || alone {
            self.wanted = None;
            self.last = Some(now);
            return come.map_or(Turn::Now, Turn::At);
        }
        self.listen(true);
        self.wanted.get_or_insert(now);
        Turn::Wait
    }

    /// The display refreshed at `at`. True when a frame waited for it, which
    /// the window is to ask for now.
    pub fn refreshed(&mut self, at: Instant, now: Instant) -> bool {
        self.missed = 0;
        if self.wanted.take().is_some() {
            self.come = Some(at);
            return true;
        }
        if self.last.is_none_or(|last| now - last > QUIET) {
            self.listen(false);
        }
        false
    }

    /// Whether a frame waits for the next refresh.
    pub fn waits(&self) -> bool {
        self.wanted.is_some()
    }

    /// When the frame that waits goes without its refresh.
    pub fn late(&self) -> Option<Instant> {
        self.wanted.map(|wanted| wanted + LATE)
    }

    /// It does. A display that says nothing any more is left alone.
    pub fn missed(&mut self) {
        self.listen(false);
        self.missed += 1;
        if self.missed >= SILENT {
            self.listen = None;
        }
        self.at_once();
    }

    /// The next frame does not wait.
    pub fn at_once(&mut self) {
        self.at_once = true;
        self.wanted = None;
    }

    /// The window shows no more.
    pub fn rest(&mut self) {
        self.listen(false);
        (self.wanted, self.come) = (None, None);
    }

    fn listen(&mut self, on: bool) {
        if std::mem::replace(&mut self.listening, on) != on
            && let Some(listen) = &self.listen
        {
            listen(on)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    fn heard() -> (Beat, Rc<Cell<bool>>) {
        let on = Rc::new(Cell::new(false));
        let told = on.clone();
        (Beat::new(Some(Box::new(move |on| told.set(on)))), on)
    }

    #[test]
    fn a_display_that_does_not_tell_leaves_every_frame_as_it_comes() {
        let mut beat = Beat::default();
        let now = Instant::now();
        for _ in 0..3 {
            assert_eq!(beat.turn(now), Turn::Now);
            assert!(!beat.waits() && beat.late().is_none());
        }
    }

    #[test]
    fn a_motion_draws_once_a_refresh_however_often_it_asks() {
        let (mut beat, on) = heard();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        // The first frame goes at once, the ones after it with the display.
        assert_eq!(beat.turn(at(0)), Turn::Now);
        assert_eq!(beat.turn(at(1)), Turn::Wait);
        assert!(on.get() && beat.waits());
        assert_eq!(beat.turn(at(2)), Turn::Wait);
        for n in 1..10 {
            let refresh = at(n * 16);
            assert!(beat.refreshed(refresh, at(n * 16 + 1)));
            assert_eq!(beat.turn(at(n * 16 + 1)), Turn::At(refresh));
            assert_eq!(beat.turn(at(n * 16 + 2)), Turn::Wait);
        }
        // It landed: the display is listened to for a moment more.
        assert!(beat.refreshed(at(160), at(161)));
        assert_eq!(beat.turn(at(161)), Turn::At(at(160)));
        assert!(!beat.refreshed(at(176), at(177)) && on.get());
        // What moves on meanwhile waits for its refresh.
        assert_eq!(beat.turn(at(180)), Turn::Wait);
        assert!(beat.refreshed(at(192), at(193)));
        assert_eq!(beat.turn(at(193)), Turn::At(at(192)));
        assert!(!beat.refreshed(at(288), at(289)) && on.get());
        assert!(!beat.refreshed(at(304), at(305)) && !on.get());
    }

    #[test]
    fn frames_that_come_alone_do_not_wake_the_display() {
        let (mut beat, on) = heard();
        let start = Instant::now();
        for n in 0..10 {
            let blink = start + Duration::from_millis(n * 500);
            assert_eq!(beat.turn(blink), Turn::Now);
            assert!(!on.get());
        }
    }

    #[test]
    fn a_window_that_changes_its_size_does_not_wait() {
        let (mut beat, _) = heard();
        let now = Instant::now();
        beat.turn(now);
        assert_eq!(beat.turn(now), Turn::Wait);
        beat.at_once();
        assert!(!beat.waits());
        assert_eq!(beat.turn(now), Turn::Now);
        assert_eq!(beat.turn(now), Turn::Wait);
    }

    #[test]
    fn a_display_gone_silent_is_not_waited_for_for_ever() {
        let (mut beat, on) = heard();
        let mut now = Instant::now();
        beat.turn(now);
        for _ in 0..SILENT {
            assert_eq!(beat.turn(now), Turn::Wait);
            now = beat.late().unwrap();
            beat.missed();
            assert!(!on.get());
            assert_eq!(beat.turn(now), Turn::Now);
        }
        assert_eq!(beat.turn(now), Turn::Now);
        // One that tells in between is heard again.
        let (mut beat, _) = heard();
        beat.turn(now);
        for _ in 0..2 * SILENT {
            assert_eq!(beat.turn(now), Turn::Wait);
            beat.missed();
            beat.turn(now);
            beat.refreshed(now, now);
        }
        assert_eq!(beat.turn(now), Turn::Wait);
    }
}
