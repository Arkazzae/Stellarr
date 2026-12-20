use super::*;

/// Borrowed, oldest-first server row. The UI only copies new and changed rows.
#[derive(Clone, Copy)]
pub struct Message<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub created_at: &'a str,
    pub content: &'a str,
    pub edited: bool,
}
pub(super) struct Meta {
    id: String,
    pub name: String,
    pub initials: String,
    pub edited: bool,
}
impl Row {
    fn update(&mut self, msg: Message<'_>, column: u32) -> Option<u32> {
        let meta = self.remote.as_mut()?;
        if meta.name != msg.name {
            meta.name = msg.name.into();
            meta.initials = msg.name.chars().take(1).collect();
        }
        meta.edited = msg.edited;
        if self.body == msg.content {
            return None;
        }
        self.body = msg.content.into();
        Some(self.height(column))
    }
}
impl From<Message<'_>> for Row {
    fn from(m: Message<'_>) -> Self {
        let time = match (m.created_at.get(..10), m.created_at.get(11..16)) {
            (Some(day), Some(clock)) => format!("{day}  {clock}"),
            _ => m.created_at.into(),
        };
        Self {
            remote: Some(Box::new(Meta {
                id: m.id.into(),
                name: m.name.into(),
                initials: m.name.chars().take(1).collect(),
                edited: m.edited,
            })),
            author: m.name.bytes().fold(0usize, |a, b| a.wrapping_add(b.into())) % PEOPLE.len(),
            time,
            body: m.content.into(),
            likes: None,
        }
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Select(usize),
    Older(usize),
    Logout,
    Send(usize, String),
}
struct Anchor {
    id: String,
    clip: u64,
    next: Option<String>,
}
pub(super) struct Session {
    pub server: String,
    pub me: String,
    pub names: Vec<String>,
    pub status: String,
    pub notice: String,
    pub start: usize,
    pub older: bool,
    pub pending: Vec<Option<String>>,
    action: Option<Action>,
    anchors: Vec<Option<Anchor>>,
}
impl ChatScene {
    /// Caller supplies the worker's nonempty channel list, in selection order.
    pub fn connected(w: u32, h: u32, server: String, me: String, names: Vec<String>) -> Self {
        let count = names.len();
        assert_ne!(count, 0);
        let mut scene = Self::new(w, h, 0);
        scene.rooms = (0..count)
            .map(|_| Room {
                messages: Vec::new(),
                timeline: Timeline::new(&[], 0),
                draft: Draft::default(),
            })
            .collect();
        scene.active = 0;
        scene.live = Some(Session {
            me,
            server,
            names,
            start: 0,
            older: false,
            status: "Łączenie…".into(),
            notice: String::new(),
            pending: vec![None; count],
            action: None,
            anchors: (0..count).map(|_| None).collect(),
        });
        scene.focus.focused = Some(Control::Input);
        scene.resize(w, h);
        scene
    }

    pub fn take_action(&mut self) -> Option<Action> {
        self.live.as_mut()?.action.take()
    }
    pub fn status(&mut self, status: &str) {
        if let Some(l) = &mut self.live {
            l.status = status.into()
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
        if let Some(msg) = error {
            l.notice = msg.into();
            return;
        }
        let room = &mut self.rooms[index];
        if room.draft.body == content {
            room.draft = Draft::default();
        }
        room.timeline.scroll_to_end();
    }
    fn anchor(room: &Room, viewport: u32) -> Option<Anchor> {
        let t = &room.timeline;
        if t.row_y(t.len()) <= i64::from(viewport) {
            return None;
        }
        let first = t.visible().start;
        let id = |i: usize| Some(room.messages.get(i)?.remote.as_ref()?.id.clone());
        Some(Anchor {
            id: id(first)?,
            clip: t.row_y(first).unsigned_abs(),
            next: id(first + 1),
        })
    }
    /// Inactive histories live only in the worker cache. Retain their draft and
    /// scroll anchor without duplicating all channels' message bodies here.
    pub fn snapshot<'a>(
        &mut self,
        index: usize,
        rows: impl IntoIterator<Item = Message<'a>>,
        older: bool,
    ) {
        if self.active != index {
            return;
        }
        let Some(l) = &mut self.live else { return };
        l.older = older;
        let column = self.geometry.column();
        let viewport = self.geometry.viewport.height;
        let room = &mut self.rooms[index];
        let mut rows = rows.into_iter().peekable();
        let mut i = 0;
        // A live append or edit needs no index rebuild or history allocation.
        while i < room.messages.len()
            && rows
                .peek()
                .is_some_and(|m| room.messages[i].remote.as_ref().unwrap().id == m.id)
        {
            if let Some(height) = room.messages[i].update(rows.next().unwrap(), column) {
                room.timeline.set_height(i, height);
            }
            i += 1;
        }
        let anchor = l.anchors[index].take();
        if i == room.messages.len() {
            for m in rows {
                let row = Row::from(m);
                room.timeline.append(&[row.height(column)]);
                room.messages.push(row);
            }
            if anchor.is_none() {
                return;
            }
        } else {
            // Prepend, eviction or deletion. Reuse measured heights by ID.
            let keep = Self::anchor(room, viewport);
            let mut heights: Vec<_> = (0..i).map(|j| room.timeline.height(j)).collect();
            let mut prior: std::collections::HashMap<_, _> = room
                .messages
                .drain(i..)
                .enumerate()
                .map(|(j, mut row)| {
                    let id = std::mem::take(&mut row.remote.as_mut().unwrap().id);
                    (id, (row, room.timeline.height(i + j)))
                })
                .collect();
            for m in rows {
                let (row, height) = if let Some((id, (mut row, height))) = prior.remove_entry(m.id)
                {
                    row.remote.as_mut().unwrap().id = id;
                    let h = row.update(m, column).unwrap_or(height);
                    (row, h)
                } else {
                    let row = Row::from(m);
                    let h = row.height(column);
                    (row, h)
                };
                room.messages.push(row);
                heights.push(height);
            }
            room.timeline = Timeline::new(&heights, viewport);
            Self::restore_anchor(room, keep);
            return;
        }
        Self::restore_anchor(room, anchor);
    }
    fn restore_anchor(room: &mut Room, anchor: Option<Anchor>) {
        let Some(anchor) = anchor else { return };
        let index = |id: &str| {
            room.messages
                .iter()
                .position(|row| row.remote.as_ref().unwrap().id == id)
        };
        let t = &mut room.timeline;
        // If a remote deletion removed the top row, align the next one.
        let row = index(&anchor.id)
            .map(|i| (i, anchor.clip))
            .or_else(|| Some((index(anchor.next.as_deref()?)?, 0)));
        let y = row.map_or(0, |(i, clip)| {
            t.offset().saturating_add_signed(t.row_y(i)) + clip.min(u64::from(t.height(i) - 1))
        });
        t.scroll_to(y);
    }

    pub(super) fn controls(&self) -> Layout<Control, 10> {
        let g = &self.geometry;
        let x = g.viewport.x;
        let w = x + g.viewport.width as i32;
        let mut list = Layout(std::array::from_fn(|i| match i {
            0..4 => (Control::Channel(i), g.channels[i]),
            4 => (Control::Input, g.field),
            5 => (Control::Send, g.send),
            _ => (Control::Logout, Rect::default()),
        }));
        if let Some(l) = &self.live {
            for (i, entry) in list.0[..4].iter_mut().enumerate() {
                entry.0 = Control::Channel(l.start + i);
                if l.start + i >= l.names.len() {
                    entry.1 = Rect::default();
                }
            }
            let y = if x == 0 { 96 } else { 310 };
            if l.start > 0 {
                list.0[6] = (Control::Previous, Rect::new(12, y, 52, 30))
            }
            if l.start + 4 < l.names.len() {
                list.0[7] = (Control::Next, Rect::new(70, y, 52, 30))
            }
            if l.older {
                list.0[8] = (Control::Older, Rect::new(w - 184, 10, 90, 32))
            }
            list.0[9] = (Control::Logout, Rect::new(w - 88, 10, 76, 32));
        }
        list
    }
    pub(super) fn activate_live(&mut self) {
        let l = self.live.as_mut().unwrap();
        let room = &mut self.rooms[self.active];
        let height = self.geometry.viewport.height;
        match self.focus.focused {
            Some(Control::Next | Control::Previous) => {
                if self.focus.focused == Some(Control::Next) {
                    l.start += 4;
                } else {
                    l.start -= 4;
                }
                self.focus.focused = Some(Control::Channel(l.start));
            }
            Some(Control::Channel(i)) if i != self.active => {
                l.anchors[self.active] = Self::anchor(room, height);
                room.messages = Vec::new();
                room.timeline = Timeline::new(&[], height);
                self.active = i;
                l.older = false;
                l.notice.clear();
                l.status = "Synchronizacja…".into();
                l.action = Some(Action::Select(i));
                self.focus.focused = Some(Control::Input);
            }
            Some(Control::Older) if l.older => l.action = Some(Action::Older(self.active)),
            Some(Control::Logout) => l.action = Some(Action::Logout),
            Some(Control::Input | Control::Send)
                if l.pending[self.active].is_none() && !room.draft.body.trim().is_empty() =>
            {
                l.notice.clear();
                l.pending[self.active] = Some(room.draft.body.clone());
                l.action = Some(Action::Send(self.active, room.draft.body.clone()));
                self.focus.focused = Some(Control::Input);
            }
            _ => {}
        }
        self.focus.hovered = self.pointer.and_then(|(x, y)| self.controls().hit(x, y));
    }
}
