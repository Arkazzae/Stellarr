//! The agenda's own dialog surfaces: the inbox, an event's card, the list
//! of coming events, the forms of a poll and of an event and the scheduled
//! messages. Buttons stay `Tools` choices, so busy state and results follow
//! the shared dialog path.
use super::*;
use crate::editor::Written;
use event_card::{List, Window};
use event_sheet::EventSheet;
use inbox::Inbox;
use poll_sheet::PollSheet;
use queue::Queue;

/// The surface the agenda's dialog shows: one of these is set.
#[derive(Default)]
pub(in crate::chat_ops) struct Sheet {
    /// The event form.
    pub event: Option<Box<EventSheet>>,
    /// The poll form.
    pub poll: Option<Box<PollSheet>>,
    /// The inbox card, drawn in place of the dialog.
    pub inbox: Option<Box<Inbox>>,
    /// One event's card over the room.
    pub card: Option<Box<Window>>,
    /// The list of coming events.
    pub list: Option<Box<List>>,
    /// The channel's scheduled messages as a dialog.
    pub queue: Option<Box<Queue>>,
}
impl Sheet {
    /// None of its own cards is open.
    pub(in crate::chat_ops) fn is_empty(&self) -> bool {
        self.event.is_none()
            && self.poll.is_none()
            && self.inbox.is_none()
            && self.card.is_none()
            && self.list.is_none()
            && self.queue.is_none()
    }
    pub(in crate::chat_ops) fn inbox(inbox: Inbox) -> Self {
        Self {
            inbox: Some(Box::new(inbox)),
            ..Self::default()
        }
    }
    pub(in crate::chat_ops) fn loading_inbox() -> Self {
        Self::inbox(Inbox::loading())
    }
    pub(in crate::chat_ops) fn card(card: Window) -> Self {
        Self {
            card: Some(Box::new(card)),
            ..Self::default()
        }
    }
    pub(in crate::chat_ops) fn list(list: List) -> Self {
        Self {
            list: Some(Box::new(list)),
            ..Self::default()
        }
    }
    pub(in crate::chat_ops) fn queue(queue: Queue) -> Self {
        Self {
            queue: Some(Box::new(queue)),
            ..Self::default()
        }
    }
    pub(in crate::chat_ops) fn event(form: EventSheet) -> Self {
        Self {
            event: Some(Box::new(form)),
            ..Self::default()
        }
    }
    pub(in crate::chat_ops) fn poll(form: PollSheet) -> Self {
        Self {
            poll: Some(Box::new(form)),
            ..Self::default()
        }
    }
    /// Its list of scheduled messages, which the inbox keeps while its other
    /// tab shows.
    pub(super) fn scheduled(&mut self) -> Option<&mut Queue> {
        match (&mut self.queue, &mut self.inbox) {
            (Some(q), _) => Some(q),
            (None, Some(inbox)) => inbox.queue.as_deref_mut(),
            _ => None,
        }
    }
    fn lists_scheduled(&self) -> bool {
        self.queue.is_some() || self.inbox.as_ref().is_some_and(|i| i.scheduled)
    }
}
impl Tools {
    /// The server will not take these fields of what the open sheet sent.
    pub(in crate::chat_ops) fn refused(&mut self, fields: &[String]) {
        let sheet = self.agenda.as_deref_mut();
        let known = sheet.is_some_and(|sheet| match (&mut sheet.poll, &mut sheet.event) {
            (Some(poll), _) => poll.refuse(fields),
            (_, Some(event)) => event.refuse(fields),
            _ => false,
        });
        if !known {
            self.failed(stellarr_client::chat_ops::agenda::events::OTHER)
        }
    }
    /// A request failed: `why` in the words the open sheet has for it, or
    /// as it is.
    pub(in crate::chat_ops) fn failed(&mut self, why: &'static str) {
        self.error = match self.agenda.as_deref() {
            Some(Sheet { poll: Some(_), .. }) => web!("composer.poll.problem.other"),
            Some(Sheet { event: Some(_), .. }) => event_sheet::failure(why),
            Some(sheet) if sheet.lists_scheduled() => queue::failure(why),
            _ => language::worker_message(why),
        }
        .into();
    }
}
impl ChatScene {
    pub(in crate::chat_ops) fn draw_agenda(&self, s: &mut Surface) -> bool {
        self.draw_poll_sheet(s)
            || self.draw_event_sheet(s)
            || self.draw_inbox(s)
            || self.draw_event_card(s)
            || self.draw_events_list(s)
            || self.draw_queue(s)
    }
    /// Input while a request runs. The event card and the inbox keep their
    /// own rules for that; the other cards still follow the pointer and close
    /// on Escape.
    pub(in crate::chat_ops) fn agenda_busy_event(&mut self, e: &Event) -> bool {
        let Some(sheet) = self.tools.agenda.as_deref() else {
            return false;
        };
        if sheet.card.is_some() {
            return self.event_card_event(e);
        }
        if sheet.inbox.as_ref().is_some_and(|i| !i.scheduled) {
            return self.inbox_event(e);
        }
        // What is written may be read over and changed meanwhile.
        if sheet.poll.is_some() || sheet.event.is_some() {
            return self.poll_sheet_event(e) || self.event_sheet_event(e);
        }
        if sheet.inbox.is_none() && sheet.list.is_none() && sheet.queue.is_none() {
            return false;
        }
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => self.pointer = None,
            Event::Key(Key::Escape) => self.tools = Tools::default(),
            _ => {}
        }
        true
    }
    /// The pointer over a form, None without one.
    pub(crate) fn agenda_cursor(&self) -> Option<Cursor> {
        self.poll_sheet_cursor()
            .or_else(|| self.event_sheet_cursor())
            .or_else(|| self.queue_cursor())
    }
    /// Whether one of these sheets is open and has the keyboard.
    pub(crate) fn agenda_open(&self) -> bool {
        self.tools.is_open() && self.tools.agenda.is_some()
    }
    /// Where an input method puts its window while a form is written in.
    pub(crate) fn agenda_ime(&self) -> Option<(i32, i32)> {
        self.poll_sheet_ime()
            .or_else(|| self.event_sheet_ime())
            .or_else(|| self.queue_ime())
    }
    /// Whether what is typed goes into a form, its times and numbers with it,
    /// which take no input method.
    pub(crate) fn agenda_typing(&self) -> bool {
        self.agenda_ime().is_some() || self.event_sheet_typing() || self.queue_time_typing()
    }
    /// The field of several lines on the open sheet, with the pointer.
    pub(crate) fn agenda_words(&self) -> Option<Written<'_>> {
        self.agenda_open().then_some(())?;
        self.event_about().or_else(|| self.queue_words())
    }
    /// The button went up: a bar of that field is held no more.
    pub(crate) fn agenda_let_go(&mut self) {
        if let Some((_, words)) = self.queue_mut().and_then(|q| q.editing.as_mut()) {
            words.let_go()
        }
        if let Some(sheet) = self.event_sheet_mut() {
            sheet.about.let_go()
        }
    }
    /// Pointer, keyboard and text for the open agenda sheet. Returns false
    /// when no sheet is open, so the shared dialog handles the event.
    pub(in crate::chat_ops) fn agenda_event(&mut self, e: &Event) -> bool {
        self.poll_sheet_event(e)
            || self.event_sheet_event(e)
            || self.inbox_event(e)
            || self.event_card_event(e)
            || self.events_list_event(e)
            || self.queue_event(e)
    }
}
