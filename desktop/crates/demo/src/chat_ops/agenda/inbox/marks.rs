//! Notices marked read and deleted. As on the web, each change goes out
//! beside whatever else is asked for, and counts also once the card is
//! closed, over the rows kept for its next opening.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    Read(String),
    Delete(String),
    All,
}
impl Mark {
    /// Does to the rows what the server did, `at` being when.
    fn settle(&self, items: &mut Vec<Notification>, unread: &mut u64, at: String) {
        match self {
            Self::Read(id) => {
                let new = |n: &&mut Notification| n.id == *id && n.read_at.is_none();
                if let Some(n) = items.iter_mut().find(new) {
                    n.read_at = Some(at);
                    *unread = unread.saturating_sub(1)
                }
            }
            Self::Delete(id) => {
                if let Some(i) = items.iter().position(|n| n.id == *id)
                    && items.remove(i).read_at.is_none()
                {
                    *unread = unread.saturating_sub(1)
                }
            }
            Self::All => {
                for n in items {
                    n.read_at.get_or_insert_with(|| at.clone());
                }
                *unread = 0
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Marks {
    /// Still to go out, in their order.
    next: VecDeque<Mark>,
    /// On their way, by their numbers.
    sent: Vec<(u64, Mark)>,
    /// The number taken when the connection came back. What went out before
    /// it may never be answered, so it no longer holds up the same press.
    old: u64,
    /// An event on another server: going there ends this one's requests, so
    /// it is opened after them.
    then: Option<(usize, String)>,
}

impl ChatScene {
    pub(super) fn mark_notice(&mut self, mark: Mark) {
        let m = &mut self.marks;
        let mut going = m.sent.iter().filter(|(tag, _)| *tag > m.old);
        if !m.next.contains(&mark) && !going.any(|(_, sent)| *sent == mark) {
            m.next.push_back(mark)
        }
    }
    /// After a reconnect: an answer may be lost. One that comes late still
    /// counts, unless the same was asked for again.
    pub(in crate::chat_ops) fn marks_again(&mut self) {
        self.marks.old = self.next_tag()
    }
    /// Opens an event's card over its server's room, once what was marked
    /// before is on its way.
    pub(super) fn open_marked_event(&mut self, server: Option<usize>, event: String) {
        match server.filter(|i| *i != self.shell.server) {
            Some(server) if !self.marks.next.is_empty() => self.marks.then = Some((server, event)),
            _ => self.open_event_on(server, event),
        }
    }
    /// The list of servers changed: the event's stands elsewhere, or went.
    pub(in crate::chat_ops) fn marked_event_moved(
        &mut self,
        place: &dyn Fn(usize) -> Option<usize>,
    ) {
        let then = self.marks.then.take();
        self.marks.then = then.and_then(|(i, event)| Some((place(i)?, event)));
    }
    /// The next change, once no other request waits.
    pub(crate) fn flush_marks(&mut self) {
        let Some(mark) = self.marks.next.pop_front() else {
            if let Some((server, event)) = self.marks.then.take() {
                self.open_event_on(Some(server), event)
            }
            return;
        };
        let request = match mark.clone() {
            Mark::Read(id) => Request::Read(id),
            Mark::Delete(id) => Request::DeleteNotice(id),
            Mark::All => Request::ReadAll,
        };
        let tag = self.next_tag();
        self.marks.sent.retain(|(_, sent)| *sent != mark);
        self.marks.sent.push((tag, mark));
        let op = Op::Tagged(tag, Box::new(Op::Agenda(request)));
        self.action = Some(Action::Chat(self.active, op));
    }
    /// The answer to one of them; one under another number is handed back.
    pub(in crate::chat_ops) fn mark_answer(
        &mut self,
        tag: u64,
        view: ResultView,
    ) -> Option<ResultView> {
        let Some(i) = self.marks.sent.iter().position(|(t, _)| *t == tag) else {
            return Some(view);
        };
        let mark = self.marks.sent.swap_remove(i).1;
        if let ResultView::Error(why) = view {
            if let Some(inbox) = self.inbox() {
                inbox.failed = true;
                self.tools.error = language::worker_message(why).into()
            }
            return None;
        }
        let at = match view {
            ResultView::Agenda(View::Notification(n)) => n.read_at,
            _ => None,
        };
        let at = at.unwrap_or_else(|| Timestamp::now().to_string());
        if let Some(inbox) = self.inbox() {
            mark.settle(&mut inbox.items, &mut inbox.unread, at);
            inbox.follow(&mark);
            self.inbox_unread = inbox.unread;
            self.inbox_calm();
            self.keep_notices()
        } else if let Some(page) = &mut self.notices {
            mark.settle(&mut page.items, &mut page.unread_count, at);
            self.inbox_unread = page.unread_count
        }
        None
    }
}
