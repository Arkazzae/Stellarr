//! The host's question before ending the activity for everyone: what closes,
//! and for how many. It stays until the server has answered, and says so
//! when nothing ended.
use super::question::Words;
use super::*;
use crate::controls::Asking;
use crate::dialog::QUESTION;

pub(super) struct End {
    pub(super) asking: Asking,
    /// The server was asked and has not answered yet.
    pub(super) busy: bool,
    pub(super) failed: bool,
}
impl End {
    pub(super) fn new() -> Self {
        Self {
            asking: Asking::new(false),
            busy: false,
            failed: false,
        }
    }
    /// The room said something other than that it closed.
    pub(super) fn heard(&mut self, presence: &mut Presence) {
        if self.busy && (presence.warning.is_some() || presence.offline) {
            self.busy = false;
            self.failed = true;
            presence.warning = None;
        }
    }
}

impl ChatScene {
    pub(super) fn end_asked(&self) -> Option<(Words, Asking)> {
        // The stage's own window draws no question of an activity.
        if self.in_popout() {
            return None;
        }
        let s = self.activity.sessions.on(Side::Call)?;
        let end = s.end.as_ref()?;
        let title = tr_fmt!(
            "Zakończyć {} dla wszystkich?",
            "End {} for everyone?",
            "{} für alle beenden?",
            s.handle.title
        );
        let people = s.presence.inside.max(1);
        let detail = if s.channel.is_empty() {
            tr_fmt!(
                "Aktywność zamknie się u {} os.",
                "The activity closes for {} people.",
                "Die Aktivität endet für {} Personen.",
                people
            )
        } else {
            tr_fmt!(
                "Aktywność zamknie się u {} os. na kanale {}.",
                "The activity closes for {} people in {}.",
                "Die Aktivität endet für {} Personen in {}.",
                people,
                s.channel
            )
        };
        let words = Words {
            title,
            detail,
            about: None,
            yes: if end.busy {
                web!("activities.ending")
            } else {
                web!("activities.end")
            },
            no: web!("common.cancel"),
            danger: true,
            busy: end.busy,
            failed: end.failed.then_some(web!("activities.error.generic")),
        };
        Some((words, end.asking))
    }
    /// The question takes every event while it is open.
    pub(super) fn end_event(&mut self, event: &Event) {
        match event {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave => self.pointer = None,
            _ => {}
        }
        let (window, at) = (self.window_size(), self.pointer);
        let Some((words, _)) = self.end_asked() else {
            return;
        };
        let Some(s) = self.activity.sessions.on_mut(Side::Call) else {
            return;
        };
        let Some(end) = s.end.as_mut() else { return };
        match words.hear(&mut end.asking, window, at, event) {
            Some(true) => {
                end.busy = s.handle.submit(Input::End);
                end.failed = !end.busy;
            }
            Some(false) => s.end = None,
            None => {}
        }
    }
    pub(super) fn paint_end(&self, s: &mut Surface) {
        self.paint_question(s, "activity question", &QUESTION, self.end_asked());
    }
}
