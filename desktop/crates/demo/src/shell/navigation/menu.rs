//! The web's channel menu: a right click or the menu key on a rail row. Its
//! items follow the current layout and permissions on every frame, and the
//! chosen one is checked again before it runs.
use super::*;
use crate::context_menu::{Entry, Part, Place};
use stellarr_client::chat_ops::admin::{
    Request,
    order::{Change, Target},
};

pub(in crate::shell) struct ChannelMenu {
    id: String,
    at: (i32, i32),
    /// The one lit entry, which the arrows and the pointer both move.
    pub(super) cursor: usize,
    /// How far entries that do not fit are scrolled up.
    scroll: i32,
    /// The entries as last shown. An entry runs only while it is unchanged.
    shown: Vec<Option<Item>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Read,
    Mute(bool),
    Invite,
    Move(usize),
    Unfile,
    Settings,
    Delete,
    CopyId,
}
impl Item {
    fn icon(self) -> &'static str {
        match self {
            Item::Read => "tick",
            Item::Mute(true) => "bell",
            Item::Mute(false) => "bellSlash",
            Item::Invite => "userAdd",
            Item::Move(_) => "folder",
            Item::Unfile => "x",
            Item::Settings => "gear",
            Item::Delete => "trash",
            Item::CopyId => "clipboard",
        }
    }
    fn entry(self, label: &str) -> Entry<'_> {
        Entry {
            icon: Some(self.icon()),
            label,
            danger: self == Item::Delete,
            ..Entry::default()
        }
    }
}

impl ChatScene {
    fn menu_room(&self) -> Option<(&Navigation, usize)> {
        let menu = self.shell.channel_menu.as_ref()?;
        let nav = self.shell.navigation.as_ref()?;
        let j = nav.layout.rooms.iter().position(|r| r.id == menu.id)?;
        Some((nav, j))
    }
    /// What the web calls the open menu: the kind of its channel and its name.
    pub(crate) fn channel_menu_name(&self) -> Option<String> {
        let (nav, j) = self.menu_room()?;
        let room = &nav.layout.rooms[j];
        let kind = if room.kind == "text" {
            web!("channel.channel")
        } else {
            web!("channel.voice")
        };
        Some(format!("{kind} {}", room.name))
    }
    /// The text channel index of a room, for its unread count.
    fn text_index(nav: &Navigation, j: usize) -> Option<usize> {
        nav.groups
            .iter()
            .flat_map(|g| &g.rows)
            .find_map(|&(c, k)| match c {
                Channel(i) if k == j => Some(i),
                _ => None,
            })
    }
    pub(crate) fn channel_entries(&self) -> Vec<Option<Item>> {
        let Some((nav, j)) = self.menu_room() else {
            return vec![];
        };
        let room = &nav.layout.rooms[j];
        let text = room.kind == "text";
        let manage = self.suggestions.allowed("manageChannels");
        let mut everyday = vec![];
        if text
            && Self::text_index(nav, j).is_some_and(|i| {
                i != self.active && self.shell.unread.get(i).is_some_and(|&n| n > 0)
            })
        {
            everyday.push(Item::Read);
        }
        if text {
            everyday.push(Item::Mute(self.shell.muted.contains(&room.id)));
        }
        if self.suggestions.allowed("manageServer") {
            everyday.push(Item::Invite);
        }
        let mut moves = vec![];
        if manage && !nav.layout.sections.is_empty() {
            for (k, section) in nav.layout.sections.iter().enumerate() {
                if room.section_id.as_ref() != Some(&section.id) {
                    moves.push(Item::Move(k));
                }
            }
            if room.section_id.is_some() {
                moves.push(Item::Unfile);
            }
        }
        let mut admin = vec![];
        if manage || text {
            admin.push(Item::Settings);
        }
        if manage {
            admin.push(Item::Delete);
        }
        let advanced = if self.shell.developer {
            vec![Item::CopyId]
        } else {
            vec![]
        };
        let mut entries = vec![];
        for group in [everyday, moves, admin, advanced] {
            if group.is_empty() {
                continue;
            }
            if !entries.is_empty() {
                entries.push(None);
            }
            entries.extend(group.into_iter().map(Some));
        }
        entries
    }
    pub(crate) fn channel_item_label(&self, item: Item) -> String {
        match item {
            Item::Read => web!("message.markRead").into(),
            Item::Mute(false) => web!("channel.muteNotifications").into(),
            Item::Mute(true) => web!("channel.unmuteNotifications").into(),
            Item::Invite => web!("common.inviteFriends").into(),
            Item::Move(k) => {
                let name = self
                    .shell
                    .navigation
                    .as_ref()
                    .and_then(|nav| nav.layout.sections.get(k))
                    .map_or("", |s| s.name.as_str());
                tr_fmt!(
                    "Przenieś do: {}",
                    "Move to: {}",
                    "Verschieben nach: {}",
                    name
                )
            }
            Item::Unfile => web!("section.removeFromSection").into(),
            Item::Settings => web!("voiceBar.channelSettings").into(),
            Item::Delete => web!("channel.delete").into(),
            Item::CopyId => web!("common.copyId").into(),
        }
    }
    /// Where the menu and its entries lie; `None` is a rule between groups.
    fn channel_menu_layout(&self) -> Option<(Place, Vec<Option<Item>>)> {
        let menu = self.shell.channel_menu.as_ref()?;
        let entries = self.channel_entries();
        let labels = entries.iter().flatten().map(|&item| {
            let label = self.channel_item_label(item);
            item.entry(&label).width()
        });
        let wide = labels.max()?;
        let parts = entries.iter().map(|e| match e {
            Some(_) => Part::Item,
            None => Part::Rule,
        });
        let g = &self.geometry;
        let place = Place::new((g.w, g.h), self.shell.coarse, menu.at, wide, parts);
        Some((place.scrolled(menu.scroll), entries))
    }
    pub(crate) fn channel_menu_controls(&self, mut visit: impl FnMut(Control, Rect)) {
        if let Some((place, entries)) = self.channel_menu_layout() {
            for (k, (r, e)) in place.rows.iter().zip(entries).enumerate() {
                if e.is_some()
                    && let Some(r) = r.intersection(place.card)
                {
                    visit(RailMenu(k as u8), r);
                }
            }
        }
    }
    /// The row a menu belongs to, for opening and for returning focus.
    fn menu_target(&self, c: Control) -> Option<Control> {
        match c {
            Channel(i) | ThreadList(i) | ChannelCog(i) => Some(Channel(i)),
            Voice(i) | VoiceCog(i) | VoiceMark(i) => Some(Voice(i)),
            _ => None,
        }
    }
    /// A participant under a voice room opens the member menu, as on the
    /// web; it has no channel items of its own.
    fn seat_menu(&mut self, i: usize, n: usize, keyboard: bool) -> bool {
        if !self.can_raise() {
            return false;
        }
        let Some(v) = &self.voice else { return false };
        let Some(id) = v
            .rooms
            .get(i)
            .and_then(|r| v.members.get(&r.id)?.get(n))
            .map(|m| m.user_id.clone())
        else {
            return false;
        };
        let Some((_, anchor)) = self
            .controls()
            .into_iter()
            .find(|(c, _)| *c == Occupant(i, n))
        else {
            return false;
        };
        if keyboard {
            self.pointer = None;
        }
        self.member_menu(&id, crate::roster::Origin::Seat, anchor)
    }
    fn open_channel_menu(&mut self, c: Control, at: (i32, i32), keyboard: bool) -> bool {
        let Some(nav) = &self.shell.navigation else {
            return false;
        };
        let Some(j) = nav.room(c) else { return false };
        self.shell.channel_menu = Some(ChannelMenu {
            id: nav.layout.rooms[j].id.clone(),
            at,
            cursor: 0,
            scroll: 0,
            shown: vec![],
        });
        let shown = self.channel_entries();
        if shown.is_empty() {
            self.shell.channel_menu = None;
            return false;
        }
        if let Some(m) = &mut self.shell.channel_menu {
            m.shown = shown;
        }
        if keyboard {
            self.pointer = None;
        }
        self.leave_page();
        true
    }
    pub(crate) fn close_channel_menu(&mut self) {
        let Some(menu) = self.shell.channel_menu.take() else {
            return;
        };
        if let Some(nav) = &self.shell.navigation
            && let Some(j) = nav.layout.rooms.iter().position(|r| r.id == menu.id)
            && let Some(&(c, _)) = nav
                .groups
                .iter()
                .flat_map(|g| &g.rows)
                .find(|(_, k)| *k == j)
            && matches!(self.focus.focused, Some(RailMenu(_)) | None)
        {
            self.focus.focused = Some(c);
        } else if matches!(self.focus.focused, Some(RailMenu(_))) {
            self.focus.focused = None;
        }
    }
    /// Closes a menu whose channel left the layout.
    pub(super) fn close_stale_channel_menu(&mut self) {
        if self.shell.channel_menu.is_some() && self.menu_room().is_none() {
            self.shell.channel_menu = None;
            if matches!(self.focus.focused, Some(RailMenu(_))) {
                self.focus.focused = None;
            }
        }
    }
    /// Right click and the menu key open the menu over rail rows. While it is
    /// open it takes the keyboard.
    pub(crate) fn channel_menu_event(&mut self, e: &Event) -> bool {
        if self.shell.channel_menu.is_none() {
            let target = match e {
                Event::Secondary => self.hit().and_then(|c| self.menu_target(c)),
                Event::Key(Key::Menu) => self.focus.focused.and_then(|c| self.menu_target(c)),
                _ => None,
            };
            let seat = match e {
                Event::Secondary => self.hit(),
                Event::Key(Key::Menu) => self.focus.focused,
                _ => None,
            };
            if let Some(Occupant(i, n)) = seat {
                return self.seat_menu(i, n, matches!(e, Event::Key(_)));
            }
            let Some(c) = target else { return false };
            let at = match e {
                Event::Secondary => self.pointer.unwrap_or_default(),
                _ => {
                    let r = self.controls().into_iter().find(|(row, _)| *row == c);
                    let row = self.rail_sizes().row as i32;
                    r.map_or((0, 0), |(_, r)| (r.x + 24, r.y + row))
                }
            };
            return self.open_channel_menu(c, at, matches!(e, Event::Key(_)));
        }
        let Some((place, entries)) = self.channel_menu_layout() else {
            self.close_channel_menu();
            return false;
        };
        let is_item = |k: usize| entries.get(k).copied().flatten().is_some();
        let inside = |p: Option<(i32, i32)>| p.is_some_and(|(x, y)| place.card.contains(x, y));
        let Some(m) = &mut self.shell.channel_menu else {
            return false;
        };
        if matches!(e, Event::Move(..) | Event::Key(Key::Up | Key::Down)) {
            m.shown.clone_from(&entries);
        }
        match e {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                let over = place.row_at(*x, *y).filter(|&k| is_item(k));
                m.cursor = over.unwrap_or(m.cursor);
                self.focus.hovered = over.map(|k| RailMenu(k as u8));
                true
            }
            Event::Scroll(by) if inside(self.pointer) => {
                m.scroll = place.after(*by as i32);
                true
            }
            Event::Down if inside(self.pointer) => {
                self.focus.press();
                self.note_press(self.focus.pressed);
                true
            }
            Event::Up if inside(self.pointer) => {
                if let Some(c) = self.focus.release() {
                    self.activate(c);
                }
                true
            }
            // A press beside it closes it and still lands.
            Event::Down | Event::Scroll(_) | Event::Blur => {
                self.close_channel_menu();
                false
            }
            Event::Secondary => {
                self.close_channel_menu();
                self.channel_menu_event(e);
                true
            }
            Event::Key(k @ (Key::Up | Key::Down)) => {
                let n = entries.len();
                let step = if *k == Key::Up { n - 1 } else { 1 };
                let mut next = (1..=n).map(|i| (m.cursor + i * step) % n);
                m.cursor = next.find(|&k| is_item(k)).unwrap_or(0);
                m.scroll = place.showing(m.cursor);
                true
            }
            Event::Key(Key::Enter) => {
                let k = m.cursor as u8;
                self.activate(RailMenu(k));
                true
            }
            Event::Text(t) if t == " " => {
                let k = m.cursor as u8;
                self.activate(RailMenu(k));
                true
            }
            Event::Key(Key::Escape | Key::Menu) => {
                self.close_channel_menu();
                true
            }
            _ => true,
        }
    }
    /// Runs entry `k` if it is still offered for the same channel.
    pub(crate) fn run_channel_item(&mut self, k: u8) {
        let entries = self.channel_entries();
        let shown = self.shell.channel_menu.as_ref().map(|m| &m.shown);
        if shown.and_then(|v| v.get(usize::from(k)))
            != Some(&entries.get(usize::from(k)).copied().flatten())
        {
            self.close_channel_menu();
            return;
        }
        let Some((nav, j)) = self.menu_room() else {
            self.close_channel_menu();
            return;
        };
        let room = nav.layout.rooms[j].clone();
        let index = Self::text_index(nav, j);
        let layout = nav.layout.clone();
        let sections = layout.sections.clone();
        self.close_channel_menu();
        let Some(Some(item)) = entries.get(usize::from(k)).copied() else {
            return;
        };
        match item {
            Item::Read => {
                if let Some(i) = index {
                    self.action = Some(Action::MarkRead(i));
                }
            }
            Item::Mute(muted) => self.submit_channel_mute(room.id, !muted),
            Item::Invite => self.open_server_invites(),
            Item::Move(s) => {
                if let Some(section) = sections.get(s) {
                    self.submit_channel_section(j, Some(section.id.clone()), layout);
                }
            }
            Item::Unfile => self.submit_channel_section(j, None, layout),
            Item::Settings => {
                self.open_channel_settings(&room.id);
            }
            Item::Delete => self.confirm_channel_delete(room),
            Item::CopyId => self.action = Some(Action::Copy(room.id)),
        }
    }
    fn submit_channel_section(&mut self, index: usize, section: Option<String>, seen: Arc<Layout>) {
        self.submit_rail_move(Request::Order(Some(Change {
            index,
            target: Target::Section(section),
            seen,
        })));
    }
    /// The one highlighted entry.
    pub(crate) fn channel_menu_lit(&self) -> Option<usize> {
        self.shell.channel_menu.as_ref().map(|m| m.cursor)
    }
    pub(crate) fn paint_channel_menu(&self, s: &mut Surface) {
        let Some((place, entries)) = self.channel_menu_layout() else {
            return;
        };
        // One opened elsewhere while this one shows is another menu.
        let at = self.shell.channel_menu.as_ref().map(|m| m.at);
        let lit = self.channel_menu_lit();
        self.paint_context_menu(s, "channel menu", at, place.card, |s| {
            for (k, (&r, entry)) in place.rows.iter().zip(entries).enumerate() {
                let Some(item) = entry else {
                    self.paint_context_rule(s, r);
                    continue;
                };
                let label = self.channel_item_label(item);
                let id = ("channel menu", at, k);
                let entry = place.entry(k, item.entry(&label));
                self.paint_context_entry(s, id, r, &entry, lit == Some(k));
            }
        });
    }
}
