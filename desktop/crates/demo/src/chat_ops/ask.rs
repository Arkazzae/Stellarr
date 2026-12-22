//! A question over what is open, and what its "yes" sends. While that runs
//! the card stays, and a refusal is told on it.
use super::confirm::{Confirm, Heard};
use super::*;
use crate::accessibility::Snapshot;
use crate::controls::{Answer, Stop};

pub(in crate::chat_ops) use super::confirm::Words;

/// What "yes" sends.
pub(in crate::chat_ops) enum Sends {
    Op(Op),
    /// About a member, checked again before it goes out.
    Person(person::Deed),
}
pub(in crate::chat_ops) type Ask = Confirm<Sends>;
impl Ask {
    pub(in crate::chat_ops) fn op(&self) -> Option<&Op> {
        match &self.deed {
            Sends::Op(op) => Some(op),
            Sends::Person(_) => None,
        }
    }
}

impl Tools {
    /// Puts a question over what is open.
    pub(in crate::chat_ops) fn ask(&mut self, words: Words, op: Op) {
        self.raise(Ask::new(words, Sends::Op(op)))
    }
    pub(in crate::chat_ops) fn raise(&mut self, ask: Ask) {
        self.error.clear();
        self.ask = Some(Box::new(ask));
    }
}
impl ChatScene {
    fn asked(&self) -> Option<&Ask> {
        self.tools.ask.as_deref().filter(|_| self.tools.is_open())
    }
    /// What the open question offers, as its boxes: "Cancel", then "yes".
    #[cfg(test)]
    pub(crate) fn ask_answers(&self) -> Option<[Rect; 2]> {
        let l = self.asked()?.laid((self.geometry.w, self.geometry.h));
        Some([l.no, l.yes?])
    }
    fn ask_answered(&mut self, answer: Answer) {
        if answer == Answer::Yes {
            return self.ask_agreed();
        }
        let t = &mut self.tools;
        if t.agenda.is_some() {
            // Back to what asked.
            t.ask = None;
            t.error.clear();
        } else {
            *t = Tools::default();
        }
    }
    fn ask_agreed(&mut self) {
        let Some(ask) = self.tools.ask.as_deref() else {
            return;
        };
        let op = match &ask.deed {
            Sends::Op(op) => Some(op.clone()),
            Sends::Person(deed) => {
                let (deed, reason) = (deed.clone(), ask.typed().to_owned());
                self.deed_op(deed, reason)
            }
        };
        let t = &mut self.tools;
        let Some(ask) = t.ask.as_deref_mut() else {
            return;
        };
        let Some(op) = op else {
            return ask.refuse();
        };
        ask.start();
        t.page = None;
        t.busy = true;
        t.error.clear();
        self.action = Some(Action::Chat(self.active, op));
    }
    /// An open question takes every input.
    pub(in crate::chat_ops) fn ask_event(&mut self, e: &Event) -> bool {
        if self.asked().is_none() {
            return false;
        }
        let Some(mut ask) = self.tools.ask.take() else {
            return false;
        };
        let heard = self.hear_confirm(&mut ask, e);
        self.tools.ask = Some(ask);
        if let Heard::Answered(answer) = heard {
            self.ask_answered(answer)
        }
        true
    }
    pub(in crate::chat_ops) fn paint_ask(&self, s: &mut Surface) {
        self.paint_confirm(s, "question", self.asked(), false)
    }
    /// The open question for a reader. False without one.
    pub(crate) fn accessible_ask(&self, tree: &mut Snapshot) -> bool {
        let Some(ask) = self.asked() else {
            return false;
        };
        ask.read(tree, (self.geometry.w, self.geometry.h), None);
        true
    }
    /// Where an input method puts its window, while the open question takes
    /// words.
    pub(crate) fn ask_ime(&self) -> Option<(i32, i32)> {
        self.asked()?
            .ime((self.geometry.w, self.geometry.h), &self.preedit)
    }
    pub(crate) fn ask_cursor(&self) -> Option<Cursor> {
        let window = (self.geometry.w, self.geometry.h);
        Some(self.asked()?.cursor(window, self.pointer))
    }
    /// A reader moved to an answer, here, over the server's settings or in
    /// private conversations.
    pub(crate) fn ask_focus(&mut self, stop: Stop) -> bool {
        if self.server_sheet_in_front() {
            return self.sheet_question_focus(stop);
        }
        if self.asked().is_none() {
            return self.private_question_focus(stop);
        }
        let ask = self.tools.ask.as_deref_mut();
        ask.is_some_and(|ask| ask.stand(stop))
    }
}
