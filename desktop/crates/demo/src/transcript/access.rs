//! The messages on screen as a screen reader has them, in a channel and in
//! a thread: the lines drawn over a message, then the message itself.
use super::*;
use crate::accessibility::live::{Log, Place, TAIL};
use crate::accessibility::parts::Part;
use crate::accessibility::typed::Wrap;
use crate::accessibility::{Snapshot, Target};
use crate::chat_ops::{parts::Stands, plays};
use crate::embeds::Card;
use crate::inline::access::headed;
use crate::inline::stops::Stop;
use crate::social::{EmojiPlace, EmojiStop};
use accesskit::{Action as Request, HasPopup, Node, Role, Toggled};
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
        Stop::Spoiler(_) | Stop::Translation if row.word_press(stop).is_none() => Role::Label,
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

impl ChatScene {
    fn reaction_place(&self) -> Option<EmojiPlace> {
        Some(self.emoji_place(self.reaction_picker_rect()?, true))
    }
    /// The grid that picks a reaction. It takes every key.
    pub(crate) fn accessible_reaction_emoji(&self, tree: &mut Snapshot) -> bool {
        let place = self.reaction_place();
        if let Some(place) = place {
            let name = web!("message.action.chooseReaction");
            self.entries.picker.read(tree, place, name);
        }
        place.is_some()
    }
    pub(crate) fn focus_reaction_emoji(&mut self, stop: &EmojiStop) -> bool {
        let place = self.reaction_place();
        place.is_some_and(|place| self.entries.picker.take(stop, place))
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
    /// The words with what hangs under them: the cards of its links, a poll
    /// with its answers and the files by name. `apart` leaves out what has
    /// nodes of its own in the channel: the cards, the poll, the pictures and
    /// the players.
    fn whole(&self, apart: bool) -> String {
        let mut body = self.spoken_body();
        let cards = self.cards().iter().filter(|_| !apart).map(Card::told);
        let poll = self.wire().and_then(|m| m.poll.as_ref());
        let poll = poll.into_iter().filter(|_| !apart).flat_map(|p| {
            let answers = p.answers.iter().map(|a| a.text.clone());
            std::iter::once(p.question.clone()).chain(answers)
        });
        let files = self.files().iter();
        let files = files
            .filter(|f| !apart || self.stands(f) == Stands::Card)
            .map(attached);
        let line = self.line.told().filter(|_| apart).map(str::to_owned);
        for words in line.into_iter().chain(cards).chain(poll).chain(files) {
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
    /// Message `i` of `front` on screen, as far as it shows. The first one on
    /// screen says whose it is even deep in a block: the line that names the
    /// author is not on screen to be read. The channel hands the stops of its
    /// rows from the top, and those over and in this one stand here.
    pub(crate) fn accessible_message(
        &self,
        tree: &mut Snapshot,
        front: &Front,
        i: usize,
        stops: &[(Control, Rect)],
    ) {
        let clip = front.view;
        let (row, style) = (&front.messages[i], front.style);
        let top = front.row_y(i);
        let strip =
            |from: u32, height: u32| Rect::new(clip.x, top + from as i32, clip.width, height);
        row.accessible_dividers(tree, i, strip(row.block_lead(style), 0), clip);
        let head = stops.iter().filter_map(|&(c, r)| match c {
            Control::Head(n, stop) if n == i => Some((stop, r)),
            _ => None,
        });
        let button = |tree: &mut Snapshot, stop: HeadStop, r: Rect, name: &str| {
            let Some(r) = r.intersection(clip) else {
                return;
            };
            let (at, focused) = self.row_node(front, Control::Head(i, stop));
            let node = tree.control(at, r, Role::Button, name, focused);
            match stop {
                HeadStop::Reply => node.set_description(web!("message.goTo")),
                _ => node.set_has_popup(HasPopup::Dialog),
            }
        };
        let mut from = row.day_inset(style);
        if let Some(height) = row.notice() {
            let words = self.notice_words(i).unwrap_or_default();
            let r = strip(from, height.rounded());
            say(tree, row.target(i, None), r, clip, &words);
            return;
        }
        if !row.grouped {
            from = row.head_top(style);
            let line = |line| row.target(i, Some(line));
            if let Some(words) = row.quoted() {
                // It leads to the message it quotes, where it is known.
                let mut head = head.clone();
                if let Some((stop, r)) = head.find(|(s, _)| *s == HeadStop::Reply) {
                    button(tree, stop, r, &words);
                } else {
                    let r = strip(from, row.reply_line(style));
                    say(tree, line(Line::Reply), r, clip, &words);
                }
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
        let author = self.author_of(row);
        let whose = !row.grouped || front.timeline.visible().next() == Some(i);
        let whose = whose.then_some(author);
        let words = row.spoken(whose, &row.whole(true));
        let under = row.notes_height(front.column);
        let height = front.timeline.height(i).saturating_sub(from + under);
        say(tree, row.target(i, None), strip(from, height), clip, &words);
        for (stop, r) in head {
            match stop {
                HeadStop::Reply => {}
                HeadStop::Face => {
                    let name = tr_fmt!("Profil: {}", "Profile: {}", "Profil: {}", author);
                    button(tree, stop, r, &name);
                }
                HeadStop::Name => button(tree, stop, r, author),
            }
        }
        for &(c, r) in stops {
            if let Control::Words(n, stop) = c
                && n == i
                && let Some(r) = r.intersection(clip)
            {
                let (at, focused) = self.row_node(front, c);
                let lit = self.lit_language(front.list(), i, stop);
                word(tree, at, r, row, stop, focused, lit);
            }
        }
    }
    /// What the control `c` of a message of `front` is in the tree, and
    /// whether it has the keyboard.
    pub(crate) fn row_node(&self, front: &Front, c: Control) -> (Target, bool) {
        if front.thread() {
            return (Target::ThreadEntry(c), self.thread_keyed() == Some(c));
        }
        let focused = self.focus.focused == Some(c) && !self.panel_has_focus();
        (Target::Shell(c), focused)
    }
    /// The messages of `front` on screen, each followed by its own among
    /// `stops`, which come from the top.
    pub(crate) fn accessible_rows(
        &self,
        tree: &mut Snapshot,
        front: &Front,
        stops: &[(Control, Rect)],
    ) {
        let mut rows = front.timeline.visible().peekable();
        let mut read = |tree: &mut Snapshot, last: usize| {
            while let Some(i) = rows.next_if(|i| *i <= last) {
                self.accessible_message(tree, front, i, stops);
                self.accessible_clips(tree, front, i);
                self.accessible_pictures(tree, front, i, front.view);
                self.accessible_poll(tree, front, i);
                self.accessible_event(tree, front, i);
                self.accessible_notes(tree, front, i);
            }
        };
        for &(c, field) in stops {
            if let Some(i) = row_control(c) {
                read(tree, i);
            }
            // What stands over a message and in its words was read with it.
            if matches!(c, Control::Words(..) | Control::Head(..)) {
                continue;
            }
            let name = self.entry_control_name(front, c);
            let (Some(name), Some(r)) = (name, field.intersection(front.view)) else {
                continue;
            };
            let role = match c {
                Control::EditField(_) => Role::MultilineTextInput,
                Control::Preview(i, k) if self.preview_links(front, i, k) => Role::Link,
                _ => Role::Button,
            };
            let (at, focused) = self.row_node(front, c);
            let node = tree.control(at, r, role, &name, focused);
            if role == Role::Link {
                node.add_action(Request::Click);
            }
            if let Control::Fetch(i, n) = c
                && let Some(m) = front.messages[i].wire()
            {
                self.save_node(node, &m.attachments[n].id);
            }
            self.entry_state(front, c, node);
            if let Control::EditField(i) = c
                && let Some(edit) = &front.messages[i].edit
            {
                tree.typed(&edit.draft, Wrap::Message(field, edit.hand()));
            }
        }
        read(tree, usize::MAX);
    }

    /// Which reactions are yours and whether the message is pinned, as the
    /// web's buttons say it, and what opens something.
    fn entry_state(&self, front: &Front, c: Control, node: &mut Node) {
        let row = |i: usize| front.messages.get(i);
        let mine = |i, emoji: &str| {
            row(i).is_some_and(|r| r.reactions().any(|(e, _, mine)| mine && e == emoji))
        };
        match c {
            Control::Quick(i, k) => {
                let quick = self.quick_reactions();
                let on = quick.get(usize::from(k)).is_some_and(|e| mine(i, e));
                node.set_toggled(Toggled::from(on));
            }
            Control::ReactionChip(i, n) => {
                let chip = row(i).and_then(|r| r.reactions().nth(usize::from(n)));
                node.set_toggled(Toggled::from(chip.is_some_and(|(_, _, mine)| mine)));
            }
            Control::Pin(i) => {
                node.set_toggled(Toggled::from(row(i).is_some_and(Row::pinned)));
            }
            Control::Pick(_) | Control::More(_) => {
                node.set_has_popup(HasPopup::Dialog);
                node.set_expanded(false);
            }
            _ => {}
        }
    }

    /// The end of the open channel, as far as arrivals are told from it.
    pub(crate) fn channel_log(&self) -> Log {
        self.log(Place::Channel, &self.room().messages)
    }
    /// The same of the open thread.
    pub(crate) fn thread_log(&self) -> Option<Log> {
        let (root, rows) = self.thread_history()?;
        Some(self.log(Place::Thread(root.to_owned()), rows))
    }
    fn log(&self, place: Place, rows: &[Row]) -> Log {
        let end = settled(rows);
        let from = end.saturating_sub(TAIL);
        Log {
            place,
            rows: (from..end)
                .map(|i| (rows[i].id(i), rows[i].told(self.author_of(&rows[i]))))
                .collect(),
        }
    }
    /// What an editor over a message on screen says it could not do.
    pub(crate) fn edit_refused(&self) -> Option<&'static str> {
        let room = self.room();
        let shown = room.timeline.visible().map(|i| &room.messages[i]);
        shown
            .chain(self.panel.visible_thread_rows())
            .find_map(|row| row.edit.as_ref()?.problem())
    }

    /// The thread's messages between its header and its field.
    pub(crate) fn accessible_thread_messages(&self, tree: &mut Snapshot) {
        let Some(front) = self.thread_front() else {
            return;
        };
        if front.messages.is_empty() {
            // A failure is said with the thread's other refusals.
            if let Some(words) = self.thread_loads() {
                let mut node = Node::new(Role::Label);
                node.set_value(words);
                tree.plain(Target::Read, front.view, node);
            }
            return;
        }
        self.accessible_part(tree, Part::Replies, front.view);
        let outer = tree.enter();
        self.accessible_rows(tree, &front, &self.thread_row_stops());
        tree.leave(outer);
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
