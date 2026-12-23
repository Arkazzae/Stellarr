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
//! The display takes a refresh or two to begin to tell. Until then frames
//! go by a clock of their own at the display's rate, so that a motion has no
//! hole at its start. Where the system does not tell at all, on Windows and
//! X11, they always do: a frame that comes less than a refresh after its
//! turn is taken to be on time, so the turns stay even and the queue short.
//!
//! On Wayland every frame is drawn when it is asked for. The compositor
//! says when it takes the next one, and winit does not ask before.
use std::time::{Duration, Instant};
use winit::window::Window;

/// A frame this long after the last one comes alone: one and a half
/// refreshes at 60 Hz.
const ALONE: Duration = Duration::from_millis(25);
/// How long the display is listened to after the last frame. A finger that
/// scrolls slowly leaves refreshes out.
const QUIET: Duration = Duration::from_millis(100);
/// How long before a refresh a frame has to begin to be shown by it.
const READY: Duration = Duration::from_millis(8);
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

/// How long the display a window is on shows one picture: a 60th of a second
/// where the system names no rate, or one that stands for none.
pub fn refresh(window: &Window) -> Duration {
    let rate = window
        .current_monitor()
        .and_then(|m| m.refresh_rate_millihertz())
        .filter(|rate| *rate >= 20_000);
    Duration::from_secs_f64(1000. / f64::from(rate.unwrap_or(60_000)))
}

/// The display a window is on, for the log: its scale, size and rate.
pub fn display(window: &Window) -> String {
    let scale = window.scale_factor();
    let Some(monitor) = window.current_monitor() else {
        return format!("scale {scale}, on a display the system does not name");
    };
    let (w, h) = monitor.size().into();
    let (w, h): (u32, u32) = (w, h);
    let rate = monitor.refresh_rate_millihertz();
    let rate = rate.map_or("an unknown rate".into(), |rate| {
        format!("{} Hz", f64::from(rate) / 1000.)
    });
    format!("scale {scale}, {w}x{h}, {rate}")
}

#[derive(Default)]
pub struct Beat {
    /// Listens to the display, or stops; None where it does not tell.
    listen: Option<Box<dyn Fn(bool)>>,
    listening: bool,
    /// Since when, while it has not told any refresh.
    asked: Option<Instant>,
    /// From one frame to the next by the clock; zero for no clock.
    step: Duration,
    /// When it has the next one go.
    due: Option<Instant>,
    /// When the frame that waits for a refresh was asked for.
    wanted: Option<Instant>,
    /// The refresh that has come for it.
    come: Option<Instant>,
    last: Option<Instant>,
    /// When the last frame was drawn, if out of step with the display.
    early: Option<Instant>,
    /// The window changed its size, and its frame goes with it.
    at_once: bool,
    missed: u32,
}

impl Beat {
    /// Of a display that shows a picture for `step`, and tells its refreshes
    /// to who has it `listen`.
    pub fn new(listen: Option<Box<dyn Fn(bool)>>, step: Duration) -> Self {
        Self {
            listen,
            step,
            ..Default::default()
        }
    }

    /// The window may be on another display.
    pub fn moved(&mut self, step: impl FnOnce() -> Duration) {
        if !self.step.is_zero() {
            self.step = step()
        }
    }

    /// The window is asked for a frame.
    pub fn turn(&mut self, now: Instant) -> Turn {
        let come = self.come.take();
        let free = if self.listen.is_some() {
            !self.listening && self.last.is_none_or(|last| now - last > ALONE)
        } else {
            self.due.is_none_or(|due| due <= now)
        };
        if std::mem::take(&mut self.at_once) || come.is_some() || free {
            self.wanted = None;
            self.last = Some(now);
            self.early = come.is_none().then_some(now);
            let turn = come.or(self.due).filter(|turn| *turn <= now);
            let even = turn.filter(|turn| now - *turn < self.step);
            self.due = Some(even.unwrap_or(now) + self.step);
            return come.map_or(Turn::Now, Turn::At);
        }
        if self.listen.is_some() && !self.listening {
            self.asked = Some(now)
        }
        self.listen(true);
        self.wanted.get_or_insert(now);
        Turn::Wait
    }

    /// The display refreshed at `at`. True when a frame waited for it, which
    /// the window is to ask for now.
    pub fn refreshed(&mut self, at: Instant, now: Instant) -> bool {
        self.missed = 0;
        self.asked = None;
        // A frame drawn right before this refresh is shown by the next one.
        // Another one now would queue behind it, and so would all that follow.
        if self.early.is_some_and(|early| at < early + READY) {
            return false;
        }
        self.early = None;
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
        let wanted = self.wanted?;
        Some(if self.listen.is_none() || self.asked.is_some() {
            self.due.map_or(wanted, |due| due.max(wanted))
        } else {
            wanted + LATE
        })
    }

    /// It does. A display that says nothing any more is left alone.
    pub fn missed(&mut self, now: Instant) {
        // It takes a refresh or two to begin.
        let begins = self.asked.is_some_and(|asked| now - asked < LATE);
        if begins || self.listen.is_none() {
            return self.at_once();
        }
        self.listen(false);
        self.asked = None;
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
        (self.wanted, self.come, self.asked) = (None, None, None);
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

    const STEP: Duration = Duration::from_millis(17);

    fn heard() -> (Beat, Rc<Cell<bool>>) {
        let on = Rc::new(Cell::new(false));
        let told = on.clone();
        (Beat::new(Some(Box::new(move |on| told.set(on))), STEP), on)
    }

    #[test]
    fn a_display_that_does_not_tell_has_frames_go_by_the_clock() {
        let mut beat = Beat::new(None, STEP);
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(beat.turn(at(0)), Turn::Now);
        // The loop wakes a little late, and the turns stay where they are.
        for n in 1..100 {
            assert_eq!(beat.turn(at(n * 17 - 10)), Turn::Wait);
            assert_eq!(beat.turn(at(n * 17 - 5)), Turn::Wait);
            assert_eq!(beat.late(), Some(at(n * 17)));
            let woken = at(n * 17 + n % 3);
            beat.missed(woken);
            assert_eq!(beat.turn(woken), Turn::Now);
            assert!(!beat.waits());
        }
        // So they do for a frame wanted a little after its turn.
        assert_eq!(beat.turn(at(1705)), Turn::Now);
        assert_eq!(beat.turn(at(1706)), Turn::Wait);
        assert_eq!(beat.late(), Some(at(1717)));
        // One after a rest goes at once, and the turns begin with it.
        beat.rest();
        assert_eq!(beat.turn(at(3000)), Turn::Now);
        assert_eq!(beat.turn(at(3001)), Turn::Wait);
        assert_eq!(beat.late(), Some(at(3017)));
        // A display with another rate has turns of its own.
        beat.missed(at(3017));
        beat.moved(|| Duration::from_millis(8));
        assert_eq!(beat.turn(at(3017)), Turn::Now);
        assert_eq!(beat.turn(at(3018)), Turn::Wait);
        assert_eq!(beat.late(), Some(at(3025)));
    }

    #[test]
    fn a_system_that_asks_for_frames_gets_every_one() {
        let mut beat = Beat::default();
        let now = Instant::now();
        for _ in 0..3 {
            assert_eq!(beat.turn(now), Turn::Now);
            assert!(!beat.waits() && beat.late().is_none());
            beat.moved(|| STEP);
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
    fn a_first_frame_that_misses_its_refresh_holds_up_no_other() {
        let (mut beat, on) = heard();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(beat.turn(at(12)), Turn::Now);
        assert_eq!(beat.turn(at(13)), Turn::Wait);
        // Shown at 32, so the next one is drawn then and not now.
        assert!(!beat.refreshed(at(16), at(17)) && beat.waits() && on.get());
        for refresh in [32, 48] {
            assert!(beat.refreshed(at(refresh), at(refresh + 1)));
            assert_eq!(beat.turn(at(refresh + 1)), Turn::At(at(refresh)));
            assert_eq!(beat.turn(at(refresh + 2)), Turn::Wait);
        }
    }

    #[test]
    fn a_motion_goes_on_while_the_display_has_not_begun_to_tell() {
        let (mut beat, on) = heard();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(beat.turn(at(0)), Turn::Now);
        for frame in [17, 34] {
            assert_eq!(beat.turn(at(frame - 16)), Turn::Wait);
            assert_eq!(beat.late(), Some(at(frame)));
            beat.missed(at(frame));
            assert!(on.get());
            assert_eq!(beat.turn(at(frame)), Turn::Now);
        }
        // From its first word on the frames are in step.
        assert_eq!(beat.turn(at(35)), Turn::Wait);
        assert!(beat.refreshed(at(48), at(49)));
        assert_eq!(beat.turn(at(49)), Turn::At(at(48)));
        assert_eq!(beat.turn(at(50)), Turn::Wait);
        assert_eq!(beat.late(), Some(at(50) + LATE));
        // After a rest, one that a step has passed for already goes at once.
        beat.rest();
        assert_eq!(beat.turn(at(70)), Turn::Wait);
        assert_eq!(beat.late(), Some(at(70)));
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
            // Frames go on without it until it has had its time.
            for _ in 0..=LATE.as_millis() / STEP.as_millis() {
                assert_eq!(beat.turn(now), Turn::Wait);
                now = beat.late().unwrap();
                beat.missed(now);
                assert_eq!(beat.turn(now), Turn::Now);
            }
            assert!(!on.get());
        }
        // From then on they go by the clock alone.
        assert_eq!(beat.turn(now), Turn::Wait);
        assert_eq!(beat.late(), Some(now + STEP));
        assert!(!on.get());
        // One that tells in between is heard again.
        let (mut beat, _) = heard();
        beat.turn(now);
        for _ in 0..2 * SILENT {
            assert_eq!(beat.turn(now), Turn::Wait);
            beat.refreshed(now + READY, now + READY);
            beat.turn(now + READY);
            assert_eq!(beat.turn(now + READY), Turn::Wait);
            now = beat.late().unwrap();
            beat.missed(now);
            assert_eq!(beat.turn(now), Turn::Now);
        }
        assert_eq!(beat.turn(now), Turn::Wait);
    }
}
