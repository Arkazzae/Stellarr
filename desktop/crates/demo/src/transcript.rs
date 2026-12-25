//! One message of the channel transcript as the web's `MessageEntry` draws
//! it: the toolbar that hangs over it (`MessageToolbar.tsx`), the reaction
//! chips under it (`Reactions.tsx`), the reaction picker
//! (`ReactionPopover.tsx`), its right-click menu (`messageMenu.ts`), the
//! editor that rewrites it in place (`MessageEditor.tsx`) and the question
//! before it is deleted.
use super::*;
use std::collections::VecDeque;
use stellarr_client::chat_ops::{Op, ResultView};
use stellarr_ui::{icons::draw as icon, motion::FAST};

pub(crate) mod access;
mod action_sheet;
mod chips;
mod confirm;
mod edit;
mod front;
mod head;
pub(crate) mod jumbo;
mod menu;
mod older;
#[cfg(test)]
mod tests;
mod toolbar;

use action_sheet::ActionSheet;
pub(crate) use chips::{Pop, popped};
use chips::{chip_name, chip_stops};
pub(crate) use confirm::Deleting;
pub(crate) use edit::{EditInput, EditPart, EditSave, Editing};
pub(crate) use front::{Front, Marks, Origin, Top};
pub(crate) use head::{HeadStop, Spot};
pub(crate) use jumbo::pictographic;
#[cfg(test)]
pub(crate) use menu::Item as MenuEntry;
pub(crate) use menu::{DmTarget, MessageMenu};
pub(crate) use older::{OLDER_BAND, OLDER_REST, older_button, older_words};
pub(crate) use toolbar::{Button, bar_level};

/// Thumbs up, heart and tears of joy: what a toolbar offers before this
/// device has reacted with anything (`DEFAULT_QUICK_REACTIONS`).
const QUICK: [&str; 3] = ["👍", "❤️", "😂"];
/// Recent reactions kept for the quick row, as the picker's recents.
const RECENT: usize = stellarr_client::recent_reactions::LIMIT;

/// The transcript a message's picker, menu or toolbar was raised from. The
/// open thread's root sits in both, and so may its replies, so a message's
/// ID alone does not say which row it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Source {
    #[default]
    Channel,
    Thread,
}
/// What everything that moves on a message is known by: its transcript, the
/// channel, its ID, and its row where it has no ID.
pub(crate) type EntryKey<'a> = (Source, usize, &'a str, usize);

/// A reaction or a pin sent from a message, answered without a dialog.
#[derive(Debug, PartialEq, Eq)]
enum Quiet {
    React,
    Pin,
}

/// The picker raised from one message's toolbar or sheet.
struct Picking {
    id: String,
    source: Source,
    /// The control it was raised from, which takes focus back.
    from: Option<Control>,
    anchor: Rect,
}

#[derive(Default)]
pub(crate) struct Entries {
    /// Emoji this device reacted with or picked, newest first: the quick
    /// row's and every picker's recents.
    pub(crate) recent: Vec<String>,
    /// Where they are kept between runs; tests keep them in memory.
    recent_file: Option<std::path::PathBuf>,
    /// The quick row as the toolbars last drew it (`keepPlaces`).
    quick: Vec<String>,
    picker: social::EmojiPicker,
    picking: Option<Picking>,
    /// What went out from the toolbars, the chips and the menu, oldest
    /// first, with the channel it went to and, from a thread, the message
    /// whose thread reads it again; each answer settles the oldest.
    quiet: VecDeque<(usize, Quiet, Option<String>)>,
    /// The files being saved from their messages.
    pub(crate) saves: chat_ops::saves::Saves,
    pub(crate) menu: Option<MessageMenu>,
    pub(crate) deleting: Option<Deleting>,
    /// The phone's sheet of one message's actions.
    sheet: Option<ActionSheet>,
    /// What the last frame showed under the pointer, and what of the words.
    spot: std::cell::Cell<Option<Spot>>,
    touch: std::cell::Cell<Option<(usize, inline::Touch)>>,
}

/// Who may do what to one message (`Viewer` in `MessageToolbar.tsx`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Viewer {
    /// The message is yours.
    pub own: bool,
    /// You may moderate the channel: `manageMessages`.
    pub moderate: bool,
    /// You may add reactions, which brings the quick row.
    pub react: bool,
    /// Nobody rewrites it: a poll.
    pub fixed: bool,
    /// A webhook or a bot wrote it.
    pub marked: bool,
    /// You gave the command this bot's reply answers.
    pub invoked: bool,
}
impl Viewer {
    pub(crate) fn edit(self) -> bool {
        self.own && !self.fixed && !self.marked
    }
    pub(crate) fn pin(self) -> bool {
        self.moderate
    }
    /// A webhook's post or a bot's reply is nobody's own: a moderator
    /// removes it, and so does the member whose command a bot answered.
    pub(crate) fn delete(self) -> bool {
        if self.marked {
            self.moderate || self.invoked
        } else {
            self.own || self.moderate
        }
    }
}

/// The row a message control belongs to.
pub(crate) fn entry_of(c: Control) -> Option<usize> {
    match c {
        Control::Quick(i, _)
        | Control::Pick(i)
        | Control::Reply(i)
        | Control::Thread(i)
        | Control::Edit(i)
        | Control::Pin(i)
        | Control::Delete(i)
        | Control::Bar(i)
        | Control::ReactionChip(i, _)
        | Control::EditField(i)
        | Control::EditCancel(i)
        | Control::EditSave(i)
        | Control::Poll(i, _)
        | Control::Meeting(i, _)
        | Control::Words(i, _)
        | Control::Head(i, _) => Some(i),
        _ => None,
    }
}
/// The same with the phone's dots and what hangs under a message's words.
pub(crate) fn row_control(c: Control) -> Option<usize> {
    match c {
        Control::More(i)
        | Control::Preview(i, _)
        | Control::Clip(i, ..)
        | Control::Fetch(i, _)
        | Control::Unanswered(i, _) => Some(i),
        c => entry_of(c),
    }
}

/// The same message control on row `j`, once the rows have moved.
pub(crate) fn entry_moved(c: Control, j: usize) -> Control {
    use Control::*;
    match c {
        Quick(_, k) => Quick(j, k),
        Pick(_) => Pick(j),
        Reply(_) => Reply(j),
        Thread(_) => Thread(j),
        Edit(_) => Edit(j),
        Pin(_) => Pin(j),
        Delete(_) => Delete(j),
        Bar(_) => Bar(j),
        ReactionChip(_, n) => ReactionChip(j, n),
        EditField(_) => EditField(j),
        EditCancel(_) => EditCancel(j),
        EditSave(_) => EditSave(j),
        Poll(_, part) => Poll(j, part),
        Meeting(_, part) => Meeting(j, part),
        Words(_, stop) => Words(j, stop),
        Head(_, stop) => Head(j, stop),
        More(_) => More(j),
        Preview(_, k) => Preview(j, k),
        Clip(_, n, part) => Clip(j, n, part),
        Fetch(_, n) => Fetch(j, n),
        Unanswered(_, seq) => Unanswered(j, seq),
        other => other,
    }
}

/// A reaction as the server stores it: `:code:` names a server emoji.
pub(crate) fn custom_code(emoji: &str) -> Option<&str> {
    let code = emoji.strip_prefix(':')?.strip_suffix(':')?;
    (!code.is_empty()
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    .then_some(code)
}

impl Row {
    /// What moves on this message, row `i` of `room`'s `source`, is known by.
    /// A private message, which is in no room, never shares a channel's.
    pub(crate) fn key(&self, source: Source, room: usize, i: usize) -> EntryKey<'_> {
        if let Some(private) = self.private() {
            return (source, usize::MAX, private.id().text(), 0);
        }
        self.remote
            .as_ref()
            .map_or((source, room, "", i), |m| (source, room, m.id.as_str(), 0))
    }
    /// The reactions under the message: emoji, count and whether one is
    /// yours. A row the server has not described carries only its hearts.
    pub(crate) fn reactions(&self) -> impl Iterator<Item = (&str, u32, bool)> {
        let wire = self.wire();
        let hearts = (wire.is_none() && self.likes > 0).then_some((
            stellarr_client::HEART,
            self.likes,
            self.liked,
        ));
        wire.into_iter()
            .flat_map(|m| m.reactions.iter())
            .filter(|r| r.count > 0)
            .map(|r| (r.emoji.as_str(), r.count, r.mine))
            .chain(hearts)
            .take(255)
    }
    pub(crate) fn poll(&self) -> bool {
        self.wire().is_some_and(|m| m.poll.is_some())
    }
    /// Above a bot's reply: who gave the command and which one. Without a
    /// member it names the command alone; without a command nothing.
    pub(crate) fn used_command(&self) -> Option<String> {
        let marker = self.wire()?.integration.as_ref()?;
        if marker.kind != stellarr_client::chat_ops::integration::Integration::Bot {
            return None;
        }
        let typed = format!("/{}", marker.command.as_deref()?);
        let command = &typed;
        Some(match &marker.invoker {
            Some(who) => {
                let name = &who.display_name;
                tr_fmt!(
                    "Komenda {command} od {name}",
                    "{name} used {command}",
                    "{name} hat {command} verwendet"
                )
            }
            None => tr_fmt!(
                "Użyto komendy {}",
                "{} was used",
                "{} wurde verwendet",
                typed
            ),
        })
    }
    /// The message's own words at the size they are drawn: a cheer of one
    /// to three emoji is drawn large (`.msg-body.jumbo`).
    pub(crate) fn body_type(&self, style: Type) -> Type {
        if self.jumbo() {
            Type {
                size: jumbo::SIZE,
                leading: jumbo::LEADING,
                ..style
            }
        } else {
            style
        }
    }
}

impl ChatScene {
    /// What this reader may do to row `i`. The demo has every reaction.
    pub(crate) fn viewer(&self, i: usize) -> Viewer {
        self.room()
            .messages
            .get(i)
            .map_or_else(Viewer::default, |row| self.viewer_of(row))
    }
    /// What this reader may do to `row`, in either transcript.
    pub(crate) fn viewer_of(&self, row: &Row) -> Viewer {
        // The server has yet to hear of it.
        if row.outgoing() {
            return Viewer::default();
        }
        let live = self.live.is_some();
        let marker = row.wire().and_then(|m| m.integration.as_ref());
        Viewer {
            own: row.own(),
            moderate: live && !row.system() && self.suggestions.allowed("manageMessages"),
            react: !live || !row.system() && self.suggestions.allowed("addReactions"),
            fixed: row.poll(),
            marked: marker.is_some(),
            invoked: marker
                .and_then(|m| m.invoker.as_ref())
                .is_some_and(|who| !self.shell.me_id.is_empty() && who.id == self.shell.me_id),
        }
    }
    /// The rows that take the pointer: nothing lies over the transcript.
    fn entries_open(&self) -> bool {
        !self.social.open
            && !self.overlay()
            && !self.shell.drawer
            && !self.no_text()
            && !self.room_in_call()
    }
    /// The `.msg-entry` of the channel's row `i`.
    pub(crate) fn entry_rect(&self, i: usize) -> Rect {
        self.channel_front().entry_rect(i)
    }
    /// Whether the channel panel lies over the transcript at `(x, y)`, as a
    /// thread reader covering the channel does, or a list of the composer's.
    pub(crate) fn under_panel(&self, x: i32, y: i32) -> bool {
        self.panel.open && self.panel_rect().contains(x, y)
            || self.under_list(x, y)
            || self.field_pop_covers(x, y)
    }
    /// Whether the pointer at `(x, y)` is on the transcript, its scrollbar
    /// included, with nothing over it.
    pub(crate) fn over_transcript(&self, x: i32, y: i32) -> bool {
        self.entries_open()
            && self.geometry.viewport.contains(x, y)
            && !self.under_panel(x, y)
            && !self.under_layer(x, y)
            && !self.latest_rect().is_some_and(|r| r.contains(x, y))
    }
    /// The row whose entry holds the pointer.
    fn entry_at(&self, x: i32, y: i32) -> Option<usize> {
        if !self.geometry.viewport.contains(x, y) || !self.entries_open() || self.under_panel(x, y)
        {
            return None;
        }
        self.room()
            .timeline
            .visible()
            .find(|&i| self.entry_rect(i).contains(x, y))
    }
    /// Whether the picker, the menu, the phone's sheet or the question
    /// before a deletion is open.
    pub(crate) fn entry_layer_open(&self) -> bool {
        let entries = &self.entries;
        entries.picking.is_some()
            || entries.menu.is_some()
            || entries.sheet.is_some()
            || entries.deleting.is_some()
    }
    /// Whether something raised from a message lies over `(x, y)`: the
    /// picker, the menu, which counts from the press that raised it, or the
    /// phone's sheet and the question before a deletion, which cover the
    /// window.
    pub(crate) fn under_layer(&self, x: i32, y: i32) -> bool {
        self.entries.deleting.is_some()
            || self.entries.sheet.is_some()
            || self.tools.is_open()
            || self
                .reaction_picker_rect()
                .is_some_and(|r| r.contains(x, y))
            || self.message_menu_card().is_some_and(|r| r.contains(x, y))
            || self.code_menu_card().is_some_and(|r| r.contains(x, y))
            || self.code_list_card().is_some_and(|r| r.contains(x, y))
            || self.menu_raised_at(x, y)
    }
    /// Where a message's actions start from the pointer: an entry, or the
    /// toolbar that already hangs over one, which the pointer may leave the
    /// entry for.
    pub(crate) fn pointed_entry(&self) -> Option<usize> {
        let (x, y) = self.page_pointer()?;
        if !self.entries_open()
            || self.bar_held()
            || self.under_panel(x, y)
            || self.under_layer(x, y)
        {
            return None;
        }
        let kept = match self.focus.hovered {
            Some(
                Control::RowAt(i)
                | Control::Preview(i, _)
                | Control::Picture(i, _)
                | Control::Fetch(i, _),
            ) => Some(i),
            Some(c) => entry_of(c),
            None => None,
        };
        let n = self.room().messages.len();
        [kept, self.focused_entry(), self.engaged_row()]
            .into_iter()
            .flatten()
            .find(|&i| i < n && self.toolbar_rect(i).is_some_and(|r| r.contains(x, y)))
            .or_else(|| self.entry_at(x, y))
    }
    /// The message holding focus, which the picker, the menu, the sheet and
    /// the question take away while they are open.
    fn focused_entry(&self) -> Option<usize> {
        if self.entry_layer_open() || self.tools.is_open() {
            return None;
        }
        // The lines over a block are not in the entry, so they do not light it.
        let held = |c: &Control| !matches!(c, Control::Head(..));
        let i = self.focus.focused.filter(held).and_then(entry_of)?;
        (i < self.room().messages.len()).then_some(i)
    }
    /// A browser takes the focus from a button that its own press turned
    /// off, so its message is lit for the pointer alone from then on. After a
    /// key it stays.
    pub(crate) fn leave_spent_button(&mut self) {
        if !self.keyboard_led() {
            self.focus.focused = None
        }
    }
    /// The messages whose toolbars hang: the one holding focus
    /// (`:focus-within`), then the pointer's (`:hover`). A phone has no
    /// toolbar.
    pub(crate) fn toolbar_rows(&self) -> [Option<usize>; 2] {
        if self.geometry.compact_actions {
            return [None; 2];
        }
        self.washed_entries()
    }
    /// The entries washed as `:focus-within` and `:hover` wash them.
    pub(crate) fn washed_entries(&self) -> [Option<usize>; 2] {
        if !self.entries_open() {
            return [None; 2];
        }
        let focused = self.focused_entry();
        [
            focused,
            self.pointed_entry().filter(|&i| Some(i) != focused),
        ]
    }
    /// The message the picker or the menu belongs to, and its transcript.
    pub(crate) fn engaged(&self) -> Option<(Source, &str)> {
        let picking = self
            .entries
            .picking
            .as_ref()
            .map(|p| (p.source, p.id.as_str()));
        let menu = self
            .entries
            .menu
            .as_ref()
            .filter(|m| m.dm.is_none())
            .map(|m| (m.source, m.id.as_str()));
        picking.or(menu)
    }
    /// The channel row the picker or the menu belongs to.
    fn engaged_row(&self) -> Option<usize> {
        match self.engaged()? {
            (Source::Channel, id) => self.row_of(id),
            (Source::Thread, _) => None,
        }
    }
    /// Row `i`'s index again, found by the message's ID.
    pub(crate) fn row_of(&self, id: &str) -> Option<usize> {
        self.room()
            .messages
            .iter()
            .enumerate()
            .position(|(j, row)| row.id(j) == id)
    }
    /// Sends a reaction or a pin and notes that its answer needs no dialog.
    /// One sent from a thread names its message, which the thread reads
    /// again once the server answers.
    fn send_quiet(&mut self, kind: Quiet, op: Op, thread: Option<String>) {
        self.entries.quiet.push_back((self.active, kind, thread));
        self.action = Some(Action::Chat(self.active, op));
    }
    /// The answer to something sent from a message. A refused pin opens the
    /// pinned list with the reason, as on the web; a refused reaction leaves
    /// the chips as the server has them. The worker answers in order, and
    /// the deletion card takes the keyboard while it waits, so whatever went
    /// out before it is answered first.
    pub(crate) fn entry_quiet_result(&mut self, i: usize, result: &ResultView) -> bool {
        if !matches!(result, ResultView::Done | ResultView::Error(_)) {
            return false;
        }
        if self.entries.quiet.front().is_none_or(|(c, ..)| *c != i) {
            return i == self.active && self.delete_result(result);
        }
        let Some((_, kind, thread)) = self.entries.quiet.pop_front() else {
            return false;
        };
        if let Some(id) = thread {
            self.thread_metadata(i, &id);
        }
        if kind == Quiet::Pin && i == self.active && matches!(result, ResultView::Error(_)) {
            self.show_pin_failure();
        }
        true
    }
    /// Toggles reaction `emoji` on row `i`: yours comes off, otherwise it is
    /// added and becomes a recent.
    pub(crate) fn toggle_reaction(&mut self, i: usize, emoji: &str) {
        let Some(row) = self.room().messages.get(i) else {
            return;
        };
        let mine = row.reactions().any(|(e, _, mine)| e == emoji && mine);
        let id = row.id(i);
        if !mine {
            self.remember_emoji(emoji);
        }
        if self.live.is_none() {
            // The demo keeps its hearts on the row.
            if emoji == stellarr_client::HEART {
                let (col, style) = (self.geometry.column(), self.appearance.style);
                let room = &mut self.rooms[self.active];
                let m = &mut room.messages[i];
                m.liked = !m.liked;
                m.likes = m.likes.saturating_add_signed(if m.liked { 1 } else { -1 });
                room.timeline.set_height(i, m.height(col, style));
            }
            return;
        }
        self.send_quiet(Quiet::React, Op::React(id, emoji.into(), !mine), None);
    }
    /// Pins or unpins row `i`, labelled from the same fact as the menu.
    pub(crate) fn toggle_pin(&mut self, i: usize) {
        if !self.viewer(i).pin() {
            return;
        }
        let Some(m) = self.room().messages.get(i).and_then(Row::wire) else {
            return;
        };
        let op = Op::Pin(m.id.clone(), m.pinned_at.is_none());
        self.send_quiet(Quiet::Pin, op, None);
    }
    /// Toggles reaction `emoji` on message `id` of the open thread.
    pub(crate) fn toggle_thread_reaction(&mut self, id: &str, emoji: &str) {
        let Some(row) = self.thread_message(id) else {
            return;
        };
        let mine = row.reactions().any(|(e, _, mine)| e == emoji && mine);
        if !mine {
            self.remember_emoji(emoji);
        }
        let op = Op::React(id.to_owned(), emoji.into(), !mine);
        self.send_quiet(Quiet::React, op, Some(id.to_owned()));
    }
    /// Pins or unpins message `id` of the open thread.
    pub(crate) fn toggle_thread_pin(&mut self, id: &str) {
        let Some(row) = self.thread_message(id) else {
            return;
        };
        let Some(m) = row.wire().filter(|_| self.viewer_of(row).pin()) else {
            return;
        };
        let op = Op::Pin(m.id.clone(), m.pinned_at.is_none());
        self.send_quiet(Quiet::Pin, op, Some(id.to_owned()));
    }
    /// Opens the thread of row `i`: its own, or the one it answers in.
    pub(crate) fn open_entry_thread(&mut self, i: usize) {
        let Some(m) = self.room().messages.get(i).and_then(Row::wire) else {
            return;
        };
        let root = m
            .reply_to
            .as_ref()
            .map_or_else(|| m.id.clone(), |q| q.id.clone());
        self.open_thread(self.active, root, false);
    }
    /// Runs a message control; false for the ones the shell runs itself.
    pub(crate) fn activate_entry(&mut self, c: Control) -> bool {
        let pointer = self.focus.hovered == Some(c);
        match c {
            Control::Quick(i, k) => {
                let Some(emoji) = self.quick_reactions().get(usize::from(k)).cloned() else {
                    return true;
                };
                // A press leaves focus where it was, as the web's quick row
                // does, so the toolbar does not hang on after the pointer.
                if pointer {
                    self.focus.focused = None;
                }
                self.toggle_reaction(i, &emoji);
            }
            Control::ReactionChip(i, n) => {
                let Some(emoji) = self
                    .room()
                    .messages
                    .get(i)
                    .and_then(|row| row.reactions().nth(usize::from(n)))
                    .map(|(e, ..)| e.to_owned())
                else {
                    return true;
                };
                if pointer {
                    self.focus.focused = None;
                }
                self.toggle_reaction(i, &emoji);
            }
            Control::Pick(i) => {
                if self.entries.picking.is_some() {
                    self.close_reaction_picker(false);
                } else {
                    // A phone's picker comes from the dots.
                    let dots = self.more_rect(i).map(|_| Control::More(i));
                    self.open_reaction_picker(i, dots.or(Some(c)));
                }
            }
            Control::Thread(i) => self.open_entry_thread(i),
            Control::Pin(i) => self.toggle_pin(i),
            Control::Edit(i) => self.open_inline_edit(i),
            Control::Delete(i) => self.ask_delete(i),
            Control::EditField(_) => {}
            Control::EditCancel(i) => self.close_inline_edit(i),
            Control::EditSave(i) => self.save_inline_edit(i),
            Control::Bar(_) => {}
            Control::EntryMenu(k) => self.run_message_item(k),
            Control::Older => {
                self.ask_older(true);
            }
            Control::Given(seq) => self.given_activate(seq),
            Control::Unanswered(_, seq) => self.unanswered_activate(seq),
            _ => return false,
        }
        true
    }
    /// The message control under the pointer, before the rows themselves:
    /// the older-history button, the hanging toolbar, the editor and the
    /// chips.
    pub(crate) fn entry_hit(&self, x: i32, y: i32) -> Option<Control> {
        if !self.geometry.viewport.contains(x, y)
            || !self.entries_open()
            || self.under_panel(x, y)
            || self.format_pop().is_some_and(|r| r.contains(x, y))
        {
            return None;
        }
        if self.older_rect().is_some_and(|r| r.contains(x, y)) {
            return Some(Control::Older);
        }
        let mut given = self.given_controls().into_iter();
        if let Some((c, _)) = given.find(|(_, r)| r.contains(x, y)) {
            return Some(c);
        }
        // The later message's toolbar lies over the other one.
        let [a, b] = self.toolbar_rows();
        for i in [a.max(b), a.min(b)].into_iter().flatten() {
            if self.toolbar_rect(i).is_some_and(|r| r.contains(x, y)) {
                return Some(
                    self.toolbar_buttons(i)
                        .into_iter()
                        .find(|(_, r)| r.contains(x, y))
                        .map_or(Control::Bar(i), |(c, _)| c),
                );
            }
        }
        let front = self.channel_front();
        let notes = front.timeline.visible();
        let mut notes = notes.flat_map(|i| self.note_stops(&front, i));
        if let Some((c, _)) = notes.find(|(_, r)| r.contains(x, y)) {
            return Some(c);
        }
        let i = self.entry_at(x, y)?;
        if let Some((c, _)) = self
            .inline_edit_controls(i)
            .into_iter()
            .chain(self.chip_rects(i))
            .find(|(_, r)| r.contains(x, y))
        {
            return Some(c);
        }
        None
    }
    /// Keyboard stops of the channel's messages on screen, first to last.
    pub(crate) fn entry_stops(&self, list: &mut Vec<(Control, Rect)>) {
        if !self.entries_open() {
            return;
        }
        let v = self.geometry.viewport;
        let seen = |r: &Rect| r.intersection(v).is_some();
        if let Some(r) = self.older_rect().filter(seen) {
            list.push((Control::Older, r));
        }
        let front = self.channel_front();
        for i in front.timeline.visible() {
            self.row_stops(&front, i, list);
            list.extend(
                self.note_stops(&front, i)
                    .into_iter()
                    .filter(|(_, r)| seen(r)),
            );
        }
        list.extend(self.given_controls().into_iter().filter(|(_, r)| seen(r)));
    }
    /// The stops of row `i` of `front` as far as it shows, in the web's DOM
    /// order: the answered message, the author's face and name, the
    /// toolbar's buttons, which its stand-in hands focus to, the editor, the
    /// links and spoilers in the words, the previews, the players and the
    /// chips. A phone keeps its disclosure.
    pub(crate) fn row_stops(&self, front: &Front, i: usize, list: &mut Vec<(Control, Rect)>) {
        let seen = |r: &Rect| r.intersection(front.view).is_some();
        if !seen(&front.entry_rect(i)) {
            return;
        }
        let head = self.head_stops(front, i).into_iter();
        let head = head.filter(|(_, r)| seen(r));
        list.extend(head.map(|(stop, r)| (Control::Head(i, stop), r)));
        if let Some((_, buttons)) = self.bar_over(front, i) {
            list.extend(buttons.into_iter().map(|(b, r)| (b.on_row(i), r)));
        } else if self.has_dots(&front.messages[i]) {
            list.push((Control::More(i), front.dots(i)))
        }
        list.extend(self.edit_stops(front, i));
        let words = self.words_of(front, i).into_iter();
        list.extend(words.filter_map(|(stop, boxes)| {
            let r = boxes.into_iter().find(seen)?;
            Some((Control::Words(i, stop), r))
        }));
        let under = (self.preview_stops(front, i).into_iter())
            .chain(self.clip_stops(front, i))
            .chain(self.fetch_stops(front, i))
            .chain(self.poll_stops(front, i))
            .chain(self.event_stops(front, i))
            .chain(chip_stops(front, i));
        list.extend(under.filter(|(_, r)| seen(r)));
    }
    /// What a reader hears for a control of a message of `front`.
    pub(crate) fn entry_control_name(&self, front: &Front, c: Control) -> Option<String> {
        match c {
            Control::Older => Some(self.older_name().into()),
            Control::Given(_) | Control::Unanswered(..) => {
                Some(web!("integration.command.dismiss").into())
            }
            Control::ReactionChip(i, n) => chip_name(front.messages.get(i)?, n),
            Control::EditField(_) => Some(web!("message.edit.label").into()),
            Control::EditCancel(_) => Some(web!("common.cancel").into()),
            Control::EditSave(_) => Some(web!("common.save").into()),
            Control::More(_) => Some(web!("message.actions").into()),
            Control::Preview(i, n) => self.preview_name(front, i, n),
            Control::Fetch(i, n) => self.fetch_name(front, i, n),
            Control::Words(i, stop) => front.messages.get(i)?.word_name(stop),
            c => self.toolbar_label(front, c),
        }
    }
    /// Everything that hangs over the transcript's rows.
    pub(crate) fn paint_entries_over(&self, s: &mut Surface) {
        self.paint_poll_tips(s);
        self.paint_words_ring(s);
        self.paint_head_ring(s, &self.channel_front());
        self.paint_toolbar(s);
    }
    /// The phone's dots over row `i` of `front`: lit under the pointer and
    /// while their sheet is open.
    pub(crate) fn paint_dots(&self, s: &mut Surface, front: &Front, i: usize) {
        let r = front.dots(i);
        let dots = Rect::new(r.x + 6, r.y + 6, 32, 32);
        let key = front.key(self.active, i);
        let (hot, ring) = self.lit_part(front, Control::More(i));
        let (ground, ink) = if hot || self.sheet_from(front, i) {
            (OVER, INK)
        } else {
            (Color::default(), DIM)
        };
        let ground = s.ease("dots-ground", key, ground, FAST);
        let ink = s.ease("dots-ink", key, ink, FAST);
        s.rounded(dots, 16, ground);
        if ring {
            self.rail_focus_ring(s, dots, 16, 2, false);
        }
        icon(s, "dots", dots.x + 7, dots.y + 7, 18, ink);
    }
    /// Everything that lies over the whole scene: the picker, the menu, the
    /// phone's sheet and the question before a deletion.
    pub(crate) fn paint_entry_layers(&self, s: &mut Surface) {
        self.paint_reaction_picker(s);
        self.paint_message_menu(s);
        self.paint_code_menu(s);
        self.paint_code_list(s);
        self.paint_action_sheet(s);
        self.paint_delete_question(s);
    }
    /// The layers that take every input while they are open.
    pub(crate) fn entry_layer_event(&mut self, e: &Event, now_ms: u64) -> bool {
        self.delete_question_event(e)
            || self.action_sheet_event(e)
            || self.reaction_picker_event(e)
            || self.message_menu_event(e)
            || self.code_menu_event(e, now_ms)
            || self.code_list_event(e, now_ms)
    }
}
