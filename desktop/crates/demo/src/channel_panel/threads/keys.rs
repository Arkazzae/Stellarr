//! The reader's keyboard, as the web's thread panel has it: Tab walks the
//! header's buttons, the plus, the field, the field's buttons and Send, and
//! Enter or Space presses the button with the ring as a click would.
use super::reader::ThreadBox;
use super::*;
use crate::accessibility::{Snapshot, Target as Access};
use accesskit::Role;

impl ChatScene {
    /// The reader's stops in the web panel's order. `None` is the field,
    /// which takes the typing.
    fn thread_stops(&self, laid: &ThreadBox) -> Vec<Option<Hit>> {
        let mut stops = Vec::new();
        if self.geometry.w >= 1280 {
            stops.push(Some(Hit::Expand));
        }
        stops.extend([Some(Hit::Close), Some(Hit::Extras), None]);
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
        let end = r.x + r.width as i32;
        let slot = |want: Control| laid.slots.iter().find(|(c, _)| *c == want).map(|s| s.1);
        match stop {
            None => Some(laid.text),
            Some(Hit::Expand) => Some(Rect::new(end - 80, r.y + 9, 34, 34)),
            Some(Hit::Close) => Some(Rect::new(end - 38, r.y + 9, 34, 34)),
            Some(Hit::Extras) => Some(laid.lead),
            Some(Hit::Send) => laid.send,
            Some(Hit::Format) => slot(Control::Format),
            Some(Hit::Emoji) => slot(Control::Emoji),
            Some(Hit::Tool(c)) => slot(c),
            Some(Hit::Discard | Hit::Style(_) | Hit::ShowScheduled) => None,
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
            self.panel.stop = stops[if *reverse {
                (at + n - 1) % n
            } else {
                (at + 1) % n
            }];
            return Some(true);
        }
        let stop = self.panel.stop?;
        let press = matches!(e, Event::Key(Key::Enter)) || matches!(e, Event::Text(t) if t == " ");
        if !press {
            // Typing goes back to the field; Escape and the rest act as ever.
            if matches!(e, Event::Text(_) | Event::Preedit(_)) {
                self.panel.stop = None;
            }
            return None;
        }
        // The press takes the reader's own pointer path at the stop's
        // middle, so a key does exactly what a click does.
        let laid = self.thread_box(r);
        let at = self.thread_stop_rect(r, &laid, Some(stop))?;
        let pointer = self.panel.pointer;
        self.panel.pointer = Some((at.x + at.width as i32 / 2, at.y + at.height as i32 / 2));
        self.panel.pressed = Some(stop);
        self.thread_event(&Event::Up, r);
        self.panel.pointer = pointer;
        Some(true)
    }
    /// The ring on the button the keyboard is on.
    pub(super) fn paint_thread_stop(&self, s: &mut Surface, r: Rect, laid: &ThreadBox) {
        if !self.panel.focused || self.panel.stop.is_none() {
            return;
        }
        if let Some(at) = self.thread_stop_rect(r, laid, self.panel.stop) {
            ChatScene::ring(s, at)
        }
    }
    /// Tab from the page lands on the reader's first stop, Shift+Tab on
    /// its last.
    pub(crate) fn tab_into_thread(&mut self, reverse: bool) -> bool {
        let laid = self.thread_box(self.panel_rect());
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
        let r = self.panel_rect();
        let laid = self.thread_box(r);
        let Some(&stop) = self.thread_stops(&laid).get(i) else {
            return false;
        };
        self.focus = Focus::default();
        self.panel.focused = true;
        self.panel.stop = stop;
        true
    }
    /// The reader's buttons and its field, named as the web's panel names
    /// them, in its order.
    pub(crate) fn accessible_thread(&self, tree: &mut Snapshot) {
        let Some(reader) = &self.panel.reader else {
            return;
        };
        let r = self.panel_rect();
        let laid = self.thread_box(r);
        for (i, stop) in self.thread_stops(&laid).into_iter().enumerate() {
            let Some(at) = self.thread_stop_rect(r, &laid, stop) else {
                continue;
            };
            let name = match stop {
                None => web!("room.threadPlaceholder"),
                Some(Hit::Expand) if reader.expanded => web!("room.restoreThread"),
                Some(Hit::Expand) => web!("room.expandThread"),
                Some(Hit::Close) => web!("room.closeThread"),
                Some(Hit::Extras) => web!("composer.commands.open"),
                Some(Hit::Format) => web!("composer.format"),
                Some(Hit::Emoji) => web!("emoji.open"),
                Some(Hit::Tool(Control::CodeMode)) => web!("composer.sendAsCode"),
                Some(Hit::Tool(Control::Gif)) => web!("gif.browse"),
                Some(Hit::Tool(Control::Record)) => web!("composer.recordVoice"),
                Some(Hit::Send) => web!("composer.send"),
                Some(_) => continue,
            };
            let role = if stop.is_none() {
                Role::MultilineTextInput
            } else {
                Role::Button
            };
            let focused = self.panel.focused && self.panel.stop == stop;
            let node = tree.control(Access::Thread(i), at, role, name, focused);
            if stop == Some(Hit::Format) {
                node.set_expanded(reader.format)
            }
        }
    }
}
