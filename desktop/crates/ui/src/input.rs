//! Window-system-independent input. Coordinates and scroll deltas are in surface pixels.
#[derive(Debug)]
pub enum Event {
    Move(i32, i32),
    Leave,
    Down,
    Up,
    /// Secondary button press at the last pointer position.
    Secondary,
    Scroll(i64),
    Tab {
        reverse: bool,
    },
    Text(String),
    Preedit(String),
    Key(Key),
    Blur,
    Drop(std::path::PathBuf),
    Extend(Key),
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
