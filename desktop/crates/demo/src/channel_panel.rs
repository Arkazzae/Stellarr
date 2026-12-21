//! Channel index and thread navigation. Detached rows are addressed by their
//! channel and server IDs. Never splice search hits into the ordered cache.
use super::*;
mod threads;
use std::sync::Arc;
use stellarr_client::{
    Message as Wire,
    chat_ops::{Op, ResultView},
};
use stellarr_ui::icons::draw as icon;
pub(super) use threads::{RowTarget, Threads};
use view::label;

fn tabs() -> [(&'static str, &'static str); 5] {
    [
        (tr!("Wyszukaj", "Search", "Suche"), "search"),
        (web!("room.tabPinned"), "pin"),
        (web!("room.tabMedia"), "image"),
        (web!("room.tabLinks"), "link"),
        (tr!("Wątki", "Threads", "Threads"), "thread"),
    ]
}
const PANEL_WIDTH: u32 = 320;
const THREAD_WIDTH: u32 = 480;
const CARD: i32 = 86;

struct Card {
    id: String,
    author: String,
    preview: String,
    stamp: String,
    highlight: std::ops::Range<usize>,
    raw: Option<Arc<Wire>>,
}
impl Card {
    fn message(m: Wire, query: &str) -> Self {
        let text = if !m.content.is_empty() {
            m.content.as_str()
        } else if let Some(p) = &m.poll {
            &p.question
        } else if let Some(a) = m.attachments.first() {
            &a.name
        } else {
            web!("dm.attachment")
        };
        let local = stellarr_client::chat_ops::agenda::clock::stamp(&m.created_at);
        let (preview, highlight) = excerpt(text, query);
        Self {
            stamp: live::localized_stamp(&local).unwrap_or(local),
            id: m.id.clone(),
            author: m.author.display_name.clone(),
            preview,
            highlight,
            raw: Some(Arc::new(m)),
        }
    }
}

// Lowercase can expand a single scalar (İ → i + combining dot).
// Map the match back to the original range before clipping a long excerpt.
fn excerpt(text: &str, query: &str) -> (String, std::ops::Range<usize>) {
    if query.is_empty() || text.contains("||") {
        return (snippet(text), 0..0);
    }
    let clean = text.replace(char::is_control, " ");
    let text = clean.as_str();
    let lower: String = text.chars().flat_map(char::to_lowercase).collect();
    let Some(start) = lower.find(query) else {
        return (snippet(text), 0..0);
    };
    let mut offset = 0;
    let mut at = None;
    for (i, c) in text.char_indices() {
        offset += c.to_lowercase().map(char::len_utf8).sum::<usize>();
        if offset > start {
            at.get_or_insert(i);
        }
        if offset >= start + query.len() {
            let at = at.unwrap();
            let from = if i < 220 && width(&text[..i + c.len_utf8()], 14) < 425 {
                0
            } else {
                text[..at].char_indices().rev().nth(9).map_or(0, |(i, _)| i)
            };
            let mut preview = if from > 0 {
                String::from("…")
            } else {
                String::new()
            };
            let a = preview.len() + at - from;
            preview.push_str(&snippet(&text[from..]));
            let b = (a + i + c.len_utf8() - at).min(preview.len());
            return (preview, a..b);
        }
    }
    (snippet(text), 0..0)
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    Close,
    Tab(usize),
    Query,
    Submit,
    Entry(usize),
    Detail(usize),
    More,
    Expand,
    Discard,
    Format,
    Extras,
    Emoji,
    Style(Key),
    Send,
}

#[derive(Default)]
pub(super) struct ChannelPanel {
    pub open: bool,
    focused: bool,
    token: u64,
    busy: bool,
    catalogue_dirty: bool,
    tab: usize,
    query: Draft,
    searched: String,
    rows: Vec<Card>,
    reader: Option<threads::Reader>,
    next: Option<Op>,
    error: Option<&'static str>,
    selected: Option<usize>,
    first: usize,
    pressed: Option<Hit>,
    pointer: Option<(i32, i32)>,
}
impl ChannelPanel {
    pub(crate) fn reading(&self) -> bool {
        self.reader.is_some()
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
            g.viewport.width -= self.dock_width();
            g.text.width -= self.dock_width();
            g.field.width -= self.dock_width();
            g.query.width -= self.dock_width();
            g.send.x -= self.dock_width() as i32;
        }
    }
    fn request(&mut self, active: usize, op: Option<Op>) -> Action {
        self.token = self.token.wrapping_add(1);
        self.busy = true;
        self.error = None;
        self.pressed = None;
        Action::Lookup(active, self.token, op)
    }
    fn load(&mut self, active: usize, tab: usize) -> Action {
        self.catalogue_dirty = false;
        self.tab = tab;
        self.first = 0;
        self.selected = None;
        self.rows.clear();
        self.next = None;
        self.reader = None;
        self.searched = if tab == 0 {
            self.query
                .body
                .trim()
                .chars()
                .flat_map(char::to_lowercase)
                .collect()
        } else {
            String::new()
        };
        let op = match tab {
            1 => Op::Pins,
            4 => Op::Threads,
            _ => Op::Index {
                kind: match tab {
                    2 => "media",
                    3 => "links",
                    _ => "all",
                },
                query: if tab == 0 {
                    self.query.body.trim().into()
                } else {
                    String::new()
                },
                cursor: None,
            },
        };
        self.request(active, Some(op))
    }
    fn clear(&mut self) {
        let token = self.token;
        *self = Self {
            token,
            ..Self::default()
        };
    }
    fn visible(&self, r: Rect) -> usize {
        (r.height.saturating_sub(184) / CARD as u32).max(1) as usize
    }
    fn hit(&self, r: Rect) -> Option<Hit> {
        let (px, py) = self.pointer?;
        if !r.contains(px, py) {
            return None;
        }
        let (x, y) = (px - r.x, py - r.y);
        let width = r.width as i32;
        if y < 42 {
            return (x >= width - 42).then_some(Hit::Close);
        }
        if y < 84 {
            return Some(Hit::Tab((x * 5 / width) as usize));
        }
        if y < 130 {
            return if self.tab == 0 && x < width - 52 {
                Some(Hit::Query)
            } else {
                Some(Hit::Submit)
            };
        }
        if y >= r.height as i32 - 46 {
            return if self.next.is_some() {
                Some(Hit::More)
            } else {
                None
            };
        }
        let offset = ((y - 130) / CARD) as usize;
        let i = self.first + offset;
        if offset >= self.visible(r) || i >= self.rows.len() {
            return None;
        }
        Some(if x >= width - 46 && self.rows[i].raw.is_some() {
            Hit::Detail(i)
        } else {
            Hit::Entry(i)
        })
    }
}
impl ChatScene {
    pub(super) fn header_end(&self) -> i32 {
        let g = &self.geometry;
        g.end()
            + if !self.panel.reading() && self.panel.docked(g.w) {
                PANEL_WIDTH as i32
            } else {
                0
            }
    }
    pub(crate) fn panel_rect(&self) -> Rect {
        let g = &self.geometry;
        let y = if self.panel.reading() { 0 } else { TOP } + self.voice_inset() as i32;
        let (x, w) = if self.panel.docked(g.w) {
            (g.end(), self.panel.dock_width())
        } else if self.panel.reading() {
            (g.viewport.x, g.viewport.width)
        } else {
            let width = PANEL_WIDTH.min(g.viewport.width);
            (g.end() - width as i32, width)
        };
        Rect::new(x, y, w, g.h.saturating_sub(y as u32))
    }
    pub(super) fn open_channel_panel(&mut self, tab: usize) {
        if self.no_text() || self.live.is_none() {
            return;
        }
        self.shell.search = false;
        self.shell.found = None;
        self.focus = Focus::default();
        self.preedit.clear();
        self.panel.open = true;
        self.panel.focused = true;
        self.action = Some(self.panel.load(self.active, tab));
        self.relayout();
    }
    pub(super) fn close_channel_panel(&mut self) {
        if self.panel.reader.is_some() {
            self.threads.keep_drafts();
            self.close_thread_tools();
            if self
                .images
                .gallery
                .as_ref()
                .is_some_and(|g| g.thread.is_some())
            {
                self.images.gallery = None;
            }
            self.gifs.close();
            self.emoji = Default::default();
            self.preedit.clear()
        }
        self.panel.clear();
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
        if self.threads.rail_token(i, token) {
            self.rail_result(result);
            return;
        }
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
            ResultView::Rows(rows, next) => {
                let mut ids = p
                    .rows
                    .iter()
                    .map(|r| r.id.clone())
                    .collect::<std::collections::HashSet<_>>();
                p.rows.extend(
                    rows.into_iter()
                        .filter(|m| ids.insert(m.id.clone()))
                        .map(|m| Card::message(m, &p.searched)),
                );
                p.next = next;
            }
            ResultView::Threads(threads) => {
                p.rows = self.threads.cards(i, threads);
                p.first = p.first.min(p.rows.len().saturating_sub(1));
                p.selected = None;
            }
            ResultView::Error(message) => p.error = Some(language::worker_message(message)),
            ResultView::Done => {}
            _ => {
                p.error = Some(tr!(
                    "Nieprawidłowa odpowiedź serwera.",
                    "Invalid server response.",
                    "Ungültige Serverantwort."
                ))
            }
        }
    }

    fn panel_hit(&mut self, hit: Hit) {
        let p = &mut self.panel;
        match hit {
            Hit::Close => self.close_channel_panel(),
            Hit::Tab(tab) => self.action = Some(p.load(self.active, tab)),
            Hit::Query => p.selected = None,
            Hit::Submit => self.action = Some(p.load(self.active, p.tab)),
            _ if p.busy => {}
            Hit::More => {
                if let Some(op) = p.next.clone() {
                    self.action = Some(p.request(self.active, Some(op)))
                }
            }
            Hit::Extras
            | Hit::Discard
            | Hit::Expand
            | Hit::Send
            | Hit::Format
            | Hit::Emoji
            | Hit::Style(_) => {
                unreachable!()
            }
            Hit::Detail(i) => {
                if let Some(m) = p.rows.get(i).and_then(|r| r.raw.clone()) {
                    self.tools.detail(m, &self.shell)
                }
            }
            Hit::Entry(i) => {
                let Some(row) = p.rows.get(i) else { return };
                let id = row.id.clone();
                if row.raw.is_none() {
                    self.open_thread(self.active, id, true);
                    return;
                }
                self.jump_to(self.active, id)
            }
        }
    }
}
impl ChatScene {
    pub(super) fn channel_panel_event(&mut self, e: &Event) -> bool {
        if !self.panel.open {
            return false;
        }
        let r = self.panel_rect();
        if self.panel.reader.is_some() {
            return self.thread_event(e, r);
        }
        let p = &mut self.panel;
        if let Event::Move(x, y) = e {
            p.pointer = Some((*x, *y));
        }
        let inside = p.pointer.is_some_and(|(x, y)| r.contains(x, y));
        let compact = self.geometry.w < 1280;
        let mut action = None;
        match e {
            Event::Leave | Event::Blur => {
                p.pointer = None;
                p.pressed = None;
                return false;
            }
            Event::Move(..) => {
                if !inside && !compact {
                    return false;
                }
                self.pointer = None;
                self.focus.hovered = None;
            }
            Event::Down if !inside => {
                p.focused = false;
                if compact {
                    self.close_channel_panel();
                    return true;
                }
                return false;
            }
            Event::Down => {
                p.focused = true;
                self.focus = Focus::default();
                p.pressed = p.hit(r)
            }
            Event::Up => {
                let pressed = p.pressed.take();
                if !inside && pressed.is_none() {
                    return compact;
                }
                if pressed == p.hit(r) {
                    action = pressed
                }
            }
            Event::Scroll(d) => {
                if !inside && !compact {
                    return false;
                }
                let max = p.rows.len().saturating_sub(p.visible(r));
                p.first = p.first.saturating_add_signed(d.signum() as isize).min(max);
            }
            Event::Key(Key::Escape) => action = Some(Hit::Close),
            _ if !p.focused => return false,
            Event::Tab { reverse } => {
                action = Some(Hit::Tab((p.tab + if *reverse { 4 } else { 1 }) % 5))
            }
            Event::Key(Key::Right | Key::Left) if p.tab != 0 || p.selected.is_some() => {
                action = Some(Hit::Tab(
                    (p.tab
                        + if matches!(e, Event::Key(Key::Right)) {
                            1
                        } else {
                            4
                        })
                        % 5,
                ))
            }
            Event::Key(Key::Enter) => {
                action = Some(match p.selected {
                    Some(i) if i < p.rows.len() => Hit::Entry(i),
                    Some(_) => Hit::More,
                    None => Hit::Submit,
                })
            }
            Event::Key(Key::Up | Key::Down) => {
                let count = p.rows.len() + usize::from(p.next.is_some());
                if count > 0 {
                    p.selected = if matches!(e, Event::Key(Key::Up)) {
                        p.selected.and_then(|i| i.checked_sub(1))
                    } else {
                        Some(p.selected.map_or(0, |i| (i + 1).min(count - 1)))
                    };
                    let i = p
                        .selected
                        .unwrap_or_default()
                        .min(p.rows.len().saturating_sub(1));
                    p.first = p.first.min(i).max((i + 1).saturating_sub(p.visible(r)));
                }
            }
            Event::Key(Key::SelectAll) if p.tab == 0 => {
                p.query.anchor = Some(0);
                p.query.caret = p.query.body.len();
            }
            Event::Key(key) if p.tab == 0 => {
                p.query.edit(*key);
                p.selected = None;
            }
            Event::Text(text) if p.tab == 0 => {
                let input = text
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(256)
                    .collect::<String>();
                if p.query.body.len() - p.query.selection().len() + input.len() <= 512 {
                    p.query.insert(&input)
                }
                p.selected = None;
            }
            _ => {}
        }
        if let Some(hit) = action {
            self.panel_hit(hit)
        }
        true
    }
    pub(super) fn paint_channel_panel(&self, s: &mut Surface) {
        if !self.panel.open {
            return;
        }
        let p = &self.panel;
        let r = self.panel_rect();
        if let Some(reader) = &p.reader {
            self.paint_thread(s, r, reader);
            return;
        }
        if self.geometry.w < 1280 {
            let v = self.geometry.viewport;
            s.fill(
                Rect::new(v.x, r.y, v.width, r.height),
                Color::rgba(0, 0, 0, 100),
            )
        }
        let x = r.x;
        let end = x + r.width as i32;
        let y = r.y;
        let hover = p.hit(r);
        s.with_clip(r, |s| {
            s.fill(r, PANEL);
            s.fill(Rect::new(x, y, 1, r.height), LINE);
            label(s, x + 16, y + 11, end - 48, tabs()[p.tab].0, 16, INK);
            icon(
                s,
                "x",
                end - 30,
                y + 12,
                18,
                if hover == Some(Hit::Close) {
                    LILAC
                } else {
                    BODY
                },
            );
            for (i, (_, name)) in tabs().iter().enumerate() {
                let at = x + (r.width as i32 * i as i32) / 5;
                let w = r.width / 5;
                if p.tab == i || hover == Some(Hit::Tab(i)) {
                    s.rounded(Rect::new(at + 4, y + 43, w.saturating_sub(8), 34), 8, SOFT)
                }
                icon(
                    s,
                    name,
                    at + w as i32 / 2 - 9,
                    y + 51,
                    18,
                    if p.tab == i { LILAC } else { BODY },
                )
            }
            let field = Rect::new(x + 10, y + 86, r.width.saturating_sub(20), 34);
            s.rounded(field, 9, FIELD);
            if p.tab == 0 {
                let b = Rect::new(x + 20, y + 92, r.width.saturating_sub(78), 23);
                s.with_clip(b, |s| {
                    let pen = width(&p.query.body[..p.query.caret], 15) as i32;
                    let origin = b.x - (pen - b.width as i32 + 3).max(0);
                    if p.query.body.is_empty() {
                        draw(
                            s,
                            b.x,
                            b.y,
                            tr!("Szukaj w kanale", "Search channel", "Im Kanal suchen"),
                            15,
                            DIM,
                        )
                    } else {
                        draw(s, origin, b.y, &p.query.body, 15, INK)
                    }
                    if p.focused && p.selected.is_none() {
                        s.fill(Rect::new(origin + pen, b.y, 1, 20), LILAC)
                    }
                });
                icon(s, "search", end - 38, y + 94, 17, LILAC);
            } else {
                label(
                    s,
                    x + 20,
                    y + 93,
                    end - 18,
                    tr!("Odśwież listę", "Refresh list", "Liste aktualisieren"),
                    14,
                    LILAC,
                )
            }
            for (offset, card) in p.rows.iter().skip(p.first).take(p.visible(r)).enumerate() {
                let at = y + 130 + offset as i32 * CARD;
                let i = p.first + offset;
                let active = p.selected == Some(i)
                    || matches!(hover,Some(Hit::Entry(j)|Hit::Detail(j)) if j==i);
                let b = Rect::new(x + 9, at, r.width.saturating_sub(18), CARD as u32 - 6);
                s.rounded(b, 9, if active { SOFT } else { FIELD });
                let date_x = end - 46 - width(&card.stamp, 12).min(134) as i32;
                label(s, x + 19, at + 8, date_x - 6, &card.author, 14, LILAC);
                label(s, date_x, at + 10, end - 42, &card.stamp, 12, DIM);
                if card.raw.is_some() {
                    icon(s, "dots", end - 34, at + 9, 16, BODY)
                }
                for (line, value) in wrap(&card.preview, 14, r.width.saturating_sub(64))
                    .take(2)
                    .enumerate()
                {
                    let y = at + 30 + line as i32 * 20;
                    label(s, x + 19, y, end - 43, value, 14, INK);
                    let base = value.as_ptr() as usize - card.preview.as_ptr() as usize;
                    let a = card.highlight.start.saturating_sub(base);
                    let b = card.highlight.end.saturating_sub(base).min(value.len());
                    if a < b {
                        let dx = width(&value[..a], 14);
                        let rect = Rect::new(
                            x + 19 + dx as i32,
                            y,
                            width(&value[..b], 14).saturating_sub(dx),
                            19,
                        );
                        s.with_clip(rect, |s| {
                            s.fill(rect, BRAND);
                            draw(s, x + 19, y, value, 14, ON_BRAND);
                        })
                    }
                }
            }
            let bottom = r.y + r.height as i32 - 36;
            let info = if p.busy {
                web!("common.loading")
            } else if let Some(e) = p.error {
                e
            } else if p.next.is_some() {
                tr!("Wczytaj więcej", "Load more", "Mehr laden")
            } else if p.rows.is_empty() {
                web!("friends.queryEmptyTitle")
            } else {
                tr!(
                    "Enter · Pokaż wiadomość",
                    "Enter · Show message",
                    "Enter · Nachricht zeigen"
                )
            };
            if p.selected == Some(p.rows.len()) {
                s.rounded(
                    Rect::new(x + 9, bottom - 5, r.width.saturating_sub(18), 30),
                    7,
                    SOFT,
                )
            }
            label(
                s,
                x + 15,
                bottom,
                end - 12,
                info,
                13,
                if p.error.is_some() { RED } else { BODY },
            );
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn scene(w: u32, h: u32) -> ChatScene {
        ChatScene::connected(
            w,
            h,
            "Klub Nocny".into(),
            "Ja".into(),
            vec!["ogólny".into(), "wypady".into()],
        )
    }
    fn hit(id: &str, text: &str) -> Wire {
        let mut m = Wire {
            id: id.into(),
            content: text.into(),
            created_at: "2026-01-03T13:15:00Z".into(),
            ..Wire::default()
        };
        m.author.display_name = "Mira Lis".into();
        m
    }
    fn token(c: &mut ChatScene) -> u64 {
        let Some(Action::Lookup(0, token, _)) = c.take_action() else {
            panic!()
        };
        token
    }
    #[test]
    fn submitted_search_keeps_unicode_ranges_across_pages_and_masks_spoilers() {
        let mut c = scene(1280, 720);
        c.open_channel_panel(0);
        c.event(Event::Text("ŻÓŁĆ".into()), 0);
        c.event(Event::Key(Key::Enter), 0);
        let n = token(&mut c);
        c.event(Event::Text(" nowe".into()), 0);
        let mut text = "İ… \u{85}".repeat(120);
        text.push_str("Żółć! ŻÓŁĆ");
        c.lookup_result(
            0,
            n,
            ResultView::Rows(
                vec![hit("a", &text), hit("a", &text), hit("b", "||ŻÓŁĆ||")],
                None,
            ),
        );
        assert_eq!(c.panel.rows.len(), 2);
        let row = &c.panel.rows[0];
        assert_eq!(&row.preview[row.highlight.clone()], "Żółć");
        assert!(row.stamp.contains("sty"));
        assert!(!c.panel.rows[1].preview.contains("ŻÓŁĆ"));
    }
    #[test]
    fn panel_reflows_at_desktop_width_ignores_stale_requests_and_keeps_drafts() {
        for width in [320, 980, 1279, 1280, 1440] {
            let mut c = scene(width, 720);
            let before = c.geometry.viewport.width;
            c.event(Event::Text("Szkic".into()), 0);
            c.activate(Control::History);
            assert_eq!(
                c.geometry.viewport.width + if width >= 1280 { 320 } else { 0 },
                before
            );
            let first = token(&mut c);
            c.event(Event::Tab { reverse: false }, 0);
            let pins = token(&mut c);
            c.lookup_result(0, first, ResultView::Rows(vec![hit("wrong", "Nie")], None));
            assert!(c.panel.rows.is_empty());
            c.lookup_result(0, pins, ResultView::Rows(vec![hit("a", "Tak")], None));
            assert_eq!(c.panel.rows[0].id, "a");
            c.draw(&mut Surface::new(width, 720));
            c.event(Event::Key(Key::Escape), 0);
            assert_eq!(c.geometry.viewport.width, before);
            assert_eq!(c.room().draft.body, "Szkic");
        }
    }
    #[test]
    fn jump_is_id_based_bounded_and_cancelled_when_switching() {
        let mut c = scene(1280, 720);
        c.live.as_mut().unwrap().older = true;
        c.open_channel_panel(1);
        let t = token(&mut c);
        c.lookup_result(0, t, ResultView::Rows(vec![hit("old", "Dawno temu")], None));
        c.panel_hit(Hit::Entry(0));
        for _ in 0..5 {
            let (_, n) = c.next_history_page().unwrap();
            c.lookup_result(0, n, ResultView::Done);
        }
        assert!(c.panel.error.is_some());
        assert!(c.next_history_page().is_none());
        c.panel_hit(Hit::Entry(0));
        let (_, n) = c.next_history_page().unwrap();
        c.snapshot(
            0,
            [Message {
                raw: None,
                id: "old",
                name: "Jan",
                author_id: "jan",
                created_at: "12:00",
                content: "Dawno temu",
                edited: false,
                own: false,
                reply: None,
                likes: 0,
                liked: false,
            }],
            false,
        );
        c.lookup_result(0, n, ResultView::Done);
        // The docked panel stays beside the transcript, which washes the hit.
        assert!(c.flash(0).is_some() && c.shell.found.is_none());
        assert!(c.panel.open && c.panel.error.is_none());
        c.open_channel_panel(0);
        let old = token(&mut c);
        c.activate(Control::Channel(1));
        c.lookup_result(0, old, ResultView::Rows(vec![hit("wrong", "Nie")], None));
        assert!(!c.panel.open);
        assert!(c.panel.rows.is_empty());
    }
    #[test]
    fn jumps_keep_the_docked_panel_open_and_close_the_drawer() {
        for (width, docked) in [(1280, true), (1440, true), (1279, false), (980, false)] {
            let mut c = scene(width, 720);
            c.snapshot(
                0,
                [Message {
                    raw: None,
                    id: "a",
                    name: "Jan",
                    author_id: "jan",
                    created_at: "12:00",
                    content: "Tak",
                    edited: false,
                    own: false,
                    reply: None,
                    likes: 0,
                    liked: false,
                }],
                false,
            );
            c.open_channel_panel(1);
            let t = token(&mut c);
            c.lookup_result(0, t, ResultView::Rows(vec![hit("a", "Tak")], None));
            c.panel_hit(Hit::Entry(0));
            // As on the web: the docked panel stays beside the transcript, the
            // drawer gets out of the way of the message it found.
            assert!(c.flash(0).is_some());
            assert_eq!(c.panel.open, docked);
            assert!(c.take_action().is_none());
        }
    }
    #[test]
    #[ignore = "writes synthetic panel previews to STELLARR_PREVIEW_DIR"]
    fn preview_panel() {
        use std::io::Write;
        let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
        for (w, h) in [(320, 640), (1280, 800)] {
            let mut c = scene(w, h);
            c.status("Połączono");
            c.rooms[0].messages = fixture::messages(1, 10);
            let heights = c.rooms[0]
                .messages
                .iter()
                .map(|r| r.height(c.geometry.column(), c.appearance.style))
                .collect::<Vec<_>>();
            c.rooms[0].timeline = Timeline::new(&heights, c.geometry.viewport.height);
            c.open_channel_panel(0);
            c.event(Event::Text("spacer".into()), 0);
            c.event(Event::Key(Key::Enter), 0);
            let t = token(&mut c);
            c.lookup_result(
                0,
                t,
                ResultView::Rows(
                    vec![
                        hit(
                            "a",
                            "W końcu widać gwiazdy! Kto idzie dziś na nocny spacer?",
                        ),
                        hit("b", "Spotkajmy się o 20:30, potem spacer do obserwatorium."),
                    ],
                    None,
                ),
            );
            c.event(Event::Key(Key::Down), 0);
            let mut surface = Surface::new(w, h);
            c.draw(&mut surface);
            let mut out = std::io::BufWriter::new(
                std::fs::File::create(dir.join(format!("channel-panel-{w}.ppm"))).unwrap(),
            );
            write!(out, "P6\n{w} {h}\n255\n").unwrap();
            for p in surface.pixels().as_chunks::<4>().0 {
                out.write_all(&p[..3]).unwrap()
            }
        }
    }
}
