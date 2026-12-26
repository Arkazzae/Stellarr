use super::*;

/// Borrowed, oldest-first server row. The UI only copies new and changed rows.
#[derive(Clone, Copy)]
pub struct Message<'a> {
    pub raw: Option<&'a std::sync::Arc<stellarr_client::Message>>,
    pub id: &'a str,
    pub name: &'a str,
    pub created_at: &'a str,
    pub content: &'a str,
    pub edited: bool,
    pub own: bool,
    pub author_id: &'a str,
    pub reply: Option<&'a str>,
    pub likes: u32,
    pub liked: bool,
}
impl Message<'_> {
    fn wire_text(&self) -> bool {
        self.raw.is_some_and(|m| {
            std::ptr::eq(m.content.as_str(), self.content)
                && std::ptr::eq(m.author.display_name.as_str(), self.name)
        })
    }
}
pub(super) struct Meta {
    pub day_start: bool,
    /// The unread line is drawn above this block.
    pub unread: bool,
    wire_text: bool,
    pub stamp: std::cell::OnceCell<String>,
    pub raw: Option<std::sync::Arc<stellarr_client::Message>>,
    /// The reaction chips whose count last changed.
    pub pops: Vec<transcript::Pop>,
    pub id: String,
    pub name: String,
    pub own: bool,
    pub author_id: String,
    /// Set on a conversation's row, whose `id` is empty and which has no
    /// `raw`: no channel's operation finds a message in it.
    pub private: Option<Box<social::Private>>,
}
impl Row {
    // Grouping and day headings need local time immediately. Only visible
    // author headers need the localized caption.
    pub(super) fn stamp(&self) -> &str {
        self.remote.as_ref().map_or(&self.time, |meta| {
            meta.stamp
                .get_or_init(|| localized_stamp(&self.time).unwrap_or_else(|| self.time.clone()))
        })
    }

    /// Whether reaction chips of this message have a new count.
    fn pops(&self) -> bool {
        self.remote.as_ref().is_some_and(|m| !m.pops.is_empty())
    }

    #[inline]
    fn update(
        &mut self,
        msg: Message<'_>,
        column: u32,
        style: Type,
        by: inline::Reading,
    ) -> Option<Tall> {
        let meta = self.remote.as_mut()?;
        let rich_changed = match (&meta.raw, msg.raw) {
            (Some(a), Some(b)) => !std::sync::Arc::ptr_eq(a, b),
            (None, None) => false,
            _ => true,
        };
        // The same immutable Arc can be projected differently. Only omit
        // text comparisons when both projections used the wire fields.
        if !rich_changed
            && meta.wire_text
            && msg.wire_text()
            && self.edited == msg.edited
            && self.likes == msg.likes
            && self.reply.as_deref() == msg.reply
        {
            meta.own = msg.own;
            self.liked = msg.liked;
            return None;
        }
        meta.wire_text = msg.wire_text();
        // The words are read with the previews and the groups called on.
        let read_anew = rich_changed
            && !matches!((&meta.raw, msg.raw), (Some(a), Some(b))
                if a.embeds == b.embeds
                    && a.mentions_everyone == b.mentions_everyone
                    && a.mentions_here == b.mentions_here);
        if rich_changed {
            if let (Some(old), Some(new)) = (&meta.raw, msg.raw) {
                let pops = transcript::popped(&old.reactions, &new.reactions);
                if !pops.is_empty() {
                    meta.pops = pops;
                }
            }
            meta.raw = msg.raw.cloned();
            self.follow_poll();
            self.follow_event();
        }
        let meta = self.remote.as_mut()?;
        if meta.name != msg.name {
            meta.name = msg.name.into();
        }
        let edited = self.edited != msg.edited;
        self.edited = msg.edited;
        meta.own = msg.own;
        self.liked = msg.liked;
        let changed =
            edited || (self.likes > 0) != (msg.likes > 0) || self.reply.as_deref() != msg.reply;
        self.likes = msg.likes;
        if changed {
            self.reply = msg.reply.map(str::to_owned);
        }
        if !rich_changed && !changed && self.body == msg.content {
            return None;
        }
        if self.body != msg.content {
            // Other words have spoilers of their own.
            self.rich = None;
            self.body = msg.content.into();
            self.read_again(by);
        } else if edited || read_anew {
            self.read_again(by);
        }
        Some(self.height(column, style))
    }
}
impl Row {
    pub(super) fn channel(m: Message<'_>, by: inline::Reading) -> Self {
        let time = stellarr_client::chat_ops::agenda::clock::stamp(m.created_at);
        let mut row = Self {
            remote: Some(Box::new(Meta {
                day_start: false,
                unread: false,
                wire_text: m.wire_text(),
                stamp: Default::default(),
                raw: m.raw.cloned(),
                pops: vec![],
                id: m.id.into(),
                name: m.name.into(),
                own: m.own,
                author_id: m.author_id.into(),
                private: None,
            })),
            author: m.name.bytes().fold(0usize, |a, b| a.wrapping_add(b.into())) % PEOPLE.len(),
            time,
            rich: inline::Rich::channel(m.content, m.raw.map(|m| m.as_ref()), m.edited, by),
            body: m.content.into(),
            likes: m.likes,
            liked: m.liked,
            reply: m.reply.map(str::to_owned),
            edited: m.edited,
            grouped: false,
            edit: None,
            measured: vec![],
            poll_card: None,
            event_card: None,
            playing: 0,
            band: false,
            line: Default::default(),
            unanswered: vec![],
        };
        row.translate(by);
        row.follow_poll();
        row.follow_event();
        row
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Language(language::Locale),
    /// Whether messages are translated and into which language, which the
    /// account keeps, and whether by themselves, which this device does.
    Translation(stellarr_client::translation::Choice, bool),
    /// The last of these alone.
    TranslateByItself(bool, stellarr_client::translation::Language),
    Photo(stellarr_client::images::Photo),
    Browse,
    BrowseImage,
    /// Picks an audio file for a new sound in the server settings.
    BrowseSound,
    ImportTheme,
    /// Picks a BetterDiscord theme's file.
    PickTheme,
    /// Reads a BetterDiscord theme or its wallpaper.
    ReadTheme(stellarr_client::chat_ops::appearance::better_discord::Ask),
    /// Asks where to write the theme, with this name for the file.
    ExportTheme(String),
    Social(stellarr_client::social::Op),
    /// Gives up the save of this file.
    StopSave(String),
    Chat(usize, stellarr_client::chat_ops::Op),
    Lookup(usize, u64, Option<stellarr_client::chat_ops::Op>),
    Select(usize),
    /// Marks a text channel read without opening it.
    MarkRead(usize),
    /// Your own availability, as the hub names it.
    Presence(&'static str),
    /// Your own status line; an empty one clears it.
    CustomStatus(String),
    Logout,
    Copy(String),
    /// A picture's address on the server, as a browser takes it.
    CopyAddress(String),
    CopyPicture(stellarr_client::images::Frame),
    /// Text with a key or recovery codes, kept out of debug output.
    CopySecret(stellarr_client::social::Secret),
    /// A step of a security change running on the worker.
    Ceremony(crate::Ceremony),
    /// Writes new recovery codes to a file the person picks.
    SaveCodes {
        name: String,
        text: stellarr_client::social::Secret,
    },
    /// A web page, or an address on the server.
    OpenWeb(String),
    /// Asks the address of an invite whether it is a Stellarr instance: one
    /// opens in the app, anything else in the browser.
    Invite(crate::Invite),
    /// Saves the app's log as one file, see [`ChatScene::save_logs`].
    SaveLogs,
    /// Shows a file the app saved in its folder.
    ShowFile(std::path::PathBuf),
    Server(usize),
    Reply(usize, String, String),
    Edit(usize, String, String),
    Delete(usize, String),
    Like(usize, String, bool),
    Send(usize, String),
    /// A post, or a reply to the message named, with the files the
    /// channel's chips uploaded, by their server ids.
    Files {
        room: usize,
        reply: Option<String>,
        content: String,
        files: Vec<String>,
    },
}
impl Draft {
    /// Takes the delivered words off the front once the server confirms a
    /// send, as the web's composer does: a slow answer must not erase what
    /// was typed after the send began, and a draft changed in place stays
    /// whole. What is left is words again, and the next code is in the same
    /// language.
    pub(crate) fn consume(&mut self, sent: &str) {
        self.code.on = false;
        let Some(rest) = self.body.strip_prefix(sent) else {
            return;
        };
        let rest = rest.trim_start().to_owned();
        let used = self.body.len() - rest.len();
        *self = Draft {
            caret: self.caret.saturating_sub(used),
            body: rest,
            unsaved: self.unsaved,
            code: self.code.again(false),
            ..Draft::default()
        };
    }
}
/// Where a reader away from the end is, in terms that survive the rows
/// changing around them (`scrollAnchor.ts`).
struct Anchor {
    /// Messages and where their words start in the viewport, best first:
    /// those in view, the nearest one below and the nearest one above.
    marks: Vec<(String, i64)>,
    /// History below the viewport, kept when all of them are gone.
    below: u64,
}
/// What a snapshot brought to the end of the open channel.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Landed {
    /// A first page, or one that shares no message with what was there.
    Fresh,
    /// Something newer than the newest message there was.
    Arrived,
    /// Older pages, changes and deletions.
    Same,
}
pub(super) struct Session {
    pub server: String,
    pub me: String,
    pub names: Vec<String>,
    pub notice: String,
    /// The connection is lost and being opened again.
    pub reconnecting: bool,
    pub older: bool,
    pub pending: Vec<Option<String>>,
    /// Whether the words pending in a channel are an edit, so its answer
    /// goes to the editor even after the editor closed.
    pub edits: Vec<bool>,
    pub reading: reading::Reading,
}
impl ChatScene {
    /// A server with no readable text channel has one inert viewport for
    /// geometry and scrolling. It never has a channel name, ID, or composer.
    pub fn connected(w: u32, h: u32, server: String, me: String, names: Vec<String>) -> Self {
        let count = names.len().max(1);
        let mut scene = Self::new(w, h, 0);
        scene.rooms = (0..count)
            .map(|_| Room {
                messages: Vec::new(),
                timeline: Timeline::new(&[], 0),
                draft: Draft::default(),
                mode: None,
                refusal: String::new(),
                send_at: None,
            })
            .collect();
        scene.active = 0;
        scene.shell = Shell::default();
        scene.servers(vec![server.clone()], 0);
        scene.live = Some(Session {
            me,
            server,
            names,

            older: false,
            notice: String::new(),
            reconnecting: false,
            pending: vec![None; count],
            edits: vec![false; count],
            reading: Default::default(),
        });
        scene.resize(w, h);
        scene
    }

    /// The same with the caret in the field, as a press there leaves it.
    #[cfg(test)]
    pub(crate) fn writing(w: u32, h: u32, server: String, me: String, names: Vec<String>) -> Self {
        let mut scene = Self::connected(w, h, server, me, names);
        scene.focus.focused = Some(Control::Input);
        scene
    }

    pub(super) fn no_text(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.names.is_empty())
    }

    /// Keep stable room indices (including drafts and in-flight sends) when
    /// server order changes. Only the rail follows this order.
    pub fn channel_order(
        &mut self,
        order: Vec<(usize, String)>,
        mut voice_rooms: Vec<stellarr_client::Channel>,
    ) {
        self.shell.order = order.iter().map(|(i, _)| *i).collect();
        for (i, section) in order {
            if let Some(detail) = self.shell.channels.get_mut(i) {
                detail.1 = section;
            }
        }
        self.shell.rail_y = 0;
        self.shell.collapsed.clear();
        if let Some(v) = &mut self.voice {
            let selected = v.current.and_then(|i| v.rooms.get(i)).cloned();
            // Beside the server's rooms stand a private call's, and one the
            // call was moved to before any list had it.
            if let Some(room) = &selected
                && (v.direct().is_some() || room.name.is_empty())
                && !voice_rooms.iter().any(|listed| listed.id == room.id)
            {
                voice_rooms.push(room.clone());
            }
            let current =
                selected.and_then(|room| voice_rooms.iter().position(|v| v.id == room.id));
            if v.current.is_some() && current.is_none() {
                v.select(None);
            }
            v.current = current;
            v.members
                .retain(|id, _| voice_rooms.iter().any(|room| room.id == *id));
            v.rooms = voice_rooms;
        }
        self.refresh();
    }
    pub fn update_text_channel(&mut self, index: usize, name: String, topic: String) {
        let Some(l) = &mut self.live else { return };
        if index == self.rooms.len() {
            self.rooms.push(Room {
                messages: vec![],
                timeline: Timeline::new(&[], self.geometry.viewport.height)
                    .padded(self.geometry.around(self.appearance.style)),
                draft: Draft::default(),
                mode: None,
                refusal: String::new(),
                send_at: None,
            });
            l.names.push(name);
            l.pending.push(None);
            l.edits.push(false);
            self.shell.channels.push((topic, String::new()));
            self.shell.unread.push(0);
        } else if let Some(label) = l.names.get_mut(index) {
            *label = name;
            if let Some(detail) = self.shell.channels.get_mut(index) {
                detail.0 = topic
            }
        }
        self.relayout();
    }
    /// The next request for the app. Requests the settings queued behind
    /// another one go out as soon as the slot is free, so an answer that
    /// queues a request hands it out without waiting for input.
    pub fn take_action(&mut self) -> Option<Action> {
        if matches!(self.action, Some(Action::Select(_))) {
            self.shell.reselect = false;
        }
        if self.action.is_none() {
            if std::mem::take(&mut self.shell.reselect) {
                return Some(Action::Select(self.active));
            }
            self.answer_waiting();
        }
        if self.action.is_none() {
            self.flush_sheet();
            if self.action.is_none() {
                self.post_tape()
            }
        }
        if self.action.is_none() {
            self.flush_polls();
        }
        if self.action.is_none() {
            self.flush_marks();
        }
        if self.action.is_none() {
            self.flush_events();
        }
        if self.action.is_none() {
            self.flush_given();
        }
        let action = self.action.take();
        if let Some(action) = &action {
            self.show_outgoing(action);
        }
        action
    }
    /// Whether the connection is lost and being opened again. The app's frame
    /// does not say it; what cannot work meanwhile does.
    pub fn reconnecting(&mut self, lost: bool) {
        if let Some(l) = &mut self.live {
            l.reconnecting = lost
        }
    }
    pub fn notice(&mut self, msg: &str) {
        if let Some(l) = &mut self.live {
            l.notice = msg.into()
        }
    }
    pub fn finish_send(&mut self, index: usize, error: Option<&str>) {
        let Some(l) = &mut self.live else { return };
        let Some(content) = l.pending[index].take() else {
            return;
        };
        if std::mem::take(&mut l.edits[index]) {
            return self.finish_inline_edit(index, error);
        }
        self.outgoing_answered(index, error.is_none());
        if self.tape_posted(index, error.is_none()) {
            return;
        }
        // Only a confirmed send uses up its files, in the channel's field or
        // a thread's; after a refusal they wait.
        self.chips.sent(index, error.is_none());
        if self.finish_thread(index, &content, error) {
            self.chips_moved();
            return;
        }
        let l = self.live.as_mut().unwrap();
        l.notice.clear();
        let gif = self.gifs.finish(index, error.is_some());
        if error.is_some() {
            // The panel a GIF went from says so itself.
            if !(gif && self.gifs.open()) {
                self.refuse(index, unsent(gif))
            }
            return;
        }
        let room = &mut self.rooms[index];
        if !gif {
            room.draft.consume(&content);
        }
        room.cancel();
        if index == self.active {
            if gif {
                self.focus.focused = Some(Control::Input)
            }
            self.relayout();
        }
    }
    /// None while the reader is at the end, which is followed.
    fn anchor(room: &Room, style: Type) -> Option<Anchor> {
        let t = &room.timeline;
        if t.offset() == t.max_offset() {
            return None;
        }
        let seen = t.visible();
        let near = seen
            .clone()
            .chain([seen.end])
            .chain(seen.start.checked_sub(1));
        let marks = near.filter_map(|i| {
            let row = room.messages.get(i)?;
            let id = row.remote.as_ref()?.id.clone();
            Some((id, row.origin(t, i, style) + i64::from(row.head(style))))
        });
        Some(Anchor {
            marks: marks.collect(),
            below: t.max_offset() - t.offset(),
        })
    }
    /// Inactive histories live only in the worker cache. Retain their draft
    /// without duplicating all channels' message bodies here. A channel
    /// always opens at its newest message, as on the web.
    pub(super) fn show_snapshot<'a>(
        &mut self,
        index: usize,
        rows: impl IntoIterator<Item = Message<'a>>,
        older: bool,
    ) {
        if self.no_text() || self.active != index {
            return;
        }
        let Some(l) = &mut self.live else { return };
        l.older = older;
        // Row indices move with the merge: a control focused on a message
        // follows it below, and one that is pressed when all is in place.
        let held = self.focus.focused.and_then(|c| {
            let i = transcript::row_control(c)?;
            Some((self.room().messages.get(i)?.id(i), c))
        });
        if let Some(Control::RowAt(_) | Control::Picture(..)) = self.focus.pressed {
            self.focus.focused = None;
        }
        let found = self
            .shell
            .found
            .and_then(|i| self.rooms[index].messages.get(i))
            .and_then(|row| row.remote.as_ref())
            .map(|m| m.id.clone());
        // Whether the reader follows what arrives is settled before it does.
        let near = self.at_bottom();
        let landed = self.merge_rows(index, rows);
        self.note_unanswered();
        // A bot that has answered writes no more.
        if landed == Landed::Arrived
            && let Some(m) = self.room().messages.last().and_then(Row::wire)
            && m.integration.is_some()
        {
            let author = m.author.id.clone();
            self.remove_typist(&author);
        }
        self.fit_older_band();
        // The last message says whether the day stands over the commands.
        self.pad_rooms();
        if let Some((id, c)) = held
            && self.focus.focused == Some(c)
        {
            self.focus.focused = self.row_of(&id).map(|j| transcript::entry_moved(c, j));
        }
        self.settle_reading(landed, near);
        self.retain_gallery();
        self.panel_transcript();
        self.shell.found = found.and_then(|id| {
            self.rooms[index]
                .messages
                .iter()
                .position(|row| row.remote.as_ref().is_some_and(|m| m.id == id))
        });
        self.refresh();
    }
    fn merge_rows<'a>(
        &mut self,
        index: usize,
        rows: impl IntoIterator<Item = Message<'a>>,
    ) -> Landed {
        let column = self.geometry.column();
        let style = self.appearance.style;
        let older = self.live.as_ref().is_some_and(|l| l.older);
        let room = &mut self.rooms[index];
        let by = inline::Reading {
            gifs: &self.gifs,
            emoji: &self.images.emoji,
            people: &self.people,
            bots: Some(&self.callable),
            translations: &self.translations,
        };
        let mut rows = rows.into_iter().fuse();
        let had = room.messages.len();
        let mut i = 0;
        let mut popped = false;
        let mut first_mismatch = None;
        // Consume matching rows directly, saving only the first mismatched
        // message for the slower prepend, eviction or deletion path.
        while i < room.messages.len() {
            let Some(m) = rows.next() else { break };
            let row = &mut room.messages[i];
            if row.remote.as_ref().unwrap().id != m.id {
                first_mismatch = Some(m);
                break;
            }
            if let Some(height) = row.update(m, column, style, by) {
                room.timeline.set_height(i, height);
                popped |= row.pops();
            }
            i += 1;
        }
        if i == room.messages.len() {
            // Leave a little room after initial load so the next live
            // message does not immediately relocate the entire history.
            let incoming = rows.size_hint().0;
            if room.messages.is_empty() && incoming > 0 {
                room.messages
                    .reserve(incoming + incoming.div_ceil(16).min(256));
            }
            for m in rows {
                let mut row = Row::channel(m, by);
                row.group(room.messages.last());
                room.timeline.append(&[row.height(column, style)]);
                room.messages.push(row);
            }
            if popped {
                Self::settle_pops(room);
            }
            match reading::newest(&room.messages) {
                _ if room.messages.len() == had => Landed::Same,
                _ if had == 0 => Landed::Fresh,
                Some(at) if at >= had => Landed::Arrived,
                _ => Landed::Same,
            }
        } else {
            // Prepend, eviction or deletion. Reuse measured heights by ID.
            let keep = Self::anchor(room, style);
            // Where the newest message there was stands now, if it stayed.
            let was = reading::newest(&room.messages);
            let mut newest = was.filter(|&at| at < i);
            let last = was.map(|at| room.messages[at].id(at));
            let mut shared = i > 0;
            let mut heights: Vec<_> = (0..i).map(|j| room.timeline.tall(j)).collect();
            let mut prior: std::collections::HashMap<_, _> = room
                .messages
                .drain(i..)
                .enumerate()
                .map(|(j, mut row)| {
                    let id = std::mem::take(&mut row.remote.as_mut().unwrap().id);
                    (id, (row, room.timeline.tall(i + j)))
                })
                .collect();
            for m in first_mismatch.into_iter().chain(rows) {
                let (row, height) = if let Some((id, (mut row, height))) = prior.remove_entry(m.id)
                {
                    if last.as_ref() == Some(&id) {
                        newest = Some(room.messages.len());
                    }
                    row.remote.as_mut().unwrap().id = id;
                    shared |= !row.outgoing();
                    let h = row.update(m, column, style, by).unwrap_or(height);
                    popped |= row.pops();
                    (row, h)
                } else {
                    let row = Row::channel(m, by);
                    let h = row.height(column, style);
                    (row, h)
                };
                let mut row = row;
                let was = row.head(style);
                row.group(room.messages.last());
                // The button for older history stands over the first one.
                row.band = older && room.messages.is_empty();
                heights.push(if was != row.head(style) {
                    row.height(column, style)
                } else {
                    height
                });
                room.messages.push(row);
            }
            room.timeline.refill(&heights);
            if !shared {
                return Landed::Fresh;
            }
            Self::restore_anchor(room, keep, style);
            if popped {
                Self::settle_pops(room);
            }
            if newest.is_some() && newest < reading::newest(&room.messages) {
                Landed::Arrived
            } else {
                Landed::Same
            }
        }
    }
    /// Chips pop where they are seen: those out of view are done before
    /// anyone scrolls to them.
    fn settle_pops(room: &mut Room) {
        let seen = room.timeline.visible();
        for (i, row) in room.messages.iter_mut().enumerate() {
            if let Some(meta) = &mut row.remote
                && !seen.contains(&i)
            {
                meta.pops.clear();
            }
        }
    }
    /// Puts the words of the first message that is still there back where
    /// they were. With none left, what changed is taken to have changed
    /// above the reader, whose distance from the end stays.
    fn restore_anchor(room: &mut Room, anchor: Option<Anchor>, style: Type) {
        let Some(anchor) = anchor else { return };
        let moved = anchor.marks.iter().find_map(|(id, y)| {
            let rows = &room.messages;
            let i = rows
                .iter()
                .position(|r| r.remote.as_ref().unwrap().id == *id)?;
            let from = rows[i].origin(&room.timeline, i, style);
            Some(from + i64::from(rows[i].head(style)) - y)
        });
        room.timeline
            .scroll_by(moved.unwrap_or(-(anchor.below as i64)));
    }

    /// Opens channel `i` from elsewhere than its row in the rail. The field
    /// goes with the channel left, so nothing has the keyboard then.
    pub(super) fn go_to_channel(&mut self, i: usize) {
        let was = self.focus.focused.filter(|_| i == self.active);
        self.focus.focused = Some(Control::Channel(i));
        self.activate(Control::Channel(i));
        self.focus.focused = was;
    }
    pub(super) fn activate_live(&mut self) {
        // A draft with a time goes out later, as the web's composer sends it.
        // Nothing more goes while one waits for its answer.
        if matches!(self.focus.focused, Some(Control::Input | Control::Send))
            && (self.channel_later_at().is_some() || self.channel_sending_later(self.active))
        {
            return self.schedule_channel_draft();
        }
        let l = self.live.as_mut().unwrap();
        let room = &mut self.rooms[self.active];
        match self.focus.focused {
            Some(Control::Channel(i)) if i != self.active => {
                l.reading.leave();
                room.messages = Vec::new();
                room.timeline.refill(&[]);
                self.typing.clear();
                self.gifs.close();
                self.active = i;
                l.older = false;
                l.notice.clear();
                self.action = Some(Action::Select(i));
            }
            Some(Control::Input | Control::Send)
                if l.pending[self.active].is_none()
                    && (!room.draft.body.trim().is_empty() || self.chips.any(self.active)) =>
            {
                room.refusal.clear();
                // Files alone go without words: the web fences only typed code.
                let content = room.draft.content();
                // The files go with a post or a reply once all are up, as
                // the web's send waits.
                let files = match self.chips.ready(self.active) {
                    Some(ready) if !ready.is_empty() => Some(ready),
                    Some(_) => None,
                    // The send button stands back, and says what it waits
                    // for.
                    None => return self.relayout(),
                };
                if files.is_none() && room.draft.body.trim().is_empty() {
                    return;
                }
                if let Some(why) = Draft::refused(&content) {
                    return self.refuse(self.active, why);
                }
                // The words as typed, so the answer can take exactly them.
                l.pending[self.active] = Some(room.draft.body.clone());
                self.action = Some(match (&room.mode, files) {
                    (mode, Some(files)) => {
                        let (chips, ids) = files.into_iter().unzip();
                        self.chips.send(self.active, chips);
                        Action::Files {
                            room: self.active,
                            reply: mode.as_ref().map(|Mode::Reply(id, _)| id.clone()),
                            content,
                            files: ids,
                        }
                    }
                    (Some(Mode::Reply(id, _)), None) => {
                        Action::Reply(self.active, id.clone(), content)
                    }
                    _ => Action::Send(self.active, content),
                });
                self.focus.focused = Some(Control::Input);
            }
            _ => {}
        }
    }
}

/// `formatFull`: the day, the year and the minute `at` came, here.
pub(super) fn full_stamp(at: &str) -> String {
    let local = stellarr_client::chat_ops::agenda::clock::stamp(at);
    localized_stamp(&local).unwrap_or(local)
}

/// What the web says about a message, or a GIF, that did not go.
pub(super) fn unsent(gif: bool) -> &'static str {
    if gif {
        web!("gif.sendFailed")
    } else {
        web!("composer.sendFailed")
    }
}

pub(super) fn localized_stamp(local: &str) -> Option<String> {
    let year = local.get(..4)?.parse::<i32>().ok()?;
    let month = local.get(5..7)?.parse::<usize>().ok()?;
    let day = local.get(8..10)?.parse::<u8>().ok()?;
    let time = local.get(11..16)?;
    if !(1..=12).contains(&month) {
        return None;
    }
    let months = match language::current() {
        language::Locale::En => [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ],
        language::Locale::De => return Some(format!("{day:02}.{month:02}.{year}, {time}")),
        language::Locale::Pl => [
            "sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru",
        ],
    };
    Some(format!("{day} {} {year}, {time}", months[month - 1]))
}

#[test]
fn prepending_history_moves_the_day_heading_without_changing_message_layout() {
    let mut scene =
        ChatScene::connected(1280, 800, "Klub".into(), "Ja".into(), vec!["ogólny".into()]);
    let row = Message {
        raw: None,
        id: "b",
        name: "Ada",
        author_id: "ada",
        created_at: "2026-01-03 14:01",
        content: "Cześć",
        reply: None,
        likes: 0,
        liked: false,
        own: false,
        edited: false,
    };
    scene.snapshot(0, [row], false);
    let height = scene.room().timeline.tall(0);
    let previous = Message {
        id: "a",
        created_at: "2026-01-03 13:15",
        ..row
    };
    let tomorrow = Message {
        id: "c",
        created_at: "2026-01-04 10:00",
        ..row
    };
    scene.snapshot(0, [previous, row, tomorrow], false);
    let room = scene.room();
    let day = Tall::px(reading::DAY_LINE).grown_parts(reading::DAY_REST);
    assert_eq!(room.timeline.tall(1) + day, height);
    assert_eq!(room.timeline.tall(2), height);
    assert_eq!(room.messages[1].stamp(), "3 sty 2026, 14:01");
    scene.snapshot(0, [row], false);
    assert_eq!(scene.room().timeline.tall(0), height);
}

#[test]
fn first_live_append_fits_after_loading_a_page() {
    let ids = (0..=1000).map(|i| i.to_string()).collect::<Vec<_>>();
    let rows = ids
        .iter()
        .map(|id| Message {
            raw: None,
            id,
            name: "Ada",
            author_id: "a",
            created_at: "2026-03-08 10:30",
            content: "Hello",
            edited: false,
            own: false,
            reply: None,
            likes: 0,
            liked: false,
        })
        .collect::<Vec<_>>();
    for n in [50, 1000] {
        let mut scene =
            ChatScene::connected(800, 600, "Club".into(), "Me".into(), vec!["room".into()]);
        let initial = scene.room().messages.capacity();
        scene.snapshot(0, [], true);
        assert_eq!(scene.room().messages.capacity(), initial);
        scene.snapshot(0, rows[..n].iter().copied(), true);
        let capacity = scene.room().messages.capacity();
        let base = scene.room().messages.as_ptr();
        assert!(capacity > n);
        for end in [n, n + 1] {
            scene.snapshot(0, rows[..end].iter().copied(), true);
            let messages = &scene.room().messages;
            assert_eq!(messages.len(), end);
            assert_eq!(messages.capacity(), capacity);
            assert_eq!(messages.as_ptr(), base);
        }
    }
}

#[test]
fn drawing_formats_only_visible_headers_and_preserves_day_grouping() {
    let mut scene = ChatScene::connected(800, 600, "Club".into(), "Me".into(), vec!["room".into()]);
    let ids = (0..100).map(|i| i.to_string()).collect::<Vec<_>>();
    scene.snapshot(
        0,
        ids.iter().map(|id| Message {
            raw: None,
            id,
            name: "Ada",
            author_id: id,
            created_at: "2026-03-08 10:30",
            content: "Hello",
            edited: false,
            own: false,
            reply: None,
            likes: 0,
            liked: false,
        }),
        false,
    );
    let cached = |r: &Row| r.remote.as_ref().unwrap().stamp.get().is_some();
    assert!(scene.room().messages.iter().all(|m| !cached(m)));
    let mut recorder = Surface::recorder(800, 600);
    scene.draw(&mut recorder);
    let room = scene.room();
    assert!(!cached(&room.messages[0]));
    assert!(cached(&room.messages[99]));
    assert!(room.messages[0].remote.as_ref().unwrap().day_start);
    assert!(!room.messages[99].remote.as_ref().unwrap().day_start);
    scene.scroll_by(i64::MIN);
    recorder.reset();
    scene.draw(&mut recorder);
    assert!(cached(&scene.room().messages[0]));
}

#[test]
fn projection_can_change_text_without_replacing_the_wire_message() {
    let mut scene = ChatScene::connected(800, 600, "Club".into(), "Me".into(), vec!["room".into()]);
    let mut wire = stellarr_client::Message {
        content: "Original".into(),
        ..Default::default()
    };
    wire.author.display_name = "Ada".into();
    let raw = std::sync::Arc::new(wire);
    let original = Message {
        raw: Some(&raw),
        id: "m",
        name: &raw.author.display_name,
        author_id: "u",
        created_at: "2026-03-08 10:30",
        content: &raw.content,
        edited: false,
        own: false,
        reply: None,
        likes: 0,
        liked: false,
    };
    let long = "**Projected** ".repeat(120);
    scene.snapshot(0, [original], false);
    let height = scene.room().timeline.height(0);
    scene.snapshot(
        0,
        [Message {
            own: true,
            liked: true,
            ..original
        }],
        false,
    );
    let row = &scene.room().messages[0];
    assert!(row.own() && row.liked);
    scene.snapshot(
        0,
        [Message {
            name: "Projection",
            ..original
        }],
        false,
    );
    assert_eq!(scene.room().messages[0].name(), "Projection");
    scene.snapshot(0, [original], false);
    assert_eq!(scene.room().messages[0].name(), "Ada");
    scene.snapshot(
        0,
        [Message {
            content: &long,
            ..original
        }],
        false,
    );
    let row = &scene.room().messages[0];
    assert_eq!(row.body, long);
    assert_eq!(row.name(), "Ada");
    assert!(row.rich.is_some());
    assert!(scene.room().timeline.height(0) > height);
    scene.snapshot(0, [original], false);
    let row = &scene.room().messages[0];
    assert_eq!(row.body, "Original");
    assert!(row.rich.is_none());
    assert_eq!(row.name(), "Ada");
    assert_eq!(scene.room().timeline.height(0), height);
}
