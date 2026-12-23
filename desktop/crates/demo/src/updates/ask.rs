//! The question before a restart that would cut something off: a call, a
//! recording, files on their way, an activity, or words this device could
//! not keep. Without any of these a restart needs no question, as every
//! field's words come back after it.
use super::*;
use crate::accessibility::{Snapshot, Target};
use crate::dialog::{self, QUESTION};
use controls::{Answer, Place, Question, Reply, Stop};

/// What a restart now would cut off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Loss {
    Call,
    Recording,
    Files,
    Activity,
    Words,
}
impl Loss {
    fn said(self) -> &'static str {
        match self {
            Loss::Call => tr!(
                "Rozmowa się zakończy.",
                "Your call will end.",
                "Der Anruf wird beendet."
            ),
            Loss::Recording => tr!(
                "Nagranie przepadnie.",
                "Your recording will be lost.",
                "Die Aufnahme geht verloren."
            ),
            Loss::Files => tr!(
                "Wysyłanie plików zostanie przerwane.",
                "Files on their way will stop.",
                "Das Senden der Dateien wird abgebrochen."
            ),
            Loss::Activity => tr!(
                "Aktywność się zamknie.",
                "Your activity will close.",
                "Die Aktivität wird geschlossen."
            ),
            Loss::Words => tr!(
                "Przepadnie tekst, którego nie udało się zachować na tym urządzeniu.",
                "Text that could not be kept on this device will be lost.",
                "Text, der auf diesem Gerät nicht gespeichert werden konnte, geht verloren."
            ),
        }
    }
}

/// The question's words.
struct Words {
    detail: String,
}
impl Words {
    fn question(&self) -> Question<'_> {
        Question {
            title: tr!(
                "Uruchomić Stellarr ponownie?",
                "Restart Stellarr?",
                "Stellarr neu starten?"
            ),
            detail: &self.detail,
            about: None,
            field: None,
            failed: None,
            yes: words::restart(),
            no: web!("common.cancel"),
            danger: false,
            busy: false,
        }
    }
}

impl ChatScene {
    /// What a restart now would cut off, in the order the question says it.
    pub(crate) fn update_losses(&self) -> Vec<Loss> {
        let talks =
            |v: &stellarr_client::voice::Controller| v.current.is_some() || v.source().is_some();
        let files = self.chips.uploading() || self.social.uploading() || self.tapes_waiting();
        [
            (self.voice.as_ref().is_some_and(talks), Loss::Call),
            (self.tape_open(), Loss::Recording),
            (files, Loss::Files),
            (self.activity_runs(), Loss::Activity),
            (self.words_unkept(), Loss::Words),
        ]
        .into_iter()
        .filter_map(|(there, loss)| there.then_some(loss))
        .collect()
    }
    /// The restart was pressed: it comes at once, or after a question.
    pub(super) fn restart_pressed(&mut self) {
        if self.update_losses().is_empty() {
            self.ask_updates(UpdatePress::Restart)
        } else {
            self.updates.asking = Some(Asking::new(false))
        }
    }
    /// The question is open, over everything of the window but a question
    /// about an activity's device and a call coming in.
    pub(crate) fn restart_asked(&self) -> bool {
        self.updates.asking.is_some() && !self.in_popout()
    }
    fn restart_words(&self) -> Option<(Words, Asking)> {
        let asking = self.updates.asking.filter(|_| self.restart_asked())?;
        let losses = self.update_losses();
        let said: Vec<_> = losses.into_iter().map(Loss::said).collect();
        let detail = said.join(" ");
        Some((Words { detail }, asking))
    }
    /// The question hears every input while it is open, but for the pointer
    /// over an incoming call, which is drawn over it.
    pub(crate) fn restart_event(&mut self, event: &Event) -> bool {
        let Some((words, mut asking)) = self.restart_words() else {
            return false;
        };
        let at = match event {
            Event::Move(x, y) => Some((*x, *y)),
            Event::Leave => None,
            _ => self.pointer,
        };
        let pointed = matches!(event, Event::Move(..) | Event::Down | Event::Up);
        if pointed && self.over_incoming(at) {
            return false;
        }
        self.pointer = at;
        let question = words.question();
        let card = asking.laid(&question, self.screen());
        let reply = asking.hear(&question, &card, at, event);
        self.updates.asking = match reply {
            Reply::Answered(_) => None,
            Reply::Used | Reply::Field => Some(asking),
        };
        if reply == Reply::Answered(Answer::Yes) {
            self.ask_updates(UpdatePress::Restart)
        }
        // The window losing the keyboard concerns the rest of it too.
        !matches!(event, Event::Blur)
    }
    pub(crate) fn restart_cursor(&self) -> Option<Cursor> {
        let (words, asking) = self.restart_words()?;
        if self.over_incoming(self.pointer) {
            return None;
        }
        let card = asking.laid(&words.question(), self.screen());
        let on = |stop| asking.state(&card, stop, self.pointer, false).hot;
        Some(if on(Stop::No) || on(Stop::Yes) {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
    }
    /// A reader moved to an answer.
    pub(crate) fn restart_focus(&mut self, stop: Stop) -> bool {
        let asking = self.updates.asking.as_mut();
        asking.is_some_and(|asking| {
            asking.at = stop;
            true
        })
    }
    /// Drawn every frame, open or not, so that it can leave.
    pub(crate) fn paint_restart(&self, s: &mut Surface) {
        let asked = self.restart_words().map(|(words, asking)| {
            let card = asking.laid(&words.question(), self.screen());
            (card.card, (words, asking, card))
        });
        let scrim = self.appearance.tones.scrim_strong;
        dialog::show(
            s,
            "restart",
            &QUESTION,
            scrim,
            asked,
            |s, (words, asking, card)| {
                let kit = self.kit(Place::Dialog, ROOM);
                let keyed = self.keyboard_led();
                let state = |stop| asking.state(&card, stop, self.pointer, keyed);
                kit.question(s, &words.question(), &card, state, |_, _| {})
            },
        );
    }
    /// The open question, which is all there is for a reader.
    pub(crate) fn accessible_restart(&self, tree: &mut Snapshot) -> bool {
        let Some((words, asking)) = self.restart_words() else {
            return false;
        };
        let question = words.question();
        let card = asking.laid(&question, self.screen());
        question.read(tree, &card, asking.at, Target::Restart, |_| {});
        true
    }
}
