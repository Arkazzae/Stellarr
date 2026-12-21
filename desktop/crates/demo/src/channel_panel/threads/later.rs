//! A time for the thread's draft, as the web's composer keeps one once it
//! moves into the thread: the popover, the chip, the accent edge, the
//! send-later menu and **Zaplanuj** of the channel's field, with the time
//! kept per thread.
use super::reader::ThreadBox;
use super::*;
use crate::chat_ops::agenda::{picker, when};
use stellarr_client::chat_ops::agenda::clock::{self, Timestamp};

impl ChatScene {
    /// The open thread whose field can take a time: one whose replies are
    /// in, the one its field answers.
    pub(crate) fn thread_later_key(&self) -> Option<(usize, String)> {
        self.live.as_ref()?;
        self.panel.reply_target()
    }
    /// The open thread draft's time.
    pub(crate) fn thread_later_at(&self) -> Option<Timestamp> {
        let key = self.thread_later_key()?;
        self.timing.threads.get(&key).copied()
    }
    /// The time's label on its chip, for the box laid out in `thread_box`.
    pub(super) fn thread_time_label(&self) -> Option<(Timestamp, String)> {
        let at = self.thread_later_at()?;
        Some((at, picker::when_label(at, Timestamp::now(), &clock::zone())))
    }
    /// The server keeps the reply sent for later: its words and its time
    /// leave the thread's field, open or not.
    pub(crate) fn thread_later_saved(&mut self, key: (usize, String), words: &str) {
        self.timing.threads.remove(&key);
        if let Some(r) = self.panel.reader.as_mut()
            && r.target == key
        {
            r.error = None;
        }
        self.thread_sent(key, words);
    }
    /// The × drops the time: the next send posts the reply at once.
    pub(crate) fn drop_thread_time(&mut self) {
        if let Some(key) = self.thread_later_key() {
            self.timing.threads.remove(&key);
        }
        if let Some(r) = self.panel.reader.as_mut() {
            r.error = None;
        }
        self.thread_field_focus();
        self.fit_thread();
    }
    /// The thread's send button, while its field shows one.
    pub(crate) fn thread_send_rect(&self) -> Option<Rect> {
        self.panel.reader.as_ref()?;
        self.thread_box(self.panel_rect()).send
    }
    /// Whether the pointer is on the thread's send button.
    pub(crate) fn thread_send_pointed(&self) -> bool {
        let send = self.thread_send_rect();
        send.zip(self.panel.pointer)
            .is_some_and(|(r, (x, y))| r.contains(x, y))
    }
    /// Whether the keyboard is on the thread's send button.
    pub(crate) fn thread_send_focused(&self) -> bool {
        self.panel.reading() && self.panel.focused && self.panel.stop == Some(Hit::Send)
    }
    /// The keyboard back in the thread's field, where typing goes on.
    pub(crate) fn thread_field_focus(&mut self) {
        self.focus = Focus::default();
        self.panel.focused = true;
        self.panel.stop = None;
    }
    /// The thread's box, which the popover is right-aligned with, and the
    /// top of what stands on it, which the popover stands over.
    pub(crate) fn thread_when_place(&self) -> Option<(Rect, i32)> {
        self.panel.reader.as_ref()?;
        let laid = self.thread_box(self.panel_rect());
        Some((laid.frame, self.thread_field_top(&laid)))
    }
    /// The accent edge, the chip and **Zaplanuj**, over what the box
    /// painted, as the channel's field shows its time.
    pub(super) fn paint_thread_time(&self, s: &mut Surface, laid: &ThreadBox, busy: bool) {
        let Some(at) = laid.at else {
            return;
        };
        let pointer = self.panel.pointer;
        let hover = |r: Rect| pointer.is_some_and(|(x, y)| r.contains(x, y));
        let ring = |hit| self.panel.focused && self.panel.stop == Some(hit);
        when::paint_scheduled_edge(s, laid.frame);
        if let Some((chip, remove)) = laid.time {
            let look = crate::composer::Look {
                hover: hover(remove),
                focus: ring(Hit::DropTime),
                ..Default::default()
            };
            self.paint_time_chip(s, (chip, remove), at, look);
        }
        if let Some(r) = laid.send {
            let look = crate::composer::Look {
                hover: hover(r),
                focus: ring(Hit::Send),
                ..Default::default()
            };
            self.paint_later_send(s, r, look, busy);
        }
    }
}
