//! The security and sessions panes. Until they are drawn here they open the
//! native security dialogs as launch rows.
//!
//! Each pane receives the content column as a `Pane` and pushes its own rows,
//! controls and text. A control is a `Target::Slot(page, n)` with any `n`
//! the pane chooses; pressing it calls `security_action` and drawing it calls
//! `paint_security_item`. The sheet's navigation, guard and layout stay as
//! they are.
use super::pane::{Item, Pane};
use super::*;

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
}
