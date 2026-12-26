//! Detached transcript and the threads the rail lists under every channel.
//! The panel and rail use separate lookup tokens so a background refresh
//! cannot complete a jump.
//! Room indices are stable during a session. Only drafts cross a same-user,
//! same-server rebuild and they are remapped by channel ID.
mod edit;
mod entries;
mod head;
mod keys;
mod later;
mod opening;
mod outgoing;
mod reader;
mod scroll;
mod transcript;
use super::*;
use crate::inline::select::Worded;
use crate::transcript::{entry_moved, row_control};
use Control::*;
use entries::Part;
pub(super) use opening::Opening;
use std::collections::{HashMap, HashSet};
use stellarr_client::{
    Client, Command,
    chat_ops::{Thread, ThreadChange},
};
pub(crate) use transcript::Target as RowTarget;

type Target = (usize, String);

#[derive(Default)]
pub(crate) struct Threads {
    drafts: HashMap<Target, Draft>,
    pending: HashMap<usize, String>,
    /// Every channel's threads once read, the one last answered first.
    lists: HashMap<usize, Vec<Thread>>,
    /// Channels that changed in a way only the server can tell.
    stale: HashSet<usize>,
    /// Channels whose toggle is open.
    open: HashSet<usize>,
    /// How many threads were asked for to be opened, for their tokens.
    asked: u64,
}

pub(super) struct Reader {
    target: Target,
    down: Option<(usize, RowTarget)>,
    selected: Option<usize>,
    /// The message under the pointer, and the part of its entry there.
    hover: Option<(usize, Option<Part>)>,
    /// The editor over one of the messages takes the keys, not the field.
    edit_keys: bool,
    expanded: bool,
    /// Opened from its row in the rail, which stays while it is shown.
    from_rail: bool,
    format: bool,
    confirming: bool,
    rows: Vec<Row>,
    timeline: Timeline,
    /// The scrollbar's width while the messages overflow, else 0.
    bar: u32,
    /// Its thumb is held this far below its top.
    grab: Option<i32>,
    /// An answer landed below while the reader was further up.
    missed: bool,
    dirty: bool,
    error: Option<String>,
}

impl Reader {
    pub(super) fn unpoint(&mut self) {
        self.hover = None;
    }
    /// What the way out of a thread that cannot be read is called.
    fn discard_words(&self) -> &'static str {
        if self.confirming {
            tr!(
                "Potwierdź usunięcie szkicu",
                "Confirm discard",
                "Löschen bestätigen"
            )
        } else {
            tr!("Usuń szkic", "Discard draft", "Entwurf löschen")
        }
    }
}
impl ChannelPanel {
    /// The channel of the open thread and its messages, for their words to
    /// change.
    pub(crate) fn open_thread_rows(&mut self) -> Option<(usize, &mut [Row])> {
        let reader = self.reader.as_mut()?;
        Some((reader.target.0, &mut reader.rows))
    }
    /// The channel and the first message of the open thread: where its
    /// field sends, and what the bar over that field counts.
    pub(crate) fn thread_place(&self) -> Option<(usize, &str)> {
        self.reader
            .as_ref()
            .map(|r| (r.target.0, r.target.1.as_str()))
    }
    pub(crate) fn reply_target(&self) -> Option<(usize, String)> {
        self.reader
            .as_ref()
            .filter(|r| !r.rows.is_empty())
            .map(|r| r.target.clone())
    }
    pub(crate) fn docked(&self, w: u32) -> bool {
        self.open && w >= 1280 && !self.expanded()
    }
    pub(crate) fn expanded(&self) -> bool {
        self.reader.as_ref().is_some_and(|t| t.expanded)
    }
}
/// How many answers a thread has, in words.
pub(crate) fn replies(count: u32) -> String {
    language::counted(
        count,
        ["odpowiedź", "odpowiedzi", "odpowiedzi"],
        ["reply", "replies"],
        ["Antwort", "Antworten"],
    )
}
impl Threads {
    /// The draft of the thread under `root`, an empty one if it has none.
    pub(crate) fn draft_mut(&mut self, room: usize, root: &str) -> &mut Draft {
        self.drafts.entry((room, root.to_owned())).or_default()
    }
    /// Notes whether this device could keep the words of the thread `key`.
    pub(crate) fn draft_saved(&mut self, key: Target, saved: bool) {
        if !saved {
            self.drafts.entry(key).or_default().unsaved = true
        } else if let Some(draft) = self.drafts.get_mut(&key) {
            draft.unsaved = false
        }
    }
    pub(crate) fn sending_gif(&mut self, i: usize, id: String) {
        self.pending.insert(i, id);
    }
    #[cfg(test)]
    pub(crate) fn has_drafts(&self) -> bool {
        self.drafts.values().any(|d| !d.body.is_empty())
    }
    pub(crate) fn drafts(&self) -> impl Iterator<Item = (&Target, &Draft)> {
        self.drafts.iter()
    }
    /// Whether words wait in the thread under `root` of the `room`th channel.
    pub(crate) fn has_draft(&self, room: usize, root: &str) -> bool {
        let mut drafts = self.drafts.iter();
        drafts.any(|((i, id), draft)| *i == room && id == root && !draft.body.is_empty())
    }
    /// Puts a kept draft back. False when words wait there already.
    pub(crate) fn put_draft(&mut self, key: &Target, kept: impl FnOnce() -> Draft) -> bool {
        let draft = self.drafts.entry(key.clone()).or_default();
        let empty = draft.body.is_empty();
        if empty {
            *draft = kept()
        }
        empty
    }
    pub(crate) fn restore(&mut self, old: Self, old_ids: &[String], ids: &[String]) {
        let place = |i: usize| ids.iter().position(|v| Some(v) == old_ids.get(i));
        for ((i, root), draft) in old.drafts {
            if !draft.body.is_empty()
                && let Some(j) = place(i)
            {
                self.drafts.insert((j, root), draft);
            }
        }
        self.open.extend(old.open.into_iter().filter_map(place));
        for (i, list) in old.lists {
            if let Some(j) = place(i) {
                self.lists.insert(j, list);
            }
        }
    }
    /// The channel's threads, for whoever draws the rail.
    pub(crate) fn of(&self, i: usize) -> &[Thread] {
        self.lists.get(&i).map_or(&[], Vec::as_slice)
    }
}
impl ChatScene {
    pub(crate) fn retain_threads(&mut self) {
        let allowed = &self.shell.order;
        // Words written there wait for the channel to come back.
        let t = &mut self.threads;
        t.lists.retain(|i, _| allowed.contains(i));
        t.open.retain(|i| allowed.contains(i));
        t.stale.retain(|i| allowed.contains(i));
        if !allowed.contains(&self.active) {
            self.panel.stop_opening();
            if self.panel.open {
                self.close_channel_panel()
            }
        }
    }
    /// The room shows a thread, so its row in the rail is the current one and
    /// its channel's is not. One still being read is not shown yet.
    pub(crate) fn in_thread(&self) -> bool {
        self.panel.reading()
    }
    /// How many threads the rail lists under a channel: all of them while its
    /// toggle is open, or while the room shows one, which may have been
    /// opened from its message.
    pub(crate) fn listed_threads(&self, i: usize) -> usize {
        let count = self.thread_count(i);
        let reader = self.panel.reader.as_ref().filter(|r| r.target.0 == i);
        let shown = |r: &Reader| self.rail_row_of_thread(i, &r.target.1).is_some();
        if self.threads.open.contains(&i) || reader.is_some_and(shown) {
            count
        } else {
            0
        }
    }
    pub(crate) fn toggle_threads(&mut self, i: usize) {
        if !self.threads.open.remove(&i) {
            self.threads.open.insert(i);
        }
        self.clamp_rail_scroll();
        self.refresh();
    }
    /// The threads of a channel, as the server lists them.
    pub fn channel_threads(&mut self, i: usize, threads: Vec<Thread>) {
        if self.shell.order.contains(&i) {
            self.change_threads(i, |list| *list = threads);
        }
    }
    /// Changes one channel's threads and keeps the keyboard's place on the
    /// thread it was on.
    fn change_threads(&mut self, i: usize, change: impl FnOnce(&mut Vec<Thread>)) {
        let focused = match self.focus.focused {
            Some(ThreadRow(j, n)) if j == i => self.thread_root(i, n).map(str::to_owned),
            _ => None,
        };
        change(self.threads.lists.entry(i).or_default());
        if let Some(id) = focused {
            let row = self.rail_row_of_thread(i, &id);
            self.focus.focused = Some(row.map_or(Channel(i), |n| ThreadRow(i, n)))
        }
        self.clamp_rail_scroll();
        self.refresh();
    }
    // Metadata does not change the catalogue. Many events during a request
    // require at most one follow-up read of the viewer-specific thread.
    pub fn thread_metadata(&mut self, channel: usize, id: &str) {
        if let Some(t) = &mut self.panel.reader
            && t.target.0 == channel
            && (self.panel.busy || t.rows.iter().any(|r| r.wire().is_some_and(|m| m.id == id)))
        {
            t.dirty = true
        }
    }
    /// Follows one message's effect on its channel's threads. A reply is
    /// counted here, as the web does, so a busy channel asks the server for
    /// nothing.
    pub fn thread_changed(&mut self, channel: usize, change: ThreadChange) {
        let removed = match change {
            ThreadChange::Reply(root, at) => {
                // A channel still to be read answers with this reply in it.
                if self.threads.lists.contains_key(&channel) {
                    self.change_threads(channel, |list| Thread::count_reply(list, root, at));
                }
                None
            }
            ThreadChange::Edited(id) => {
                if self.threads.of(channel).iter().any(|t| t.root.id == id) {
                    self.threads.stale.insert(channel);
                }
                None
            }
            ThreadChange::Removed(id) => {
                self.change_threads(channel, |list| list.retain(|t| t.root.id != id));
                Some(id)
            }
        };
        self.invalidate_reader(Some(channel), removed.as_deref());
    }
    /// The connection came back: whatever the panel shows is read again.
    pub fn invalidate_threads(&mut self) {
        self.invalidate_reader(None, None);
    }
    /// This client's own reply went out. Its echo may have come already or
    /// not, so the server says what the thread holds now.
    pub(crate) fn replied(&mut self, channel: usize) {
        self.threads.stale.insert(channel);
        self.invalidate_reader(Some(channel), None);
    }
    fn invalidate_reader(&mut self, channel: Option<usize>, removed: Option<&str>) {
        if channel.is_some_and(|i| i != self.active) {
            return;
        }
        self.invalidate_panel(removed);
        if let Some(reader) = &mut self.panel.reader {
            if removed == Some(reader.target.1.as_str()) {
                self.close_channel_panel();
                return;
            }
            reader.dirty = true;
            if let Some(id) = removed {
                self.panel.busy = false;
                reader.hover = None;
                if let Some(at) = reader
                    .rows
                    .iter()
                    .position(|row| row.remote.as_ref().is_some_and(|m| m.id == id))
                {
                    let mut held = reader.held();
                    // Without the first in view the next one stays in its place.
                    if held.as_ref().is_some_and(|(first, _)| first == id) {
                        held = reader.stands(at + 1)
                    }
                    reader.rows.remove(at);
                    reader.press_without(at);
                    reader.group();
                    reader.selected = reader
                        .selected
                        .and_then(|n| (n != at).then_some(n - usize::from(n > at)));
                    if let Some(Hit::Entry(c)) = self.panel.stop
                        && let Some(n) = row_control(c)
                    {
                        let moved = entry_moved(c, n - usize::from(n > at));
                        self.panel.stop = (n != at).then_some(Hit::Entry(moved));
                    }
                    self.retain_gallery();
                    self.reflow_thread();
                    if let (Some(held), Some(reader)) = (held, &mut self.panel.reader) {
                        reader.hold(held)
                    }
                }
            }
        }
    }
    pub fn sync_threads(&mut self, client: &Client, ids: &[String]) {
        fn send(scene: &mut ChatScene, client: &Client, ids: &[String], action: Action) {
            let Action::Lookup(i, token, op) = action else {
                unreachable!()
            };
            if !client.command(Command::Lookup(ids[i].clone(), token, op)) {
                scene.lookup_result(i, token, ResultView::Error("Spróbuj ponownie."));
            }
        }
        if self.panel.catalogue_dirty
            && !self.panel.busy
            && let Some(action) = self.panel.reload(self.active)
        {
            send(self, client, ids, action)
        }
        if let Some(action) = self.thread_read_due() {
            send(self, client, ids, action)
        }
        if !self.panel.busy
            && let Some(reader) = &mut self.panel.reader
            && reader.dirty
        {
            reader.dirty = false;
            let op = Op::Thread(reader.target.1.clone());
            let pressed = self.panel.pressed;
            let action = self.panel.request(self.active, Some(op));
            self.panel.pressed = pressed;
            send(self, client, ids, action);
        }
        self.threads
            .stale
            .retain(|&i| !client.command(Command::Threads(ids[i].clone())));
    }
    pub(super) fn thread_result(&mut self, result: ResultView) {
        let r = self.panel.reader.as_mut().unwrap();
        // What is there stays when reading it again fails.
        if matches!(result, ResultView::Error(_)) && !r.rows.is_empty() {
            return;
        }
        let (held, near) = (r.held(), r.at_bottom());
        let selection = r.selected.take().map(|n| r.rows[n].id(n));
        // The keyboard stays on the message it was on.
        let keyed = match self.panel.stop {
            Some(Hit::Entry(c)) => {
                row_control(c).and_then(|n| r.rows.get(n).map(|row| (row.id(n), c)))
            }
            _ => None,
        };
        // The pointer stays on the message it was on, and on its toolbar.
        let hovered = r
            .hover
            .take()
            .and_then(|(n, _)| r.rows.get(n).map(|row| row.id(n)));
        // A press stays on its message, and on the same reaction, link or file.
        let part = |row: &Row, on: &RowTarget| match on {
            RowTarget::Entry(Part::Chip(k)) => {
                let chip = row.reactions().nth(usize::from(*k));
                chip.map(|(emoji, ..)| emoji.to_owned())
            }
            RowTarget::Card(_) | RowTarget::CardAction(_) => {
                let mut all = row.words_stamp().to_string();
                row.files().iter().for_each(|file| all += &file.id);
                Some(all)
            }
            _ => None,
        };
        let down = r.down.take().and_then(|(n, on)| {
            let row = r.rows.get(n)?;
            Some((row.id(n), part(row, &on), on))
        });
        let mut previous = std::mem::take(&mut r.rows);
        // An editor open on a message stays open over its new copy, a poll
        // keeps what was picked in it and an event what was pressed on it.
        let mut kept: HashMap<String, _> = previous
            .iter_mut()
            .filter_map(|row| {
                let id = row.wire()?.id.clone();
                let kept = (row.edit.take(), row.poll_card.take(), row.event_card.take());
                let any = kept.0.is_some() || kept.1.is_some() || kept.2.is_some();
                any.then_some((id, kept))
            })
            .collect();
        match result {
            ResultView::Thread(id, rows) if id == r.target.1 => {
                let revealed: HashMap<_, _> = previous
                    .iter()
                    .filter(|row| row.body.contains("||"))
                    .map(|row| (row.wire().unwrap().id.as_str(), row))
                    .collect();
                let outgoing = self.outgoing.in_thread(r.target.0, &id, &rows);
                let by = inline::Reading {
                    gifs: &self.gifs,
                    emoji: &self.images.emoji,
                    people: &self.people,
                    bots: None,
                    translations: &self.translations,
                };
                r.rows = rows
                    .into_iter()
                    .map(Arc::new)
                    .chain(outgoing)
                    .map(|m| Row::threaded(&m, &self.shell.me_id, by))
                    .collect();
                let reacted: HashMap<_, _> = previous
                    .iter()
                    .filter_map(Row::wire)
                    .filter(|m| !m.reactions.is_empty())
                    .map(|m| (m.id.as_str(), &m.reactions))
                    .collect();
                for row in &mut r.rows {
                    let now = row.wire().unwrap();
                    if let Some(before) = reacted.get(now.id.as_str()) {
                        let pops = crate::transcript::popped(before, &now.reactions);
                        row.remote.as_mut().unwrap().pops = pops;
                    }
                    if let Some(old) = revealed.get(row.wire().unwrap().id.as_str()) {
                        row.keep_opened(old);
                    }
                    if let Some((edit, poll, event)) = kept.remove(row.wire().unwrap().id.as_str())
                    {
                        row.edit = edit;
                        if let Some(poll) = poll {
                            row.keep_poll(*poll)
                        }
                        if let Some(event) = event {
                            row.keep_event(*event)
                        }
                    }
                }
                r.group();
            }
            ResultView::Error(msg) => self.panel.error = Some(language::worker_message(msg)),
            _ => {
                self.panel.error = Some(tr!(
                    "Brak wątku",
                    "Thread unavailable",
                    "Thread nicht verfügbar"
                ))
            }
        }
        let find = |id: String| {
            r.rows
                .iter()
                .position(|row| row.wire().is_some_and(|m| m.id == id))
        };
        r.selected = selection.and_then(find);
        r.down = down.and_then(|(id, held, on)| {
            let n = find(id)?;
            (part(&r.rows[n], &on) == held).then_some((n, on))
        });
        if matches!(self.panel.stop, Some(Hit::Entry(_))) {
            let moved = keyed.and_then(|(id, c)| Some(entry_moved(c, find(id)?)));
            self.panel.stop = moved.map(Hit::Entry);
        }
        r.hover = hovered.and_then(find).map(|n| (n, None));
        r.edit_keys &= r.rows.iter().any(|row| row.edit.is_some());
        // An answer that came is followed from the end, and noted for the
        // way back down from further up.
        let last = r.rows.last().and_then(Row::wire);
        let arrived = !previous.is_empty()
            && last.is_some_and(|m| !previous.iter().any(|row| row.has_id(&m.id)));
        r.timeline = Timeline::new(&[], 0);
        self.mark_thread_players();
        self.retain_gallery();
        self.reflow_thread();
        let r = self.panel.reader.as_mut().unwrap();
        if let Some(held) = held.filter(|_| !(arrived && near)) {
            r.hold(held);
            r.missed |= arrived
        }
        self.rehover_thread();
    }
    /// Gives the thread's pictures the room their files turned out to need.
    pub(crate) fn measure_thread_pictures(&mut self, found: &[(String, chat_ops::parts::Shape)]) {
        let Some(reader) = &mut self.panel.reader else {
            return;
        };
        let mut moved = false;
        for row in &mut reader.rows {
            for (id, shape) in found {
                let mut files = row.wire().into_iter().flat_map(|m| &m.attachments);
                if files.any(|f| f.id == *id) || row.cards().iter().any(|c| c.pictures(id)) {
                    moved |= row.measure(id, *shape);
                }
            }
        }
        if moved {
            self.reflow_thread();
        }
    }
    /// The open thread's words, as tests read them.
    #[cfg(test)]
    pub(crate) fn thread_caption(&self) -> &str {
        self.panel
            .reader
            .as_ref()
            .and_then(|r| self.threads.drafts.get(&r.target))
            .map_or("", |d| d.body.as_str())
    }
    pub(crate) fn confirm_thread_post(&mut self, key: (usize, String), sent: Option<&str>) {
        if sent.is_some_and(|text| {
            self.threads
                .drafts
                .get(&key)
                .is_some_and(|d| d.content() == text)
        }) {
            self.threads.drafts.remove(&key);
            self.fit_thread();
        }
        self.replied(key.0)
    }
    pub(crate) fn finish_thread(&mut self, i: usize, content: &str, error: Option<&str>) -> bool {
        let Some(id) = self.threads.pending.remove(&i) else {
            return false;
        };
        let key = (i, id);
        let gif = self.gifs.finish(i, error.is_some());
        if error.is_none() {
            if !gif {
                self.thread_sent(key.clone(), content);
            }
            self.replied(i);
        }
        if let Some(r) = &mut self.panel.reader
            && r.target == key
        {
            // The panel a GIF went from says so itself.
            let told = gif && self.gifs.open();
            r.error = error
                .filter(|_| !told)
                .map(|_| crate::live::unsent(gif).into());
            self.fit_thread();
        } else if error.is_some() {
            self.notice(crate::live::unsent(gif))
        }
        true
    }
    /// Says `msg` under a field: the thread's while that thread is open,
    /// the channel's for its own. A closed thread's goes to the strip over
    /// the messages.
    pub(crate) fn field_notice(&mut self, place: &crate::composer::chips::Place, msg: &str) {
        if let Some(root) = &place.thread
            && let Some(r) = self.panel.reader.as_mut()
            && r.target.0 == place.room
            && r.target.1 == *root
        {
            r.error = (!msg.is_empty()).then(|| msg.into());
            return self.fit_thread();
        }
        if place.thread.is_none() {
            self.refuse(place.room, msg)
        } else {
            self.notice(msg)
        }
    }
    /// The words a confirmed post took leave the thread's field; a field
    /// left empty is forgotten, unless a language was picked in it.
    pub(crate) fn thread_sent(&mut self, key: (usize, String), words: &str) {
        if let Some(draft) = self.threads.drafts.get_mut(&key) {
            draft.consume(words);
            if draft.body.is_empty() && draft.code.language.is_none() {
                self.threads.drafts.remove(&key);
            }
        }
        self.fit_thread();
    }
    /// Sends the thread's field: its words, and its files once every one is
    /// on the server, as a reply to the thread's first message. With a time
    /// it schedules them instead, and while a reply sent for later waits
    /// for its answer nothing goes.
    fn send_thread(&mut self) {
        let r = self.panel.reader.as_ref().unwrap();
        let place = crate::composer::chips::Place {
            room: r.target.0,
            thread: Some(r.target.1.clone()),
        };
        if self.thread_later_at().is_some() || self.sending_later(&place) {
            return self.schedule_thread_draft();
        }
        let r = self.panel.reader.as_mut().unwrap();
        let draft = self.threads.drafts.get(&r.target);
        let words = draft.map_or("", |d| d.body.as_str());
        let pending = &mut self.live.as_mut().unwrap().pending[self.active];
        if pending.is_some()
            || r.rows.is_empty()
            || words.trim().is_empty() && !self.chips.any(&place)
            || !self.preedit.is_empty()
        {
            return;
        }
        let Some(files) = self.chips.ready(&place) else {
            return;
        };
        let content = draft.map_or_else(String::new, Draft::content);
        r.error = Draft::refused(&content).map(Into::into);
        if r.error.is_some() {
            return self.fit_thread();
        }
        *pending = Some(words.to_owned());
        let root = r.target.1.clone();
        self.threads.pending.insert(self.active, root.clone());
        self.action = Some(if files.is_empty() {
            Action::Reply(self.active, root, content)
        } else {
            let (chips, files) = files.into_iter().unzip();
            self.chips.send(place, chips);
            Action::Files {
                room: self.active,
                reply: Some(root),
                content,
                files,
            }
        })
    }
}
#[cfg(test)]
mod tests;
