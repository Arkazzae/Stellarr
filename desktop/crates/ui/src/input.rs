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
    /// The same in pages of what is under the pointer, where Windows is set
    /// to scroll one screen at a time.
    WheelPage(f64),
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
    /// To the next text field of a form, or to the one before. It moves
    /// through no other controls.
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
    /// The person pastes into a target that takes raw keys. The words on the
    /// clipboard; none when it holds something else.
    Paste(String),
}

impl Event {
    /// The event with its key alone, see [`Key::near`].
    pub fn near(self) -> Self {
        match self {
            Event::Key(key) => Event::Key(key.near()),
            Event::Extend(key) => Event::Extend(key.near()),
            event => event,
        }
    }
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
    /// An arrow, Home, End, Backspace or Delete that goes further than by a
    /// letter or a line, as Ctrl makes it.
    Far(Far),
}
/// How far a key goes in what is written.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum Far {
    WordLeft,
    WordRight,
    /// To the paragraph above, and to the one below.
    ParagraphUp,
    ParagraphDown,
    /// To where the text begins, and to where it ends.
    Top,
    Bottom,
    /// Takes away back to a word's start, or on to its end.
    EraseWord,
    DeleteWord,
    /// Takes away back to the line's start, or on to its end.
    EraseLine,
    DeleteLine,
}
impl Key {
    /// The key alone, for what has no words: a list, a slider, a page.
    pub fn near(self) -> Self {
        let Key::Far(far) = self else { return self };
        match far {
            Far::WordLeft => Key::Left,
            Far::WordRight => Key::Right,
            Far::ParagraphUp => Key::Up,
            Far::ParagraphDown => Key::Down,
            Far::Top => Key::Home,
            Far::Bottom => Key::End,
            Far::EraseWord | Far::EraseLine => Key::Backspace,
            Far::DeleteWord | Far::DeleteLine => Key::Delete,
        }
    }
    /// The key in a field that shows dots. They are one word, so that it
    /// never tells where the words behind them are.
    pub fn veiled(self) -> Self {
        match self {
            Key::Far(Far::WordLeft) => Key::Far(Far::Top),
            Key::Far(Far::WordRight) => Key::Far(Far::Bottom),
            Key::Far(Far::EraseWord) => Key::Far(Far::EraseLine),
            Key::Far(Far::DeleteWord) => Key::Far(Far::DeleteLine),
            key => key,
        }
    }
    /// It goes by the lines a field shows.
    pub fn by_line(self) -> bool {
        let far = [
            Far::ParagraphUp,
            Far::ParagraphDown,
            Far::EraseLine,
            Far::DeleteLine,
        ];
        matches!(self, Key::Up | Key::Down | Key::Home | Key::End)
            || matches!(self, Key::Far(f) if far.contains(&f))
    }
    /// It takes away what is written.
    pub fn erases(self) -> bool {
        matches!(self.near(), Key::Backspace | Key::Delete)
    }
}
/// Whose rules the keys of a field follow.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum System {
    Linux,
    Windows,
    Mac,
}
impl System {
    /// The one the app runs on.
    pub const HERE: Self = if cfg!(target_os = "windows") {
        Self::Windows
    } else if cfg!(target_os = "macos") {
        Self::Mac
    } else {
        Self::Linux
    };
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
