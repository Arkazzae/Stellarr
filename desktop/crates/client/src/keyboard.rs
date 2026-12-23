//! Whether a chosen key is down, whichever window has the keyboard. The
//! system is asked about that key and then forgotten: nothing here listens
//! for keys, keeps one or writes one down. Keys are named by the numbers
//! their system gives them, as winit's scancodes are.
#[cfg_attr(windows, path = "keyboard/windows.rs")]
#[cfg_attr(target_os = "macos", path = "keyboard/macos.rs")]
#[cfg_attr(target_os = "linux", path = "keyboard/x11.rs")]
#[cfg_attr(
    not(any(windows, target_os = "macos", target_os = "linux")),
    path = "keyboard/none.rs"
)]
mod system;

/// The modifiers held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

/// How the system lets an app ask about a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    /// No leave is needed.
    Free,
    /// The person gives it in the system's settings, and has or has not.
    Asked(bool),
    /// It does not answer: a Wayland desktop, which has a way of its own.
    No,
}
/// Asked on a thread that may wait: X11's answer comes from its server.
/// `wayland` says that the app's own windows are Wayland's.
pub fn leave(wayland: bool) -> Leave {
    system::leave(wayland)
}
/// Has the system ask the person, where it needs a leave.
#[cfg(target_os = "macos")]
pub use system::{ask, open_settings};

/// The keyboard as the system answers for it.
pub struct Keyboard(system::Keyboard);
impl Keyboard {
    pub fn open() -> Option<Self> {
        system::Keyboard::open().map(Self)
    }
    /// Which of these keys are down, in their order; none is for a key the
    /// system has no number for. Nothing at all when it does not answer.
    pub fn down(&mut self, keys: &[Option<u32>]) -> Option<Vec<bool>> {
        self.0.down(keys)
    }
    pub fn held(&mut self) -> Option<Held> {
        self.0.held()
    }
}
