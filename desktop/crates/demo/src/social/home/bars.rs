//! The scroll bars of this side, the server side's: beside the servers, the
//! rail's list, the Friends page and the people around. A thumb can be held
//! and dragged, and a press past it turns a page.
use super::*;
use crate::shell::{Bar, Scrolled};

/// What scrolls on this side, apart from a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::social) enum List {
    Servers,
    Rail,
    Page,
    Nearby,
}
use List::*;

impl ChatScene {
    /// None while everything fits.
    pub(in crate::social) fn side_bar(&self, list: List) -> Option<Bar> {
        let page = self.social.conversation.is_none();
        let (view, most, at) = match list {
            Servers if self.dm_rail_shown() => return self.scroll_bar(Scrolled::Servers),
            Rail if self.dm_rail_shown() => (
                self.rail_view(),
                self.rail_max_scroll(),
                self.dm_rail_scroll(),
            ),
            Page if page => (self.page_view(), self.page_max(), self.page_scroll()),
            Nearby if page => (self.nearby_view()?, self.nearby_max(), self.nearby_scroll()),
            _ => return None,
        };
        let tall = view.height as i32 + most;
        (most > 0 && view.height > 0).then_some(Bar { view, tall, at })
    }
    fn side_scroll_to(&mut self, list: List, at: i32) {
        let home = &mut self.social.home;
        match list {
            Servers => self.shell.server_y = at,
            Rail => home.rail_scroll = at,
            Page => home.page = at,
            Nearby => home.nearby = at,
        }
        self.settle()
    }
    /// The bar whose list is under the pointer.
    fn side_pointed(&self) -> Option<(List, Bar)> {
        let bars = [Servers, Rail, Page, Nearby].into_iter();
        bars.filter_map(|list| Some((list, self.side_bar(list)?)))
            .find(|(_, bar)| self.over(bar.view))
    }
    /// Takes the pointer while it holds a thumb, and a press on a bar.
    pub(super) fn side_bar_event(&mut self, e: &Event) -> bool {
        if let Some((list, grab)) = self.social.home.held {
            match e {
                Event::Move(x, y) => {
                    self.pointer = Some((*x, *y));
                    if let Some(bar) = self.side_bar(list) {
                        self.side_scroll_to(list, bar.under(y - grab))
                    }
                }
                // Out of the window it still holds.
                Event::Leave => {}
                Event::Up | Event::Down | Event::Blur => {
                    self.social.home.held = None;
                    self.social.hover = self.under_pointer();
                    return matches!(e, Event::Up);
                }
                _ => return false,
            }
            return true;
        }
        if !matches!(e, Event::Down)
            || self.social.friends.menu.is_some()
            || !matches!(self.under_pointer(), None | Some(Button::Scrim))
        {
            return false;
        }
        let (Some((x, y)), Some((list, bar))) = (self.social.home.mouse, self.side_pointed())
        else {
            return false;
        };
        if !bar.track().contains(x, y) {
            return false;
        }
        if bar.thumb().contains(x, y) {
            self.social.home.held = Some((list, y - bar.thumb().y));
            self.social.hover = None;
        } else {
            self.side_scroll_to(list, bar.paged(y))
        }
        true
    }
    /// The page's mark and the servers' always show; those of the rail and of
    /// the people around only under the pointer or with the keyboard in them,
    /// as `:hover` and `:focus-within` have it.
    pub(in crate::social) fn paint_side_bar(&self, s: &mut Surface, list: List) {
        let Some(bar) = self.side_bar(list) else {
            return;
        };
        let home = &self.social.home;
        let held = home.held.is_some_and(|(held, _)| held == list);
        let inside = |b: &Button| match list {
            Rail => self.rail_place(b).is_some(),
            _ => self.nearby_place(b).is_some(),
        };
        let shown = matches!(list, Servers | Page)
            || held
            || self.over(bar.view)
            || home.focus.as_ref().is_some_and(inside)
            || list == Rail && home.find;
        if !shown {
            return;
        }
        let ink = if held || self.rests_on(bar.thumb(), bar.view) {
            self.appearance.tones.line_strong
        } else {
            LINE
        };
        s.fill(bar.mark(), ink)
    }
}
