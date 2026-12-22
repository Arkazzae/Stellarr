//! The web's message menu (`messageMenuEntries`): a right click on a
//! message or the menu key on one of its controls. The toolbar's actions
//! under the same rules, then copying, then deleting. Its entries follow
//! the message on every frame, and the chosen one is checked again before
//! it runs.
use super::*;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::centred;

pub(crate) struct MessageMenu {
    pub(crate) id: String,
    at: (i32, i32),
    cursor: Option<usize>,
    /// The entries as last shown. An entry runs only while it is unchanged.
    shown: Vec<Option<Item>>,
    /// A message of the open conversation rather than of the channel.
    pub(super) dm: Option<DmTarget>,
    /// The transcript the message was found in.
    pub(super) source: Source,
}
/// What the menu of a conversation's message works on: the web gives it no
/// actions, only saving the file under the pointer and copying.
pub(crate) struct DmTarget {
    /// The words a reader sees; none while they are still sealed.
    pub text: Option<String>,
    /// Saving the file under the pointer.
    pub file: Option<stellarr_client::social::Op>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Reply,
    Thread,
    Edit,
    /// Pinned already: the same entry unpins it, and says so.
    Pin(bool),
    /// The file under the pointer, in a conversation.
    Download,
    CopyText,
    CopyId,
    Delete,
}
impl Item {
    fn icon(self) -> &'static str {
        match self {
            Item::Reply => "reply",
            Item::Thread => "thread",
            Item::Edit => "edit",
            Item::Pin(_) => "pin",
            Item::Download => "download",
            Item::CopyText => "copy",
            Item::CopyId => "clipboard",
            Item::Delete => "trash",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Item::Reply => web!("message.action.reply"),
            Item::Thread => web!("message.action.thread"),
            Item::Edit => web!("message.action.edit"),
            Item::Pin(false) => web!("message.action.pinMessage"),
            Item::Pin(true) => web!("message.action.unpinMessage"),
            Item::Download => web!("common.download"),
            Item::CopyText => web!("message.action.copyText"),
            Item::CopyId => web!("message.action.copyId"),
            Item::Delete => web!("message.action.deleteMessage"),
        }
    }
}
const PAD: i32 = 5;
/// Each entry's row in the card; `None` rows are the rules.
type MenuRows = Vec<(Rect, Option<Item>)>;
/// An entry for readers: its place in the list, where it is, its name and
/// whether the keyboard is on it.
pub(crate) type MenuStop = (u8, Rect, &'static str, bool);
const RULE: u32 = 11;

impl ChatScene {
    /// The entries for row `i`; `None` is a rule between groups.
    pub(crate) fn message_entries(&self, i: usize) -> Vec<Option<Item>> {
        self.room()
            .messages
            .get(i)
            .map_or_else(Vec::new, |row| self.entries_for(row, Source::Channel))
    }
    /// The entries for `row` of `source`. A thread's message is already in
    /// the thread the entry would open.
    fn entries_for(&self, row: &Row, source: Source) -> Vec<Option<Item>> {
        // A server notice is answered from its toolbar and has no menu.
        if row.system() {
            return vec![];
        }
        // Yours on its way: the server has nothing yet to act on.
        if row.outgoing() {
            return vec![Some(Item::CopyText)];
        }
        let v = self.viewer_of(row);
        let mut actions = vec![Item::Reply];
        if row.wire().is_some() && source == Source::Channel {
            actions.push(Item::Thread);
        }
        if v.edit() {
            actions.push(Item::Edit);
        }
        if v.pin() {
            actions.push(Item::Pin(row.pinned()));
        }
        let mut copying = vec![Item::CopyText];
        if self.shell.developer && row.wire().is_some() {
            copying.push(Item::CopyId);
        }
        let deleting = if v.delete() {
            vec![Item::Delete]
        } else {
            vec![]
        };
        let mut entries = vec![];
        for group in [actions, copying, deleting] {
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
    fn menu_row(&self) -> Option<usize> {
        let menu = self.entries.menu.as_ref()?;
        if menu.dm.is_some() || menu.source != Source::Channel {
            return None;
        }
        self.row_of(&menu.id)
    }
    /// A conversation's message: the file under the pointer, then copying,
    /// in one group as `messageMenuEntries` lists them without actions.
    fn dm_entries(&self, target: &DmTarget) -> Vec<Option<Item>> {
        [
            target.file.is_some().then_some(Item::Download),
            target.text.is_some().then_some(Item::CopyText),
            self.shell.developer.then_some(Item::CopyId),
        ]
        .into_iter()
        .flatten()
        .map(Some)
        .collect()
    }
    /// What the open menu offers now.
    fn open_menu_entries(&self) -> Option<Vec<Option<Item>>> {
        let menu = self.entries.menu.as_ref()?;
        Some(match (&menu.dm, menu.source) {
            // Nothing of a conversation stays over the channel.
            (Some(_), _) if !self.social.open => return None,
            (Some(target), _) => self.dm_entries(target),
            (None, Source::Channel) => self.message_entries(self.menu_row()?),
            (None, Source::Thread) => {
                self.entries_for(self.thread_message(&menu.id)?, Source::Thread)
            }
        })
    }
    /// The card and each entry's row; `None` rows are the rules.
    fn message_menu_layout(&self) -> Option<(Rect, MenuRows)> {
        let menu = self.entries.menu.as_ref()?;
        let entries = self.open_menu_entries()?;
        let g = &self.geometry;
        let item_h: u32 = if self.shell.coarse { 44 } else { 34 };
        let widest = entries
            .iter()
            .flatten()
            .map(|i| width(i.label(), 14))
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
    fn open_message_menu(&mut self, i: usize, at: (i32, i32), keyboard: bool) -> bool {
        let Some(id) = self.room().messages.get(i).map(|row| row.id(i)) else {
            return false;
        };
        let shown = self.message_entries(i);
        self.show_message_menu(id, Source::Channel, shown, at, keyboard)
    }
    /// Opens the menu of message `id` of the open thread at `at`; from the
    /// keyboard its first entry is lit. False when it would offer nothing.
    pub(crate) fn open_thread_message_menu(
        &mut self,
        id: &str,
        at: (i32, i32),
        keyboard: bool,
    ) -> bool {
        let Some(row) = self.thread_message(id) else {
            return false;
        };
        let shown = self.entries_for(row, Source::Thread);
        self.show_message_menu(id.to_owned(), Source::Thread, shown, at, keyboard)
    }
    fn show_message_menu(
        &mut self,
        id: String,
        source: Source,
        shown: Vec<Option<Item>>,
        at: (i32, i32),
        keyboard: bool,
    ) -> bool {
        if shown.is_empty() {
            return false;
        }
        self.close_reaction_picker(false);
        self.entries.menu = Some(MessageMenu {
            id,
            at,
            cursor: keyboard
                .then(|| shown.iter().position(Option::is_some))
                .flatten(),
            shown,
            dm: None,
            source,
        });
        self.focus.hovered = None;
        true
    }
    /// Opens the menu of message `id` of the open conversation at the
    /// pointer; false when it would offer nothing.
    pub(crate) fn open_dm_menu(&mut self, id: String, at: (i32, i32), target: DmTarget) -> bool {
        let shown = self.dm_entries(&target);
        if shown.is_empty() {
            return false;
        }
        self.entries.menu = Some(MessageMenu {
            id,
            at,
            cursor: None,
            shown,
            dm: Some(target),
            source: Source::Channel,
        });
        self.focus.hovered = None;
        true
    }
    fn close_message_menu(&mut self) {
        if self.entries.menu.take().is_some()
            && matches!(self.focus.focused, Some(Control::EntryMenu(_)))
        {
            self.focus.focused = None;
        }
    }
    /// Right click on a message or the menu key on one of its controls.
    /// The author's name and face keep the member menu.
    pub(crate) fn raise_message_menu(&mut self, e: &Event) -> bool {
        if self.entries.menu.is_some() || !self.entries_open() {
            return false;
        }
        match e {
            Event::Secondary => {
                let Some((x, y)) = self.pointer else {
                    return false;
                };
                let Some(i) = self.entry_at(x, y).or_else(|| self.toolbar_row()) else {
                    return false;
                };
                self.open_message_menu(i, (x, y), false)
            }
            Event::Key(Key::Menu) => {
                let Some(i) = self.focus.focused.and_then(entry_of) else {
                    return false;
                };
                let r = self.entry_rect(i);
                self.pointer = None;
                self.open_message_menu(i, (r.x + 24, r.y + 8), true)
            }
            _ => false,
        }
    }
    /// While the menu is open it takes the keyboard and closes on a press
    /// outside it.
    pub(crate) fn message_menu_event(&mut self, e: &Event) -> bool {
        if self.entries.menu.is_none() {
            return false;
        }
        let Some((card, rows)) = self.message_menu_layout() else {
            self.close_message_menu();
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
        if let Some(m) = &mut self.entries.menu
            && matches!(e, Event::Move(..) | Event::Key(Key::Up | Key::Down))
        {
            m.shown = current;
        }
        match e {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                if let Some(m) = &mut self.entries.menu {
                    m.cursor = None;
                }
                self.focus.hovered = rows
                    .iter()
                    .position(|(r, e)| e.is_some() && r.contains(*x, *y))
                    .map(|k| Control::EntryMenu(k as u8));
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
                self.close_message_menu();
                matches!(e, Event::Down)
            }
            Event::Secondary => {
                // A conversation raises its own menu again; the open
                // thread's messages before the channel's, as it lies over
                // them.
                let dm = self.dm_menu_open();
                self.close_message_menu();
                if dm {
                    return false;
                }
                if !self
                    .pointer
                    .is_some_and(|(x, y)| self.raise_thread_menu(x, y))
                {
                    self.raise_message_menu(e);
                }
                true
            }
            Event::Key(Key::Up | Key::Down) => {
                let up = matches!(e, Event::Key(Key::Up));
                let Some(m) = &mut self.entries.menu else {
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
                if let Some(k) = self.entries.menu.as_ref().and_then(|m| m.cursor) {
                    self.activate(Control::EntryMenu(k as u8));
                }
                true
            }
            Event::Key(Key::Escape | Key::Menu) => {
                self.close_message_menu();
                true
            }
            _ => true,
        }
    }
    /// Runs entry `k` if it is still offered for the same message.
    pub(crate) fn run_message_item(&mut self, k: u8) {
        if self.dm_menu_open() {
            return self.run_dm_item(k);
        }
        if self
            .entries
            .menu
            .as_ref()
            .is_some_and(|m| m.source == Source::Thread)
        {
            return self.run_thread_item(k);
        }
        let Some(i) = self.menu_row() else {
            self.close_message_menu();
            return;
        };
        let entries = self.message_entries(i);
        let shown = self.entries.menu.as_ref().map(|m| &m.shown);
        let item = entries.get(usize::from(k)).copied().flatten();
        let still = shown.and_then(|v| v.get(usize::from(k))) == Some(&item);
        self.close_message_menu();
        let (true, Some(item)) = (still, item) else {
            return;
        };
        match item {
            Item::Reply => self.activate(Control::Reply(i)),
            Item::Thread => self.open_entry_thread(i),
            Item::Edit => self.open_inline_edit(i),
            Item::Pin(_) => self.toggle_pin(i),
            Item::CopyText => {
                let body = self.room().messages[i].body.clone();
                self.action = Some(Action::Copy(body));
            }
            Item::CopyId => {
                let id = self.room().messages[i].id(i);
                self.action = Some(Action::Copy(id));
            }
            Item::Delete => self.ask_delete(i),
            Item::Download => {}
        }
    }
    /// Runs entry `k` of a thread message's menu if it is still offered.
    /// Answering it is answering the thread, which the field already does.
    fn run_thread_item(&mut self, k: u8) {
        let Some(menu) = self.entries.menu.as_ref() else {
            return;
        };
        let id = menu.id.clone();
        let row = self.thread_message(&id);
        let entries = row.map_or_else(Vec::new, |row| self.entries_for(row, Source::Thread));
        let item = entries.get(usize::from(k)).copied().flatten();
        let still = menu.shown.get(usize::from(k)) == Some(&item);
        let body = row.map(|row| row.body.clone());
        self.close_message_menu();
        let (true, Some(item)) = (still, item) else {
            return;
        };
        match item {
            Item::Reply => self.reply_in_thread(),
            Item::Edit => self.open_thread_edit(&id),
            Item::Pin(_) => self.toggle_thread_pin(&id),
            Item::CopyText => self.action = body.map(Action::Copy),
            Item::CopyId => self.action = Some(Action::Copy(id)),
            Item::Delete => self.ask_thread_delete(&id),
            Item::Thread | Item::Download => {}
        }
    }
    /// Runs entry `k` of a conversation's menu if it is still offered.
    fn run_dm_item(&mut self, k: u8) {
        let Some(menu) = self.entries.menu.take() else {
            return;
        };
        if matches!(self.focus.focused, Some(Control::EntryMenu(_))) {
            self.focus.focused = None;
        }
        let Some(target) = &menu.dm else { return };
        let entries = self.dm_entries(target);
        let item = entries.get(usize::from(k)).copied().flatten();
        if menu.shown.get(usize::from(k)) != Some(&item) {
            return;
        }
        match item {
            Some(Item::Download) => {
                if let Some(op) = menu.dm.and_then(|t| t.file) {
                    self.run_dm_file(op)
                }
            }
            Some(Item::CopyText) => {
                if let Some(text) = menu.dm.and_then(|t| t.text) {
                    self.action = Some(Action::Copy(text))
                }
            }
            Some(Item::CopyId) => self.action = Some(Action::Copy(menu.id)),
            _ => {}
        }
    }
    /// The menu of a conversation's message, over the conversation.
    pub(crate) fn paint_dm_menu(&self, s: &mut Surface) {
        if self.dm_menu_open() {
            self.paint_message_menu(s)
        }
    }
    /// Whether the open menu belongs to a conversation's message.
    pub(crate) fn dm_menu_open(&self) -> bool {
        self.entries.menu.as_ref().is_some_and(|m| m.dm.is_some())
    }
    /// The open menu for readers: the card, then each entry with its
    /// place, its name and whether the keyboard is on it.
    pub(crate) fn message_menu_nodes(&self) -> Option<(Rect, Vec<MenuStop>)> {
        let (card, rows) = self.message_menu_layout()?;
        let cursor = self.entries.menu.as_ref()?.cursor;
        let items = rows
            .iter()
            .enumerate()
            .filter_map(|(k, (r, e))| Some((k as u8, *r, e.as_ref()?.label(), cursor == Some(k))))
            .collect();
        Some((card, items))
    }
    /// A reader moving to entry `k`.
    pub(crate) fn message_menu_point(&mut self, k: u8) -> bool {
        let Some(m) = &mut self.entries.menu else {
            return false;
        };
        if m.shown.get(usize::from(k)).copied().flatten().is_none() {
            return false;
        }
        m.cursor = Some(usize::from(k));
        true
    }
    /// `.ctx`: the raised card on the pop shadow; the lit entry is washed,
    /// the delete entry in the danger tint.
    pub(super) fn paint_message_menu(&self, s: &mut Surface) {
        let Some((card, rows)) = self.message_menu_layout() else {
            return;
        };
        let lit = self.entries.menu.as_ref().and_then(|m| {
            m.cursor.or(match self.focus.hovered {
                Some(Control::EntryMenu(k)) => Some(usize::from(k)),
                _ => None,
            })
        });
        self.rail_pop_shadow(s, card, 10, 255);
        s.rounded(card, 10, PANEL);
        s.border(card, 10, 1, LINE);
        for (k, (row, entry)) in rows.into_iter().enumerate() {
            let Some(item) = entry else {
                s.fill(Rect::new(row.x + 4, row.y + 5, row.width - 8, 1), LINE);
                continue;
            };
            let on = lit == Some(k);
            let danger = item == Item::Delete;
            if on {
                let wash = if danger {
                    Color::rgba(250, 60, 67, 36)
                } else {
                    OVER
                };
                s.rounded(row, 6, wash);
            }
            let (ink, mark) = match (danger, on) {
                (true, _) => (RED, RED),
                (false, true) => (INK, BODY),
                (false, false) => (BODY, DIM),
            };
            let mid = row.y + row.height as i32 / 2;
            icon(s, item.icon(), row.x + 9, mid - 8, 16, mark);
            view::label(
                s,
                row.x + 35,
                row.y + centred(14, row.height),
                row.x + row.width as i32 - 9,
                item.label(),
                14,
                ink,
            );
        }
    }
}
