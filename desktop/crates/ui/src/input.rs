//! Window-system-independent input. Coordinates and scroll deltas are in surface pixels.
#[derive(Debug)]
pub enum Event {
    Move(i32, i32),
    Leave,
    Down,
    Up,
    /// Secondary button press at the last pointer position.
    Secondary,
    /// Pixels toward the end, to scroll at once: a touchpad's, or a
    /// scripted scroll.
    Scroll(i64),
    /// Pixels to the right, for what is wider than its place.
    Aside(i64),
    /// A mouse wheel's notches in pixels toward the end, which a scene may
    /// ease to as Chrome does, see `animation::ScrollCurve`.
    Wheel(i64),
    /// The same to the right.
    WheelAside(i64),
    /// A finger has held still for a moment: a row under the pointer that can
    /// be dragged comes along with it from now on, until `Up`.
    Lift,
    /// A finger let go at this place while it scrolled, at so many pixels a
    /// second toward the end, see `animation::FlingCurve`. At 0 one that
    /// still runs stops.
    Fling {
        at: (i32, i32),
        velocity: f64,
    },
    Tab {
        reverse: bool,
    },
    Text(String),
    Preedit(String),
    Key(Key),
    Blur,
    Drop(std::path::PathBuf),
    Extend(Key),
    /// A physical key going down or up, for a target that wants every key
    /// as it is, as a game does. Only sent while the scene asks for it; a
    /// press is followed by its usual events.
    Raw(RawKey),
}

/// A key as the keyboard has it: where it is, what it types with the
/// layout, and whether it went down or came up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawKey {
    /// The web's `KeyboardEvent.code` of the physical key, such as `KeyW`,
    /// `ArrowUp`, `Space` or `ShiftLeft`.
    pub code: String,
    /// What it types with the layout, `KeyboardEvent.key`; None for keys
    /// that type nothing.
    pub key: Option<String>,
    pub down: bool,
    /// The system repeats a key held down.
    pub repeat: bool,
    /// [`modifiers`] held with it.
    pub modifiers: u8,
}

/// The modifier bits of a [`RawKey`].
pub mod modifiers {
    pub const SHIFT: u8 = 1;
    pub const CONTROL: u8 = 1 << 1;
    pub const ALT: u8 = 1 << 2;
    pub const META: u8 = 1 << 3;
}
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    Submit,
    Enter,
    Talk(bool),
    VoiceMute,
    VoiceDeafen,
    VoiceLeave,
    VoiceStopVideo,
    VoicePanel,
    VoiceCommand(u8),
    Find,
    SelectAll,
    Copy,
    Cut,
    Undo,
    Redo,
    Bold,
    Italic,
    Strike,
    Code,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Escape,
    /// The context menu key or Shift+F10, for the focused control.
    Menu,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum Cursor {
    Default,
    Pointer,
    Text,
    /// Over what can be carried, and while it is.
    Grab,
    Grabbing,
    /// Over a corner that sizes a box down and to the right.
    ResizeCorner,
    /// Over what makes a box taller or lower.
    ResizeHeight,
    /// Over a picture that opens large.
    ZoomIn,
}

#[derive(Default, Debug)]
pub struct Focus<T> {
    pub focused: Option<T>,
    pub hovered: Option<T>,
    pub pressed: Option<T>,
}
impl<T: Copy + Eq> Focus<T> {
    pub fn press(&mut self) {
        self.focused = self.hovered;
        self.pressed = self.hovered;
    }
    pub fn release(&mut self) -> Option<T> {
        self.pressed.take().filter(|&id| self.hovered == Some(id))
    }
}
