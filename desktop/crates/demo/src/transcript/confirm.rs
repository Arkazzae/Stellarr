//! The question before a message is deleted (`deleteMessageConfirmation`),
//! on the web's question card with the message itself. The card stays while
//! the server answers and says so when it refuses.
use super::*;
use crate::accessibility::{Snapshot, Target};
use crate::controls::{Answer, Asked, Asking, Place, Question, Reply, Stop, Subject};

pub(crate) struct Deleting {
    id: String,
    author: String,
    author_id: String,
    /// Its words, or that it has none.
    text: String,
    busy: bool,
    failed: bool,
    asking: Asking,
}
impl Deleting {
    fn question(&self) -> Question<'_> {
        Question {
            title: web!("message.delete.title"),
            detail: web!("message.delete.description"),
            about: Some(Subject::Quote {
                name: &self.author,
                text: &self.text,
            }),
            field: None,
            failed: (self.failed).then_some(web!("confirm.messageDeleteFailed")),
            yes: if self.busy {
                web!("confirm.deleting")
            } else {
                web!("message.action.delete")
            },
            no: web!("common.cancel"),
            danger: true,
            busy: self.busy,
        }
    }
}

impl ChatScene {
    /// Asks before deleting row `i`, if this reader may.
    pub(crate) fn ask_delete(&mut self, i: usize) {
        let Some(row) = self.room().messages.get(i) else {
            return;
        };
        let question = self.delete_question(row, row.id(i));
        self.raise_delete_question(question)
    }
    /// Asks before deleting message `id` of the open thread.
    pub(crate) fn ask_thread_delete(&mut self, id: &str) {
        let Some(row) = self.thread_message(id) else {
            return;
        };
        let question = self.delete_question(row, id.to_owned());
        self.raise_delete_question(question)
    }
    /// The question about `row`, if this reader may delete it.
    fn delete_question(&self, row: &Row, id: String) -> Option<Deleting> {
        if !self.viewer_of(row).delete() {
            return None;
        }
        let author_id = row
            .remote
            .as_ref()
            .map_or_else(|| row.name().to_owned(), |m| m.author_id.clone());
        let words = row.body.trim();
        Some(Deleting {
            id,
            author: row.name().to_owned(),
            author_id,
            text: if words.is_empty() {
                web!("confirm.messageNoText").to_owned()
            } else {
                words.replace('\n', " ")
            },
            busy: false,
            failed: false,
            asking: Asking::new(false),
        })
    }
    fn raise_delete_question(&mut self, question: Option<Deleting>) {
        let Some(question) = question else {
            return;
        };
        self.entries.deleting = Some(question);
        self.entries.menu = None;
        self.close_reaction_picker(false);
        self.focus.hovered = None;
    }
    /// The open question as it stands, and where its card is.
    fn asked_to_delete(&self) -> Option<(&Deleting, Question<'_>, Asked)> {
        let d = self.entries.deleting.as_ref()?;
        let q = d.question();
        let laid = d.asking.laid(&q, (self.geometry.w, self.geometry.h));
        Some((d, q, laid))
    }
    fn answer_delete(&mut self, answer: Answer) {
        let Some(d) = &mut self.entries.deleting else {
            return;
        };
        if answer == Answer::No {
            self.entries.deleting = None;
            return;
        }
        let id = d.id.clone();
        if self.live.is_some() {
            d.busy = true;
            d.failed = false;
            self.action = Some(Action::Chat(self.active, Op::Remove(id)));
            return;
        }
        self.entries.deleting = None;
        self.remove_demo_row(&id);
    }
    /// The demo has no server: the row goes at once.
    fn remove_demo_row(&mut self, id: &str) {
        let Some(i) = self.row_of(id) else { return };
        let (col, style) = (self.geometry.column(), self.appearance.style);
        let room = &mut self.rooms[self.active];
        room.messages.remove(i);
        if i < room.messages.len() {
            let (before, after) = room.messages.split_at_mut(i);
            after[0].group(before.last());
        }
        let heights: Vec<_> = room.messages.iter().map(|m| m.height(col, style)).collect();
        let offset = room.timeline.offset();
        let end = room.following();
        room.timeline.refill(&heights);
        if !end {
            room.timeline.scroll_to(offset);
        }
        self.shell.found = None;
        self.focus.focused = None;
    }
    /// The server's answer to a deletion the card is waiting on.
    pub(super) fn delete_result(&mut self, result: &ResultView) -> bool {
        let Some(d) = &mut self.entries.deleting else {
            return false;
        };
        if !d.busy {
            return false;
        }
        if matches!(result, ResultView::Error(_)) {
            d.busy = false;
            d.failed = true;
        } else {
            self.entries.deleting = None;
        }
        true
    }
    /// While the card is open it takes every input.
    pub(super) fn delete_question_event(&mut self, e: &Event) -> bool {
        let pointer = match e {
            Event::Move(x, y) => Some((*x, *y)),
            Event::Leave | Event::Blur => None,
            _ => self.pointer,
        };
        let Some((d, q, l)) = self.asked_to_delete() else {
            return false;
        };
        let mut asking = d.asking;
        let reply = asking.hear(&q, &l, pointer, e);
        self.pointer = pointer;
        if let Some(d) = &mut self.entries.deleting {
            d.asking = asking;
        }
        if let Reply::Answered(answer) = reply {
            self.answer_delete(answer)
        }
        true
    }
    /// Asked for every frame, so that a closed question leaves as it came.
    pub(super) fn paint_delete_question(&self, s: &mut Surface) {
        crate::dialog::show(
            s,
            "delete message",
            &crate::dialog::QUESTION,
            self.appearance.tones.scrim_strong,
            self.asked_to_delete().map(|asked| (asked.2.card, asked)),
            |s, (d, q, l)| {
                let (pointer, keyed) = (self.pointer, self.keyboard_led());
                let state = |stop| d.asking.state(&l, stop, pointer, keyed);
                self.kit(Place::Dialog, ROOM)
                    .question(s, &q, &l, state, |s, r| {
                        view::avatar(self, s, r.x, r.y, r.width, &d.author_id, None)
                    })
            },
        );
    }
    /// The open question for a reader. False without one.
    pub(crate) fn accessible_delete_question(&self, tree: &mut Snapshot) -> bool {
        let Some((d, q, l)) = self.asked_to_delete() else {
            return false;
        };
        q.read(tree, &l, d.asking.at, Target::DeleteQuestion, |_| {});
        true
    }
    /// A reader moved to an answer.
    pub(crate) fn delete_question_focus(&mut self, stop: Stop) -> bool {
        let Some(d) = (self.entries.deleting.as_mut()).filter(|d| !d.busy) else {
            return false;
        };
        d.asking.at = stop;
        true
    }
    #[cfg(test)]
    pub(crate) fn delete_question_open(&self) -> bool {
        self.entries.deleting.is_some()
    }
    /// Why the card says the deletion failed.
    #[cfg(test)]
    pub(crate) fn delete_refusal(&self) -> Option<&str> {
        self.asked_to_delete()?.1.failed
    }
    /// The box that deletes.
    #[cfg(test)]
    pub(crate) fn delete_answer(&self) -> Option<Rect> {
        self.asked_to_delete()?.2.yes
    }
}
