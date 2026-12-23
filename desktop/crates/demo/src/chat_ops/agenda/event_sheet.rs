//! The event sheet as the web draws it: a name, where it happens, a day from
//! a month grid with start and end times, a description, seats, repeat and an
//! announcement channel. Times are read in the reader's zone, and an end at
//! or before the start is on the next day.
use super::*;
use crate::controls::{Choice as Offer, Pick as Picked, Place, Select, Spot, State};
use crate::editor::{Stretch, Written};
use fields::{Column, INPUT, Paper, TEXT, Well, edit, inside, laid, one_line, put, px, typed};
use picker::{Hit, Part, Picker, read_time};
use stellarr_client::chat_ops::agenda::{
    clock::{self, Date, TimeZone, Timestamp},
    events::{Draft as Data, Editor, Version},
};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::Face;
mod access;
pub(crate) use access::Stop;

pub(in crate::chat_ops) const REPEATS: [&str; 4] = ["none", "weekly", "biweekly", "monthly"];
const MAX_NAME: usize = 100;
const MAX_PLACE: usize = 200;
const MAX_ABOUT: usize = 1000;
const MAX_SEATS: u32 = 999;
const DAYS_AHEAD: i64 = 365;
/// Three rows of the description with their padding, `.area`, in hundredths
/// of a pixel.
const AREA: u32 = 8290;
/// Its `min-height`, in pixels.
const AREA_LEAST: i32 = 72;
const ABOUT_HAND: Hand = Hand::area(2030, 14, 10);
/// The month's card under the day.
const MONTH: u32 = 300;
/// `.seats`.
const SEATS: (u32, u32) = (96, 32);
/// `.option b` and the line under it, `.chip` and `.hint`.
const KIND: Face = Face::new(14, 600);
const DETAIL: Face = Face::new(12, 400).and_a_half();
const CHIP: Face = Face::new(13, 500);
const HINT: Face = DETAIL;
const HINT_LINE: u32 = 1812;
/// The days of the open month, which the arrows walk.
const CALENDAR: Field = Field::Calendar(Part::Grid);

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
    /// The card of the open month, and what is on it.
    Month,
    Calendar(Part),
    Cancel,
    Save,
}
/// What a press began on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Under {
    Field(Field),
    Day(Date),
    Card,
    Beside,
}
/// The fields a refusal is said under, `EventDraftField`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Said {
    Name,
    Text,
    Place,
    Start,
    End,
    Seats,
    Announce,
}
impl Said {
    /// The field the server's name for it stands for.
    fn named(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        Some(match name.as_str() {
            "name" => Self::Name,
            "description" => Self::Text,
            "startsat" | "timezone" => Self::Start,
            "endsat" => Self::End,
            "seats" => Self::Seats,
            "announcechannelid" => Self::Announce,
            place if place.starts_with("place") => Self::Place,
            _ => return None,
        })
    }
    fn words(self) -> &'static str {
        match self {
            Self::Name => web!("composer.event.problem.name"),
            Self::Text => web!("composer.event.problem.description"),
            Self::Place => web!("composer.event.problem.place"),
            Self::Start => web!("composer.event.problem.start"),
            Self::End => web!("composer.event.problem.end"),
            Self::Seats => web!("composer.event.problem.seats"),
            Self::Announce => web!("composer.event.problem.announce"),
        }
    }
}
/// What the sheet says when it could not be saved: `REFUSALS`, and the
/// app's own words for an event that changed under it.
pub(super) fn failure(why: &'static str) -> &'static str {
    use stellarr_client::chat_ops::agenda::events::{FORBIDDEN, GONE, LIMIT, LIVE, OVER, STALE};
    match why {
        OVER => web!("event.refused.over"),
        GONE => web!("event.refused.gone"),
        LIVE => web!("composer.event.problem.live"),
        FORBIDDEN => web!("composer.event.problem.forbidden"),
        LIMIT => web!("composer.event.problem.limit"),
        STALE => language::worker_message(why),
        _ => web!("composer.event.problem.other"),
    }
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
    /// The day it is on.
    day: Date,
    /// The month to pick it from. The arrows walk days there; one is taken
    /// by a press or Enter, and closing the month any other way leaves `day`.
    calendar: Picker,
    open: bool,
    pub start: Draft,
    pub end: Draft,
    pub about: Draft,
    /// How high its corner was dragged.
    stretch: Stretch,
    pub limited: bool,
    pub count: Draft,
    pub repeat: usize,
    announce: Option<String>,
    /// The list of channels that is open, and the field it belongs to.
    list: Select,
    listing: Option<Field>,
    /// The fields the server refused.
    refused: Vec<Said>,
    pub focus: Field,
    scroll: u32,
    down: Option<Under>,
    /// The press marks words in the field with the keyboard.
    marking: bool,
}
fn clock_text(at: Timestamp, zone: &TimeZone) -> String {
    let w = clock::wall(at, zone);
    format!("{:02}:{:02}", w.hour, w.minute)
}
fn minutes(value: &str) -> Option<i32> {
    read_time(value).map(|(h, m)| i32::from(h) * 60 + i32::from(m))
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
            day,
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
            list: Select::default(),
            listing: None,
            refused: vec![],
            focus: Field::Name,
            scroll: 0,
            down: None,
            marking: false,
            stretch: Stretch::default(),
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
        clock::instant_at(self.day, h, m, &self.zone)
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
            clock::add_days(self.day, 1)
        } else {
            self.day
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
    /// Puts what the server refused on the fields it named. False where it
    /// named none of them.
    pub(in crate::chat_ops) fn refuse(&mut self, names: &[String]) -> bool {
        self.refused = names.iter().filter_map(|name| Said::named(name)).collect();
        !self.refused.is_empty()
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
        let line = one_line(value);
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
    /// The channels a field offers and the one it holds.
    fn offers(&self, field: Field) -> Option<(Vec<String>, Option<usize>)> {
        Some(match field {
            Field::Channel => (
                self.voices.iter().map(|v| v.1.clone()).collect(),
                (self.voices.iter()).position(|v| Some(&v.0) == self.channel.as_ref()),
            ),
            Field::Announce => {
                let none = web!("composer.event.announceNone").into();
                let texts = self.texts.iter().map(|t| format!("# {}", t.1));
                let chosen = (self.texts.iter()).position(|t| Some(&t.0) == self.announce.as_ref());
                (
                    std::iter::once(none).chain(texts).collect(),
                    Some(chosen.map_or(0, |i| i + 1)),
                )
            }
            _ => return None,
        })
    }
    /// Takes the choice `i` of a field's list.
    fn choose(&mut self, field: Field, i: usize) {
        if field == Field::Channel {
            self.channel = self.voices.get(i).map(|v| v.0.clone());
        } else {
            let text = i.checked_sub(1).and_then(|i| self.texts.get(i));
            self.announce = text.map(|t| t.0.clone());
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
    /// Presses a control that is not a text field.
    fn press(&mut self, field: Field) {
        match field {
            Field::Kind(voice) => self.voice = voice,
            Field::Limited(on) => self.limited = on,
            Field::Repeat(i) => self.repeat = i,
            Field::Channel | Field::Announce => {
                let chosen = self.offers(field).and_then(|(_, chosen)| chosen);
                self.list.show(chosen);
                self.listing = Some(field);
            }
            Field::Day => {
                self.open = !self.open;
                if self.open {
                    self.calendar.show(self.day);
                    self.focus = CALENDAR
                }
            }
            Field::Calendar(Part::Prev) => self.calendar.shift(-1),
            Field::Calendar(Part::Next) => self.calendar.shift(1),
            Field::Calendar(_) => {
                self.day = self.calendar.day;
                self.open = false;
                self.focus = Field::Day
            }
            _ => {}
        }
    }
}
/// The sheet on its card, and the grid of the open month inside the card of
/// its own that hangs off the day.
struct Layout {
    paper: Paper<Field>,
    calendar: Option<Rect>,
}
impl Layout {
    fn hit(&self, sheet: &EventSheet, x: i32, y: i32) -> Under {
        let month = self.paper.rect(Field::Month);
        if let (Some(r), Some(card)) = (self.calendar, month)
            && card.contains(x, y)
            && self.paper.view.contains(x, y)
        {
            return match sheet.calendar.hit(r.into(), x, y) {
                Some(Hit::Part(part)) => Under::Field(Field::Calendar(part)),
                Some(Hit::Day(day)) => Under::Day(day),
                None => Under::Field(Field::Month),
            };
        }
        match self.paper.at((x, y)) {
            Some(field) => Under::Field(field),
            None if self.paper.card.contains(x, y) => Under::Card,
            None => Under::Beside,
        }
    }
    /// Tab order: the controls top to bottom; an open month keeps Tab to
    /// itself.
    fn order(&self) -> Vec<Field> {
        if self.calendar.is_some() {
            return [Part::Prev, Part::Next, Part::Grid]
                .map(Field::Calendar)
                .into();
        }
        self.paper.parts.iter().map(|(f, _)| *f).collect()
    }
    fn rect(&self, field: Field) -> Option<Rect> {
        match field {
            Field::Calendar(_) => self.paper.rect(Field::Month),
            f => self.paper.rect(f),
        }
    }
}

impl EventSheet {
    /// `.hint` under a field.
    fn note(c: &mut Column<Field>, text: &str, ink: Color) {
        c.y += 600;
        c.text((0, c.wide), text, HINT, HINT_LINE, ink);
    }
    /// What the server said of a field, under it.
    fn say(&self, c: &mut Column<Field>, said: Said) {
        if self.refused.contains(&said) {
            Self::note(c, said.words(), RED);
        }
    }
    /// Choices as chips from `x` on, which go on in the next line.
    fn chips(
        c: &mut Column<Field>,
        coarse: bool,
        chips: impl Iterator<Item = (Field, &'static str)>,
    ) -> i32 {
        let (mut x, tall) = (0, chip_tall(coarse));
        for (field, name) in chips {
            let wide = CHIP.width(name) + 26;
            if x > 0 && x + wide as i32 > c.wide as i32 {
                x = 0;
                c.y += 100 * (tall + 6);
            }
            c.part(field, x, wide, 100 * tall);
            x += wide as i32 + 6;
        }
        x
    }
    /// The sheet from top to bottom.
    fn write(
        &self,
        c: &mut Column<Field>,
        phone: bool,
        coarse: bool,
        (title, server, save): (&str, &str, &str),
        error: &str,
    ) {
        let sub = tr_fmt!("Na serwerze {}", "On {}", "Auf {}", server);
        c.head(title, &sub);
        c.label(web!("composer.event.name"));
        c.field(Field::Name, INPUT);
        self.say(c, Said::Name);
        self.write_where(c, phone);
        self.write_when(c, phone);
        let optional = web!("composer.event.optional");
        c.label_with(web!("composer.event.description"), optional, false);
        let tall = self.stretch.tall().map(|tall| 100 * tall as u32);
        c.field(Field::About, tall.unwrap_or(AREA));
        self.say(c, Said::Text);
        c.label(web!("composer.event.seats"));
        let limits = [
            (Field::Limited(false), web!("composer.event.noLimit")),
            (Field::Limited(true), web!("composer.event.limit")),
        ];
        let x = Self::chips(c, coarse, limits.into_iter());
        let row = chip_tall(coarse);
        if self.limited {
            // 8 px after the chips, where a further chip would be 6 away.
            let y = c.y;
            c.y += 50 * (row - SEATS.1);
            c.part(Field::Count, x + 2, SEATS.0, 100 * SEATS.1);
            c.y = y + 50 * row - HINT_LINE / 2;
            let unit = web!("composer.event.seatsUnit");
            let x = x + 2 + SEATS.0 as i32 + 8;
            c.text((x, c.wide), unit, HINT, HINT_LINE, DIM);
            c.y = y;
        }
        c.y += 100 * row;
        if self.limited {
            Self::note(c, web!("composer.event.seatsHint"), DIM);
        }
        self.say(c, Said::Seats);
        c.label(web!("composer.event.repeat"));
        let repeats = (0..REPEATS.len()).map(|i| (Field::Repeat(i), repeat_label(i)));
        Self::chips(c, coarse, repeats);
        c.y += 100 * row;
        if !self.announced {
            c.label_with(web!("composer.event.announce"), optional, false);
            c.field(Field::Announce, fields::select_tall(phone));
            self.say(c, Said::Announce);
        }
        if !error.is_empty() {
            c.text((0, c.wide), error, HINT, HINT_LINE, RED);
        }
        c.foot((Field::Cancel, web!("common.cancel")), (Field::Save, save));
    }
    /// Two cards to choose between, then the channel or the address.
    fn write_where(&self, c: &mut Column<Field>, phone: bool) {
        c.label(web!("composer.event.where"));
        let wide = if phone {
            c.wide
        } else {
            c.wide.saturating_sub(8) / 2
        };
        let tall = |voice| {
            let lines = DETAIL.line_count(kind_words(voice).1, kind_room(wide));
            2200 + 2240 + 200 + 2000 * lines
        };
        let (first, second) = (tall(true), tall(false));
        if phone {
            c.part(Field::Kind(true), 0, wide, first);
            c.y += first + 800;
            c.part(Field::Kind(false), 0, wide, second);
            c.y += second;
        } else {
            // One is as tall as the other.
            let both = first.max(second);
            c.part(Field::Kind(true), 0, wide, both);
            c.part(Field::Kind(false), (c.wide - wide) as i32, wide, both);
            c.y += both;
        }
        if self.voice && self.voices.is_empty() {
            Self::note(c, web!("composer.event.noVoiceChannels"), DIM);
        } else {
            c.y += 600;
            if self.voice {
                c.field(Field::Channel, fields::select_tall(phone));
            } else {
                c.field(Field::Place, INPUT);
            }
        }
        self.say(c, Said::Place);
    }
    /// The day, then the start and the end, which take a little more.
    fn write_when(&self, c: &mut Column<Field>, phone: bool) {
        c.label(web!("composer.event.when"));
        // Across too they are fractions of a pixel, each side on its own.
        let wide = 100 * c.wide;
        let day = if phone {
            wide
        } else {
            wide.saturating_sub(1000) * 100 / 235
        };
        let across = |c: &mut Column<Field>, field, from, to| {
            let x = px(from);
            c.part(field, x, (px(to) - x) as u32, INPUT);
        };
        across(c, Field::Day, 0, day);
        let x = if phone {
            c.y += INPUT + 1000;
            0
        } else {
            day + 1000
        };
        let half = wide.saturating_sub(x + 800) / 2;
        across(c, Field::Start, x, x + half);
        across(c, Field::End, x + half + 800, x + 2 * half + 800);
        c.y += INPUT;
        if self.open {
            // It hangs off the row, over whatever lies below.
            let wide = MONTH.min(c.wide);
            let tall = self.calendar.height(wide.saturating_sub(30)) + 30;
            let y = c.y;
            c.y += 600;
            let r = c.part(Field::Month, 0, wide, 100 * tall);
            c.reach = r.y + tall as i32;
            c.y = y;
        }
        let (hint, problem) = self.hint();
        if !hint.is_empty() {
            Self::note(c, &hint, if problem { RED } else { DIM });
        }
        self.say(c, Said::Start);
        self.say(c, Said::End);
    }
}

impl ChatScene {
    fn event_sheet(&self) -> Option<&EventSheet> {
        let t = &self.tools;
        t.is_open().then_some(())?;
        t.agenda.as_deref()?.event.as_deref()
    }
    pub(super) fn event_sheet_mut(&mut self) -> Option<&mut EventSheet> {
        self.tools.agenda.as_deref_mut()?.event.as_deref_mut()
    }
    fn event_layout(&self) -> Option<Layout> {
        let t = &self.tools;
        let sheet = self.event_sheet()?;
        let window = (self.geometry.w, self.geometry.h);
        let server = self.shell.servers.get(self.shell.server);
        let server = server.map_or("", String::as_str);
        let save = t.choices.first().map_or("", |(name, _)| name);
        let error = if t.busy { "" } else { &t.error };
        let paper = laid(window, sheet.scroll, |c| {
            let names = (t.title.as_str(), server, save);
            sheet.write(c, window.0 <= 767, self.shell.coarse, names, error);
        });
        let calendar = paper.rect(Field::Month).map(|r| {
            Rect::new(
                r.x + 15,
                r.y + 15,
                r.width.saturating_sub(30),
                r.height - 30,
            )
        });
        Some(Layout { paper, calendar })
    }
    /// What the open list, or the one the keyboard is on, offers.
    fn event_offers(&self) -> Option<(Field, Vec<String>, Option<usize>)> {
        let sheet = self.event_sheet()?;
        let field = sheet.listing.unwrap_or(sheet.focus);
        let (names, chosen) = sheet.offers(field)?;
        Some((field, names, chosen))
    }
    /// The lists of channels, and the keys of their closed fields.
    fn event_list_event(&mut self, e: &Event, l: &Layout) -> bool {
        let Some((field, names, chosen)) = self.event_offers() else {
            return false;
        };
        let Some(r) = l.rect(field) else { return false };
        let offers: Vec<_> = names.iter().map(|name| Offer::new(name)).collect();
        let at = Spot {
            field: r,
            choices: &offers,
            chosen,
            screen: self.screen(),
            pointer: self.pointer,
        };
        let now = Timestamp::now().as_millisecond().max(0) as u64;
        let sheet = self.event_sheet_mut().unwrap();
        let pick = sheet.list.event(e, &at, now);
        sheet.listing = sheet.list.is_open().then_some(field);
        match pick {
            Picked::Ignored => return false,
            Picked::Used | Picked::Closed => {}
            Picked::Chosen(i) => sheet.choose(field, i),
        }
        true
    }
    pub(in crate::chat_ops) fn draw_event_sheet(&self, s: &mut Surface) -> bool {
        let layout = self.event_layout();
        let open = layout.is_some();
        crate::dialog::show(
            s,
            "event",
            &crate::dialog::SHEET,
            self.appearance.tones.scrim_strong,
            layout.map(|l| (l.paper.card, l)),
            |s, l| {
                self.paint_paper(s, &l.paper, |s| self.paint_event_parts(s, &l));
                self.paint_event_list(s, &l);
            },
        );
        open
    }
    fn paint_event_list(&self, s: &mut Surface, l: &Layout) {
        let sheet = self.event_sheet().unwrap();
        let Some((field, names, chosen)) = self.event_offers().filter(|_| sheet.list.is_open())
        else {
            return;
        };
        let offers: Vec<_> = names.iter().map(|name| Offer::new(name)).collect();
        if let Some(r) = l.rect(field) {
            let at = Spot {
                field: r,
                choices: &offers,
                chosen,
                screen: self.screen(),
                pointer: self.pointer,
            };
            self.kit(Place::Room, ROOM).list(s, &sheet.list, &at);
        }
    }
    /// What the pointer is on, unless a list lies over the sheet.
    fn event_hot(&self, l: &Layout) -> Option<Under> {
        let (sheet, (x, y)) = (self.event_sheet()?, self.pointer?);
        (!sheet.list.is_open()).then(|| l.hit(sheet, x, y))
    }
    fn paint_event_parts(&self, s: &mut Surface, l: &Layout) {
        let sheet = self.event_sheet().unwrap();
        let tones = &self.appearance.tones;
        let (hot, kit) = (self.event_hot(l), self.kit(Place::Room, ROOM));
        let state = |field: Field| State {
            hot: hot == Some(Under::Field(field)),
            down: sheet.down == Some(Under::Field(field)),
            focus: self.keyed(sheet.focus == field),
            off: false,
        };
        for &(field, r) in &l.paper.parts {
            let focused = sheet.focus == field;
            let rest = l.paper.rest(field);
            let ime = if focused { &self.preedit } else { "" };
            match field {
                Field::Name | Field::Place | Field::Start | Field::End | Field::Count => {
                    let refused = field == Field::Count && sheet.seats().is_none();
                    let lit = focused;
                    self.paint_well(s, r, Well { lit, refused });
                    let words = event_words(field, r);
                    let hint = match field {
                        Field::Name => web!("composer.event.namePlaceholder"),
                        Field::Place => web!("composer.event.placePlaceholder"),
                        Field::Start | Field::End => "--:--",
                        _ => "",
                    };
                    let draft = sheet.draft(field).unwrap();
                    let blink = focused && self.caret_lit(s);
                    typed(draft, ime).paint(s, words, hint, focused, blink);
                    if matches!(field, Field::Start | Field::End) {
                        kit.clock(s, r, 11, TEXT.size());
                    }
                    if field == Field::End {
                        let until = web!("composer.event.until");
                        TEXT.draw(s, r.x + 12, TEXT.line(r.y, r.height), until, DIM);
                    }
                }
                Field::About => {
                    let well = Well {
                        lit: focused,
                        refused: false,
                    };
                    self.paint_well(s, r, well);
                    let r = inside(r, 1, 1);
                    self.paint_draft(s, r, &sheet.about, ABOUT_HAND, "", focused);
                }
                Field::Kind(voice) => {
                    let on = sheet.voice == voice;
                    let ground = if on { tones.accent_soft } else { FIELD };
                    s.rounded(r, 10, ground);
                    s.border(r, 10, 1, if on { BRAND } else { tones.line_subtle });
                    self.paint_event_kind(s, (r, rest), voice, on);
                    if state(field).focus {
                        kit.ring(s, r, 10);
                    }
                }
                Field::Channel | Field::Announce => {
                    let name = if field == Field::Channel {
                        sheet.channel_name()
                    } else {
                        sheet.announce_name()
                    };
                    let open = sheet.list.is_open() && sheet.listing == Some(field);
                    let offer = Offer::new(&name);
                    kit.select(s, r, Some(&offer), "", open, state(field));
                }
                Field::Day => {
                    // A press leaves its frame as it is, the keyboard lights
                    // it.
                    let well = Well {
                        lit: state(field).focus,
                        refused: false,
                    };
                    self.paint_well(s, r, well);
                    let room = r.width.saturating_sub(15 + 8 + 16 + 15);
                    let day = day_label(sheet.day);
                    let day = crate::shell::ellipsize_face(&day, TEXT, room);
                    let line = TEXT.line_from(r.y, rest, r.height);
                    TEXT.draw(s, r.x + 15, line, &day, INK);
                    let y = r.y + (r.height as i32 - 16) / 2;
                    icon(s, "calendar", r.x + r.width as i32 - 31, y, 16, DIM);
                }
                Field::Limited(_) | Field::Repeat(_) => {
                    let (on, name) = match field {
                        Field::Limited(true) => (sheet.limited, web!("composer.event.limit")),
                        Field::Limited(_) => (!sheet.limited, web!("composer.event.noLimit")),
                        Field::Repeat(i) => (sheet.repeat == i, repeat_label(i)),
                        _ => unreachable!(),
                    };
                    s.rounded(r, 8, if on { tones.accent_soft } else { FIELD });
                    s.border(r, 8, 1, if on { BRAND } else { tones.line_subtle });
                    let ink = if on { INK } else { BODY };
                    CHIP.draw(s, r.x + 13, CHIP.line_from(r.y, rest, r.height), name, ink);
                    if state(field).focus {
                        kit.ring(s, r, 8);
                    }
                }
                Field::Cancel => {
                    self.paint_sheet_foot(s, (r, rest), web!("common.cancel"), false, state(field));
                }
                Field::Save => {
                    let name = self.tools.choices.first().map_or("", |(name, _)| name);
                    let off = !sheet.ready() || self.tools.busy;
                    let state = State {
                        off,
                        ..state(field)
                    };
                    self.paint_sheet_foot(s, (r, rest), name, true, state);
                }
                Field::Month | Field::Calendar(_) => {}
            }
        }
        if let (Some(r), Some(card)) = (l.calendar, l.rect(Field::Month)) {
            s.shadow(card, 14, 4, 14, tones.elev_pop);
            s.rounded(card, 14, PANEL);
            s.border(card, 14, 1, tones.line_subtle);
            let focus = match sheet.focus {
                Field::Calendar(part) => Some(part),
                _ => None,
            };
            self.paint_day_picker(s, &sheet.calendar, r.into(), focus);
        }
    }
    /// The mark and the words of one of the two places.
    fn paint_event_kind(&self, s: &mut Surface, (r, rest): (Rect, i32), voice: bool, on: bool) {
        let dot = Rect::new(r.x + 13, r.y + 13, 16, 16);
        if on {
            s.rounded(dot, 8, BRAND);
            s.rounded(Rect::new(dot.x + 5, dot.y + 5, 6, 6), 3, ON_BRAND);
        } else {
            // 1.5 px, which a browser draws 1 px thick at 100 %.
            s.border(dot, 8, 1, self.appearance.tones.line_strong);
        }
        let (name, detail) = kind_words(voice);
        let x = r.x + 39;
        let line = KIND.line_below(2240, r.y + 11, 0).lowered(rest);
        KIND.draw(s, x, line, name, INK);
        let lines = DETAIL.wrap(detail, kind_room(r.width));
        for (i, words) in lines.enumerate() {
            let under = 2240 + 200 + 2000 * i as i32;
            let line = DETAIL.line_below(2000, r.y + 11, under).lowered(rest);
            DETAIL.draw(s, x, line, words, DIM);
        }
    }
    fn focus_event(&mut self, field: Field, select: bool) {
        let Some(sheet) = self.event_sheet_mut() else {
            return;
        };
        sheet.focus = field;
        if select && let Some(d) = sheet.input(field) {
            d.anchor = Some(0);
            d.caret = d.body.len();
        }
        let Some(l) = self.event_layout() else { return };
        let r = l.rect(field);
        if let (Some(sheet), Some(r)) = (self.event_sheet_mut(), r) {
            sheet.scroll = l.paper.follow(r);
        }
    }
    fn press_event(&mut self, field: Field) {
        let (busy, coarse) = (self.tools.busy, self.shell.coarse);
        let Some(sheet) = self.event_sheet_mut() else {
            return;
        };
        sheet.calendar.set_touch(coarse);
        match field {
            Field::Cancel => self.close_event_sheet(),
            Field::Save => {
                if sheet.ready() && !busy {
                    self.choose(0)
                }
            }
            field => {
                sheet.press(field);
                let focus = sheet.focus;
                self.focus_event(focus, false);
            }
        }
    }
    fn close_event_sheet(&mut self) {
        self.preedit.clear();
        self.tools = Tools::default();
    }
    /// The button goes down at `at` in `field`, or is held on from there.
    /// False where there are no words to type.
    fn point_event(&mut self, l: &Layout, field: Field, at: (i32, i32), drag: bool) -> bool {
        let mut clicks = std::mem::take(&mut self.clicks);
        let found = l.paper.rect(field).zip(self.event_sheet_mut());
        let done = found.and_then(|(r, sheet)| {
            if field == Field::About {
                let field = (inside(r, 1, 1), ABOUT_HAND);
                sheet.about.point(&mut clicks, field, at, drag);
                return Some(());
            }
            let draft = sheet.input(field)?;
            let under = typed(draft, "").under(event_words(field, r), at.0);
            let to = clicks.point(&under, drag);
            draft.pick(to);
            Some(())
        });
        self.clicks = clicks;
        done.is_some()
    }
    /// The description, in its field inside the line round it.
    pub(super) fn event_about(&self) -> Option<Written<'_>> {
        let draft = &self.event_sheet()?.about;
        let r = self.event_layout()?.paper.rect(Field::About)?;
        Some((inside(r, 1, 1), ABOUT_HAND, draft, self.pointer))
    }
    /// Pointer, keyboard and text for the open event sheet, also while it is
    /// being saved.
    pub(in crate::chat_ops) fn event_sheet_event(&mut self, e: &Event) -> bool {
        let Some(l) = self.event_layout() else {
            return false;
        };
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => self.pointer = None,
            _ => {}
        }
        if self.event_list_event(e, &l) {
            return true;
        }
        let at = self.pointer;
        let sheet = self.event_sheet().unwrap();
        let (focus, marking) = (sheet.focus, sheet.marking);
        let typing = sheet.draft(focus).is_some();
        let under = at.map(|(x, y)| l.hit(sheet, x, y));
        let pressed = match under {
            Some(Under::Field(field)) => Some(field),
            _ => None,
        };
        let corner = self
            .over_words_corner()
            .filter(|_| pressed == Some(Field::About) && !sheet.open);
        let sheet = self.event_sheet_mut().unwrap();
        if sheet.stretch.hear(e, at, corner, (AREA_LEAST, i32::MAX)) {
            return true;
        }
        let composing = !self.preedit.is_empty();
        match e {
            // What is marked goes on from the field the press began in.
            Event::Move(x, y) if marking => {
                self.point_event(&l, focus, (*x, *y), true);
            }
            Event::Move(..) => {}
            Event::Leave | Event::Blur => {
                self.preedit.clear();
                let sheet = self.event_sheet_mut().unwrap();
                (sheet.down, sheet.marking) = (None, false);
            }
            Event::Down => {
                self.preedit.clear();
                let sheet = self.event_sheet_mut().unwrap();
                sheet.down = under;
                // A press outside the open month closes it; its own field
                // does so itself, when the press ends.
                let inside = matches!(
                    under,
                    Some(
                        Under::Day(_)
                            | Under::Field(Field::Month | Field::Calendar(_) | Field::Day)
                    )
                );
                if sheet.open && !inside {
                    sheet.open = false;
                    if matches!(sheet.focus, Field::Calendar(_)) {
                        sheet.focus = Field::Day
                    }
                }
                let Some(field) = pressed.filter(|f| *f != Field::Month) else {
                    return true;
                };
                sheet.focus = field;
                let marking = at.is_some_and(|at| self.point_event(&l, field, at, false));
                self.event_sheet_mut().unwrap().marking = marking;
            }
            // A press has to end where it began, beside the card too.
            Event::Up => {
                let sheet = self.event_sheet_mut().unwrap();
                sheet.marking = false;
                match sheet.down.take().filter(|from| under == Some(*from)) {
                    Some(Under::Beside) => self.close_event_sheet(),
                    Some(Under::Day(day)) => {
                        if sheet.calendar.choose(day) {
                            sheet.press(CALENDAR)
                        }
                    }
                    Some(Under::Field(field)) if sheet.draft(field).is_none() => {
                        self.press_event(field)
                    }
                    _ => {}
                }
            }
            Event::Scroll(by) | Event::Wheel(by) => {
                // The description scrolls first while it does not all show.
                if let (Some(Field::About), Some((r, hand, about, _))) =
                    (pressed, self.event_about())
                    && about.roll(r, hand, *by, false)
                {
                    return true;
                }
                self.event_sheet_mut().unwrap().scroll = l.paper.scrolled(*by);
            }
            Event::Preedit(text) => {
                if typing {
                    self.preedit.clone_from(text);
                }
            }
            Event::Text(text) => {
                self.preedit.clear();
                if typing {
                    self.event_sheet_mut().unwrap().type_text(text);
                } else if text == " " {
                    self.press_event(focus);
                }
            }
            Event::Key(_) | Event::Extend(_) | Event::Tab { .. } if composing => {}
            Event::Key(k) | Event::Extend(k) if focus == Field::About && k.by_line() => {
                let extend = matches!(e, Event::Extend(_));
                if let Some(r) = l.paper.rect(focus) {
                    let about = &mut self.event_sheet_mut().unwrap().about;
                    about.key_at(inside(r, 1, 1), ABOUT_HAND, *k, extend);
                }
            }
            Event::Key(k @ (Key::PageUp | Key::PageDown)) if focus != CALENDAR => {
                let page = i64::from(l.paper.view.height.saturating_sub(40));
                let by = if *k == Key::PageUp { -page } else { page };
                self.event_sheet_mut().unwrap().scroll = l.paper.scrolled(by);
            }
            Event::Tab { reverse } => {
                let mut order = l.order();
                let ready = self.event_sheet().unwrap().ready() && !self.tools.busy;
                order.retain(|f| *f != Field::Save || ready);
                let n = order.len();
                let next = match (order.iter().position(|f| *f == focus), reverse) {
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                    (None, _) => 0,
                };
                self.focus_event(order[next], true);
            }
            Event::Key(Key::Enter) if focus == Field::About => {
                self.event_sheet_mut().unwrap().type_text("\n");
            }
            // The web's form is sent by Enter in any of its lines.
            Event::Key(Key::Enter | Key::Submit) if typing => self.press_event(Field::Save),
            Event::Key(Key::Enter | Key::Submit) => self.press_event(focus),
            Event::Key(Key::Escape) => {
                let sheet = self.event_sheet_mut().unwrap();
                if sheet.open {
                    sheet.open = false;
                    sheet.focus = Field::Day;
                } else {
                    self.close_event_sheet();
                }
            }
            e => {
                let sheet = self.event_sheet_mut().unwrap();
                if let Event::Key(k) = e {
                    if let Field::Calendar(part) = focus {
                        sheet.calendar.key(part, *k);
                        return true;
                    }
                    if matches!(k, Key::Up | Key::Down) {
                        sheet.step(*k == Key::Up);
                        return true;
                    }
                }
                let copied = sheet.input(focus).and_then(|d| edit(d, e)).flatten();
                if let Some(text) = copied {
                    self.action = Some(Action::Copy(text));
                }
            }
        }
        true
    }
    /// The pointer over the sheet.
    pub(super) fn event_sheet_cursor(&self) -> Option<Cursor> {
        let l = self.event_layout()?;
        let sheet = self.event_sheet()?;
        let corner = || !sheet.open && self.over_words_corner().is_some();
        Some(match self.event_hot(&l) {
            _ if sheet.stretch.held() => Cursor::ResizeHeight,
            Some(Under::Field(Field::About)) if corner() => Cursor::ResizeHeight,
            Some(Under::Field(Field::Month)) => Cursor::Default,
            Some(Under::Field(field)) if sheet.draft(field).is_some() => Cursor::Text,
            Some(Under::Field(_) | Under::Day(_)) => Cursor::Pointer,
            _ => Cursor::Default,
        })
    }
    /// Whether one of its fields has the keyboard, a time's and the count too.
    pub(super) fn event_sheet_typing(&self) -> bool {
        let sheet = self.event_sheet();
        sheet.is_some_and(|sheet| sheet.draft(sheet.focus).is_some())
    }
    /// Where an input method puts its window. A browser keeps them out of a
    /// time and a number.
    pub(super) fn event_sheet_ime(&self) -> Option<(i32, i32)> {
        let sheet = self.event_sheet()?;
        if matches!(sheet.focus, Field::Start | Field::End | Field::Count) {
            return None;
        }
        if sheet.focus == Field::About {
            let (r, hand, about, _) = self.event_about()?;
            return Some(self.draft_foot(r, about, hand));
        }
        let draft = sheet.draft(sheet.focus)?;
        let r = self.event_layout()?.paper.rect(sheet.focus)?;
        Some(typed(draft, &self.preedit).place(event_words(sheet.focus, r)))
    }
}

/// The name of a place to meet and what is said of it.
fn kind_words(voice: bool) -> (&'static str, &'static str) {
    if voice {
        (
            web!("composer.event.voice"),
            web!("composer.event.voiceDetail"),
        )
    } else {
        (
            web!("composer.event.elsewhere"),
            web!("composer.event.elsewhereDetail"),
        )
    }
}
/// What a card `wide` px wide leaves its words beside the mark.
fn kind_room(wide: u32) -> u32 {
    wide.saturating_sub(26 + 16 + 10)
}
fn chip_tall(coarse: bool) -> u32 {
    if coarse { 44 } else { 32 }
}
/// Where a line of text is typed in the box of its field.
fn event_words(field: Field, r: Rect) -> Rect {
    match field {
        Field::Start => inside(r, 11, 32),
        Field::End => inside(r, 31, 32),
        _ => inside(r, 15, 15),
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
        assert_eq!(s.day, Date::new(2026, 11, 27).unwrap());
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
        s.day = Date::new(2026, 10, 24).unwrap();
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
        let mut c = ChatScene::connected(800, 800, "S".into(), "Me".into(), vec!["general".into()]);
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
        // The arrows and the pointer go from line to line.
        c.event(Event::Key(Key::Up), 0);
        assert_eq!(form(&mut c).about.caret, 3);
        let (r, ..) = c.event_about().unwrap();
        c.event(Event::Move(r.x + 14, r.y + 38), 0);
        c.event(Event::Down, 0);
        c.event(Event::Up, 0);
        assert_eq!(form(&mut c).about.caret, 4);
        // Its corner drags it taller and leaves the caret be.
        let tall = |c: &ChatScene| c.event_about().unwrap().0.height as i32;
        let first = tall(&c);
        let (end, foot) = (r.x + r.width as i32, r.y + r.height as i32);
        c.event(Event::Move(end - 4, foot - 4), 0);
        assert_eq!(c.event_sheet_cursor(), Some(Cursor::ResizeHeight));
        c.event(Event::Down, 0);
        c.event(Event::Move(end - 4, foot + 26), 0);
        assert_eq!(tall(&c), first + 30);
        c.event(Event::Move(end - 4, foot - 200), 0);
        assert_eq!(tall(&c), AREA_LEAST - 2);
        c.event(Event::Up, 0);
        assert_eq!(form(&mut c).about.caret, 4);
        form(&mut c).name = picker::draft("Piknik".into());
        assert!(c.draw_event_sheet(&mut Surface::new(800, 800)));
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
    fn the_letter_that_talks_goes_into_the_event() {
        let mut c =
            ChatScene::connected(1280, 900, "S".into(), "Me".into(), vec!["general".into()]);
        let now = Some(at("2026-11-26T15:30:00Z"));
        super::super::events::editor_at(&mut c.tools, editor(None), warsaw(), now);
        // The window asks whether something is typed before it takes a key.
        assert!(c.typing() && c.ime_position().is_some());
        c.event(Event::Text("v".into()), 0);
        let set = |c: &mut ChatScene, field| c.event_sheet_mut().unwrap().focus = field;
        assert_eq!(c.event_sheet().unwrap().name.body, "v");
        // A button has no words and a time only figures, and nothing goes to
        // the message field now.
        c.focus.focused = Some(Control::Input);
        for (field, typed) in [(Field::Day, false), (Field::Start, true)] {
            set(&mut c, field);
            assert!(
                c.typing() == typed && c.ime_position().is_none(),
                "{field:?}"
            );
        }
        set(&mut c, Field::About);
        c.event(Event::Text("v".into()), 0);
        assert!(c.typing() && c.ime_position().is_some());
        assert_eq!(c.event_sheet().unwrap().about.body, "v");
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
        // Escape closes the month alone, and the days walked to are not taken.
        let day = |d| Date::new(2026, 3, d).unwrap();
        c.event(Event::Key(Key::Enter), 0);
        c.event(Event::Key(Key::Down), 0);
        assert_eq!(sheet(&c).calendar.day, Date::new(2026, 4, 4).unwrap());
        c.event(Event::Key(Key::Escape), 0);
        assert!(!sheet(&c).open && sheet(&c).focus == Field::Day);
        assert_eq!(sheet(&c).day, day(28));
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(sheet(&c).focus, Field::Calendar(Part::Grid));
        assert_eq!(sheet(&c).calendar.day, day(28));
        c.event(Event::Key(Key::Right), 0);
        c.event(Event::Key(Key::Right), 0);
        assert_eq!(sheet(&c).day, day(28));
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(sheet(&c).day, day(30));
        assert_eq!(sheet(&c).focus, Field::Day);
        c.event(Event::Tab { reverse: false }, 0);
        c.event(Event::Text("19:45".into()), 0);
        let r = c.event_layout().unwrap().rect(Field::Repeat(2)).unwrap();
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

    #[test]
    fn a_reader_fills_the_form_in_field_by_field() {
        use crate::accessibility::{Item, Snapshot};
        crate::language::sign_in(crate::language::Locale::Pl);
        let mut c = ChatScene::connected(680, 480, "S".into(), "Me".into(), vec!["general".into()]);
        super::super::events::editor_at(
            &mut c.tools,
            editor(None),
            warsaw(),
            Some(at("2026-11-26T15:30:00Z")),
        );
        let read = |c: &ChatScene| Snapshot::new(1., None, Some(c)).items;
        let find = |c: &ChatScene, name: &str| {
            let named = |i: &Item| i.node.label() == Some(name);
            read(c).into_iter().find(named).expect(name)
        };
        let press = |c: &mut ChatScene, name: &str| {
            assert!(find(c, name).focus(None, Some(c)), "{name}");
            c.event(Event::Key(Key::Enter), 0);
        };
        assert!(find(&c, web!("composer.event.name")).focused);
        c.event(Event::Text("Piknik".into()), 0);
        press(&mut c, "Gdzie indziej Adres albo link");
        // Both the choice and its field stand in what they are part of.
        let tree = read(&c);
        for name in [
            "Gdzie indziej Adres albo link",
            web!("composer.event.place"),
        ] {
            let mut all = tree.iter();
            let own = all.find(|i| i.node.label() == Some(name)).expect(name);
            let group = &tree[own.inside.unwrap()].node;
            assert_eq!(group.label(), Some("Gdzie"));
        }
        // Out of view, a button is there all the same.
        press(&mut c, "Co tydzień");
        assert!(find(&c, "Co tydzień").node.toggled() == Some(accesskit::Toggled::True));
        // The month is read alone, with the keyboard on the chosen day, and
        // a press on another takes it.
        press(&mut c, "Dzień: pt., 27 listopada");
        assert_eq!(read(&c)[0].node.label(), Some("Listopad 2026"));
        assert!(find(&c, "piątek, 27 listopada 2026").focused);
        press(&mut c, "sobota, 28 listopada 2026");
        assert!(find(&c, "Dzień: sob., 28 listopada").focused);
        // What is missing keeps the form from being saved.
        assert!(find(&c, web!("composer.event.create")).node.is_disabled());
    }
}
