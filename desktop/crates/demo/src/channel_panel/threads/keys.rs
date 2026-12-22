//! The reader's keyboard, as the web's thread panel has it: Tab walks the
//! header's buttons, the links and spoilers in the messages, the way back
//! down, the chips' buttons, **Pokaż** on the bar of scheduled replies, the
//! plus, the field, the field's buttons and Send, and Enter or Space presses
//! the button with the ring as a click would.
use super::reader::ThreadBox;
use super::*;
use crate::accessibility::live::Line;
use crate::accessibility::typed::Wrap;
use crate::accessibility::{Snapshot, Target as Access};
use crate::chat_ops::cards;
use crate::composer::{self, voice::Knob};
use crate::inline::stops::Stop;
use crate::select::List;
use crate::transcript::EditPart;
use accesskit::{Node, Role};

impl ChatScene {
    /// The reader's stops in the web panel's order. `None` is the field,
    /// which takes the typing.
    fn thread_stops(&self, laid: &ThreadBox) -> Vec<Option<Hit>> {
        let mut stops = vec![Some(Hit::Expand), Some(Hit::Close)];
        if let Some(front) = self.thread_front() {
            let seen =
                |boxes: &[Rect]| (boxes.iter()).any(|r| r.intersection(front.view).is_some());
            for n in front.timeline.visible() {
                let words = self.thread_row_words(n).into_iter();
                let words = words.filter(|(_, boxes)| seen(boxes));
                stops.extend(words.map(|(stop, _)| Some(Hit::Words(n, stop))));
            }
        }
        // The way back down stands under the messages.
        stops.extend(self.thread_jump().map(|_| Some(Hit::Latest)));
        // The chips stand over the bar, and the bar over the field, before
        // the plus, as on the web.
        stops.extend(laid.chips.stops().map(|(n, part)| Some(Hit::Chip(n, part))));
        if self.thread_waiting_show(laid.base()).is_some() {
            stops.push(Some(Hit::ShowScheduled));
        }
        // The time's × on its strip comes before the plus, in the row
        // after it, as the channel's does.
        let cross = laid.time.map(|_| Some(Hit::DropTime));
        if self.taping_thread() {
            // A recording has the box to itself.
        } else if let Some((_, close)) = self.code_buttons() {
            stops.extend(cross);
            stops.push(Some(Hit::Tool(Control::Language)));
            stops.extend(close.map(|_| Some(Hit::Tool(Control::CodeOff))));
            stops.push(None);
        } else if laid.strip > 0 {
            stops.extend(cross);
            stops.extend([Some(Hit::Extras), None]);
        } else {
            stops.push(Some(Hit::Extras));
            stops.extend(cross);
            stops.push(None);
        }
        stops.extend(laid.slots.iter().map(|&(c, _)| {
            Some(match c {
                Control::Format => Hit::Format,
                Control::Emoji => Hit::Emoji,
                other => Hit::Tool(other),
            })
        }));
        if laid.send.is_some() {
            stops.push(Some(Hit::Send));
        }
        stops
    }
    /// Where a stop is: the place a press lands, and the ring around it.
    fn thread_stop_rect(&self, r: Rect, laid: &ThreadBox, stop: Option<Hit>) -> Option<Rect> {
        let slot = |want: Control| laid.slots.iter().find(|(c, _)| *c == want).map(|s| s.1);
        match stop {
            None => Some(laid.text),
            Some(Hit::Expand) => Some(self.thread_head_buttons(r)[0].1),
            Some(Hit::Close) => Some(self.thread_head_buttons(r)[1].1),
            Some(Hit::Latest) => self.thread_jump(),
            Some(Hit::Extras) => Some(laid.lead),
            Some(Hit::Send) => laid.send,
            Some(Hit::Format) => slot(Control::Format),
            Some(Hit::Emoji) => slot(Control::Emoji),
            Some(Hit::Tool(Control::Language)) => self.code_buttons().map(|(picker, _)| picker),
            Some(Hit::Tool(Control::CodeOff)) => self.code_buttons()?.1,
            Some(Hit::Tool(c)) => slot(c),
            Some(Hit::ShowScheduled) => self.thread_waiting_show(laid.base()),
            Some(Hit::Chip(n, part)) => laid.chips.at(n, part),
            Some(Hit::DropTime) => laid.time.map(|(_, remove)| remove),
            // The words of a message have rings of their own.
            Some(Hit::Discard | Hit::Style(_) | Hit::Words(..)) => None,
        }
    }
    /// The cursor over the reader, at a place inside it.
    pub(in crate::channel_panel) fn thread_cursor(&self, x: i32, y: i32) -> Cursor {
        let r = self.thread_rect();
        let laid = self.thread_box(r);
        let formats = self.panel.reader.as_ref().is_some_and(|t| t.format);
        if formats {
            let bar = self.thread_format(&laid);
            if composer::bar_area(&bar).contains(x, y) {
                let on = bar.iter().any(|(_, b)| b.contains(x, y));
                return if on { Cursor::Pointer } else { Cursor::Default };
            }
        }
        match self.transcript_hit(x, y).map(|(_, hit)| hit) {
            None | Some(RowTarget::Entry(Part::Bar)) => {}
            Some(RowTarget::Entry(Part::Edit(EditPart::Field))) => return Cursor::Text,
            Some(RowTarget::CardAction(cards::Hit::Image(_))) => return Cursor::ZoomIn,
            Some(_) => return Cursor::Pointer,
        }
        let mut stops = self.thread_stops(&laid).into_iter();
        let at = |stop| self.thread_stop_rect(r, &laid, stop);
        match stops.find(|&stop| at(stop).is_some_and(|r| r.contains(x, y))) {
            Some(Some(_)) => Cursor::Pointer,
            Some(None) => Cursor::Text,
            None => self.pick_cursor(List::Thread),
        }
    }
    /// The keys the reader's buttons take before the field does. `Some`
    /// when the event is spent.
    pub(super) fn thread_keys(&mut self, e: &Event, r: Rect) -> Option<bool> {
        if matches!(e, Event::Down) {
            self.panel.stop = None;
            return None;
        }
        if !self.panel.focused {
            return None;
        }
        if let Event::Tab { reverse } = e {
            let laid = self.thread_box(r);
            let stops = self.thread_stops(&laid);
            let n = stops.len();
            let at = stops
                .iter()
                .position(|s| *s == self.panel.stop)
                .unwrap_or(0);
            // Beside the room the thread is one stop in the page's ring, as
            // the channel's panel is.
            let edge = if *reverse { 0 } else { n - 1 };
            if at == edge && self.panel.docked(self.geometry.w) {
                self.blur_panel();
                self.panel.stop = None;
                if *reverse || !self.tab_into_ring(false) {
                    self.focus_shown(self.next(None, *reverse));
                }
                return Some(true);
            }
            self.panel.stop = stops[if *reverse {
                (at + n - 1) % n
            } else {
                (at + 1) % n
            }];
            return Some(true);
        }
        let stop = self.panel.stop?;
        let space = matches!(e, Event::Text(t) if t == " ");
        let press = matches!(e, Event::Key(Key::Enter)) || space;
        if !press {
            // Typing goes back to the field; Escape and the rest act as ever.
            if matches!(e, Event::Text(_) | Event::Preedit(_)) {
                self.panel.stop = None;
            }
            return None;
        }
        if let Hit::Words(n, stop) = stop {
            // A link takes Enter alone, as in a browser.
            if !(space && matches!(stop, Stop::Link(_))) {
                self.press_thread_words(n, stop);
            }
            return Some(true);
        }
        // The press takes the reader's own pointer path at the stop's
        // middle, so a key does exactly what a click does.
        let laid = self.thread_box(r);
        // A stop that left, as the bar does once nothing waits, gives the
        // keys back to the field.
        let Some(at) = self.thread_stop_rect(r, &laid, Some(stop)) else {
            self.panel.stop = None;
            return None;
        };
        let pointer = self.panel.pointer;
        self.panel.pointer = Some((at.x + at.width as i32 / 2, at.y + at.height as i32 / 2));
        self.panel.pressed = Some(stop);
        self.thread_event(&Event::Up);
        self.panel.pointer = pointer;
        Some(true)
    }
    /// The keyboard is on the button `c` of the thread's box.
    pub(crate) fn thread_tool_keyed(&self, c: Control) -> bool {
        self.panel.focused && self.panel.stop == Some(Hit::Tool(c))
    }
    /// Keeps the keys in the row of a recording whose button left.
    pub(crate) fn keep_thread_tape(&mut self, gone: impl Fn(Knob) -> bool, next: Knob) {
        if matches!(self.panel.stop, Some(Hit::Tool(Control::Tape(k))) if gone(k)) {
            self.panel.stop = Some(Hit::Tool(Control::Tape(next)))
        }
    }
    /// A recording left the thread's box: the keys go to its field.
    pub(crate) fn leave_thread_tape(&mut self) {
        self.panel.stop = None;
        self.panel.focused = true;
    }
    /// The arrows went from the field to one of the messages.
    pub(crate) fn thread_message_picked(&self) -> bool {
        let reader = self.panel.reader.as_ref();
        self.panel.focused && reader.is_some_and(|t| t.selected.is_some() && !t.edit_keys)
    }
    /// The ring on the button the keyboard is on.
    pub(super) fn paint_thread_stop(&self, s: &mut Surface, r: Rect, laid: &ThreadBox) {
        // The way back down, the bar's button, the chips', the time's ×, the
        // wide Zaplanuj and the buttons round code draw their rings as the
        // channel's do.
        let code = matches!(self.panel.stop, Some(Hit::Tool(_))) && self.code_box().is_some();
        if !self.panel.focused
            || code
            || matches!(
                self.panel.stop,
                None | Some(
                    Hit::Latest
                        | Hit::ShowScheduled
                        | Hit::Chip(..)
                        | Hit::DropTime
                        | Hit::Tool(Control::Tape(_))
                )
            )
            || self.panel.stop == Some(Hit::Send) && laid.at.is_some()
        {
            return;
        }
        if let Some((n, stop)) = self.thread_word_focused() {
            s.with_clip(self.thread_body(), |s| {
                self.ring_word_boxes(s, stop, self.thread_row_words(n))
            });
        }
        if let Some(at) = self.thread_stop_rect(r, laid, self.panel.stop) {
            self.ring(s, at)
        }
    }
    /// The stop in a message's words that has the keyboard, by its row.
    pub(crate) fn thread_word_focused(&self) -> Option<(usize, Stop)> {
        match self.panel.stop {
            Some(Hit::Words(n, stop)) if self.panel.focused => Some((n, stop)),
            _ => None,
        }
    }
    /// The stops in the words of the thread's message `n`, where they stand
    /// in the window.
    pub(crate) fn thread_row_words(&self, n: usize) -> Vec<(Stop, Vec<Rect>)> {
        let Some(front) = self.thread_front().filter(|f| n < f.messages.len()) else {
            return vec![];
        };
        let held = self.thread_word_focused().filter(|&(at, _)| at == n);
        let (row, (x, y)) = (&front.messages[n], front.words(n));
        let size = row.body_type(front.style);
        row.word_stops(x, y, front.column, size, held.map(|(_, stop)| stop))
    }
    fn press_thread_words(&mut self, n: usize, stop: Stop) {
        let rows = self.panel.reader.as_ref().map(|t| &t.rows);
        if let Some(hit) = rows.and_then(|rows| rows.get(n)?.word_press(stop)) {
            self.activate_thread_row(n, super::transcript::Target::Text(hit));
        }
    }
    /// A reader moved the focus to a stop in a message's words.
    pub(crate) fn focus_thread_words(&mut self, n: usize, stop: Stop) -> bool {
        if !self.thread_row_words(n).iter().any(|(s, _)| *s == stop) {
            return false;
        }
        self.focus = Focus::default();
        self.panel.focused = true;
        self.panel.stop = Some(Hit::Words(n, stop));
        true
    }
    /// Tab from the page lands on the reader's first stop, Shift+Tab on
    /// its last.
    pub(crate) fn tab_into_thread(&mut self, reverse: bool) -> bool {
        let laid = self.thread_box(self.thread_rect());
        let stops = self.thread_stops(&laid);
        let Some(&stop) = (if reverse { stops.last() } else { stops.first() }) else {
            return false;
        };
        self.focus = Focus::default();
        self.panel.focused = true;
        self.panel.stop = stop;
        true
    }
    /// A reader moved the focus to the `i`th stop.
    pub(crate) fn focus_thread_stop(&mut self, i: usize) -> bool {
        let r = self.thread_rect();
        let laid = self.thread_box(r);
        let Some(&stop) = self.thread_stops(&laid).get(i) else {
            return false;
        };
        self.focus = Focus::default();
        self.panel.focused = true;
        self.panel.stop = stop;
        true
    }
    /// The reader's header, its messages, then the buttons and the field
    /// under them, named as the web's panel names them, in its order.
    pub(crate) fn accessible_thread(&self, tree: &mut Snapshot) {
        let Some(reader) = &self.panel.reader else {
            return;
        };
        let r = self.thread_rect();
        let laid = self.thread_box(r);
        let blocked = self
            .thread_place()
            .is_some_and(|place| self.chips.blocked(place));
        let schedules = self.thread_later_key().is_some();
        let going = self.message_pending()
            || self
                .thread_place()
                .is_some_and(|place| self.sending_later(&place));
        let (mut picked, mut listed) = (None, false);
        for (i, stop) in self.thread_stops(&laid).into_iter().enumerate() {
            // Expand and Close stand in the header, over the messages.
            if i == 2 {
                self.accessible_thread_messages(tree);
                // The editor over a message, while it has the keys.
                if let Some((field, edit)) = self.thread_edit_keys()
                    && let Some(at) = field.intersection(self.thread_body())
                {
                    let mut node = Node::new(Role::MultilineTextInput);
                    node.set_label(web!("message.edit.label"));
                    tree.push(Access::Thread(usize::MAX), at, node, true);
                    tree.typed(&edit.draft, Wrap::Message(field, edit.hand()));
                }
                let before = tree.items.len();
                picked = self.accessible_suggestions(tree);
                listed = tree.items.len() > before;
            }
            // A command stands in the field in place of the draft.
            if stop.is_none() && self.accessible_arguments(tree, picked) {
                continue;
            }
            let Some(at) = self.thread_stop_rect(r, &laid, stop) else {
                continue;
            };
            let item: String;
            let mut about = None;
            let name: &str = match stop {
                None => web!("room.threadPlaceholder"),
                Some(Hit::Expand) if reader.expanded => web!("room.restoreThread"),
                Some(Hit::Expand) => web!("room.expandThread"),
                Some(Hit::Close) => web!("room.closeThread"),
                Some(Hit::Latest) if reader.missed => web!("message.unread"),
                Some(Hit::Latest) => web!("message.goLatest"),
                Some(Hit::Extras) => web!("composer.commands.open"),
                Some(Hit::Format) => web!("composer.format"),
                Some(Hit::Emoji) => web!("emoji.open"),
                Some(Hit::Tool(Control::Attach)) => web!("composer.addAttachment"),
                Some(Hit::Tool(c @ (Control::CodeMode | Control::CodeOff | Control::Language))) => {
                    crate::composer::writing_name(c).unwrap_or_default()
                }
                Some(Hit::Tool(Control::Gif)) => web!("gif.browse"),
                Some(Hit::Tool(Control::Record)) => web!("composer.recordVoice"),
                Some(Hit::Tool(Control::Tape(knob))) => self.tape_name(knob),
                Some(Hit::Send) if going => web!("composer.sending"),
                Some(Hit::Send) if blocked => web!("composer.waitForAttachments"),
                Some(Hit::Send) if laid.at.is_some() => web!("composer.schedule.send"),
                Some(Hit::Send) => web!("composer.send"),
                Some(Hit::DropTime) => web!("composer.schedule.remove"),
                Some(Hit::ShowScheduled) => web!("scheduled.bar.show"),
                Some(Hit::Chip(n, part)) => {
                    item = self.waiting_name(n, part);
                    about = self.chip_words(n);
                    &item
                }
                Some(_) => continue,
            };
            let role = if stop.is_none() {
                Role::MultilineTextInput
            } else {
                Role::Button
            };
            // An editor over a message takes the keys from the field.
            let focused = self.panel.focused
                && self.panel.stop == stop
                && !(stop.is_none() && reader.edit_keys);
            let node = tree.control(Access::Thread(i), at, role, name, focused);
            if stop == Some(Hit::Format) {
                node.set_expanded(reader.format)
            }
            if let Some(Hit::Tool(c)) = stop {
                self.code_state(c, node)
            }
            if stop == Some(Hit::Extras) {
                node.set_has_popup(accesskit::HasPopup::Listbox);
                node.set_expanded(self.plus_open());
            }
            if matches!(stop, Some(Hit::Emoji | Hit::Tool(Control::Gif))) {
                node.set_has_popup(accesskit::HasPopup::Dialog);
                node.set_expanded(false);
            }
            // The send button's menu, closed while the reader reads it.
            if stop == Some(Hit::Send) && schedules {
                node.set_has_popup(accesskit::HasPopup::Menu);
                node.set_expanded(false);
            }
            if stop == Some(Hit::Send) && going {
                node.set_busy();
                node.set_disabled();
            }
            // The chip's file and how far it is, as the channel's chips say.
            if let Some(about) = about {
                node.set_description(about)
            }
            // The bar's words, which the web reads beside its button.
            if stop == Some(Hit::ShowScheduled)
                && let Some((count, rest)) = self.thread_waiting_words()
            {
                node.set_description(format!("{count} {rest}"))
            }
            if stop.is_none() {
                let empty = Draft::default();
                let draft = self.thread_draft().unwrap_or(&empty);
                if draft.is_code() {
                    node.set_description(crate::code::head::told(draft))
                }
                let hand = self.draft_hand(draft, self.geometry.w);
                tree.typed(draft, Wrap::Message(at, hand));
                tree.leads(picked);
                tree.offers(listed);
            }
        }
        self.accessible_field_emoji(tree, true);
        let told = self.thread_told();
        if !told.is_empty() {
            tree.live(Line::Thread, told, accesskit::Live::Assertive);
        }
    }
}
