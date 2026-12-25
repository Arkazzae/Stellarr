//! The emoji grid over a message's field, the channel's, a thread's or a
//! conversation's: where it stands, how it shares the keys and the presses
//! with the field, and what a pick does to the draft (`Composer.tsx`,
//! `useComposerPopovers.ts`). It is no dialog: everything beside it still
//! takes the pointer.
use super::*;
use crate::channel_panel::Keys;
use crate::social::{EmojiField, EmojiPlace};
#[cfg(test)]
mod tests;

impl ChatScene {
    /// The field a grid would open over now.
    fn emoji_field(&self) -> Option<EmojiField> {
        if self.social.open {
            return self.dm_open_id().map(|id| EmojiField::Direct(id.into()));
        }
        Some(EmojiField::Room(match self.panel.reply_target() {
            Some((room, root)) => chips::Place {
                room,
                thread: Some(root),
            },
            None => self.active.into(),
        }))
    }
    /// The open grid stands over a conversation's field.
    fn emoji_direct(&self) -> bool {
        matches!(self.emoji.field(), Some(EmojiField::Direct(_)))
    }
    /// Where the open grid stands: on whatever stands on its field.
    pub(crate) fn field_emoji_place(&self) -> EmojiPlace {
        let keys = self.emoji.searching();
        if self.emoji_direct() {
            return self.dm_emoji_place(keys);
        }
        self.emoji_over(self.popover_corner(), keys)
    }
    /// The grid over a message's field has the keys, and the field has not.
    pub(crate) fn grid_has_keys(&self) -> bool {
        self.emoji.field().is_some() && !self.emoji.away()
    }
    /// Whether the open grid or the month lies over `(x, y)`, and not what is
    /// under them.
    pub(crate) fn field_pop_covers(&self, x: i32, y: i32) -> bool {
        let month = if self.social.open {
            self.dm_when_card()
        } else {
            self.later_when_card()
        };
        self.emoji.field().is_some() && self.field_emoji_place().rect.contains(x, y)
            || month.is_some_and(|card| card.frame.contains(x, y))
    }
    /// The smiley: opens the grid over its field, or closes it.
    pub(crate) fn toggle_emoji(&mut self) {
        if self.emoji.is_open() {
            return self.emoji.close();
        }
        let Some(field) = self.emoji_field() else {
            return;
        };
        let touch = self.shell.coarse;
        self.emoji.open_over(field, touch);
        if !touch {
            // The search has the keys, so the field shows none.
            self.keys_to_emoji()
        }
        if self.live.is_some() {
            self.action = Some(Action::Social(stellarr_client::social::Op::Emoji));
        }
    }
    pub(crate) fn keys_to_emoji(&mut self) {
        if self.emoji_direct() {
            self.dm_keys_to_emoji()
        } else {
            self.focus.focused = None;
            self.panel.keys(Keys::Elsewhere);
        }
    }
    /// The grid leaves with its field, and before anything that covers it.
    pub(crate) fn settle_emoji(&mut self) {
        let Some(field) = self.emoji.field() else {
            return;
        };
        let panel = &self.panel;
        // An emoji is not code.
        let shut = match field {
            // A call beside the conversation's field leaves it there.
            EmojiField::Direct(_) => self.dm_emoji_shut(),
            EmojiField::Room(_) if self.shell.media_open || self.overlay() => true,
            EmojiField::Room(place) if place.thread.is_some() => {
                self.shell.drawer || self.thread_draft().is_some_and(Draft::is_code)
            }
            EmojiField::Room(_) => {
                self.shell.drawer
                    || self.no_text()
                    || self.room().draft.is_code()
                    || panel.open && !panel.reading() && !panel.docked(self.geometry.w)
            }
        };
        if Some(field) != self.emoji_field().as_ref()
            || shut
            || self.shell.card.is_some()
            || self.tools.is_open()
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
        let direct = self.emoji_direct();
        let at = if direct {
            self.dm_pointer()
        } else {
            self.pointer
        };
        let inside = at.is_some_and(|(x, y)| place.rect.contains(x, y));
        match e {
            Event::Move(x, y) => {
                self.emoji.input(e, place, &mut self.clicks);
                if !place.rect.contains(*x, *y) {
                    return false;
                }
                // What lies under the grid is no longer pointed at.
                self.pointer = Some((*x, *y));
                if direct {
                    self.dm_pointer_covered(*x, *y)
                } else {
                    self.panel.unpoint();
                    self.leave_page();
                }
                return true;
            }
            Event::Leave | Event::Blur => {
                self.emoji.input(e, place, &mut self.clicks);
                return false;
            }
            Event::Down | Event::Secondary if !inside => {
                // Beside a phone's sheet a clear layer takes the press.
                let sheet = self.geometry.w < 768;
                // The smiley closes it itself.
                if sheet || !at.is_some_and(|at| self.over_smiley(at)) {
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
                if let Some((x, y)) = at {
                    let there = Event::Move(x, y);
                    self.emoji.input(&there, place, &mut self.clicks);
                }
            }
            Event::Scroll(_) => {}
            // Written on in the field, with the grid still open.
            _ if self.emoji.away() => return false,
            Event::Key(_)
            | Event::Extend(_)
            | Event::Text(_)
            | Event::Tab { .. }
            | Event::Preedit(_) => {}
            _ => return false,
        }
        if let Some(value) = self.emoji.input(e, place, &mut self.clicks) {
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
        if self.emoji_direct() {
            self.insert_dm_emoji(value, write)
        } else if self.panel.reading() {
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
    fn over_smiley(&self, (x, y): (i32, i32)) -> bool {
        if self.emoji_direct() {
            return self.dm_smiley().is_some_and(|r| r.contains(x, y));
        }
        let slots = if self.panel.reading() {
            &self.thread_box(self.thread_rect()).slots
        } else {
            &self.geometry.slots
        };
        slots
            .iter()
            .any(|(c, r)| *c == Control::Emoji && r.contains(x, y))
    }
    pub(crate) fn paint_field_emoji(&self, s: &mut Surface) {
        if self.emoji.field().is_some() {
            let place = self.field_emoji_place();
            let ink = self.emoji_ink(s);
            self.emoji.draw(s, place, &ink, &self.images.emoji);
        }
    }
    fn focus_smiley(&mut self) {
        if self.social.open {
            self.focus_dm_smiley()
        } else if self.panel.reading() {
            self.focus = Focus::default();
            self.panel.keys(Keys::Smiley);
        } else {
            self.focus.focused = Some(Control::Emoji);
        }
    }
}
