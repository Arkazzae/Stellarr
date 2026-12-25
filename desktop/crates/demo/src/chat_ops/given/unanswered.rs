//! A message of the reader's that called a bot, by its name or as a reply to
//! it, and gets no answer: why, in a notice under that very message which
//! nobody else sees. The row holds it, so it scrolls with the message and
//! takes its room from the rows under it.
use super::paint::{Laid, bots_reason, plain};
use super::*;
use crate::accessibility::{Snapshot, Target};
use crate::chat_ops::event::moved;
use crate::transcript::{Front, access};
use accesskit::{Node, Role};
use stellarr_client::chat_ops::admin::commands::{Unanswered, Why};

/// The most of them that are kept. Nobody reads older ones.
const KEPT: usize = 32;

/// One such end, for as long as the reader leaves it there.
pub(super) struct Ended {
    end: Unanswered,
    seq: usize,
    /// The bot, once it is known which it was.
    name: Option<String>,
}
/// What its row shows of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Note {
    /// Its number among all that a bot was given.
    seq: usize,
    name: Option<String>,
    why: Why,
}

impl Note {
    /// What became of the call, and the bot's own reason for a no.
    fn says(&self) -> (String, Option<String>) {
        let unnamed = || tr!("Bot", "The bot", "Der Bot").to_owned();
        let name = self.name.as_deref().map_or_else(unnamed, plain);
        let text = match &self.why {
            Why::Declined(_) => tr_fmt!(
                "{name} odmówił odpowiedzi.",
                "{name} declined to answer.",
                "{name} hat die Antwort abgelehnt."
            ),
            Why::Timeout => tr_fmt!(
                "{name} nie odpowiedział na czas.",
                "{name} did not answer in time.",
                "{name} hat nicht rechtzeitig geantwortet."
            ),
            Why::Invalid => tr_fmt!(
                "{name} nie odpowiedział, bo ustawienia serwera zmieniły się w międzyczasie.",
                "{name} did not answer: the server's settings changed in the meantime.",
                "{name} hat nicht geantwortet: Die Einstellungen des Servers haben sich inzwischen geändert."
            ),
            Why::Unavailable => tr_fmt!(
                "{name} jest teraz niedostępny.",
                "{name} is not available now.",
                "{name} ist gerade nicht verfügbar."
            ),
        };
        let reason = match &self.why {
            Why::Declined(Some(reason)) => Some(bots_reason(reason)),
            _ => None,
        };
        (text, reason)
    }
}

impl Row {
    /// Its notices in a column `w` wide, one under the other, each with its
    /// number.
    fn lay_notes(&self, w: u32) -> impl Iterator<Item = (&Note, Laid)> {
        let mut top = 0;
        self.unanswered.iter().map(move |note| {
            let laid = Laid::of(note.says(), true, w, 0, top);
            top = laid.end;
            (note, laid)
        })
    }
    /// How much they add under the message.
    pub(crate) fn notes_height(&self, w: u32) -> u32 {
        let last = self.lay_notes(w).last();
        last.map_or(0, |(_, laid)| laid.end.div_ceil(100))
    }
}

impl ChatScene {
    /// A call of a bot's that nothing came of, as the hub says it.
    pub(in crate::chat_ops) fn call_ended(&mut self, end: Unanswered) {
        let given = &mut self.given;
        if given.ended.iter().any(|other| other.end.id == end.id) {
            return;
        }
        let seq = given.next;
        given.next += 1;
        let writes = end.bot.as_ref().map(|bot| bot.author_id.clone());
        let name = end.bot.as_ref().map(|bot| bot.name.clone());
        given.ended.push(Ended { end, seq, name });
        if given.ended.len() > KEPT {
            let old = given.ended.remove(0);
            self.unnote(old.seq);
        }
        self.note_unanswered();
        // It writes no more.
        if let Some(author) = writes {
            self.remove_typist(&author);
        }
        self.fit_room();
        self.refresh();
    }
    /// Puts the notices under their messages, as far as those are here.
    pub(crate) fn note_unanswered(&mut self) {
        let (column, style) = (self.geometry.column(), self.appearance.style);
        for ended in &mut self.given.ended {
            let room = &mut self.rooms[self.active];
            let of = |row: &Row| {
                row.remote
                    .as_ref()
                    .is_some_and(|m| m.id == ended.end.message)
            };
            let Some(i) = room.messages.iter().rposition(of) else {
                continue;
            };
            let row = &mut room.messages[i];
            if row.unanswered.iter().any(|note| note.seq == ended.seq) {
                continue;
            }
            if ended.name.is_none() {
                ended.name = called(row, ended.end.reply);
            }
            row.unanswered.push(Note {
                seq: ended.seq,
                name: ended.name.clone(),
                why: ended.end.why.clone(),
            });
            let height = row.height(column, style);
            room.timeline.set_height(i, height);
        }
    }
    /// Takes notice `seq` off its message.
    fn unnote(&mut self, seq: usize) {
        let (column, style) = (self.geometry.column(), self.appearance.style);
        let room = &mut self.rooms[self.active];
        let on = |row: &Row| row.unanswered.iter().any(|note| note.seq == seq);
        if let Some(i) = room.messages.iter().position(on) {
            let row = &mut room.messages[i];
            row.unanswered.retain(|note| note.seq != seq);
            let height = row.height(column, style);
            room.timeline.set_height(i, height);
        }
    }
    /// "Zamknij" on notice `seq`.
    pub(crate) fn unanswered_activate(&mut self, seq: usize) {
        self.given.ended.retain(|ended| ended.seq != seq);
        self.focus.focused = None;
        self.unnote(seq);
        self.fit_room();
        self.refresh();
    }
    /// "Zamknij" of every notice under row `i` of `front`.
    pub(crate) fn note_stops(&self, front: &Front, i: usize) -> Vec<(Control, Rect)> {
        let (x, y) = (front.text(), front.row_end(i));
        let notes = front.messages[i].lay_notes(front.column);
        let stop = |(note, laid): (&Note, Laid)| {
            let r = moved(laid.dismiss?, x, y);
            Some((Control::Unanswered(i, note.seq), r))
        };
        notes.filter_map(stop).collect()
    }
    pub(crate) fn paint_notes(&self, s: &mut Surface, front: &Front, i: usize) {
        let row = &front.messages[i];
        if row.unanswered.is_empty() {
            return;
        }
        let at = (front.text(), front.row_end(i));
        s.nudged(front.end_nudge(s.scale(), i), |s| {
            for (note, laid) in row.lay_notes(front.column) {
                self.paint_notice_box(s, &laid, at, Control::Unanswered(i, note.seq));
            }
        });
    }
    /// What a reader is told of the notices under row `i`.
    pub(crate) fn accessible_notes(&self, tree: &mut Snapshot, front: &Front, i: usize) {
        let (x, y) = (front.text(), front.row_end(i));
        for (note, laid) in front.messages[i].lay_notes(front.column) {
            let Some(r) = laid.card(x, y).intersection(front.view) else {
                continue;
            };
            let (text, reason) = note.says();
            let own = web!("integration.command.private").to_owned();
            let said = [Some(text), reason, Some(own)].into_iter().flatten();
            let mut node = Node::new(Role::Note);
            node.set_label(said.collect::<Vec<_>>().join("\n"));
            let at = format!("unanswered-{}", note.seq);
            tree.plain(Target::MessageLine(at, access::Line::Command), r, node);
        }
    }
}

/// The name of the bot that `row` called, where the server does not say it:
/// the one whose message it answers, or the only one it names.
fn called(row: &Row, reply: bool) -> Option<String> {
    if reply {
        return Some(row.wire()?.reply_to.as_ref()?.author_name.clone());
    }
    let mut named = row.called_bots();
    let first = named.next()?;
    named.all(|name| name == first).then(|| first.to_owned())
}
