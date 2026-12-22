//! The channel's message layer over the thread's messages, as the web's
//! thread draws its transcript with the channel's `MessageEntry`: the
//! toolbar over the message the pointer or the keyboard is on, the wash
//! under it, and the reaction picker it raises.
use super::*;
use crate::chat_ops::{EventPart, EventPlace, PollPart, PollPlace};
use crate::transcript::{BarKey, Button, EditPart, Source, bar_layout};

/// What of a message's entry the pointer is on: one of its toolbar's
/// buttons, the toolbar between them, one of its reaction chips, a part of
/// its poll or its event, or a part of the editor rewriting it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Button(Button),
    Bar,
    Chip(u8),
    Poll(PollPart),
    /// A part of its event, where it is drawn: its menu opens there.
    Event(EventPart, Rect),
    Edit(EditPart),
}

impl Reader {
    /// Message `n`'s ID.
    pub(super) fn id(&self, n: usize) -> Option<&str> {
        self.rows.get(n)?.wire().map(|m| m.id.as_str())
    }
    /// Message `n`'s chips where they are drawn: at the foot of what is
    /// under its text, wrapped at the column as in the channel.
    pub(super) fn chips(&self, b: Rect, n: usize, style: Type) -> Vec<Rect> {
        let Some(row) = self.rows.get(n) else {
            return vec![];
        };
        let area = self.extra(b, n, style);
        let column = column(b);
        let top = area.y + area.height as i32 - row.chip_height(column) as i32;
        row.chip_layout(column)
            .into_iter()
            .map(|r| Rect::new(area.x + r.x, top + 6 + r.y, r.width, r.height))
            .collect()
    }
    /// The corner of message `n`'s poll and the width it may take.
    fn poll(&self, b: Rect, n: usize, style: Type) -> (i32, i32, u32) {
        let area = self.extra(b, n, style);
        let row = &self.rows[n];
        let pin = 24 * i32::from(row.wire().is_some_and(|m| m.pinned_at.is_some()));
        let files = row.files_height(area.width, style) as i32;
        (area.x, area.y + pin + files, area.width)
    }
    /// The part of message `n`'s poll under `(x, y)`.
    pub(super) fn poll_part(
        &self,
        b: Rect,
        n: usize,
        style: Type,
        (x, y): (i32, i32),
    ) -> Option<PollPart> {
        self.rows[n].poll_card.as_ref()?;
        let (left, top, w) = self.poll(b, n, style);
        let parts = self.rows[n].poll_parts((left, top), w).into_iter();
        { parts }
            .find(|(_, r)| r.contains(x, y))
            .map(|(part, _)| part)
    }
    /// The part of message `n`'s event under `(x, y)`: the card stands
    /// under the poll.
    pub(super) fn event_part(
        &self,
        b: Rect,
        n: usize,
        style: Type,
        (x, y): (i32, i32),
    ) -> Option<(EventPart, Rect)> {
        self.rows[n].event_card.as_ref()?;
        let (left, top, w) = self.poll(b, n, style);
        let top = top + self.rows[n].poll_height(w) as i32;
        let parts = self.rows[n].event_parts((left, top), w).into_iter();
        { parts }.find(|(_, r)| r.contains(x, y))
    }
    /// The row of message `id`.
    pub(super) fn position(&self, id: &str) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| row.wire().is_some_and(|m| m.id == id))
    }
}

impl ChatScene {
    /// The open thread, while it is the open channel's and on screen.
    fn shown_thread(&self) -> Option<&Reader> {
        if !self.panel.open || self.room_in_call() {
            return None;
        }
        self.panel
            .reader
            .as_ref()
            .filter(|t| t.target.0 == self.active)
    }
    /// The message whose toolbar hangs in the thread: the one the picker or
    /// the menu was raised from, else the selected one, else the one under
    /// the pointer, as `ToolbarPresence` decides. A phone has no toolbar.
    pub(crate) fn thread_toolbar_row(&self) -> Option<usize> {
        if self.geometry.compact_actions {
            return None;
        }
        let t = self.shown_thread()?;
        let engaged = match self.engaged() {
            Some((Source::Thread, id)) => t.position(id),
            _ => None,
        };
        engaged
            .or(t.selected)
            .or(t.hover.map(|(n, _)| n))
            .filter(|&n| t.id(n).is_some())
    }
    /// The message washed as the channel's `:hover` and `:focus-within`
    /// wash it.
    fn thread_washed_row(&self) -> Option<usize> {
        let t = self.shown_thread()?;
        t.selected.or(t.hover.map(|(n, _)| n))
    }
    /// The shown toolbar's key: its channel and its message's ID.
    pub(crate) fn thread_bar_key(&self) -> Option<BarKey> {
        let n = self.thread_toolbar_row()?;
        let t = self.panel.reader.as_ref()?;
        Some((t.target.0, t.id(n)?.to_owned()))
    }
    /// Message `n`'s pill and its buttons, over its entry in `b`.
    pub(super) fn thread_bar(&self, b: Rect, n: usize) -> Option<(Rect, Vec<(Button, Rect)>)> {
        let t = self.panel.reader.as_ref()?;
        let row = t.rows.get(n).filter(|row| !row.outgoing())?;
        let slots = self.toolbar_slots_for(row, Source::Thread);
        Some(bar_layout(t.entry(b, n), &slots))
    }
    /// The hanging toolbar's part under `(x, y)`.
    pub(super) fn thread_bar_hit(&self, b: Rect, x: i32, y: i32) -> Option<(usize, Part)> {
        let n = self.thread_toolbar_row()?;
        let (bar, buttons) = self.thread_bar(b, n)?;
        if !bar.contains(x, y) || !b.contains(x, y) {
            return None;
        }
        let part = buttons
            .into_iter()
            .find(|(_, r)| r.contains(x, y))
            .map_or(Part::Bar, |(button, _)| Part::Button(button));
        Some((n, part))
    }
    /// The message under `(x, y)` and its part there: the hanging toolbar
    /// first, which the pointer may leave the entry for, then the entry.
    pub(super) fn thread_hover(&self, b: Rect, x: i32, y: i32) -> Option<(usize, Option<Part>)> {
        if let Some((n, part)) = self.thread_bar_hit(b, x, y) {
            return Some((n, Some(part)));
        }
        let t = self.shown_thread()?;
        if !b.contains(x, y) {
            return None;
        }
        let n = t.row_at(b, y)?;
        if let Some(k) = t
            .chips(b, n, self.appearance.style)
            .iter()
            .position(|r| r.contains(x, y))
        {
            return Some((n, Some(Part::Chip(k as u8))));
        }
        if let Some(part) = t.edit_part(b, n, x, y) {
            return Some((n, Some(Part::Edit(part))));
        }
        if let Some(part) = t.poll_part(b, n, self.appearance.style, (x, y)) {
            return Some((n, Some(Part::Poll(part))));
        }
        if let Some((part, r)) = t.event_part(b, n, self.appearance.style, (x, y)) {
            return Some((n, Some(Part::Event(part, r))));
        }
        t.entry(b, n).contains(x, y).then_some((n, None))
    }
    /// The part of a poll under the pointer in the thread, and its message.
    pub(crate) fn thread_poll_hover(&self) -> Option<(usize, PollPart)> {
        match self.shown_thread()?.hover? {
            (n, Some(Part::Poll(part))) => Some((n, part)),
            _ => None,
        }
    }
    /// Where the thread draws the poll of `row`, whose corner is `area`'s.
    pub(crate) fn thread_poll_place(&self, row: &Row, area: Rect) -> PollPlace {
        let hovered = self.thread_poll_hover().filter(|(n, _)| {
            let t = self.panel.reader.as_ref();
            t.is_some_and(|t| std::ptr::eq(&t.rows[*n], row))
        });
        PollPlace {
            thread: true,
            x: area.x,
            y: area.y,
            w: area.width,
            pointer: self.panel.pointer.filter(|_| hovered.is_some()),
            focus: None,
        }
    }
    /// Where the thread draws the event of `row`, whose corner is `area`'s.
    pub(crate) fn thread_event_place(&self, row: &Row, area: Rect) -> EventPlace {
        let t = self.shown_thread();
        let hovered = t.and_then(|t| match t.hover? {
            (n, Some(Part::Event(..))) => t.rows.get(n),
            _ => None,
        });
        let hovered = hovered.is_some_and(|hovered| std::ptr::eq(hovered, row));
        EventPlace {
            x: area.x,
            y: area.y,
            w: area.width,
            pointer: self.panel.pointer.filter(|_| hovered),
            down: hovered && t.is_some_and(|t| t.down.is_some()),
            focus: None,
        }
    }
    /// The names of those who chose the answer pointed at in the thread,
    /// over its messages.
    pub(super) fn paint_thread_poll_tip(&self, s: &mut Surface, b: Rect, t: &Reader) {
        if let Some((n, _)) = self.thread_poll_hover() {
            let (x, y, w) = t.poll(b, n, self.appearance.style);
            let at = self.thread_poll_place(&t.rows[n], Rect::new(x, y, w, 0));
            self.paint_poll_tip(s, &t.rows[n], &at)
        }
    }
    /// Finds the pointer's message again once the messages moved under it.
    pub(crate) fn rehover_thread(&mut self) {
        if self.panel.reader.is_none() {
            return;
        }
        let b = self.thread_body();
        let hover = self
            .panel
            .pointer
            .and_then(|(x, y)| self.thread_hover(b, x, y));
        if let Some(t) = self.panel.reader.as_mut() {
            t.hover = hover;
        }
    }
    /// Whether the smiley on the toolbar over message `id` is under
    /// `(x, y)`: a press on it closes the picker it opened.
    pub(crate) fn thread_pick_at(&self, x: i32, y: i32, id: &str) -> bool {
        let b = self.thread_body();
        self.thread_bar_hit(b, x, y).is_some_and(|(n, part)| {
            part == Part::Button(Button::Pick)
                && self.panel.reader.as_ref().and_then(|t| t.id(n)) == Some(id)
        })
    }
    /// Runs a toolbar action on message `id`, from the phone's sheet.
    pub(crate) fn press_thread_message(&mut self, id: &str, button: Button) {
        let b = self.thread_body();
        if let Some(n) = self.shown_thread().and_then(|t| t.position(id)) {
            self.press_thread_button(n, button, b)
        }
    }
    /// Presses a button of the toolbar over message `n`.
    pub(super) fn press_thread_button(&mut self, n: usize, button: Button, b: Rect) {
        let Some(id) = self
            .panel
            .reader
            .as_ref()
            .and_then(|t| t.id(n))
            .map(str::to_owned)
        else {
            return;
        };
        match button {
            Button::Quick(k) => {
                if let Some(emoji) = self.quick_reactions().get(usize::from(k)).cloned() {
                    self.toggle_thread_reaction(&id, &emoji)
                }
            }
            Button::Pick => {
                // A phone's picker opens from the dots in the toolbar's
                // place.
                let anchor = if self.geometry.compact_actions {
                    self.panel.reader.as_ref().map(|t| t.more(b, n))
                } else {
                    self.thread_bar(b, n).map(|(bar, _)| bar)
                };
                if let Some(anchor) = anchor {
                    self.toggle_thread_reaction_picker(&id, anchor)
                }
            }
            Button::Reply => self.reply_in_thread(),
            Button::Edit => self.open_thread_edit(&id),
            Button::Pin => self.toggle_thread_pin(&id),
            Button::Delete => self.ask_thread_delete(&id),
            // Not offered in the thread.
            Button::Thread => {}
        }
    }
    /// The wash under the message the pointer or the keyboard is on.
    pub(super) fn paint_thread_wash(&self, s: &mut Surface, b: Rect, t: &Reader, n: usize) {
        if self.thread_washed_row() == Some(n) {
            // `--surface-hover` is the hover colour at 58 %.
            s.rounded(t.entry(b, n), 6, self.role_tint(10, 148));
        }
    }
    /// Message `n`'s reaction chips, the one under the pointer lifted.
    pub(super) fn paint_thread_chips(&self, s: &mut Surface, b: Rect, t: &Reader, n: usize) {
        let pointed = t.hover.filter(|(m, _)| *m == n).and_then(|(_, part)| part);
        let chips = t
            .chips(b, n, self.appearance.style)
            .into_iter()
            .enumerate()
            .map(|(k, r)| (r, pointed == Some(Part::Chip(k as u8)), false));
        self.paint_chips_of(s, &t.rows[n], chips)
    }
    /// The thread's toolbars: the one the pointer left goes out under the
    /// one it came to.
    pub(super) fn paint_thread_bars(&self, s: &mut Surface, b: Rect, t: &Reader) {
        let shown = self.thread_toolbar_row();
        let leaving = self
            .thread_bar_leaving()
            .filter(|key| key.0 == t.target.0)
            .and_then(|(_, id)| t.position(id))
            .filter(|&n| Some(n) != shown);
        for (n, live) in [(leaving, false), (shown, true)] {
            let Some(n) = n else { continue };
            let (Some(id), Some((bar, buttons))) = (t.id(n), self.thread_bar(b, n)) else {
                continue;
            };
            let level = self.thread_bar_level(&(t.target.0, id.to_owned()), live);
            let pointed = t.hover.filter(|(m, _)| *m == n).and_then(|(_, part)| part);
            let look: &dyn Fn(Button) -> (bool, bool) =
                &|button| (pointed == Some(Part::Button(button)), false);
            let at = (bar, buttons.as_slice());
            self.paint_message_bar(s, b, at, &t.rows[n], level, live.then_some(look));
        }
    }
}
