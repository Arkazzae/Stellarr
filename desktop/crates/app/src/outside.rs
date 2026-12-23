//! The call's keys while another window has the keyboard. Which keys, and
//! when, the call says (`voice::outside`): the chosen ones, during a call.
//! Windows, X11 and macOS are asked over and over whether those are down, by
//! [`look`]; a Wayland desktop hears them itself and tells [`portal`].
//!
//! Nobody may stay unmuted: every key that went down comes up again here,
//! whatever stops it from being heard, and a key counts only after it was
//! seen up.
mod look;
#[cfg(target_os = "linux")]
mod portal;

use crate::Wake;
use look::Want;
use std::{
    sync::mpsc::Sender,
    time::{Duration, Instant},
};
use stellarr_client::{
    keyboard::{self, Leave},
    voice::{
        Controller,
        keys::{Chord, TALK},
        outside::{Ask, Way},
    },
};
use winit::event_loop::EventLoopProxy;

/// Who heard a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// The app's own window, with the keyboard.
    Window,
    /// [`look`], outside it.
    Looking,
    /// The desktop, wherever the keyboard is.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Desktop,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Told {
    /// How the system lets keys be heard.
    Way(Way),
    /// The desktop gave none.
    #[cfg_attr(not(target_os = "linux"), expect(dead_code))]
    Refused,
    /// A shortcut, by its place, went down or came up.
    Key(usize, bool, By),
}
type Tell = Box<dyn Fn(Told) + Send>;

/// A press told of twice comes within this.
const TWICE: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct Outside {
    /// None in the scripted runs, where nothing outside is heard.
    wake: Option<EventLoopProxy<Wake>>,
    way: Way,
    looker: Option<Sender<Want>>,
    /// What it was last told to look for.
    sent: Want,
    #[cfg(target_os = "linux")]
    desk: Option<portal::Desk>,
    /// The desktop said that the talk key is down.
    held: bool,
    /// The mute heard last, by whom and when.
    last: Option<(usize, By, Instant)>,
}

impl Outside {
    /// `wayland` says that the app's windows are.
    pub fn start(wake: EventLoopProxy<Wake>, wayland: bool) -> Self {
        let outside = Self {
            wake: Some(wake),
            ..Self::default()
        };
        // X11's server and the desktop's portal may take their time.
        let tell = outside.teller();
        let _ = std::thread::Builder::new()
            .name("keys-outside".into())
            .spawn(move || match keyboard::leave(wayland) {
                Leave::Free => tell(Told::Way(Way::Free)),
                Leave::Asked(given) => tell(Told::Way(Way::Leave(given))),
                #[cfg(target_os = "linux")]
                Leave::No => tell(Told::Way(portal::way())),
                #[cfg(not(target_os = "linux"))]
                Leave::No => tell(Told::Way(Way::None)),
            });
        outside
    }
    /// For pictures of the settings: as on Windows and X11, but deaf.
    pub fn shown() -> Self {
        Self {
            way: Way::Free,
            ..Self::default()
        }
    }
    fn teller(&self) -> Tell {
        let wake = self.wake.clone();
        Box::new(move |told| {
            if let Some(wake) = &wake {
                let _ = wake.send_event(Wake::Outside(told));
            }
        })
    }

    /// Follows the call and the window with the keyboard, once per turn and,
    /// with `moves`, as the keyboard goes from or to a window, before that
    /// window says so to the call. `front` says that a window has it which
    /// hears the shortcuts itself.
    pub fn follow(&mut self, v: Option<&mut Controller>, front: bool, moves: bool) {
        let mut v = v;
        if let Some(v) = v.as_mut().filter(|v| *v.outside_way() != self.way) {
            v.outside_allows(self.way.clone())
        }
        if self.wake.is_none() {
            return;
        }
        let Some(v) = v else {
            self.look(vec![], front, None);
            #[cfg(target_os = "linux")]
            self.listen(vec![]);
            return;
        };
        let ask = v.take_outside_ask();
        let keys = v.outside_watch();
        #[cfg(target_os = "linux")]
        if let Way::Desktop(_) = self.way {
            if ask == Some(Ask::Leave)
                && let Some(desk) = self.desk()
            {
                desk.ask(v.outside_keys(), !keys.is_empty());
            }
            self.listen(keys);
            v.hear_outside(self.held);
            return;
        }
        if let Some(ask) = ask {
            self.ask(ask)
        }
        let talk = keys.iter().any(|(action, _)| *action == TALK);
        let looks = self.look(keys, front, moves.then_some(v.held));
        v.hear_outside(talk && looks);
    }
    /// Has the looking thread look for these; it starts with the first one.
    /// `moves` is whether the talk key is down as the keyboard changes hands:
    /// neither window may see it come up, so the thread does. Gives whether
    /// there is a thread.
    fn look(&mut self, keys: Vec<(usize, Chord)>, front: bool, moves: Option<bool>) -> bool {
        let held = moves == Some(true);
        if keys == self.sent.keys && front == self.sent.front && !held {
            return self.looker.is_some();
        }
        if self.looker.is_none() && keys.is_empty() {
            return false;
        }
        let want = Want { keys, front, held };
        if self.looker.is_none() {
            self.looker = look::start(self.teller());
        }
        let sent = |looker: &Sender<Want>| looker.send(want.clone()).is_ok();
        if !self.looker.as_ref().is_some_and(sent) {
            // Another is started at the next change.
            self.looker = None;
        }
        self.sent = want;
        self.looker.is_some()
    }
    #[cfg(target_os = "macos")]
    fn ask(&mut self, ask: Ask) {
        match ask {
            Ask::Settings => keyboard::open_settings(),
            Ask::Leave => {
                keyboard::ask();
                self.refresh()
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    fn ask(&mut self, _: Ask) {}
    /// A window got the keyboard, maybe back from the system's settings.
    pub fn refresh(&mut self) {
        if let (Way::Leave(was), true) = (&self.way, self.wake.is_some()) {
            let given = keyboard::leave(false) == Leave::Asked(true);
            if given != *was {
                self.teller()(Told::Way(Way::Leave(given)))
            }
        }
    }
    /// Takes in what was told, whether or not there is a call to tell.
    pub fn told(&mut self, told: &Told) {
        match told {
            Told::Way(way) => self.way.clone_from(way),
            Told::Key(TALK, down, By::Desktop) => self.held = *down,
            _ => {}
        }
    }

    /// The talk key of a call that goes on being held as a window of ours
    /// gets the keyboard: its release will come to that window as well.
    pub fn handed(&self, v: &Controller) -> Option<Chord> {
        let looked = matches!(self.way, Way::Free | Way::Leave(true)) && self.looker.is_some();
        let talk = v.keys.talk().filter(|_| looked && v.held)?;
        let sent = (self.sent.keys.iter()).any(|(action, key)| *action == TALK && key == talk);
        sent.then(|| talk.clone())
    }
    /// Whether a mute is one that somebody else heard just before: some
    /// desktops tell the window of a press as well as the portal, and the
    /// second would undo the first.
    pub fn twice(&mut self, action: usize, by: By) -> bool {
        self.twice_at(action, by, Instant::now())
    }
    fn twice_at(&mut self, action: usize, by: By, now: Instant) -> bool {
        let twice = self.last.is_some_and(|(what, who, when)| {
            what == action && who != by && now.duration_since(when) < TWICE
        });
        let twice = twice && matches!(self.way, Way::Desktop(_));
        // The third press within that time is a new one.
        self.last = (!twice).then_some((action, by, now));
        twice
    }
}

/// What the desktop's portal hears.
#[cfg(target_os = "linux")]
impl Outside {
    fn listen(&mut self, keys: Vec<(usize, Chord)>) {
        if (!keys.is_empty() || self.desk.is_some())
            && let Some(desk) = self.desk()
        {
            desk.listen(keys)
        }
    }
    /// The thread that talks to it, started when it is first needed.
    fn desk(&mut self) -> Option<&mut portal::Desk> {
        if self.desk.is_none() {
            self.desk = Some(portal::Desk::start(self.teller()));
        }
        self.desk.as_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_told_by_the_desktop_and_the_window_mutes_once() {
        let mut outside = Outside {
            way: Way::Desktop(vec![]),
            ..Outside::default()
        };
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(!outside.twice_at(0, By::Desktop, at(0)));
        assert!(outside.twice_at(0, By::Window, at(20)));
        // Pressed again right after, whoever tells of it first.
        assert!(!outside.twice_at(0, By::Window, at(150)));
        assert!(outside.twice_at(0, By::Desktop, at(160)));
        // Another mute, the same one from the same place, or much later.
        assert!(!outside.twice_at(1, By::Window, at(400)));
        assert!(!outside.twice_at(0, By::Desktop, at(410)));
        assert!(!outside.twice_at(0, By::Desktop, at(420)));
        assert!(!outside.twice_at(0, By::Window, at(1420)));
    }
}
