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
mod outgoing;
mod reader;
mod transcript;
use super::*;
use Control::*;
use entries::Part;
use reader::column;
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
    format: bool,
    confirming: bool,
    rows: Vec<Row>,
    timeline: Timeline,
    dirty: bool,
    error: Option<String>,
}

impl ChannelPanel {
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
impl Card {
    fn summary(root: stellarr_client::Quote, count: u32) -> Self {
        Self {
            id: root.id,
            author: format!("{} · {}", root.author_name, replies(count)),
            preview: snippet(&root.preview),
            ..Card::default()
        }
    }
}
impl Threads {
    /// The draft of the thread under `root`, an empty one if it has none.
    pub(crate) fn draft_mut(&mut self, room: usize, root: &str) -> &mut Draft {
        self.drafts.entry((room, root.to_owned())).or_default()
    }
    // A draft may precede the first reply or outlive the root. The panel's
    // list keeps it reachable without quoting its private contents.
    pub(super) fn cards(&self, i: usize, threads: Vec<Thread>) -> Vec<Card> {
        let mut rows: Vec<_> = threads
            .into_iter()
            .map(|t| Card::summary(t.root, t.reply_count))
            .collect();
        for ((channel, id), d) in &self.drafts {
            if *channel == i && !d.body.is_empty() && !rows.iter().any(|r| r.id == *id) {
                rows.push(Card {
                    id: id.clone(),
                    author: tr!("Szkic", "Draft", "Entwurf").into(),
                    preview: tr!(
                        "Niewysłana odpowiedź",
                        "Unsent reply",
                        "Ungesendete Antwort"
                    )
                    .into(),
                    ..Card::default()
                })
            }
        }
        rows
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
    pub(crate) fn put_draft(&mut self, key: &Target, text: &str) -> bool {
        let draft = self.drafts.entry(key.clone()).or_default();
        let empty = draft.body.is_empty();
        if empty {
            *draft = Draft::kept(text)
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
        if self.panel.open && !allowed.contains(&self.active) {
            self.close_channel_panel()
        }
    }
    /// The room shows a thread, so its row in the rail is the current one and
    /// its channel's is not. One still being read is not shown yet.
    pub(crate) fn in_thread(&self) -> bool {
        let reader = self.panel.reader.as_ref();
        reader.is_some_and(|r| !r.rows.is_empty())
    }
    /// Whether the room shows this thread, or only started to open it.
    pub(crate) fn shows_thread(&self, i: usize, id: &str) -> Option<bool> {
        let r = self.panel.reader.as_ref()?;
        (r.target.0 == i && r.target.1 == id).then_some(!r.rows.is_empty())
    }
    /// How many threads the rail lists under a channel: all of them while its
    /// toggle is open, or while the room shows one, which may have been
    /// opened from its message.
    pub(crate) fn listed_threads(&self, i: usize) -> usize {
        let list = self.threads.of(i);
        let shown = |t: &Thread| self.shows_thread(i, &t.root.id) == Some(true);
        if self.threads.open.contains(&i) || list.iter().any(shown) {
            list.len()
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
    /// Changes one channel's threads and keeps the pointer's and keyboard's
    /// place on the thread they were on.
    fn change_threads(&mut self, i: usize, change: impl FnOnce(&mut Vec<Thread>)) {
        let list = self.threads.lists.entry(i).or_default();
        let held = [self.focus.pressed, self.focus.focused].map(|c| match c {
            Some(ThreadRow(j, n)) if j == i => list.get(n).map(|t| t.root.id.clone()),
            _ => None,
        });
        change(list);
        let [pressed, focused] = held.map(|id| {
            id.map(|id| {
                let at = list.iter().position(|t| t.root.id == id);
                at.map(|n| ThreadRow(i, n))
            })
        });
        if let Some(row) = pressed {
            self.focus.pressed = row
        }
        if let Some(row) = focused {
            self.focus.focused = row.or(Some(Channel(i)))
        }
        self.clamp_rail_scroll();
        self.refresh();
    }
    pub(crate) fn choose_thread(&mut self, i: usize, n: usize) {
        if let Some(t) = self.threads.of(i).get(n) {
            self.open_thread(i, t.root.id.clone(), true)
        }
    }
    pub(crate) fn open_thread(&mut self, i: usize, id: String, expanded: bool) {
        if self.live.is_none() || self.no_text() {
            return;
        }
        self.leave_call_view();
        let switching = i != self.active;
        if switching {
            self.focus.focused = Some(Channel(i));
            self.activate(Channel(i));
        }
        self.shell.drawer = false;
        self.shell.search = false;
        self.shell.found = None;
        self.focus = Focus::default();
        self.preedit.clear();
        self.panel.clear();
        self.panel.open = true;
        self.panel.focused = true;
        self.panel.tab = 4;
        self.panel.reader = Some(Reader {
            down: None,
            selected: None,
            hover: None,
            edit_keys: false,
            target: (i, id.clone()),
            expanded,
            format: false,
            confirming: false,
            rows: vec![],
            timeline: Timeline::new(&[], 0),
            dirty: switching,
            error: None,
        });
        // Keep the Select action intact until the worker confirms the new subscription.
        if !switching {
            self.action = Some(self.panel.request(i, Some(Op::Thread(id))))
        }
        self.relayout();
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
    fn replied(&mut self, channel: usize) {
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
                self.notice(tr!(
                    "Usunięto wątek.",
                    "Thread deleted.",
                    "Thread gelöscht."
                ));
                self.close_channel_panel();
                return;
            }
            reader.dirty = true;
            if let Some(id) = removed {
                self.panel.busy = false;
                reader.down = None;
                reader.hover = None;
                if let Some(at) = reader
                    .rows
                    .iter()
                    .position(|row| row.remote.as_ref().is_some_and(|m| m.id == id))
                {
                    let top = reader.timeline.visible().start;
                    let anchor = reader.timeline.row_y(top);
                    let following = reader.timeline.row_y(reader.rows.len())
                        <= self.thread_body().height as i64;
                    let reader = self.panel.reader.as_mut().unwrap();
                    reader.rows.remove(at);
                    reader.selected = reader
                        .selected
                        .and_then(|n| (n != at).then_some(n - usize::from(n > at)));
                    self.retain_gallery();
                    self.reflow_thread();
                    if !following {
                        let timeline = &mut self.panel.reader.as_mut().unwrap().timeline;
                        let next = top - usize::from(at < top);
                        timeline.scroll_by(timeline.row_y(next) - anchor)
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
        let body = self.thread_body();
        let r = self.panel.reader.as_mut().unwrap();
        let anchor = r
            .timeline
            .visible()
            .next()
            .filter(|_| r.timeline.row_y(r.rows.len()) > body.height as i64)
            .map(|n| (r.rows[n].id(n), r.timeline.row_y(n)));
        let selection = r.selected.take().map(|n| r.rows[n].id(n));
        // The pointer stays on the message it was on, and on its toolbar.
        let hovered = r
            .hover
            .take()
            .and_then(|(n, _)| r.rows.get(n).map(|row| row.id(n)));
        r.down = None;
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
                r.rows = rows
                    .into_iter()
                    .map(Arc::new)
                    .chain(outgoing)
                    .map(|m| {
                        Row::threaded(
                            &m,
                            &self.shell.me_id,
                            self.gifs.active_provider(),
                            &self.images.emoji,
                        )
                    })
                    .collect();
                let reacted: HashMap<_, _> = previous
                    .iter()
                    .filter_map(Row::wire)
                    .filter(|m| !m.reactions.is_empty())
                    .map(|m| (m.id.as_str(), &m.reactions))
                    .collect();
                let mut day = None;
                for row in &mut r.rows {
                    let now = row.wire().unwrap();
                    if let Some(before) = reacted.get(now.id.as_str()) {
                        let pops = crate::transcript::popped(before, &now.reactions);
                        row.remote.as_mut().unwrap().pops = pops;
                    }
                    if let Some(old) = revealed.get(row.wire().unwrap().id.as_str()) {
                        row.keep_revealed(old);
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
                    let date = row.time.get(..10);
                    row.remote.as_mut().unwrap().day_start = date != day;
                    day = date;
                }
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
        r.hover = hovered.and_then(find).map(|n| (n, None));
        r.edit_keys &= r.rows.iter().any(|row| row.edit.is_some());
        r.timeline = Timeline::new(&[], 0);
        self.retain_gallery();
        self.reflow_thread();
        let r = self.panel.reader.as_mut().unwrap();
        if let Some((id, y)) = anchor
            && let Some(i) = r
                .rows
                .iter()
                .position(|row| row.remote.as_ref().is_some_and(|m| m.id == id))
        {
            r.timeline.scroll_by(r.timeline.row_y(i) - y)
        }
        self.rehover_thread();
    }
    pub(crate) fn refresh_thread_gifs(&mut self, index: usize) {
        if let Some(t) = &mut self.panel.reader
            && t.target.0 == index
        {
            for row in &mut t.rows {
                if row.body.contains("https://") && !row.body.contains("||") {
                    row.rich = inline::Rich::channel(
                        &row.body,
                        row.wire().map(AsRef::as_ref),
                        self.gifs.active_provider(),
                        &self.images.emoji,
                    )
                }
            }
            t.down = None;
            self.reflow_thread()
        }
    }
    pub(crate) fn refresh_thread_emoji(&mut self) {
        if let Some(reader) = &mut self.panel.reader {
            for row in &mut reader.rows {
                row.refresh_emoji(self.gifs.active_provider(), &self.images.emoji);
            }
            self.reflow_thread();
        }
    }
    /// Gives the thread's pictures the room their files turned out to need.
    pub(crate) fn measure_thread_pictures(&mut self, found: &[(String, chat_ops::parts::Shape)]) {
        let Some(reader) = &mut self.panel.reader else {
            return;
        };
        let mut moved = false;
        for row in &mut reader.rows {
            for (id, shape) in found {
                if row
                    .wire()
                    .is_some_and(|m| m.attachments.iter().any(|f| f.id == *id))
                {
                    moved |= row.measure(id, *shape);
                }
            }
        }
        if moved {
            self.reflow_thread();
        }
    }
    pub(crate) fn reflow_thread(&mut self) {
        if self.panel.reader.is_none() {
            return;
        }
        let b = self.thread_body();
        let r = self.panel.reader.as_mut().unwrap();
        for edit in r.rows.iter_mut().filter_map(|row| row.edit.as_mut()) {
            edit.fit(column(b));
        }
        let heights: Vec<_> = r
            .rows
            .iter()
            .map(|row| row.thread_height(b, self.appearance.style))
            .collect();
        if r.timeline.len() == heights.len() {
            r.timeline.reflow(&heights, b.height)
        } else {
            r.timeline = Timeline::new(&heights, b.height)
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
    pub(crate) fn thread_code(&mut self, language: usize) {
        let Some(target) = self.panel.reply_target() else {
            return;
        };
        let d = self.threads.drafts.entry(target).or_default();
        let selection = d.selection();
        let range = if selection.is_empty() {
            0..d.body.len()
        } else {
            selection
        };
        let block = code::fenced(code::LANGUAGES[language], &d.body[range.clone()]);
        if d.body.len() - range.len() + block.len() > 32768 {
            return;
        }
        d.anchor = Some(range.start);
        d.caret = range.end;
        d.insert(&block);
        if range.is_empty() {
            d.caret = block.find('\n').unwrap() + 1;
        }
        self.fit_thread();
    }
    pub(crate) fn confirm_thread_post(&mut self, key: (usize, String), sent: Option<&str>) {
        if sent.is_some_and(|text| {
            self.threads
                .drafts
                .get(&key)
                .is_some_and(|d| d.body.trim() == text)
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
            r.error = error.map(String::from);
        } else if let Some(msg) = error {
            self.notice(msg)
        }
        true
    }
    /// Says `msg` by a field's chips: over the thread's field while that
    /// thread is open, or else on the channel's notice line.
    pub(crate) fn field_notice(&mut self, place: &crate::composer::chips::Place, msg: &str) {
        if let Some(root) = &place.thread
            && let Some(r) = self.panel.reader.as_mut()
            && r.target.0 == place.room
            && r.target.1 == *root
        {
            r.error = (!msg.is_empty()).then(|| msg.into());
            return;
        }
        self.notice(msg)
    }
    /// The words a confirmed post took leave the thread's field; a field
    /// left empty is forgotten.
    pub(crate) fn thread_sent(&mut self, key: (usize, String), words: &str) {
        if let Some(draft) = self.threads.drafts.get_mut(&key) {
            draft.consume(words);
            if draft.body.is_empty() {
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
        let words = self
            .threads
            .drafts
            .get(&r.target)
            .map_or("", |d| d.body.as_str());
        let pending = &mut self.live.as_mut().unwrap().pending[self.active];
        if pending.is_some()
            || r.rows.is_empty()
            || words.trim().is_empty() && !self.chips.any(&place)
            || !self.preedit.is_empty()
        {
            return;
        }
        let Some(files) = self.chips.ready(&place) else {
            r.error = Some(web!("composer.waitForAttachments").into());
            return;
        };
        r.error = None;
        let content = words.trim().to_owned();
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
