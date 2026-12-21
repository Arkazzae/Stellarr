//! The security and sessions panes. Until they are drawn here they open the
//! native security dialogs as launch rows.
//!
//! Each pane receives the content column as a `Pane` and pushes its own rows,
//! controls and text. A control is a `Target::Slot(page, n)` with any `n`
//! the pane chooses; pressing it calls `security_action` and drawing it calls
//! `paint_security_item`. Keys reach `security_key` before the sheet's own
//! handling, answers for the active room pass `security_result` first, and
//! `security_dirty` holds the sheet open like unsaved profile changes. The
//! sheet's navigation, guard and layout stay as they are.
use super::pane::{Item, Pane};
use super::*;
use stellarr_client::chat_ops::ResultView;

impl ChatScene {
    /// "Logowanie i bezpieczeństwo": password, e-mail, MFA and recovery codes.
    pub(super) fn security_pane(&self, p: &mut Pane, _narrow: bool) {
        self.link_pane(p)
    }
    /// "Sesje i urządzenia": signed-in devices and the security history.
    pub(super) fn sessions_pane(&self, p: &mut Pane, _narrow: bool) {
        self.link_pane(p)
    }
    /// A `Target::Slot` of the security or sessions pane was pressed.
    pub(super) fn security_action(&mut self, _page: Page, _id: u16) {}
    /// Draws a `Target::Slot` of the security or sessions pane; false leaves
    /// it to the sheet's own painting.
    pub(super) fn paint_security_item(&self, _s: &mut Surface, _item: &Item, _hot: bool) -> bool {
        false
    }
    /// A key or typed text while the sheet is open; true when it was used.
    pub(super) fn security_key(&mut self, _e: &Event) -> bool {
        false
    }
    /// A worker answer for room `i`; `None` when the pane took it.
    pub(super) fn security_result(&mut self, _i: usize, result: ResultView) -> Option<ResultView> {
        Some(result)
    }
    /// Unsaved input that should keep the sheet open.
    pub(super) fn security_dirty(&self) -> bool {
        false
    }
}
