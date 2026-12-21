//! Server order is separate from stable transcript, draft and voice indices.
mod drag;
mod menu;
use super::*;
pub(super) use menu::ChannelMenu;
use std::sync::Arc;
use stellarr_client::{Channel as RoomInfo, chat_ops::admin::order::Layout};

pub(super) struct Navigation {
    groups: Vec<Section>,
    layout: Arc<Layout>,
    drag: Option<drag::Drag>,
}
struct Section {
    title: String,
    key: SectionKey,
    rows: Vec<(Control, usize)>,
}
#[derive(Clone, PartialEq)]
enum SectionKey {
    Text,
    Voice,
    Section(String),
}
impl Navigation {
    pub(super) fn title(&self, i: usize) -> &str {
        self.groups.get(i).map_or("", |s| match s.key {
            SectionKey::Text => web!("shell.textChannels"),
            SectionKey::Voice => web!("shell.voiceChannels"),
            SectionKey::Section(_) => &s.title,
        })
    }
}
impl ChatScene {
    pub fn active_server(&self) -> usize {
        self.shell.server
    }
    pub fn rename_server(&mut self, i: usize, name: String) {
        if let Some(label) = self.shell.servers.get_mut(i) {
            label.clone_from(&name);
            if i == self.shell.server
                && let Some(live) = &mut self.live
            {
                live.server = name;
            }
        }
    }

    /// The caller verifies the account and server before handing over the
    /// previous scene. Never reattach a draft by its old list position.
    pub fn restore_drafts(&mut self, old: Self, old_ids: &[String], ids: &[String]) {
        self.threads.restore(old.threads, old_ids, ids);
        for ((i, root), at) in old.timing.threads {
            if let Some(id) = old_ids.get(i)
                && let Some(j) = ids.iter().position(|v| v == id)
            {
                self.timing.threads.insert((j, root), at);
            }
        }
        self.chips.adopt(old.chips, |i| {
            let id = old_ids.get(i)?;
            ids.iter().position(|v| v == id)
        });
        for (mut room, id) in old.rooms.into_iter().zip(old_ids) {
            if let Some(i) = ids.iter().position(|v| v == id)
                && let Some(new) = self.rooms.get_mut(i)
            {
                room.cancel();
                new.draft = room.draft;
                new.code = room.code;
                new.send_at = room.send_at;
            }
        }
        self.relayout();
    }

    pub fn navigation(&mut self, layout: Arc<Layout>, ids: &[String]) {
        self.shell.access_scope = crate::accessibility::fresh_scope();
        // Rooms listed before and missing now were deleted or hidden.
        let listed = if self.shell.navigation.is_some() {
            self.shell.order.clone()
        } else {
            vec![]
        };
        self.recheck_sheet_scope(&layout);
        let mut groups = vec![
            Section {
                key: SectionKey::Text,
                title: String::new(),
                rows: vec![],
            },
            Section {
                key: SectionKey::Voice,
                title: String::new(),
                rows: vec![],
            },
        ];
        groups.extend(layout.sections.iter().map(|s| Section {
            key: SectionKey::Section(s.id.clone()),
            title: s.name.clone(),
            rows: vec![],
        }));
        let mut voice = Vec::new();
        let mut order = Vec::new();
        for kind in ["text", "voice"] {
            for (index, room) in layout
                .rooms
                .iter()
                .enumerate()
                .filter(|(_, r)| r.kind == kind)
            {
                let section = layout
                    .sections
                    .iter()
                    .position(|s| Some(&s.id) == room.section_id.as_ref());
                let group = &mut groups[section.map_or(usize::from(kind == "voice"), |i| i + 2)];
                if kind == "voice" {
                    group.rows.push((Voice(voice.len()), index));
                    voice.push(RoomInfo {
                        id: room.id.clone(),
                        name: room.name.clone(),
                    });
                } else if let Some(i) = ids.iter().position(|id| *id == room.id) {
                    if self.live.as_ref().and_then(|l| l.names.get(i)) != Some(&room.name)
                        || self.shell.channels.get(i).map(|d| &d.0) != Some(&room.topic)
                    {
                        self.update_text_channel(i, room.name.clone(), room.topic.clone());
                    }
                    order.push((i, section.map(|_| group.title.clone()).unwrap_or_default()));
                    group.rows.push((Channel(i), index));
                }
            }
        }
        if !layout.sections.is_empty() {
            groups.retain(|g| !g.rows.is_empty() || matches!(g.key, SectionKey::Section(_)));
        }
        let mut folded = Vec::new();
        if let Some(old) = &self.shell.navigation {
            for &i in &self.shell.collapsed {
                if let Some(old) = old.groups.get(i)
                    && let Some(j) = groups.iter().position(|g| g.key == old.key)
                {
                    folded.push(j);
                }
            }
        }
        // A server snapshot can assign every ordinal to a different item.
        // Match focused handles by ID and fall back to a collapsed caption.
        if let Some(old) = &self.shell.navigation {
            let remap = |c| match c {
                Group(i) => {
                    let key = &old.groups.get(i)?.key;
                    groups.iter().position(|g| &g.key == key).map(Group)
                }
                Channel(_) | Voice(_) => {
                    let id = &old.layout.rooms[old.room(c)?].id;
                    groups.iter().enumerate().find_map(|(i, g)| {
                        let &(row, _) = g.rows.iter().find(|(_, j)| layout.rooms[*j].id == *id)?;
                        Some(if folded.contains(&i) { Group(i) } else { row })
                    })
                }
                Occupant(..) | Level(_) => None,
                other => Some(other),
            };
            self.focus.focused = self.focus.focused.and_then(remap);
        }
        let offset = self.shell.rail_y;
        self.shell.navigation = Some(Navigation {
            groups,
            layout,
            drag: None,
        });
        self.channel_order(order, voice);
        self.retain_threads();
        let lost: Vec<_> = listed
            .into_iter()
            .filter(|i| !self.shell.order.contains(i))
            .collect();
        self.forget_lost_rooms(&lost);
        self.shell.collapsed = folded;
        self.shell.rail_y =
            offset.min((self.nav(|_, _| {}) - self.geometry.rail.height as i32).max(0));
        if let Some(c @ (Channel(_) | Voice(_) | Group(_))) = self.focus.focused {
            self.reveal_rail(c);
        }
        self.close_stale_channel_menu();
        self.refresh();
    }
    /// Rooms the viewer can no longer read leave the scene in place, so a
    /// call, open dialogs and every draft stay: their rows and unsent
    /// messages go. What was written in them waits for the room to come
    /// back, as on the web. Losing the open room moves to the first one left
    /// in the rail.
    fn forget_lost_rooms(&mut self, lost: &[usize]) {
        let height = self.geometry.viewport.height;
        for &i in lost {
            if let Some(room) = self.rooms.get_mut(i) {
                room.messages = Vec::new();
                room.timeline = Timeline::new(&[], height);
                room.cancel();
            }
            if let Some(l) = &mut self.live
                && let Some(pending) = l.pending.get_mut(i)
            {
                *pending = None;
            }
            if let Some(n) = self.shell.unread.get_mut(i) {
                *n = 0;
            }
        }
        if !lost.contains(&self.active) {
            return;
        }
        let Some(&next) = self.shell.order.first() else {
            return;
        };
        if let Some(l) = &mut self.live {
            l.reading.leave();
            l.older = false;
            l.notice.clear();
            l.status = "Synchronizacja…".into();
        }
        self.typing.clear();
        self.gifs.close();
        self.close_tools_of_lost_room();
        self.move_sheet_off_lost_room(self.active, next);
        self.active = next;
        if matches!(self.focus.focused, Some(Channel(i)) if lost.contains(&i)) {
            self.focus.focused = Some(Input);
        }
        self.shell.reselect = true;
        self.relayout();
    }
    /// The layout room behind a channel or voice row.
    pub(in crate::shell) fn rail_room(
        &self,
        c: Control,
    ) -> Option<stellarr_client::chat_ops::admin::Room> {
        let nav = self.shell.navigation.as_ref()?;
        nav.room(c).map(|j| nav.layout.rooms[j].clone())
    }
    pub(in crate::shell) fn rail_room_id(&self, c: Control) -> Option<&str> {
        let nav = self.shell.navigation.as_ref()?;
        nav.room(c).map(|j| nav.layout.rooms[j].id.as_str())
    }
    pub(in crate::shell) fn occupant_movable(&self, user: &str) -> bool {
        user == self.shell.me_id || self.suggestions.allowed("moderateMembers")
    }
    /// Account mutes for the rail's bell marks.
    pub fn muted_channels<'a>(&mut self, ids: impl IntoIterator<Item = &'a String>) {
        self.shell.muted = ids.into_iter().cloned().collect();
    }

    pub(crate) fn empty_section(&self, i: usize) -> bool {
        !self.shell.collapsed.contains(&i)
            && self
                .shell
                .navigation
                .as_ref()
                .and_then(|nav| nav.groups.get(i))
                .is_some_and(|g| g.rows.is_empty() && matches!(g.key, SectionKey::Section(_)))
    }

    pub(crate) fn section_heading(&self, i: usize) -> bool {
        self.shell
            .navigation
            .as_ref()
            .and_then(|nav| nav.groups.get(i))
            .is_some_and(|g| matches!(g.key, SectionKey::Section(_)))
    }

    /// The kind a loose group's plus creates; none for a section, whose
    /// button is its gear.
    pub(crate) fn loose_kind(&self, i: usize) -> Option<&'static str> {
        match self.shell.navigation.as_ref()?.groups.get(i)?.key {
            SectionKey::Text => Some("text"),
            SectionKey::Voice => Some("voice"),
            SectionKey::Section(_) => None,
        }
    }

    pub(crate) fn create_in_header(&self) -> bool {
        self.suggestions.allowed("manageChannels") && self.section_heading(0)
    }

    /// A group heading's button: a section's gear opens its settings, the
    /// plus beside a loose caption names a new channel of that kind, as on
    /// the web.
    pub(super) fn rail_settings(&mut self, group: Option<usize>) {
        if !self.suggestions.allowed("manageChannels") {
            return;
        }
        let Some(nav) = &self.shell.navigation else {
            return;
        };
        let key = group.and_then(|i| nav.groups.get(i)).map(|g| g.key.clone());
        match key {
            Some(SectionKey::Section(id)) => self.open_section_settings(&id),
            Some(SectionKey::Voice) => self.open_channel_create("voice", None),
            Some(SectionKey::Text) | None => self.open_channel_create("text", None),
        };
    }

    pub(super) fn section_rows(
        &self,
        nav: &Navigation,
        mut visit: impl FnMut(Control, Rect),
    ) -> i32 {
        let r = self.geometry.rail;
        let row = |y, h| {
            Rect::new(
                r.x + 8,
                r.y + y - self.shell.rail_y,
                r.width.saturating_sub(16),
                h,
            )
        };
        let mut y = 12;
        let events = self.events_row(y, &mut visit);
        y += events;
        for (i, g) in nav.groups.iter().enumerate() {
            if i > 0 || matches!(g.key, SectionKey::Section(_)) {
                // The space under the events row runs into the caption's own.
                y += if i == 0 && events > 0 { 12 } else { 16 };
            }
            let empty = self.empty_section(i);
            visit(Group(i), row(y, if empty { 55 } else { 26 }));
            y += 26;
            if self.shell.collapsed.contains(&i) {
                continue;
            }
            if empty {
                y += 29;
            }
            for &(c, _) in &g.rows {
                if let Voice(n) = c {
                    y += self.voice_row(n, y, &mut visit);
                } else {
                    visit(c, row(y, 32));
                    if let Channel(i) = c {
                        if let Some(r) = self.thread_toggle(i, row(y, 32)) {
                            visit(ThreadList(i), r);
                        }
                        y += 32;
                        let shown = self.listed_threads(i);
                        for n in 0..shown {
                            let at = threads_height(n);
                            let r = row(y + at as i32, threads_height(n + 1) - at);
                            visit(ThreadRow(i, n), r);
                        }
                        y += threads_height(shown) as i32;
                    } else {
                        y += 32
                    }
                }
            }
        }
        y + 12
    }
}

#[cfg(test)]
mod tests;
