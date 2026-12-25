//! What runs inside an activity: the part the web client hands to an
//! iframe (`ActivityFrame`) and this client draws itself. The window, the
//! room column, full screen, the bar, the dock, and every line about the
//! connection, loading or a failure belong to the app; a body fills only
//! the box it is given. The quiz is one body; a package page the engine
//! renders is the other, with nothing of the engine here.
//!
//! Against the web client's frame:
//! - `resize` is the iframe's box and the display's pixel ratio;
//! - `shown` is `ActivityHost` parking a panel: hidden and inert, but still
//!   running and still heard;
//! - `volume` is the game audio level with mute applied, `{op:"volume"}`;
//! - `ready` is the page's own load, which the app waits for with a timeout;
//! - `reload` is "Wczytaj grę ponownie", a fresh frame;
//! - `presence` is the room's people and host, pushed on every change;
//! - `holds_edge` is `shell.dock.hold()`: the activity keeps full screen's
//!   bottom edge, unless the player wants the dock there always;
//! - `dock` is the state the host pushes to `session.shell.dock` and
//!   `session.shell.keyboard`;
//! - `trouble` is the frame's own error, which offers the same reload;
//! - `asks` is what the frame tells the host after the fact: a new picture,
//!   the focus leaving it at an edge, `shell.dock.peek()`, a download saved,
//!   the page's own full screen and what it copied;
//! - `cameras` is the frame's `camera`: whose pictures it has a place for,
//!   which it draws there itself;
//! - `question`, `answer`, `devices` and `stop_device` are the frame's
//!   `ask` and `onDevices`: a device it asks for, the person's word on it,
//!   and the ones in use with their stop;
//! - `pointer_lock` is the browser holding the pointer for the frame's
//!   `requestPointerLock`, which the app does with the system's pointer.
//!
//! Leaving, ending and the lease stay with the app and the room task. The
//! keyboard rule is fixed: Esc is the app's, and a body sees Tab only through
//! `tab`, which keeps the focus inside or gives it back at an edge. A body
//! that asks for keys as they are (`raw_keys`) gets each going down and
//! coming up before what a press means, but never Tab, a paste or the call's
//! shortcuts, and Esc only in full screen where it may lock the keyboard
//! (`locks_keyboard`).
use super::*;
use std::sync::mpsc::Receiver;
use stellarr_client::chat_ops::activities::Device;
use stellarr_client::voice::Cameras;
use stellarr_client::voice::level::Meter;

/// Where the focus went after a Tab inside a body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tab {
    /// To another stop inside.
    Took,
    /// Past its edge: the app's bar takes it.
    Left,
}

/// What a body tells the app after the fact, which the app takes in when a
/// body wakes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    /// Draw it again.
    Redraw,
    /// After a `tab` it took, the focus went on past its last stop (`next`)
    /// or its first: the app's bar takes it from there.
    Left { next: bool },
    /// Show the full-screen dock a moment.
    Peek,
    /// A line for the app's notice.
    Notice(String),
    /// The page went into its own full screen (true) and the activity's
    /// follows, or it left it and the activity goes back.
    Full(bool),
    /// Text the page copied, for the system's clipboard.
    Copy(String),
    /// An address a video provider's player opened in a new window: the
    /// person's browser takes it. An activity's page has no such window.
    Open(String),
}

/// The full-screen dock as the app shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Dock {
    pub full: bool,
    pub visible: bool,
    /// The logical pixels it takes from the bottom while it shows.
    pub height: u32,
    /// The player wants it at the edge always: no activity keeps the edge.
    pub always: bool,
    /// Every key is the activity's, Esc too (`locks_keyboard`).
    pub locked: bool,
}

pub(crate) trait Body: Send {
    /// New content from the room task.
    fn update(&mut self, content: Content);
    /// Who is inside, who hosts, and whether the room can be reached.
    fn presence(&mut self, presence: &Presence);
    /// The box it fills, in logical pixels, and the display scale.
    fn resize(&mut self, _area: Rect, _scale: f32) {}
    /// It is a picture made for its box, and one frame of the app draws only
    /// so many pixels of pictures.
    fn pictured(&self) -> bool {
        false
    }
    /// The most pixels its picture may have now.
    fn share(&mut self, _most: f64) {}
    /// False while the app does not show it. It keeps running and keeps its
    /// sound, as a parked frame does on the web.
    fn shown(&mut self, _shown: bool) {}
    /// False while the app's window does not show, as when a browser's tab
    /// is behind another. Said as often as the app looks.
    fn seen(&mut self, _seen: bool) {}
    /// Its own sound, from silent 0.0 to full 1.0, with mute applied.
    fn volume(&mut self, _level: f32) {}
    /// False until it has loaded; the app shows loading meanwhile.
    fn ready(&self) -> bool {
        true
    }
    /// It tells its players itself that the room is out of reach, as a page
    /// does from what the host pushes to it; the app's line stays away.
    fn speaks(&self) -> bool {
        true
    }
    /// Load again from the start.
    fn reload(&mut self) {}
    /// It keeps full screen's bottom edge for itself, so the pointer there
    /// does not bring the dock up; the keyboard still does.
    fn holds_edge(&self) -> bool {
        false
    }
    /// Moves the focus to its next or previous stop. Coming from outside it
    /// enters at its first stop, or at its last going back.
    fn tab(&mut self, area: Rect, reverse: bool) -> Tab;
    /// Forgets its own focus.
    fn blur(&mut self);
    /// Whether one of its stops has the focus.
    fn focused(&self) -> bool;
    /// It has the keyboard and takes every key as it is, going down and
    /// coming up (`Event::Raw`), as a game in a page does.
    fn raw_keys(&self) -> bool {
        false
    }
    /// In full screen every key is its own, Esc too, as a release that
    /// declares `input.keyboardLock` has it on the web; holding Esc leaves.
    fn locks_keyboard(&self) -> bool {
        false
    }
    /// The app gave the activity its keyboard without a press or a Tab, as
    /// Enter on the stage's stop does. A body that hears keys only while it
    /// has the focus takes it here. Called again while the keyboard stays.
    fn take_keys(&mut self) {}
    /// An event over it, or while the activity has the keyboard; never Tab,
    /// and Esc only raw. Moves go to the room through `handle`. True when used.
    fn input(
        &mut self,
        area: Rect,
        event: &Event,
        pointer: Option<(i32, i32)>,
        handle: &Handle,
    ) -> bool;
    /// Whether the pointer is a finger from now on.
    fn by_finger(&mut self, _finger: bool) {}
    /// A finger over it, for a body that has the fingers itself, as a page
    /// does: true from the landing of one on to its end. A tap comes as a
    /// press too, which then only gives it the keyboard.
    fn finger(&mut self, _area: Rect, _id: u64, _contact: Contact, _at: (f64, f64)) -> bool {
        false
    }
    fn cursor(&self, area: Rect, at: (i32, i32)) -> Cursor;
    /// Its stops in Tab order, with their boxes and names, for assistive
    /// tech and for whatever must find them.
    fn stops(&self, area: Rect) -> Vec<(Rect, String)>;
    /// Which of its stops has the focus.
    fn current(&self) -> Option<usize> {
        None
    }
    /// Puts the focus on one of its stops, as a screen reader asks. False
    /// when there is no such stop.
    fn focus_stop(&mut self, _index: usize) -> bool {
        false
    }
    /// What it says besides its stops, in reading order, for assistive tech.
    fn reading(&self, _area: Rect) -> Vec<(Rect, String)> {
        vec![]
    }
    /// Draws into `area`, already clipped. `pointer` is set only while the
    /// pointer is over the body and nothing of the app covers it.
    fn paint(&self, s: &mut Surface, area: Rect, pointer: Option<(i32, i32)>, focused: bool);
    /// Why it cannot run now, in words; the app offers a reload.
    fn trouble(&self) -> Option<String> {
        None
    }
    /// What it raised since the app last asked, in order.
    fn asks(&mut self) -> Vec<Ask> {
        vec![]
    }
    /// The full-screen dock changed, or may have.
    fn dock(&mut self, _dock: Dock) {}
    /// It holds the pointer or asks to: the app keeps the system's pointer
    /// hidden in the window and hands on how it moves (`motion`).
    fn pointer_lock(&self) -> bool {
        false
    }
    /// The app's answer: it keeps the pointer (true), could not, or lets
    /// it go, as Esc does.
    fn hold_pointer(&mut self, _held: bool) {}
    /// The held pointer moved by this much, in logical pixels.
    fn motion(&mut self, _dx: f32, _dy: f32) {}
    /// It showed something from GIPHY, whose mark the app then shows.
    fn giphy(&self) -> bool {
        false
    }
    /// The devices it may ask for, in the web's order, and whether each is in
    /// use now.
    fn devices(&self) -> Vec<(Device, bool)> {
        vec![]
    }
    /// The device it asks the person for, with the question's number.
    fn question(&self) -> Option<(Device, u32)> {
        None
    }
    /// The person's answer to that question.
    fn answer(&mut self, _device: Device, _yes: bool) {}
    /// The person stopped a device it uses.
    fn stop_device(&mut self, _device: Device) {}
    /// It hears the microphone's level, or waits to.
    fn measures(&self) -> bool {
        false
    }
    /// The meter it hears while it `measures`; none where there is no
    /// microphone to hear.
    fn meter(&mut self, _meter: Option<Arc<Meter>>) {}
    /// Whether the call's own camera is on.
    fn call_camera(&mut self, _on: bool) {}
    /// What it wants of the cameras: whom it has a place for, and yours once
    /// you let it. None while it shows none. `me` is your own id.
    fn cameras(&mut self, _me: &str) -> Option<Cameras> {
        None
    }
    /// The voice side was told of `cameras`; false where there is none.
    fn filmed(&mut self, _heard: bool) {}
    /// Stops what runs for it, which has `patience` to close: for the app's
    /// exit. What it gives back hears once that is gone. Dropping a body
    /// stops it too, and nobody waits.
    fn stop(&mut self, _patience: std::time::Duration) -> Option<Receiver<()>> {
        None
    }
}

/// The body for what the room task runs.
pub(super) fn body(content: Content, handle: &Handle, pages: &page::Pages) -> Box<dyn Body> {
    match content {
        Content::Quiz(board) => Box::new(quiz::Quiz::new(board, &handle.title)),
        Content::Page(p) => Box::new(page::PageBody::new(p, handle, pages)),
    }
}
