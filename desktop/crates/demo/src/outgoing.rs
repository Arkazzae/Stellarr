//! Your own messages on their way. Each stands in the list from the moment
//! it is sent, as the web's `optimisticMessage` does, until the server's
//! copy takes its place or the send fails (`state/chat/useChatComposer.ts`).
//! They live only here. The worker never hears of them, so none is kept on
//! this device and none moves an unread count or a read mark.
use super::*;
use std::{collections::HashMap, sync::Arc};
use stellarr_client::{
    Message as Wire, Quote,
    chat_ops::agenda::clock::{Timestamp, stamp},
};

/// What the ID of a message on its way starts with. The server's never do.
const MARK: &str = "outgoing-";
/// `PREVIEW_CHARS`: how much of a message its answer quotes.
const PREVIEW: usize = 140;
/// How far this clock may run ahead of the server's before a copy that
/// comes in a list not read yet is taken for an older message.
const SLACK_MS: i64 = 5 * 60 * 1000;

/// Whether `id` is of a message the server does not have yet, so nothing
/// can be asked about it.
pub(crate) fn is_outgoing(id: &str) -> bool {
    id.starts_with(MARK)
}

struct Sent {
    wire: Arc<Wire>,
    /// When the newest message of the list was written. The server's copy
    /// is newer.
    after: String,
    /// The server has not answered yet. After a refusal the message waits
    /// here for the same one to be sent again.
    out: bool,
    /// Its copy stands in the list already: the hub was faster than the
    /// answer.
    real: bool,
}

/// The last message each room sent, until the server confirms it: a room
/// sends one at a time.
#[derive(Default)]
pub(crate) struct Outgoing {
    next: u64,
    rooms: HashMap<usize, Sent>,
}

/// UTC times compare as text once a whole second sorts before its fractions.
fn utc(time: &str) -> &str {
    time.trim_end_matches('Z')
}
/// The same words, answer and files. The server may list the files in an
/// order of its own.
fn same(a: &Wire, b: &Wire) -> bool {
    let answered = |m: &Wire| m.reply_to.as_ref().map(|q| q.id.clone());
    a.content.trim() == b.content.trim()
        && answered(a) == answered(b)
        && a.attachments.len() == b.attachments.len()
        && (a.attachments.iter()).all(|f| b.attachments.iter().any(|g| g.id == f.id))
}

impl Sent {
    /// Whether `m` is what the server made of this message. The hub names
    /// no send, so its words, its answer and its files have to say it.
    fn is_copy(&self, m: &Wire) -> bool {
        m.author.id == self.wire.author.id
            && m.integration.is_none()
            && utc(&m.created_at) > utc(&self.after)
            && same(&self.wire, m)
    }
}
impl Outgoing {
    /// The room is not the viewer's any more, and no answer is waited for.
    pub(crate) fn forget(&mut self, room: usize) {
        self.rooms.remove(&room);
    }
    /// The message of `room` that stands in the list with no copy there yet.
    fn shown(&self, room: usize) -> Option<&Sent> {
        self.rooms.get(&room).filter(|s| s.out && !s.real)
    }
    /// The one that answers in the thread under `root`, unless `read`, what
    /// the server says is there, has it.
    pub(crate) fn in_thread(&self, room: usize, root: &str, read: &[Wire]) -> Option<Arc<Wire>> {
        let sent = self.shown(room)?;
        let answers = sent.wire.reply_to.as_ref().is_some_and(|q| q.id == root);
        (answers && !read.iter().any(|m| sent.is_copy(m))).then(|| sent.wire.clone())
    }
}

/// The message as a channel's list takes it.
fn line(m: &Arc<Wire>) -> Message<'_> {
    Message {
        raw: Some(m),
        id: &m.id,
        name: &m.author.display_name,
        created_at: &m.created_at,
        content: &m.content,
        edited: false,
        own: true,
        author_id: &m.author.id,
        reply: m.reply_to.as_ref().map(|q| q.preview.as_str()),
        likes: 0,
        liked: false,
    }
}
/// `messageReference`: a message in one line, over the answer to it.
fn quote(m: &Wire) -> Quote {
    let mut preview = m.content.split_whitespace().collect::<Vec<_>>().join(" ");
    if preview.is_empty()
        && let Some(poll) = &m.poll
    {
        preview.clone_from(&poll.question)
    }
    if preview.chars().count() > PREVIEW {
        preview = preview.chars().take(PREVIEW - 1).chain(['…']).collect()
    } else if preview.is_empty() && !m.attachments.is_empty() {
        preview = web!("format.attachmentPreview").into()
    }
    Quote {
        id: m.id.clone(),
        author_name: m.author.display_name.clone(),
        preview,
    }
}

impl Row {
    /// The server does not have it yet, so nothing can be done to it.
    pub(crate) fn outgoing(&self) -> bool {
        self.remote.as_ref().is_some_and(|m| is_outgoing(&m.id))
    }
    /// Takes the ID and the time of the server's copy, and stays the row it
    /// was.
    pub(crate) fn become_copy(&mut self, copy: &Wire) {
        self.time = stamp(&copy.created_at);
        if let Some(meta) = &mut self.remote {
            meta.id.clone_from(&copy.id);
            meta.stamp = Default::default();
        }
    }
}

impl ChatScene {
    /// Shows the message `action` sends, if it sends one, and takes the list
    /// to its end, as `ownSendToken` does.
    pub(crate) fn show_outgoing(&mut self, action: &Action) {
        let (room, answered, words, files) = match action {
            Action::Send(room, words) => (*room, None, words, &[][..]),
            Action::Reply(room, id, words) => (*room, Some(id), words, &[][..]),
            Action::Files {
                room,
                reply,
                content,
                files,
            } => (*room, reply.as_ref(), content, files.as_slice()),
            _ => return,
        };
        let Some(live) = &self.live else { return };
        let here = room == self.active && !self.no_text();
        let now = Timestamp::now();
        self.outgoing.next += 1;
        let mut wire = Wire {
            id: format!("{MARK}{}", self.outgoing.next),
            content: words.trim().into(),
            created_at: now.to_string(),
            reply_to: answered.map(|id| self.quoted(id)),
            attachments: self.chips.described(files),
            ..Wire::default()
        };
        wire.author.id.clone_from(&self.shell.me_id);
        wire.author.display_name.clone_from(&live.me);
        let newest = self.room().messages.iter().rev().find_map(Row::wire);
        let after = newest.filter(|_| here).map_or_else(
            || {
                let earlier = now.as_millisecond() - SLACK_MS;
                Timestamp::from_millisecond(earlier)
                    .map_or_else(|_| String::new(), |t| t.to_string())
            },
            |m| m.created_at.clone(),
        );
        let mut sent = Sent {
            wire: Arc::new(wire),
            after,
            out: true,
            real: false,
        };
        // Sent again after a lost answer, it may be in the list already.
        if let Some(failed) = self.outgoing.rooms.remove(&room)
            && same(&failed.wire, &sent.wire)
        {
            sent.after = failed.after;
            let mut rows = self.room().messages.iter().rev().filter_map(Row::wire);
            sent.real = here && rows.any(|m| sent.is_copy(m));
        }
        let wire = (!sent.real).then(|| sent.wire.clone());
        self.outgoing.rooms.insert(room, sent);
        if !here {
            return;
        }
        if let Some(wire) = &wire {
            let by = inline::Reading {
                gifs: &self.gifs,
                emoji: &self.images.emoji,
                people: &self.people,
                translations: &self.translations,
            };
            let mut row = Row::channel(line(wire), by);
            let (column, style) = (self.geometry.column(), self.appearance.style);
            let room = &mut self.rooms[room];
            row.group(room.messages.last());
            room.timeline.append(&[row.height(column, style)]);
            room.messages.push(row);
            self.show_in_thread(wire);
        }
        self.follow_outgoing();
        self.refresh();
    }
    /// The message `id` as the one that answers it quotes it. An answer
    /// goes to a message in the list or in the open thread.
    fn quoted(&self, id: &str) -> Quote {
        let rows = self.room().messages.iter().rev().filter_map(Row::wire);
        rows.chain(self.thread_message(id).and_then(Row::wire))
            .find(|m| m.id == id)
            .map_or_else(
                || Quote {
                    id: id.into(),
                    author_name: String::new(),
                    preview: String::new(),
                },
                |m| quote(m),
            )
    }
    /// The server's rows of a channel, and after them your message on its
    /// way, until one of the rows is it.
    pub fn snapshot<'a>(
        &mut self,
        index: usize,
        rows: impl IntoIterator<Item = Message<'a>>,
        older: bool,
    ) {
        let Some(sent) = (self.outgoing.shown(index)).filter(|_| index == self.active) else {
            return self.show_snapshot(index, rows, older);
        };
        let rows: Vec<Message<'_>> = rows.into_iter().collect();
        let mut newest = rows.iter().rev().filter_map(|m| m.raw);
        let Some(copy) = newest.find(|m| sent.is_copy(m)).cloned() else {
            let wire = sent.wire.clone();
            return self.show_snapshot(index, rows.into_iter().chain([line(&wire)]), older);
        };
        let id = sent.wire.id.clone();
        if let Some(sent) = self.outgoing.rooms.get_mut(&index) {
            sent.real = true
        }
        // The row it has stays and is only told what the server knows, so
        // nothing on it blinks or closes.
        let (column, style) = (self.geometry.column(), self.appearance.style);
        let room = &mut self.rooms[index];
        if let Some(i) = room.messages.iter().rposition(|row| row.has_id(&id)) {
            let (before, rest) = room.messages.split_at_mut(i);
            rest[0].become_copy(&copy);
            rest[0].group(before.last());
            room.timeline.set_height(i, rest[0].height(column, style));
        }
        self.settle_in_thread(&id, &copy);
        self.show_snapshot(index, rows, older)
    }
    /// The server's answer to what `room` sent. A message that failed goes
    /// from the list; its words, files and answer stay in the field.
    pub(crate) fn outgoing_answered(&mut self, room: usize, confirmed: bool) {
        let Some(sent) = self.outgoing.rooms.get_mut(&room).filter(|s| s.out) else {
            return;
        };
        sent.out = false;
        let gone = (!sent.real).then(|| sent.wire.id.clone());
        if confirmed && let Some(sent) = self.outgoing.rooms.remove(&room) {
            self.chips.forget(&sent.wire.attachments);
        }
        if let Some(id) = gone {
            self.take_outgoing_away(&id)
        }
    }
    fn take_outgoing_away(&mut self, id: &str) {
        let (column, style) = (self.geometry.column(), self.appearance.style);
        let room = &mut self.rooms[self.active];
        if let Some(i) = room.messages.iter().rposition(|row| row.has_id(id)) {
            let was = &room.timeline;
            let place = (was.offset() < was.max_offset()).then(|| was.offset());
            let mut heights: Vec<_> = (0..was.len()).map(|j| was.tall(j)).collect();
            heights.remove(i);
            room.messages.remove(i);
            if i < room.messages.len() {
                let (before, rest) = room.messages.split_at_mut(i);
                rest[0].group(before.last());
                heights[i] = rest[0].height(column, style);
            }
            room.timeline.refill(&heights);
            if let Some(y) = place {
                room.timeline.scroll_to(y)
            }
            // What was held on the row is held on nothing.
            self.focus.pressed = None;
            if let Some(
                Control::RowAt(j)
                | Control::Preview(j, _)
                | Control::Clip(j, ..)
                | Control::Picture(j, _)
                | Control::Fetch(j, _),
            ) = self.focus.focused
                && j >= i
            {
                self.focus.focused = None
            }
            self.outgoing_gone();
            self.retain_gallery();
        }
        self.take_from_thread(id);
        self.refresh();
    }
}

#[cfg(test)]
pub(crate) mod tests;
