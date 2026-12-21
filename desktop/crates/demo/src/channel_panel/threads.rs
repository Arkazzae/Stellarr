//! Detached transcript and lazy rail catalogue. The panel and rail use
//! separate lookup tokens so a background refresh cannot complete a jump.
//! Room indices are stable during a session. Only drafts cross a same-user,
//! same-server rebuild and they are remapped by channel ID.
mod edit;
mod entries;
mod keys;
mod later;
mod reader;
mod transcript;
use super::*;
use Control::*;
use entries::Part;
use reader::column;
use std::collections::HashMap;
use stellarr_client::{Client, Command};
pub(crate) use transcript::Target as RowTarget;

type Target = (usize, String);

#[derive(Default)]
pub(crate) struct Threads {
    drafts: HashMap<Target, Draft>,
    pending: HashMap<usize, String>,
    rail: Option<usize>,
    rows: Vec<Card>,
    revision: u64,
    busy: bool,
    dirty: bool,
    failed: bool,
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
impl Card {
    fn summary(root: stellarr_client::Quote, count: u32) -> Self {
        let replies = language::counted(
            count,
            ["odpowiedź", "odpowiedzi", "odpowiedzi"],
            ["reply", "replies"],
            ["Antwort", "Antworten"],
        );
        Self {
            id: root.id,
            author: format!("{} · {replies}", root.author_name),
            preview: snippet(&root.preview),
            ..Card::default()
        }
    }
}
impl Threads {
    // A draft may precede the first reply or outlive the root. Keep it
    // reachable without quoting its private contents in the channel rail.
    pub(super) fn cards(
        &self,
        i: usize,
        threads: Vec<stellarr_client::chat_ops::Thread>,
    ) -> Vec<Card> {
        let mut rows: Vec<_> = threads
            .into_iter()
            .map(|t| Card::summary(t.root, t.reply_count))
            .collect();
        Self::append_drafts(&self.drafts, i, &mut rows);
        rows
    }
    fn append_drafts(drafts: &HashMap<Target, Draft>, i: usize, rows: &mut Vec<Card>) {
        for ((channel, id), d) in drafts {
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
    }
    pub(super) fn keep_drafts(&mut self) {
        if let Some(i) = self.rail {
            Self::append_drafts(&self.drafts, i, &mut self.rows)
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
        for ((i, root), draft) in old.drafts {
            if !draft.body.is_empty()
                && let Some(id) = old_ids.get(i)
                && let Some(j) = ids.iter().position(|v| v == id)
            {
                self.drafts.insert((j, root), draft);
            }
        }
    }
    pub(super) fn rail_token(&self, i: usize, token: u64) -> bool {
        self.rail == Some(i) && self.busy && self.revision == token
    }
    fn request(&mut self, i: usize) -> Action {
        self.busy = true;
        self.dirty = false;
        self.revision = self.revision.wrapping_add(1) | (1 << 63);
        Action::Lookup(i, self.revision, Some(Op::Threads))
    }
    fn select(&mut self, i: Option<usize>) {
        self.rail = i;
        self.rows.clear();
        self.dirty = i.is_some();
        self.busy = false;
        self.failed = false;
    }
    pub(crate) fn count(&self, i: usize) -> usize {
        if self.rail == Some(i) {
            self.rows.len().max(1)
        } else {
            0
        }
    }
}
impl ChatScene {
    pub(crate) fn retain_threads(&mut self) {
        let allowed = &self.shell.order;
        if self.threads.rail.is_some_and(|i| !allowed.contains(&i)) {
            self.threads.select(None)
        }
        if self.panel.open && !allowed.contains(&self.active) {
            self.close_channel_panel()
        }
    }
    pub(crate) fn toggle_threads(&mut self, i: usize) {
        if self.threads.rail == Some(i) {
            self.threads.select(None);
        } else {
            self.threads.select(Some(i));
            self.action = Some(self.threads.request(i));
        }
        self.refresh();
    }
    /// The threads of a channel as the worker read them on its own. The rail's
    /// own request, if one is on its way, was sent later and answers for more.
    pub fn channel_threads(&mut self, i: usize, threads: Vec<stellarr_client::chat_ops::Thread>) {
        if self.threads.rail == Some(i) && !self.threads.busy {
            self.rail_result(ResultView::Threads(threads))
        }
    }
    pub(super) fn rail_result(&mut self, result: ResultView) {
        let t = &mut self.threads;
        t.busy = false;
        t.failed = !matches!(result, ResultView::Threads(_));
        let list = if let ResultView::Threads(rows) = result {
            rows
        } else {
            vec![]
        };
        t.rows = t.cards(t.rail.unwrap(), list);
        if matches!(self.focus.pressed, Some(ThreadRow(..))) {
            self.focus.pressed = None
        }
        if matches!(self.focus.focused, Some(ThreadRow(..))) {
            self.focus.focused = t.rail.map(ThreadList)
        }
        self.refresh();
    }
    pub(crate) fn choose_thread(&mut self, i: usize, n: usize) {
        if self.threads.rail != Some(i) {
            return;
        }
        if let Some(card) = self.threads.rows.get(n) {
            self.open_thread(i, card.id.clone(), true)
        } else if !self.threads.busy {
            self.action = Some(self.threads.request(i))
        }
    }
    pub(crate) fn open_thread(&mut self, i: usize, id: String, expanded: bool) {
        if self.live.is_none() || self.no_text() {
            return;
        }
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
        if self.threads.rail != Some(i) {
            self.threads.select(Some(i))
        }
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
    pub fn invalidate_threads(&mut self, channel: Option<usize>, removed: Option<&str>) {
        let t = &mut self.threads;
        if t.rail.is_some() && (channel.is_none() || channel == t.rail) {
            t.dirty = true;
            if let Some(id) = removed {
                t.rows.retain(|r| r.id != id);
                t.busy = false;
                t.keep_drafts();
                self.focus.pressed = None
            }
        }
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
        if self.threads.dirty
            && !self.threads.busy
            && let Some(i) = self.threads.rail
        {
            let action = self.threads.request(i);
            send(self, client, ids, action)
        }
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
        // An editor open on a message stays open over its new copy.
        let mut edits: HashMap<String, Box<crate::transcript::Editing>> = previous
            .iter_mut()
            .filter_map(|row| {
                let id = row.wire()?.id.clone();
                Some((id, row.edit.take()?))
            })
            .collect();
        match result {
            ResultView::Thread(id, rows) if id == r.target.1 => {
                let revealed: HashMap<_, _> = previous
                    .iter()
                    .filter(|row| row.body.contains("||"))
                    .map(|row| (row.wire().unwrap().id.as_str(), row))
                    .collect();
                r.rows = rows
                    .into_iter()
                    .map(|m| {
                        let m = Arc::new(m);
                        Row::channel(
                            Message {
                                raw: Some(&m),
                                id: &m.id,
                                name: &m.author.display_name,
                                created_at: &m.created_at,
                                content: &m.content,
                                edited: m.edited_at.is_some(),
                                own: m.author.id == self.shell.me_id,
                                author_id: &m.author.id,
                                reply: None,
                                likes: 0,
                                liked: false,
                            },
                            self.gifs.active_provider(),
                            &self.images.emoji,
                        )
                    })
                    .collect();
                let mut day = None;
                for row in &mut r.rows {
                    if let Some(old) = revealed.get(row.wire().unwrap().id.as_str()) {
                        row.keep_revealed(old);
                    }
                    row.edit = edits.remove(row.wire().unwrap().id.as_str());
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
    pub(crate) fn reflow_thread(&mut self) {
        if self.panel.reader.is_none() {
            return;
        }
        let b = self.thread_body();
        let r = self.panel.reader.as_mut().unwrap();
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
        self.invalidate_threads(Some(key.0), None)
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
            self.invalidate_threads(Some(i), None);
        }
        if let Some(r) = &mut self.panel.reader
            && r.target == key
        {
            r.error = error.map(String::from);
            if error.is_none() {
                r.timeline.scroll_to_end()
            }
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
