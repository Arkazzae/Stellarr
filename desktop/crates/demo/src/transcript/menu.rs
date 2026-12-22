//! The web's message menu (`messageMenuEntries`): a right click on a
//! message or the menu key on one of its controls. The toolbar's actions
//! under the same rules, then its file and copying, then deleting. Its
//! entries follow the message on every frame, and the chosen one is checked
//! again before it runs. Under 768 px it is a sheet at the window's foot.
use super::*;
use crate::chat_ops::parts::is_picture;
use stellarr_client::images::{Photo, Want};
use stellarr_ui::motion::{Calm, FAST, Keyframes, Pose, STANDARD};
use stellarr_ui::text::LineBox;

pub(crate) struct MessageMenu {
    pub(crate) id: String,
    at: (i32, i32),
    /// The one lit entry, which the arrows and the pointer both move.
    cursor: Option<usize>,
    /// How far entries that do not fit are scrolled up.
    scroll: i32,
    /// The attachment a channel's or a thread's menu saves or copies, by its
    /// ID: the one under the pointer, else the message's first.
    file: Option<String>,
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
    /// Saving the file under the pointer, else the message's first.
    pub file: Option<stellarr_client::social::Op>,
    /// That file when it is a picture, as [Photo::source] names it.
    pub picture: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Reply,
    Thread,
    Edit,
    /// Pinned already: the same entry unpins it, and says so.
    Pin(bool),
    /// The file under the pointer, else the message's first; the next two
    /// only for a picture.
    Download,
    CopyImage,
    CopyLink,
    CopyText,
    CopyId,
    Delete,
}
impl Item {
    pub(super) fn icon(self) -> &'static str {
        match self {
            Item::Reply => "reply",
            Item::Thread => "thread",
            Item::Edit => "edit",
            Item::Pin(_) => "pin",
            Item::Download => "download",
            Item::CopyImage => "image",
            Item::CopyLink => "link",
            Item::CopyText => "copy",
            Item::CopyId => "clipboard",
            Item::Delete => "trash",
        }
    }
    pub(super) fn label(self) -> &'static str {
        match self {
            Item::Reply => web!("message.action.reply"),
            Item::Thread => web!("message.action.thread"),
            Item::Edit => web!("message.action.edit"),
            Item::Pin(false) => web!("message.action.pinMessage"),
            Item::Pin(true) => web!("message.action.unpinMessage"),
            Item::Download => web!("common.download"),
            Item::CopyImage => web!("media.copyImage"),
            Item::CopyLink => web!("media.copyImageLink"),
            Item::CopyText => web!("message.action.copyText"),
            Item::CopyId => web!("message.action.copyId"),
            Item::Delete => web!("message.action.deleteMessage"),
        }
    }
}
/// `.ctx`'s padding, and as a sheet.
const PAD: i32 = 5;
const SHEET_PAD: i32 = 8;
/// The sheet's distance from the window's edges.
const SHEET_SIDE: i32 = 12;
/// The least room a card leaves to the window's edges.
const MARGIN: i32 = 8;
/// An entry's height in tenths of a pixel: 14 px on the page's 1.6 and 7
/// over and under it.
const ITEM: u32 = 364;
/// And where it has to take a finger.
const TOUCH_ITEM: u32 = 440;
/// `ctxIn` and, for the sheet, `ctxMobileIn`.
const IN: Keyframes<Pose> = Keyframes::new(
    110,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).scaled(0.97)), (1., Pose::REST)],
)
.calm(Calm::None);
const SHEET_IN: Keyframes<Pose> = Keyframes::new(
    110,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 8.)), (1., Pose::REST)],
)
.calm(Calm::None);
/// Each entry's row in the card; `None` rows are the rules.
type MenuRows = Vec<(Rect, Option<Item>)>;
/// An entry for readers: its place in the list, where it is, its name and
/// whether the keyboard is on it.
pub(crate) type MenuStop = (u8, Rect, &'static str, bool);
/// `.ctx-sep` and the 5 px over and under it, in tenths of a pixel.
const RULE: u32 = 110;

/// Where attachment `id` stands in `row`'s message.
fn attachment(row: &Row, id: &str) -> Option<usize> {
    row.wire()?.attachments.iter().position(|f| f.id == id)
}

impl ChatScene {
    /// The entries for row `i`, as the menu key would open them on a message
    /// without a file.
    #[cfg(test)]
    pub(crate) fn message_entries(&self, i: usize) -> Vec<Option<Item>> {
        let row = self.room().messages.get(i);
        row.map_or_else(Vec::new, |row| self.entries_for(row, Source::Channel, None))
    }
    /// The entries for `row` of `source` and its attachment `file`; `None`
    /// is a rule between groups. A thread's message is already in the
    /// thread the entry would open.
    fn entries_for(&self, row: &Row, source: Source, file: Option<&str>) -> Vec<Option<Item>> {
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
        let mut copying = vec![];
        let about = row.wire().zip(file);
        if let Some(f) = about.and_then(|(m, id)| m.attachments.iter().find(|f| f.id == id)) {
            copying.push(Item::Download);
            if is_picture(f) {
                copying.extend([Item::CopyImage, Item::CopyLink]);
            }
        }
        copying.push(Item::CopyText);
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
    /// A conversation's message: its file, then copying, in one group as
    /// `messageMenuEntries` lists them without actions. A picture out of an
    /// encrypted message has no address to copy.
    pub(super) fn dm_entries(&self, target: &DmTarget) -> Vec<Option<Item>> {
        let picture = target.picture.as_deref();
        let address = picture.filter(|source| source.starts_with('/'));
        [
            target.file.is_some().then_some(Item::Download),
            picture.map(|_| Item::CopyImage),
            address.map(|_| Item::CopyLink),
            target.text.is_some().then_some(Item::CopyText),
        ]
        .into_iter()
        .flatten()
        .map(Some)
        .collect()
    }
    /// What the open menu offers now.
    fn open_menu_entries(&self) -> Option<Vec<Option<Item>>> {
        let menu = self.entries.menu.as_ref()?;
        let row = match (&menu.dm, menu.source) {
            // Nothing of a conversation stays over the channel.
            (Some(_), _) if !self.social.open => return None,
            (Some(target), _) => return Some(self.dm_entries(target)),
            (None, Source::Channel) => &self.room().messages[self.menu_row()?],
            (None, Source::Thread) => self.thread_message(&menu.id)?,
        };
        Some(self.entries_for(row, menu.source, menu.file.as_deref()))
    }
    /// The card and each entry's row; `None` rows are the rules. Entries
    /// that do not fit are scrolled under the card's edges.
    fn message_menu_layout(&self) -> Option<(Rect, MenuRows)> {
        let menu = self.entries.menu.as_ref()?;
        let entries = self.open_menu_entries()?;
        let (vw, vh) = (self.geometry.w as i32, self.geometry.h as i32);
        let sheet = self.menu_is_sheet();
        let pad = if sheet { SHEET_PAD } else { PAD };
        let item = if sheet || self.shell.coarse {
            TOUCH_ITEM
        } else {
            ITEM
        };
        // Whole pixels, as the browser rounds each edge.
        let mut at = 10 * pad as u32;
        let round = |tenths: u32| ((tenths + 5) / 10) as i32;
        let spans: Vec<_> = entries
            .iter()
            .map(|e| {
                let top = round(at);
                at += if e.is_some() { item } else { RULE };
                (top, round(at) - top)
            })
            .collect();
        let whole = round(at) + pad;
        let (x, y, w, h) = if sheet {
            let h = whole.min(vh * 7 / 10).min(vh - 2 * SHEET_SIDE);
            let w = vw - 2 * SHEET_SIDE;
            (SHEET_SIDE, vh - SHEET_SIDE - h, w, h)
        } else {
            let widest = entries.iter().flatten().map(|i| width(i.label(), 14));
            let w = widest.max().unwrap_or(0) as i32 + 43 + 2 * PAD;
            let (w, h) = (w.clamp(188, 260), whole.min(vh - 2 * MARGIN));
            // It flips against an edge it would cross.
            let place = |at: i32, size: i32, end: i32| {
                if at + size + MARGIN > end {
                    (at - size).max(MARGIN)
                } else {
                    at
                }
            };
            (place(menu.at.0, w, vw), place(menu.at.1, h, vh), w, h)
        };
        let scroll = menu.scroll.clamp(0, whole - h);
        let rows = entries
            .into_iter()
            .zip(spans)
            .map(|(e, (top, tall))| {
                let row = Rect::new(x + pad, y + top - scroll, (w - 2 * pad) as u32, tall as u32);
                (row, e)
            })
            .collect();
        Some((Rect::new(x, y, w as u32, h as u32), rows))
    }
    /// Under 768 px the menu lies at the window's foot, as a sheet.
    fn menu_is_sheet(&self) -> bool {
        self.geometry.w < 768
    }
    /// The open menu's card.
    pub(super) fn message_menu_card(&self) -> Option<Rect> {
        self.message_menu_layout().map(|(card, _)| card)
    }
    /// Whether the pointer still rests where it raised the menu.
    pub(super) fn menu_raised_at(&self, x: i32, y: i32) -> bool {
        self.entries.menu.as_ref().is_some_and(|m| m.at == (x, y))
    }
    /// Scrolls the entries by `by`, or as far as shows the lit one.
    fn scroll_menu(&mut self, by: Option<i32>) {
        let Some((card, rows)) = self.message_menu_layout() else {
            return;
        };
        let pad = if self.menu_is_sheet() { SHEET_PAD } else { PAD };
        let (Some((first, _)), Some((last, _))) = (rows.first(), rows.last()) else {
            return;
        };
        let bottom = |r: &Rect| r.y + r.height as i32;
        let now = card.y + pad - first.y;
        let most = (now + bottom(last) + pad - bottom(&card)).max(0);
        let Some(m) = &mut self.entries.menu else {
            return;
        };
        let to = match by {
            Some(by) => now + by,
            None => match m.cursor.and_then(|k| rows.get(k)) {
                Some((r, _)) if r.y < card.y => now + r.y - card.y,
                Some((r, _)) if bottom(r) > bottom(&card) => now + bottom(r) - bottom(&card),
                _ => now,
            },
        };
        m.scroll = to.clamp(0, most);
    }
    fn open_message_menu(&mut self, i: usize, at: (i32, i32), file: Option<usize>) -> bool {
        let Some(row) = self.room().messages.get(i) else {
            return false;
        };
        let id = row.id(i);
        let file = file.and_then(|n| Some(row.wire()?.attachments.get(n)?.id.clone()));
        let shown = self.entries_for(row, Source::Channel, file.as_deref());
        self.show_message_menu(id, Source::Channel, shown, at, file)
    }
    /// Opens the menu of message `id` of the open thread at `at`, with its
    /// attachment `file`. False when it would offer nothing.
    pub(crate) fn open_thread_message_menu(
        &mut self,
        id: &str,
        at: (i32, i32),
        file: Option<usize>,
    ) -> bool {
        let Some(row) = self.thread_message(id) else {
            return false;
        };
        let file = file.and_then(|n| Some(row.wire()?.attachments.get(n)?.id.clone()));
        let shown = self.entries_for(row, Source::Thread, file.as_deref());
        self.show_message_menu(id.to_owned(), Source::Thread, shown, at, file)
    }
    fn show_message_menu(
        &mut self,
        id: String,
        source: Source,
        shown: Vec<Option<Item>>,
        at: (i32, i32),
        file: Option<String>,
    ) -> bool {
        if shown.is_empty() {
            return false;
        }
        self.close_reaction_picker(false);
        self.entries.menu = Some(MessageMenu {
            id,
            at,
            cursor: shown.iter().position(Option::is_some),
            scroll: 0,
            file,
            shown,
            dm: None,
            source,
        });
        self.focus.hovered = None;
        true
    }
    /// Opens the menu of message `id` of the open conversation at the
    /// pointer; false when it would offer nothing.
    pub(crate) fn open_dm_menu(&mut self, at: (i32, i32), target: DmTarget) -> bool {
        let shown = self.dm_entries(&target);
        if shown.is_empty() {
            return false;
        }
        self.entries.menu = Some(MessageMenu {
            // No operation of the channel's finds a message by it.
            id: String::new(),
            at,
            cursor: Some(0),
            scroll: 0,
            file: None,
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
                let Some(i) = self.pointed_entry() else {
                    return false;
                };
                // The file under the pointer, else the message's first.
                let mut files = self.placed_files(i);
                let first = files.next();
                let file = first
                    .into_iter()
                    .chain(files)
                    .find(|(_, r)| r.contains(x, y))
                    .or(first);
                self.open_message_menu(i, (x, y), file.map(|(n, _)| n))
            }
            Event::Key(Key::Menu) => {
                let Some(i) = self.focus.focused.and_then(entry_of) else {
                    return false;
                };
                let r = self.entry_rect(i);
                self.pointer = None;
                let file = self.placed_files(i).next().map(|(n, _)| n);
                self.open_message_menu(i, (r.x + 24, r.y + 8), file)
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
                // The thread under the card keeps its own pointer.
                self.panel.point(*x, *y);
                let over = rows
                    .iter()
                    .position(|(r, e)| e.is_some() && r.contains(*x, *y))
                    .filter(|_| card.contains(*x, *y));
                if let (Some(k), Some(m)) = (over, &mut self.entries.menu) {
                    m.cursor = Some(k);
                }
                self.focus.hovered = over.map(|k| Control::EntryMenu(k as u8));
                card.contains(*x, *y)
            }
            Event::Scroll(by) if inside(self.pointer) => {
                self.scroll_menu(Some(*by as i32));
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
            // A press beside it closes it and still lands.
            Event::Down | Event::Scroll(_) | Event::Blur | Event::Tab { .. } => {
                self.close_message_menu();
                false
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
                // The thread took the pointer when it moved over it.
                let at = self.pointer.or(self.panel.pointed());
                if !at.is_some_and(|(x, y)| self.raise_thread_menu(x, y)) {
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
                self.scroll_menu(None);
                true
            }
            Event::Key(Key::Enter) | Event::Text(_) => {
                if let Event::Text(text) = e
                    && text != " "
                {
                    return true;
                }
                if let Some(k) = self.entries.menu.as_ref().and_then(|m| m.cursor) {
                    self.activate(Control::EntryMenu(k as u8));
                }
                true
            }
            Event::Key(Key::Escape | Key::Menu) => {
                self.close_message_menu();
                true
            }
            Event::Leave => {
                self.focus.hovered = None;
                false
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
        let Some((item, still, file)) = self.menu_item(k) else {
            return;
        };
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
            Item::Download | Item::CopyImage | Item::CopyLink => {
                let row = &self.room().messages[i];
                if let (Some(n), Some(m)) = (file, row.wire().cloned()) {
                    self.run_file_item(item, &m, n)
                }
            }
        }
    }
    /// Runs an entry about attachment `n` of `m`.
    fn run_file_item(&mut self, item: Item, m: &stellarr_client::Message, n: usize) {
        let path = m.attachments.get(n).map(|f| format!("/assets/{}", f.id));
        match item {
            Item::CopyImage | Item::CopyLink => self.copy_picture_item(item, path),
            _ => self.save_file(m, n),
        }
    }
    /// Copies the picture `source` names, or its address.
    fn copy_picture_item(&mut self, item: Item, source: Option<String>) {
        let want = Want::Copy;
        self.action = source.map(|source| match item {
            Item::CopyLink => Action::CopyAddress(source),
            _ => Action::Photo(Photo { source, want }),
        })
    }
    /// Entry `k` as the open menu offers it now, whether that is what was
    /// shown there, and where its file stands in the message.
    fn menu_item(&self, k: u8) -> Option<(Option<Item>, bool, Option<usize>)> {
        let menu = self.entries.menu.as_ref()?;
        let entries = self.open_menu_entries()?;
        let item = entries.get(usize::from(k)).copied().flatten();
        let still = menu.shown.get(usize::from(k)) == Some(&item);
        let row = match menu.source {
            Source::Channel => &self.room().messages[self.menu_row()?],
            Source::Thread => self.thread_message(&menu.id)?,
        };
        let file = menu.file.as_deref().and_then(|id| attachment(row, id));
        Some((item, still, file))
    }
    /// Runs entry `k` of a thread message's menu if it is still offered.
    /// Answering it is answering the thread, which the field already does.
    fn run_thread_item(&mut self, k: u8) {
        let Some(menu) = self.entries.menu.as_ref() else {
            return;
        };
        let id = menu.id.clone();
        let row = self.thread_message(&id);
        let body = row.map(|row| row.body.clone());
        let wire = row.and_then(Row::wire).cloned();
        let found = self.menu_item(k);
        self.close_message_menu();
        let Some((Some(item), true, file)) = found else {
            return;
        };
        match item {
            Item::Reply => self.reply_in_thread(),
            Item::Edit => self.open_thread_edit(&id),
            Item::Pin(_) => self.toggle_thread_pin(&id),
            Item::CopyText => self.action = body.map(Action::Copy),
            Item::CopyId => self.action = Some(Action::Copy(id)),
            Item::Delete => self.ask_thread_delete(&id),
            Item::Download | Item::CopyImage | Item::CopyLink => {
                if let (Some(n), Some(m)) = (file, wire) {
                    self.run_file_item(item, &m, n)
                }
            }
            Item::Thread => {}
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
        if let Some((item, target)) = item.zip(menu.dm) {
            self.run_dm_entry(item, target)
        }
    }
    /// Does what `item` says to the conversation's message `target`.
    pub(super) fn run_dm_entry(&mut self, item: Item, target: DmTarget) {
        match item {
            Item::Download => {
                if let Some(op) = target.file {
                    self.save_private(op)
                }
            }
            Item::CopyImage | Item::CopyLink => self.copy_picture_item(item, target.picture),
            Item::CopyText => {
                if let Some(text) = target.text {
                    self.action = Some(Action::Copy(text))
                }
            }
            // Nothing else is offered for one.
            _ => {}
        }
    }
    /// The menu of a conversation's message, or the phone's sheet of one,
    /// over the conversation.
    pub(crate) fn paint_dm_menu(&self, s: &mut Surface) {
        if self.dm_menu_open() {
            self.paint_message_menu(s)
        }
        if self.dm_sheet_open() {
            self.paint_action_sheet(s)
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
        let (Some((card, rows)), Some(menu)) = (self.message_menu_layout(), &self.entries.menu)
        else {
            return;
        };
        let id = (menu.id.as_str(), menu.at);
        let frames = if self.menu_is_sheet() { &SHEET_IN } else { &IN };
        let pose = s.play("msg-menu", id, frames);
        let tones = &self.appearance.tones;
        s.group(pose, card, |s| {
            s.shadow(card, 10, 4, 14, tones.elev_pop);
            s.rounded(card, 10, PANEL);
            s.with_clip(card, |s| {
                for (k, (row, entry)) in rows.into_iter().enumerate() {
                    let Some(item) = entry else {
                        let rule = Rect::new(row.x + 4, row.y + 5, row.width - 8, 1);
                        s.fill(rule, tones.line_subtle);
                        continue;
                    };
                    let on = menu.cursor == Some(k);
                    let (wash, ink, mark) = match (item == Item::Delete, on) {
                        (true, true) => (tones.danger_soft, RED, RED),
                        (true, false) => (Color::default(), RED, RED),
                        (false, true) => (OVER, INK, BODY),
                        (false, false) => (Color::default(), BODY, DIM),
                    };
                    let wash = s.ease("msg-menu-ground", (id, k), wash, FAST);
                    let ink = s.ease("msg-menu-ink", (id, k), ink, FAST);
                    s.rounded(row, 6, wash);
                    // A finger's row is 44 px, which leaves half a pixel more.
                    let half = i32::from(row.height == 44);
                    let mid = row.y + (row.height as i32 + half - 15) / 2;
                    icon(s, item.icon(), row.x + 9, mid, 15, mark);
                    view::label(
                        s,
                        row.x + 34,
                        LineBox::centred(14, row.y, row.height),
                        row.x + row.width as i32 - 9,
                        item.label(),
                        14,
                        ink,
                    );
                }
            })
        });
    }
}
