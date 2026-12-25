//! Server order is separate from stable transcript, draft and voice indices.
mod drag;
mod menu;
mod moves;
mod paint;
pub(crate) mod slots;
use super::*;
use drag::Lift;
pub(super) use menu::ChannelMenu;
pub(super) use moves::Move;
pub(crate) use paint::dashed;
pub(super) use paint::{LIFTED, Look, Seat, Settle};
use std::sync::Arc;
use stellarr_client::{
    Channel as RoomInfo,
    chat_ops::admin::{self, order::Layout},
};

pub(super) struct Navigation {
    groups: Vec<Section>,
    layout: Arc<Layout>,
    drag: Option<drag::Drag>,
    /// The channels listed before some were withheld, while they are.
    withheld: Option<Vec<usize>>,
}
struct Section {
    title: String,
    key: SectionKey,
    rows: Vec<(Control, usize)>,
}
#[derive(Clone, PartialEq, Eq, Hash)]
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
    /// What the `i`th group is known by, wherever it stands.
    pub(super) fn key(&self, i: usize) -> Option<&str> {
        Some(match &self.groups.get(i)?.key {
            SectionKey::Text => "text",
            SectionKey::Voice => "voice",
            SectionKey::Section(id) => id,
        })
    }
}
impl ChatScene {
    pub fn active_server(&self) -> usize {
        self.shell.server
    }
    /// The channels and categories the rail stands on.
    pub(crate) fn rail_layout(&self) -> Option<&Layout> {
        self.shell.navigation.as_ref().map(|n| &*n.layout)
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
        let place = |i: usize| {
            let id = old_ids.get(i)?;
            ids.iter().position(|v| v == id)
        };
        self.chips.adopt(old.chips, place);
        self.given.adopt(old.given, place);
        for (mut room, id) in old.rooms.into_iter().zip(old_ids) {
            if let Some(i) = ids.iter().position(|v| v == id)
                && let Some(new) = self.rooms.get_mut(i)
            {
                room.cancel();
                new.draft = room.draft;
                new.send_at = room.send_at;
            }
        }
        self.relayout();
    }

    /// The server's channels in its order.
    pub fn navigation(&mut self, layout: Arc<Layout>, ids: &[String]) {
        let nav = self.shell.navigation.as_ref();
        // What the rail shows already is left as it stands.
        let same = nav.is_some_and(|nav| nav.withheld.is_none() && nav.layout == layout);
        let withheld = nav.is_some_and(|nav| nav.withheld.is_some());
        if withheld || !same && !self.moved_past(&layout) {
            self.arrange(layout, ids, false);
        }
    }
    /// Shows only the rooms of `layout` while the server cannot say what the
    /// viewer sees now. What was written or is being sent in the others
    /// stays. So does the call's room: the server itself takes out whoever
    /// may not sit there.
    pub fn withhold(&mut self, mut layout: Arc<Layout>, ids: &[String]) {
        let call = self.voice.as_ref().and_then(|v| v.rooms.get(v.current?));
        if let Some(call) = call
            && let Some(nav) = &self.shell.navigation
            && let Some(room) = nav.layout.rooms.iter().find(|r| r.id == call.id)
            && !layout.rooms.contains(room)
        {
            Arc::make_mut(&mut layout).rooms.push(room.clone());
        }
        self.arrange(layout, ids, true);
    }
    fn arrange(&mut self, layout: Arc<Layout>, ids: &[String], withhold: bool) {
        self.shell.access_scope = crate::accessibility::fresh_scope();
        // Rooms listed before and missing now were deleted or hidden.
        let (mut listed, mut withheld) = (vec![], None);
        if let Some(nav) = &mut self.shell.navigation {
            listed.clone_from(&self.shell.order);
            withheld = nav.withheld.take();
            if withhold {
                withheld.get_or_insert_with(|| listed.clone());
            } else if let Some(all) = withheld.take() {
                listed = all;
            }
        }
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
                Occupant(..) => None,
                other => Some(other),
            };
            self.focus.focused = self.focus.focused.and_then(remap);
        }
        let offset = self.shell.rail_y;
        // The same channels in the same order leave a drag be.
        let old = self.shell.navigation.take();
        let drag = old.filter(|old| old.layout == layout).and_then(|n| n.drag);
        self.shell.navigation = Some(Navigation {
            groups,
            layout,
            drag,
            withheld,
        });
        self.channel_order(order, voice);
        self.retain_threads();
        let lost: Vec<_> = listed
            .into_iter()
            .filter(|i| !self.shell.order.contains(i))
            .collect();
        self.forget_lost_rooms(&lost, withhold);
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
    /// in the rail. A message on its way from a withheld room stays.
    fn forget_lost_rooms(&mut self, lost: &[usize], withheld: bool) {
        for &i in lost {
            if let Some(room) = self.rooms.get_mut(i) {
                room.messages = Vec::new();
                room.timeline.refill(&[]);
                room.cancel();
                room.refusal.clear();
            }
            if !withheld {
                self.outgoing.forget(i);
                if let Some(pending) = self.live.as_mut().and_then(|l| l.pending.get_mut(i)) {
                    *pending = None;
                }
            }
            if let Some(n) = self.shell.unread.get_mut(i) {
                *n = 0;
            }
        }
        if !lost.contains(&self.active) {
            return;
        }
        self.typing.clear();
        self.gifs.close();
        self.close_tools_of_lost_room();
        let Some(&next) = self.shell.order.first() else {
            self.relayout();
            return;
        };
        if let Some(l) = &mut self.live {
            l.reading.leave();
            l.older = false;
            l.notice.clear();
        }
        self.move_sheet_off_lost_room(self.active, next);
        self.active = next;
        if matches!(self.focus.focused, Some(Channel(i)) if lost.contains(&i)) {
            self.focus.focused = None;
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
    pub(crate) fn rail_topic(&self, c: Control) -> Option<&str> {
        let nav = self.shell.navigation.as_ref()?;
        nav.room(c).map(|j| nav.layout.rooms[j].topic.as_str())
    }
    pub(in crate::shell) fn rail_room_id(&self, c: Control) -> Option<&str> {
        let nav = self.shell.navigation.as_ref()?;
        nav.room(c).map(|j| nav.layout.rooms[j].id.as_str())
    }
    /// Whether you can carry someone to another voice channel: yourself, and
    /// as staff anyone who isn't on the way already.
    pub(in crate::shell) fn occupant_movable(&self, user: &str) -> bool {
        user == self.shell.me_id
            || self.suggestions.allowed("moderateMembers") && !self.person_moving(user)
    }
    /// Someone in the rail the pointer can pick up.
    pub(crate) fn carriable(&self, c: Control) -> bool {
        let Occupant(i, n) = c else { return false };
        let calls = self
            .voice
            .as_ref()
            .filter(|_| self.shell.navigation.is_some());
        let seat = calls.and_then(|v| v.members.get(&v.rooms.get(i)?.id)?.get(n));
        seat.is_some_and(|m| self.occupant_movable(&m.user_id))
    }
    /// Account mutes for the rail's bell marks.
    pub fn muted_channels<'a>(&mut self, ids: impl IntoIterator<Item = &'a String>) {
        self.shell.muted = ids.into_iter().cloned().collect();
    }
    /// The muted text channels of this server in the order it lists them,
    /// each with the section it stands in, and how many muted ids belong to
    /// none of its channels: on other servers, or since deleted.
    pub(crate) fn muted_here(&self) -> (Vec<(&admin::Room, Option<&str>)>, usize) {
        let muted = &self.shell.muted;
        let Some(nav) = &self.shell.navigation else {
            return (vec![], muted.len());
        };
        let rooms = || nav.layout.rooms.iter().filter(|r| muted.contains(&r.id));
        let here = rooms().filter(|r| r.kind != "voice");
        (
            here.map(|r| (r, self.section_name(r))).collect(),
            muted.len() - rooms().count(),
        )
    }
    /// The section a channel stands in.
    pub(crate) fn section_name(&self, room: &admin::Room) -> Option<&str> {
        let nav = self.shell.navigation.as_ref()?;
        let id = room.section_id.as_ref()?;
        let section = nav.layout.sections.iter().find(|s| s.id == *id)?;
        Some(section.name.as_str())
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
        self.walk_rail(nav, &mut self.at_rest(nav), &mut |spot| {
            if let paint::Spot::Row(c, r) = spot {
                visit(c, r)
            }
        })
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod real;
#[cfg(test)]
mod tests;
