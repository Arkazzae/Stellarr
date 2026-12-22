//! The web's channel menu: a right click or the menu key on a rail row. Its
//! items follow the current layout and permissions on every frame, and the
//! chosen one is checked again before it runs.
use super::*;
use stellarr_client::chat_ops::admin::{
    Request,
    order::{Change, Target},
};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{FAST, Keyframes, Pose, STANDARD};
use stellarr_ui::text::LineBox;

pub(in crate::shell) struct ChannelMenu {
    id: String,
    at: (i32, i32),
    pub(super) cursor: Option<usize>,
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
}
const PAD: i32 = 5;
/// Each entry's row; `None` rows are the rules between groups.
type Rows = Vec<(Rect, Option<Item>)>;
const RULE: u32 = 11;

impl ChatScene {
    fn menu_room(&self) -> Option<(&Navigation, usize)> {
        let menu = self.shell.channel_menu.as_ref()?;
        let nav = self.shell.navigation.as_ref()?;
        let j = nav.layout.rooms.iter().position(|r| r.id == menu.id)?;
        Some((nav, j))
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
    /// The card and each entry's row; `None` rows are the rules between groups.
    fn channel_menu_layout(&self) -> Option<(Rect, Rows)> {
        let menu = self.shell.channel_menu.as_ref()?;
        let entries = self.channel_entries();
        if entries.is_empty() {
            return None;
        }
        let g = &self.geometry;
        let item_h: u32 = if self.shell.coarse { 44 } else { 34 };
        let widest = entries
            .iter()
            .flatten()
            .map(|&i| width(&self.channel_item_label(i), 14))
            .max()
            .unwrap_or(0);
        let w = (widest + 44 + 2 * PAD as u32).clamp(188, 260);
        let h = 2 * PAD as u32
            + entries
                .iter()
                .map(|e| if e.is_some() { item_h } else { RULE })
                .sum::<u32>();
        let (x, y) = menu.at;
        let left = if x + w as i32 + 8 > g.w as i32 {
            (x - w as i32).max(8)
        } else {
            x
        };
        let top = if y + h as i32 + 8 > g.h as i32 {
            (y - h as i32).max(8)
        } else {
            y
        };
        let card = Rect::new(left, top, w, h);
        let mut y = top + PAD;
        let rows = entries
            .into_iter()
            .map(|e| {
                let h = if e.is_some() { item_h } else { RULE };
                let row = Rect::new(left + PAD, y, w - 2 * PAD as u32, h);
                y += h as i32;
                (row, e)
            })
            .collect();
        Some((card, rows))
    }
    pub(crate) fn channel_menu_controls(&self, mut visit: impl FnMut(Control, Rect)) {
        if let Some((_, rows)) = self.channel_menu_layout() {
            for (k, (r, e)) in rows.into_iter().enumerate() {
                if e.is_some() {
                    visit(RailMenu(k as u8), r);
                }
            }
        }
    }
    /// The row a menu belongs to, for opening and for returning focus.
    fn menu_target(&self, c: Control) -> Option<Control> {
        match c {
            Channel(i) | ThreadList(i) | ChannelCog(i) => Some(Channel(i)),
            Voice(i) | VoiceCog(i) => Some(Voice(i)),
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
            cursor: None,
            shown: vec![],
        });
        let shown = self.channel_entries();
        if shown.is_empty() {
            self.shell.channel_menu = None;
            return false;
        }
        if let Some(m) = &mut self.shell.channel_menu {
            m.cursor = keyboard
                .then(|| shown.iter().position(Option::is_some))
                .flatten();
            m.shown = shown;
        }
        self.focus.hovered = None;
        true
    }
    fn close_channel_menu(&mut self) {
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
    /// open it takes the keyboard and closes on a press outside it.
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
                    r.map_or((0, 0), |(_, r)| (r.x + 24, r.y + 32))
                }
            };
            return self.open_channel_menu(c, at, matches!(e, Event::Key(_)));
        }
        let Some((card, rows)) = self.channel_menu_layout() else {
            self.close_channel_menu();
            return false;
        };
        let items: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, (_, e))| e.is_some())
            .map(|(k, _)| k)
            .collect();
        let inside = |p: Option<(i32, i32)>| p.is_some_and(|(x, y)| card.contains(x, y));
        let current: Vec<_> = rows.iter().map(|(_, e)| *e).collect();
        if let Some(m) = &mut self.shell.channel_menu
            && matches!(e, Event::Move(..) | Event::Key(Key::Up | Key::Down))
        {
            m.shown = current;
        }
        match e {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                if let Some(m) = &mut self.shell.channel_menu {
                    m.cursor = None;
                }
                self.focus.hovered = rows
                    .iter()
                    .position(|(r, e)| e.is_some() && r.contains(*x, *y))
                    .map(|k| RailMenu(k as u8));
                true
            }
            Event::Down if inside(self.pointer) => {
                self.focus.press();
                true
            }
            Event::Up if inside(self.pointer) => {
                if let Some(c) = self.focus.release() {
                    self.activate(c);
                }
                true
            }
            Event::Down | Event::Scroll(_) | Event::Blur | Event::Tab { .. } => {
                self.close_channel_menu();
                matches!(e, Event::Down)
            }
            Event::Secondary => {
                self.close_channel_menu();
                self.channel_menu_event(e);
                true
            }
            Event::Key(Key::Up | Key::Down) => {
                let up = matches!(e, Event::Key(Key::Up));
                let Some(m) = &mut self.shell.channel_menu else {
                    return true;
                };
                let at = m.cursor.and_then(|c| items.iter().position(|&k| k == c));
                let next = match (at, up) {
                    (None, false) => 0,
                    (None, true) => items.len() - 1,
                    (Some(p), false) => (p + 1) % items.len(),
                    (Some(p), true) => (p + items.len() - 1) % items.len(),
                };
                m.cursor = Some(items[next]);
                true
            }
            Event::Key(Key::Enter) => {
                if let Some(k) = self.shell.channel_menu.as_ref().and_then(|m| m.cursor) {
                    self.activate(RailMenu(k as u8));
                }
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
    /// The one highlighted item: the keyboard's cursor, else the pointer's.
    pub(in crate::shell) fn channel_menu_lit(&self) -> Option<u8> {
        let m = self.shell.channel_menu.as_ref()?;
        m.cursor.map(|k| k as u8).or(match self.focus.hovered {
            Some(RailMenu(k)) => Some(k),
            _ => None,
        })
    }
    /// `.ctx`: the raised surface on the web's pop shadow, coming in as
    /// `ctxIn` says. It closes at once, as on the web.
    pub(crate) fn paint_channel_menu(&self, s: &mut Surface) {
        const CTX_IN: Keyframes<Pose> = Keyframes::new(
            110,
            STANDARD,
            Pose::REST,
            &[(0., Pose::faded(0.).scaled(0.97)), (1., Pose::REST)],
        );
        let Some((card, rows)) = self.channel_menu_layout() else {
            return;
        };
        // One opened elsewhere while this one shows is another menu.
        let at = self.shell.channel_menu.as_ref().map(|m| m.at);
        let pose = s.play("channel menu", at, &CTX_IN);
        s.group(pose, card, |s| self.paint_menu_card(s, at, card, rows));
    }
    fn paint_menu_card(&self, s: &mut Surface, at: Option<(i32, i32)>, card: Rect, rows: Rows) {
        self.rail_pop_shadow(s, card, 10, 255);
        s.rounded(card, 10, PANEL);
        let lit = self.channel_menu_lit();
        for (k, (row, entry)) in rows.into_iter().enumerate() {
            let Some(item) = entry else {
                s.fill(Rect::new(row.x + 4, row.y + 5, row.width - 8, 1), LINE);
                continue;
            };
            let on = lit == Some(k as u8);
            let danger = item == Item::Delete;
            let (wash, ink, mark) = match (danger, on) {
                (true, true) => (self.appearance.tones.danger_soft, RED, RED),
                (true, false) => (Color::default(), RED, RED),
                (false, true) => (OVER, INK, BODY),
                (false, false) => (Color::default(), BODY, DIM),
            };
            let wash = s.ease("channel menu wash", (at, k), wash, FAST);
            let ink = s.ease("channel menu ink", (at, k), ink, FAST);
            let mark = s.ease("channel menu mark", (at, k), mark, FAST);
            s.rounded(row, 6, wash);
            let mid = row.y + row.height as i32 / 2;
            icon(s, item.icon(), row.x + 9, mid - 8, 16, mark);
            let end = row.x + row.width as i32 - 9;
            view::label(
                s,
                row.x + 35,
                LineBox::centred(14, row.y, row.height),
                end,
                &self.channel_item_label(item),
                14,
                ink,
            );
        }
    }
}
