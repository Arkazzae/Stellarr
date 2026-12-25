//! The inbox as the web's card hanging off the bell: a header with the unread
//! count and "mark all read", rows that open their channel, event or
//! invitation, a tick and a bin beside each row, and older pages below.
//! Rows change in place, so scroll and loaded pages survive every reply.
//! A second tab holds the author's scheduled messages, counted as soon as
//! the inbox opens.
use super::*;
mod access;
mod marks;
mod paint;
use crate::appearance::rows::{px, snap};
use crate::language::filled;
use crate::shell::Bar;
pub(crate) use access::Stop as NoticeStop;
pub(super) use access::say;
use marks::Mark;
pub(crate) use marks::Marks;
use queue::{Queue, Source};
use std::collections::VecDeque;
use stellarr_client::chat_ops::agenda::{Inbox as Page, Notification, clock::Timestamp};
use stellarr_ui::text::{Face, LineBox};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::chat_ops) enum Spot {
    MarkAll,
    Close,
    /// Notices, or the scheduled messages.
    Tab(bool),
    Retry,
    Row(usize),
    Tick(usize),
    Trash(usize),
    Older,
}
impl Spot {
    fn row(self) -> Option<usize> {
        match self {
            Self::Row(i) | Self::Tick(i) | Self::Trash(i) => Some(i),
            _ => None,
        }
    }
    fn on(self, i: usize) -> Self {
        match self {
            Self::Row(_) => Self::Row(i),
            Self::Tick(_) => Self::Tick(i),
            Self::Trash(_) => Self::Trash(i),
            s => s,
        }
    }
}
#[derive(Debug, PartialEq, Eq)]
enum Pending {
    /// Accepts the invitation a row holds.
    Join(String),
    /// The newest page, once more.
    First,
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
    /// The scrollbar's thumb held, and how far below its top.
    held: Option<i32>,
    pending: Option<Pending>,
    /// Presses made while a request ran, in their order: the web sends each
    /// at once, here one goes after another.
    waiting: VecDeque<(Op, Pending)>,
    /// The last request failed, and reading the inbox again may help.
    failed: bool,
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
/// The header with its line, and the row of tabs with its own.
const HEAD: u32 = 49;
pub(super) const TABS: u32 = 43;
/// "Mark all read" where it is a tick alone, which makes the header taller.
const TICK: u32 = 44;
const TAB: Face = Face::new(13, 550);
const META: Face = Face::regular(11);
const DIGITS: Face = META.tabular();
/// The words of the links and of the button that joins a server.
const LINK: Face = Face::new(12, 600);

/// A line `tall` hundredths of a pixel high, in the 64ths Chrome cuts it to
/// and adds the lines under it up in.
const fn cut(tall: i32) -> i32 {
    tall * 64 / 100
}
/// The line of `size` px text, `tall` hundredths of a pixel high, that
/// starts `at` 64ths of one under `y`.
fn below(size: u32, tall: u32, y: i32, at: i32) -> LineBox {
    LineBox::below(size, tall, y + (at >> 6), 0).lowered(at & 63)
}
/// How wide `words` are, in 64ths of a pixel.
fn run(face: Face, words: &str) -> i32 {
    face.run_advance(words) as i32
}
/// The pixels between two edges given in 64ths of one.
fn between(from: i32, to: i32) -> (i32, u32) {
    (snap(from), (snap(to) - snap(from)).max(0) as u32)
}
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
fn tab_name(scheduled: bool) -> &'static str {
    if scheduled {
        web!("scheduled.title")
    } else {
        web!("notifications.title")
    }
}
/// The two tabs under the header, with how many scheduled messages there
/// are once that is known. The card starts `x` 64ths of a pixel in.
pub(super) fn tabs(inbox: &Inbox, x: i32, y: i32) -> [(Rect, &'static str, Option<usize>); 2] {
    let count = inbox.waiting_messages();
    let digits = |n: usize| run(TAB.tabular(), &n.to_string()) + px(6);
    let [a, b] = tab_pens(x);
    let tab = |pen, on, count: Option<usize>| {
        let wide = run(TAB, tab_name(on)) + count.map_or(0, digits);
        let (x, wide) = between(pen - px(10), pen + wide + px(10));
        (Rect::new(x, y + 6, wide, 30), tab_name(on), count)
    };
    [tab(a, false, None), tab(b, true, count)]
}
/// Where the words of the two tabs start, in 64ths of a pixel.
fn tab_pens(x: i32) -> [i32; 2] {
    let first = x + px(20);
    [first, first + run(TAB, tab_name(false)) + px(24)]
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
        self.failed = false;
        self.unread = page.unread_count;
        if self.pending == Some(Pending::Older) {
            self.pending = None;
            let known: Vec<String> = self.items.iter().map(|n| n.id.clone()).collect();
            self.items
                .extend(page.items.into_iter().filter(|n| !known.contains(&n.id)));
            self.older = page.next_before_sequence;
            return;
        }
        self.pending = self.pending.take().filter(|p| *p != Pending::First);
        let pressed = self
            .down
            .and_then(|spot| Some((spot, self.items.get(spot.row()?)?.id.clone())));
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
        if let Some((spot, id)) = pressed {
            // New ones came in above: a press stays with its own.
            let place = self.items.iter().position(|n| n.id == id);
            self.down = place.map(|i| spot.on(i));
        }
        let last = self.items.len().saturating_sub(1);
        self.focus = self.focus.map(|f| match f {
            Spot::Row(i) | Spot::Tick(i) | Spot::Trash(i) if i > last => Spot::Close,
            f => f,
        });
    }
    /// Keeps the focus on something after a change of the rows.
    fn follow(&mut self, mark: &Mark) {
        let last = self.items.len().saturating_sub(1);
        self.focus = match (mark, self.focus) {
            (Mark::Delete(_), Some(Spot::Row(i) | Spot::Tick(i) | Spot::Trash(i))) => {
                (!self.items.is_empty()).then_some(Spot::Trash(i.min(last)))
            }
            (Mark::All, Some(Spot::MarkAll)) => Some(Spot::Close),
            (_, focus) => focus,
        }
    }
    /// How many scheduled messages there are, once that is known and any.
    fn waiting_messages(&self) -> Option<usize> {
        let queue = self.queue.as_ref()?;
        Some(queue.rows.len()).filter(|n| *n > 0)
    }
    /// An invitation is being accepted: the web answers one at a time.
    fn joining(&self) -> Option<&str> {
        let asked = self.waiting.iter().map(|(_, p)| p);
        self.pending.iter().chain(asked).find_map(|p| match p {
            Pending::Join(id) => Some(id.as_str()),
            _ => None,
        })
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
        if self.failed {
            list.push(Spot::Retry)
        }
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
/// Where a notice comes from and when, on a line `wide` 64ths of a pixel at
/// most.
struct Meta {
    source: String,
    ago: String,
    wide: i32,
}
/// What a notice's one button says and where it is.
struct Chip {
    rect: Rect,
    /// Its corner in 64ths of a pixel: from the card's left edge and from
    /// the top of what scrolls.
    corner: (i32, i32),
    label: String,
    /// It joins a server; the others open a channel.
    join: bool,
    /// An invitation is being accepted, this one or another.
    off: bool,
    /// Beside its words.
    pad: i32,
}
/// A notice: its box on the screen, and its lines in 64ths of a pixel from
/// the top of what scrolls, as the web's line heights add up.
struct Row {
    index: usize,
    frame: Rect,
    title: Vec<String>,
    title_at: i32,
    body: Vec<String>,
    body_at: i32,
    meta: Meta,
    meta_at: i32,
    chip: Option<Chip>,
}
impl Meta {
    /// How much of the line its source takes, before the dot and the time.
    fn room(&self) -> i32 {
        let tail = run(DIGITS, &self.ago) + run(META, "·") + px(10);
        (self.wide - tail).clamp(0, run(META, &self.source))
    }
}
impl Row {
    /// Where the line says how long ago the notice came.
    fn ago(&self, l: &Layout) -> Rect {
        let y = l.origin + snap(self.meta_at);
        Rect::new(snap(self.ago_pen(l)), y, DIGITS.width(&self.meta.ago), 15)
    }
    /// Its first letter, in 64ths of a pixel.
    fn ago_pen(&self, l: &Layout) -> i32 {
        l.pen(15) + self.meta.room() + run(META, "·") + px(10)
    }
}
struct Layout {
    frame: Rect,
    /// How far right of `frame` the card itself begins, in 64ths of a pixel.
    rest: i32,
    /// The header's height with its line, and how wide what is beside the
    /// scrollbar is.
    head: u32,
    wide: u32,
    /// What scrolls under the header, and where its top is by now.
    list: Rect,
    origin: i32,
    spots: Vec<(Spot, Rect)>,
    rows: Vec<Row>,
    error: Vec<String>,
    /// The box the error stands in.
    refusal: Option<Rect>,
    empty: Option<Rect>,
    skeleton: Option<Rect>,
    limit: u32,
    bar: Option<Bar>,
    /// How far around the row's buttons a finger still finds them.
    reach: i32,
}
impl Layout {
    /// `x` px from the card's own left edge, in 64ths of a pixel.
    fn pen(&self, x: i32) -> i32 {
        px(self.frame.x + x) + self.rest
    }
    /// The header's buttons stay; over the scheduled messages, which scroll
    /// by themselves, so do the tabs.
    fn stays(&self, spot: Spot) -> bool {
        match spot {
            Spot::MarkAll | Spot::Close => true,
            Spot::Tab(_) => self.bar.is_none() && self.limit == 0,
            _ => false,
        }
    }
    fn hit(&self, x: i32, y: i32) -> Option<Spot> {
        let listed = self.list.contains(x, y);
        let on = |spot: Spot, r: Rect| {
            let by = match spot {
                Spot::Tick(_) | Spot::Trash(_) => self.reach,
                _ => 0,
            };
            let wide = (r.width as i32 + 2 * by) as u32;
            let tall = (r.height as i32 + 2 * by) as u32;
            (self.stays(spot) || listed) && Rect::new(r.x - by, r.y - by, wide, tall).contains(x, y)
        };
        let row = |spot: &Spot| matches!(spot, Spot::Row(_));
        // A button in a row goes before the row.
        let find = |rows: bool| {
            let spots = self.spots.iter();
            spots
                .filter(|(s, _)| row(s) == rows)
                .find(|(s, r)| on(*s, *r))
                .map(|(s, _)| *s)
        };
        find(false).or_else(|| find(true))
    }
    fn rect(&self, spot: Spot) -> Option<Rect> {
        self.spots.iter().find(|(s, _)| *s == spot).map(|(_, r)| *r)
    }
}
/// What scrolls under the header for one width, from its own top.
struct Flow {
    spots: Vec<(Spot, Rect)>,
    rows: Vec<Row>,
    error: Vec<String>,
    refusal: Option<Rect>,
    empty: Option<Rect>,
    skeleton: Option<Rect>,
    tall: u32,
}
fn title_face(unread: bool) -> (Face, Color) {
    if unread {
        (Face::new(13, 700), INK)
    } else {
        (Face::new(13, 500), BODY)
    }
}
fn body_face(unread: bool) -> (Face, Color) {
    if unread {
        (Face::new(12, 500), INK)
    } else {
        (Face::regular(12), DIM)
    }
}
/// How tall what an empty inbox says is, with `lines` of the sentence, in
/// 64ths of a pixel: the bell, 9 px, the title and 5 px over it.
const fn empty_tall(lines: i32) -> i32 {
    px(22 + 9 + 5) + cut(2080) + px(18) * lines
}
/// The sentence of an empty inbox, broken for a card `wide` px wide.
fn empty_lines(wide: u32) -> Vec<&'static str> {
    let room = wide.saturating_sub(52).clamp(1, 270);
    let words: &'static str = web!("notifications.emptyBody");
    Face::regular(12).wrap(words, room).collect()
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
    /// How far right of its left edge the card begins, in 64ths of a pixel:
    /// it keeps 8 px from the bell, which may stand between two.
    pub(super) fn inbox_rest(&self) -> i32 {
        let (x, w, _) = self.inbox_box();
        let beside = |bell: &Rect| {
            let right = bell.x + bell.width as i32 + 8;
            x == right || x == bell.x - 8 - w as i32
        };
        let bell = self.bell_place().filter(beside);
        bell.map_or(0, |_| self.dm_bell_rest())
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
    fn inbox_ref(&self) -> Option<&Inbox> {
        self.tools.agenda.as_deref()?.inbox.as_deref()
    }
    /// The `title` under the pointer: what an icon does, which channel a
    /// notice's button opens, and the minute the notice came.
    pub(crate) fn inbox_title(&self) -> Option<(Rect, String)> {
        let (x, y) = self.pointer?;
        let (inbox, l) = (self.inbox_ref()?, self.inbox_layout()?);
        let spot = l.hit(x, y);
        let words = match spot {
            Some(Spot::MarkAll) => web!("notifications.markAllRead"),
            Some(Spot::Close) => web!("common.close"),
            Some(Spot::Tick(_)) => web!("notifications.markRead"),
            Some(Spot::Trash(_)) => web!("notifications.deleteShort"),
            Some(Spot::Row(_)) | None if l.list.contains(x, y) => {
                let row = l.rows.iter().find(|row| row.frame.contains(x, y))?;
                let ago = row.ago(&l);
                if ago.contains(x, y) {
                    let at = inbox.items[row.index].created_at.as_deref()?;
                    return Some((ago, crate::live::full_stamp(at)));
                }
                let chip = row.chip.as_ref().filter(|c| !c.join)?;
                let name = [("channel", chip.label.as_str())];
                let words = filled(web_form!("notifications.openChannel"), &name);
                return chip.rect.contains(x, y).then_some((chip.rect, words));
            }
            _ => return None,
        };
        Some((l.rect(spot?)?, words.into()))
    }
    /// Over the inbox, wherever it lies.
    pub(crate) fn inbox_cursor(&self) -> Option<Cursor> {
        let ((x, y), l) = self.pointer.zip(self.inbox_layout())?;
        let on = l.hit(x, y).map(|_| Cursor::Pointer);
        on.or_else(|| l.frame.contains(x, y).then_some(Cursor::Default))
    }
    /// A window as narrow as the web's phone layout.
    fn inbox_narrow(&self) -> bool {
        self.geometry.w < 768
    }
    /// How tall the card's header is and the close button in it. A finger's
    /// header is as tall over both lists, so changing them moves nothing.
    pub(super) fn inbox_head(&self, inbox: &Inbox) -> (u32, u32) {
        let side = self.screen().button(32);
        let tick = inbox.unread > 0 && !inbox.scheduled && self.inbox_narrow();
        (HEAD + side.max(if tick { TICK } else { 0 }) - 32, side)
    }
    fn inbox_layout(&self) -> Option<Layout> {
        let t = &self.tools;
        let inbox = self.inbox_ref()?;
        if !t.is_open() {
            return None;
        }
        let (x, w, max_h) = self.inbox_box();
        let rest = self.inbox_rest();
        let coarse = self.shell.coarse;
        let all = inbox.unread > 0 && !inbox.scheduled;
        let tick = all && self.inbox_narrow();
        let (head, side) = self.inbox_head(inbox);
        // What does not fit scrolls beside a bar that takes its 8 px.
        let mut flow = None;
        let mut wide = w;
        if !inbox.scheduled {
            let whole = self.inbox_flow(inbox, w, rest);
            flow = Some(if head + whole.tall > max_h {
                wide = w.saturating_sub(8);
                self.inbox_flow(inbox, wide, rest)
            } else {
                whole
            });
        }
        // The header, from the card's top, which is known once its height is.
        let middle = |tall: u32| (head as i32 - 1 - tall as i32) / 2;
        let end = x + wide as i32 - 10;
        let close = Rect::new(end - side as i32, middle(side), side, side);
        let mut spots = vec![];
        if all {
            let (bw, bh) = if tick {
                (TICK, TICK)
            } else {
                (LINK.width(web!("notifications.markAllRead")), side)
            };
            let left = close.x - 4 - bw as i32;
            spots.push((Spot::MarkAll, Rect::new(left, middle(bh), bw, bh)));
        }
        spots.push((Spot::Close, close));
        let Some(flow) = flow else {
            // The list below the tabs is the scheduled messages' own.
            let q = self.queue_layout()?;
            for (i, (r, ..)) in tabs(inbox, px(x) + rest, head as i32)
                .into_iter()
                .enumerate()
            {
                spots.push((Spot::Tab(i == 1), r));
            }
            for (_, r) in &mut spots {
                r.y += q.frame.y;
            }
            return Some(Layout {
                frame: q.frame,
                rest,
                head,
                wide,
                list: q.list,
                origin: q.list.y,
                spots,
                rows: vec![],
                error: vec![],
                refusal: None,
                empty: None,
                skeleton: None,
                limit: 0,
                bar: None,
                reach: 0,
            });
        };
        let list_h = flow.tall.min(max_h.saturating_sub(head));
        let frame = self.inbox_place(head + list_h);
        for (_, r) in &mut spots {
            r.y += frame.y;
        }
        let list = Rect::new(x, frame.y + head as i32, wide, list_h);
        let limit = flow.tall - list_h;
        let at = inbox.scroll.min(limit) as i32;
        let origin = list.y - at;
        let placed = |r: Rect| Rect::new(r.x + x, r.y + origin, r.width, r.height);
        let mut rows = flow.rows;
        for row in &mut rows {
            row.frame = placed(row.frame);
            if let Some(c) = &mut row.chip {
                c.rect = placed(c.rect)
            }
        }
        spots.extend(flow.spots.into_iter().map(|(s, r)| (s, placed(r))));
        // The bar runs along the whole card, the header's side too.
        let bar = (limit > 0).then_some(Bar {
            view: frame,
            tall: (head + flow.tall) as i32,
            at,
        });
        Some(Layout {
            frame,
            rest,
            head,
            wide,
            list,
            origin,
            spots,
            rows,
            error: flow.error,
            refusal: flow.refusal.map(placed),
            empty: flow.empty.map(placed),
            skeleton: flow.skeleton.map(placed),
            limit,
            bar,
            reach: if coarse { 5 } else { 0 },
        })
    }
    /// The tabs, an error, the notices and the way to older ones, one under
    /// another for a card with `w` px beside its scrollbar, which begins
    /// `rest` 64ths of a pixel in.
    fn inbox_flow(&self, inbox: &Inbox, w: u32, rest: i32) -> Flow {
        let large = self.inbox_narrow() || self.shell.coarse;
        let mut spots = vec![];
        for (i, (r, ..)) in tabs(inbox, rest, 0).into_iter().enumerate() {
            spots.push((Spot::Tab(i == 1), r));
        }
        let mut y = px(TABS as i32);
        let (mut error, mut refusal) = (vec![], None);
        if !self.tools.error.is_empty() {
            let (bw, bh) = if inbox.failed {
                let words = web!("common.retry");
                (LINK.width(words), if large { px(44) } else { cut(1560) })
            } else {
                (0, 0)
            };
            let gap = if inbox.failed { 12 } else { 0 };
            let room = w.saturating_sub(24 + 20 + gap + bw).max(1);
            let lines = Face::regular(12).wrap(&self.tools.error, room);
            error = lines.map(str::to_owned).collect();
            let tall = bh.max(cut(1740) * error.len() as i32) + px(18);
            let (top, high) = between(y + px(10), y + px(10) + tall);
            refusal = Some(Rect::new(12, top, w.saturating_sub(24), high));
            if inbox.failed {
                let left = w as i32 - 22 - bw as i32;
                let button = Rect::new(left, top + 9, bw, snap(bh) as u32);
                spots.push((Spot::Retry, button));
            }
            y += px(10) + tall;
        }
        let mut rows = vec![];
        for i in 0..inbox.items.len() {
            let row = self.inbox_row(inbox, i, (w, rest), &mut y);
            let f = row.frame;
            if inbox.opens(i) {
                spots.push((Spot::Row(i), f));
            }
            let side = self.inbox_tool();
            let right = w as i32 - 12 - side as i32;
            // Lifted by 3 px, to the title's height.
            let tool = |x| Rect::new(x, snap(row.title_at - px(3)), side, side);
            if inbox.items[i].read_at.is_none() {
                spots.push((Spot::Tick(i), tool(right - 2 - side as i32)));
            }
            spots.push((Spot::Trash(i), tool(right)));
            rows.push(row);
        }
        let top = snap(y);
        let block = |tall: u32| Rect::new(0, top, w, tall);
        let skeleton = inbox.loading.then(|| block(4 + 3 * 70));
        let empty = (inbox.items.is_empty() && !inbox.loading).then(|| {
            let lines = empty_lines(w).len() as i32;
            block(snap(px(56) + empty_tall(lines)).max(148) as u32)
        });
        let stand_in = skeleton.or(empty).map_or(0, |r| r.height);
        let mut tall = top as u32 + stand_in;
        if inbox.older.is_some() && !inbox.loading {
            let high = if large { 44 } else { 42 };
            spots.push((Spot::Older, Rect::new(0, tall as i32, w, high)));
            tall += high;
        }
        Flow {
            spots,
            rows,
            error,
            refusal,
            empty,
            skeleton,
            tall,
        }
    }
    /// The side of a row's tick and bin.
    fn inbox_tool(&self) -> u32 {
        if self.shell.coarse { 34 } else { 26 }
    }
    /// One notice under `y`, which moves on to its foot.
    fn inbox_row(&self, inbox: &Inbox, i: usize, (w, rest): (u32, i32), y: &mut i32) -> Row {
        let n = &inbox.items[i];
        let unread = n.read_at.is_none();
        let tools = self.inbox_tool() * if unread { 2 } else { 1 } + if unread { 2 } else { 0 };
        let inner = w.saturating_sub(15 + 12 + 10 + tools).max(1);
        let (title, body) = worded(n);
        let owned = |face: Face, text: &str| -> Vec<String> {
            if text.is_empty() {
                return vec![];
            }
            face.wrap(text, inner).map(str::to_owned).collect()
        };
        let top = *y;
        let title = owned(title_face(unread).0, &title);
        let title_at = top + px(11);
        let body_at = title_at + cut(1755) * title.len() as i32 + px(3);
        let body = owned(body_face(unread).0, &body);
        let foot = body_at + px(18) * body.len() as i32 + px(7);
        let source = match &n.source {
            Some(s) if s.module_name.is_empty() || s.module_name == s.package_name => {
                s.package_name.clone()
            }
            Some(s) => format!("{} · {}", s.package_name, s.module_name),
            None => String::new(),
        };
        let at = n.created_at.as_deref();
        let ago = at.map_or(String::new(), |at| ago(at, inbox.now()));
        let mut meta = Meta {
            wide: run(META, &source) + run(META, "·") + run(DIGITS, &ago) + px(10),
            source,
            ago,
        };
        let mut meta_at = foot;
        let mut end = foot + cut(1485);
        let inner = px(inner as i32);
        let narrow = self.inbox_narrow();
        let (high, pad) = if self.shell.coarse { (32, 11) } else { (24, 8) };
        let chip = self.inbox_chip(inbox, n).map(|(label, join)| {
            let face = Face::new(12, if join { 600 } else { 550 });
            // A channel's name has its mark before it.
            let mark = if join { 0 } else { 15 };
            let most = if narrow { inner } else { inner * 6 / 10 };
            let wide = (run(face, &label) + px(mark + 2 * pad)).min(most);
            let gap = px(if narrow { 10 } else { 8 });
            let below = narrow && meta.wide + gap + wide > inner;
            let (left, at) = if below {
                end += px(7);
                (0, end)
            } else {
                meta.wide = meta.wide.min((inner - gap - wide).max(0));
                meta_at = foot + (px(high) - cut(1485)) / 2;
                (meta.wide + gap, foot)
            };
            end = at + px(high);
            let left = px(15) + left;
            let (x, wide) = between(rest + left, rest + left + wide);
            Chip {
                rect: Rect::new(x, snap(at), wide, high as u32),
                corner: (left, at),
                label,
                join,
                off: join && inbox.joining().is_some(),
                pad,
            }
        });
        meta.wide = meta.wide.min(inner);
        // The last one has no line under it.
        let line = i32::from(i + 1 < inbox.items.len());
        *y = end + px(12 + line);
        let (frame, high) = between(top, *y);
        Row {
            index: i,
            frame: Rect::new(0, frame, w, high),
            title,
            title_at,
            body,
            body_at,
            meta,
            meta_at,
            chip,
        }
    }
    /// What a notice's button says and whether it joins a server.
    fn inbox_chip(&self, inbox: &Inbox, n: &Notification) -> Option<(String, bool)> {
        let target = n.target.as_deref()?;
        match target.kind.as_str() {
            "channel" => {
                let names = &self.live.as_ref()?.names;
                Some((names.get(n.channel_index?)?.clone(), false))
            }
            "server-invite" if target.invite_code.is_some() => {
                let words = if inbox.joining() == Some(n.id.as_str()) {
                    web!("notifications.inviteJoining")
                } else {
                    web!("notifications.inviteJoin")
                };
                Some((words.into(), true))
            }
            _ => None,
        }
    }
    fn inbox(&mut self) -> Option<&mut Inbox> {
        self.tools.agenda.as_deref_mut()?.inbox.as_deref_mut()
    }
    /// Sends what a press asks for, or keeps it until the request before it
    /// is answered.
    fn inbox_run(&mut self, op: Op, pending: Pending) {
        let busy = self.tools.busy;
        let Some(inbox) = self.inbox() else { return };
        if busy {
            let mut asked = inbox
                .pending
                .iter()
                .chain(inbox.waiting.iter().map(|w| &w.1));
            if !asked.any(|p| *p == pending) {
                inbox.waiting.push_back((op, pending))
            }
            return;
        }
        inbox.pending = Some(pending);
        self.tools.page = None;
        self.tools.busy = true;
        self.action = Some(Action::Chat(self.active, op));
    }
    /// The next press that waited, once the request before it is answered.
    fn inbox_next(&mut self) {
        if let Some((op, pending)) = self.inbox().and_then(|i| i.waiting.pop_front()) {
            self.inbox_run(op, pending)
        }
    }
    /// What the inbox asked for was refused. Beside the words is a way to
    /// read it again, but for an invitation: its own button tries again.
    pub(in crate::chat_ops) fn inbox_failed(&mut self) {
        let Some(inbox) = self.inbox() else { return };
        inbox.loading = false;
        let joining = matches!(inbox.pending.take(), Some(Pending::Join(_)));
        inbox.failed = !joining;
        if joining {
            self.tools.error = web!("notifications.inviteJoinFailed").into()
        }
        self.inbox_next()
    }
    fn inbox_calm(&mut self) {
        self.tools.error.clear();
        if let Some(inbox) = self.inbox() {
            inbox.failed = false
        }
    }
    /// Opens what a row points at. An unread one is marked read beside it,
    /// but for an invitation, which joining takes away.
    fn open_notice(&mut self, i: usize) {
        let Some(inbox) = self.inbox() else { return };
        if !inbox.opens(i) {
            return;
        }
        let joining = inbox.joining().is_some();
        let Some(n) = inbox.items.get(i).cloned() else {
            return;
        };
        let id = n.id.clone();
        let invite = n.target.as_ref().is_some_and(|t| t.kind == "server-invite");
        if n.read_at.is_none() && !invite {
            self.mark_notice(Mark::Read(id.clone()))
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
                if !joining {
                    self.inbox_calm();
                    self.inbox_run(op, Pending::Join(id));
                }
            }
            ("event", _, _, Some(event)) => {
                // Its card opens over its server's room, switching there first.
                self.open_marked_event(t.server_index, event.clone());
            }
            _ => {}
        }
    }
    fn press_inbox(&mut self, spot: Spot) {
        let Some(inbox) = self.inbox() else { return };
        match spot {
            Spot::Close => self.tools = Tools::default(),
            Spot::Tab(scheduled) => self.inbox_tab(scheduled),
            Spot::MarkAll => self.mark_notice(Mark::All),
            Spot::Retry => {
                inbox.loading = inbox.items.is_empty();
                inbox.focus = None;
                self.inbox_calm();
                self.inbox_run(Op::Agenda(Request::Inbox(None)), Pending::First)
            }
            Spot::Row(i) => self.open_notice(i),
            Spot::Tick(i) => {
                if let Some(n) = inbox.items.get(i) {
                    let mark = Mark::Read(n.id.clone());
                    self.mark_notice(mark)
                }
            }
            Spot::Trash(i) => {
                if let Some(n) = inbox.items.get(i) {
                    let mark = Mark::Delete(n.id.clone());
                    self.mark_notice(mark)
                }
            }
            Spot::Older => {
                if let Some(before) = inbox.older {
                    self.inbox_calm();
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
            && !l.stays(spot)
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
            Event::Move(x, y) => {
                if let (Some(grab), Some(bar)) = (inbox.held, &layout.bar) {
                    inbox.scroll = bar.under(y - grab) as u32
                }
                self.pointer = Some((*x, *y))
            }
            Event::Leave | Event::Blur => {
                inbox.down = None;
                if matches!(e, Event::Blur) {
                    inbox.held = None
                }
                self.pointer = None;
            }
            Event::Down => {
                if let (Some(bar), Some((x, y))) = (&layout.bar, pointer)
                    && bar.track().contains(x, y)
                {
                    let thumb = bar.thumb();
                    if thumb.contains(x, y) {
                        inbox.held = Some(y - thumb.y)
                    } else {
                        inbox.scroll = bar.paged(y) as u32
                    }
                    return true;
                }
                inbox.down = pointer.and_then(|(x, y)| layout.hit(x, y));
            }
            Event::Up => {
                if inbox.held.take().is_some() {
                    return true;
                }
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
    /// After any answer the inbox took: its rows are kept for the next time
    /// it opens, and a press that waited goes out.
    pub(in crate::chat_ops) fn inbox_answered(&mut self) {
        self.keep_notices();
        self.inbox_next();
    }
    fn keep_notices(&mut self) {
        let Some(inbox) = self.inbox_ref().filter(|i| !i.loading) else {
            return;
        };
        let page = Page {
            items: inbox.items.clone(),
            unread_count: inbox.unread,
            next_before_sequence: inbox.older,
        };
        self.notices = Some(Box::new(page));
    }
    /// Shows what the bell's reads brought, which is there at once as on the
    /// web. False before the first of them.
    pub(in crate::chat_ops) fn open_kept_notices(&mut self) -> bool {
        let Some(page) = self.notices.as_deref().cloned() else {
            return false;
        };
        show_inbox(&mut self.tools, page);
        self.tools.watch = Some(stellarr_client::live::Target::Inbox(None));
        self.want_scheduled_count();
        true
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
        self.keep_notices()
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
mod looks;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::{Item, Snapshot};
    use stellarr_client::chat_ops::agenda::{Source, Target};
    pub(super) fn notice(id: &str, sequence: u64, read: bool, kind: Option<&str>) -> Notification {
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
    pub(super) fn page(items: Vec<Notification>, unread: u64, next: Option<u64>) -> Page {
        Page {
            items,
            unread_count: unread,
            next_before_sequence: next,
        }
    }
    pub(super) fn open(
        c: &mut ChatScene,
        items: Vec<Notification>,
        unread: u64,
        next: Option<u64>,
    ) {
        show_inbox(&mut c.tools, page(items, unread, next));
        c.inbox().unwrap().now = Some("2026-11-26T15:30:00Z".parse().unwrap());
    }
    pub(super) fn press(c: &mut ChatScene, spot: Spot) {
        let r = c.inbox_layout().unwrap().rect(spot).unwrap();
        for e in [Event::Move(r.x + 3, r.y + 3), Event::Down, Event::Up] {
            c.event(e, 0);
        }
    }
    /// What was marked, and its number.
    pub(super) fn marked(c: &mut ChatScene) -> (u64, Request) {
        match c.take_action() {
            Some(Action::Chat(_, Op::Tagged(tag, op))) => match *op {
                Op::Agenda(request) => (tag, request),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }
    pub(super) fn settled(c: &mut ChatScene, tag: u64, view: View) {
        let view = ResultView::Agenda(view);
        c.chat_result(0, ResultView::Tagged(tag, Box::new(view)));
    }
    #[test]
    fn a_fingers_inbox_has_one_header_over_both_its_lists() {
        let mut c =
            ChatScene::connected(1280, 800, "S".into(), "Me".into(), vec!["general".into()]);
        c.pointer_coarse(true);
        c.take_scheduled(vec![]);
        open(&mut c, vec![], 0, None);
        let spots = [Spot::Close, Spot::Tab(false), Spot::Tab(true)];
        let head = |c: &ChatScene| {
            let l = c.inbox_layout().unwrap();
            let from = |r: Rect| Rect::new(r.x - l.frame.x, r.y - l.frame.y, r.width, r.height);
            spots.map(|spot| from(l.rect(spot).unwrap()))
        };
        let notices = head(&c);
        assert_eq!((notices[0].width, notices[0].height), (44, 44));
        c.inbox_tab(true);
        assert_eq!(head(&c), notices);
        // The list of scheduled messages has the same three.
        let list = c.queue_layout().unwrap();
        let close = c.inbox_layout().unwrap().rect(Spot::Close);
        assert_eq!(list.rect(queue::Spot::Close), close);
        c.draw(&mut Surface::new(1280, 800));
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
        let (tag, Request::Read(id)) = marked(&mut c) else {
            panic!("the tick marks read")
        };
        let mut read = notice(&id, 10, true, None);
        read.read_at = Some("2026-11-26T15:31:00Z".into());
        settled(&mut c, tag, View::Notification(Box::new(read)));
        let inbox = c.inbox().unwrap();
        assert!(inbox.items[0].read_at.is_some());
        assert_eq!(inbox.unread, 2);
        assert_eq!(c.inbox_unread, 2);
        // The bin removes a row at once, without a confirmation.
        press(&mut c, Spot::Trash(3));
        let (tag, bin) = marked(&mut c);
        assert_eq!(bin, Request::DeleteNotice("c".into()));
        settled(&mut c, tag, View::Changed("", Request::Inbox(None)));
        assert_eq!(c.inbox().unwrap().items.len(), 3);
        assert!(c.tools.is_open());
        c.draw(&mut Surface::new(1280, 800));
    }
    #[test]
    fn a_bin_held_while_a_notice_comes_in_removes_no_other() {
        let mut c =
            ChatScene::connected(1280, 800, "S".into(), "Me".into(), vec!["general".into()]);
        let old = notice("a", 2, false, None);
        open(&mut c, vec![old.clone()], 1, None);
        let r = c.inbox_layout().unwrap().rect(Spot::Trash(0)).unwrap();
        for e in [Event::Move(r.x + 3, r.y + 3), Event::Down] {
            c.event(e, 0);
        }
        let new = notice("b", 3, false, None);
        show_inbox(&mut c.tools, page(vec![new, old], 2, None));
        assert_eq!(c.inbox_layout().unwrap().rect(Spot::Trash(0)), Some(r));
        c.event(Event::Up, 0);
        assert_eq!(c.take_action(), None);
    }
    #[test]
    fn what_the_pointer_rests_on_in_the_inbox_says_more() {
        let mut c =
            ChatScene::connected(1280, 800, "S".into(), "Me".into(), vec!["general".into()]);
        open(
            &mut c,
            vec![notice("a", 2, false, Some("channel"))],
            1,
            None,
        );
        let l = c.inbox_layout().unwrap();
        let (row, spot) = (&l.rows[0], |s| l.rect(s).unwrap());
        let at = c.inbox().unwrap().items[0].created_at.clone().unwrap();
        for (r, words) in [
            (spot(Spot::MarkAll), web!("notifications.markAllRead")),
            (spot(Spot::Close), web!("common.close")),
            (spot(Spot::Tick(0)), web!("notifications.markRead")),
            (spot(Spot::Trash(0)), web!("notifications.deleteShort")),
            (
                row.chip.as_ref().unwrap().rect,
                tr!("Otwórz #general", "Open #general", "#general öffnen"),
            ),
            (row.ago(&l), &crate::live::full_stamp(&at)),
        ] {
            let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
            c.event(Event::Move(x, y), 0);
            assert_eq!(c.inbox_title(), Some((r, words.to_owned())));
            assert_eq!(c.cursor(), Cursor::Pointer);
        }
        // The notice's own words are there to be read already.
        c.event(Event::Move(row.frame.x + 20, row.frame.y + 15), 0);
        assert_eq!(c.inbox_title(), None);
        c.event(Event::Move(l.frame.x + 20, l.frame.y + 10), 0);
        assert_eq!(c.cursor(), Cursor::Default);
    }
    #[test]
    fn a_channel_row_opens_at_once_and_mark_all_clears() {
        let mut c = ChatScene::connected(680, 800, "S".into(), "Me".into(), vec!["general".into()]);
        open(
            &mut c,
            vec![notice("a", 2, false, Some("channel"))],
            120,
            None,
        );
        assert_eq!(badge(c.inbox().unwrap().unread), "99+");
        crate::accessibility::read_to(&mut c, web!("notifications.markAllRead"));
        assert_eq!(c.inbox().unwrap().focus, Some(Spot::MarkAll));
        c.event(Event::Key(Key::Down), 0);
        assert_eq!(c.inbox().unwrap().focus, Some(Spot::Row(0)));
        c.event(Event::Key(Key::Enter), 0);
        assert!(!c.tools.is_open(), "the channel opened");
        let (tag, read) = marked(&mut c);
        assert_eq!(read, Request::Read("a".into()));
        let done = notice("a", 2, true, None);
        settled(&mut c, tag, View::Notification(Box::new(done)));
        open(
            &mut c,
            vec![notice("a", 2, false, None), notice("b", 1, false, None)],
            2,
            None,
        );
        press(&mut c, Spot::MarkAll);
        let (tag, all) = marked(&mut c);
        assert_eq!(all, Request::ReadAll);
        settled(&mut c, tag, View::Changed("", Request::Inbox(None)));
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
    fn a_reader_has_every_notice_with_its_buttons() {
        crate::language::sign_in(crate::language::Locale::Pl);
        let mut c =
            ChatScene::connected(1280, 400, "S".into(), "Me".into(), vec!["general".into()]);
        let mut items: Vec<_> = (0..9)
            .map(|i| notice(&format!("n{i}"), 20 - i, i > 0, None))
            .collect();
        items[0].channel_index = Some(0);
        items[0].target = notice("t", 1, false, Some("channel")).target;
        open(&mut c, items, 1, None);
        let read = |c: &ChatScene| Snapshot::new(1., None, Some(c)).items;
        let find = |c: &ChatScene, name: &str| {
            let named = |i: &Item| i.node.label() == Some(name);
            read(c).into_iter().find(named).expect(name)
        };
        // Opened, the card has the keyboard, so a reader says its name.
        assert!(find(&c, web!("notifications.title")).focused);
        let words = "Notice n0 Nowe\nBody\nBuild · CI\n30 minut temu";
        let said = |i: &Item| i.node.value() == Some(words);
        assert!(read(&c).iter().any(said));
        // The last one is out of view until a reader goes to its button.
        let last = "Usuń powiadomienie „Notice n8”";
        assert!(find(&c, last).focus(None, Some(&mut c)));
        assert!(find(&c, last).focused && c.inbox().unwrap().scroll > 0);
        // A click is the focus, then Enter.
        assert!(find(&c, "Otwórz #general").focus(None, Some(&mut c)));
        c.event(Event::Key(Key::Enter), 0);
        assert!(!c.tools.is_open(), "the channel opened");
        assert_eq!(marked(&mut c).1, Request::Read("n0".into()));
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
