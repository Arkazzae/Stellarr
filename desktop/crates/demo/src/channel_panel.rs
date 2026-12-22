//! Channel index and thread navigation. Detached rows are addressed by their
//! channel and server IDs. Never splice search hits into the ordered cache.
use super::*;
mod access;
mod list;
pub(crate) mod materials;
mod threads;
pub(crate) use list::Target;
pub(crate) use materials::{bytes, extension};
use std::sync::Arc;
use stellarr_client::{
    Message as Wire,
    chat_ops::{Op, ResultView},
};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, LineBox, centred, in_input};
pub(super) use threads::Threads;
use view::label;

/// The web's tabs in their order.
pub(crate) const TABS: usize = 4;
pub(crate) fn tabs() -> [(&'static str, &'static str); TABS] {
    [
        (web!("room.tabSearch"), "search"),
        (web!("room.tabPinned"), "pin"),
        (web!("room.tabMedia"), "image"),
        (web!("room.tabLinks"), "link"),
    ]
}
const PANEL_WIDTH: u32 = 320;
const THREAD_WIDTH: u32 = 480;

#[derive(Default)]
struct Card {
    id: String,
    author: String,
    preview: String,
    stamp: String,
    raw: Option<Arc<Wire>>,
    /// Attachment names and link titles, as the web search result lists them.
    detail: String,
    tag: Option<&'static str>,
}
impl Card {
    /// A found message with all its words, which the list cuts after three
    /// lines.
    fn found(m: Wire) -> Self {
        let preview = words(&m.content);
        let empty = || web!("room.searchAttachment").into();
        let author = m.author.display_name.clone();
        Self::new(m, author, preview.unwrap_or_else(empty))
    }
    /// A pinned one in the line a reply quotes it by, up to 140 characters.
    /// A notice is `server`'s.
    fn pinned(m: Wire, server: &str) -> Self {
        let line = |text: &str| Some(alerts::line(text, 140)).filter(|line| !line.is_empty());
        let own = words(&m.content).and_then(|text| line(&text));
        let poll = || line(&m.poll.as_ref()?.question);
        let event = || line(&m.event.as_ref()?.name);
        let file = || (!m.attachments.is_empty()).then(|| web!("format.attachmentPreview").into());
        let preview = own.or_else(poll).or_else(event).or_else(file);
        let preview = preview.unwrap_or_else(|| web!("room.emptyMessage").into());
        let author = if m.author.id == "system" {
            server.to_owned()
        } else {
            m.author.display_name.clone()
        };
        Self::new(m, author, preview)
    }
    fn new(m: Wire, author: String, preview: String) -> Self {
        let local = stellarr_client::chat_ops::agenda::clock::stamp(&m.created_at);
        let detail = snippet(
            &m.attachments
                .iter()
                .map(|a| a.name.as_str())
                .chain(m.embeds.iter().map(|e| {
                    e.title
                        .as_deref()
                        .filter(|t| !t.is_empty())
                        .unwrap_or(&e.url)
                }))
                .collect::<Vec<_>>()
                .join(" · "),
        );
        Self {
            stamp: live::localized_stamp(&local).unwrap_or(local),
            id: m.id.clone(),
            author,
            preview,
            detail,
            tag: m.integration.as_ref().map(|i| match i.kind {
                stellarr_client::chat_ops::integration::Integration::Bot => {
                    web!("integration.tag.bot")
                }
                stellarr_client::chat_ops::integration::Integration::Webhook => {
                    web!("integration.tag.webhook")
                }
            }),
            raw: Some(Arc::new(m)),
        }
    }
}

/// As much of a message as the lists can show, its lines run together as on
/// the web, or none without words. A spoiler stays hidden.
fn words(text: &str) -> Option<String> {
    if text.contains("||") {
        return Some(snippet(text));
    }
    let start: String = text.chars().take(1000).collect();
    let line = start.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(line).filter(|line| !line.is_empty())
}

pub(super) fn snippet(text: &str) -> String {
    // Do not leak concealed text in the shorter, non-interactive preview.
    if text.contains("||") {
        return tr!(
            "Wiadomość ze spoilerem",
            "Spoiler message",
            "Nachricht mit Spoiler"
        )
        .into();
    }
    text.chars()
        .take(240)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// What of the thread reader has the keys.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keys {
    Field,
    Smiley,
    Elsewhere,
}
/// Targets of the thread reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Close,
    Expand,
    Discard,
    Format,
    Extras,
    Emoji,
    Style(Key),
    Send,
    /// The way back to the newest message.
    Latest,
    /// **Pokaż** on the bar of scheduled messages over the field.
    ShowScheduled,
    /// A button of the `n`th chip over the field.
    Chip(usize, crate::composer::chips::Part),
    /// The × on the chip of the draft's time.
    DropTime,
    /// Composer actions shared with the channel row.
    Tool(Control),
    /// A control of one of the messages, by its row there.
    Entry(Control),
}
impl Hit {
    /// A button of the formatting bar, by the channel's name for it.
    fn format(c: Control) -> Self {
        match c {
            Control::Style(key) => Self::Style(key),
            other => Self::Tool(other),
        }
    }
}

#[derive(Default)]
pub(super) struct ChannelPanel {
    pub open: bool,
    focused: bool,
    token: u64,
    busy: bool,
    /// The pending request is a next page.
    more: bool,
    /// Read the current list again: pins or a switched channel.
    catalogue_dirty: bool,
    /// The pending request replaces the list in place.
    refresh: bool,
    tab: usize,
    /// The tab to reopen. The web panel opens on pins until another is chosen.
    last: Option<usize>,
    /// The room the rows belong to.
    channel: usize,
    query: Draft,
    /// When the debounced search is due.
    due: Option<u64>,
    rows: Vec<Card>,
    items: Vec<materials::Item>,
    reader: Option<threads::Reader>,
    /// A thread to show once it is read.
    opening: Option<threads::Opening>,
    next: Option<Op>,
    error: Option<&'static str>,
    pin_error: Option<&'static str>,
    unpin: Option<String>,
    focus: Option<Target>,
    keyboard: bool,
    layout: list::Layout,
    scroll: u32,
    /// The scrollbar's thumb held, and how far below its top.
    grab: Option<i32>,
    down: Option<Target>,
    pressed: Option<Hit>,
    /// The button went down in the field's words and is still held.
    selecting: bool,
    pointer: Option<(i32, i32)>,
    /// The reader's button the keyboard is on; none while on the field.
    stop: Option<Hit>,
}
impl ChatScene {
    /// The pointer as the channel's messages see it, or as those of the open
    /// thread do, whose panel follows it by itself.
    pub(crate) fn pointed(&self, channel: bool) -> Option<(i32, i32)> {
        if channel {
            self.pointer
        } else {
            self.panel.pointer
        }
    }
}
impl ChannelPanel {
    pub(crate) fn reading(&self) -> bool {
        self.reader.is_some()
    }
    /// Follows the pointer while a layer over the panel takes its moves.
    pub(crate) fn point(&mut self, x: i32, y: i32) {
        self.pointer = Some((x, y));
    }
    /// Where the pointer last was over the panel.
    pub(crate) fn pointed(&self) -> Option<(i32, i32)> {
        self.pointer
    }
    /// The pointer left the window, or went onto something over the panel.
    pub(crate) fn unpoint(&mut self) {
        self.pointer = None;
        if let Some(reader) = &mut self.reader {
            reader.unpoint();
        }
    }
    /// Moves the keys in the reader, or takes them from it.
    pub(crate) fn keys(&mut self, to: Keys) {
        self.focused = to != Keys::Elsewhere;
        self.stop = (to == Keys::Smiley).then_some(Hit::Emoji);
    }
    fn dock_width(&self) -> u32 {
        if self.reading() {
            THREAD_WIDTH
        } else {
            PANEL_WIDTH
        }
    }
    pub(super) fn constrain(&self, g: &mut Geometry) {
        if self.docked(g.w) {
            g.view.width -= self.dock_width();
            g.viewport.width -= self.dock_width();
            g.text.width -= self.dock_width();
            g.field.width -= self.dock_width();
            g.query.width -= self.dock_width();
            g.send.x -= self.dock_width() as i32;
        }
    }
    fn request(&mut self, active: usize, op: Option<Op>) -> Action {
        self.token = self.token.wrapping_add(1);
        self.channel = active;
        self.busy = true;
        self.more = false;
        self.refresh = false;
        self.error = None;
        self.pressed = None;
        Action::Lookup(active, self.token, op)
    }
    /// Show a tab from its first page. The search tab asks for nothing until
    /// the query has two characters.
    fn load(&mut self, active: usize, tab: usize) -> Option<Action> {
        self.catalogue_dirty = false;
        self.due = None;
        self.tab = tab;
        self.last = Some(tab);
        self.scroll = 0;
        self.grab = None;
        self.rows.clear();
        self.items.clear();
        self.next = None;
        self.reader = None;
        self.opening = None;
        self.down = None;
        match list::first_page(tab, &self.query.body) {
            Some(op) => Some(self.request(active, Some(op))),
            None => {
                self.token = self.token.wrapping_add(1);
                self.channel = active;
                self.busy = false;
                self.error = None;
                None
            }
        }
    }
    /// Read the current tab again and replace its rows when they arrive.
    fn reload(&mut self, active: usize) -> Option<Action> {
        self.catalogue_dirty = false;
        let op = list::first_page(self.tab, &self.query.body)?;
        let action = self.request(active, Some(op));
        self.refresh = true;
        Some(action)
    }
    pub(crate) fn last_tab(&self) -> usize {
        self.last.unwrap_or(1)
    }
    /// Closing keeps the chosen tab and the search text, as on the web, and
    /// what the drawer shows while it slides away.
    fn clear(&mut self) {
        let old = std::mem::take(self);
        *self = Self {
            token: old.token,
            last: old.last,
            query: old.query,
            tab: old.tab,
            channel: old.channel,
            rows: old.rows,
            items: old.items,
            layout: old.layout,
            scroll: old.scroll,
            ..Self::default()
        };
    }
}
impl ChatScene {
    /// The header ends where the docked panel begins: both run full height.
    pub(super) fn header_end(&self) -> i32 {
        self.geometry.end()
    }
    pub(crate) fn panel_rect(&self) -> Rect {
        let g = &self.geometry;
        let y = 0;
        let (x, w) = if self.panel.docked(g.w) {
            (g.end(), self.panel.dock_width())
        } else if self.panel.expanded() {
            (g.view.x, g.view.width)
        } else {
            let width = self.panel.dock_width().min(g.view.width);
            (g.end() - width as i32, width)
        };
        Rect::new(x, y, w, g.h.saturating_sub(y as u32))
    }
    /// Whether a thread leaves nothing of the conversation in sight: one
    /// spread over the room, or a drawer as wide as the room itself.
    pub(super) fn room_covered(&self) -> bool {
        self.panel.reading()
            && !self.panel.docked(self.geometry.w)
            && self.panel_rect().width == self.geometry.view.width
    }
    /// Whether the panel or its thread, on top of the page, leaves neither
    /// the keyboard nor a reader anything of the room.
    pub(super) fn room_hidden(&self) -> bool {
        self.panel.open
            && !self.room_in_call()
            && !self.shell.drawer
            && !self.overlay()
            && !self.panel.docked(self.geometry.w)
            && self.panel_rect().width == self.geometry.view.width
    }
    pub(super) fn open_channel_panel(&mut self, tab: usize) {
        if self.no_text() || self.live.is_none() {
            return;
        }
        self.leave_call_view();
        if self.panel.reading() {
            self.close_channel_panel()
        }
        if self.geometry.w < 1280 {
            self.shell.drawer = false;
            self.shell.roster_drawer = false;
        }
        self.shell.search = false;
        self.shell.found = None;
        self.focus = Focus::default();
        self.preedit.clear();
        self.panel.open = true;
        self.panel.focused = true;
        self.panel.keyboard = false;
        self.panel.focus = Some(if tab == 0 {
            Target::Query
        } else {
            Target::Tab(tab)
        });
        if let Some(action) = self.panel.load(self.active, tab) {
            self.action = Some(action)
        }
        self.relayout();
    }
    pub(super) fn close_channel_panel(&mut self) {
        if self.panel.reader.is_some() {
            self.close_thread_tools();
            if self
                .images
                .gallery
                .as_ref()
                .is_some_and(|g| g.thread.is_some())
            {
                self.images.gallery = None;
            }
            self.gifs.close_picker();
            self.emoji = Default::default();
            self.preedit.clear()
        }
        self.panel.clear();
        // Its row in the rail goes with it unless the list was open.
        if let Some(Control::ThreadRow(i, n)) = self.focus.focused
            && n >= self.listed_threads(i)
        {
            self.focus.focused = None
        }
        self.relayout()
    }
    /// Shows message `id` of text channel `channel` in the transcript, as the
    /// web's `useJumpTo` does: the channel opens first when another is on
    /// screen, then the message's block is centred and washed in the accent
    /// for 1.2 s. A message older than the loaded history loads up to five
    /// older pages first. Opening another channel drops the jump. A docked
    /// panel stays open, the drawer below 1280 px closes, as on the web.
    ///
    /// Call it while handling an event. A channel switch or an older page
    /// leaves through the action slot, which the app reads after `event`
    /// returns and after each snapshot.
    pub fn jump_to(&mut self, channel: usize, id: String) {
        if self.no_text() || self.live.is_none() || channel >= self.rooms.len() {
            return;
        }
        self.panel.error = None;
        self.leave_call_view();
        if channel != self.active {
            self.focus.focused = Some(Control::Channel(channel));
            self.activate(Control::Channel(channel));
            if let Some(l) = &mut self.live
                && self.active == channel
            {
                l.reading.jump = Some((id, reading::JUMP_PAGES));
            }
        } else if !self.reveal(&id) {
            self.seek(id);
        }
    }
    /// A jump that cannot land says why, in the panel it came from or under
    /// the composer.
    pub(super) fn jump_failed(&mut self, message: &'static str) {
        if self.panel.open && !self.panel.reading() {
            self.panel.error = Some(message);
            self.reflow_panel();
        } else {
            self.notice(message);
        }
    }
    pub fn next_history_page(&mut self) -> Option<(usize, u64)> {
        if let Some(Action::Lookup(i, token, None)) = &self.action {
            let result = (*i, *token);
            self.action = None;
            Some(result)
        } else {
            None
        }
    }
    pub fn lookup_result(&mut self, i: usize, token: u64, result: ResultView) {
        if self.older_token(i, token) {
            self.older_result(result);
            return;
        }
        let Some(result) = self.thread_opens(i, token, result) else {
            return;
        };
        let p = &mut self.panel;
        if !p.open || !p.busy || i != self.active || token != p.token {
            return;
        }
        p.busy = false;
        p.pressed = None;
        if p.reader.is_some() {
            self.thread_result(result);
            return;
        }
        match result {
            ResultView::Rows(rows, next) => self.panel_rows(rows, next),
            ResultView::Error(message) => {
                p.more = false;
                p.error = Some(language::worker_message(message));
                self.reflow_panel()
            }
            ResultView::Done => {}
            _ => {
                p.error = Some(tr!(
                    "Nieprawidłowa odpowiedź serwera.",
                    "Invalid server response.",
                    "Ungültige Serverantwort."
                ));
                self.reflow_panel()
            }
        }
    }
}
#[cfg(test)]
mod tests;
