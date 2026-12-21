//! The encryption pane. Until it is drawn here it opens the private
//! conversations, where the conversation key and recovery backup live.
//!
//! The pane receives the content column as a `Pane` and pushes its own rows,
//! controls and text. A control is a `Target::Slot(Page::Encryption, n)` with
//! any `n` the pane chooses; pressing it calls `encryption_action` and drawing
//! it calls `paint_encryption_item`. Keys reach `encryption_key` before the
//! sheet's own handling and `encryption_dirty` holds the sheet open like
//! unsaved profile changes. The sheet's navigation, guard and layout stay as
//! they are.
use super::pane::{Item, Pane};
use super::*;

impl ChatScene {
    pub(super) fn encryption_pane(&self, p: &mut Pane, _narrow: bool) {
        self.link_pane(p)
    }
    /// A `Target::Slot` of the encryption pane was pressed.
    pub(super) fn encryption_action(&mut self, _id: u16) {}
    /// Draws a `Target::Slot` of the encryption pane; false leaves it to the
    /// sheet's own painting.
    pub(super) fn paint_encryption_item(&self, _s: &mut Surface, _item: &Item, _hot: bool) -> bool {
        false
    }
    /// A key or typed text while the sheet is open; true when it was used.
    pub(super) fn encryption_key(&mut self, _e: &Event) -> bool {
        false
    }
    /// Unsaved input, such as a half-typed PIN, that should keep the sheet open.
    pub(super) fn encryption_dirty(&self) -> bool {
        false
    }
}
