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
use crate::controls::{Button, Look, Place, State as Held};
use crate::editor::{Stretch, Written};
use crate::suggestions::people::scroll_mark;
use fields::{Column, Words, edit, inside, paint_words, put, px};
use picker::{Hit, Part};
use stellarr_client::chat_ops::agenda::{
    Scheduled,
    account::Change,
    clock::{Date, TimeZone, Timestamp},
};
use stellarr_client::live::Queued;
use stellarr_client::social::State;
use stellarr_ui::text::{Face, LineBox};
use when::{Card, Outcome, When};
mod access;
pub(crate) use access::Stop;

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
/// What is asked before a waiting message goes.
fn delete_words() -> ask::Words {
    ask::Words {
        title: web!("scheduled.deleteTitle"),
        detail: web!("scheduled.deleteDescription"),
        yes: web!("scheduled.delete"),
        busy: web!("confirm.deleting"),
        failure: web!("scheduled.actionFailed"),
        danger: true,
    }
}
/// Why a message for later, or a change to one, was refused, in the web's
/// words for its list and its field (`SCHEDULE_REFUSALS`).
pub(crate) fn failure(why: &str) -> &'static str {
    use stellarr_client::chat_ops::agenda::{account::CHANGED, refused as r};
    match why {
        r::TIME => web!("composer.schedule.refused.time"),
        r::CONTENT => web!("composer.schedule.refused.content"),
        r::ATTACHMENTS => web!("composer.schedule.refused.attachments"),
        r::LIMIT => web!("composer.schedule.refused.limit"),
        r::ENCRYPTED => web!("composer.schedule.refused.encrypted"),
        r::FAILED => web!("composer.schedule.refused.failed"),
        r::FORBIDDEN => web!("composer.schedule.refused.forbidden"),
        r::SLOW => web!("composer.schedule.refused.slowMode"),
        CHANGED => web!("composer.schedule.refused.changed"),
        _ => web!("composer.schedule.refused.other"),
    }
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
const TITLE: Face = Face::new(18, 700);
const SMALL: Face = Face::new(13, 400);
const DAY: Face = Face::new(12, 600);
const TIME: Face = Face::new(13, 600).tabular();
const SAID: Face = Face::new(14, 400);
const META: Face = Face::new(12, 400);
const TOOL: Face = Face::new(13, 550);
/// Their lines, in hundredths of a pixel: the page's 1.6 but for what a
/// message says.
const TITLE_LINE: u32 = 2880;
const SMALL_LINE: u32 = 2080;
const DAY_LINE: u32 = 1920;
const SAID_LINE: u32 = 2030;
const META_LINE: u32 = 1920;
/// `.edit textarea`.
const EDIT_HAND: Hand = Hand::area(2240, 10, 8);
/// `.time`.
const TIME_W: u32 = 56;
/// Where a row's words begin: 20 px, the time and 12 px.
const BODY_X: i32 = 88;
/// Three lines to write in, 8 px over and under them and the line around, in
/// hundredths of a pixel, as is the shared button.
const EDIT: u32 = 8520;
/// Its `min-height`, in pixels.
const EDIT_LEAST: i32 = 64;
const BUTTON: u32 = 3600;
/// The page's scroll bar.
const BAR: u32 = 8;
/// A list narrower than this has a row's buttons under its words.
const NARROW: u32 = 480;

/// A change on its way.
struct Sent {
    /// The number its answer comes back under.
    tag: u64,
    row: String,
    /// It takes the words being written.
    words: bool,
}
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
    /// How high the corner of their field was dragged.
    stretch: Stretch,
    /// A press in the words is held: it marks them.
    marking: bool,
    /// The row getting a new time, and the card that picks it.
    pub moving: Option<(String, When)>,
    /// The failed row whose words were copied last.
    pub copied: Option<String>,
    /// The changes on their way, one at a time for each row.
    sent: Vec<Sent>,
    /// The number taken when the connection came back. What went out before
    /// it may never be answered, so it no longer holds its row.
    old: u64,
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
pub(super) fn weekday_name(day: Date) -> &'static str {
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
/// What a message says, its lines run together as the web's row runs them.
fn words(row: &Scheduled) -> String {
    let text = plain_lines(row.content.as_deref().unwrap_or_default());
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        web!("scheduled.onlyFiles").into()
    } else {
        words.join(" ")
    }
}
/// At most two lines of `text`, the second cut where there is more.
fn two_lines(text: &str, room: u32) -> Vec<String> {
    let mut lines = SAID.wrap(text, room);
    let mut two: Vec<String> = lines.by_ref().take(2).map(str::to_owned).collect();
    if lines.next().is_some() {
        let more = format!("{}…", two[1].trim_end());
        two[1] = crate::shell::ellipsize_face(&more, SAID, room);
    }
    two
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
            marking: false,
            stretch: Stretch::default(),
            moving: None,
            copied: None,
            sent: vec![],
            old: 0,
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
    /// Whether a change of `row` is on its way.
    fn works(&self, row: &str) -> bool {
        let mut sent = self.sent.iter().filter(|s| s.tag > self.old);
        sent.any(|s| s.row == row)
    }
    /// Whether `spot` waits for such a change. The words may still be
    /// written, left and copied meanwhile.
    fn waits(&self, spot: Spot) -> bool {
        let free = matches!(spot, Spot::Field | Spot::Discard | Spot::Copy(_));
        let row = self.row_of(spot).and_then(|i| self.rows.get(i));
        !free && row.is_some_and(|row| self.works(&row.id))
    }
    fn moving_row(&self) -> Option<usize> {
        self.index(&self.moving.as_ref()?.0)
    }
    /// The stops on a row: its edit's while its words are changed, then its
    /// buttons.
    fn stops(&self, i: usize) -> Vec<Spot> {
        let mut list = vec![];
        if self.editing_row() == Some(i) {
            list.extend([Spot::Field, Spot::Discard, Spot::Save]);
        }
        list.extend(self.actions(i));
        list
    }
    /// Keyboard order: the head, then each row with its edit and its
    /// buttons.
    fn order(&self, head: &[Spot]) -> Vec<Spot> {
        let mut list = head.to_vec();
        let rows = self.groups().into_iter().flat_map(|(_, items)| items);
        list.extend(rows.flat_map(|i| self.stops(i)));
        list
    }
    /// The row a spot belongs to, the edit's controls included.
    fn row_of(&self, spot: Spot) -> Option<usize> {
        match spot {
            Spot::Field | Spot::Discard | Spot::Save => self.editing_row(),
            s => s.row(),
        }
    }
    fn copy_label(&self, row: &Scheduled) -> &'static str {
        if self.copied.as_deref() == Some(row.id.as_str()) {
            web!("scheduled.copied")
        } else {
            web!("scheduled.copy")
        }
    }
}

struct Row {
    index: usize,
    frame: Rect,
    /// Its buttons, which hide until the row is pointed at where they may.
    buttons: Vec<(Spot, Rect)>,
    hides: bool,
    shown: bool,
    /// The person it goes to, drawn before the place.
    face: Option<(Rect, String)>,
}
pub(in crate::chat_ops) struct Layout {
    pub frame: Rect,
    pub list: Rect,
    /// The words of the head and of the list, and where each begins.
    top: Vec<Words>,
    top_at: (i32, i32),
    words: Vec<Words>,
    words_at: (i32, i32),
    rows: Vec<Row>,
    pub spots: Vec<(Spot, Rect)>,
    /// The card that picks a new time.
    popover: Option<Card>,
    limit: u32,
    scroll: u32,
    head: Vec<Spot>,
}
impl Layout {
    /// An open new time takes every press to itself.
    fn hit(&self, x: i32, y: i32) -> Option<Spot> {
        let open = |s: &Spot| {
            self.popover.is_none() && (self.head.contains(s) || self.list.contains(x, y))
        };
        self.spots
            .iter()
            .find(|(s, r)| r.contains(x, y) && open(s))
            .map(|(s, _)| *s)
    }
    pub(super) fn rect(&self, spot: Spot) -> Option<Rect> {
        self.spots.iter().find(|(s, _)| *s == spot).map(|(_, r)| *r)
    }
}
/// How the rows of a list are laid out.
#[derive(Clone, Copy)]
struct Shape {
    /// A row's buttons stand under its words.
    narrow: bool,
    /// Under a finger the buttons are 44 px and never hide.
    coarse: bool,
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
    /// The head: the title and the way out of a dialog of its own, the
    /// count line, and why the last change was refused.
    fn write_queue_head(&self, q: &Queue, c: &mut Column<Spot>) {
        if q.compact {
            c.y += 1000;
            let room = c.wide.saturating_sub(28);
            c.text((14, room), &q.summary(), SMALL, SMALL_LINE, DIM);
            c.y += 400;
        } else {
            let side = if self.shell.coarse { 44 } else { 32 };
            c.y += 2000;
            c.part(
                Spot::Close,
                c.wide as i32 - 20 - side as i32,
                side,
                100 * side,
            );
            let room = c.wide.saturating_sub(40 + 12 + side);
            c.text((20, room), web!("scheduled.title"), TITLE, TITLE_LINE, INK);
            c.y += 300;
            // Nothing is said of a list that is still being read.
            if q.loading {
                c.y += SMALL_LINE;
            } else {
                c.text((20, room), &q.summary(), SMALL, SMALL_LINE, DIM);
            }
            c.y += 1200;
        }
        let t = &self.tools;
        if !t.busy && t.ask.is_none() && !t.error.is_empty() {
            let room = c.wide.saturating_sub(40);
            c.text((20, room), &t.error, SMALL, SMALL_LINE, RED);
            c.y += 800;
        }
    }
    /// The days and the rows under them.
    fn write_queue(&self, q: &Queue, c: &mut Column<Spot>, shape: Shape) -> Vec<Row> {
        let mut rows = vec![];
        if q.loading {
            return rows;
        }
        let room = c.wide.saturating_sub(40);
        if q.rows.is_empty() {
            c.y += 800;
            c.text((20, room), web!("scheduled.empty"), SMALL, SMALL_LINE, DIM);
            c.y += 2400;
            return rows;
        }
        for (day, items) in q.groups() {
            c.y += 1000;
            c.text((20, room), &day, DAY, DAY_LINE, DIM);
            c.y += 600;
            rows.extend(items.into_iter().map(|i| self.write_row(q, c, i, shape)));
        }
        c.y += 1000;
        rows
    }
    fn write_row(&self, q: &Queue, c: &mut Column<Spot>, i: usize, shape: Shape) -> Row {
        let row = &q.rows[i];
        let failed = row.state == "failed";
        let side = if shape.coarse { 44 } else { 32 };
        let (copy, text_tall) = (q.copy_label(row), if shape.coarse { 44 } else { 30 });
        let actions: Vec<(Spot, u32, u32)> = (q.actions(i).into_iter())
            .map(|spot| match spot {
                Spot::Copy(_) => (spot, TOOL.width(copy) + 20, text_tall),
                _ => (spot, side, side),
            })
            .collect();
        let bar = actions.iter().map(|(_, w, _)| w + 2).sum::<u32>() - 2;
        let beside = if shape.narrow { 0 } else { bar + 12 };
        let room = (c.wide.saturating_sub(BODY_X as u32 + 14 + beside)).max(40);
        // The line above it and 10 px.
        let from = c.y;
        c.y += 1100;
        let top = c.y;
        c.y += 100;
        let time = time_label(row, &q.zone());
        let ink = if failed { RED } else { INK };
        c.text((20, TIME_W), &time, TIME, SMALL_LINE, ink);
        let under_time = c.y;
        c.y = top;
        if q.editing_row() == Some(i) {
            let tall = q.stretch.tall().map_or(EDIT, |tall| 100 * tall as u32);
            c.part(Spot::Field, BODY_X, room, tall);
            c.y += tall + 800;
            let wide = |look, name| Place::Room.width(&Button::new(look, name));
            let no = wide(Look::Plain, web!("common.cancel"));
            let yes = wide(Look::Primary, web!("common.save"));
            let x = BODY_X + room as i32 - yes as i32;
            c.part(Spot::Discard, x - 8 - no as i32, no, BUTTON);
            c.part(Spot::Save, x, yes, BUTTON);
            c.y += BUTTON;
        } else {
            for line in two_lines(&words(row), room) {
                c.text((BODY_X, room), &line, SAID, SAID_LINE, BODY);
            }
        }
        c.y += 300;
        let social = &self.social.list;
        let peer = (row.target.conversation_id.as_ref())
            .and_then(|id| social.conversations.iter().find(|c| c.id == *id))
            .map(|c| &c.peer)
            .filter(|peer| peer.avatar_url.is_some());
        let (x, line) = (BODY_X + if peer.is_some() { 22 } else { 0 }, c.y);
        let ink = if failed { RED } else { DIM };
        let left = (room as i32 + BODY_X - x).max(1) as u32;
        c.text((x, left), &meta(row, social), META, META_LINE, ink);
        let face = peer.map(|peer| {
            let at = Rect::new(BODY_X, px((line + c.y) / 2) - 8, 16, 16);
            (at, peer.id.clone())
        });
        let under = c.y.max(under_time);
        let (mut x, tools) = if shape.narrow {
            (80, under + 200)
        } else {
            (c.wide as i32 - 14 - bar as i32, top)
        };
        let mut buttons = vec![];
        for (spot, wide, tall) in actions {
            let y = px(tools) + (side as i32 - tall as i32) / 2;
            buttons.push((spot, Rect::new(x, y, wide, tall)));
            x += wide as i32 + 2;
        }
        c.y = under.max(tools + 100 * side) + 1000;
        Row {
            index: i,
            frame: Rect::new(0, px(from), c.wide, (px(c.y) - px(from)) as u32),
            buttons,
            hides: !(failed || shape.narrow || shape.coarse),
            shown: true,
            face,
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
        let phone = g.w <= 767;
        let mut spots = vec![];
        // The card, how tall it may be, and what of it is over the head.
        let (x, w, most, over) = if q.compact {
            let inbox = t.agenda.as_deref()?.inbox.as_deref()?;
            let (x, w, most) = self.inbox_box();
            let (head, side) = self.inbox_head(inbox);
            let left = x + w as i32 - 10 - side as i32;
            let close = Rect::new(left, (head - 1 - side) as i32 / 2, side, side);
            spots.push((Spot::Close, close));
            let left = 64 * x + self.inbox_rest();
            let tabs = inbox::tabs(inbox, left, head as i32);
            for (i, (r, ..)) in tabs.into_iter().enumerate() {
                spots.push((Spot::Tab(i == 1), r));
            }
            (x, w, most, head + inbox::TABS)
        } else if phone {
            (0, g.w, g.h.saturating_sub(12), 1)
        } else {
            let w = g.w.saturating_sub(48).min(640);
            let most = g.h.saturating_sub(48).min(720);
            ((g.w - w) as i32 / 2, w, most, 1)
        };
        // It has a line of one pixel.
        let inner = w.saturating_sub(2);
        let shape = Shape {
            narrow: inner < NARROW,
            coarse: self.shell.coarse,
        };
        let write_head = |lead| {
            let mut c = Column::new(inner, lead);
            self.write_queue_head(q, &mut c);
            c
        };
        let write = |wide: u32, lead| {
            let mut c = Column::new(wide.max(1), lead);
            let rows = self.write_queue(q, &mut c, shape);
            (c, rows)
        };
        // Heights in hundredths of a pixel, as where the card stands.
        let mut head = write_head(0);
        let before = 100 * over + head.y;
        let room = (100 * most).saturating_sub(before + 100);
        let (mut c, mut rows) = write(inner, 0);
        if c.y > room {
            (c, rows) = write(inner.saturating_sub(BAR), 0);
        }
        let whole = c.y;
        let tall = whole.min(room);
        let height = before + tall + 100;
        // The dialog stands in the middle, or as a sheet from the bottom;
        // the inbox beside its bell.
        let from = if q.compact {
            100 * self.inbox_place(px(height) as u32).y.max(0) as u32
        } else {
            (100 * g.h).saturating_sub(height) / if phone { 1 } else { 2 }
        };
        let under = from + before;
        if from % 100 > 0 {
            head = write_head(from % 100);
        }
        if under % 100 > 0 {
            (c, rows) = write(c.wide, under % 100);
        }
        let top = px(from);
        for (_, r) in &mut spots {
            r.y += top;
        }
        let limit = px(whole - tall) as u32;
        let scroll = q.scroll.min(limit);
        let list = Rect::new(
            x + 1,
            px(under),
            inner,
            (px(under + tall) - px(under)) as u32,
        );
        let top_at = (x + 1, (from / 100 + over) as i32);
        let words_at = (x + 1, (under / 100) as i32 - scroll as i32);
        let to = |(x, y): (i32, i32), r: Rect| Rect::new(r.x + x, r.y + y, r.width, r.height);
        spots.extend(head.parts.iter().map(|(spot, r)| (*spot, to(top_at, *r))));
        let head_spots = spots.iter().map(|(spot, _)| *spot).collect();
        spots.extend(c.parts.iter().map(|(spot, r)| (*spot, to(words_at, *r))));
        let pointer = self.pointer.filter(|_| t.ask.is_none());
        let focused = q.focus.and_then(|f| q.row_of(f));
        for row in &mut rows {
            row.frame = to(words_at, row.frame);
            if let Some((r, _)) = &mut row.face {
                *r = to(words_at, *r);
            }
            for (_, r) in &mut row.buttons {
                *r = to(words_at, *r);
            }
            // Where there is room, a waiting row shows its buttons only
            // while it is pointed at or focused, and three dots until then.
            row.shown = !row.hides
                || focused == Some(row.index)
                || pointer.is_some_and(|(x, y)| row.frame.contains(x, y) && list.contains(x, y));
            if row.shown {
                spots.extend(row.buttons.iter().copied());
            }
        }
        // `.list .picker`: 64 px down the list, in the middle of it.
        let popover = q.moving.as_ref().map(|(_, when)| {
            let left = (inner as i32 / 2 - 160).max(8);
            let wide = inner.saturating_sub(16).min(320);
            Card::new(&when.picker, x + 1 + left, wide, |tall| {
                let lowest = 100 * (g.h as i32 - 8) - tall;
                (100 * (top_at.1 + 64)).min(lowest).max(800)
            })
        });
        Some(Layout {
            frame: Rect::new(x, top, w, (px(from + height) - top) as u32),
            list,
            top: head.words,
            top_at,
            words: c.words,
            words_at,
            rows,
            spots,
            popover,
            limit,
            scroll,
            head: head_spots,
        })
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
                self.paint_sheet_card(s, l.frame, self.geometry.w <= 767);
                self.paint_queue(s, &l);
            },
        );
        open
    }
    /// Everything of the list but its card: the inbox draws its own.
    pub(in crate::chat_ops) fn paint_queue(&self, s: &mut Surface, l: &Layout) {
        let Some(q) = self.queue() else { return };
        let free = self.tools.ask.is_none() && l.popover.is_none();
        let pointer = self.pointer.filter(|_| free);
        let over = |r: Rect| pointer.is_some_and(|(x, y)| r.contains(x, y));
        let held = |spot: Spot, r: Rect| Held {
            hot: over(r),
            down: q.down == Some(spot),
            focus: free && self.keyed(q.focus == Some(spot)),
            off: q.waits(spot),
        };
        let mut note = None;
        paint_words(s, &l.top, l.top_at);
        if let Some(r) = l.rect(Spot::Close).filter(|_| !q.compact) {
            self.paint_queue_tool(s, r, "x", held(Spot::Close, r));
            note = over(r).then_some((r, web!("common.close")));
        }
        s.with_clip(l.list, |s| {
            let within = q.focus.and_then(|f| q.row_of(f));
            let listed = pointer.is_some_and(|(x, y)| l.list.contains(x, y));
            for row in &l.rows {
                let f = row.frame;
                if (listed && over(f)) || within == Some(row.index) {
                    s.fill(f, self.appearance.tones.surface_hover);
                }
                let line = Rect::new(f.x, f.y, f.width, 1);
                s.border_start(line, self.appearance.tones.line_subtle);
                if let Some((r, id)) = &row.face {
                    crate::view::avatar(self, s, r.x, r.y, r.width, id, None);
                }
            }
            paint_words(s, &l.words, l.words_at);
            if let (Some(r), Some((_, d))) = (l.rect(Spot::Field), &q.editing) {
                self.paint_queue_field(s, r, d, q.focus == Some(Spot::Field));
            }
            let kit = self.kit(Place::Room, if q.compact { PANEL } else { ROOM });
            for (spot, look, name) in [
                (Spot::Discard, Look::Plain, web!("common.cancel")),
                (Spot::Save, Look::Primary, web!("common.save")),
            ] {
                if let Some(r) = l.rect(spot) {
                    kit.button(s, r, &Button::new(look, name), held(spot, r));
                }
            }
            for row in &l.rows {
                let sent = &q.rows[row.index];
                if !row.shown {
                    let f = row.frame;
                    let x = f.x + f.width as i32 - 14 - 24;
                    stellarr_ui::icons::draw(s, "dots", x, f.y + 19, 16, DIM);
                    continue;
                }
                for (spot, r) in &row.buttons {
                    let mut state = held(*spot, *r);
                    state.hot &= listed;
                    let (icon, name) = match spot {
                        Spot::Send(_) => ("send", web!("scheduled.sendNow")),
                        Spot::Edit(_) => ("edit", web!("scheduled.edit")),
                        Spot::Move(_) => ("clock", web!("scheduled.reschedule")),
                        Spot::Delete(_) => ("trash", web!("scheduled.delete")),
                        _ => {
                            self.paint_queue_copy(s, *r, q.copy_label(sent), state);
                            continue;
                        }
                    };
                    if state.hot {
                        note = Some((*r, name));
                    }
                    self.paint_queue_tool(s, *r, icon, state);
                }
            }
        });
        let high = (l.list.height + l.limit) as i32;
        scroll_mark(s, l.list, high, l.scroll as i32);
        if let Some((r, name)) = note {
            self.title_note(s, ("scheduled", r.x, r.y), r, name);
        }
        if let (Some(card), Some((_, when))) = (&l.popover, &q.moving) {
            let (focus, down) = (Some(when.focus), when.down);
            self.paint_schedule_card(s, "scheduled.move", &when.picker, card, focus, down);
        }
    }
    /// `.iconAction` and `.close`.
    fn paint_queue_tool(&self, s: &mut Surface, r: Rect, icon: &str, state: Held) {
        let hot = state.hot && !state.off;
        if hot {
            s.rounded(r, 6, OVER);
        }
        let ink = match (state.off, hot) {
            (true, _) => self.role_tint(6, 115),
            (_, true) => INK,
            _ => DIM,
        };
        let at = (r.width as i32 - 16) / 2;
        stellarr_ui::icons::draw(s, icon, r.x + at, r.y + at, 16, ink);
        if state.focus && !state.off {
            self.kit(Place::Room, ROOM).ring(s, r, 6);
        }
    }
    /// `.textAction`.
    fn paint_queue_copy(&self, s: &mut Surface, r: Rect, label: &str, state: Held) {
        if state.hot {
            s.rounded(r, 6, OVER);
        }
        let ink = if state.hot { INK } else { BODY };
        let y = LineBox::centred(TOOL.size(), r.y, r.height);
        TOOL.draw(s, r.x + 10, y, label, ink);
        if state.focus {
            self.kit(Place::Room, ROOM).ring(s, r, 6);
        }
    }
    /// The box a message's words are changed in.
    fn paint_queue_field(&self, s: &mut Surface, r: Rect, d: &Draft, focused: bool) {
        s.rounded(r, 10, FIELD);
        s.border(r, 10, 1, LINE);
        if focused {
            self.kit(Place::Room, ROOM).ring(s, r, 10);
        }
        self.paint_draft(s, inside(r, 1, 1), d, EDIT_HAND, "", focused);
    }
    /// The words being changed, and their field inside its line.
    pub(super) fn queue_words(&self) -> Option<Written<'_>> {
        let (_, d) = self.queue()?.editing.as_ref()?;
        let r = self.queue_layout()?.rect(Spot::Field)?;
        Some((inside(r, 1, 1), EDIT_HAND, d, self.pointer))
    }
    /// The wheel over them while they do not all show.
    fn roll_queue_words(&self, by: i64) -> bool {
        self.queue_words().is_some_and(|(r, hand, d, at)| {
            at.is_some_and(|(x, y)| r.contains(x, y)) && d.roll(r, hand, by, false)
        })
    }
    /// The button goes down at `at` in them, or is held on there.
    fn point_queue(&mut self, r: Rect, at: (i32, i32), drag: bool) {
        let mut clicks = std::mem::take(&mut self.clicks);
        if let Some((_, d)) = self.queue_mut().and_then(|q| q.editing.as_mut()) {
            d.point(&mut clicks, (inside(r, 1, 1), EDIT_HAND), at, drag);
        }
        self.clicks = clicks;
    }
    /// Sends a change to a row as it was seen. It goes under a number of its
    /// own, so that the other rows stay in use until its answer.
    fn queue_change(&mut self, i: usize, change: Change) {
        let tag = self.next_tag();
        let Some(q) = self.queue_mut() else { return };
        let Some(row) = q.rows.get(i) else { return };
        q.sent.push(Sent {
            tag,
            row: row.id.clone(),
            words: matches!(change, Change::Edit(_)),
        });
        let request = Request::Manage(row.version(), change);
        self.tools.error.clear();
        let op = Op::Tagged(tag, Box::new(Op::Agenda(request)));
        self.action = Some(Action::Chat(self.active, op));
    }
    /// The answer to one of them; one under another number is handed back.
    /// Nothing is read again: the hub sends the row as it now is, here and
    /// in the author's other windows, and every list takes it from there.
    pub(in crate::chat_ops) fn queue_answer(
        &mut self,
        tag: u64,
        view: ResultView,
    ) -> Option<ResultView> {
        let sheet = self.tools.agenda.as_deref_mut();
        let found = sheet.and_then(Sheet::scheduled).and_then(|q| {
            let i = q.sent.iter().position(|s| s.tag == tag)?;
            Some((q.sent.swap_remove(i), q))
        });
        let Some((sent, q)) = found else {
            return Some(view);
        };
        if let ResultView::Error(why) = view {
            // A row changed elsewhere: as the web does, the author's list is
            // read again, so what shows next is what is there.
            if why == stellarr_client::chat_ops::agenda::account::CHANGED {
                self.want_scheduled()
            }
            if self.queue().is_some() {
                self.tools.failed(why)
            }
        } else if sent.words && q.editing.as_ref().is_some_and(|(id, _)| *id == sent.row) {
            q.editing = None;
            if matches!(q.focus, Some(Spot::Field | Spot::Discard | Spot::Save)) {
                q.focus = None
            }
        }
        None
    }
    /// After a reconnect: an answer may be lost, and no row waits for one.
    /// One that comes late still counts.
    pub(in crate::chat_ops) fn queue_again(&mut self) {
        let tag = self.next_tag();
        let sheet = self.tools.agenda.as_deref_mut();
        if let Some(q) = sheet.and_then(Sheet::scheduled) {
            q.old = tag
        }
    }
    fn press_queue(&mut self, spot: Spot) {
        let coarse = self.shell.coarse;
        let Some(q) = self.queue_mut().filter(|q| !q.waits(spot)) else {
            return;
        };
        let row = |q: &Queue, i: usize| q.rows.get(i).cloned();
        match spot {
            Spot::Close => self.tools = Tools::default(),
            Spot::Tab(scheduled) => self.inbox_tab(scheduled),
            Spot::Send(i) => self.queue_change(i, Change::Deliver),
            Spot::Edit(i) => {
                if let Some(r) = row(q, i) {
                    // The browser's field opens with the caret before the words.
                    let words = Draft {
                        body: r.content.unwrap_or_default(),
                        ..Draft::default()
                    };
                    q.editing = Some((r.id, words));
                    q.stretch = Stretch::default();
                    q.focus = Some(Spot::Field);
                }
            }
            Spot::Move(i) => {
                if let Some(r) = row(q, i) {
                    let p = Picker::schedule(q.zone(), q.now, clock::parse(&r.send_at));
                    q.moving = Some((r.id, When::on(p.touch(coarse))));
                    q.focus = None;
                }
            }
            Spot::Delete(i) => {
                if let Some(r) = row(q, i) {
                    q.focus = Some(Spot::Delete(i));
                    self.ask_delete_scheduled(&r)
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
                self.preedit.clear();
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
        }
    }
    /// The card of a new time takes all input while it is open.
    fn queue_when_event(&mut self, e: &Event, card: &Card) -> bool {
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => self.pointer = None,
            _ => {}
        }
        let pointer = self.pointer;
        let Some(q) = self.queue_mut() else {
            return false;
        };
        let Some((_, when)) = &mut q.moving else {
            return false;
        };
        let outcome = when.event(e, card, pointer);
        if outcome == Outcome::Open {
            return true;
        }
        let row = q.moving_row();
        q.moving = None;
        q.focus = row.map(Spot::Move);
        if let (Some(i), Outcome::Chosen(at)) = (row, outcome) {
            self.queue_change(i, Change::Move(clock::utc_minute(at)))
        }
        true
    }
    /// The question before a message is deleted, with the message.
    fn ask_delete_scheduled(&mut self, row: &Scheduled) {
        let text = plain_lines(row.content.as_deref().unwrap_or_default());
        let quote = confirm::About::Quote {
            id: self.shell.me_id.clone(),
            name: (self.live.as_ref()).map_or_else(String::new, |l| l.me.clone()),
            text: match text.trim() {
                "" => web!("confirm.messageNoText").into(),
                text => text.to_owned(),
            },
        };
        let op = Op::Agenda(Request::Manage(row.version(), Change::Cancel));
        let ask = ask::Ask::new(delete_words(), ask::Sends::Op(op));
        self.tools.raise(ask.about(quote));
    }
    fn focus_queue(&mut self, spot: Spot, l: &Layout) {
        let Some(q) = self.queue_mut() else { return };
        q.focus = Some(spot);
        if let Some(r) = l.rect(spot).or_else(|| {
            // A hidden button scrolls its row into view.
            let i = q.row_of(spot)?;
            l.rows.iter().find(|r| r.index == i).map(|r| r.frame)
        }) && !l.head.contains(&spot)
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
    /// What is typed in the words being changed.
    fn queue_typing(&mut self, e: &Event, l: &Layout) -> bool {
        let Some(r) = l.rect(Spot::Field) else {
            return false;
        };
        let composing = !self.preedit.is_empty();
        match e {
            Event::Preedit(text) => {
                self.preedit.clone_from(text);
                return true;
            }
            Event::Key(_) | Event::Extend(_) | Event::Tab { .. } if composing => return true,
            Event::Text(_) => self.preedit.clear(),
            _ => {}
        }
        let Some(q) = self.queue_mut() else {
            return false;
        };
        let marking = q.marking;
        let Some((_, d)) = &mut q.editing else {
            return false;
        };
        match e {
            // The pointer is the list's to follow as well.
            Event::Move(x, y) => {
                if marking {
                    self.point_queue(r, (*x, *y), true)
                }
                return false;
            }
            Event::Text(v) => put(d, &v.replace("\r\n", "\n").replace('\r', "\n"), MAX_TEXT),
            Event::Key(Key::Enter) => put(d, "\n", MAX_TEXT),
            Event::Key(Key::Submit) => self.press_queue(Spot::Save),
            Event::Key(k) | Event::Extend(k) if k.by_line() => {
                let extend = matches!(e, Event::Extend(_));
                d.key_at(inside(r, 1, 1), EDIT_HAND, *k, extend);
            }
            e => match edit(d, e) {
                None => return false,
                Some(copied) => {
                    if let Some(text) = copied {
                        self.action = Some(Action::Copy(text));
                    }
                }
            },
        }
        true
    }
    /// The pointer over the list, None without one.
    pub(super) fn queue_cursor(&self) -> Option<Cursor> {
        let l = self.queue_layout()?;
        let Some((x, y)) = self.pointer.filter(|_| self.tools.ask.is_none()) else {
            return Some(Cursor::Default);
        };
        let q = self.queue()?;
        if let (Some(card), Some((_, when))) = (&l.popover, &q.moving) {
            return Some(match when.picker.hit(card.area, x, y) {
                Some(Hit::Part(Part::Time)) => Cursor::Text,
                Some(_) => Cursor::Pointer,
                None if card.cancel.contains(x, y) => Cursor::Pointer,
                None if card.confirm.contains(x, y) => Cursor::Pointer,
                None => Cursor::Default,
            });
        }
        if q.compact && !l.frame.contains(x, y) {
            // The inbox leaves what is beside it in reach.
            return None;
        }
        let corner = || self.over_words_corner().is_some();
        Some(match l.hit(x, y) {
            _ if q.stretch.held() => Cursor::ResizeHeight,
            Some(Spot::Field) if corner() => Cursor::ResizeHeight,
            Some(Spot::Field) => Cursor::Text,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        })
    }
    /// Whether the time in the card for another time has the keyboard.
    pub(super) fn queue_time_typing(&self) -> bool {
        let moving = self.queue().and_then(|q| q.moving.as_ref());
        moving.is_some_and(|(_, when)| when.focus == when::Spot::Pick(Part::Time))
    }
    /// Where an input method puts its window.
    pub(super) fn queue_ime(&self) -> Option<(i32, i32)> {
        (self.queue()?.focus == Some(Spot::Field)).then_some(())?;
        let (r, hand, d, _) = self.queue_words()?;
        Some(self.draft_foot(r, d, hand))
    }
    /// Keys and pointer for the list, wherever it stands.
    pub(in crate::chat_ops) fn queue_event(&mut self, e: &Event) -> bool {
        let Some(l) = self.queue_layout() else {
            return false;
        };
        if let Some(card) = &l.popover {
            return self.queue_when_event(e, card);
        }
        let (focus, at) = (self.queue().and_then(|q| q.focus), self.pointer);
        let on_field = || at.and_then(|(x, y)| l.hit(x, y)) == Some(Spot::Field);
        let corner = self.over_words_corner().filter(|_| on_field());
        let stretch = &mut self.queue_mut().unwrap().stretch;
        if stretch.hear(e, at, corner, (EDIT_LEAST, i32::MAX)) {
            if let Event::Move(x, y) = *e {
                self.pointer = Some((x, y));
            }
            return true;
        }
        if focus == Some(Spot::Field) && self.queue_typing(e, &l) {
            return true;
        }
        if let Event::Scroll(by) = e
            && self.roll_queue_words(*by)
        {
            return true;
        }
        let pointer = self.pointer;
        let q = self.queue_mut().unwrap();
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => {
                (q.down, q.marking) = (None, false);
                self.pointer = None;
                self.preedit.clear();
            }
            Event::Down => {
                let Some((x, y)) = pointer else {
                    return true;
                };
                if !l.frame.contains(x, y) {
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
                    q.marking = true;
                    if let Some(r) = l.rect(Spot::Field) {
                        self.point_queue(r, (x, y), false)
                    }
                    self.preedit.clear();
                }
            }
            Event::Up => {
                q.marking = false;
                let hit = pointer.and_then(|(x, y)| l.hit(x, y));
                if let Some(spot) = q.down.take().filter(|d| Some(*d) == hit) {
                    q.focus = Some(spot);
                    self.press_queue(spot)
                }
            }
            Event::Scroll(d) => {
                q.scroll = q
                    .scroll
                    .min(l.limit)
                    .saturating_add_signed((*d).clamp(-240, 240) as i32)
                    .min(l.limit)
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
            Event::Key(k @ (Key::Up | Key::Down)) => {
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
                if q.editing.is_some() {
                    self.press_queue(Spot::Discard)
                } else {
                    self.tools = Tools::default()
                }
            }
            _ => {}
        }
        true
    }
    /// A message was deleted or scheduled. The hub sends what changed, as
    /// with every other change. After scheduling from the sheet, the sheet
    /// closes and the bar over the field counts the new message.
    pub(in crate::chat_ops) fn queue_result(&mut self, view: View) -> Option<View> {
        match view {
            // The author's list goes to the scene, never through a dialog.
            View::AccountQueue(_) => return None,
            View::Changed(_, Request::AccountQueue) => {}
            view => return Some(view),
        }
        if self.queue().is_none() {
            // A message saved from the sheet: as on the web, the sheet goes
            // and the bar over the field shows what waits, with no list.
            self.tools = Tools::default();
            self.notice("");
            return None;
        }
        self.tools.ask = None;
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
