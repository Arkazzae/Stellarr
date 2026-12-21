//! The messages on screen as a screen reader has them, in a channel and in
//! a thread: the lines drawn over a message, then the message itself.
use super::*;
use crate::accessibility::{Snapshot, Target};
use crate::inline::access::headed;
use accesskit::{Node, Role};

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

impl Row {
    /// The message with whose it is when `whose` asks for that. A message
    /// that goes on a block says its words alone.
    fn spoken(&self, whose: bool, body: &str) -> String {
        let pin = if self.pinned() {
            web!("message.pinned")
        } else {
            ""
        };
        if whose {
            let tag = self.tag().unwrap_or_default();
            headed(&[self.name(), tag, self.stamp(), pin], body)
        } else {
            headed(&[pin], body)
        }
    }
    /// The day the message starts and the line where unread ones begin,
    /// drawn from `r`'s top.
    fn accessible_dividers(&self, tree: &mut Snapshot, id: &str, mut r: Rect, clip: Rect) {
        let Some(meta) = &self.remote else { return };
        let line = |line| Target::MessageLine(id.to_owned(), line);
        if meta.day_start {
            r.height = 40;
            let day = self.time.get(..10).and_then(|iso| {
                stellarr_client::chat_ops::agenda::clock::day_heading(iso, language::current())
            });
            say(tree, line(Line::Day), r, clip, &day.unwrap_or_default());
            r.y += 40;
        }
        if meta.unread {
            r.height = reading::UNREAD_LINE;
            say(tree, line(Line::Unread), r, clip, web!("message.unread"));
        }
    }
}

impl ChatScene {
    /// Channel message `i`, as far as it shows inside `clip`. The first one
    /// on screen says whose it is even deep in a block: the line that names
    /// the author is not on screen to be read.
    pub(crate) fn accessible_message(&self, tree: &mut Snapshot, i: usize, clip: Rect) {
        let room = self.room();
        let row = &room.messages[i];
        let style = self.appearance.style;
        let id = row.id(i);
        let top = self.row_y(i);
        let strip =
            |from: u32, height: u32| Rect::new(clip.x, top + from as i32, clip.width, height);
        row.accessible_dividers(tree, &id, strip(row.block_lead(style), 0), clip);
        let mut from = row.day_inset(style);
        if !row.grouped {
            from = row.head_top(style);
            let line = |line| Target::MessageLine(id.clone(), line);
            if let Some(reply) = &row.reply {
                let quote = channel_panel::snippet(reply);
                let words = match row.wire().and_then(|m| m.reply_to.as_ref()) {
                    Some(q) => format!("@{} {quote}", q.author_name),
                    None => quote,
                };
                say(
                    tree,
                    line(Line::Reply),
                    strip(from, REPLY_LINE),
                    clip,
                    &words,
                );
                from += REPLY_LINE;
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
        let whose = !row.grouped || room.timeline.visible().next() == Some(i);
        let words = row.spoken(whose, &row.spoken_body());
        let height = room.timeline.height(i).saturating_sub(from);
        say(tree, Target::Message(id), strip(from, height), clip, &words);
    }

    /// The thread's messages between its header and its field, each with its
    /// author, as the panel draws them. What hangs under the words is told
    /// with them: a poll by its question, a file by its name.
    pub(crate) fn accessible_thread_messages(&self, tree: &mut Snapshot) {
        let clip = self.thread_body();
        for (i, top, height, row) in self.thread_rows_on_screen() {
            let id = row.id(i);
            row.accessible_dividers(tree, &id, Rect::new(clip.x, top, clip.width, 0), clip);
            let from = row.divider_inset();
            let mut body = row.spoken_body();
            if let Some(m) = row.wire() {
                let poll = m.poll.iter().map(|p| p.question.clone());
                let files = m.attachments.iter().map(|f| file_words(&f.name));
                for words in poll.chain(files) {
                    if !body.is_empty() {
                        body.push('\n');
                    }
                    body.push_str(&words);
                }
            }
            let r = Rect::new(
                clip.x,
                top + from as i32,
                clip.width,
                height.saturating_sub(from),
            );
            say(tree, Target::Message(id), r, clip, &row.spoken(true, &body));
        }
    }
}

/// A file by its name, as the web labels its card.
pub(crate) fn file_words(name: &str) -> String {
    tr_fmt!("Załącznik {name}", "Attachment {name}", "Anhang {name}")
}
