//! The agenda's own dialog surfaces: the inbox, an event's card, the list
//! of coming events, the event form and the scheduled messages. Buttons
//! stay `Tools` choices, so busy state and results follow the shared
//! dialog path.
use super::*;
use event_card::{List, Window};
use event_sheet::EventSheet;
use inbox::Inbox;
use queue::Queue;

/// The surface the agenda's dialog shows: one of these is set.
#[derive(Default)]
pub(in crate::chat_ops) struct Sheet {
    /// The event form.
    pub event: Option<Box<EventSheet>>,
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
}
impl ChatScene {
    pub(in crate::chat_ops) fn draw_agenda(&self, s: &mut Surface) -> bool {
        let open = self.draw_event_sheet(s)
            || self.draw_inbox(s)
            || self.draw_event_card(s)
            || self.draw_events_list(s)
            || self.draw_queue(s);
        self.draw_queue_question(s);
        open
    }
    /// Input while a request runs. The event card keeps its own rules for
    /// that; the other cards still follow the pointer and close on Escape.
    pub(in crate::chat_ops) fn agenda_busy_event(&mut self, e: &Event) -> bool {
        let Some(sheet) = self.tools.agenda.as_deref() else {
            return false;
        };
        if sheet.card.is_some() {
            return self.event_card_event(e);
        }
        if sheet.inbox.is_none()
            && sheet.list.is_none()
            && sheet.event.is_none()
            && sheet.queue.is_none()
        {
            return false;
        }
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => self.pointer = None,
            Event::Key(Key::Escape) => self.tools = Tools::default(),
            Event::Down if sheet.inbox.as_ref().is_some_and(|i| !i.scheduled) => {
                return self.press_beside_inbox().unwrap_or(true);
            }
            _ => {}
        }
        true
    }
    /// Pointer, keyboard and text for the open agenda sheet. Returns false
    /// when no sheet is open, so the shared dialog handles the event.
    pub(in crate::chat_ops) fn agenda_event(&mut self, e: &Event) -> bool {
        self.event_sheet_event(e)
            || self.inbox_event(e)
            || self.event_card_event(e)
            || self.events_list_event(e)
            || self.queue_event(e)
    }
}
