//! A question over what is open, on the web's question card, and what its
//! "yes" sends. While that runs the card stays, and a refusal is told on it.
use super::*;
use crate::accessibility::{Snapshot, Target};
use crate::controls::{Answer, Asked, Asking, Place, Question, Reply, Stop};

#[derive(Clone, Copy)]
pub(in crate::chat_ops) struct Words {
    pub title: &'static str,
    pub detail: &'static str,
    pub yes: &'static str,
    /// "Yes" while it runs.
    pub busy: &'static str,
    /// What a refusal reads.
    pub failure: &'static str,
    /// "Yes" destroys something.
    pub danger: bool,
}
pub(in crate::chat_ops) struct Ask {
    words: Words,
    /// What "yes" sends.
    op: Op,
    asking: Asking,
}
impl Ask {
    pub(in crate::chat_ops) fn op(&self) -> &Op {
        &self.op
    }
}

impl Tools {
    /// Puts a question over what is open.
    pub(in crate::chat_ops) fn ask(&mut self, words: Words, op: Op) {
        self.error.clear();
        self.ask = Some(Box::new(Ask {
            words,
            op,
            asking: Asking::new(false),
        }));
    }
}
impl ChatScene {
    /// The open question as it stands, and where its card is.
    fn asked(&self) -> Option<(Question<'static>, Asked, Asking)> {
        let (t, g) = (&self.tools, &self.geometry);
        let Ask { words, asking, .. } = t.ask.as_deref().filter(|_| t.is_open())?;
        let q = Question {
            title: words.title,
            detail: words.detail,
            about: None,
            field: None,
            failed: (!t.busy && !t.error.is_empty()).then_some(words.failure),
            yes: if t.busy { words.busy } else { words.yes },
            no: web!("common.cancel"),
            danger: words.danger,
            busy: t.busy,
        };
        Some((q, asking.laid(&q, (g.w, g.h)), *asking))
    }
    /// What the open question offers, as its boxes: "Cancel", then "yes".
    #[cfg(test)]
    pub(crate) fn ask_answers(&self) -> Option<[Rect; 2]> {
        self.asked().and_then(|(_, l, _)| Some([l.no, l.yes?]))
    }
    fn ask_answered(&mut self, answer: Answer) {
        let t = &mut self.tools;
        if answer == Answer::Yes {
            let Some(ask) = &t.ask else { return };
            let op = ask.op.clone();
            t.page = None;
            t.busy = true;
            t.error.clear();
            self.action = Some(Action::Chat(self.active, op));
        } else if t.agenda.is_some() {
            // Back to what asked.
            t.ask = None;
            t.error.clear();
        } else {
            *t = Tools::default();
        }
    }
    /// An open question takes every input.
    pub(in crate::chat_ops) fn ask_event(&mut self, e: &Event) -> bool {
        let Some((q, l, mut asking)) = self.asked() else {
            return false;
        };
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => self.pointer = None,
            _ => {}
        }
        let reply = asking.hear(&q, &l, self.pointer, e);
        if let Some(ask) = &mut self.tools.ask {
            ask.asking = asking;
        }
        if let Reply::Answered(answer) = reply {
            self.ask_answered(answer)
        }
        true
    }
    /// Asked for every frame, so that a closed question leaves as it came.
    pub(in crate::chat_ops) fn paint_ask(&self, s: &mut Surface) {
        crate::dialog::show(
            s,
            "question",
            &crate::dialog::QUESTION,
            self.appearance.tones.scrim_strong,
            self.asked().map(|asked| (asked.1.card, asked)),
            |s, (q, l, asking)| {
                let (pointer, keyed) = (self.pointer, self.keyboard_led());
                let state = |stop| asking.state(&l, stop, pointer, keyed);
                self.kit(Place::Dialog, ROOM)
                    .question(s, &q, &l, state, |_, _| {})
            },
        );
    }
    /// The open question for a reader. False without one.
    pub(crate) fn accessible_ask(&self, tree: &mut Snapshot) -> bool {
        let Some((q, l, asking)) = self.asked() else {
            return false;
        };
        q.read(tree, &l, asking.at, Target::Question, |_| {});
        true
    }
    /// A reader moved to an answer.
    pub(crate) fn ask_focus(&mut self, stop: Stop) -> bool {
        let there = !self.tools.busy && self.asked().is_some();
        if let Some(ask) = self.tools.ask.as_deref_mut().filter(|_| there) {
            ask.asking.at = stop;
        }
        there
    }
}
