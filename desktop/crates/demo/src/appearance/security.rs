//! The security and sessions panes, laid out by `settings_security`.
//!
//! Each pane receives the content column as a `Pane`. Its sections become the
//! sheet's groups, rules, text and icons; its buttons and text boxes become
//! `Target::Slot(page, id)` controls, with the id from
//! `settings_security::Target::id`. Pressing one calls `security_action` and
//! drawing one calls `paint_security_item`. Keys reach `security_key` before
//! the sheet's own handling, answers for the active room pass
//! `security_result` first, and `security_dirty` holds the sheet open while a
//! change runs. Step dialogs are drawn over the sheet and take its input
//! while open.
use super::pane::{Decor, Item, Pane, Target};
use super::*;
use crate::settings_security::{self as account, Piece};
use stellarr_client::chat_ops::ResultView;
use stellarr_ui::text::Face;

fn shown(page: Page) -> Option<account::Page> {
    match page {
        Page::Security => Some(account::Page::Login),
        Page::Sessions => Some(account::Page::Sessions),
        _ => None,
    }
}
fn sheet_page(page: account::Page) -> Page {
    match page {
        account::Page::Login => Page::Security,
        account::Page::Sessions => Page::Sessions,
    }
}

impl ChatScene {
    /// "Logowanie i bezpieczeństwo": password, e-mail, MFA and recovery codes.
    pub(super) fn security_pane(&self, p: &mut Pane, _narrow: bool) {
        self.account_pane(Page::Security, p)
    }
    /// "Sesje i urządzenia": signed-in devices and the security history.
    pub(super) fn sessions_pane(&self, p: &mut Pane, _narrow: bool) {
        self.account_pane(Page::Sessions, p)
    }
    fn account_pane(&self, page: Page, p: &mut Pane) {
        let Some(pane) = shown(page) else { return };
        let (pieces, bottom) = self.security_pieces(pane, p.x, p.y, p.width);
        let end = p.end();
        let controls: Vec<Rect> = pieces
            .iter()
            .filter_map(Piece::target)
            .map(|c| c.0)
            .collect();
        // Text and icons inside a button are painted with it.
        let free = |x: i32, y: i32| !controls.iter().any(|r| r.contains(x, y));
        for piece in &pieces {
            match piece {
                Piece::Card(r) => p.decor.push(Decor::Group(*r)),
                Piece::Rule(r) => p.decor.push(Decor::Rule(*r)),
                Piece::Text(x, y, text, size, color) if free(*x, *y) => p.decor.push(Decor::Text(
                    *x,
                    *y,
                    end,
                    text.clone().into(),
                    Face::regular(*size),
                    *color,
                )),
                Piece::Icon(name, x, y, size, color) if free(*x, *y) => {
                    p.decor.push(Decor::Icon(*x, *y, *size, name, *color))
                }
                Piece::Meter(r, score) => {
                    for (bar, color) in account::meter(*r, *score) {
                        p.decor.push(Decor::Bar(bar, color))
                    }
                }
                other => {
                    if let Some((r, t)) = other.target() {
                        p.item(r, Target::Slot(page, t.id()), "")
                    }
                }
            }
        }
        p.y = bottom;
        self.keep_security_pieces(pieces);
    }
    /// A `Target::Slot` of the security or sessions pane was pressed.
    pub(super) fn security_action(&mut self, _page: Page, id: u16) {
        if let Some(t) = account::Target::from_id(id) {
            self.security_activate(t)
        }
    }
    /// Draws a `Target::Slot` of the security or sessions pane; false leaves
    /// it to the sheet's own painting.
    pub(super) fn paint_security_item(&self, s: &mut Surface, item: &Item, hot: bool) -> bool {
        let Target::Slot(_, id) = item.target else {
            return false;
        };
        let Some(t) = account::Target::from_id(id) else {
            return false;
        };
        let focused = self.appearance.focus == Some(item.target);
        self.paint_security_control(s, t, item.rect, focused, hot)
    }
    /// A key or typed text while the sheet is open; true when it was used.
    pub(super) fn security_key(&mut self, e: &Event) -> bool {
        self.security_input(e)
    }
    /// A worker answer for room `i`; `None` when the pane took it.
    pub(super) fn security_result(&mut self, i: usize, result: ResultView) -> Option<ResultView> {
        // The worker answers in the order it was asked, and opening the sheet
        // asks for the profile before a pane asks for its list: an error that
        // comes while the profile still waits is the profile's.
        if matches!(result, ResultView::Error(_))
            && self.appearance.profile.waiting == Some(i)
            && !self.security_waiting()
        {
            return Some(result);
        }
        self.account_result(result)
    }
    /// A change on the worker or an open step dialog keeps the sheet open.
    pub(super) fn security_dirty(&self) -> bool {
        self.security_waiting() || self.security_cursor().is_some()
    }

    /// Opens the sheet on one of the panes.
    pub(crate) fn open_security(&mut self, page: account::Page) {
        self.tools = Default::default();
        self.open_settings(Some(sheet_page(page)));
    }
    /// The sheet on `page` again, after a new session rebuilt the scene.
    pub(crate) fn show_security(&mut self, page: account::Page) {
        self.open_settings(Some(sheet_page(page)));
        if self.security_waiting() {
            // The change's next step takes the one action slot, so the profile
            // is not asked for now; its pane offers to load it again.
            self.action = None;
            self.appearance.profile.waiting = None;
        }
    }
    /// The pane the open sheet shows, if it is one of these.
    pub(crate) fn security_page(&self) -> Option<account::Page> {
        self.appearance
            .open
            .then(|| shown(self.appearance.page))
            .flatten()
    }
    /// The pane control the sheet's keyboard is on.
    pub(crate) fn sheet_focus(&self) -> Option<account::Target> {
        match self.appearance.focus {
            Some(Target::Slot(page, id)) if shown(page).is_some() => account::Target::from_id(id),
            _ => None,
        }
    }
    /// Moves the sheet's keyboard to a pane control, or off it.
    pub(crate) fn focus_security(&mut self, target: Option<account::Target>) {
        let page = self.appearance.page;
        self.appearance.focus = target.map(|t| Target::Slot(page, t.id()));
    }
    /// Where the sheet shows a pane control, scrolled into view first as a
    /// person would scroll to it.
    #[cfg(test)]
    pub(crate) fn security_control(&mut self, target: account::Target) -> Option<Rect> {
        let wanted = Target::Slot(self.appearance.page, target.id());
        let l = self.settings_layout();
        let item = l.items.iter().find(|i| i.target == wanted)?;
        self.appearance.scroll = l.bring(item.rect);
        let l = self.settings_layout();
        l.items.iter().find(|i| i.target == wanted).map(|i| i.rect)
    }
    /// Goes to another pane of the sheet, as its navigation does.
    #[cfg(test)]
    pub(crate) fn leave_security(&mut self) {
        self.activate_setting(Target::Nav(Page::Privacy))
    }
    #[cfg(test)]
    pub(crate) fn scroll_security(&mut self, y: i32) {
        self.appearance.scroll = y
    }
    /// The pane controls the sheet shows now.
    #[cfg(test)]
    pub(crate) fn security_controls(&self) -> Vec<account::Target> {
        self.settings_layout()
            .items
            .iter()
            .filter_map(|i| match i.target {
                Target::Slot(_, id) => account::Target::from_id(id),
                _ => None,
            })
            .collect()
    }
}
