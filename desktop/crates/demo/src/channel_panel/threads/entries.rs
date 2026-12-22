//! The channel's message layer over the thread's messages, as the web's
//! thread draws its transcript with the channel's `MessageEntry`: the
//! toolbar over the message the pointer or the keyboard is on, the wash
//! under it, and the reaction picker it raises.
use super::*;
use crate::chat_ops::{EventPart, EventPlace, PollPart, PollPlace};
use crate::transcript::{Button, EditPart, Front, Source, Spot, bar_layout, bar_level};

/// What of a message's entry the pointer is on: one of its toolbar's
/// buttons, the toolbar between them, one of its reaction chips, a part of
/// its poll or its event, or a part of the editor rewriting it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Button(Button),
    Bar,
    /// The phone's dots in the message's corner.
    Dots,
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
    /// The row of message `id`.
    pub(super) fn position(&self, id: &str) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| row.wire().is_some_and(|m| m.id == id))
    }
}

impl Front<'_> {
    /// The corner of row `n`'s poll and the width it may take.
    fn poll(&self, n: usize) -> Rect {
        let area = self.material(n);
        let files = self.messages[n].files_height(area.width, self.style);
        Rect {
            y: area.y + files as i32,
            ..area
        }
    }
    /// What `at` is on in row `n` besides its words, its cards and its
    /// files: a reaction chip, or a part of the editor, the poll or the
    /// event, which stands under the poll.
    fn part_at(&self, n: usize, at: (i32, i32)) -> Option<Part> {
        let under = |r: &Rect| r.contains(at.0, at.1);
        if let Some(k) = self.chips(n).iter().position(under) {
            return Some(Part::Chip(k as u8));
        }
        let row = &self.messages[n];
        if let Some(edit) = &row.edit {
            let (x, y) = self.words(n);
            let mut parts = edit.rects(x, y).into_iter();
            if let Some((part, _)) = parts.find(|(_, r)| under(r)) {
                return Some(Part::Edit(part));
            }
        }
        let poll = self.poll(n);
        if row.poll_card.is_some() {
            let mut parts = row.poll_parts((poll.x, poll.y), poll.width).into_iter();
            if let Some((part, _)) = parts.find(|(_, r)| under(r)) {
                return Some(Part::Poll(part));
            }
        }
        row.event_card.as_ref()?;
        let top = poll.y + row.poll_height(poll.width) as i32;
        let mut parts = row.event_parts((poll.x, top), poll.width).into_iter();
        let (part, r) = parts.find(|(_, r)| under(r))?;
        Some(Part::Event(part, r))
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
    /// The message whose toolbar hangs in the thread: the selected one,
    /// else the one under the pointer. A phone has no toolbar.
    pub(crate) fn thread_toolbar_row(&self) -> Option<usize> {
        if self.geometry.compact_actions {
            return None;
        }
        let t = self.shown_thread()?;
        let over = |(x, y)| self.under_layer(x, y);
        let hover = t.hover.filter(|_| !self.panel.pointer.is_some_and(over));
        t.selected
            .or(hover.map(|(n, _)| n))
            .filter(|&n| t.id(n).is_some())
    }
    /// Message `n`'s pill and its buttons, over its entry.
    pub(super) fn thread_bar(
        &self,
        front: &Front,
        n: usize,
    ) -> Option<(Rect, Vec<(Button, Rect)>)> {
        let row = front.messages.get(n).filter(|row| !row.outgoing())?;
        let slots = self.toolbar_slots_for(row, Source::Thread);
        Some(bar_layout(front.entry_rect(n), &slots))
    }
    /// The hanging toolbar's part under `(x, y)`.
    pub(super) fn thread_bar_hit(&self, front: &Front, x: i32, y: i32) -> Option<(usize, Part)> {
        let n = self.thread_toolbar_row()?;
        let (bar, buttons) = self.thread_bar(front, n)?;
        if !bar.contains(x, y) || !front.view.contains(x, y) {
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
    pub(super) fn thread_hover(&self, x: i32, y: i32) -> Option<(usize, Option<Part>)> {
        self.shown_thread()?;
        let front = self.thread_front()?;
        if self.thread_jump().is_some_and(|r| r.contains(x, y)) {
            return None;
        }
        if let Some((n, part)) = self.thread_bar_hit(&front, x, y) {
            return Some((n, Some(part)));
        }
        if !front.strip().contains(x, y) {
            return None;
        }
        let n = front.row_at(y)?;
        if let Some(part) = self.thread_part(&front, n, (x, y)) {
            return Some((n, Some(part)));
        }
        front.entry_rect(n).contains(x, y).then_some((n, None))
    }
    /// The phone's dots over row `n`, or what else of it takes the pointer.
    pub(super) fn thread_part(&self, front: &Front, n: usize, at: (i32, i32)) -> Option<Part> {
        let dots = self.geometry.compact_actions && !front.messages[n].outgoing();
        if dots && front.dots(n).contains(at.0, at.1) {
            return Some(Part::Dots);
        }
        front.part_at(n, at)
    }
    /// Whether the pointer rests on the name over row `n`, which a press
    /// opens the profile from.
    pub(crate) fn thread_spot(&self, front: &Front, n: usize) -> Option<Spot> {
        let (x, y) = self.panel.pointer?;
        let [_, name] = front.author(n)?;
        let on = name.contains(x, y)
            && front.view.contains(x, y)
            && !self.under_layer(x, y)
            && self.thread_toolbar_hit(front).is_none();
        on.then_some(Spot::Name(n))
    }
    /// The toolbar's part under the pointer.
    fn thread_toolbar_hit(&self, front: &Front) -> Option<(usize, Part)> {
        let (x, y) = self.panel.pointer?;
        self.thread_bar_hit(front, x, y)
    }
    /// Whether the pointer and the keyboard are on part `c` of a row of the
    /// thread, whose controls the window's Tab does not walk.
    pub(crate) fn on_thread_row(&self, c: Control) -> (bool, bool) {
        let (n, part) = match c {
            Control::ReactionChip(n, k) => (n, Part::Chip(k)),
            Control::More(n) => (n, Part::Dots),
            _ => return (false, false),
        };
        let Some(t) = self.shown_thread() else {
            return (false, false);
        };
        // The keyboard walks whole messages, whose dots open the same sheet.
        let ring = part == Part::Dots && t.selected == Some(n);
        (t.hover == Some((n, Some(part))), ring)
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
    pub(super) fn paint_thread_poll_tip(&self, s: &mut Surface, front: &Front) {
        if let Some((n, _)) = self.thread_poll_hover() {
            let row = &front.messages[n];
            let at = self.thread_poll_place(row, front.poll(n));
            self.paint_poll_tip(s, row, &at)
        }
    }
    /// Finds the pointer's message again once the messages moved under it.
    pub(crate) fn rehover_thread(&mut self) {
        let hover = self
            .panel
            .pointer
            .and_then(|(x, y)| self.thread_hover(x, y));
        if let Some(t) = self.panel.reader.as_mut() {
            t.hover = hover;
        }
    }
    /// Whether the smiley on the toolbar over message `id` is under
    /// `(x, y)`: a press on it closes the picker it opened.
    pub(crate) fn thread_pick_at(&self, x: i32, y: i32, id: &str) -> bool {
        self.thread_front().is_some_and(|front| {
            let hit = self.thread_bar_hit(&front, x, y);
            hit.is_some_and(|(n, part)| {
                part == Part::Button(Button::Pick) && front.messages[n].has_id(id)
            })
        })
    }
    /// Runs a toolbar action on message `id`, from the phone's sheet.
    pub(crate) fn press_thread_message(&mut self, id: &str, button: Button) {
        if let Some(n) = self.shown_thread().and_then(|t| t.position(id)) {
            self.press_thread_button(n, button)
        }
    }
    /// Presses a button of the toolbar over message `n`.
    pub(super) fn press_thread_button(&mut self, n: usize, button: Button) {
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
                let anchor = self.thread_front().and_then(|front| {
                    if self.geometry.compact_actions {
                        return Some(front.dots(n));
                    }
                    self.thread_bar(&front, n).map(|(bar, _)| bar)
                });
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
    /// The thread's toolbars, the later ones on top: the one the pointer
    /// left goes out while the one it came to comes in.
    pub(super) fn paint_thread_bars(&self, s: &mut Surface, front: &Front, t: &Reader) {
        if self.geometry.compact_actions {
            return;
        }
        let shown = self.thread_toolbar_row();
        for n in t.timeline.visible() {
            let (row, key) = (&t.rows[n], front.key(self.active, n));
            let level = bar_level(s, key, shown == Some(n));
            if level > 0.
                && let Some((bar, buttons)) = self.thread_bar(front, n)
            {
                let pointed = t.hover.filter(|(m, _)| *m == n).and_then(|(_, part)| part);
                let look = |button| (pointed == Some(Part::Button(button)), false);
                self.paint_message_bar(s, (bar, buttons.as_slice()), row, key, level, &look);
            }
        }
    }
}
