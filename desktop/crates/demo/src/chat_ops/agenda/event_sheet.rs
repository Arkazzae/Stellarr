//! The event sheet as the web draws it: a name, where it happens, a day from
//! a month grid with start and end times, a description, seats, repeat and an
//! announcement channel. Times are read in the reader's zone, and an end at
//! or before the start is on the next day.
use super::*;
use picker::{Hit, Part, Picker, read_time};
use stellarr_client::chat_ops::agenda::{
    clock::{self, Date, TimeZone, Timestamp},
    events::{Draft as Data, Editor, Version},
};
use stellarr_ui::text::{centred, in_input};

pub(in crate::chat_ops) const REPEATS: [&str; 4] = ["none", "weekly", "biweekly", "monthly"];
const MAX_NAME: usize = 100;
const MAX_PLACE: usize = 200;
const MAX_ABOUT: usize = 1000;
const MAX_SEATS: u32 = 999;
const DAYS_AHEAD: i64 = 365;
const INPUT: u32 = 42;
/// Three rows of the description, as the web's textarea.
const AREA: u32 = 84;
const OPTION: u32 = 56;
const CHIP: u32 = 32;
const ROW: u32 = 36;
const BUTTON: u32 = 40;
const LABEL: i32 = 22;
const GAP: i32 = 18;
const LINE_H: i32 = 18;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::chat_ops) enum Field {
    Name,
    Kind(bool),
    Channel,
    Place,
    Day,
    Start,
    End,
    About,
    Limited(bool),
    Count,
    Repeat(usize),
    Announce,
    Option(usize),
    Calendar(Part),
    Choice(usize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu {
    Channel,
    Announce,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Field(Field),
    Day(Date),
}
pub(in crate::chat_ops) struct EventSheet {
    zone: TimeZone,
    fixed: Option<Timestamp>,
    original: Option<Version>,
    /// The saved start and end: a change that keeps them may be saved while
    /// the event runs.
    kept: Option<(Timestamp, Option<Timestamp>)>,
    announced: bool,
    voices: Vec<(String, String)>,
    texts: Vec<(String, String)>,
    pub name: Draft,
    pub voice: bool,
    channel: Option<String>,
    pub place: Draft,
    pub calendar: Picker,
    open: bool,
    pub start: Draft,
    pub end: Draft,
    pub about: Draft,
    pub limited: bool,
    pub count: Draft,
    pub repeat: usize,
    announce: Option<String>,
    menu: Option<Menu>,
    pub focus: Field,
    scroll: u32,
    down: Option<Target>,
}
fn clock_text(at: Timestamp, zone: &TimeZone) -> String {
    let w = clock::wall(at, zone);
    format!("{:02}:{:02}", w.hour, w.minute)
}
fn minutes(value: &str) -> Option<i32> {
    read_time(value).map(|(h, m)| i32::from(h) * 60 + i32::from(m))
}
/// Typing that keeps a field within its limit, counted in characters.
pub(super) fn put(d: &mut Draft, text: &str, limit: usize) {
    let range = d.selection();
    let kept = d.body.chars().count() - d.body[range].chars().count();
    if kept + text.chars().count() <= limit {
        d.insert(text)
    }
}
/// "pt., 27 listopada", "Fri 27 November", "Fr., 27. November".
fn day_label(day: Date) -> String {
    let i = clock::weekday(day);
    let date = clock::day_month(day, language::current());
    match language::current() {
        language::Locale::Pl => {
            let names = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
            format!("{}, {date}", names[i])
        }
        language::Locale::En => {
            let names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
            format!("{} {date}", names[i])
        }
        language::Locale::De => {
            let names = ["Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa.", "So."];
            format!("{}, {date}", names[i])
        }
    }
}
fn repeat_label(i: usize) -> &'static str {
    [
        web!("composer.event.repeat.none"),
        web!("composer.event.repeat.weekly"),
        web!("composer.event.repeat.biweekly"),
        web!("composer.event.repeat.monthly"),
    ][i % 4]
}
impl EventSheet {
    pub(in crate::chat_ops) fn new(
        editor: &Editor,
        zone: TimeZone,
        fixed: Option<Timestamp>,
    ) -> Self {
        let rooms = |kind: &str| {
            editor
                .rooms
                .iter()
                .filter(|r| r.kind == kind)
                .map(|r| (r.id.clone(), r.name.clone()))
                .collect::<Vec<_>>()
        };
        let (voices, texts) = (rooms("voice"), rooms("text"));
        let e = editor.event.as_ref();
        let now = fixed.unwrap_or_else(Timestamp::now);
        let starts = e.and_then(|e| clock::parse(&e.starts_at));
        let ends = e.and_then(|e| e.ends_at.as_deref().and_then(clock::parse));
        let day = starts.map_or_else(
            || clock::add_days(clock::wall(now, &zone).date, 1),
            |at| clock::wall(at, &zone).date,
        );
        // A saved place elsewhere still offers the first voice channel.
        let channel = e
            .and_then(|e| e.place.channel_id.clone())
            .or_else(|| voices.first().map(|v| v.0.clone()));
        let text = |value: Option<&str>| picker::draft(value.unwrap_or_default().into());
        Self {
            calendar: Picker::days(zone.clone(), fixed, day, DAYS_AHEAD),
            original: e.map(Version::from),
            kept: starts.map(|s| (s, ends)),
            announced: e.is_some_and(|e| e.announce_message_id.is_some()),
            name: text(e.map(|e| e.name.as_str())),
            voice: e.map_or(!voices.is_empty(), |e| e.place.channel_id.is_some()),
            channel,
            place: text(e.and_then(|e| e.place.text.as_deref())),
            open: false,
            start: picker::draft(starts.map_or("20:00".into(), |at| clock_text(at, &zone))),
            end: picker::draft(ends.map(|at| clock_text(at, &zone)).unwrap_or_default()),
            about: text(e.and_then(|e| e.description.as_deref())),
            limited: e.is_some_and(|e| e.seats.is_some()),
            count: picker::draft(e.and_then(|e| e.seats).unwrap_or(10).to_string()),
            repeat: e
                .and_then(|e| REPEATS.iter().position(|r| *r == e.repeat))
                .unwrap_or(0),
            announce: if e.is_none() {
                editor.announce.clone()
            } else {
                None
            },
            menu: None,
            focus: Field::Name,
            scroll: 0,
            down: None,
            voices,
            texts,
            zone,
            fixed,
        }
    }
    fn now(&self) -> Timestamp {
        self.fixed.unwrap_or_else(Timestamp::now)
    }
    fn starts(&self) -> Option<Timestamp> {
        let (h, m) = read_time(&self.start.body)?;
        clock::instant_at(self.calendar.day, h, m, &self.zone)
    }
    /// An end at or before the start is the next day's: an evening into the night.
    pub(in crate::chat_ops) fn next_day(&self) -> bool {
        matches!(
            (minutes(&self.start.body), minutes(&self.end.body)),
            (Some(s), Some(e)) if e <= s
        )
    }
    fn ends(&self) -> Option<Timestamp> {
        let (h, m) = read_time(&self.end.body)?;
        let day = if self.next_day() {
            clock::add_days(self.calendar.day, 1)
        } else {
            self.calendar.day
        };
        clock::instant_at(day, h, m, &self.zone)
    }
    fn past(&self) -> bool {
        let kept = self
            .kept
            .is_some_and(|(s, e)| self.starts() == Some(s) && self.ends() == e);
        !kept && self.starts().is_some_and(|s| s <= self.now())
    }
    /// A voice channel empties by itself; somewhere else needs an end.
    fn end_ready(&self) -> bool {
        self.voice || self.ends().is_some()
    }
    fn seats(&self) -> Option<u32> {
        let n = self.count.body.trim().parse().ok()?;
        (1..=MAX_SEATS).contains(&n).then_some(n)
    }
    pub(in crate::chat_ops) fn ready(&self) -> bool {
        let place = if self.voice {
            self.channel.is_some()
        } else {
            !self.place.body.trim().is_empty()
        };
        !self.name.body.trim().is_empty()
            && place
            && self.starts().is_some()
            && !self.past()
            && self.end_ready()
            && (!self.limited || self.seats().is_some())
    }
    fn hint(&self) -> (String, bool) {
        let first = if self.past() {
            web!("composer.event.problem.past")
        } else if !self.end_ready() {
            web!("composer.event.endRequired")
        } else if self.voice {
            web!("composer.event.endHint")
        } else {
            ""
        };
        let next = if self.next_day() {
            web!("composer.event.nextDay")
        } else {
            ""
        };
        let text = [first, next]
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        (text, self.past() || !self.end_ready())
    }
    /// What the sheet saves, once every field is ready.
    pub(in crate::chat_ops) fn data(&self) -> Option<Data> {
        if !self.ready() {
            return None;
        }
        Some(Data {
            original: self.original.clone(),
            name: self.name.body.trim().into(),
            description: self.about.body.trim().into(),
            place: if self.voice {
                String::new()
            } else {
                self.place.body.trim().into()
            },
            voice: if self.voice {
                self.channel.clone()
            } else {
                None
            },
            start: clock::utc_minute(self.starts()?),
            end: self.ends().map(clock::utc_minute).unwrap_or_default(),
            zone: self.zone.iana_name().unwrap_or("UTC").into(),
            repeat: REPEATS[self.repeat].into(),
            seats: if self.limited { self.seats() } else { None },
            announce: self.announce.clone(),
        })
    }
    fn input(&mut self, field: Field) -> Option<&mut Draft> {
        Some(match field {
            Field::Name => &mut self.name,
            Field::Place => &mut self.place,
            Field::Start => &mut self.start,
            Field::End => &mut self.end,
            Field::About => &mut self.about,
            Field::Count => &mut self.count,
            _ => return None,
        })
    }
    fn draft(&self, field: Field) -> Option<&Draft> {
        Some(match field {
            Field::Name => &self.name,
            Field::Place => &self.place,
            Field::Start => &self.start,
            Field::End => &self.end,
            Field::About => &self.about,
            Field::Count => &self.count,
            _ => return None,
        })
    }
    pub(in crate::chat_ops) fn type_text(&mut self, value: &str) {
        let field = self.focus;
        let line = value.replace(['\n', '\r'], " ");
        let clean = |keep: fn(char) -> bool| -> String {
            line.chars()
                .map(|c| if c == '.' { ':' } else { c })
                .filter(|c| keep(*c))
                .collect()
        };
        let (text, limit) = match field {
            Field::Name => (line.clone(), MAX_NAME),
            Field::Place => (line.clone(), MAX_PLACE),
            Field::About => (value.replace("\r\n", "\n").replace('\r', "\n"), MAX_ABOUT),
            Field::Start | Field::End => (clean(|c| c.is_ascii_digit() || c == ':'), 5),
            Field::Count => (clean(|c| c.is_ascii_digit()), 3),
            _ => return,
        };
        if let Some(d) = self.input(field) {
            put(d, &text, limit)
        }
    }
    /// Up and Down move a time by 15 minutes and the seat count by one.
    fn step(&mut self, up: bool) -> bool {
        match self.focus {
            Field::Start | Field::End => {
                let d = self.input(self.focus).unwrap();
                let at = minutes(&d.body).unwrap_or(20 * 60);
                let total = (at + if up { 15 } else { -15 }).rem_euclid(1440);
                *d = picker::draft(format!("{:02}:{:02}", total / 60, total % 60));
                true
            }
            Field::Count => {
                let n = self.seats().unwrap_or(10);
                let n = if up { n + 1 } else { n.saturating_sub(1) };
                self.count = picker::draft(n.clamp(1, MAX_SEATS).to_string());
                true
            }
            _ => false,
        }
    }
    fn options(&self) -> Vec<String> {
        match self.menu {
            Some(Menu::Channel) => self.voices.iter().map(|v| v.1.clone()).collect(),
            Some(Menu::Announce) => std::iter::once(web!("composer.event.announceNone").into())
                .chain(self.texts.iter().map(|t| format!("# {}", t.1)))
                .collect(),
            None => vec![],
        }
    }
    fn chosen(&self, i: usize) -> bool {
        match self.menu {
            Some(Menu::Channel) => self.voices.get(i).map(|v| &v.0) == self.channel.as_ref(),
            Some(Menu::Announce) => {
                i.checked_sub(1)
                    .and_then(|i| self.texts.get(i))
                    .map(|t| &t.0)
                    == self.announce.as_ref()
            }
            None => false,
        }
    }
    fn channel_name(&self) -> String {
        self.voices
            .iter()
            .find(|v| Some(&v.0) == self.channel.as_ref())
            .map_or("—".into(), |v| v.1.clone())
    }
    fn announce_name(&self) -> String {
        self.texts
            .iter()
            .find(|t| Some(&t.0) == self.announce.as_ref())
            .map_or(web!("composer.event.announceNone").into(), |t| {
                format!("# {}", t.1)
            })
    }
    /// Presses a control that is not a text field. Returns the button index
    /// that should run, if any.
    fn press(&mut self, field: Field) -> Option<usize> {
        match field {
            Field::Kind(voice) => self.voice = voice,
            Field::Limited(on) => self.limited = on,
            Field::Repeat(i) => self.repeat = i,
            Field::Channel | Field::Announce => {
                let menu = if field == Field::Channel {
                    Menu::Channel
                } else {
                    Menu::Announce
                };
                self.menu = if self.menu == Some(menu) {
                    None
                } else {
                    Some(menu)
                };
            }
            Field::Option(i) => {
                match self.menu {
                    Some(Menu::Channel) => {
                        self.channel = self.voices.get(i).map(|v| v.0.clone());
                        self.focus = Field::Channel
                    }
                    Some(Menu::Announce) => {
                        self.announce = i
                            .checked_sub(1)
                            .and_then(|i| self.texts.get(i))
                            .map(|t| t.0.clone());
                        self.focus = Field::Announce
                    }
                    None => {}
                }
                self.menu = None
            }
            Field::Day => {
                self.open = !self.open;
                if self.open {
                    self.focus = Field::Calendar(Part::Grid)
                }
            }
            Field::Calendar(Part::Prev) => self.calendar.shift(-1),
            Field::Calendar(Part::Next) => self.calendar.shift(1),
            Field::Calendar(_) => {
                self.open = false;
                self.focus = Field::Day
            }
            Field::Choice(i) => return Some(i),
            _ => return Some(0),
        }
        None
    }
}
struct Layout {
    frame: Rect,
    body: Rect,
    texts: Vec<(i32, i32, String, u32, Color)>,
    items: Vec<(Field, Rect)>,
    calendar: Option<Rect>,
    limit: u32,
}
impl Layout {
    fn hit(&self, sheet: &EventSheet, x: i32, y: i32) -> Option<Target> {
        if !self.body.contains(x, y) {
            return None;
        }
        if let Some(r) = self.calendar
            && r.contains(x, y)
        {
            return Some(match sheet.calendar.hit(r, x, y)? {
                Hit::Part(part) => Target::Field(Field::Calendar(part)),
                Hit::Day(day) => Target::Day(day),
            });
        }
        self.items
            .iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|(f, _)| Target::Field(*f))
    }
    /// Tab order: the controls top to bottom; an open month keeps Tab to itself.
    fn order(&self) -> Vec<Field> {
        if self.calendar.is_some() {
            return [Part::Prev, Part::Next, Part::Grid]
                .map(Field::Calendar)
                .into();
        }
        self.items.iter().map(|(f, _)| *f).collect()
    }
    fn rect(&self, field: Field) -> Option<Rect> {
        match field {
            Field::Calendar(_) => self.calendar,
            f => self.items.iter().find(|(g, _)| *g == f).map(|i| i.1),
        }
    }
}
/// Buttons left to right: other actions, Cancel, then the primary one.
fn buttons(t: &Tools) -> Vec<usize> {
    let close = t.choices.len().saturating_sub(1);
    let mut list: Vec<usize> = (1..close).collect();
    list.push(close);
    if close > 0 {
        list.push(0)
    }
    list
}
fn label(t: &Tools, i: usize) -> &str {
    match t.choices.get(i) {
        Some((_, Pick::Close)) => web!("common.cancel"),
        Some((name, _)) => name,
        None => "",
    }
}
fn input_box(s: &mut Surface, r: Rect, d: &Draft, focused: bool, placeholder: &str) {
    s.rounded(r, 10, FIELD);
    s.border(r, 10, 1, if focused { LILAC } else { LINE });
    let inner = Rect::new(r.x + 12, r.y, r.width.saturating_sub(24), r.height);
    s.with_clip(inner, |s| {
        let y = r.y + in_input(14, r.height);
        let caret = caret_x(&d.body, 14, d.caret);
        let left = inner.x
            - if focused {
                caret.saturating_sub(inner.width.saturating_sub(4)) as i32
            } else {
                0
            };
        if focused && d.anchor.is_some() {
            let sel = d.selection();
            let a = caret_x(&d.body, 14, sel.start);
            let b = caret_x(&d.body, 14, sel.end);
            s.fill(
                Rect::new(left + a as i32, y - 1, b.saturating_sub(a), 20),
                BRAND,
            );
        }
        if d.body.is_empty() {
            draw(s, left, y, placeholder, 14, DIM);
        } else {
            draw(s, left, y, &d.body, 14, INK);
        }
        if focused {
            s.fill(Rect::new(left + caret as i32, y - 1, 1, 20), LILAC);
        }
    });
}
/// A field of several rows: wrapped text, scrolled to keep the caret in view.
pub(super) fn area_box(s: &mut Surface, r: Rect, d: &Draft, focused: bool) {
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
fn select_box(s: &mut Surface, r: Rect, text: &str, icon: &str, focused: bool) {
    s.rounded(r, 10, FIELD);
    s.border(r, 10, 1, if focused { LILAC } else { LINE });
    let inner = Rect::new(r.x + 12, r.y, r.width.saturating_sub(44), r.height);
    s.with_clip(inner, |s| {
        draw(s, inner.x, r.y + centred(14, r.height), text, 14, INK)
    });
    stellarr_ui::icons::draw(
        s,
        icon,
        r.x + r.width as i32 - 28,
        r.y + (r.height as i32 - 16) / 2,
        16,
        DIM,
    );
}
impl ChatScene {
    fn event_layout(&self) -> Option<Layout> {
        let t = &self.tools;
        let sheet = t.agenda.as_deref()?.event.as_deref()?;
        if !t.is_open() || t.transferring {
            return None;
        }
        let g = &self.geometry;
        let w = g.w.saturating_sub(24).min(480);
        let pad: u32 = if w >= 400 { 24 } else { 16 };
        let inner = w.saturating_sub(2 * pad);
        let wide = g.w >= 767;
        let mut texts = vec![];
        let mut items: Vec<(Field, Rect)> = vec![];
        let mut calendar = None;
        let mut y = 0;
        let text = |texts: &mut Vec<_>, x: i32, y: i32, s: String, size: u32, c: Color| {
            texts.push((x, y, s, size, c))
        };
        let lines = |texts: &mut Vec<_>, y: &mut i32, s: &str, size: u32, c: Color| {
            // `.hint` is 12.5 px, whose baseline is a pixel under the one of 12.
            let lead = if size == 12 { 2 } else { 1 };
            for line in wrap(s, size, inner.max(1)) {
                texts.push((0, *y + lead, line.to_owned(), size, c));
                *y += LINE_H;
            }
        };
        text(&mut texts, 0, y + 1, t.title.clone(), 20, INK);
        y += 30;
        let server = self
            .shell
            .servers
            .get(self.shell.server)
            .cloned()
            .unwrap_or_default();
        lines(
            &mut texts,
            &mut y,
            &tr_fmt!("Na serwerze {}", "On {}", "Auf {}", server),
            13,
            DIM,
        );
        y += GAP;
        let caption = |texts: &mut Vec<_>, y: &mut i32, name: &str, optional: bool| {
            let name = if optional {
                format!("{name} · {}", web!("composer.event.optional"))
            } else {
                name.into()
            };
            texts.push((0, *y, name, 13, DIM));
            *y += LABEL;
        };
        let options = |items: &mut Vec<(Field, Rect)>, y: &mut i32| {
            for i in 0..sheet.options().len() {
                items.push((Field::Option(i), Rect::new(0, *y, inner, ROW)));
                *y += ROW as i32;
            }
        };
        caption(&mut texts, &mut y, web!("composer.event.name"), false);
        items.push((Field::Name, Rect::new(0, y, inner, INPUT)));
        y += INPUT as i32 + GAP;
        caption(&mut texts, &mut y, web!("composer.event.where"), false);
        let half = inner.saturating_sub(10) / 2;
        if inner >= 300 {
            items.push((Field::Kind(true), Rect::new(0, y, half, OPTION)));
            items.push((
                Field::Kind(false),
                Rect::new(half as i32 + 10, y, half, OPTION),
            ));
            y += OPTION as i32 + 10;
        } else {
            for voice in [true, false] {
                items.push((Field::Kind(voice), Rect::new(0, y, inner, OPTION)));
                y += OPTION as i32 + 8;
            }
            y += 2;
        }
        if !sheet.voice {
            items.push((Field::Place, Rect::new(0, y, inner, INPUT)));
            y += INPUT as i32;
        } else if sheet.voices.is_empty() {
            lines(
                &mut texts,
                &mut y,
                web!("composer.event.noVoiceChannels"),
                13,
                DIM,
            );
        } else {
            items.push((Field::Channel, Rect::new(0, y, inner, INPUT)));
            y += INPUT as i32;
            if sheet.menu == Some(Menu::Channel) {
                y += 4;
                options(&mut items, &mut y);
            }
        }
        y += GAP;
        caption(&mut texts, &mut y, web!("composer.event.when"), false);
        let until = width(web!("composer.event.until"), 13) as i32 + 16;
        let (day_w, times_x, times_y) = if wide {
            let d = (inner.saturating_sub(10) as f32 / 2.35) as u32;
            (d, d as i32 + 10, y)
        } else {
            (inner, 0, y + INPUT as i32 + 10)
        };
        items.push((Field::Day, Rect::new(0, y, day_w, INPUT)));
        let times_w = (inner as i32 - times_x).max(0);
        let field_w = ((times_w - until) / 2).max(0) as u32;
        items.push((Field::Start, Rect::new(times_x, times_y, field_w, INPUT)));
        text(
            &mut texts,
            times_x + field_w as i32 + 8,
            times_y + centred(13, INPUT),
            web!("composer.event.until").into(),
            13,
            DIM,
        );
        items.push((
            Field::End,
            Rect::new(times_x + field_w as i32 + until, times_y, field_w, INPUT),
        ));
        if sheet.open {
            // A popover hanging off the day field, over whatever lies below.
            let w = inner.min(300).saturating_sub(20);
            let top = y + INPUT as i32 + 16;
            calendar = Some(Rect::new(10, top, w, sheet.calendar.height(w)));
        }
        y = times_y + INPUT as i32 + 8;
        let (hint, problem) = sheet.hint();
        lines(
            &mut texts,
            &mut y,
            &hint,
            12,
            if problem { RED } else { DIM },
        );
        y += GAP;
        caption(&mut texts, &mut y, web!("composer.event.description"), true);
        items.push((Field::About, Rect::new(0, y, inner, AREA)));
        y += AREA as i32 + GAP;
        caption(&mut texts, &mut y, web!("composer.event.seats"), false);
        let mut x = 0;
        for (on, name) in [
            (false, web!("composer.event.noLimit")),
            (true, web!("composer.event.limit")),
        ] {
            let cw = width(name, 13) + 28;
            items.push((Field::Limited(on), Rect::new(x, y, cw, CHIP)));
            x += cw as i32 + 8;
        }
        if sheet.limited {
            items.push((Field::Count, Rect::new(x + 4, y - 5, 72, INPUT)));
            text(
                &mut texts,
                x + 86,
                y + 8,
                web!("composer.event.seatsUnit").into(),
                13,
                DIM,
            );
            y += INPUT as i32 - 5 + 6;
            lines(
                &mut texts,
                &mut y,
                web!("composer.event.seatsHint"),
                12,
                DIM,
            );
        } else {
            y += CHIP as i32;
        }
        y += GAP;
        caption(&mut texts, &mut y, web!("composer.event.repeat"), false);
        let mut x = 0;
        for i in 0..REPEATS.len() {
            let cw = width(repeat_label(i), 13) + 28;
            if x > 0 && x + cw as i32 > inner as i32 {
                x = 0;
                y += CHIP as i32 + 8;
            }
            items.push((Field::Repeat(i), Rect::new(x, y, cw, CHIP)));
            x += cw as i32 + 8;
        }
        y += CHIP as i32 + GAP;
        if !sheet.announced {
            caption(&mut texts, &mut y, web!("composer.event.announce"), true);
            items.push((Field::Announce, Rect::new(0, y, inner, INPUT)));
            y += INPUT as i32;
            if sheet.menu == Some(Menu::Announce) {
                y += 4;
                options(&mut items, &mut y);
            }
            y += GAP;
        }
        let message = if t.busy {
            tr!(
                "Wysyłanie żądania…",
                "Sending request…",
                "Anfrage wird gesendet…"
            )
        } else {
            t.error.as_str()
        };
        if !message.is_empty() {
            lines(
                &mut texts,
                &mut y,
                message,
                13,
                if t.busy { DIM } else { RED },
            );
            y += 8;
        }
        let order = buttons(t);
        let total: u32 = order
            .iter()
            .map(|i| (width(label(t, *i), 14) + 32).min(inner) + 8)
            .sum::<u32>()
            .saturating_sub(8);
        let mut x = inner.saturating_sub(total) as i32;
        for i in order {
            let bw = (width(label(t, i), 14) + 32).min(inner);
            items.push((Field::Choice(i), Rect::new(x, y, bw, BUTTON)));
            x += bw as i32 + 8;
        }
        y += BUTTON as i32;
        let reach = calendar.map_or(0, |r| r.y + r.height as i32 + 10);
        let content = y.max(reach).max(0) as u32;
        let inset = self.voice_inset();
        let available = g.h.saturating_sub(inset + 24);
        let h = (content + 2 * pad).min(available.max(120));
        let frame = Rect::new(
            ((g.w - w) / 2) as i32,
            (inset + 12 + available.saturating_sub(h) / 2) as i32,
            w,
            h,
        );
        let body = Rect::new(
            frame.x + pad as i32,
            frame.y + pad as i32,
            inner,
            h.saturating_sub(2 * pad),
        );
        let limit = content.saturating_sub(body.height);
        let dy = body.y - sheet.scroll.min(limit) as i32;
        let shift = |r: Rect| Rect::new(r.x + body.x, r.y + dy, r.width, r.height);
        Some(Layout {
            frame,
            body,
            texts: texts
                .into_iter()
                .map(|(x, y, s, size, c)| (x + body.x, y + dy, s, size, c))
                .collect(),
            items: items.into_iter().map(|(f, r)| (f, shift(r))).collect(),
            calendar: calendar.map(shift),
            limit,
        })
    }
    pub(in crate::chat_ops) fn draw_event_sheet(&self, s: &mut Surface) -> bool {
        let layout = self.event_layout();
        let open = layout.is_some();
        crate::dialog::show(
            s,
            "event",
            &crate::dialog::SHEET,
            self.appearance.tones.scrim_strong,
            layout.map(|l| (l.frame, l)),
            |s, l| self.paint_event_sheet(s, &l),
        );
        open
    }
    fn paint_event_sheet(&self, s: &mut Surface, l: &Layout) {
        let t = &self.tools;
        let sheet = t.agenda.as_deref().unwrap().event.as_deref().unwrap();
        s.rounded(l.frame, 16, PANEL);
        s.border(l.frame, 16, 1, LINE);
        s.with_clip(l.body, |s| {
            for (x, y, text, size, color) in &l.texts {
                draw(s, *x, *y, text, *size, *color);
            }
            let blocked = !sheet.ready() || t.busy;
            let options = sheet.options();
            for (field, r) in &l.items {
                let focused = sheet.focus == *field;
                match *field {
                    Field::Name => input_box(
                        s,
                        *r,
                        &sheet.name,
                        focused,
                        web!("composer.event.namePlaceholder"),
                    ),
                    Field::Place => input_box(
                        s,
                        *r,
                        &sheet.place,
                        focused,
                        web!("composer.event.placePlaceholder"),
                    ),
                    Field::About => area_box(s, *r, &sheet.about, focused),
                    f @ (Field::Start | Field::End | Field::Count) => {
                        input_box(s, *r, sheet.draft(f).unwrap(), focused, "")
                    }
                    Field::Kind(voice) => {
                        let on = sheet.voice == voice;
                        s.rounded(*r, 10, if on { OVER } else { FIELD });
                        s.border(
                            *r,
                            10,
                            1,
                            if focused {
                                LILAC
                            } else if on {
                                BRAND
                            } else {
                                LINE
                            },
                        );
                        let dot = Rect::new(r.x + 12, r.y + 20, 16, 16);
                        s.rounded(dot, 8, if on { BRAND } else { FIELD });
                        s.border(dot, 8, 1, if on { BRAND } else { DIM });
                        let (title, detail) = if voice {
                            (
                                web!("composer.event.voice"),
                                web!("composer.event.voiceDetail"),
                            )
                        } else {
                            (
                                web!("composer.event.elsewhere"),
                                web!("composer.event.elsewhereDetail"),
                            )
                        };
                        let text = Rect::new(r.x + 38, r.y, r.width.saturating_sub(46), r.height);
                        s.with_clip(text, |s| {
                            draw(s, text.x, r.y + 8, title, 14, INK);
                            draw(s, text.x, r.y + 33, detail, 12, DIM);
                        });
                    }
                    Field::Channel => select_box(s, *r, &sheet.channel_name(), "caret", focused),
                    Field::Announce => select_box(s, *r, &sheet.announce_name(), "caret", focused),
                    Field::Day => select_box(
                        s,
                        *r,
                        &day_label(sheet.calendar.day),
                        "calendar",
                        focused || sheet.open,
                    ),
                    Field::Option(i) => {
                        let chosen = sheet.chosen(i);
                        s.fill(*r, if chosen { OVER } else { FIELD });
                        if focused {
                            s.border(*r, 6, 1, LILAC)
                        }
                        let name = options.get(i).map_or("", String::as_str);
                        s.with_clip(*r, |s| draw(s, r.x + 14, r.y + 9, name, 14, INK));
                        if chosen {
                            stellarr_ui::icons::draw(
                                s,
                                "check",
                                r.x + r.width as i32 - 28,
                                r.y + 10,
                                16,
                                BRAND,
                            )
                        }
                    }
                    Field::Limited(_) | Field::Repeat(_) => {
                        let (on, name) = match *field {
                            Field::Limited(on) => (
                                sheet.limited == on,
                                if on {
                                    web!("composer.event.limit")
                                } else {
                                    web!("composer.event.noLimit")
                                },
                            ),
                            Field::Repeat(i) => (sheet.repeat == i, repeat_label(i)),
                            _ => unreachable!(),
                        };
                        s.rounded(*r, 16, if on { BRAND } else { OVER });
                        if focused {
                            s.border(*r, 16, 1, LILAC)
                        }
                        draw(
                            s,
                            r.x + 14,
                            r.y + 8,
                            name,
                            13,
                            if on { ON_BRAND } else { INK },
                        );
                    }
                    Field::Choice(i) => {
                        let primary = i == 0;
                        let (fill, ink) = match (primary, blocked) {
                            (true, false) => (BRAND, ON_BRAND),
                            (true, true) => (OVER, DIM),
                            _ => (OVER, INK),
                        };
                        s.rounded(*r, 10, fill);
                        if focused {
                            s.border(*r, 10, 1, LILAC)
                        }
                        let name = label(t, i);
                        s.with_clip(*r, |s| {
                            let dx = r.width.saturating_sub(width(name, 14)) / 2;
                            draw(s, r.x + dx as i32, r.y + 11, name, 14, ink)
                        });
                    }
                    Field::Calendar(_) => {}
                }
            }
            if let Some(r) = l.calendar {
                let back = Rect::new(r.x - 10, r.y - 10, r.width + 20, r.height + 20);
                s.rounded(back, 12, PANEL);
                s.border(back, 12, 1, LINE);
                let focus = match sheet.focus {
                    Field::Calendar(part) => Some(part),
                    _ => None,
                };
                sheet.calendar.draw(s, r, focus);
            }
        });
    }
    fn focus_event(&mut self, field: Field, select: bool) {
        let layout = self.event_layout();
        let Some(sheet) = self
            .tools
            .agenda
            .as_deref_mut()
            .and_then(|s| s.event.as_deref_mut())
        else {
            return;
        };
        sheet.focus = field;
        if select && let Some(d) = sheet.input(field) {
            d.anchor = Some(0);
            d.caret = d.body.len();
        }
        let Some(l) = layout else { return };
        if let Some(r) = l.rect(field) {
            let top = r.y - l.body.y;
            let bottom = top + r.height as i32 - l.body.height as i32;
            let delta = if top < 0 { top } else { bottom.max(0) };
            sheet.scroll = sheet
                .scroll
                .min(l.limit)
                .saturating_add_signed(delta)
                .min(l.limit);
        }
    }
    fn press_event(&mut self, field: Field) {
        let Some(sheet) = self
            .tools
            .agenda
            .as_deref_mut()
            .and_then(|s| s.event.as_deref_mut())
        else {
            return;
        };
        let run = sheet.press(field);
        let focus = sheet.focus;
        match run {
            Some(0) if !sheet.ready() => {}
            Some(i) => self.choose(i),
            None => self.focus_event(focus, false),
        }
    }
    /// Pointer, keyboard and text for the open event sheet.
    pub(in crate::chat_ops) fn event_sheet_event(&mut self, e: &Event) -> bool {
        let Some(layout) = self.event_layout() else {
            return false;
        };
        let t = &mut self.tools;
        let sheet = t
            .agenda
            .as_deref_mut()
            .unwrap()
            .event
            .as_deref_mut()
            .unwrap();
        let focus = sheet.focus;
        let typing = sheet.draft(focus).is_some();
        match (e, focus) {
            (Event::Text(value), _) if typing => {
                sheet.type_text(value);
                t.error.clear();
                return true;
            }
            (Event::Text(value), _) if value == " " => {
                self.press_event(focus);
                return true;
            }
            (Event::Key(k @ (Key::Up | Key::Down)), _) if sheet.step(*k == Key::Up) => {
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
                _,
            ) if typing => {
                let d = sheet.input(focus).unwrap();
                if *k == Key::SelectAll {
                    d.anchor = Some(0);
                    d.caret = d.body.len();
                } else {
                    d.edit(*k)
                }
                t.error.clear();
                return true;
            }
            (Event::Extend(k), _) if typing => {
                sheet.input(focus).unwrap().move_key(*k, true);
                return true;
            }
            (Event::Key(k), Field::Calendar(part)) if sheet.calendar.key(part, *k) => {
                return true;
            }
            _ => {}
        }
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => {
                self.pointer = None;
                sheet.down = None;
            }
            Event::Down => {
                sheet.down = self.pointer.and_then(|(x, y)| layout.hit(sheet, x, y));
                // A press outside the open month closes it; its own field
                // toggles it on release instead.
                let inside = self
                    .pointer
                    .is_some_and(|(x, y)| layout.calendar.is_some_and(|r| r.contains(x, y)));
                if sheet.open && !inside && sheet.down != Some(Target::Field(Field::Day)) {
                    sheet.open = false;
                    if matches!(sheet.focus, Field::Calendar(_)) {
                        sheet.focus = Field::Day
                    }
                }
            }
            Event::Up => {
                let hit = self.pointer.and_then(|(x, y)| layout.hit(sheet, x, y));
                let Some(target) = sheet.down.take().filter(|d| Some(*d) == hit) else {
                    return true;
                };
                match target {
                    Target::Day(day) => {
                        if sheet.calendar.choose(day) {
                            sheet.open = false;
                            sheet.focus = Field::Day;
                        }
                    }
                    Target::Field(field) if sheet.draft(field).is_some() => {
                        sheet.menu = None;
                        self.focus_event(field, false)
                    }
                    Target::Field(field) => {
                        sheet.focus = field;
                        self.press_event(field)
                    }
                }
            }
            Event::Scroll(d) => {
                sheet.scroll = sheet
                    .scroll
                    .min(layout.limit)
                    .saturating_add_signed((*d).clamp(-240, 240) as i32)
                    .min(layout.limit)
            }
            Event::Key(k @ (Key::PageUp | Key::PageDown)) => {
                let page = layout.body.height.saturating_sub(30).max(1) as i32;
                let sign = if *k == Key::PageUp { -1 } else { 1 };
                sheet.scroll = sheet
                    .scroll
                    .min(layout.limit)
                    .saturating_add_signed(sign * page)
                    .min(layout.limit)
            }
            Event::Tab { reverse } => {
                let order = layout.order();
                let at = order.iter().position(|f| *f == focus).unwrap_or(0);
                let n = order.len().max(1);
                let next = if *reverse {
                    (at + n - 1) % n
                } else {
                    (at + 1) % n
                };
                if let Some(field) = order.get(next).copied() {
                    self.focus_event(field, true)
                }
            }
            Event::Key(Key::Enter) if focus == Field::About => {
                if let Some(d) = sheet.input(Field::About) {
                    put(d, "\n", MAX_ABOUT)
                }
            }
            Event::Key(Key::Enter | Key::Submit) => self.press_event(focus),
            Event::Key(Key::Escape) => {
                if let Some(menu) = sheet.menu.take() {
                    sheet.focus = if menu == Menu::Channel {
                        Field::Channel
                    } else {
                        Field::Announce
                    };
                } else if sheet.open {
                    sheet.open = false;
                    sheet.focus = Field::Day;
                } else {
                    self.tools = Tools::default()
                }
            }
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::chat_ops::{admin::Room, agenda::Meeting};
    fn warsaw() -> TimeZone {
        TimeZone::get("Europe/Warsaw").unwrap()
    }
    fn at(value: &str) -> Timestamp {
        value.parse().unwrap()
    }
    fn room(id: &str, kind: &str) -> Room {
        Room {
            section_id: None,
            id: id.into(),
            name: id.into(),
            topic: String::new(),
            user_limit: 0,
            kind: kind.into(),
        }
    }
    fn editor(event: Option<Meeting>) -> Editor {
        Editor {
            event,
            rooms: vec![room("lounge", "voice"), room("general", "text")],
            announce: Some("general".into()),
        }
    }
    fn meeting(start: &str, end: Option<&str>) -> Meeting {
        Meeting {
            revision: 3,
            time_zone: "Europe/Warsaw".into(),
            repeat: "weekly".into(),
            seats: Some(5),
            announce_message_id: None,
            my_position: None,
            id: "e1".into(),
            server_id: "s1".into(),
            occurrence_id: "o1".into(),
            name: "Raid".into(),
            description: Some("Bring snacks".into()),
            place: stellarr_client::chat_ops::agenda::Place {
                channel_id: None,
                text: Some("Park".into()),
            },
            starts_at: start.into(),
            ends_at: end.map(Into::into),
            mine: None,
            signed_up: 0,
            waiting: 0,
            state: "live".into(),
            live_since: None,
            faces: vec![],
            created_by: None,
            mine_revision: None,
        }
    }
    #[test]
    fn new_event_starts_tomorrow_evening_in_voice() {
        let s = EventSheet::new(&editor(None), warsaw(), Some(at("2026-11-26T15:30:00Z")));
        assert_eq!(s.calendar.day, Date::new(2026, 11, 27).unwrap());
        assert_eq!(s.start.body, "20:00");
        assert!(s.voice && !s.ready(), "a name is still missing");
        let mut s = s;
        s.name = picker::draft("Raid".into());
        let d = s.data().unwrap();
        assert_eq!(
            (d.start.as_str(), d.end.as_str(), d.zone.as_str()),
            ("2026-11-27 19:00", "", "Europe/Warsaw")
        );
        assert_eq!(d.voice.as_deref(), Some("lounge"));
        assert_eq!(s.hint().0, web!("composer.event.endHint"));
    }
    #[test]
    fn elsewhere_needs_an_end_and_late_ends_fall_on_the_next_day() {
        let mut s = EventSheet::new(&editor(None), warsaw(), Some(at("2026-10-24T10:00:00Z")));
        s.name = picker::draft("Night walk".into());
        s.voice = false;
        s.place = picker::draft("Old town".into());
        assert!(!s.ready());
        assert_eq!(s.hint(), (web!("composer.event.endRequired").into(), true));
        s.start = picker::draft("23:30".into());
        s.end = picker::draft("02:30".into());
        assert!(s.next_day());
        let d = s.data().unwrap();
        // Winter time from 25 October: 23:30 and 2:30 are both an hour ahead of UTC.
        assert_eq!(
            (d.start.as_str(), d.end.as_str()),
            ("2026-10-25 22:30", "2026-10-26 01:30")
        );
        // A night across the change: 2:30 comes twice and the first one counts.
        s.calendar.choose(Date::new(2026, 10, 24).unwrap());
        let d = s.data().unwrap();
        assert_eq!(
            (d.start.as_str(), d.end.as_str()),
            ("2026-10-24 21:30", "2026-10-25 00:30")
        );
        s.limited = true;
        s.count = picker::draft("1000".into());
        assert!(!s.ready());
        s.count = picker::draft("12".into());
        assert_eq!(s.data().unwrap().seats, Some(12));
    }
    #[test]
    fn a_running_event_keeps_its_time_but_cannot_move_into_the_past() {
        let e = meeting("2026-11-26T15:00:00.000Z", Some("2026-11-26T17:00:00.000Z"));
        let mut s = EventSheet::new(&editor(Some(e)), warsaw(), Some(at("2026-11-26T15:30:00Z")));
        assert_eq!(
            (s.start.body.as_str(), s.end.body.as_str()),
            ("16:00", "18:00")
        );
        assert!(!s.voice && s.limited && s.repeat == 1);
        assert!(s.ready(), "an unchanged time saves while it runs");
        s.start = picker::draft("16:15".into());
        assert!(!s.ready());
        assert_eq!(s.hint(), (web!("composer.event.problem.past").into(), true));
        s.start = picker::draft("17:00".into());
        let d = s.data().unwrap();
        assert_eq!(d.original.unwrap().revision, 3);
        assert_eq!(d.start, "2026-11-26 16:00");
    }
    #[test]
    fn edits_fall_back_to_a_voice_channel_and_new_events_announce_here() {
        let e = meeting("2026-11-27T15:00:00.000Z", Some("2026-11-27T17:00:00.000Z"));
        let mut s = EventSheet::new(&editor(Some(e)), warsaw(), Some(at("2026-11-26T15:30:00Z")));
        assert_eq!(
            s.announce, None,
            "an edit never posts a new announcement by itself"
        );
        s.voice = true;
        let d = s.data().unwrap();
        assert_eq!((d.voice.as_deref(), d.place.as_str()), (Some("lounge"), ""));
        let s = EventSheet::new(&editor(None), warsaw(), None);
        assert_eq!(s.announce.as_deref(), Some("general"));
    }
    #[test]
    fn day_labels_follow_the_language() {
        use crate::language::{Locale, sign_in};
        let day = Date::new(2026, 11, 27).unwrap();
        for (locale, label) in [
            (Locale::En, "Fri 27 November"),
            (Locale::De, "Fr., 27. November"),
            (Locale::Pl, "pt., 27 listopada"),
        ] {
            sign_in(locale);
            assert_eq!(day_label(day), label);
        }
    }
    #[test]
    fn a_stale_event_keeps_the_form_and_says_why() {
        let mut c = ChatScene::connected(680, 800, "S".into(), "Me".into(), vec!["general".into()]);
        let e = meeting("2026-11-27T15:00:00.000Z", Some("2026-11-27T17:00:00.000Z"));
        super::super::events::editor_at(
            &mut c.tools,
            editor(Some(e)),
            warsaw(),
            Some(at("2026-11-26T15:30:00Z")),
        );
        assert_eq!(c.tools.title, web!("composer.event.editTitle"));
        c.event(Event::Key(Key::End), 0);
        c.event(Event::Text(" II".into()), 0);
        c.choose(0);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Agenda(Request::Calendar(Calendar::Save(d))))) if d.name == "Raid II"
        ));
        c.chat_result(
            0,
            ResultView::Error("Wydarzenie się zmieniło. Otwórz je ponownie."),
        );
        let form = c.tools.agenda.as_deref().unwrap().event.as_deref().unwrap();
        assert_eq!(form.name.body, "Raid II", "the typed change survives");
        assert!(c.tools.error.contains("zmieniło"));
        assert!(!c.tools.busy);
    }
    #[test]
    fn the_month_is_a_popover_and_the_description_takes_lines() {
        let mut c = ChatScene::connected(680, 800, "S".into(), "Me".into(), vec!["general".into()]);
        super::super::events::editor_at(
            &mut c.tools,
            editor(None),
            warsaw(),
            Some(at("2026-11-26T15:30:00Z")),
        );
        fn form(c: &mut ChatScene) -> &mut EventSheet {
            c.tools
                .agenda
                .as_deref_mut()
                .unwrap()
                .event
                .as_deref_mut()
                .unwrap()
        }
        form(&mut c).press(Field::Day);
        let l = c.event_layout().unwrap();
        let day = l.rect(Field::Day).unwrap();
        let month = l.calendar.unwrap();
        assert!(
            month.y > day.y && month.y < day.y + 80,
            "hangs off the day field"
        );
        // Tab stays inside the open month.
        for _ in 0..5 {
            c.event(Event::Tab { reverse: false }, 0);
            assert!(matches!(form(&mut c).focus, Field::Calendar(_)));
        }
        // A press elsewhere closes it.
        let name = l.rect(Field::Name).unwrap();
        c.event(Event::Move(name.x + 4, name.y + 4), 0);
        c.event(Event::Down, 0);
        assert!(!form(&mut c).open);
        c.event(Event::Up, 0);
        assert_eq!(form(&mut c).focus, Field::Name);
        form(&mut c).focus = Field::About;
        c.event(Event::Text("Koc".into()), 0);
        c.event(Event::Key(Key::Enter), 0);
        c.event(Event::Text("Termos".into()), 0);
        assert_eq!(form(&mut c).about.body, "Koc\nTermos");
        form(&mut c).name = picker::draft("Piknik".into());
        assert!(c.draw_event_sheet(&mut Surface::new(680, 800)));
        assert_eq!(form(&mut c).data().unwrap().description, "Koc\nTermos");
    }
    #[test]
    fn the_sheet_comes_up_over_the_room_and_goes_at_once() {
        let mut c =
            ChatScene::connected(1280, 900, "S".into(), "Me".into(), vec!["general".into()]);
        let mut window = Surface::recorder(1280, 900);
        // How many groups are on their way.
        let mut frame = |c: &ChatScene, now| {
            window.frame(now, stellarr_ui::motion::Reduce::Off);
            window.reset();
            c.draw(&mut window);
            window.layers().len()
        };
        // The room comes in by itself first.
        frame(&c, 0);
        assert_eq!(frame(&c, 900), 0);
        super::super::events::editor_at(
            &mut c.tools,
            editor(None),
            warsaw(),
            Some(at("2026-03-27T10:00:00Z")),
        );
        frame(&c, 1000);
        // Its scrim, and the card on it.
        assert_eq!(frame(&c, 1070), 2);
        assert_eq!(frame(&c, 1300), 0);
        c.event(Event::Key(Key::Escape), 1300);
        assert!(c.tools.agenda.is_none());
        assert_eq!(frame(&c, 1310), 0);
    }
    #[test]
    fn sheet_takes_keys_pointer_and_saves() {
        let mut c =
            ChatScene::connected(1280, 900, "S".into(), "Me".into(), vec!["general".into()]);
        super::super::events::editor_at(
            &mut c.tools,
            editor(None),
            warsaw(),
            Some(at("2026-03-27T10:00:00Z")),
        );
        c.event(Event::Text("Spring".into()), 0);
        fn sheet(c: &ChatScene) -> &EventSheet {
            c.tools.agenda.as_deref().unwrap().event.as_deref().unwrap()
        }
        assert_eq!(sheet(&c).name.body, "Spring");
        // Name, two kinds, the channel, then the day.
        for _ in 0..4 {
            c.event(Event::Tab { reverse: false }, 0);
        }
        assert_eq!(sheet(&c).focus, Field::Day);
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(sheet(&c).focus, Field::Calendar(Part::Grid));
        c.event(Event::Key(Key::Right), 0);
        c.event(Event::Key(Key::Right), 0);
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(sheet(&c).calendar.day, Date::new(2026, 3, 30).unwrap());
        assert_eq!(sheet(&c).focus, Field::Day);
        c.event(Event::Tab { reverse: false }, 0);
        c.event(Event::Text("19:45".into()), 0);
        let r = c
            .event_layout()
            .unwrap()
            .items
            .iter()
            .find(|i| i.0 == Field::Repeat(2))
            .unwrap()
            .1;
        for e in [Event::Move(r.x + 4, r.y + 4), Event::Down, Event::Up] {
            c.event(e, 0);
        }
        assert_eq!(sheet(&c).repeat, 2);
        assert!(c.draw_event_sheet(&mut Surface::new(1280, 900)));
        c.choose(0);
        let Some(Action::Chat(_, Op::Agenda(Request::Calendar(Calendar::Save(d))))) =
            c.take_action()
        else {
            panic!("the sheet saves")
        };
        // Summer time began on 29 March, so 19:45 in Warsaw is 17:45 UTC.
        assert_eq!(d.start, "2026-03-30 17:45");
        assert_eq!(d.repeat, "biweekly");
        assert_eq!(d.name, "Spring");
    }
    #[test]
    #[ignore = "writes synthetic agenda sheet previews to STELLARR_PREVIEW_DIR"]
    fn preview_agenda_sheets() {
        use std::io::Write;
        let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
        let now = Some(at("2026-11-26T15:30:00Z"));
        for (w, h) in [(320, 640), (680, 800), (1280, 800)] {
            for kind in ["event", "event-open"] {
                let mut c = ChatScene::connected(
                    w,
                    h,
                    "Gwiazdy".into(),
                    "Me".into(),
                    vec!["general".into()],
                );
                super::super::events::editor_at(&mut c.tools, editor(None), warsaw(), now);
                c.event(Event::Text("Nocny spacer".into()), 0);
                if kind == "event-open" {
                    let form = c.tools.agenda.as_deref_mut().unwrap();
                    let form = form.event.as_deref_mut().unwrap();
                    form.voice = false;
                    form.limited = true;
                    form.end = picker::draft("01:00".into());
                    form.press(Field::Day);
                }
                let mut surface = Surface::new(w, h);
                c.draw(&mut surface);
                let mut out = std::io::BufWriter::new(
                    std::fs::File::create(dir.join(format!("agenda-{kind}-{w}.ppm"))).unwrap(),
                );
                write!(out, "P6\n{w} {h}\n255\n").unwrap();
                for p in surface.pixels().as_chunks::<4>().0 {
                    out.write_all(&p[..3]).unwrap()
                }
            }
        }
    }
}
