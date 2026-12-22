//! The author's scheduled messages as the web lists them: by the day they go
//! out, soonest first, and the ones that did not go out last. A row says
//! when, what and where, and offers sending now, new words, a new time and
//! deleting; one that failed offers its words to copy. One list serves the
//! channel's and the conversation's dialogs and the inbox's second tab, and
//! each shows its part of the author's list the scene keeps. Every change
//! goes through the account's queue with the row as it was seen, so a row
//! changed elsewhere is refused instead of overwritten. The rows the hub
//! sends change the lists in place, keeping scroll, focus and an open edit.
use super::*;
use crate::controls::{self, Button, Look, Place};
use event_card::elide;
use fields::put;
use picker::{Hit, Part, button, button_width};
use stellarr_client::chat_ops::agenda::{
    Scheduled,
    account::Change,
    clock::{Date, TimeZone, Timestamp},
};
use stellarr_client::live::Queued;
use stellarr_client::social::State;
use stellarr_ui::text::centred;

/// Which of the author's messages a list shows, as the web's dialog keeps
/// to the place it opened from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::chat_ops) enum Source {
    /// The messages going to a channel of the server on screen, by its
    /// place in the reader's list, its threads included.
    Channel(usize),
    /// The replies going to one thread of such a channel, by the channel's
    /// place and the thread's first message.
    Thread(usize, String),
    /// The messages going to one conversation.
    Conversation(String),
    /// Every message the author has waiting, on every server and in every
    /// conversation.
    Account,
}
impl Source {
    fn holds(&self, row: &Scheduled) -> bool {
        match self {
            Self::Channel(i) => row.target.channel_index == Some(*i),
            Self::Thread(i, root) => row.target.channel_index == Some(*i) && row.in_thread(root),
            Self::Conversation(id) => row.target.conversation_id.as_ref() == Some(id),
            Self::Account => true,
        }
    }
}
/// Back and delete, the two answers to the question before a message goes.
fn answers(busy: bool) -> [(Spot, Button<'static>); 2] {
    let delete = if busy {
        web!("confirm.deleting")
    } else {
        web!("scheduled.delete")
    };
    [
        (Spot::Back, Button::new(Look::Plain, web!("common.cancel"))),
        (Spot::Confirm, Button::new(Look::Destroy, delete)),
    ]
}
/// Applies what the hub said to the author's list, as the web's upsert and
/// drop do.
fn apply(rows: &mut Vec<Scheduled>, change: Queued) {
    rows.retain(|r| r.id != change.id());
    if let Queued::Changed(row) = change {
        rows.push(*row);
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::chat_ops) enum Spot {
    Close,
    /// The inbox's two tabs, when the list is its second one.
    Tab(bool),
    Send(usize),
    Edit(usize),
    Move(usize),
    Delete(usize),
    Copy(usize),
    /// The words being edited, and the edit's two buttons.
    Field,
    Discard,
    Save,
    /// The new time's month, days and time, and its two buttons.
    Pick(Part),
    Keep,
    Reschedule,
    /// The question before deleting.
    Back,
    Confirm,
}
impl Spot {
    fn row(self) -> Option<usize> {
        match self {
            Self::Send(i) | Self::Edit(i) | Self::Move(i) | Self::Delete(i) | Self::Copy(i) => {
                Some(i)
            }
            _ => None,
        }
    }
    fn on(self, i: usize) -> Self {
        match self {
            Self::Send(_) => Self::Send(i),
            Self::Edit(_) => Self::Edit(i),
            Self::Move(_) => Self::Move(i),
            Self::Delete(_) => Self::Delete(i),
            Self::Copy(_) => Self::Copy(i),
            s => s,
        }
    }
}
const MAX_TEXT: usize = 4000;
const TIME_W: i32 = 56;
const ICON: u32 = 32;
const AREA: u32 = 76;
const BUTTON: u32 = 32;
const TEXT_H: i32 = 20;

pub(in crate::chat_ops) struct Queue {
    pub source: Source,
    pub rows: Vec<Scheduled>,
    pub loading: bool,
    /// Inside the inbox, whose tab names the list: no title and no close.
    pub compact: bool,
    pub focus: Option<Spot>,
    down: Option<Spot>,
    scroll: u32,
    /// The row whose words are being changed, and the words.
    pub editing: Option<(String, Draft)>,
    /// The row getting a new time, and the month and time for it.
    pub moving: Option<(String, Picker)>,
    /// The row asked about before it is deleted.
    pub asking: Option<String>,
    /// The failed row whose words were copied last.
    pub copied: Option<String>,
    /// The row a request is out for; it means nothing once tools are idle.
    working: Option<String>,
    /// Tests hold the clock and the zone still.
    pub now: Option<Timestamp>,
    pub zone: Option<TimeZone>,
}
fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .collect()
}
fn capital(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or(String::new(), |c| {
        c.to_uppercase().collect::<String>() + chars.as_str()
    })
}
fn weekday_name(day: Date) -> &'static str {
    let i = clock::weekday(day);
    match language::current() {
        language::Locale::Pl => clock::PL_WEEKDAYS[i],
        language::Locale::En => clock::EN_WEEKDAYS[i],
        language::Locale::De => clock::DE_WEEKDAYS[i],
    }
}
/// "Jutro, piątek 27 listopada", "Poniedziałek, 30 listopada".
pub(in crate::chat_ops) fn day_heading(day: Date, now: Timestamp, zone: &TimeZone) -> String {
    let weekday = weekday_name(day);
    let date = clock::day_month(day, language::current());
    match clock::ordinal(day) - clock::ordinal(clock::wall(now, zone).date) {
        0 => tr_fmt!(
            "Dziś, {} {}",
            "Today, {} {}",
            "Heute, {}, {}",
            weekday,
            date
        ),
        1 => tr_fmt!(
            "Jutro, {} {}",
            "Tomorrow, {} {}",
            "Morgen, {}, {}",
            weekday,
            date
        ),
        _ => format!("{}, {date}", capital(weekday)),
    }
}
/// When a row goes out: "9:00", or "wt 8:00" for one that did not.
fn time_label(row: &Scheduled, zone: &TimeZone) -> String {
    let Some(at) = clock::parse(&row.send_at) else {
        return String::new();
    };
    let time = clock::clock_label(at, zone);
    if row.state == "failed" {
        let day = clock::wall(at, zone).date;
        format!("{} {time}", picker::weekday_short(clock::weekday(day)))
    } else {
        time
    }
}
/// Where a row goes, as the web names it: "# general", a channel elsewhere
/// with its server, the person of a conversation, or a deleted channel.
pub(in crate::chat_ops) fn goes_to(row: &Scheduled, social: &State) -> String {
    let t = &row.target;
    let label = if t.kind == "conversation" {
        let peer = t
            .conversation_id
            .as_ref()
            .and_then(|id| social.conversations.iter().find(|c| c.id == *id));
        match peer {
            Some(c) => tr_fmt!(
                "{} · wiadomość prywatna",
                "{} · private message",
                "{} · private Nachricht",
                c.peer.display_name
            ),
            None => web!("scheduled.target.conversation").into(),
        }
    } else {
        match (&t.channel_name, &t.server_name) {
            (None, _) => web!("scheduled.target.goneChannel").into(),
            (Some(channel), Some(server)) if t.elsewhere => format!("# {channel} · {server}"),
            (Some(channel), _) => format!("# {channel}"),
        }
    };
    plain(&label)
}
fn reason(row: &Scheduled) -> &'static str {
    match row.failure.as_ref().map(|f| f.code.as_str()) {
        Some("no_access") => web!("scheduled.failure.no_access"),
        Some("target_gone") => web!("scheduled.failure.target_gone"),
        Some("thread_gone") => web!("scheduled.failure.thread_gone"),
        Some("encrypted") => web!("scheduled.failure.encrypted"),
        _ => web!("scheduled.failure.other"),
    }
}
/// Only a failure with no lasting cause may go out on a second try.
fn retry(row: &Scheduled) -> bool {
    row.failure.as_ref().is_some_and(|f| f.code == "other")
}
fn meta(row: &Scheduled, social: &State) -> String {
    let mut parts = vec![goes_to(row, social)];
    let files = row.attachments.len();
    if files > 0 {
        parts.push(language::counted(
            files as u64,
            ["załącznik", "załączniki", "załączników"],
            ["attachment", "attachments"],
            ["Anhang", "Anhänge"],
        ));
    }
    if row.state == "failed" {
        parts.push(reason(row).into());
    }
    parts.join(" · ")
}
fn words(row: &Scheduled) -> String {
    match row.content.as_deref().map(str::trim) {
        Some(text) if !text.is_empty() => plain_lines(text),
        _ => web!("scheduled.onlyFiles").into(),
    }
}
fn plain_lines(text: &str) -> String {
    text.lines().map(plain).collect::<Vec<_>>().join("\n")
}
impl Queue {
    pub(in crate::chat_ops) fn new(source: Source, compact: bool) -> Self {
        Self {
            source,
            rows: vec![],
            loading: false,
            compact,
            focus: None,
            down: None,
            scroll: 0,
            editing: None,
            moving: None,
            asking: None,
            copied: None,
            working: None,
            now: None,
            zone: None,
        }
    }
    pub(in crate::chat_ops) fn loading(source: Source, compact: bool) -> Self {
        Self {
            loading: true,
            ..Self::new(source, compact)
        }
    }
    fn now(&self) -> Timestamp {
        self.now.unwrap_or_else(Timestamp::now)
    }
    fn zone(&self) -> TimeZone {
        self.zone.clone().unwrap_or_else(clock::zone)
    }
    fn index(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|r| r.id == id)
    }
    /// Takes the author's rows that belong here, soonest first and failed
    /// last; what is open on a row stays with it, and goes when the row does.
    pub(in crate::chat_ops) fn take(&mut self, mut rows: Vec<Scheduled>) {
        rows.retain(|r| self.source.holds(r));
        rows.sort_by_key(|r| (r.state == "failed", clock::parse(&r.send_at)));
        let focused = self.focus.and_then(|f| {
            let i = f.row()?;
            Some((f, self.rows.get(i)?.id.clone()))
        });
        self.rows = rows;
        self.loading = false;
        let ids: Vec<String> = self.rows.iter().map(|r| r.id.clone()).collect();
        let alive = |id: &String| ids.contains(id);
        if self.editing.as_ref().is_some_and(|(id, _)| !alive(id)) {
            self.editing = None;
            self.focus = None;
        }
        if self.moving.as_ref().is_some_and(|(id, _)| !alive(id)) {
            self.moving = None;
            self.focus = None;
        }
        if self.asking.as_ref().is_some_and(|id| !alive(id)) {
            self.asking = None;
            self.focus = None;
        }
        self.copied = self.copied.take().filter(alive);
        if let Some((spot, id)) = focused {
            self.focus = self.index(&id).map(|i| spot.on(i));
        }
    }
    fn waiting(&self) -> usize {
        self.rows.iter().filter(|r| r.state == "pending").count()
    }
    /// "2 wiadomości czekają, 1 nie wyszła", or that nothing waits.
    pub(in crate::chat_ops) fn summary(&self) -> String {
        let waiting = self.waiting();
        let failed = self.rows.len() - waiting;
        let mut parts = vec![];
        if waiting > 0 {
            parts.push(language::counted(
                waiting as u64,
                ["wiadomość czeka", "wiadomości czekają", "wiadomości czeka"],
                ["message waiting", "messages waiting"],
                ["Nachricht wartet", "Nachrichten warten"],
            ));
        }
        if failed > 0 {
            parts.push(language::counted(
                failed as u64,
                ["nie wyszła", "nie wyszły", "nie wyszło"],
                ["did not go out", "did not go out"],
                ["wurde nicht gesendet", "wurden nicht gesendet"],
            ));
        }
        if parts.is_empty() {
            web!("scheduled.none").into()
        } else {
            parts.join(", ")
        }
    }
    /// Waiting rows by the day they go out, then the ones that failed.
    fn groups(&self) -> Vec<(String, Vec<usize>)> {
        let (now, zone) = (self.now(), self.zone());
        let mut groups: Vec<(Option<Date>, String, Vec<usize>)> = vec![];
        let mut failed = vec![];
        for (i, row) in self.rows.iter().enumerate() {
            if row.state == "failed" {
                failed.push(i);
                continue;
            }
            let day = clock::parse(&row.send_at).map(|at| clock::wall(at, &zone).date);
            match groups.last_mut() {
                Some((d, _, items)) if *d == day => items.push(i),
                _ => groups.push((
                    day,
                    day.map_or(String::new(), |d| day_heading(d, now, &zone)),
                    vec![i],
                )),
            }
        }
        let mut out: Vec<(String, Vec<usize>)> =
            groups.into_iter().map(|(_, h, items)| (h, items)).collect();
        if !failed.is_empty() {
            out.push((web!("scheduled.failedGroup").into(), failed));
        }
        out
    }
    /// What can be done with a row, as its buttons stand.
    fn actions(&self, i: usize) -> Vec<Spot> {
        let Some(row) = self.rows.get(i) else {
            return vec![];
        };
        if row.state == "failed" {
            let mut list = vec![];
            if retry(row) {
                list.push(Spot::Send(i))
            }
            list.extend([Spot::Copy(i), Spot::Delete(i)]);
            list
        } else {
            vec![Spot::Send(i), Spot::Edit(i), Spot::Move(i), Spot::Delete(i)]
        }
    }
    fn editing_row(&self) -> Option<usize> {
        self.index(&self.editing.as_ref()?.0)
    }
    fn moving_row(&self) -> Option<usize> {
        self.index(&self.moving.as_ref()?.0)
    }
    fn asking_row(&self) -> Option<usize> {
        self.index(self.asking.as_ref()?)
    }
    /// Keyboard order: an open question or new time keeps it to itself;
    /// otherwise the head, then each row with its edit and its buttons.
    fn order(&self, head: &[Spot]) -> Vec<Spot> {
        if self.asking.is_some() {
            return vec![Spot::Back, Spot::Confirm];
        }
        if self.moving.is_some() {
            let mut list: Vec<Spot> = [Part::Prev, Part::Next, Part::Grid, Part::Time]
                .map(Spot::Pick)
                .into();
            list.extend([Spot::Keep, Spot::Reschedule]);
            return list;
        }
        let mut list = head.to_vec();
        let editing = self.editing_row();
        for (_, items) in self.groups() {
            for i in items {
                if editing == Some(i) {
                    list.extend([Spot::Field, Spot::Discard, Spot::Save]);
                }
                list.extend(self.actions(i));
            }
        }
        list
    }
    /// The row a spot belongs to, the edit's controls included.
    fn row_of(&self, spot: Spot) -> Option<usize> {
        match spot {
            Spot::Field | Spot::Discard | Spot::Save => self.editing_row(),
            s => s.row(),
        }
    }
}

struct Row {
    index: usize,
    frame: Rect,
    time: String,
    failed: bool,
    text: Vec<String>,
    field: Option<Rect>,
    meta: (i32, String),
    /// Every button, shown or not; hidden ones are left out of the spots.
    buttons: Vec<(Spot, Rect)>,
    /// Where the three dots stand while a waiting row's buttons hide.
    dots: Option<(i32, i32)>,
}
struct Question {
    frame: Rect,
    title: Vec<(i32, String)>,
    about: Vec<(i32, String)>,
    subject: Rect,
    words: Vec<(i32, String)>,
    error: Vec<(i32, String)>,
}
pub(in crate::chat_ops) struct Layout {
    pub frame: Rect,
    pub list: Rect,
    title: Option<(i32, i32)>,
    summary: (i32, i32, String),
    error: Vec<(i32, String)>,
    headings: Vec<(i32, i32, String)>,
    rows: Vec<Row>,
    empty: Vec<(i32, i32, String)>,
    skeleton: Option<Rect>,
    pub spots: Vec<(Spot, Rect)>,
    /// The new time's card and where its month and time are drawn.
    popover: Option<(Rect, Rect)>,
    question: Option<Question>,
    limit: u32,
    head: Vec<Spot>,
}
impl Layout {
    /// An open question or new time takes every press to itself.
    fn hit(&self, x: i32, y: i32) -> Option<Spot> {
        let open = |s: &Spot| match (&self.question, &self.popover) {
            (Some(_), _) => matches!(s, Spot::Back | Spot::Confirm),
            (None, Some(_)) => matches!(s, Spot::Keep | Spot::Reschedule),
            _ => self.head.contains(s) || self.list.contains(x, y),
        };
        self.spots
            .iter()
            .find(|(s, r)| r.contains(x, y) && open(s))
            .map(|(s, _)| *s)
    }
    fn rect(&self, spot: Spot) -> Option<Rect> {
        self.spots.iter().find(|(s, _)| *s == spot).map(|(_, r)| *r)
    }
}
/// A field of several rows: wrapped text, scrolled to keep the caret in view.
fn area_box(s: &mut Surface, r: Rect, d: &Draft, focused: bool) {
    s.rounded(r, 10, FIELD);
    s.border(r, 10, 1, if focused { LILAC } else { LINE });
    let inner = Rect::new(
        r.x + 12,
        r.y + 10,
        r.width.saturating_sub(24),
        r.height - 20,
    );
    let base = d.body.as_ptr() as usize;
    let lines: Vec<(usize, &str)> = wrap(&d.body, 14, inner.width.max(1))
        .map(|l| ((l.as_ptr() as usize).saturating_sub(base), l))
        .collect();
    let at = lines
        .iter()
        .rposition(|(start, _)| *start <= d.caret)
        .unwrap_or(0);
    let rows = (inner.height / 20).max(1) as usize;
    let first = (at + 1).saturating_sub(rows);
    s.with_clip(inner, |s| {
        for (i, (start, line)) in lines.iter().enumerate().skip(first).take(rows) {
            let y = inner.y + ((i - first) * 20) as i32;
            draw(s, inner.x, y + 1, line, 14, INK);
            if focused && i == at {
                let end = (d.caret - start).min(line.len());
                let x = inner.x + caret_x(line, 14, end) as i32;
                s.fill(Rect::new(x, y, 1, 20), LILAC);
            }
        }
    });
}
impl ChatScene {
    pub(in crate::chat_ops) fn queue(&self) -> Option<&Queue> {
        let sheet = self.tools.agenda.as_deref()?;
        match (&sheet.queue, &sheet.inbox) {
            (Some(q), _) => Some(q),
            (None, Some(inbox)) if inbox.scheduled => inbox.queue.as_deref(),
            _ => None,
        }
    }
    pub(in crate::chat_ops) fn queue_mut(&mut self) -> Option<&mut Queue> {
        let sheet = self.tools.agenda.as_deref_mut()?;
        match (&mut sheet.queue, &mut sheet.inbox) {
            (Some(q), _) => Some(q),
            (None, Some(inbox)) if inbox.scheduled => inbox.queue.as_deref_mut(),
            _ => None,
        }
    }
    /// Where the list stands: a dialog of its own over the room, or the
    /// inbox card under its tabs.
    pub(in crate::chat_ops) fn queue_layout(&self) -> Option<Layout> {
        let t = &self.tools;
        let q = self.queue()?;
        if !t.is_open() {
            return None;
        }
        let g = &self.geometry;
        let mut spots = vec![];
        let mut head = vec![];
        let (x, top, w, max_h, body_top);
        let mut title = None;
        let summary;
        if q.compact {
            let inbox = t.agenda.as_deref()?.inbox.as_deref()?;
            (x, w, max_h) = self.inbox_box();
            top = 0;
            let close = Rect::new(x + w as i32 - 42, top + 8, 32, 32);
            spots.push((Spot::Close, close));
            head.push(Spot::Close);
            for (i, (r, ..)) in inbox::tabs(inbox, x, top + inbox::HEAD as i32)
                .into_iter()
                .enumerate()
            {
                spots.push((Spot::Tab(i == 1), r));
                head.push(Spot::Tab(i == 1));
            }
            let area = top + (inbox::HEAD + inbox::TABS) as i32;
            summary = (x + 14, area + 11, q.summary());
            body_top = area + 32;
        } else {
            let narrow = g.w < 768;
            w = if narrow {
                g.w
            } else {
                g.w.saturating_sub(48).min(640)
            };
            max_h = if narrow {
                g.h.saturating_sub(12)
            } else {
                g.h.saturating_sub(48).min(720)
            };
            x = (g.w as i32 - w as i32) / 2;
            top = 0;
            title = Some((x + 20, 21));
            summary = (x + 20, 48, q.summary());
            let close = Rect::new(x + w as i32 - 52, 16, 32, 32);
            spots.push((Spot::Close, close));
            head.push(Spot::Close);
            body_top = 77;
        }
        // The error stands above the list, as the web's alert.
        let mut y = body_top;
        let mut error = vec![];
        for line in wrap(
            if t.busy { "" } else { &t.error },
            13,
            w.saturating_sub(40).max(1),
        ) {
            if !line.is_empty() {
                error.push((y + 1, line.to_owned()));
                y += 18;
            }
        }
        if !error.is_empty() {
            y += 8;
        }
        let list_top = y;
        let social = &self.social.list;
        let editing = q.editing_row();
        let narrow = w < 480;
        let mut headings = vec![];
        let mut rows = vec![];
        let mut empty = vec![];
        let mut skeleton = None;
        if q.loading {
            skeleton = Some(Rect::new(x, y, w, 3 * 64));
            y += 3 * 64;
        } else if q.rows.is_empty() {
            y += 8;
            for line in wrap(web!("scheduled.empty"), 13, w.saturating_sub(40).max(1)) {
                empty.push((x + 20, y + 1, line.to_owned()));
                y += 18;
            }
            y += 24;
        }
        let zone = q.zone();
        for (heading, items) in q.groups() {
            headings.push((x + 20, y + 10, heading));
            y += 32;
            for i in items {
                let row = &q.rows[i];
                let failed = row.state == "failed";
                let actions = q.actions(i);
                let sizes: Vec<u32> = actions
                    .iter()
                    .map(|a| match a {
                        Spot::Copy(_) => {
                            let label = if q.copied.as_deref() == Some(row.id.as_str()) {
                                web!("scheduled.copied")
                            } else {
                                web!("scheduled.copy")
                            };
                            width(label, 13) + 20
                        }
                        _ => ICON,
                    })
                    .collect();
                let bar = sizes.iter().sum::<u32>() + 2 * sizes.len().saturating_sub(1) as u32;
                let body_x = x + 20 + TIME_W + 12;
                let body_w = if narrow {
                    w.saturating_sub(88 + 14)
                } else {
                    w.saturating_sub(88 + 14 + bar + 12)
                }
                .max(40);
                let start = y;
                let mut cy = y + 10;
                let mut text = vec![];
                let mut field = None;
                let mut buttons = vec![];
                if editing == Some(i) {
                    let r = Rect::new(body_x, cy, body_w, AREA);
                    field = Some(r);
                    buttons.push((Spot::Field, r));
                    let by = cy + AREA as i32 + 8;
                    let save = button_width(web!("common.save"));
                    let cancel = button_width(web!("common.cancel"));
                    let sr = Rect::new(body_x + body_w as i32 - save as i32, by, save, BUTTON);
                    let dr = Rect::new(sr.x - 8 - cancel as i32, by, cancel, BUTTON);
                    buttons.push((Spot::Discard, dr));
                    buttons.push((Spot::Save, sr));
                    cy = by + BUTTON as i32;
                } else {
                    let said = words(row);
                    let all: Vec<&str> = wrap(&said, 14, body_w).collect();
                    for (n, line) in all.iter().take(2).enumerate() {
                        if n == 1 && all.len() > 2 {
                            text.push(elide(&format!("{line}…"), 14, body_w));
                        } else {
                            text.push((*line).to_owned());
                        }
                    }
                    cy += text.len().max(1) as i32 * TEXT_H;
                }
                let meta_y = cy + 3;
                let meta_text = elide(&meta(row, social), 12, body_w);
                cy = meta_y + 16;
                let content = (cy - (y + 10)).max(20);
                let (bx, by) = if narrow {
                    (x + 80, y + 10 + content + 2)
                } else {
                    (x + w as i32 - 14 - bar as i32, y + 4)
                };
                let mut ax = bx;
                for (a, size) in actions.iter().zip(&sizes) {
                    let h = if matches!(a, Spot::Copy(_)) { 30 } else { ICON };
                    buttons.push((*a, Rect::new(ax, by + (ICON - h) as i32 / 2, *size, h)));
                    ax += *size as i32 + 2;
                }
                let height = 10 + content + 10 + if narrow { 2 + ICON as i32 } else { 0 };
                let dots = (!narrow && !failed).then_some((x + w as i32 - 14 - 24, y + 12));
                rows.push(Row {
                    index: i,
                    frame: Rect::new(x, start, w, height as u32),
                    time: time_label(row, &zone),
                    failed,
                    text,
                    field,
                    meta: (meta_y, meta_text),
                    buttons,
                    dots,
                });
                y = start + height;
            }
        }
        y += 10;
        let content = (y - list_top).max(0) as u32;
        let frame_h = ((list_top - top) as u32 + content).min(max_h);
        let list_h = frame_h.saturating_sub((list_top - top) as u32);
        let limit = content.saturating_sub(list_h);
        let scroll = q.scroll.min(limit) as i32;
        // The dialog stands in the middle, or as a sheet from the bottom;
        // the inbox beside its bell.
        let dy = if q.compact {
            self.inbox_place(frame_h).y
        } else if g.w < 768 {
            g.h as i32 - frame_h as i32
        } else {
            (g.h as i32 - frame_h as i32) / 2
        };
        let frame = Rect::new(x, top + dy, w, frame_h);
        let list = Rect::new(x, list_top + dy, w, list_h);
        let mv = |r: Rect| Rect::new(r.x, r.y + dy - scroll, r.width, r.height);
        for (_, r) in &mut spots {
            r.y += dy;
        }
        let title = title.map(|(tx, ty)| (tx, ty + dy));
        let summary = (summary.0, summary.1 + dy, summary.2);
        let error: Vec<_> = error.into_iter().map(|(y, l)| (y + dy, l)).collect();
        let headings: Vec<_> = headings
            .into_iter()
            .map(|(hx, hy, h)| (hx, hy + dy - scroll, h))
            .collect();
        let empty: Vec<_> = empty
            .into_iter()
            .map(|(ex, ey, l)| (ex, ey + dy - scroll, l))
            .collect();
        let pointer = self.pointer;
        let focused_row = q.focus.and_then(|f| q.row_of(f));
        for row in &mut rows {
            row.frame = mv(row.frame);
            row.field = row.field.map(mv);
            row.meta.0 += dy - scroll;
            for (_, r) in &mut row.buttons {
                *r = mv(*r);
            }
            if let Some((_, dot_y)) = &mut row.dots {
                *dot_y += dy - scroll;
            }
            // Where there is room, a waiting row shows its buttons only
            // while it is pointed at or focused, and three dots until then.
            let shown = row.dots.is_none()
                || focused_row == Some(row.index)
                || pointer
                    .is_some_and(|(px, py)| row.frame.contains(px, py) && list.contains(px, py));
            if shown {
                row.dots = None;
            }
            for (spot, r) in &row.buttons {
                let edit = matches!(spot, Spot::Field | Spot::Discard | Spot::Save);
                if shown || edit {
                    spots.push((*spot, *r));
                }
            }
        }
        let skeleton = skeleton.map(mv);
        // A new time: the month and the time over the list.
        let popover = q.moving.as_ref().map(|(_, p)| {
            let pw = w.saturating_sub(16).min(320);
            let px = (x + w as i32 / 2 - 160).max(x + 8);
            let inner_w = pw.saturating_sub(28).max(1);
            let ph = 14 + p.height(inner_w) + 12 + 34 + 14;
            let py = (frame.y + 64).min(g.h as i32 - ph as i32 - 8).max(8);
            let card = Rect::new(px, py, pw, ph);
            let area = Rect::new(px + 14, py + 14, inner_w, p.height(inner_w));
            let foot = area.y + area.height as i32 + 12;
            let confirm = button_width(web!("composer.schedule.confirm"));
            let cancel = button_width(web!("common.cancel"));
            let cr = Rect::new(px + pw as i32 - 14 - confirm as i32, foot, confirm, 34);
            let kr = Rect::new(cr.x - 8 - cancel as i32, foot, cancel, 34);
            spots.push((Spot::Keep, kr));
            spots.push((Spot::Reschedule, cr));
            (card, area)
        });
        let question = q
            .asking_row()
            .map(|i| self.queue_question(&q.rows[i], &mut spots));
        Some(Layout {
            frame,
            list,
            title,
            summary,
            error,
            headings,
            rows,
            empty,
            skeleton,
            spots,
            popover,
            question,
            limit,
            head,
        })
    }
    /// "Usunąć zaplanowaną wiadomość?" with the message itself, as the
    /// web's question card.
    fn queue_question(&self, row: &Scheduled, spots: &mut Vec<(Spot, Rect)>) -> Question {
        let g = &self.geometry;
        let busy = self.tools.busy;
        let w = g.w.saturating_sub(32).min(400);
        let x = (g.w as i32 - w as i32) / 2;
        let inner = w.saturating_sub(48).max(1);
        let mut y = 22;
        let mut title = vec![];
        for line in wrap(web!("scheduled.deleteTitle"), 16, inner) {
            title.push((y + 2, line.to_owned()));
            y += 24;
        }
        y += 4;
        let mut about = vec![];
        for line in wrap(web!("scheduled.deleteDescription"), 14, inner) {
            about.push((y + 1, line.to_owned()));
            y += 21;
        }
        y += 12;
        let text = row
            .content
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map_or_else(|| web!("confirm.messageNoText").into(), plain_lines);
        let mut words = vec![];
        let all: Vec<&str> = wrap(&text, 13, inner.saturating_sub(24).max(1)).collect();
        for (n, line) in all.iter().take(3).enumerate() {
            let line = if n == 2 && all.len() > 3 {
                elide(&format!("{line}…"), 13, inner.saturating_sub(24))
            } else {
                (*line).to_owned()
            };
            words.push((y + 41 + n as i32 * 19, line));
        }
        let subject = Rect::new(x + 24, y, inner, 40 + words.len() as u32 * 19 + 10);
        y += subject.height as i32 + 16;
        let mut error = vec![];
        if !busy {
            for line in wrap(&self.tools.error, 12, inner).filter(|l| !l.is_empty()) {
                error.push((y + 1, line.to_owned()));
                y += 18;
            }
        }
        let [bw, cw] = answers(busy).map(|(_, b)| Place::Dialog.width(&b));
        let c = Rect::new(x + w as i32 - 24 - cw as i32, y, cw, 34);
        let b = Rect::new(c.x - 8 - bw as i32, y, bw, 34);
        y += 34 + 22;
        let top = ((g.h as i32 - y) / 2).max(24);
        spots.push((Spot::Back, Rect::new(b.x, b.y + top, b.width, b.height)));
        spots.push((Spot::Confirm, Rect::new(c.x, c.y + top, c.width, c.height)));
        let down = |v: Vec<(i32, String)>| -> Vec<(i32, String)> {
            v.into_iter().map(|(y, l)| (y + top, l)).collect()
        };
        Question {
            frame: Rect::new(x, top, w, y as u32),
            title: down(title),
            about: down(about),
            subject: Rect::new(subject.x, subject.y + top, subject.width, subject.height),
            words: down(words),
            error: down(error),
        }
    }
    /// The channel's list as a dialog of its own over the room.
    pub(in crate::chat_ops) fn draw_queue(&self, s: &mut Surface) -> bool {
        let alone = self.queue().is_some_and(|q| !q.compact);
        let layout = alone.then(|| self.queue_layout()).flatten();
        let open = layout.is_some();
        crate::dialog::show(
            s,
            "scheduled",
            &crate::dialog::SHEET,
            self.appearance.tones.scrim_strong,
            layout.map(|l| (l.frame, l)),
            |s, l| {
                s.rounded(l.frame, 16, PANEL);
                s.border(l.frame, 16, 1, LINE);
                if let Some((x, y)) = l.title {
                    draw(s, x, y, web!("scheduled.title"), 18, INK);
                }
                self.paint_queue(s, &l);
            },
        );
        open
    }
    /// Everything of the list but its card: the inbox draws its own.
    pub(in crate::chat_ops) fn paint_queue(&self, s: &mut Surface, l: &Layout) {
        let Some(q) = self.queue() else { return };
        let busy = self.tools.busy;
        let focus = q.focus;
        let (sx, sy, summary) = &l.summary;
        draw(s, *sx, *sy, summary, 13, DIM);
        if let Some(r) = l.rect(Spot::Close)
            && !q.compact
        {
            if focus == Some(Spot::Close) {
                s.rounded(r, 8, OVER);
                s.border(r, 8, 1, LILAC);
            }
            stellarr_ui::icons::draw(s, "x", r.x + 8, r.y + 8, 16, DIM);
        }
        for (y, line) in &l.error {
            draw(s, l.frame.x + 20, *y, line, 13, RED);
        }
        let pointer = self.pointer;
        let working = busy.then_some(q.working.as_deref()).flatten();
        s.with_clip(l.list, |s| {
            for (x, y, line) in &l.empty {
                draw(s, *x, *y, line, 13, DIM);
            }
            if let Some(r) = l.skeleton {
                for n in 0..3 {
                    let y = r.y + n * 64 + 14;
                    s.rounded(Rect::new(r.x + 20, y, 40, 10), 4, OVER);
                    s.rounded(
                        Rect::new(r.x + 88, y, r.width.saturating_sub(120) * 7 / 10, 10),
                        4,
                        OVER,
                    );
                    s.rounded(
                        Rect::new(r.x + 88, y + 20, r.width.saturating_sub(120) / 3, 8),
                        4,
                        OVER,
                    );
                }
            }
            for (x, y, heading) in &l.headings {
                draw(s, *x, *y, heading, 12, DIM);
            }
            for row in &l.rows {
                let f = row.frame;
                let hovered = pointer.is_some_and(|(x, y)| f.contains(x, y));
                let within = focus.and_then(|f| q.row_of(f)) == Some(row.index);
                if hovered || within {
                    s.fill(f, OVER);
                }
                s.fill(Rect::new(f.x, f.y, f.width, 1), LINE);
                draw(
                    s,
                    f.x + 20,
                    f.y + 13,
                    &row.time,
                    13,
                    if row.failed { RED } else { INK },
                );
                let body_x = f.x + 20 + TIME_W + 12;
                for (n, line) in row.text.iter().enumerate() {
                    draw(s, body_x, f.y + 11 + n as i32 * TEXT_H, line, 14, BODY);
                }
                if let Some(r) = row.field
                    && let Some((_, d)) = &q.editing
                {
                    area_box(s, r, d, focus == Some(Spot::Field));
                }
                draw(
                    s,
                    body_x,
                    row.meta.0,
                    &row.meta.1,
                    12,
                    if row.failed { RED } else { DIM },
                );
                let dim = working == Some(q.rows[row.index].id.as_str());
                for (spot, r) in &row.buttons {
                    let edit = matches!(spot, Spot::Field | Spot::Discard | Spot::Save);
                    if row.dots.is_some() && !edit {
                        continue;
                    }
                    let focused = focus == Some(*spot);
                    match spot {
                        Spot::Field => {}
                        Spot::Discard => button(s, *r, web!("common.cancel"), 1, focused, false),
                        Spot::Save => button(s, *r, web!("common.save"), 0, focused, dim),
                        Spot::Copy(_) => {
                            let over = pointer.is_some_and(|(x, y)| r.contains(x, y));
                            if over || focused {
                                s.rounded(*r, 8, PANEL);
                            }
                            if focused {
                                s.border(*r, 8, 1, LILAC);
                            }
                            let copied = q.copied.as_deref() == Some(q.rows[row.index].id.as_str());
                            let label = if copied {
                                web!("scheduled.copied")
                            } else {
                                web!("scheduled.copy")
                            };
                            draw(
                                s,
                                r.x + 10,
                                r.y + centred(13, r.height),
                                label,
                                13,
                                if over { INK } else { BODY },
                            );
                        }
                        _ => {
                            let over = pointer.is_some_and(|(x, y)| r.contains(x, y));
                            if (over || focused) && !dim {
                                s.rounded(*r, 8, PANEL);
                            }
                            if focused {
                                s.border(*r, 8, 1, LILAC);
                            }
                            let icon = match spot {
                                Spot::Send(_) => "send",
                                Spot::Edit(_) => "edit",
                                Spot::Move(_) => "clock",
                                _ => "trash",
                            };
                            let ink = if over && !dim { INK } else { DIM };
                            stellarr_ui::icons::draw(s, icon, r.x + 8, r.y + 8, 16, ink);
                        }
                    }
                }
                if let Some((x, y)) = row.dots {
                    stellarr_ui::icons::draw(s, "dots", x, y, 16, DIM);
                }
            }
        });
        if let (Some((card, area)), Some((_, p))) = (l.popover, &q.moving) {
            s.rounded(card, 12, PANEL);
            s.border(card, 12, 1, LINE);
            let part = match focus {
                Some(Spot::Pick(part)) => Some(part),
                _ => None,
            };
            p.draw(s, area, part);
            for spot in [Spot::Keep, Spot::Reschedule] {
                if let Some(r) = l.rect(spot) {
                    let (label, style) = if spot == Spot::Keep {
                        (web!("common.cancel"), 1)
                    } else {
                        (web!("composer.schedule.confirm"), 0)
                    };
                    let blocked = spot == Spot::Reschedule && p.checked().is_err();
                    button(s, r, label, style, focus == Some(spot), blocked);
                }
            }
        }
    }
    /// The question before a message is deleted, over the list wherever it
    /// stands.
    pub(in crate::chat_ops) fn draw_queue_question(&self, s: &mut Surface) {
        let layout = self.queue_layout();
        let asked = layout
            .as_ref()
            .and_then(|l| Some((l, l.question.as_ref()?)));
        crate::dialog::show(
            s,
            "scheduled question",
            &crate::dialog::QUESTION,
            self.appearance.tones.scrim_strong,
            asked.map(|(l, question)| (question.frame, (l, question))),
            |s, (l, question)| self.paint_queue_question(s, l, question),
        );
    }
    fn paint_queue_question(&self, s: &mut Surface, l: &Layout, question: &Question) {
        let busy = self.tools.busy;
        let focus = self.queue().and_then(|q| q.focus);
        s.rounded(question.frame, 14, PANEL);
        s.border(question.frame, 14, 1, LINE);
        let x = question.frame.x + 24;
        for (y, line) in &question.title {
            draw(s, x, *y, line, 16, INK);
        }
        for (y, line) in &question.about {
            draw(s, x, *y, line, 14, BODY);
        }
        let r = question.subject;
        s.rounded(r, 10, FIELD);
        s.border(r, 10, 1, LINE);
        crate::view::avatar(self, s, r.x + 12, r.y + 12, 20, &self.shell.me_id, None);
        let me = self.live.as_ref().map_or("", |l| l.me.as_str());
        draw(s, r.x + 40, r.y + 12 + centred(13, 20), me, 13, INK);
        for (y, line) in &question.words {
            draw(s, r.x + 12, *y, line, 13, BODY);
        }
        for (y, line) in &question.error {
            draw(s, x, *y, line, 12, RED);
        }
        let kit = self.kit(Place::Dialog, PANEL);
        for (spot, b) in answers(busy) {
            if let Some(r) = l.rect(spot) {
                let state = controls::State {
                    hot: self.pointer.is_some_and(|(x, y)| r.contains(x, y)),
                    focus: self.keyed(focus == Some(spot)),
                    off: busy,
                    down: false,
                };
                kit.button(s, r, &b, state);
            }
        }
    }
    /// Sends a change to a row as it was seen.
    fn queue_change(&mut self, i: usize, change: Change) {
        let Some(q) = self.queue_mut() else { return };
        let Some(row) = q.rows.get(i) else { return };
        let version = row.version();
        q.working = Some(row.id.clone());
        self.tools.page = None;
        self.tools.busy = true;
        self.tools.error.clear();
        let op = Op::Agenda(Request::Manage(version, change));
        self.action = Some(Action::Chat(self.active, op));
    }
    fn press_queue(&mut self, spot: Spot) {
        let Some(q) = self.queue_mut() else { return };
        let row = |q: &Queue, i: usize| q.rows.get(i).cloned();
        match spot {
            Spot::Close => self.tools = Tools::default(),
            Spot::Tab(scheduled) => self.inbox_tab(scheduled),
            Spot::Send(i) => self.queue_change(i, Change::Deliver),
            Spot::Edit(i) => {
                if let Some(r) = row(q, i) {
                    let words = r.content.unwrap_or_default();
                    q.editing = Some((r.id, picker::draft(words)));
                    q.focus = Some(Spot::Field);
                }
            }
            Spot::Move(i) => {
                if let Some(r) = row(q, i) {
                    let p = Picker::schedule(q.zone(), q.now, clock::parse(&r.send_at));
                    q.moving = Some((r.id, p));
                    q.focus = Some(Spot::Pick(Part::Grid));
                }
            }
            Spot::Delete(i) => {
                if let Some(r) = row(q, i) {
                    q.asking = Some(r.id);
                    q.focus = Some(Spot::Back);
                    self.tools.error.clear();
                }
            }
            Spot::Copy(i) => {
                if let Some(r) = row(q, i) {
                    q.copied = Some(r.id);
                    self.action = Some(Action::Copy(r.content.unwrap_or_default()));
                }
            }
            Spot::Field => q.focus = Some(Spot::Field),
            Spot::Discard => {
                let i = q.editing_row();
                q.editing = None;
                q.focus = i.map(Spot::Edit);
            }
            Spot::Save => {
                let Some(i) = q.editing_row() else { return };
                let words = q
                    .editing
                    .as_ref()
                    .map_or("", |(_, d)| d.body.trim())
                    .to_owned();
                if words.is_empty() && q.rows[i].attachments.is_empty() {
                    return;
                }
                self.queue_change(i, Change::Edit(words));
            }
            Spot::Pick(Part::Prev) => {
                if let Some((_, p)) = &mut q.moving {
                    p.shift(-1)
                }
            }
            Spot::Pick(Part::Next) => {
                if let Some((_, p)) = &mut q.moving {
                    p.shift(1)
                }
            }
            Spot::Pick(part) => q.focus = Some(Spot::Pick(part)),
            Spot::Keep => {
                let i = q.moving_row();
                q.moving = None;
                q.focus = i.map(Spot::Move);
            }
            Spot::Reschedule => {
                let Some(i) = q.moving_row() else { return };
                let Some(Ok(at)) = q.moving.as_ref().map(|(_, p)| p.checked()) else {
                    return;
                };
                q.moving = None;
                q.focus = Some(Spot::Move(i));
                self.queue_change(i, Change::Move(clock::utc_minute(at)));
            }
            Spot::Back => {
                let i = q.asking_row();
                q.asking = None;
                q.focus = i.map(Spot::Delete);
            }
            Spot::Confirm => {
                if let Some(i) = q.asking_row() {
                    self.queue_change(i, Change::Cancel)
                }
            }
        }
    }
    fn focus_queue(&mut self, spot: Spot, l: &Layout) {
        let Some(q) = self.queue_mut() else { return };
        q.focus = Some(spot);
        if let Some(r) = l.rect(spot).or_else(|| {
            // A hidden button scrolls its row into view.
            let i = q.row_of(spot)?;
            l.rows.iter().find(|r| r.index == i).map(|r| r.frame)
        }) && !l.head.contains(&spot)
            && l.popover.is_none()
            && l.question.is_none()
        {
            let top = r.y - l.list.y;
            let bottom = top + r.height as i32 - l.list.height as i32;
            let delta = if top < 0 { top } else { bottom.max(0) };
            q.scroll = q
                .scroll
                .min(l.limit)
                .saturating_add_signed(delta)
                .min(l.limit);
        }
    }
    /// Keys and pointer for the list, wherever it stands.
    pub(in crate::chat_ops) fn queue_event(&mut self, e: &Event) -> bool {
        let Some(l) = self.queue_layout() else {
            return false;
        };
        let pointer = self.pointer;
        let busy = self.tools.busy;
        let q = self.queue_mut().unwrap();
        let focus = q.focus;
        // Typing goes to the open edit or the new time.
        match (e, focus) {
            (Event::Text(v), Some(Spot::Field)) => {
                if let Some((_, d)) = &mut q.editing {
                    put(d, &v.replace("\r\n", "\n").replace('\r', "\n"), MAX_TEXT)
                }
                return true;
            }
            (Event::Key(Key::Enter), Some(Spot::Field)) => {
                if let Some((_, d)) = &mut q.editing {
                    put(d, "\n", MAX_TEXT)
                }
                return true;
            }
            (Event::Key(Key::Submit), Some(Spot::Field)) => {
                self.press_queue(Spot::Save);
                return true;
            }
            (
                Event::Key(
                    k @ (Key::Left
                    | Key::Right
                    | Key::Home
                    | Key::End
                    | Key::Backspace
                    | Key::Delete
                    | Key::SelectAll),
                ),
                Some(Spot::Field),
            ) => {
                if let Some((_, d)) = &mut q.editing {
                    if *k == Key::SelectAll {
                        d.anchor = Some(0);
                        d.caret = d.body.len();
                    } else {
                        d.edit(*k)
                    }
                }
                return true;
            }
            (Event::Extend(k), Some(Spot::Field)) => {
                if let Some((_, d)) = &mut q.editing {
                    d.move_key(*k, true)
                }
                return true;
            }
            (Event::Text(v), Some(Spot::Pick(Part::Time))) => {
                if let Some((_, p)) = &mut q.moving {
                    p.text(v)
                }
                return true;
            }
            (
                Event::Key(
                    k @ (Key::Left
                    | Key::Right
                    | Key::Home
                    | Key::End
                    | Key::Backspace
                    | Key::Delete
                    | Key::SelectAll),
                ),
                Some(Spot::Pick(Part::Time)),
            ) => {
                if let Some((_, p)) = &mut q.moving {
                    p.edit(*k)
                }
                return true;
            }
            (Event::Key(k), Some(Spot::Pick(part))) => {
                if let Some((_, p)) = &mut q.moving
                    && p.key(part, *k)
                {
                    return true;
                }
            }
            _ => {}
        }
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => {
                q.down = None;
                self.pointer = None;
            }
            Event::Down => {
                let Some((x, y)) = pointer else {
                    return true;
                };
                if let Some(qn) = &l.question
                    && !qn.frame.contains(x, y)
                {
                    if !busy {
                        let i = q.asking_row();
                        q.asking = None;
                        q.focus = i.map(Spot::Delete);
                    }
                    return true;
                }
                if let Some((card, area)) = l.popover {
                    if !card.contains(x, y) {
                        let i = q.moving_row();
                        q.moving = None;
                        q.focus = i.map(Spot::Move);
                        return true;
                    }
                    if area.contains(x, y) {
                        let Some((_, p)) = &mut q.moving else {
                            return true;
                        };
                        match p.hit(area, x, y) {
                            Some(Hit::Part(Part::Prev)) => p.shift(-1),
                            Some(Hit::Part(Part::Next)) => p.shift(1),
                            Some(Hit::Part(part)) => q.focus = Some(Spot::Pick(part)),
                            Some(Hit::Day(day)) => {
                                p.choose(day);
                                q.focus = Some(Spot::Pick(Part::Grid));
                            }
                            None => {}
                        }
                        return true;
                    }
                }
                if !l.frame.contains(x, y) && l.popover.is_none() && l.question.is_none() {
                    // A press outside closes it; past the inbox, it goes on.
                    if q.compact {
                        return self.press_beside_inbox().unwrap_or(true);
                    }
                    self.tools = Tools::default();
                    return true;
                }
                q.down = l.hit(x, y);
                if q.down == Some(Spot::Field) {
                    q.focus = Some(Spot::Field);
                }
            }
            Event::Up => {
                let hit = pointer.and_then(|(x, y)| l.hit(x, y));
                if let Some(spot) = q.down.take().filter(|d| Some(*d) == hit) {
                    q.focus = Some(spot);
                    self.press_queue(spot)
                }
            }
            Event::Scroll(d) => {
                if l.popover.is_none() && l.question.is_none() {
                    q.scroll = q
                        .scroll
                        .min(l.limit)
                        .saturating_add_signed((*d).clamp(-240, 240) as i32)
                        .min(l.limit)
                }
            }
            Event::Key(k @ (Key::PageUp | Key::PageDown)) => {
                let page = l.list.height.saturating_sub(30).max(1) as i32;
                let sign = if *k == Key::PageUp { -1 } else { 1 };
                q.scroll = q
                    .scroll
                    .min(l.limit)
                    .saturating_add_signed(sign * page)
                    .min(l.limit)
            }
            Event::Tab { reverse } => {
                let order = q.order(&l.head);
                let at = focus.and_then(|f| order.iter().position(|s| *s == f));
                let n = order.len().max(1);
                let next = match (at, *reverse) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(a), false) => (a + 1) % n,
                    (Some(a), true) => (a + n - 1) % n,
                };
                if let Some(spot) = order.get(next).copied() {
                    self.focus_queue(spot, &l)
                }
            }
            Event::Key(k @ (Key::Up | Key::Down)) if q.asking.is_none() && q.moving.is_none() => {
                // Up and Down walk the rows, landing on each one's first button.
                let firsts: Vec<Spot> = q
                    .groups()
                    .into_iter()
                    .flat_map(|(_, items)| items)
                    .filter_map(|i| q.actions(i).first().copied())
                    .collect();
                let at = focus
                    .and_then(|f| q.row_of(f))
                    .and_then(|i| firsts.iter().position(|s| s.row() == Some(i)));
                let next = match (at, *k == Key::Down) {
                    (None, true) => Some(0),
                    (None, false) => None,
                    (Some(a), true) => Some((a + 1).min(firsts.len().saturating_sub(1))),
                    (Some(a), false) => a.checked_sub(1),
                };
                if let Some(spot) = next.and_then(|i| firsts.get(i).copied()) {
                    self.focus_queue(spot, &l)
                }
            }
            Event::Key(Key::Enter | Key::Submit) => {
                if let Some(spot) = focus {
                    self.press_queue(spot)
                }
            }
            Event::Text(v) if v == " " => {
                if let Some(spot) = focus {
                    self.press_queue(spot)
                }
            }
            Event::Key(Key::Escape) => {
                if q.asking.is_some() {
                    self.press_queue(Spot::Back)
                } else if q.moving.is_some() {
                    self.press_queue(Spot::Keep)
                } else if q.editing.is_some() {
                    self.press_queue(Spot::Discard)
                } else {
                    self.tools = Tools::default()
                }
            }
            _ => {}
        }
        true
    }
    /// A change went through. Nothing is read again: the hub sends the row
    /// as it now is, here and in the author's other windows, and every list
    /// takes it from there. After scheduling from the sheet, the sheet
    /// closes and the bar over the field counts the new message.
    pub(in crate::chat_ops) fn queue_result(&mut self, view: View) -> Option<View> {
        match view {
            // The author's list goes to the scene, never through a dialog.
            View::AccountQueue(_) => return None,
            View::Changed(_, Request::AccountQueue) => {}
            view => return Some(view),
        }
        let Some(q) = self.queue_mut() else {
            // A message saved from the sheet: as on the web, the sheet goes
            // and the bar over the field shows what waits, with no list.
            self.tools = Tools::default();
            self.notice("");
            return None;
        };
        if q.editing.is_some() && q.working == q.editing.as_ref().map(|e| e.0.clone()) {
            q.editing = None;
            q.focus = None;
        }
        if q.asking.is_some() {
            q.focus = q.asking_row().map(Spot::Delete);
            q.asking = None;
        }
        q.working = None;
        None
    }
    /// The inbox's tab counts the author's list as soon as the inbox opens.
    pub(in crate::chat_ops) fn want_scheduled_count(&mut self) {
        let rows = self.scheduled.clone();
        let inbox = self
            .tools
            .agenda
            .as_deref_mut()
            .and_then(|s| s.inbox.as_deref_mut())
            .filter(|i| i.queue.is_none() && !i.loading);
        let Some(inbox) = inbox else { return };
        if let Some(rows) = rows {
            let mut queue = Queue::new(Source::Account, true);
            queue.take(rows);
            inbox.queue = Some(Box::new(queue));
        } else {
            self.need_scheduled()
        }
    }
    /// Asks for the author's list in the background. What the hub says from
    /// now on is kept, to be applied again over the answer.
    pub(in crate::chat_ops) fn want_scheduled(&mut self) {
        self.scheduled_stale = true;
        self.scheduled_heard = Some(vec![]);
    }
    /// A list opened before the author's list was read: it is asked for
    /// again, in case an earlier read was lost, keeping what the hub said
    /// since that one went out.
    pub(super) fn need_scheduled(&mut self) {
        if self.scheduled.is_none() && !self.scheduled_stale {
            self.scheduled_stale = true;
            self.scheduled_heard.get_or_insert_with(Vec::new);
        }
    }
    /// The author's list as read, with what the hub said meanwhile applied
    /// over it, as the web's adapter does.
    pub(crate) fn take_scheduled(&mut self, mut rows: Vec<Scheduled>) {
        // A newer read is still to come: it needs the same changes.
        let heard = if self.scheduled_stale {
            self.scheduled_heard.clone()
        } else {
            self.scheduled_heard.take()
        };
        for change in heard.into_iter().flatten() {
            apply(&mut rows, change)
        }
        self.show_scheduled(rows);
    }
    /// One row as the hub sent it: made, changed, failed, deleted or sent,
    /// here or in another of the author's windows.
    pub fn hear_scheduled(&mut self, change: Queued) {
        if let Some(heard) = &mut self.scheduled_heard {
            heard.push(change.clone());
        }
        // Before the first read there is nothing to change; the read will
        // bring it.
        let Some(mut rows) = self.scheduled.clone() else {
            return;
        };
        apply(&mut rows, change);
        self.show_scheduled(rows);
    }
    /// The author's list could not be read. A list waiting for it says why,
    /// and the next list to open asks again.
    pub(in crate::chat_ops) fn scheduled_unread(&mut self, error: &'static str) {
        if !self.scheduled_stale {
            self.scheduled_heard = None;
        }
        if let Some(q) = self.queue_mut().filter(|q| q.loading) {
            q.loading = false;
            self.tools.error = language::worker_message(error).into();
        }
    }
    /// Every open list and the bars over the fields show the author's list
    /// as it now is; what is open on a row stays with it.
    fn show_scheduled(&mut self, rows: Vec<Scheduled>) {
        let sheet = self.tools.agenda.as_deref_mut();
        if let Some(sheet) = sheet {
            if let Some(inbox) = sheet.inbox.as_deref_mut().filter(|i| !i.loading) {
                inbox
                    .queue
                    .get_or_insert_with(|| Box::new(Queue::new(Source::Account, true)))
                    .take(rows.clone())
            }
            if let Some(q) = sheet.queue.as_deref_mut() {
                q.take(rows.clone())
            }
        }
        let before = (self.waiting_here(), self.thread_waiting());
        self.scheduled = Some(rows);
        self.waiting_changed(before);
    }
    /// The reader's channels changed: the session says again where each of
    /// the author's messages goes, so the bars and the channel lists follow.
    pub fn place_scheduled_again(&mut self, mut place: impl FnMut(&mut Scheduled)) {
        for change in self.scheduled_heard.iter_mut().flatten() {
            if let Queued::Changed(row) = change {
                place(row)
            }
        }
        let Some(mut rows) = self.scheduled.clone() else {
            return;
        };
        rows.iter_mut().for_each(&mut place);
        self.show_scheduled(rows);
    }
    /// Opens a conversation's scheduled messages, as the bar over the web's
    /// field does.
    pub(crate) fn open_conversation_scheduled(&mut self, id: String) {
        self.open_scheduled_list(Source::Conversation(id))
    }
    /// Opens the channel's scheduled messages, as the bar over the web's
    /// field does.
    pub fn open_scheduled(&mut self) {
        self.open_scheduled_list(Source::Channel(self.active))
    }
    /// Opens the open thread's scheduled replies, as the bar over the web's
    /// thread field does. The list is the author's, not a post to the
    /// thread, so nothing the thread's composer left in the tools carries
    /// its changes there.
    pub(crate) fn open_thread_scheduled(&mut self) {
        let Some((channel, root)) = self.panel.thread_place() else {
            return;
        };
        let source = Source::Thread(channel, root.to_owned());
        self.close_thread_tools();
        self.open_scheduled_list(source)
    }
    /// A list of the author's messages for one place, from the list at
    /// hand, or waiting for it while it is read.
    fn open_scheduled_list(&mut self, source: Source) {
        let mut queue = Queue::new(source, false);
        match self.scheduled.clone() {
            Some(rows) => queue.take(rows),
            None => {
                queue.loading = true;
                self.need_scheduled()
            }
        }
        self.tools.show(web!("scheduled.title"), "", vec![]);
        self.tools.agenda = Some(Box::new(Sheet::queue(queue)));
    }
}

#[cfg(test)]
impl ChatScene {
    /// The open list's conversation and rows, for tests outside the agenda.
    pub(crate) fn scheduled_list(&self) -> Option<(Option<&str>, Vec<&str>)> {
        let q = self.queue()?;
        let ids = q.rows.iter().map(|r| r.id.as_str()).collect();
        let only = match &q.source {
            Source::Conversation(id) => Some(id.as_str()),
            _ => None,
        };
        Some((only, ids))
    }
}
#[cfg(test)]
mod tests;
