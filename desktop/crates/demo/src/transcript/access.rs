//! The messages on screen as a screen reader has them, in a channel and in
//! a thread: the lines drawn over a message, then the message itself.
use super::*;
use crate::accessibility::live::{Log, Place, TAIL};
use crate::accessibility::{Snapshot, Target};
use crate::chat_ops::{parts::Stands, plays};
use crate::inline::access::headed;
use crate::inline::stops::Stop;
use crate::select::List;
use accesskit::{Action as Request, Node, Role};
use stellarr_client::chat_ops::Attachment;

/// A line over a message, read on its own as the web's page has it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Line {
    Day,
    Unread,
    Reply,
    Command,
}

fn say(tree: &mut Snapshot, at: Target, r: Rect, clip: Rect, words: &str) {
    if let Some(r) = r.intersection(clip)
        && !words.is_empty()
    {
        let mut node = Node::new(Role::Label);
        node.set_value(words);
        tree.plain(at, r, node);
    }
}

/// How many of `rows` the server has. Yours on its way comes after them and
/// is told once, when it is real.
fn settled(rows: &[Row]) -> usize {
    let last = rows.iter().rposition(|row| !row.outgoing());
    last.map_or(0, |i| i + 1)
}

/// A stop in a message's words, after them. An uncovered spoiler is plain
/// words that have the keyboard until it goes on. `lit` is what the arrows
/// are on in the list the stop has opened.
pub(crate) fn word(
    tree: &mut Snapshot,
    at: Target,
    r: Rect,
    row: &Row,
    stop: Stop,
    focused: bool,
    lit: Option<&str>,
) {
    let Some(name) = row.word_name(stop) else {
        return;
    };
    let role = match stop {
        Stop::Link(_) => Role::Link,
        Stop::Spoiler(_) if row.word_press(stop).is_none() => Role::Label,
        Stop::View(_) => Role::Group,
        _ => Role::Button,
    };
    let node = tree.control(at, r, role, &name, focused);
    match role {
        Role::Link => node.add_action(Request::Click),
        Role::Label => node.set_value(name),
        _ => {}
    }
    if let Some(open) = row.word_open(stop) {
        node.set_expanded(open || lit.is_some());
    }
    if let Some(lit) = lit {
        node.set_value(lit);
    }
}

impl Row {
    /// What a reader's node for row `i`, or for a line over it, is known by.
    fn target(&self, i: usize, line: Option<Line>) -> Target {
        match (self.private(), line) {
            (Some(p), None) => Target::Private(p.id().clone()),
            (Some(p), Some(line)) => Target::PrivateLine(p.id().clone(), line),
            (None, None) => Target::Message(self.id(i)),
            (None, Some(line)) => Target::MessageLine(self.id(i), line),
        }
    }
    /// The message with `author`, whose it is. One that goes on a block says
    /// its words alone.
    fn spoken(&self, author: Option<&str>, body: &str) -> String {
        let pin = if self.pinned() {
            web!("message.pinned")
        } else {
            ""
        };
        if let Some(author) = author {
            let tag = self.tag().unwrap_or_default();
            headed(&[author, tag, self.stamp(), pin], body)
        } else {
            headed(&[pin], body)
        }
    }
    /// The words with what hangs under them: a poll with its answers and the
    /// files by name. `apart` leaves out what has nodes of its own in the
    /// channel: the poll, the pictures and the players.
    fn whole(&self, apart: bool) -> String {
        let mut body = self.spoken_body();
        let poll = self.wire().and_then(|m| m.poll.as_ref());
        let poll = poll.into_iter().filter(|_| !apart).flat_map(|p| {
            let answers = p.answers.iter().map(|a| a.text.clone());
            std::iter::once(p.question.clone()).chain(answers)
        });
        let files = self.files().iter();
        let files = files
            .filter(|f| !apart || self.stands(f) == Stands::Card)
            .map(attached);
        for words in poll.chain(files) {
            if !body.is_empty() {
                body.push('\n');
            }
            body.push_str(&words);
        }
        body
    }
    /// The answered message in short, as its line has it.
    fn quoted(&self) -> Option<String> {
        let quote = channel_panel::snippet(self.reply.as_ref()?);
        Some(match self.wire().and_then(|m| m.reply_to.as_ref()) {
            Some(q) => format!("@{} {quote}", q.author_name),
            None => quote,
        })
    }
    /// The message as it is told when it arrives: every line of it, and
    /// whose it is when it starts a block.
    fn told(&self, author: &str) -> String {
        let over = (!self.grouped).then(|| [self.quoted(), self.used_command()]);
        let mut lines: Vec<String> = over.into_iter().flatten().flatten().collect();
        lines.push(self.spoken((!self.grouped).then_some(author), &self.whole(false)));
        lines.join("\n")
    }
    /// The day the message starts and the line where unread ones begin,
    /// drawn from `r`'s top.
    fn accessible_dividers(&self, tree: &mut Snapshot, i: usize, mut r: Rect, clip: Rect) {
        let Some(meta) = &self.remote else { return };
        let line = |line| self.target(i, Some(line));
        if meta.day_start {
            r.height = reading::DAY_LINE;
            let day = self.time.get(..10).and_then(|iso| {
                stellarr_client::chat_ops::agenda::clock::day_heading(iso, language::current())
            });
            say(tree, line(Line::Day), r, clip, &day.unwrap_or_default());
            r.y += r.height as i32;
        }
        if meta.unread {
            r.height = reading::UNREAD_LINE;
            say(tree, line(Line::Unread), r, clip, web!("message.unread"));
        }
    }
}

impl ChatScene {
    /// Message `i` on screen, as far as it shows inside `clip`. The first one
    /// on screen says whose it is even deep in a block: the line that names
    /// the author is not on screen to be read.
    pub(crate) fn accessible_message(&self, tree: &mut Snapshot, i: usize, clip: Rect) {
        let front = self.front();
        let (row, style) = (&front.messages[i], front.style);
        let top = front.row_y(i);
        let strip =
            |from: u32, height: u32| Rect::new(clip.x, top + from as i32, clip.width, height);
        row.accessible_dividers(tree, i, strip(row.block_lead(style), 0), clip);
        let mut from = row.day_inset(style);
        if let Some(height) = row.notice() {
            let words = self.notice_words(i).unwrap_or_default();
            say(tree, row.target(i, None), strip(from, height), clip, &words);
            return;
        }
        if !row.grouped {
            from = row.head_top(style);
            let line = |line| row.target(i, Some(line));
            if let Some(words) = row.quoted() {
                say(
                    tree,
                    line(Line::Reply),
                    strip(from, row.reply_line(style)),
                    clip,
                    &words,
                );
                from += row.reply_line(style);
            }
            if let Some(used) = row.used_command() {
                say(
                    tree,
                    line(Line::Command),
                    strip(from, USED_LINE),
                    clip,
                    &used,
                );
                from = row.author_top(style);
            }
        }
        let whose = !row.grouped || front.timeline.visible().next() == Some(i);
        let whose = whose.then(|| self.author_of(row));
        let words = row.spoken(whose, &row.whole(true));
        let height = front.timeline.height(i).saturating_sub(from);
        say(tree, row.target(i, None), strip(from, height), clip, &words);
        // A conversation's own controls bring the words of its rows.
        if front.private() {
            return;
        }
        for (stop, boxes) in self.row_words(i) {
            if let Some(r) = boxes.iter().find_map(|r| r.intersection(clip)) {
                let c = Control::Words(i, stop);
                let focused = self.focus.focused == Some(c) && !self.panel_has_focus();
                let lit = self.lit_language(List::Front, i, stop);
                word(tree, Target::Shell(c), r, row, stop, focused, lit);
            }
        }
    }

    /// The end of the open channel, as far as arrivals are told from it.
    pub(crate) fn channel_log(&self) -> Log {
        let rows = &self.room().messages;
        let end = settled(rows);
        let from = end.saturating_sub(TAIL);
        Log {
            place: Place::Channel,
            rows: (from..end)
                .map(|i| (rows[i].id(i), rows[i].told(self.author_of(&rows[i]))))
                .collect(),
        }
    }
    /// The same of the open thread, whose messages always say whose they are.
    pub(crate) fn thread_log(&self) -> Option<Log> {
        let (root, rows) = self.thread_history()?;
        let end = settled(rows);
        let from = end.saturating_sub(TAIL);
        Some(Log {
            place: Place::Thread(root.to_owned()),
            rows: (from..end)
                .map(|i| {
                    (
                        rows[i].id(i),
                        rows[i].spoken(Some(self.author_of(&rows[i])), &rows[i].whole(false)),
                    )
                })
                .collect(),
        })
    }
    /// What an editor over a message on screen says it could not do.
    pub(crate) fn edit_refused(&self) -> Option<&'static str> {
        let room = self.room();
        let shown = room.timeline.visible().map(|i| &room.messages[i]);
        let thread = self.thread_rows_on_screen().map(|(.., row)| row);
        shown
            .chain(thread)
            .find_map(|row| row.edit.as_ref()?.problem())
    }

    /// The thread's messages between its header and its field, each with its
    /// author, as the panel draws them.
    pub(crate) fn accessible_thread_messages(&self, tree: &mut Snapshot) {
        let clip = self.thread_body();
        for (i, top, height, row) in self.thread_rows_on_screen() {
            row.accessible_dividers(tree, i, Rect::new(clip.x, top, clip.width, 0), clip);
            let from = row.divider_inset();
            let r = Rect::new(
                clip.x,
                top + from as i32,
                clip.width,
                height.saturating_sub(from),
            );
            say(
                tree,
                row.target(i, None),
                r,
                clip,
                &row.spoken(Some(self.author_of(row)), &row.whole(false)),
            );
            for (stop, boxes) in self.thread_row_words(i) {
                if let Some(r) = boxes.iter().find_map(|r| r.intersection(clip)) {
                    let focused = self.thread_word_focused() == Some((i, stop));
                    let lit = self.lit_language(List::Thread, i, stop);
                    let at = Target::ThreadWords(i, stop);
                    word(tree, at, r, row, stop, focused, lit);
                }
            }
        }
    }
}

/// What a message carries, as the web's page has it: a picture and what
/// plays by its name alone, a card by its label.
pub(crate) fn attached(f: &Attachment) -> String {
    if f.is_voice_message {
        web!("attachment.voiceMessageLabel").to_owned()
    } else if f.content_type.starts_with("image/") || plays(f).is_some() {
        f.name.clone()
    } else {
        file_words(&f.name)
    }
}

/// A file by its name, as the web labels its card.
pub(crate) fn file_words(name: &str) -> String {
    tr_fmt!("Załącznik {name}", "Attachment {name}", "Anhang {name}")
}
