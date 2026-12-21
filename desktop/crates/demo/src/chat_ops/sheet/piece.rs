//! What a pane lays out and paints itself, where the shared blocks have no
//! shape for it.
use super::frame::Frame;
use super::*;
use crate::controls::State;

/// A row of a card, or a strip between two of them.
pub(super) trait Piece {
    /// Adds itself to `f` from the top left of `at`, as wide as `at`, and
    /// says how high it came out.
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32;
    /// Whether it counts as a row of its card, with a rule between it and
    /// the row before it.
    fn ruled(&self) -> bool {
        true
    }
    /// What it says, for the tests.
    #[cfg(test)]
    fn words(&self) -> String {
        String::new()
    }
}
/// What a piece paints itself, laid out already.
pub(super) trait Drawn {
    /// It is `hot` while the pointer is on `r` and nothing covers it there,
    /// and draws its own ring while it has the keyboard.
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State);
    /// How a reader meets it, for one that can be pressed.
    fn said(&self) -> Said {
        Said::default()
    }
}
/// A button by its name, with whether it is open and what it then shows, for
/// one that opens.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Said {
    pub name: String,
    pub open: Option<bool>,
    pub detail: String,
    /// It cannot be used now.
    pub off: bool,
}
