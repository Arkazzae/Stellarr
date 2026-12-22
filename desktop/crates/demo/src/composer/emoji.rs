//! The emoji grid over the channel's and a thread's field: where it stands,
//! how it shares the keys and the presses with the field, and what a pick
//! does to the draft (`Composer.tsx`, `useComposerPopovers.ts`). It is no
//! dialog: everything beside it still takes the pointer.
use super::*;
use crate::channel_panel::Keys;
use crate::social::EmojiPlace;
#[cfg(test)]
mod tests;

impl ChatScene {
    /// The field a grid would open over now.
    fn emoji_field(&self) -> chips::Place {
        match self.panel.reply_target() {
            Some((room, root)) => chips::Place {
                room,
                thread: Some(root),
            },
            None => self.active.into(),
        }
    }
    /// Where the open grid stands: on whatever stands on its field.
    pub(crate) fn field_emoji_place(&self) -> EmojiPlace {
        self.emoji_over(self.popover_corner(), self.emoji.searching())
    }
    /// Whether the open grid lies over `(x, y)`, and not what is under it.
    pub(crate) fn emoji_covers(&self, x: i32, y: i32) -> bool {
        self.emoji.field().is_some() && self.field_emoji_place().rect.contains(x, y)
    }
    /// The smiley: opens the grid over its field, or closes it.
    pub(crate) fn toggle_emoji(&mut self) {
        if self.emoji.is_open() {
            return self.emoji.close();
        }
        let touch = self.shell.coarse;
        self.emoji.open_over(self.emoji_field(), touch);
        if !touch {
            // The search has the keys, so the field shows none.
            self.focus.focused = None;
            self.panel.keys(Keys::Elsewhere);
        }
        if self.live.is_some() {
            self.action = Some(Action::Social(stellarr_client::social::Op::Emoji));
        }
    }
    /// The grid leaves with its field, and before anything that covers it.
    pub(crate) fn settle_emoji(&mut self) {
        let Some(field) = self.emoji.field() else {
            return;
        };
        // An emoji is not code.
        let shut = if field.thread.is_some() {
            self.thread_draft().is_some_and(Draft::is_code)
        } else {
            self.no_text() || self.room().draft.is_code()
        };
        if *field != self.emoji_field()
            || shut
            || self.panel.open && !self.panel.reading() && !self.panel.docked(self.geometry.w)
            || self.shell.drawer
            || self.shell.card.is_some()
            || self.shell.media_open
            || self.overlay()
            || self.tools.is_open()
            || self.social.open
            || self.sheet.open
            || self.appearance.open
        {
            self.emoji.close()
        }
    }
    /// The open grid's share of the input. False lets it go on to the
    /// field and the rest of the window.
    pub(crate) fn field_emoji_event(&mut self, e: &Event) -> bool {
        if self.emoji.field().is_none() {
            return false;
        }
        let place = self.field_emoji_place();
        let inside = self.pointer.is_some_and(|(x, y)| place.rect.contains(x, y));
        match e {
            Event::Move(x, y) => {
                self.emoji.event(e, place);
                if !place.rect.contains(*x, *y) {
                    return false;
                }
                // What lies under the grid is no longer pointed at.
                self.pointer = Some((*x, *y));
                self.panel.unpoint();
                self.refresh();
                return true;
            }
            Event::Leave | Event::Blur => {
                self.emoji.event(e, place);
                return false;
            }
            Event::Down | Event::Secondary if !inside => {
                // Beside a phone's sheet a clear layer takes the press.
                let sheet = self.geometry.w < 768;
                // The smiley closes it itself.
                if sheet || !self.over_smiley() {
                    self.emoji.close();
                }
                return sheet;
            }
            Event::Secondary => return true,
            Event::Up => {
                if !self.emoji.pressed() {
                    return inside;
                }
            }
            Event::Scroll(_) if !inside => return false,
            Event::Key(_) | Event::Tab { .. } if self.emoji.composing() => return true,
            Event::Key(Key::Escape) if self.emoji.away() && self.suggesting() => return false,
            Event::Key(Key::Escape) => {
                self.emoji.close();
                self.focus_smiley();
                return true;
            }
            Event::Down => {
                // It may have opened under a pointer that has not moved.
                if let Some((x, y)) = self.pointer {
                    self.emoji.event(&Event::Move(x, y), place);
                }
            }
            Event::Scroll(_) => {}
            // Written on in the field, with the grid still open.
            _ if self.emoji.away() => return false,
            Event::Key(_) | Event::Text(_) | Event::Tab { .. } | Event::Preedit(_) => {}
            Event::Extend(_) => return true,
            _ => return false,
        }
        if let Some(value) = self.emoji.event(e, place) {
            self.pick_emoji(&value);
        }
        if let Some(source) = self.emoji.take_preview() {
            self.emoji_gallery(source);
        }
        true
    }
    /// `insertEmoji`: into the draft at its caret, which has the keys again.
    fn pick_emoji(&mut self, value: &str) {
        self.remember_emoji(value);
        let write = self.emoji.away();
        if self.panel.reading() {
            self.insert_thread_emoji(value);
            if write {
                self.panel.keys(Keys::Field);
            }
        } else {
            self.rooms[self.active].draft.insert_apart(value);
            if write {
                self.focus.focused = Some(Control::Input);
            }
            self.relayout();
        }
    }
    fn over_smiley(&self) -> bool {
        let Some((x, y)) = self.pointer else {
            return false;
        };
        let slots = if self.panel.reading() {
            &self.thread_box(self.thread_rect()).slots
        } else {
            &self.geometry.slots
        };
        slots
            .iter()
            .any(|(c, r)| *c == Control::Emoji && r.contains(x, y))
    }
    fn focus_smiley(&mut self) {
        if self.panel.reading() {
            self.focus = Focus::default();
            self.panel.keys(Keys::Smiley);
        } else {
            self.focus.focused = Some(Control::Emoji);
        }
    }
}
