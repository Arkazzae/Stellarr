//! The inbox as the web's card hanging off the bell: a header with the unread
//! count and "mark all read", rows that open their channel, event or
//! invitation, a tick and a bin beside each row, and older pages below.
//! Rows change in place, so scroll and loaded pages survive every reply.
//! A second tab holds the author's scheduled messages, counted as soon as
//! the inbox opens.
use super::*;
use queue::{Queue, Source};
use stellarr_client::chat_ops::agenda::{Inbox as Page, Notification, clock::Timestamp};
use stellarr_ui::text::centred;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::chat_ops) enum Spot {
    MarkAll,
    Close,
    /// Notices, or the scheduled messages.
    Tab(bool),
    Row(usize),
    Tick(usize),
    Trash(usize),
    Older,
}
#[derive(Debug, PartialEq, Eq)]
enum Pending {
    /// Marks a row read, then opens it when asked.
    Read(String, bool),
    Delete(String),
    ReadAll,
    Older,
}
#[derive(Default)]
pub(in crate::chat_ops) struct Inbox {
    pub items: Vec<Notification>,
    pub unread: u64,
    older: Option<u64>,
    pub focus: Option<Spot>,
    scroll: u32,
    down: Option<Spot>,
    pending: Option<Pending>,
    /// Tests hold the clock still.
    pub now: Option<Timestamp>,
    /// Until the first page arrives.
    pub loading: bool,
    /// The scheduled messages' tab is open.
    pub scheduled: bool,
    /// The account's scheduled messages, once read.
    pub queue: Option<Box<Queue>>,
}
const WIDTH: u32 = 390;
pub(super) const HEAD: u32 = 48;
/// The row of tabs under the header.
pub(super) const TABS: u32 = 42;
const TOOL: u32 = 26;
const OLDER: u32 = 42;
const EMPTY: u32 = 148;

/// Polish counts take one of three forms; English and German take two.
fn form(n: i64) -> usize {
    if n == 1 {
        0
    } else if language::current() == language::Locale::Pl
        && (2..=4).contains(&(n % 10))
        && !(12..=14).contains(&(n % 100))
    {
        1
    } else {
        2
    }
}
/// "przed chwilą", "5 minut temu", "wczoraj", "3 dni temu", then the date.
pub(in crate::chat_ops) fn ago(at: &str, now: Timestamp) -> String {
    let Some(then) = clock::parse(at) else {
        return String::new();
    };
    let seconds = (now.as_second() - then.as_second()).max(0);
    let (minutes, hours) = (seconds / 60, seconds / 3600);
    let days = hours / 24;
    if seconds < 60 {
        return web!("format.agoJustNow").into();
    }
    if minutes < 60 {
        return match form(minutes) {
            0 => tr_fmt!(
                "{minutes} minutę temu",
                "{minutes} minute ago",
                "vor {minutes} Minute"
            ),
            1 => tr_fmt!(
                "{minutes} minuty temu",
                "{minutes} minutes ago",
                "vor {minutes} Minuten"
            ),
            _ => tr_fmt!(
                "{minutes} minut temu",
                "{minutes} minutes ago",
                "vor {minutes} Minuten"
            ),
        };
    }
    if hours < 24 {
        return match form(hours) {
            0 => tr_fmt!(
                "{hours} godzinę temu",
                "{hours} hour ago",
                "vor {hours} Stunde"
            ),
            1 => tr_fmt!(
                "{hours} godziny temu",
                "{hours} hours ago",
                "vor {hours} Stunden"
            ),
            _ => tr_fmt!(
                "{hours} godzin temu",
                "{hours} hours ago",
                "vor {hours} Stunden"
            ),
        };
    }
    if days == 1 {
        return web!("format.agoYesterday").into();
    }
    if days < 30 {
        return tr_fmt!("{days} dni temu", "{days} days ago", "vor {days} Tagen");
    }
    let day = clock::wall(then, &clock::zone()).date;
    let date = clock::day_month(day, language::current());
    format!("{date} {}", day.year())
}
/// The two tabs under the header, with how many scheduled messages there
/// are once that is known.
pub(super) fn tabs(inbox: &Inbox, x: i32, y: i32) -> [(Rect, &'static str, Option<usize>); 2] {
    let count = inbox
        .queue
        .as_ref()
        .map(|q| q.rows.len())
        .filter(|n| *n > 0);
    let (first, second) = (web!("notifications.title"), web!("scheduled.title"));
    let w0 = width(first, 13) + 20;
    let w1 = width(second, 13) + 20 + count.map_or(0, |n| width(&n.to_string(), 13) + 6);
    let a = Rect::new(x + 10, y + 6, w0, 30);
    let b = Rect::new(a.x + w0 as i32 + 4, y + 6, w1, 30);
    [(a, first, None), (b, second, count)]
}
/// The header's count, as the web caps it.
fn badge(count: u64) -> String {
    if count > 99 {
        "99+".into()
    } else {
        count.to_string()
    }
}
impl Inbox {
    pub(in crate::chat_ops) fn loading() -> Self {
        Self {
            loading: true,
            ..Self::default()
        }
    }
    fn now(&self) -> Timestamp {
        self.now.unwrap_or_else(Timestamp::now)
    }
    /// Takes a page: an older one goes below, the first one replaces the
    /// top and keeps the older pages already loaded.
    pub(in crate::chat_ops) fn merge(&mut self, page: Page) {
        self.loading = false;
        self.unread = page.unread_count;
        if self.pending == Some(Pending::Older) {
            self.pending = None;
            let known: Vec<String> = self.items.iter().map(|n| n.id.clone()).collect();
            self.items
                .extend(page.items.into_iter().filter(|n| !known.contains(&n.id)));
            self.older = page.next_before_sequence;
            return;
        }
        let fresh: Vec<String> = page.items.iter().map(|n| n.id.clone()).collect();
        let floor = page.items.iter().map(|n| n.sequence).min();
        let first_page = page.items.len();
        let kept: Vec<Notification> = match floor {
            Some(floor) if self.items.len() > first_page => std::mem::take(&mut self.items)
                .into_iter()
                .filter(|n| n.sequence < floor && !fresh.contains(&n.id))
                .collect(),
            _ => vec![],
        };
        if kept.is_empty() {
            self.older = page.next_before_sequence;
        }
        self.items = page.items;
        self.items.extend(kept);
        let last = self.items.len().saturating_sub(1);
        self.focus = self.focus.map(|f| match f {
            Spot::Row(i) | Spot::Tick(i) | Spot::Trash(i) if i > last => Spot::Close,
            f => f,
        });
    }
    fn index(&self, id: &str) -> Option<usize> {
        self.items.iter().position(|n| n.id == id)
    }
    fn mark_read(&mut self, i: usize, at: Option<String>) {
        if let Some(n) = self.items.get_mut(i)
            && n.read_at.is_none()
        {
            n.read_at =
                Some(at.unwrap_or_else(|| self.now.unwrap_or_else(Timestamp::now).to_string()));
            self.unread = self.unread.saturating_sub(1);
        }
    }
    /// What pressing a row does, as on the web: a channel the reader can
    /// see, an invitation, or an event.
    fn opens(&self, i: usize) -> bool {
        let Some(n) = self.items.get(i) else {
            return false;
        };
        let Some(t) = n.target.as_deref() else {
            return false;
        };
        match t.kind.as_str() {
            "channel" => n.channel_index.is_some(),
            "server-invite" => t.invite_code.is_some(),
            "event" => t.event_id.is_some(),
            _ => false,
        }
    }
    /// Keyboard order: the header, then each row with its tools, then older.
    fn spots(&self) -> Vec<Spot> {
        let mut list = vec![];
        if self.unread > 0 {
            list.push(Spot::MarkAll)
        }
        list.extend([Spot::Close, Spot::Tab(false), Spot::Tab(true)]);
        for (i, n) in self.items.iter().enumerate() {
            if self.opens(i) {
                list.push(Spot::Row(i))
            }
            if n.read_at.is_none() {
                list.push(Spot::Tick(i))
            }
            list.push(Spot::Trash(i))
        }
        if self.older.is_some() {
            list.push(Spot::Older)
        }
        list
    }
}
struct Row {
    index: usize,
    frame: Rect,
    title: Vec<String>,
    body: Vec<String>,
    foot: i32,
    meta: String,
    chip: Option<(Rect, String, bool)>,
}
struct Layout {
    frame: Rect,
    list: Rect,
    spots: Vec<(Spot, Rect)>,
    rows: Vec<Row>,
    error: Vec<(i32, String)>,
    empty: Option<Rect>,
    skeleton: Option<Rect>,
    limit: u32,
}
impl Layout {
    fn hit(&self, x: i32, y: i32) -> Option<Spot> {
        let tools = self
            .spots
            .iter()
            .filter(|(s, _)| !matches!(s, Spot::Row(_)))
            .find(|(s, r)| r.contains(x, y) && self.visible(*s, *r));
        if let Some((s, _)) = tools {
            return Some(*s);
        }
        self.spots
            .iter()
            .find(|(s, r)| {
                matches!(s, Spot::Row(_)) && r.contains(x, y) && self.list.contains(x, y)
            })
            .map(|(s, _)| *s)
    }
    fn visible(&self, spot: Spot, r: Rect) -> bool {
        matches!(spot, Spot::MarkAll | Spot::Close | Spot::Tab(_))
            || self.list.contains(r.x, r.y + r.height as i32 / 2)
    }
    fn rect(&self, spot: Spot) -> Option<Rect> {
        self.spots.iter().find(|(s, _)| *s == spot).map(|(_, r)| *r)
    }
}
impl ChatScene {
    /// Where the inbox card stands when it is `h` tall: beside its bell, as
    /// the web's anchored card, or in the window's corner without one.
    pub(super) fn inbox_place(&self, h: u32) -> Rect {
        let g = &self.geometry;
        let w = g.w.saturating_sub(24).min(WIDTH);
        let corner = Rect::new(g.w as i32 - 12, crate::TOP - 2, 0, 0);
        let bell = self.bell_place().unwrap_or(corner);
        let (x, y) = crate::social::anchored(bell, (w as i32, h as i32), (g.w as i32, g.h as i32));
        Rect::new(x, y, w, h)
    }
    /// The card's left, its width and the tallest it grows.
    pub(super) fn inbox_box(&self) -> (i32, u32, u32) {
        let r = self.inbox_place(0);
        (r.x, r.width, self.geometry.h.saturating_sub(24).max(160))
    }
    pub(crate) fn inbox_open(&self) -> bool {
        let sheet = self.tools.agenda.as_deref();
        self.tools.is_open() && sheet.is_some_and(|s| s.inbox.is_some())
    }
    /// What the pointer's way over the open inbox is to the side under it:
    /// the web's card is no modal, so beside it the pointer still lights
    /// what it is on, and over it nothing.
    pub(crate) fn beside_inbox(&self, e: &Event) -> Option<Event> {
        let Event::Move(x, y) = e else {
            return None;
        };
        let card = self.inbox_layout()?.frame;
        Some(if card.contains(*x, *y) {
            Event::Leave
        } else {
            Event::Move(*x, *y)
        })
    }
    /// Closes the inbox for a press beside its card, and says whether that
    /// is all of it: the bell only closes it, anything else is pressed too.
    /// None for a press on the card.
    pub(super) fn press_beside_inbox(&mut self) -> Option<bool> {
        let on = |r: Rect| self.pointer.is_some_and(|(x, y)| r.contains(x, y));
        if on(self.inbox_layout()?.frame) {
            return None;
        }
        let bell = self.bell_place().is_some_and(on);
        self.tools = Tools::default();
        Some(bell)
    }
    fn inbox_layout(&self) -> Option<Layout> {
        let t = &self.tools;
        let inbox = t.agenda.as_deref()?.inbox.as_deref()?;
        if !t.is_open() {
            return None;
        }
        let (x, w, max_h) = self.inbox_box();
        let mut spots = vec![];
        // The header: count on the left, actions on the right. The card's
        // top is known once its height is.
        let close = Rect::new(x + w as i32 - 42, 8, 32, 32);
        spots.push((Spot::Close, close));
        for (i, (r, ..)) in tabs(inbox, x, HEAD as i32).into_iter().enumerate() {
            spots.push((Spot::Tab(i == 1), r));
        }
        if inbox.scheduled {
            // The list below the tabs is the scheduled messages' own.
            let q = self.queue_layout()?;
            for (_, r) in &mut spots {
                r.y += q.frame.y;
            }
            return Some(Layout {
                frame: q.frame,
                list: q.list,
                spots,
                rows: vec![],
                error: vec![],
                empty: None,
                skeleton: None,
                limit: 0,
            });
        }
        if inbox.unread > 0 {
            let label = web!("notifications.markAllRead");
            let bw = if w < 360 { 32 } else { width(label, 13) + 42 };
            spots.push((Spot::MarkAll, Rect::new(close.x - 6 - bw as i32, 9, bw, 30)));
        }
        let inner = w.saturating_sub(15 + 12 + 2 * TOOL + 2 + 10);
        let mut y = 0_i32;
        let mut error = vec![];
        let message = if t.busy && inbox.pending.is_none() {
            ""
        } else {
            t.error.as_str()
        };
        for line in wrap(message, 12, w.saturating_sub(30).max(1)) {
            if !line.is_empty() {
                error.push((y + 9, line.to_owned()));
                y += 18;
            }
        }
        if !error.is_empty() {
            y += 14;
        }
        let mut rows = vec![];
        let names = self.live.as_ref().map(|l| &l.names);
        let now = inbox.now();
        for (i, n) in inbox.items.iter().enumerate() {
            let (title, body) = worded(n);
            let title: Vec<String> = wrap(&title, 13, inner.max(1)).map(str::to_owned).collect();
            let body: Vec<String> = wrap(&body, 12, inner.max(1))
                .filter(|l| !l.is_empty())
                .take(4)
                .map(str::to_owned)
                .collect();
            let start = y;
            let mut cy = y + 11 + title.len() as i32 * 18 + 4 + body.len() as i32 * 18 + 6;
            let source = n.source.as_ref();
            let mut meta = source.map_or(String::new(), |s| {
                if s.module_name.is_empty() || s.module_name == s.package_name {
                    s.package_name.clone()
                } else {
                    format!("{} · {}", s.package_name, s.module_name)
                }
            });
            if let Some(at) = &n.created_at {
                if !meta.is_empty() {
                    meta.push_str(" · ")
                }
                meta.push_str(&ago(at, now));
            }
            let target = n.target.as_deref();
            let chip = match target.map(|t| t.kind.as_str()) {
                Some("channel") => n
                    .channel_index
                    .and_then(|c| names.and_then(|names| names.get(c)))
                    .map(|name| (format!("# {name}"), false)),
                Some("server-invite") if target.is_some_and(|t| t.invite_code.is_some()) => {
                    Some((web!("notifications.inviteJoin").into(), true))
                }
                _ => None,
            };
            let chip = chip.map(|(label, primary)| {
                let cw = (width(&label, 12) + 16).min(inner * 6 / 10);
                let meta_w = width(&meta, 12);
                let (cx, chip_y) = if meta.is_empty() {
                    (15, cy)
                } else if meta_w + 8 + cw <= inner {
                    (15 + meta_w as i32 + 8, cy)
                } else {
                    (15, cy + 20)
                };
                (Rect::new(x + cx, chip_y, cw, 24), label, primary)
            });
            let foot = cy;
            cy = chip.as_ref().map_or(cy + 16, |c| c.0.y + 24);
            let frame = Rect::new(x, start, w, (cy + 12 - start) as u32);
            rows.push(Row {
                index: i,
                frame,
                title,
                body,
                foot,
                meta,
                chip,
            });
            y = cy + 12;
        }
        let empty = (inbox.items.is_empty() && !inbox.loading).then(|| {
            let r = Rect::new(x, y, w, EMPTY);
            y += EMPTY as i32;
            r
        });
        let skeleton = inbox.loading.then(|| {
            let r = Rect::new(x, y, w, 3 * 70);
            y += r.height as i32;
            r
        });
        let older = inbox.older.map(|_| {
            let r = Rect::new(x + 10, y + 8, w - 20, OLDER);
            y += OLDER as i32 + 16;
            r
        });
        let content = y.max(0) as u32;
        let list_h = content.min(max_h.saturating_sub(HEAD + TABS));
        let frame = self.inbox_place(HEAD + TABS + list_h);
        let top = frame.y;
        for (_, r) in &mut spots {
            r.y += top;
        }
        let list = Rect::new(x, top + (HEAD + TABS) as i32, w, list_h);
        let limit = content.saturating_sub(list_h);
        let dy = list.y - inbox.scroll.min(limit) as i32;
        let shift = |r: Rect| Rect::new(r.x, r.y + dy, r.width, r.height);
        for row in &mut rows {
            row.frame = shift(row.frame);
            row.foot += dy;
            if let Some(c) = &mut row.chip {
                c.0 = shift(c.0)
            }
            let i = row.index;
            let f = row.frame;
            if inbox.opens(i) {
                spots.push((Spot::Row(i), f));
            }
            let tools_x = f.x + f.width as i32 - 12 - TOOL as i32;
            if inbox.items[i].read_at.is_none() {
                spots.push((
                    Spot::Tick(i),
                    Rect::new(tools_x - TOOL as i32 - 2, f.y + 9, TOOL, TOOL),
                ));
            }
            spots.push((Spot::Trash(i), Rect::new(tools_x, f.y + 9, TOOL, TOOL)));
        }
        if let Some(r) = older {
            spots.push((Spot::Older, shift(r)));
        }
        Some(Layout {
            frame,
            list,
            spots,
            rows,
            error: error.into_iter().map(|(y, s)| (y + dy, s)).collect(),
            empty: empty.map(shift),
            skeleton: skeleton.map(shift),
            limit,
        })
    }
    pub(in crate::chat_ops) fn draw_inbox(&self, s: &mut Surface) -> bool {
        let Some(l) = self.inbox_layout() else {
            return false;
        };
        let t = &self.tools;
        let inbox = t.agenda.as_deref().unwrap().inbox.as_deref().unwrap();
        let f = l.frame;
        s.rounded(f, 12, PANEL);
        s.border(f, 12, 1, LINE);
        let title = web!("notifications.title");
        draw(s, f.x + 15, f.y + 14, title, 15, INK);
        let after = f.x + 15 + width(title, 15) as i32 + 8;
        if inbox.unread == 0 {
            draw(s, after, f.y + 16, web!("notifications.allRead"), 12, DIM);
        } else {
            let count = badge(inbox.unread);
            let badge = Rect::new(after, f.y + 15, (width(&count, 12) + 10).max(18), 18);
            s.rounded(badge, 8, BRAND);
            draw(s, badge.x + 5, badge.y + 1, &count, 12, ON_BRAND);
        }
        let focus = inbox.focus;
        // Over the scheduled tab, the list holds the focus, the head's too.
        let listed = self.queue().and_then(|q| q.focus);
        for (spot, r) in &l.spots {
            let focused = match (inbox.scheduled, spot) {
                (false, _) => focus == Some(*spot),
                (true, Spot::Close) => listed == Some(queue::Spot::Close),
                (true, Spot::Tab(on)) => listed == Some(queue::Spot::Tab(*on)),
                _ => false,
            };
            match spot {
                Spot::Close => {
                    if focused {
                        s.rounded(*r, 8, OVER);
                        s.border(*r, 8, 1, LILAC);
                    }
                    stellarr_ui::icons::draw(s, "x", r.x + 8, r.y + 8, 16, DIM);
                }
                Spot::MarkAll => {
                    s.rounded(*r, 8, if focused { OVER } else { PANEL });
                    if focused {
                        s.border(*r, 8, 1, LILAC);
                    }
                    stellarr_ui::icons::draw(s, "tick", r.x + 8, r.y + 7, 16, LILAC);
                    if r.width > 32 {
                        draw(
                            s,
                            r.x + 30,
                            r.y + 7,
                            web!("notifications.markAllRead"),
                            13,
                            INK,
                        );
                    }
                }
                Spot::Tab(on) => {
                    let label = if *on {
                        web!("scheduled.title")
                    } else {
                        web!("notifications.title")
                    };
                    let selected = *on == inbox.scheduled;
                    if selected {
                        s.rounded(*r, 8, OVER);
                    }
                    if focused {
                        s.border(*r, 8, 1, LILAC);
                    }
                    let y = r.y + centred(13, r.height);
                    draw(s, r.x + 10, y, label, 13, if selected { INK } else { BODY });
                    let count = inbox.queue.as_ref().map_or(0, |q| q.rows.len());
                    if *on && count > 0 {
                        let lx = r.x + 10 + width(label, 13) as i32 + 6;
                        draw(s, lx, y, &count.to_string(), 13, DIM);
                    }
                }
                _ => {}
            }
        }
        s.fill(
            Rect::new(f.x, f.y + (HEAD + TABS) as i32 - 1, f.width, 1),
            LINE,
        );
        if inbox.scheduled {
            if let Some(q) = self.queue_layout() {
                self.paint_queue(s, &q);
            }
            return true;
        }
        s.with_clip(l.list, |s| {
            for (y, line) in &l.error {
                draw(s, f.x + 15, *y + 1, line, 12, RED);
            }
            for row in &l.rows {
                let n = &inbox.items[row.index];
                let unread = n.read_at.is_none();
                let r = row.frame;
                if unread {
                    s.fill(r, SOFT);
                }
                if focus == Some(Spot::Row(row.index)) {
                    s.border(
                        Rect::new(r.x + 2, r.y + 1, r.width - 4, r.height - 2),
                        8,
                        1,
                        LILAC,
                    );
                }
                s.fill(Rect::new(r.x, r.y + r.height as i32 - 1, r.width, 1), LINE);
                let mut y = r.y + 11;
                for line in &row.title {
                    draw(s, r.x + 15, y, line, 13, INK);
                    y += 18;
                }
                y += 4;
                for line in &row.body {
                    draw(s, r.x + 15, y, line, 12, BODY);
                    y += 18;
                }
                let meta_w = row
                    .chip
                    .as_ref()
                    .filter(|c| c.0.y == row.foot)
                    .map_or(r.width.saturating_sub(27), |c| {
                        (c.0.x - r.x - 23).max(0) as u32
                    });
                s.with_clip(Rect::new(r.x + 15, row.foot, meta_w, 24), |s| {
                    draw(s, r.x + 15, row.foot + 4, &row.meta, 12, DIM)
                });
                if let Some((c, label, primary)) = &row.chip {
                    s.rounded(*c, 6, if *primary { BRAND } else { OVER });
                    s.with_clip(*c, |s| {
                        draw(
                            s,
                            c.x + 8,
                            c.y + centred(12, c.height),
                            label,
                            12,
                            if *primary { ON_BRAND } else { INK },
                        )
                    });
                }
            }
            for (spot, r) in &l.spots {
                let (icon, color) = match spot {
                    Spot::Tick(_) => ("tick", LILAC),
                    Spot::Trash(_) => ("trash", DIM),
                    Spot::Older => {
                        let busy = inbox.pending == Some(Pending::Older);
                        s.rounded(*r, 10, OVER);
                        if focus == Some(*spot) {
                            s.border(*r, 10, 1, LILAC)
                        }
                        let label = if busy {
                            web!("common.loading")
                        } else {
                            web!("notifications.loadOlder")
                        };
                        let dx = r.width.saturating_sub(width(label, 13)) / 2;
                        draw(s, r.x + dx as i32, r.y + 13, label, 13, INK);
                        continue;
                    }
                    _ => continue,
                };
                if focus == Some(*spot) {
                    s.rounded(*r, 6, OVER);
                    s.border(*r, 6, 1, LILAC);
                }
                stellarr_ui::icons::draw(s, icon, r.x + 5, r.y + 5, 16, color);
            }
            if let Some(r) = l.skeleton {
                for i in 0..3 {
                    let y = r.y + i * 70 + 14;
                    for (dy, part, h) in [(0, 44, 7), (17, 78, 7), (36, 28, 6)] {
                        let bw = (r.width - 30) * part / 100;
                        s.rounded(Rect::new(r.x + 15, y + dy, bw, h), 3, OVER);
                    }
                }
            }
            if let Some(r) = l.empty {
                let ring = Rect::new(r.x + r.width as i32 / 2 - 22, r.y + 26, 44, 44);
                s.rounded(ring, 22, SOFT);
                stellarr_ui::icons::draw(s, "bell", ring.x + 11, ring.y + 11, 22, LILAC);
                let title = web!("notifications.emptyTitle");
                draw(
                    s,
                    r.x + (r.width.saturating_sub(width(title, 13)) / 2) as i32,
                    ring.y + 55,
                    title,
                    13,
                    INK,
                );
                let mut y = ring.y + 77;
                for line in wrap(web!("notifications.emptyBody"), 12, r.width.min(270)) {
                    let lx = r.x + (r.width.saturating_sub(width(line, 12)) / 2) as i32;
                    draw(s, lx, y, line, 12, DIM);
                    y += 18;
                }
            }
        });
        true
    }
    fn inbox(&mut self) -> Option<&mut Inbox> {
        self.tools.agenda.as_deref_mut()?.inbox.as_deref_mut()
    }
    fn inbox_run(&mut self, op: Op, pending: Pending) {
        if let Some(inbox) = self.inbox() {
            inbox.pending = Some(pending)
        }
        self.tools.page = None;
        self.tools.busy = true;
        self.tools.error.clear();
        self.action = Some(Action::Chat(self.active, op));
    }
    /// Opens what a row points at; an unread row is marked read first.
    fn open_notice(&mut self, i: usize, read_first: bool) {
        let Some(inbox) = self.inbox() else { return };
        let Some(n) = inbox.items.get(i) else { return };
        let id = n.id.clone();
        if read_first && n.read_at.is_none() {
            self.inbox_run(
                Op::Agenda(Request::Read(id.clone())),
                Pending::Read(id, true),
            );
            return;
        }
        let Some(t) = n.target.as_deref() else { return };
        match (
            t.kind.as_str(),
            n.channel_index,
            &t.invite_code,
            &t.event_id,
        ) {
            ("channel", Some(index), ..) => {
                self.tools.choices =
                    vec![(String::new(), Pick::Agenda(Box::new(Step::Channel(index))))];
                self.choose(0);
            }
            ("server-invite", _, Some(code), _) => {
                let op = Op::Servers(stellarr_client::chat_ops::servers::Request::Invite(
                    code.clone(),
                ));
                self.inbox_run(op, Pending::Read(id, false));
            }
            ("event", _, _, Some(event)) => {
                // Its card opens over its server's room, switching there first.
                let (server, event) = (t.server_index, event.clone());
                self.open_event_on(server, event);
            }
            _ => {}
        }
    }
    fn press_inbox(&mut self, spot: Spot) {
        let Some(inbox) = self.inbox() else { return };
        match spot {
            Spot::Close => self.tools = Tools::default(),
            Spot::Tab(scheduled) => self.inbox_tab(scheduled),
            Spot::MarkAll => self.inbox_run(Op::Agenda(Request::ReadAll), Pending::ReadAll),
            Spot::Row(i) => self.open_notice(i, true),
            Spot::Tick(i) => {
                if let Some(n) = inbox.items.get(i) {
                    let id = n.id.clone();
                    self.inbox_run(
                        Op::Agenda(Request::Read(id.clone())),
                        Pending::Read(id, false),
                    )
                }
            }
            Spot::Trash(i) => {
                if let Some(n) = inbox.items.get(i) {
                    let id = n.id.clone();
                    self.inbox_run(
                        Op::Agenda(Request::DeleteNotice(id.clone())),
                        Pending::Delete(id),
                    )
                }
            }
            Spot::Older => {
                if let Some(before) = inbox.older {
                    self.inbox_run(Op::Agenda(Request::Inbox(Some(before))), Pending::Older)
                }
            }
        }
    }
    fn focus_inbox(&mut self, spot: Spot) {
        let layout = self.inbox_layout();
        let Some(inbox) = self.inbox() else { return };
        inbox.focus = Some(spot);
        let Some(l) = layout else { return };
        let r = match spot {
            Spot::Tick(i) | Spot::Trash(i) => l.rows.iter().find(|r| r.index == i).map(|r| r.frame),
            s => l.rect(s),
        };
        if let Some(r) = r
            && !matches!(spot, Spot::Close | Spot::MarkAll | Spot::Tab(_))
        {
            let top = r.y - l.list.y;
            let bottom = top + r.height as i32 - l.list.height as i32;
            let delta = if top < 0 { top } else { bottom.max(0) };
            inbox.scroll = inbox
                .scroll
                .min(l.limit)
                .saturating_add_signed(delta)
                .min(l.limit);
        }
    }
    /// Keys and pointer for the open inbox card.
    pub(in crate::chat_ops) fn inbox_event(&mut self, e: &Event) -> bool {
        if self.inbox().is_some_and(|i| i.scheduled) {
            return self.queue_event(e);
        }
        let Some(layout) = self.inbox_layout() else {
            return false;
        };
        // A press outside the card closes it, as the web's anchored card.
        if matches!(e, Event::Down)
            && let Some(taken) = self.press_beside_inbox()
        {
            return taken;
        }
        let pointer = self.pointer;
        let inbox = self.inbox().unwrap();
        let focus = inbox.focus;
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => {
                inbox.down = None;
                self.pointer = None;
            }
            Event::Down => {
                inbox.down = pointer.and_then(|(x, y)| layout.hit(x, y));
            }
            Event::Up => {
                let hit = pointer.and_then(|(x, y)| layout.hit(x, y));
                if let Some(spot) = inbox.down.take().filter(|d| Some(*d) == hit) {
                    inbox.focus = Some(spot);
                    self.press_inbox(spot)
                }
            }
            Event::Scroll(d) => {
                inbox.scroll = inbox
                    .scroll
                    .min(layout.limit)
                    .saturating_add_signed((*d).clamp(-240, 240) as i32)
                    .min(layout.limit)
            }
            Event::Key(k @ (Key::PageUp | Key::PageDown)) => {
                let page = layout.list.height.saturating_sub(30).max(1) as i32;
                let sign = if *k == Key::PageUp { -1 } else { 1 };
                inbox.scroll = inbox
                    .scroll
                    .min(layout.limit)
                    .saturating_add_signed(sign * page)
                    .min(layout.limit)
            }
            Event::Tab { reverse } => {
                let spots = inbox.spots();
                let at = focus.and_then(|f| spots.iter().position(|s| *s == f));
                let n = spots.len().max(1);
                let next = match (at, *reverse) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(a), false) => (a + 1) % n,
                    (Some(a), true) => (a + n - 1) % n,
                };
                if let Some(spot) = spots.get(next).copied() {
                    self.focus_inbox(spot)
                }
            }
            Event::Key(k @ (Key::Up | Key::Down)) => {
                // Up and Down walk the rows.
                let rows: Vec<Spot> = inbox
                    .spots()
                    .into_iter()
                    .filter(|s| matches!(s, Spot::Row(_) | Spot::Trash(_)))
                    .filter(|s| match s {
                        Spot::Trash(i) => !inbox.opens(*i),
                        _ => true,
                    })
                    .collect();
                let at = focus.and_then(|f| {
                    let i = match f {
                        Spot::Row(i) | Spot::Tick(i) | Spot::Trash(i) => i,
                        _ => return None,
                    };
                    rows.iter()
                        .position(|s| matches!(s, Spot::Row(j) | Spot::Trash(j) if *j == i))
                });
                let next = match (at, *k == Key::Down) {
                    (None, true) => Some(0),
                    (None, false) => None,
                    (Some(a), true) => Some((a + 1).min(rows.len().saturating_sub(1))),
                    (Some(a), false) => a.checked_sub(1),
                };
                if let Some(spot) = next.and_then(|i| rows.get(i).copied()) {
                    self.focus_inbox(spot)
                }
            }
            Event::Key(Key::Enter | Key::Submit) => {
                if let Some(spot) = focus {
                    self.press_inbox(spot)
                }
            }
            Event::Text(v) if v == " " => {
                if let Some(spot) = focus {
                    self.press_inbox(spot)
                }
            }
            Event::Key(Key::Escape) => self.tools = Tools::default(),
            _ => {}
        }
        true
    }
    /// Replies to the inbox's own requests change its rows in place.
    /// Returns the view when the inbox is not what asked for it.
    pub(in crate::chat_ops) fn inbox_result(&mut self, view: View) -> Option<View> {
        let Some(inbox) = self.inbox() else {
            return Some(view);
        };
        match view {
            View::Notification(n) => {
                let open = match inbox.pending.take() {
                    Some(Pending::Read(id, open)) if id == n.id => open,
                    _ => false,
                };
                let i = inbox.index(&n.id)?;
                inbox.mark_read(i, n.read_at.clone());
                self.inbox_unread = inbox.unread;
                if open {
                    self.open_notice(i, false)
                }
                None
            }
            View::Changed(_, Request::Inbox(None)) => {
                match inbox.pending.take() {
                    Some(Pending::Delete(id)) => {
                        if let Some(i) = inbox.index(&id) {
                            let n = inbox.items.remove(i);
                            if n.read_at.is_none() {
                                inbox.unread = inbox.unread.saturating_sub(1)
                            }
                        }
                        let last = inbox.items.len().saturating_sub(1);
                        if let Some(Spot::Row(i) | Spot::Tick(i) | Spot::Trash(i)) = inbox.focus {
                            inbox.focus =
                                (!inbox.items.is_empty()).then_some(Spot::Trash(i.min(last)));
                        }
                    }
                    Some(Pending::ReadAll) => {
                        let now = inbox.now().to_string();
                        for n in &mut inbox.items {
                            n.read_at.get_or_insert_with(|| now.clone());
                        }
                        inbox.unread = 0;
                        inbox.focus = Some(Spot::Close);
                    }
                    _ => {}
                }
                self.inbox_unread = inbox.unread;
                None
            }
            view => Some(view),
        }
    }
}
impl ChatScene {
    /// Switches between the notices and the scheduled messages. The tab
    /// shows the author's list the scene keeps, which is read first if it
    /// was not yet.
    pub(super) fn inbox_tab(&mut self, scheduled: bool) {
        use stellarr_client::live::Target;
        let rows = self.scheduled.clone();
        let Some(inbox) = self.inbox() else { return };
        if inbox.scheduled == scheduled {
            return;
        }
        inbox.scheduled = scheduled;
        if !scheduled {
            inbox.focus = Some(Spot::Tab(false));
            self.tools.watch = Some(Target::Inbox(None));
            return;
        }
        let queue = inbox.queue.get_or_insert_with(|| {
            let mut queue = Queue::loading(Source::Account, true);
            if let Some(rows) = rows {
                queue.take(rows)
            }
            Box::new(queue)
        });
        queue.focus = Some(queue::Spot::Tab(true));
        let load = queue.loading;
        // The hub keeps the tab current; the notices are read behind it.
        self.tools.watch = None;
        if load {
            self.need_scheduled()
        }
    }
    /// A first page read for the bell while the inbox shows its other tab.
    pub(in crate::chat_ops) fn inbox_behind(&mut self, page: Page) {
        if let Some(inbox) = self.inbox() {
            let scroll = inbox.scroll;
            inbox.merge(page);
            inbox.scroll = scroll;
        }
    }
}
/// Shows a page in the inbox card, merging it with the rows already there.
pub(super) fn show_inbox(t: &mut Tools, page: Page) {
    let mut inbox = t
        .agenda
        .take()
        .and_then(|s| s.inbox)
        .map(|b| *b)
        .unwrap_or_default();
    let scroll = inbox.scroll;
    inbox.merge(page);
    inbox.scroll = scroll;
    let error = std::mem::take(&mut t.error);
    t.show(web!("notifications.title"), "", vec![]);
    t.error = error;
    t.agenda = Some(Box::new(Sheet::inbox(inbox)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::chat_ops::agenda::{Source, Target};
    fn notice(id: &str, sequence: u64, read: bool, kind: Option<&str>) -> Notification {
        Notification {
            id: id.into(),
            sequence,
            title: format!("Notice {id}"),
            body: "Body".into(),
            read_at: read.then(|| "2026-11-26T10:00:00Z".into()),
            created_at: Some("2026-11-26T15:00:00Z".into()),
            source: Some(Source {
                package_id: "bots.build".into(),
                package_name: "Build".into(),
                module_id: "ci".into(),
                module_name: "CI".into(),
            }),
            target: kind.map(|kind| {
                Box::new(Target {
                    kind: kind.into(),
                    channel_id: Some("c1".into()),
                    event_id: Some("e1".into()),
                    server_name: Some("Gwiazdy".into()),
                    invite_code: Some("abc".into()),
                    invited_by_name: Some("Ola".into()),
                    server_id: Some("s1".into()),
                    server_index: None,
                })
            }),
            channel_index: kind.filter(|k| *k == "channel").map(|_| 0),
        }
    }
    fn page(items: Vec<Notification>, unread: u64, next: Option<u64>) -> Page {
        Page {
            items,
            unread_count: unread,
            next_before_sequence: next,
        }
    }
    fn open(c: &mut ChatScene, items: Vec<Notification>, unread: u64, next: Option<u64>) {
        show_inbox(&mut c.tools, page(items, unread, next));
        c.inbox().unwrap().now = Some("2026-11-26T15:30:00Z".parse().unwrap());
    }
    fn press(c: &mut ChatScene, spot: Spot) {
        let r = c.inbox_layout().unwrap().rect(spot).unwrap();
        for e in [Event::Move(r.x + 3, r.y + 3), Event::Down, Event::Up] {
            c.event(e, 0);
        }
    }
    #[test]
    fn rows_change_in_place_and_older_pages_stay() {
        let mut c =
            ChatScene::connected(1280, 800, "S".into(), "Me".into(), vec!["general".into()]);
        open(
            &mut c,
            vec![
                notice("a", 9, false, Some("channel")),
                notice("b", 8, false, None),
            ],
            2,
            Some(8),
        );
        press(&mut c, Spot::Older);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Agenda(Request::Inbox(Some(8)))))
        ));
        c.chat_result(
            0,
            ResultView::Agenda(View::Inbox(page(vec![notice("c", 3, true, None)], 2, None))),
        );
        assert_eq!(c.inbox().unwrap().items.len(), 3);
        // A live first page keeps the older row and moves nothing else.
        show_inbox(
            &mut c.tools,
            page(
                vec![
                    notice("d", 10, false, None),
                    notice("a", 9, false, Some("channel")),
                ],
                3,
                Some(9),
            ),
        );
        let ids: Vec<_> = c
            .inbox()
            .unwrap()
            .items
            .iter()
            .map(|n| n.id.clone())
            .collect();
        assert_eq!(
            ids,
            ["d", "a", "b", "c"],
            "b slid below the first page, c stays loaded"
        );
        // The tick marks one row read without leaving the card.
        press(&mut c, Spot::Tick(0));
        let Some(Action::Chat(_, Op::Agenda(Request::Read(id)))) = c.take_action() else {
            panic!("the tick marks read")
        };
        let mut read = notice(&id, 10, true, None);
        read.read_at = Some("2026-11-26T15:31:00Z".into());
        c.chat_result(0, ResultView::Agenda(View::Notification(Box::new(read))));
        let inbox = c.inbox().unwrap();
        assert!(inbox.items[0].read_at.is_some());
        assert_eq!(inbox.unread, 2);
        assert_eq!(c.inbox_unread, 2);
        // The bin removes a row at once, without a confirmation.
        press(&mut c, Spot::Trash(3));
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Agenda(Request::DeleteNotice(id)))) if id == "c"
        ));
        c.chat_result(
            0,
            ResultView::Agenda(View::Changed(
                "Usunięto powiadomienie",
                Request::Inbox(None),
            )),
        );
        assert_eq!(c.inbox().unwrap().items.len(), 3);
        assert!(c.tools.is_open());
        c.draw(&mut Surface::new(1280, 800));
    }
    #[test]
    fn a_channel_row_is_read_then_opened_and_mark_all_clears() {
        let mut c = ChatScene::connected(680, 800, "S".into(), "Me".into(), vec!["general".into()]);
        open(
            &mut c,
            vec![notice("a", 2, false, Some("channel"))],
            120,
            None,
        );
        assert_eq!(badge(c.inbox().unwrap().unread), "99+");
        c.event(Event::Tab { reverse: false }, 0);
        assert_eq!(c.inbox().unwrap().focus, Some(Spot::MarkAll));
        c.event(Event::Key(Key::Down), 0);
        assert_eq!(c.inbox().unwrap().focus, Some(Spot::Row(0)));
        c.event(Event::Key(Key::Enter), 0);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Agenda(Request::Read(id)))) if id == "a"
        ));
        c.chat_result(
            0,
            ResultView::Agenda(View::Notification(Box::new(notice("a", 2, true, None)))),
        );
        assert!(!c.tools.is_open(), "the channel opened");
        open(
            &mut c,
            vec![notice("a", 2, false, None), notice("b", 1, false, None)],
            2,
            None,
        );
        press(&mut c, Spot::MarkAll);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Agenda(Request::ReadAll)))
        ));
        c.chat_result(
            0,
            ResultView::Agenda(View::Changed(
                "Oznaczono jako przeczytane",
                Request::Inbox(None),
            )),
        );
        let inbox = c.inbox().unwrap();
        assert!(inbox.items.iter().all(|n| n.read_at.is_some()));
        assert_eq!(inbox.unread, 0);
    }
    #[test]
    fn the_card_stands_beside_its_bell_and_a_press_past_it_lands() {
        let scene = |w, h| {
            let rooms = vec!["general".into(), "trips".into()];
            ChatScene::connected(w, h, "S".into(), "Me".into(), rooms)
        };
        let frame = |c: &ChatScene| c.inbox_layout().unwrap().frame;
        let mut c = scene(1280, 800);
        open(&mut c, vec![], 0, None);
        let (card, bell) = (frame(&c), c.bell_place().unwrap());
        assert_eq!((card.x + card.width as i32, card.y), (bell.x - 8, 12));
        c.take_action();
        let rows = c.controls();
        let trips = rows.iter().find(|(k, _)| *k == Control::Channel(1));
        let r = trips.unwrap().1;
        for e in [Event::Move(r.x + 20, r.y + 8), Event::Down, Event::Up] {
            c.event(e, 0);
        }
        assert!(!c.tools.is_open());
        assert_eq!(c.take_action(), Some(Action::Select(1)));
        // A phone has it under the bell, and a long one from the top.
        let mut c = scene(360, 600);
        open(&mut c, vec![], 0, None);
        let bell = c.bell_place().unwrap();
        assert_eq!(frame(&c).y, bell.y + bell.height as i32 + 8);
        let many = (0..12).map(|i| notice(&format!("n{i}"), 20 - i, true, None));
        open(&mut c, many.collect(), 0, None);
        assert_eq!((frame(&c).y, frame(&c).height), (12, 576));
    }
    #[test]
    fn what_a_row_opens_over_the_messages_shows_on_the_server_side() {
        for (kind, dialog) in [("channel", false), ("event", true)] {
            let mut c =
                ChatScene::connected(1280, 800, "S".into(), "Me".into(), vec!["general".into()]);
            c.open_social();
            c.take_action();
            open(&mut c, vec![notice("a", 2, true, Some(kind))], 0, None);
            assert!(c.social.open);
            press(&mut c, Spot::Row(0));
            assert!(!c.social.open, "{kind}");
            assert_eq!(c.tools.is_open(), dialog);
            assert!(!c.inbox_open());
        }
    }
    #[test]
    fn empty_inbox_and_times_read_like_the_web() {
        let mut c = ChatScene::connected(320, 640, "S".into(), "Me".into(), vec!["general".into()]);
        open(&mut c, vec![], 0, None);
        assert!(c.inbox_layout().unwrap().empty.is_some());
        c.draw(&mut Surface::new(320, 640));
        let now: Timestamp = "2026-11-26T15:30:00Z".parse().unwrap();
        for (at, label) in [
            ("2026-11-26T15:29:30Z", "przed chwilą"),
            ("2026-11-26T15:28:00Z", "2 minuty temu"),
            ("2026-11-26T15:05:00Z", "25 minut temu"),
            ("2026-11-26T14:30:00Z", "1 godzinę temu"),
            ("2026-11-25T12:00:00Z", "wczoraj"),
            ("2026-11-20T12:00:00Z", "6 dni temu"),
        ] {
            assert_eq!(ago(at, now), label);
        }
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.tools.is_open());
    }
    #[test]
    #[ignore = "writes synthetic inbox previews to STELLARR_PREVIEW_DIR"]
    fn preview_inbox() {
        use std::io::Write;
        let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
        for (w, h) in [(320, 640), (680, 800), (1280, 800)] {
            for empty in [false, true] {
                let mut c = ChatScene::connected(
                    w,
                    h,
                    "Gwiazdy".into(),
                    "Me".into(),
                    vec!["general".into()],
                );
                let mut mention = notice("m", 4, false, Some("channel"));
                mention.source = Some(Source {
                    package_id: "stellarr.mention".into(),
                    package_name: "Wzmianki".into(),
                    module_id: "message".into(),
                    module_name: "Ola".into(),
                });
                mention.body = "Kto idzie dziś na nocny spacer pod obserwatorium?".into();
                let items = if empty {
                    vec![]
                } else {
                    vec![
                        mention,
                        notice("i", 3, false, Some("server-invite")),
                        notice("b", 2, true, None),
                    ]
                };
                open(
                    &mut c,
                    items,
                    if empty { 0 } else { 2 },
                    (!empty).then_some(2),
                );
                let mut surface = Surface::new(w, h);
                c.draw(&mut surface);
                let name = if empty { "inbox-empty" } else { "inbox" };
                let mut out = std::io::BufWriter::new(
                    std::fs::File::create(dir.join(format!("{name}-{w}.ppm"))).unwrap(),
                );
                write!(out, "P6\n{w} {h}\n255\n").unwrap();
                for p in surface.pixels().as_chunks::<4>().0 {
                    out.write_all(&p[..3]).unwrap()
                }
            }
        }
    }
}
