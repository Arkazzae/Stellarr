//! The main window closed while the app goes on. macOS has it so: the app
//! stays in the Dock, with its session and its call, and a click there
//! brings the window back as it was. Elsewhere closing it ends the app.
use super::*;

/// What a window may take to leave the full screen before it goes without
/// the system's word, and what is left of that when it is on its way already.
const PATIENCE: Duration = Duration::from_secs(5);
const TURN: Duration = Duration::from_secs(1);

/// Where the main window is.
#[derive(Debug, Default, PartialEq)]
pub enum Shelf {
    /// Where the person has it.
    #[default]
    Out,
    /// It goes once it has left the full screen, and at this time if nobody
    /// has said so.
    Leaving(Instant),
    /// Put away, and the app runs without it.
    Away,
}
impl Shelf {
    /// The person closed the window, which takes up to `turns` to leave the
    /// full screen. True when it goes at once.
    fn close(&mut self, turns: Option<Duration>, now: Instant) -> bool {
        *self = turns.map_or(Self::Away, |turns| Self::Leaving(now + turns));
        *self == Self::Away
    }
    fn due(&self) -> Option<Instant> {
        match self {
            Self::Leaving(at) => Some(*at),
            _ => None,
        }
    }
    /// Whether it goes now: it has `left` the full screen, or its time is up.
    /// One that still fills the screen by then stays.
    fn goes(&mut self, left: bool, full: bool, now: Instant) -> bool {
        let Some(due) = self.due() else {
            return false;
        };
        if left || now >= due && !full {
            *self = Self::Away;
        } else if now >= due {
            *self = Self::Out;
        }
        *self == Self::Away
    }
    /// The person wants it back. True when it had gone.
    fn back(&mut self) -> bool {
        std::mem::take(self) == Self::Away
    }
}

impl State {
    /// The person closed the main window, and the app goes on.
    pub(super) fn close_main(&mut self, events: &ActiveEventLoop, mode: Mode) {
        let main = &self.main;
        let turned = main.turned.is_some_and(|at| at.elapsed() < TURN);
        let turns = match main.window.fullscreen() {
            Some(_) => Some(PATIENCE),
            None => turned.then_some(TURN),
        };
        if self.shelf.close(turns, Instant::now()) {
            self.put_away(events, mode);
        }
    }

    /// Has a window that was closed in full screen go once it has `left`
    /// it. Once per turn, and when the system says so.
    pub(super) fn follow_close(&mut self, events: &ActiveEventLoop, left: bool, mode: Mode) {
        if self.shelf.due().is_none() {
            return;
        }
        // Along with the stage or the video that filled it. A window on its
        // way there by the menu bar is seen to be full only later.
        if self.main.full {
            self.toggle_full(Role::Main);
        }
        let full = self.main.window.fullscreen().is_some();
        if self.shelf.goes(left, full, Instant::now()) {
            self.put_away(events, mode);
        }
        if let Some(due) = self.shelf.due() {
            let at = match events.control_flow() {
                ControlFlow::Poll => return,
                ControlFlow::Wait => due,
                ControlFlow::WaitUntil(at) => at.min(due),
            };
            events.set_control_flow(ControlFlow::WaitUntil(at));
        }
    }

    fn put_away(&mut self, events: &ActiveEventLoop, mode: Mode) {
        self.main.window.set_visible(false);
        self.cover(events, true, mode);
    }

    /// Brings the main window to the person, wherever it is.
    pub(super) fn front(&mut self, events: &ActiveEventLoop, mode: Mode) {
        #[cfg(target_os = "macos")]
        stellarr_client::dock::unhide();
        if self.shelf.back() {
            self.main.window.set_visible(true);
            self.cover(events, false, mode);
        }
        let window = &self.main.window;
        window.set_minimized(false);
        window.focus_window();
    }

    /// The same, and where the app may not take the focus it asks for it.
    pub(super) fn raise(&mut self, events: &ActiveEventLoop, mode: Mode) {
        self.front(events, mode);
        if wayland(events) {
            let kind = Some(UserAttentionType::Informational);
            self.main.window.request_user_attention(kind);
        }
    }

    /// The main window went out of sight or came back, as the system says it
    /// of a covered one.
    fn cover(&mut self, events: &ActiveEventLoop, hidden: bool, mode: Mode) {
        let id = self.main.window.id();
        if let Err(err) = self.handle(events, id, WindowEvent::Occluded(hidden), mode) {
            journal::write(&format!("The main window could not follow: {err}"));
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn told(
        &mut self,
        events: &ActiveEventLoop,
        told: stellarr_client::dock::Told,
        mode: Mode,
    ) {
        use stellarr_client::dock::Told;
        match told {
            Told::Front => self.front(events, mode),
            // The app comes forward by itself, with the windows it has up.
            // One in the Dock comes out when there is no other, as in every
            // app of the system.
            Told::Opened => {
                let alone = self.popout.is_none();
                let minimized = self.main.window.is_minimized() == Some(true);
                if self.shelf != Shelf::Out || minimized && alone {
                    self.front(events, mode)
                }
            }
            Told::Left(window) => {
                let ours = window == u64::from(self.main.window.id());
                self.follow_close(events, ours, mode)
            }
            Told::Scheme => self.follow_scheme(events),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_goes_at_once_and_comes_back_once() {
        let mut shelf = Shelf::default();
        assert!(!shelf.back(), "it never went");
        let now = Instant::now();
        assert!(shelf.close(None, now));
        // Nothing waits, and nothing puts it away again.
        assert_eq!(shelf.due(), None);
        assert!(!shelf.goes(true, false, now + PATIENCE));
        assert!(shelf.back());
        assert_eq!(shelf, Shelf::Out);
        assert!(!shelf.back());
    }

    #[test]
    fn a_window_in_full_screen_leaves_it_first() {
        let now = Instant::now();
        let mut shelf = Shelf::default();
        assert!(!shelf.close(Some(PATIENCE), now));
        assert_eq!(shelf.due(), Some(now + PATIENCE));
        // The system turns it back for a while.
        assert!(!shelf.goes(false, true, now));
        assert!(!shelf.goes(false, false, now + TURN));
        assert!(shelf.goes(true, false, now + TURN));
        assert_eq!((shelf.due(), &shelf), (None, &Shelf::Away));
    }

    #[test]
    fn without_the_systems_word_time_decides() {
        let now = Instant::now();
        let late = now + PATIENCE;
        // It has left the full screen, and nobody said so.
        let mut shelf = Shelf::default();
        shelf.close(Some(PATIENCE), now);
        assert!(shelf.goes(false, false, late));
        // It could not leave, so it stays, also when it leaves later on.
        let mut shelf = Shelf::default();
        shelf.close(Some(PATIENCE), now);
        assert!(!shelf.goes(false, true, late));
        assert_eq!(shelf, Shelf::Out);
        assert!(!shelf.goes(true, false, late + TURN));
    }

    #[test]
    fn a_window_wanted_back_on_its_way_out_stays() {
        let now = Instant::now();
        let mut shelf = Shelf::default();
        shelf.close(Some(PATIENCE), now);
        assert!(!shelf.back(), "it is still there");
        assert!(!shelf.goes(true, false, now + TURN));
        assert_eq!(shelf, Shelf::Out);
    }
}
