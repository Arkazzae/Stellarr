//! The reader's keyboard, as the web's thread panel has it: Tab walks the
//! header's buttons, what the messages have to press, as the channel's do,
//! the way back down, the chips' buttons, **Pokaż** on the bar of scheduled
//! replies, the plus, the field, the field's buttons and Send, and Enter or
//! Space presses the button with the ring as a click would.
use super::reader::ThreadBox;
use super::*;
use crate::accessibility::groups::{Groups, toolbar};
use crate::accessibility::live::Line;
use crate::accessibility::typed::Wrap;
use crate::accessibility::{Snapshot, Target as Access};
use crate::chat_ops::cards;
use crate::composer::{self, voice::Knob};
use crate::inline::stops::Stop;
use crate::select::List;
use crate::transcript::{self, EditPart};
use accesskit::{Role, Toggled};
use stellarr_client::chat_ops::Attachment;

/// How many stops stand in the header, over the messages: Expand and Close.
const HEAD: usize = 2;

impl ChatScene {
    /// The reader's stops in the web panel's order. `None` is the field,
    /// which takes the typing.
    fn thread_stops(&self, laid: &ThreadBox) -> Vec<Option<Hit>> {
        let mut stops = self.thread_frame(laid);
        let rows = self.thread_row_stops().into_iter();
        stops.splice(HEAD..HEAD, rows.map(|(c, _)| Some(Hit::Entry(c))));
        stops
    }
    /// What the messages on screen have to press, first to last.
    pub(crate) fn thread_row_stops(&self) -> Vec<(Control, Rect)> {
        let mut stops = vec![];
        if let Some(front) = self.thread_front() {
            for n in front.timeline.visible() {
                self.row_stops(&front, n, &mut stops);
            }
        }
        stops
    }
    /// The stops round the messages: the header's, then those under them.
    fn thread_frame(&self, laid: &ThreadBox) -> Vec<Option<Hit>> {
        let mut stops = vec![Some(Hit::Expand), Some(Hit::Close)];
        stops.extend(self.thread_discard().map(|_| Some(Hit::Discard)));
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
        // The open formatting bar comes after the box's buttons, as the
        // channel's does.
        if self.panel.reader.as_ref().is_some_and(|t| t.format) {
            let bar = self.thread_format(laid).into_iter();
            stops.extend(bar.map(|(c, _)| Some(Hit::format(c))));
        }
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
            Some(hit @ (Hit::Style(_) | Hit::Tool(Control::Spoiler))) => {
                let mut bar = self.thread_format(laid).into_iter();
                bar.find(|(c, _)| Hit::format(*c) == hit).map(|(_, r)| r)
            }
            Some(Hit::Tool(c)) => slot(c),
            Some(Hit::Discard) => self.thread_discard(),
            Some(Hit::ShowScheduled) => self.thread_waiting_show(laid.base()),
            Some(Hit::Chip(n, part)) => laid.chips.at(n, part),
            Some(Hit::DropTime) => laid.time.map(|(_, remove)| remove),
            // What a message has to press has rings of its own.
            Some(Hit::Entry(_)) => None,
        }
    }
    /// The message and the target of its cards at a point, unless something
    /// of the panel's lies over it.
    pub(crate) fn thread_card_under(&self, (x, y): (i32, i32)) -> Option<(usize, usize)> {
        let reader = self.panel.reader.as_ref()?;
        let over = |r: Rect| r.contains(x, y);
        let laid = self.thread_box(self.thread_rect());
        if self.thread_jump().is_some_and(over)
            || reader.format && over(composer::bar_area(&self.thread_format(&laid)))
        {
            return None;
        }
        match self.transcript_hit(x, y)? {
            (n, RowTarget::Card(k)) => Some((n, k)),
            _ => None,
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
        let mut stops = self.thread_frame(&laid).into_iter();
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
            let on = self.thread_keyed().map(Hit::Entry).or(self.panel.stop);
            let row = |stop: &Option<Hit>| match stop {
                Some(Hit::Entry(c)) => transcript::row_control(*c),
                _ => None,
            };
            // What left its message, as a vote's button does, leaves the
            // keyboard at the message.
            let left = || stops.iter().position(|s| row(s) == row(&on));
            // A recording took the place of the button that began it and of
            // the field. The keys go on from there.
            let taped = |s: &Option<Hit>| matches!(s, Some(Hit::Tool(Control::Tape(_))));
            let tape = || {
                let first = stops.iter().position(taped)?;
                Some(if *reverse { first } else { first - 1 })
            };
            let at = stops.iter().position(|s| *s == on);
            let at = at.or_else(tape).or_else(left).unwrap_or(0);
            // The thread is one stop in the page's ring, as the channel's
            // panel is.
            let edge = if *reverse { 0 } else { n - 1 };
            if at == edge && self.tab_out_of_panel(*reverse) {
                return Some(true);
            }
            let by = if *reverse { n - 1 } else { 1 };
            self.thread_go(stops[(at + by) % n]);
            return Some(true);
        }
        let stop = self.panel.stop?;
        if let (Event::Key(key), Hit::Entry(Control::Clip(n, i, part))) = (e, stop)
            && let Some(of) = self.panel.thread_row(n).and_then(|row| row.carried(i))
            && self.clip_key(&of, part, *key)
        {
            return Some(true);
        }
        let space = matches!(e, Event::Text(t) if t == " ");
        let press = matches!(e, Event::Key(Key::Enter)) || space;
        if !press {
            // Typing goes back to the field; Escape and the rest act as ever.
            if matches!(e, Event::Text(_) | Event::Preedit(_)) {
                self.panel.stop = None;
            }
            return None;
        }
        if let Hit::Entry(c) = stop {
            // A link takes Enter alone, as in a browser.
            let link = match c {
                Control::Words(_, stop) => matches!(stop, Stop::Link(_)),
                Control::Preview(n, k) => {
                    let front = self.thread_front();
                    front.is_none_or(|front| self.preview_links(&front, n, k))
                }
                _ => false,
            };
            if !(space && link) {
                self.press_thread_entry(c);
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
    /// Puts the keyboard on a stop of the reader. The editor over a message
    /// takes the typing as the field does.
    fn thread_go(&mut self, stop: Option<Hit>) {
        let editor = matches!(stop, Some(Hit::Entry(Control::EditField(_))));
        if let Some(t) = &mut self.panel.reader
            && (editor || stop.is_none())
        {
            t.edit_keys = editor;
        }
        self.focus = Focus::default();
        self.panel.focused = true;
        self.panel.stop = stop.filter(|_| !editor);
    }
    /// The keyboard is on something of the thread to press, not in a field.
    pub(crate) fn thread_on_stop(&self) -> bool {
        self.panel.focused && self.panel.stop.is_some()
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
        // wide Zaplanuj, the formatting bar's and the buttons round code draw
        // their rings as the channel's do.
        let code = matches!(self.panel.stop, Some(Hit::Tool(_))) && self.code_box().is_some();
        if !self.panel.focused
            || code
            || matches!(
                self.panel.stop,
                None | Some(
                    Hit::Entry(_)
                        | Hit::Discard
                        | Hit::Style(_)
                        | Hit::Latest
                        | Hit::ShowScheduled
                        | Hit::Chip(..)
                        | Hit::DropTime
                        | Hit::Tool(Control::Tape(_) | Control::Spoiler)
                )
            )
            || self.panel.stop == Some(Hit::Send) && laid.at.is_some()
        {
            return;
        }
        if let Some(at) = self.thread_stop_rect(r, laid, self.panel.stop) {
            self.ring(s, at)
        }
    }
    /// The control of a message that has the keyboard, by its row in the
    /// thread: the editor's field too, while it takes the typing.
    pub(crate) fn thread_keyed(&self) -> Option<Control> {
        if !self.panel.focused {
            return None;
        }
        let t = self.panel.reader.as_ref()?;
        match self.panel.stop {
            Some(Hit::Entry(c)) => Some(c),
            None if t.edit_keys => t.editing().map(Control::EditField),
            _ => None,
        }
    }
    /// The same while it is on the thread's message `row`.
    pub(crate) fn thread_row_keyed(&self, row: &Row) -> Option<Control> {
        let c = self.thread_keyed()?;
        let held = self.panel.thread_row(transcript::row_control(c)?)?;
        std::ptr::eq(held, row).then_some(c)
    }
    /// The same while it is on file `f` of one of the thread's messages.
    pub(crate) fn thread_file_keyed(&self, f: &Attachment) -> Option<Control> {
        let c = self.thread_keyed()?;
        let (Control::Fetch(n, i) | Control::Clip(n, i, _)) = c else {
            return None;
        };
        let held = self.panel.thread_row(n)?.files().get(i)?;
        std::ptr::eq(held, f).then_some(c)
    }
    /// The stop in a message's words that has the keyboard, by its row.
    pub(crate) fn thread_word_focused(&self) -> Option<(usize, Stop)> {
        match self.thread_keyed()? {
            Control::Words(n, stop) => Some((n, stop)),
            _ => None,
        }
    }
    /// The ring on the link, spoiler or code in the thread's words that has
    /// the keyboard.
    pub(super) fn paint_thread_word(&self, s: &mut Surface, front: &transcript::Front) {
        if let Some((n, stop)) = self.thread_word_focused() {
            self.ring_word_boxes(s, stop, self.words_of(front, n))
        }
    }
    /// Presses a control of one of the messages, as a click on it does. One
    /// that left does nothing.
    fn press_thread_entry(&mut self, c: Control) {
        let mut stops = self.thread_row_stops().into_iter();
        let at = stops.find(|(stop, _)| *stop == c).map(|(_, r)| r);
        let (Some(n), Some(r)) = (transcript::row_control(c), at) else {
            return;
        };
        let row = self.panel.thread_row(n);
        let target = match c {
            Control::Words(_, stop) => {
                let Some(hit) = row.and_then(|row| row.word_press(stop)) else {
                    return;
                };
                RowTarget::Text(hit)
            }
            Control::Clip(_, i, part) => {
                if let Some(of) = row.and_then(|row| row.carried(i)) {
                    self.clip_press(&of, part)
                }
                return;
            }
            Control::Head(..) => RowTarget::Profile,
            Control::Preview(_, k) => RowTarget::Card(k),
            Control::Fetch(_, i) => RowTarget::CardAction(cards::Hit::Download(i)),
            Control::More(_) => RowTarget::Entry(Part::Dots),
            Control::ReactionChip(_, k) => RowTarget::Entry(Part::Chip(k)),
            Control::Poll(_, part) => RowTarget::Entry(Part::Poll(part)),
            Control::Meeting(_, part) => RowTarget::Entry(Part::Event(part, r)),
            Control::EditCancel(_) => RowTarget::Entry(Part::Edit(EditPart::Cancel)),
            Control::EditSave(_) => RowTarget::Entry(Part::Edit(EditPart::Save)),
            _ => {
                let front = self.thread_front();
                let bar = front.and_then(|front| self.bar_over(&front, n));
                let mut buttons = bar.into_iter().flat_map(|(_, buttons)| buttons);
                let Some((button, _)) = buttons.find(|(b, _)| b.on_row(n) == c) else {
                    return;
                };
                RowTarget::Entry(Part::Button(button))
            }
        };
        self.activate_thread_row(n, target)
    }
    /// A reader moved the focus to a control of one of the messages.
    pub(crate) fn focus_thread_entry(&mut self, c: Control) -> bool {
        let there = self.thread_row_stops().iter().any(|(stop, _)| *stop == c);
        if there {
            self.thread_go(Some(Hit::Entry(c)));
        }
        there
    }
    /// Tab from the page lands on the reader's first stop, Shift+Tab on
    /// its last.
    pub(crate) fn tab_into_thread(&mut self, reverse: bool) -> bool {
        let laid = self.thread_box(self.thread_rect());
        let stops = self.thread_stops(&laid);
        let Some(&stop) = (if reverse { stops.last() } else { stops.first() }) else {
            return false;
        };
        self.thread_go(stop);
        true
    }
    /// A reader moved the focus to the `i`th stop round the messages.
    pub(crate) fn focus_thread_stop(&mut self, i: usize) -> bool {
        let r = self.thread_rect();
        let laid = self.thread_box(r);
        let Some(&stop) = self.thread_frame(&laid).get(i) else {
            return false;
        };
        self.thread_go(stop);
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
        let mut groups = Groups::default();
        for (i, stop) in self.thread_frame(&laid).into_iter().enumerate() {
            let tool = match stop {
                Some(Hit::Format) => Some(Control::Format),
                Some(Hit::Emoji) => Some(Control::Emoji),
                Some(Hit::Style(key)) => Some(Control::Style(key)),
                Some(Hit::Tool(c)) => Some(c),
                _ => None,
            };
            groups.turn(tree, tool.and_then(|c| toolbar(c, true)));
            if i == HEAD {
                self.accessible_thread_messages(tree);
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
                Some(Hit::Discard) => reader.discard_words(),
                Some(Hit::Latest) if reader.missed => web!("message.unread"),
                Some(Hit::Latest) => web!("message.goLatest"),
                Some(Hit::Extras) => web!("composer.commands.open"),
                Some(Hit::Format) => web!("composer.format"),
                Some(Hit::Emoji) => web!("emoji.open"),
                Some(Hit::Tool(Control::Attach)) => web!("composer.addAttachment"),
                Some(Hit::Style(key)) => {
                    composer::writing_name(Control::Style(key)).unwrap_or_default()
                }
                Some(Hit::Tool(
                    c @ (Control::CodeMode
                    | Control::CodeOff
                    | Control::Language
                    | Control::Spoiler),
                )) => composer::writing_name(c).unwrap_or_default(),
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
            groups.hold(tree, at);
            let node = tree.control(Access::Thread(i), at, role, name, focused);
            if stop == Some(Hit::Expand) {
                node.set_toggled(Toggled::from(reader.expanded))
            }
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
        groups.turn(tree, None);
        self.accessible_field_emoji(tree, true);
        let mut told = self.thread_told();
        // A thread that did not load says so in place of its messages.
        if told.is_empty() && reader.rows.is_empty() {
            told = self.panel.error.unwrap_or_default();
        }
        if !told.is_empty() {
            tree.live(Line::Thread, told, accesskit::Live::Assertive);
        }
    }
}
