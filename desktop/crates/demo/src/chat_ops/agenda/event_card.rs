//! One event's card over the room, and the list of the coming ones, as the
//! web draws them: a calendar leaf, the name, when and where, and one button
//! that says what pressing it does. What the card says is decided here from
//! the event, the time and what the client knows of its voice channel.
use super::*;
use crate::controls::{Button, Look, Place, State};
use stellarr_client::chat_ops::agenda::{
    Meeting,
    clock::{Date, TimeZone, Timestamp},
    events::{Page as Signups, Version},
};
use stellarr_ui::text::centred;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::chat_ops) enum Phase {
    Upcoming,
    Live,
    Ended,
    Cancelled,
}
/// Where it stands. With an end, the clock decides as the server does, even
/// before it says so; a voice event without one runs until the server ends it.
pub(in crate::chat_ops) fn phase(e: &Meeting, now: Timestamp) -> Phase {
    match e.state.as_str() {
        "cancelled" => return Phase::Cancelled,
        "ended" => return Phase::Ended,
        _ => {}
    }
    if e.ends_at
        .as_deref()
        .and_then(clock::parse)
        .is_some_and(|end| end <= now)
    {
        return Phase::Ended;
    }
    if e.state == "live" || clock::parse(&e.starts_at).is_some_and(|start| start <= now) {
        return Phase::Live;
    }
    Phase::Upcoming
}
/// What the rail's row says of the server's events: how many are coming,
/// whether one runs, and when the clock changes either next.
pub(crate) fn coming(events: &[Meeting], now: Timestamp) -> (usize, bool, Option<Timestamp>) {
    let (mut upcoming, mut live) = (0, false);
    let mut next: Option<Timestamp> = None;
    for e in events {
        match phase(e, now) {
            Phase::Upcoming => upcoming += 1,
            Phase::Live => live = true,
            _ => continue,
        }
        let times = [Some(e.starts_at.as_str()), e.ends_at.as_deref()];
        let ahead = times.into_iter().flatten().filter_map(clock::parse);
        next = ahead.filter(|at| *at > now).chain(next).min();
    }
    (upcoming, live, next)
}
fn full(e: &Meeting) -> bool {
    e.seats.is_some_and(|seats| e.signed_up >= u64::from(seats))
}
/// What the card's one button does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::chat_ops) enum Deed {
    SignUp,
    /// Signed up; pressing it signs out and frees the seat.
    SignedUp,
    JoinWaitlist,
    /// Waiting; pressing it leaves the waitlist.
    OnWaitlist,
    /// Running on a voice channel: anyone who may enter it can.
    Join(String),
    None,
}
pub(in crate::chat_ops) fn deed(e: &Meeting, now: Timestamp) -> Deed {
    match phase(e, now) {
        Phase::Ended | Phase::Cancelled => Deed::None,
        Phase::Live => e.place.channel_id.clone().map_or(Deed::None, Deed::Join),
        Phase::Upcoming => match e.mine.as_deref() {
            Some("signed") => Deed::SignedUp,
            Some("waiting") => Deed::OnWaitlist,
            _ if full(e) => Deed::JoinWaitlist,
            _ => Deed::SignUp,
        },
    }
}
fn signed(n: u64) -> String {
    language::counted(
        n,
        ["osoba zapisana", "osoby zapisane", "osób zapisanych"],
        ["person signed up", "people signed up"],
        ["Person angemeldet", "Personen angemeldet"],
    )
}
fn people(n: u64) -> String {
    language::counted(
        n,
        ["osoba", "osoby", "osób"],
        ["person", "people"],
        ["Person", "Personen"],
    )
}
fn on_channel(n: u64) -> String {
    language::counted(
        n,
        ["osoba na kanale", "osoby na kanale", "osób na kanale"],
        ["person in the channel", "people in the channel"],
        ["Person im Kanal", "Personen im Kanal"],
    )
}
/// Web `event.notJoined`: signed up, not on the running event's channel.
fn not_joined(n: u64) -> String {
    language::counted(
        n,
        [
            "zapisana osoba jeszcze nie dołączyła",
            "zapisane osoby jeszcze nie dołączyły",
            "zapisanych osób jeszcze nie dołączyło",
        ],
        [
            "person who signed up has not joined yet",
            "people who signed up have not joined yet",
        ],
        [
            "angemeldete Person ist noch nicht da",
            "angemeldete Personen sind noch nicht da",
        ],
    )
}
fn waiting(n: u64) -> String {
    language::counted(
        n,
        ["osoba czeka", "osoby czekają", "osób czeka"],
        ["person waiting", "people waiting"],
        ["Person wartet", "Personen warten"],
    )
}
/// The line beside the button: seats, the reader's place, or who is coming.
pub(in crate::chat_ops) fn status(e: &Meeting, now: Timestamp) -> String {
    let count = signed(e.signed_up);
    match phase(e, now) {
        Phase::Cancelled => String::new(),
        Phase::Ended | Phase::Live => count,
        Phase::Upcoming => match e.mine.as_deref() {
            Some("waiting") => e.my_position.map_or_else(
                || web!("event.waitingNoPosition").into(),
                |p| {
                    tr_fmt!(
                        "Jesteś {p}. w kolejce",
                        "You are number {p} in line",
                        "Du bist Nr. {p} auf der Warteliste"
                    )
                },
            ),
            Some("signed") => {
                let taken = e.seats.map_or(count, |seats| {
                    tr_fmt!(
                        "{} z {seats}",
                        "{} of {seats}",
                        "{} von {seats}",
                        e.signed_up
                    )
                });
                format!("{taken} · {}", web!("event.reminder"))
            }
            _ if full(e) && e.waiting == 0 => web!("event.full").into(),
            _ if full(e) => format!("{} · {}", web!("event.full"), waiting(e.waiting)),
            _ if e.signed_up == 0 => web!("event.nobodyYet").into(),
            _ => e.seats.map_or(count, |seats| {
                tr_fmt!(
                    "{} z {seats} miejsc zajętych",
                    "{} of {seats} seats taken",
                    "{} von {seats} Plätzen belegt",
                    e.signed_up
                )
            }),
        },
    }
}
/// "sobota, 28 listopada", "Saturday 28 November", "Samstag, 28. November".
fn long_day(day: Date) -> String {
    let i = clock::weekday(day);
    let date = clock::day_month(day, language::current());
    match language::current() {
        language::Locale::Pl => format!("{}, {date}", clock::PL_WEEKDAYS[i]),
        language::Locale::En => format!("{} {date}", clock::EN_WEEKDAYS[i]),
        language::Locale::De => format!("{}, {date}", clock::DE_WEEKDAYS[i]),
    }
}
/// The date on the calendar leaf: "SOB" over "28".
pub(in crate::chat_ops) fn leaf(at: &str, zone: &TimeZone) -> (String, String) {
    let Some(day) = clock::parse(at).map(|at| clock::wall(at, zone).date) else {
        return (String::new(), String::new());
    };
    let names = match language::current() {
        language::Locale::Pl => ["pon", "wt", "śr", "czw", "pt", "sob", "niedz"],
        language::Locale::En => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
        language::Locale::De => ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"],
    };
    (
        names[clock::weekday(day)].to_uppercase(),
        day.day().to_string(),
    )
}
fn repeat(e: &Meeting) -> Option<&'static str> {
    match e.repeat.as_str() {
        "weekly" => Some(web!("event.repeat.weekly")),
        "biweekly" => Some(web!("event.repeat.biweekly")),
        "monthly" => Some(web!("event.repeat.monthly")),
        _ => None,
    }
}
/// When it is, under its name, and while it runs, since when and how many
/// are on its channel.
pub(in crate::chat_ops) fn when(
    e: &Meeting,
    now: Timestamp,
    zone: &TimeZone,
    present: Option<u64>,
) -> String {
    let Some(start) = clock::parse(&e.starts_at) else {
        return String::new();
    };
    if phase(e, now) == Phase::Live {
        let since = e
            .live_since
            .as_deref()
            .and_then(clock::parse)
            .unwrap_or(start);
        let time = clock::clock_label(since, zone);
        let since = tr_fmt!("od {time}", "since {time}", "seit {time}");
        return present.map_or(since.clone(), |n| format!("{since} · {}", on_channel(n)));
    }
    let mut hours = clock::clock_label(start, zone);
    if let Some(end) = e.ends_at.as_deref().and_then(clock::parse) {
        hours = format!("{hours}–{}", clock::clock_label(end, zone));
    }
    let mut parts = vec![long_day(clock::wall(start, zone).date), hours];
    parts.extend(repeat(e).map(str::to_owned));
    parts.join(" · ")
}
/// A row in the list: "co tydzień · 20:00 · Gaming · 8 z 10 miejsc".
pub(in crate::chat_ops) fn list_line(e: &Meeting, zone: &TimeZone, place: &str) -> String {
    let count = e.seats.map_or_else(
        || people(e.signed_up),
        |seats| {
            tr_fmt!(
                "{} z {seats} miejsc",
                "{} of {seats} seats",
                "{} von {seats} Plätzen",
                e.signed_up
            )
        },
    );
    let time = clock::parse(&e.starts_at).map(|at| clock::clock_label(at, zone));
    [
        repeat(e).map(str::to_owned),
        time,
        Some(place.to_owned()),
        Some(count),
    ]
    .into_iter()
    .flatten()
    .filter(|p| !p.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}
/// A place in words that is a web address, as a link to follow.
fn place_link(e: &Meeting) -> Option<String> {
    let text = e.place.text.as_deref()?.trim();
    e.place
        .channel_id
        .is_none()
        .then(|| stellarr_client::chat_ops::safe_link(text))
        .flatten()
}
/// `text` cut to `limit` pixels with an ellipsis.
pub(super) fn elide(text: &str, size: u32, limit: u32) -> String {
    if width(text, size) <= limit {
        return text.into();
    }
    let room = limit.saturating_sub(width("…", size));
    let mut out = String::new();
    for c in text.chars() {
        out.push(c);
        if width(&out, size) > room {
            out.pop();
            break;
        }
    }
    format!("{}…", out.trim_end())
}

const CARD: u32 = 420;
const LIST: u32 = 340;
const LEAF: u32 = 52;
const MENU: u32 = 210;
const ROW: u32 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::chat_ops) enum Spot {
    More,
    Link,
    Act,
    Edit,
    Cancel,
    Back,
    Confirm,
    Close,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    Attend,
    Cancel,
    Edit,
}
/// Which sign-ups a list of who holds a seat answers for, as the web keys
/// its read: the event, its occurrence and how many signed up.
type Seats = (String, String, u64);
fn seats(e: &Meeting) -> Seats {
    (e.id.clone(), e.occurrence_id.clone(), e.signed_up)
}
/// One event's card on its own, over the room.
#[derive(Default)]
pub(in crate::chat_ops) struct Card {
    id: String,
    /// None while it is read, and after it could not be: then it is gone.
    pub event: Option<Meeting>,
    /// The sign-ups last asked who holds a seat, and who did, for a running
    /// voice event's count of those not on its channel yet.
    asked: Option<Seats>,
    seated: Option<(Seats, Vec<String>)>,
    menu: bool,
    confirm: bool,
    pending: Option<Pending>,
    pub focus: Option<Spot>,
    down: Option<Spot>,
    pub now: Option<Timestamp>,
    pub zone: Option<TimeZone>,
}
impl Card {
    fn loading(id: String) -> Self {
        Self {
            id,
            ..Self::default()
        }
    }
    fn now(&self) -> Timestamp {
        self.now.unwrap_or_else(Timestamp::now)
    }
    fn zone(&self) -> TimeZone {
        self.zone.clone().unwrap_or_else(clock::zone)
    }
}
enum Ink {
    Text(i32, i32, String, u32, Color),
    Fill(Rect, u32, Color),
    Line(Rect),
    Icon(&'static str, i32, i32, u32, Color),
    Face(String, i32, i32),
    Leaf(Rect, String, String, bool),
    Button(Spot, Rect, String, Style),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Primary,
    Secondary,
    Signed,
    Danger,
    Item(Color),
}
struct CardLayout {
    frame: Rect,
    /// The confirmation or the manage menu, drawn over the card.
    over: Option<Rect>,
    inks: Vec<Ink>,
    over_inks: Vec<Ink>,
    spots: Vec<(Spot, Rect)>,
}
impl CardLayout {
    fn hit(&self, x: i32, y: i32) -> Option<Spot> {
        self.spots
            .iter()
            .rev()
            .find(|(_, r)| r.contains(x, y))
            .map(|(s, _)| *s)
    }
    fn inside(&self, x: i32, y: i32) -> bool {
        self.over.unwrap_or(self.frame).contains(x, y)
    }
}
fn shift(inks: &mut [Ink], spots: &mut [(Spot, Rect)], dy: i32) {
    let mv = |r: &mut Rect| r.y += dy;
    for ink in inks {
        match ink {
            Ink::Text(_, y, ..) | Ink::Icon(_, _, y, ..) | Ink::Face(_, _, y) => *y += dy,
            Ink::Fill(r, ..) | Ink::Line(r) | Ink::Leaf(r, ..) | Ink::Button(_, r, ..) => mv(r),
        }
    }
    for (_, r) in spots {
        mv(r)
    }
}
fn button_width(label: &str, icon: bool) -> u32 {
    width(label, 13) + 28 + if icon { 21 } else { 0 }
}
impl ChatScene {
    fn event_card(&self) -> Option<&Card> {
        let t = &self.tools;
        t.is_open().then_some(())?;
        t.agenda.as_deref()?.card.as_deref()
    }
    fn event_card_mut(&mut self) -> Option<&mut Card> {
        self.tools.agenda.as_deref_mut()?.card.as_deref_mut()
    }
    /// Its creator and whoever manages events may change and cancel it.
    fn may_manage(&self, e: &Meeting) -> bool {
        e.created_by.as_deref() == Some(self.shell.me_id.as_str()) && !self.shell.me_id.is_empty()
            || self.suggestions.allowed("manageEvents")
            || self.suggestions.allowed("manageServer")
    }
    /// How many who hold a seat are not on a running voice event's channel,
    /// once the card has read who they are for the sign-ups it shows.
    fn signed_absent(&self, card: &Card, e: &Meeting) -> Option<u64> {
        let channel = e.place.channel_id.as_ref()?;
        if phase(e, card.now()) != Phase::Live {
            return None;
        }
        let (_, ids) = card.seated.as_ref().filter(|(k, _)| *k == seats(e))?;
        let present = self.voice.as_ref().and_then(|v| v.members.get(channel));
        let here = |id: &String| present.is_some_and(|m| m.iter().any(|p| p.user_id == *id));
        Some(ids.iter().filter(|id| !here(id)).count() as u64)
    }
    /// The event whose seats the card wants read: a running voice event
    /// whose sign-ups changed since it last asked. Read once per change, in
    /// the background, one page as the web reads it.
    pub(in crate::chat_ops) fn seats_wanted(&self) -> Option<Version> {
        let card = self.event_card()?;
        let e = card.event.as_ref()?;
        e.place.channel_id.as_ref()?;
        (phase(e, card.now()) == Phase::Live && card.asked.as_ref() != Some(&seats(e)))
            .then(|| e.version())
    }
    pub(in crate::chat_ops) fn seats_asked(&mut self) {
        if let Some(card) = self.event_card_mut()
            && let Some(e) = &card.event
        {
            card.asked = Some(seats(e))
        }
    }
    /// Who holds a seat, for the sign-ups the card asked about.
    pub(in crate::chat_ops) fn seats_read(&mut self, page: &Signups) {
        let Some(card) = self.event_card_mut() else {
            return;
        };
        let Some(asked) = card.asked.clone() else {
            return;
        };
        if page
            .event
            .as_ref()
            .is_some_and(|v| v.id == asked.0 && v.occurrence == asked.1)
        {
            let ids = page
                .people
                .iter()
                .filter(|p| p.state == "signed")
                .map(|p| p.user.id.clone())
                .collect();
            card.seated = Some((asked, ids));
        }
    }
    /// The voice channel's name and how many are on it, when the reader has it.
    fn voice_room(&self, id: &str) -> Option<(usize, String, u64)> {
        let v = self.voice.as_ref()?;
        let i = v.rooms.iter().position(|r| r.id == id)?;
        let present = v.members.get(id).map_or(0, |m| m.len() as u64);
        Some((i, v.rooms[i].name.clone(), present))
    }
    fn place_name(&self, e: &Meeting) -> String {
        match &e.place.channel_id {
            Some(id) => self.voice_room(id).map(|r| r.1).unwrap_or_default(),
            None => e.place.text.clone().unwrap_or_default(),
        }
    }
    fn event_card_layout(&self) -> Option<CardLayout> {
        let card = self.event_card()?;
        let t = &self.tools;
        let g = &self.geometry;
        let Some(e) = &card.event else {
            return Some(self.bare_card(t.busy));
        };
        let now = card.now();
        let zone = card.zone();
        let w = g.w.saturating_sub(32).min(CARD);
        let x = (g.w as i32 - w as i32) / 2;
        let phase = phase(e, now);
        let over = matches!(phase, Phase::Ended | Phase::Cancelled);
        let mut inks = vec![];
        let mut spots = vec![];
        let (weekday, day) = leaf(&e.starts_at, &zone);
        inks.push(Ink::Leaf(
            Rect::new(x + 16, 16, LEAF, LEAF),
            weekday,
            day,
            over,
        ));
        let manage = !over && self.may_manage(e);
        let more = Rect::new(x + w as i32 - 40, 12, 30, 30);
        if manage {
            spots.push((Spot::More, more));
        }
        let tx = x + 16 + LEAF as i32 + 14;
        let text_w = (w as i32 - (tx - x) - 16 - if manage { 34 } else { 0 }).max(40) as u32;
        let mut y = 16;
        let mut last = 0;
        for line in wrap(&e.name, 16, text_w) {
            inks.push(Ink::Text(tx, y + 1, line.into(), 16, INK));
            last = width(line, 16);
            y += 22;
        }
        let pill = match phase {
            Phase::Live => Some((web!("event.live"), true)),
            Phase::Ended => Some((web!("event.ended"), false)),
            Phase::Cancelled => Some((web!("event.cancelled"), false)),
            Phase::Upcoming => None,
        };
        if let Some((label, live)) = pill {
            let pw = width(label, 12) + 16 + if live { 12 } else { 0 };
            let (px, py) = if last + 8 + pw <= text_w && y > 16 {
                (tx + last as i32 + 8, y - 22)
            } else {
                y += 24;
                (tx, y - 24)
            };
            let r = Rect::new(px, py, pw, 22);
            let (bg, ink) = if live {
                (Color::rgba(61, 214, 140, 40), MINT)
            } else {
                (OVER, DIM)
            };
            inks.push(Ink::Fill(r, 6, bg));
            let mut lx = px + 8;
            if live {
                inks.push(Ink::Fill(Rect::new(lx, py + 8, 6, 6), 3, MINT));
                lx += 12;
            }
            inks.push(Ink::Text(lx, py + 3, label.into(), 12, ink));
        }
        y += 4;
        let place = e
            .place
            .channel_id
            .as_deref()
            .and_then(|id| self.voice_room(id));
        let present = (phase == Phase::Live)
            .then(|| place.as_ref().map(|p| p.2))
            .flatten();
        for line in wrap(&when(e, now, &zone, present), 13, text_w) {
            inks.push(Ink::Text(tx, y + 1, line.into(), 13, BODY));
            y += 19;
        }
        y += 4;
        let voice = e.place.channel_id.is_some();
        inks.push(Ink::Icon(
            if voice { "speaker" } else { "globe" },
            tx,
            y + 2,
            14,
            DIM,
        ));
        let link = place_link(e);
        let start = y;
        let name = self.place_name(e);
        let mut widest = 0;
        for line in wrap(&name, 13, text_w.saturating_sub(20).max(1)) {
            widest = widest.max(width(line, 13));
            let color = if link.is_some() { LILAC } else { BODY };
            inks.push(Ink::Text(tx + 20, y + 1, line.into(), 13, color));
            y += 19;
        }
        if name.is_empty() {
            y += 19;
        }
        if link.is_some() {
            spots.push((
                Spot::Link,
                Rect::new(tx + 18, start - 2, widest + 4, (y - start + 2) as u32),
            ));
        }
        y = y.max(16 + LEAF as i32) + 12;
        if let Some(about) = e.description.as_deref().filter(|d| !d.is_empty())
            && phase != Phase::Live
        {
            let lines: Vec<&str> = wrap(about, 13, w - 32).collect();
            for (i, line) in lines.iter().take(4).enumerate() {
                let line = if i == 3 && lines.len() > 4 {
                    elide(&format!("{line} …"), 13, w - 32)
                } else {
                    (*line).into()
                };
                inks.push(Ink::Text(x + 16, y + 2, line, 13, BODY));
                y += 20;
            }
            y += 8;
        }
        if phase != Phase::Cancelled {
            inks.push(Ink::Line(Rect::new(x, y, w, 1)));
            y += 1;
            let faces: Vec<&str> = e.faces.iter().take(3).map(|p| p.id.as_str()).collect();
            let faces_w = if faces.is_empty() {
                0
            } else {
                20 + (faces.len() as u32 - 1) * 14 + 10
            };
            let deed = deed(e, now);
            let button = match &deed {
                Deed::SignUp => Some((web!("event.signUp").to_owned(), Style::Primary)),
                Deed::SignedUp => Some((web!("event.signedUpButton").into(), Style::Signed)),
                Deed::JoinWaitlist => Some((web!("event.joinWaitlist").into(), Style::Secondary)),
                Deed::OnWaitlist => Some((web!("event.onWaitlist").into(), Style::Secondary)),
                Deed::Join(_) => place.as_ref().map(|p| {
                    let channel = &p.1;
                    (
                        tr_fmt!(
                            "Dołącz do {channel}",
                            "Join {channel}",
                            "{channel} beitreten"
                        ),
                        Style::Primary,
                    )
                }),
                Deed::None => None,
            };
            let bw = button
                .as_ref()
                .map_or(0, |(label, style)| {
                    button_width(label, *style == Style::Signed)
                })
                .min(w - 28);
            let mut status_w =
                w as i32 - 28 - faces_w as i32 - if bw > 0 { bw as i32 + 10 } else { 0 };
            let own_row = bw > 0 && status_w < 90;
            if own_row {
                status_w = w as i32 - 28 - faces_w as i32;
            }
            let said = match self.signed_absent(card, e) {
                Some(n) if n > 0 => not_joined(n),
                _ => status(e, now),
            };
            let lines: Vec<String> = wrap(&said, 13, status_w.max(40) as u32)
                .map(str::to_owned)
                .collect();
            let text_h = lines.len() as i32 * 19;
            let row_h = text_h.max(if own_row { 20 } else { 34 }).max(20);
            let foot = (row_h + 20).max(55);
            let mid = y + foot / 2;
            for (i, id) in faces.iter().enumerate() {
                inks.push(Ink::Face((*id).into(), x + 16 + i as i32 * 14, mid - 10));
            }
            let mut ly = mid - text_h / 2;
            for line in lines {
                inks.push(Ink::Text(x + 16 + faces_w as i32, ly + 1, line, 13, BODY));
                ly += 19;
            }
            y += foot;
            if let Some((label, style)) = button {
                let r = if own_row {
                    let r = Rect::new(x + w as i32 - 12 - bw as i32, y, bw, 34);
                    y += 44;
                    r
                } else {
                    Rect::new(x + w as i32 - 12 - bw as i32, mid - 17, bw, 34)
                };
                spots.push((Spot::Act, r));
                inks.push(Ink::Button(Spot::Act, r, label, style));
            }
        }
        let problem = if card.confirm || t.busy {
            ""
        } else {
            t.error.as_str()
        };
        let mut said = false;
        for line in wrap(problem, 12, w - 32).filter(|l| !l.is_empty()) {
            said = true;
            inks.push(Ink::Text(x + 16, y + 2, line.into(), 12, RED));
            y += 18;
        }
        if said {
            y += 10;
        }
        let h = y as u32;
        let top = ((g.h as i32 - h as i32) / 2).max(24);
        shift(&mut inks, &mut spots, top);
        let frame = Rect::new(x, top, w, h);
        let mut over_inks = vec![];
        let mut over_rect = None;
        if card.confirm {
            let (r, mut ink, mut s) = self.confirm_layout(t.busy);
            spots.clear();
            spots.append(&mut s);
            over_inks.append(&mut ink);
            over_rect = Some(r);
        } else if card.menu && manage {
            let more = Rect::new(more.x, more.y + top, more.width, more.height);
            let mw = MENU.min(g.w - 24);
            let r = Rect::new(
                (more.x + more.width as i32 - mw as i32).max(12),
                more.y + more.height as i32 + 4,
                mw,
                4 + 2 * 34 + 4,
            );
            let items = [
                (Spot::Edit, "edit", web!("event.edit"), INK),
                (Spot::Cancel, "trash", web!("event.cancel"), RED),
            ];
            for (i, (spot, icon, label, color)) in items.into_iter().enumerate() {
                let item = Rect::new(r.x + 4, r.y + 4 + i as i32 * 34, r.width - 8, 34);
                over_inks.push(Ink::Button(spot, item, label.into(), Style::Item(color)));
                over_inks.push(Ink::Icon(icon, item.x + 10, item.y + 9, 16, color));
                spots.push((spot, item));
            }
            over_rect = Some(r);
            // The menu sits over the card; only it and its button answer.
            spots.retain(|(s, _)| matches!(s, Spot::Edit | Spot::Cancel | Spot::More));
        }
        Some(CardLayout {
            frame,
            over: over_rect,
            inks,
            over_inks,
            spots,
        })
    }
    /// The card while it is read, and once it could not be: gone.
    fn bare_card(&self, loading: bool) -> CardLayout {
        let g = &self.geometry;
        let w = g.w.saturating_sub(32).min(400);
        let x = (g.w as i32 - w as i32) / 2;
        let mut inks = vec![];
        let mut spots = vec![];
        let mut y = 22;
        if loading {
            inks.push(Ink::Text(
                x + 24,
                y + 1,
                web!("common.loading").into(),
                14,
                DIM,
            ));
            y += 20 + 22;
        } else {
            for line in wrap(web!("event.goneTitle"), 16, w - 48) {
                inks.push(Ink::Text(x + 24, y + 2, line.into(), 16, INK));
                y += 24;
            }
            y += 6;
            for line in wrap(web!("event.goneBody"), 14, w - 48) {
                inks.push(Ink::Text(x + 24, y + 1, line.into(), 14, BODY));
                y += 21;
            }
            y += 12;
            let label = web!("common.close");
            let r = Rect::new(x + 24, y, button_width(label, false), 34);
            spots.push((Spot::Close, r));
            inks.push(Ink::Button(Spot::Close, r, label.into(), Style::Secondary));
            y += 34 + 22;
        }
        let top = ((g.h as i32 - y) / 2).max(24);
        shift(&mut inks, &mut spots, top);
        CardLayout {
            frame: Rect::new(x, top, w, y as u32),
            over: None,
            inks,
            over_inks: vec![],
            spots,
        }
    }
    /// "Odwołać wydarzenie?" over the card, as the web's confirmation.
    fn confirm_layout(&self, busy: bool) -> (Rect, Vec<Ink>, Vec<(Spot, Rect)>) {
        let g = &self.geometry;
        let t = &self.tools;
        let w = g.w.saturating_sub(32).min(400);
        let x = (g.w as i32 - w as i32) / 2;
        let mut inks = vec![];
        let mut spots = vec![];
        let mut y = 22;
        for line in wrap(web!("event.cancelTitle"), 16, w - 48) {
            inks.push(Ink::Text(x + 24, y + 2, line.into(), 16, INK));
            y += 24;
        }
        y += 4;
        for line in wrap(web!("event.cancelDescription"), 14, w - 48) {
            inks.push(Ink::Text(x + 24, y + 1, line.into(), 14, BODY));
            y += 21;
        }
        if !busy {
            for line in wrap(&t.error, 12, w - 48).filter(|l| !l.is_empty()) {
                inks.push(Ink::Text(x + 24, y + 5, line.into(), 12, RED));
                y += 18;
            }
        }
        y += 16;
        let confirm = if busy {
            web!("event.cancelling")
        } else {
            web!("event.cancel")
        };
        let back = web!("common.cancel");
        let cw = Place::Dialog.width(&Button::new(Look::Destroy, confirm));
        let bw = button_width(back, false);
        let c = Rect::new(x + w as i32 - 24 - cw as i32, y, cw, 34);
        let b = Rect::new(c.x - 8 - bw as i32, y, bw, 34);
        inks.push(Ink::Button(Spot::Back, b, back.into(), Style::Secondary));
        inks.push(Ink::Button(Spot::Confirm, c, confirm.into(), Style::Danger));
        spots.push((Spot::Back, b));
        spots.push((Spot::Confirm, c));
        y += 34 + 22;
        let top = ((g.h as i32 - y) / 2).max(24);
        shift(&mut inks, &mut spots, top);
        (Rect::new(x, top, w, y as u32), inks, spots)
    }
    fn paint_inks(&self, s: &mut Surface, inks: &[Ink], focus: Option<Spot>, busy: bool) {
        for ink in inks {
            match ink {
                Ink::Text(x, y, text, size, color) => draw(s, *x, *y, text, *size, *color),
                Ink::Fill(r, radius, color) => s.rounded(*r, *radius, *color),
                Ink::Line(r) => s.fill(*r, LINE),
                Ink::Icon(name, x, y, size, color) => {
                    stellarr_ui::icons::draw(s, name, *x, *y, *size, *color)
                }
                Ink::Face(id, x, y) => {
                    s.rounded(Rect::new(x - 2, y - 2, 24, 24), 12, PANEL);
                    crate::view::avatar(self, s, *x, *y, 20, id, None)
                }
                Ink::Leaf(r, weekday, day, over) => {
                    s.rounded(*r, 10, if *over { LINE } else { BRAND });
                    let band = r.height.min(18);
                    s.with_clip(
                        Rect::new(r.x, r.y + band as i32, r.width, r.height - band),
                        |s| s.rounded(*r, 10, FIELD),
                    );
                    s.border(*r, 10, 1, LINE);
                    // The atlas's smallest and largest fitting sizes.
                    let small = 12;
                    let wx = r.x + (r.width.saturating_sub(width(weekday, small)) / 2) as i32;
                    draw(s, wx, r.y + 1, weekday, small, ON_BRAND);
                    let big = if r.width < LEAF { 16 } else { 20 };
                    let dx = r.x + (r.width.saturating_sub(width(day, big)) / 2) as i32;
                    let body = r.height - band;
                    let dy = r.y + band as i32 + (body.saturating_sub(big + 4) / 2) as i32;
                    draw(s, dx, dy, day, big, INK);
                }
                Ink::Button(spot, r, label, style) => {
                    let focused = focus == Some(*spot);
                    let (bg, color) = match style {
                        Style::Primary => (BRAND, ON_BRAND),
                        Style::Secondary => (OVER, INK),
                        Style::Signed => (Color::rgba(61, 214, 140, 40), MINT),
                        Style::Danger => {
                            let state = State {
                                hot: self.pointer.is_some_and(|(x, y)| r.contains(x, y)),
                                focus: self.keyed(focused),
                                off: busy,
                                down: false,
                            };
                            let kit = self.kit(Place::Dialog, PANEL);
                            kit.button(s, *r, &Button::new(Look::Destroy, label), state);
                            continue;
                        }
                        Style::Item(c) => (if focused { OVER } else { FIELD }, *c),
                    };
                    let color = if busy && !matches!(style, Style::Item(_)) {
                        DIM
                    } else {
                        color
                    };
                    s.rounded(*r, 8, bg);
                    if *style == Style::Secondary {
                        s.border(*r, 8, 1, LINE)
                    }
                    if focused {
                        s.border(*r, 8, 1, LILAC)
                    }
                    let lx = match style {
                        Style::Item(_) => r.x + 34,
                        Style::Signed => {
                            stellarr_ui::icons::draw(s, "check", r.x + 14, r.y + 9, 15, color);
                            r.x + 35
                        }
                        _ => r.x + 14,
                    };
                    // The card's own button is 13.5 px, whose baseline is a
                    // pixel over the one of 13.
                    let ty = r.y + centred(13, r.height) - i32::from(*spot == Spot::Act);
                    s.with_clip(*r, |s| draw(s, lx, ty, label, 13, color));
                }
            }
        }
    }
    pub(in crate::chat_ops) fn draw_event_card(&self, s: &mut Surface) -> bool {
        let Some(l) = self.event_card_layout() else {
            return false;
        };
        let card = self.event_card().unwrap();
        let busy = self.tools.busy;
        let g = &self.geometry;
        s.fill(Rect::new(0, 0, g.w, g.h), Color::rgba(0, 0, 0, 150));
        let f = l.frame;
        let live = card
            .event
            .as_ref()
            .is_some_and(|e| phase(e, card.now()) == Phase::Live);
        s.rounded(f, 12, PANEL);
        s.border(
            f,
            12,
            1,
            if live {
                Color::rgba(61, 214, 140, 110)
            } else {
                LINE
            },
        );
        let attending = busy && card.pending == Some(Pending::Attend);
        self.paint_inks(
            s,
            &l.inks,
            if card.confirm { None } else { card.focus },
            attending,
        );
        if l.spots.iter().any(|(spot, _)| *spot == Spot::More) {
            let r = l
                .spots
                .iter()
                .find(|(spot, _)| *spot == Spot::More)
                .unwrap()
                .1;
            if card.focus == Some(Spot::More) || card.menu {
                s.rounded(r, 7, OVER);
                if card.focus == Some(Spot::More) {
                    s.border(r, 7, 1, LILAC)
                }
            }
            stellarr_ui::icons::draw(s, "dots", r.x + 7, r.y + 7, 16, DIM);
        }
        if card.focus == Some(Spot::Link)
            && let Some((_, r)) = l.spots.iter().find(|(spot, _)| *spot == Spot::Link)
        {
            s.border(*r, 4, 1, LILAC)
        }
        if let Some(r) = l.over {
            if card.confirm {
                s.fill(Rect::new(0, 0, g.w, g.h), Color::rgba(0, 0, 0, 110));
                s.rounded(r, 14, PANEL);
                s.border(r, 14, 1, LINE);
                self.paint_inks(s, &l.over_inks, card.focus, busy);
            } else {
                s.rounded(r, 8, FIELD);
                s.border(r, 8, 1, LINE);
                self.paint_inks(s, &l.over_inks, card.focus, false);
            }
        }
        true
    }
    /// Keyboard order: what the open layer offers, top to bottom.
    fn event_card_spots(&self) -> Vec<Spot> {
        self.event_card_layout().map_or(vec![], |l| {
            let mut spots: Vec<Spot> = l.spots.iter().map(|(s, _)| *s).collect();
            if self.event_card().is_some_and(|c| c.menu) {
                spots.retain(|s| matches!(s, Spot::Edit | Spot::Cancel));
            }
            spots.dedup();
            spots
        })
    }
    fn event_card_run(&mut self, op: Calendar, pending: Pending) {
        if let Some(card) = self.event_card_mut() {
            card.pending = Some(pending)
        }
        self.tools.page = None;
        self.tools.busy = true;
        self.tools.error.clear();
        self.action = Some(Action::Chat(self.active, Op::Agenda(Request::Calendar(op))));
    }
    fn attend(&mut self, e: &Meeting, join: bool) {
        self.tools.page = None;
        if let Some(card) = self.event_card_mut() {
            card.pending = Some(Pending::Attend)
        }
        self.tools.busy = true;
        self.tools.error.clear();
        let op = Request::Attend(e.id.clone(), e.occurrence_id.clone(), join);
        self.action = Some(Action::Chat(self.active, Op::Agenda(op)));
    }
    fn press_event_card(&mut self, spot: Spot) {
        let Some(card) = self.event_card() else {
            return;
        };
        let event = card.event.clone();
        let now = card.now();
        let busy = self.tools.busy;
        if busy && !matches!(spot, Spot::Back | Spot::Close) {
            return;
        }
        match spot {
            Spot::Close => self.tools = Tools::default(),
            Spot::More => {
                let card = self.event_card_mut().unwrap();
                card.menu = !card.menu;
                card.focus = Some(if card.menu { Spot::Edit } else { Spot::More });
            }
            Spot::Link => {
                if let Some(url) = event.as_ref().and_then(place_link) {
                    self.action = Some(Action::OpenWeb(url))
                }
            }
            Spot::Edit => {
                if let Some(e) = event {
                    let card = self.event_card_mut().unwrap();
                    card.menu = false;
                    self.event_card_run(Calendar::Edit(Some(e.version())), Pending::Edit)
                }
            }
            Spot::Cancel => {
                let card = self.event_card_mut().unwrap();
                card.menu = false;
                card.confirm = true;
                card.focus = Some(Spot::Back);
                self.tools.error.clear();
            }
            Spot::Back => {
                if busy {
                    return;
                }
                let card = self.event_card_mut().unwrap();
                card.confirm = false;
                card.focus = Some(Spot::More);
                self.tools.error.clear();
            }
            Spot::Confirm => {
                if let Some(e) = event {
                    self.event_card_run(Calendar::Cancel(e.version()), Pending::Cancel)
                }
            }
            Spot::Act => {
                let Some(e) = event else { return };
                match deed(&e, now) {
                    Deed::SignUp | Deed::JoinWaitlist => self.attend(&e, true),
                    Deed::SignedUp | Deed::OnWaitlist => self.attend(&e, false),
                    Deed::Join(id) => {
                        if let Some((i, ..)) = self.voice_room(&id)
                            && let Some(voice) = &mut self.voice
                        {
                            if voice.current != Some(i) {
                                voice.select(Some(i));
                            }
                            self.tools = Tools::default();
                            self.notice("");
                        }
                    }
                    Deed::None => {}
                }
            }
        }
    }
    /// Keys and pointer for the open card.
    pub(in crate::chat_ops) fn event_card_event(&mut self, e: &Event) -> bool {
        let Some(layout) = self.event_card_layout() else {
            return false;
        };
        let pointer = self.pointer;
        let spots = self.event_card_spots();
        let busy = self.tools.busy;
        let card = self.event_card_mut().unwrap();
        let focus = card.focus;
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => {
                card.down = None;
                self.pointer = None;
            }
            Event::Down => {
                let hit = pointer.and_then(|(x, y)| layout.hit(x, y));
                if pointer.is_none_or(|(x, y)| !layout.inside(x, y)) && hit.is_none() {
                    // Outside the open layer: it closes, and the card last.
                    if card.confirm {
                        if !busy {
                            card.confirm = false;
                            card.focus = Some(Spot::More);
                        }
                    } else if card.menu {
                        card.menu = false;
                    } else {
                        self.tools = Tools::default();
                    }
                    return true;
                }
                card.down = hit;
            }
            Event::Up => {
                let hit = pointer.and_then(|(x, y)| layout.hit(x, y));
                if let Some(spot) = card.down.take().filter(|d| Some(*d) == hit) {
                    card.focus = Some(spot);
                    self.press_event_card(spot)
                }
            }
            Event::Tab { .. } | Event::Key(Key::Up | Key::Down) if !spots.is_empty() => {
                let back = matches!(e, Event::Tab { reverse: true } | Event::Key(Key::Up));
                let at = focus.and_then(|f| spots.iter().position(|s| *s == f));
                let n = spots.len();
                let next = match (at, back) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(a), false) => (a + 1) % n,
                    (Some(a), true) => (a + n - 1) % n,
                };
                card.focus = Some(spots[next]);
            }
            Event::Key(Key::Enter | Key::Submit) => {
                if let Some(spot) = focus.filter(|f| spots.contains(f)) {
                    self.press_event_card(spot)
                }
            }
            Event::Text(v) if v == " " => {
                if let Some(spot) = focus.filter(|f| spots.contains(f)) {
                    self.press_event_card(spot)
                }
            }
            Event::Key(Key::Escape) => {
                if card.confirm {
                    if !busy {
                        card.confirm = false;
                        card.focus = Some(Spot::More);
                    }
                } else if card.menu {
                    card.menu = false;
                    card.focus = Some(Spot::More);
                } else {
                    self.tools = Tools::default()
                }
            }
            _ => {}
        }
        true
    }
    /// The card's own replies: a cancelled event stays on screen as such.
    /// Returns the view when the card is not what asked for it.
    pub(in crate::chat_ops) fn event_card_result(&mut self, view: View) -> Option<View> {
        let Some(card) = self.event_card_mut() else {
            return Some(view);
        };
        match view {
            View::Changed(_, Request::Events) if card.pending == Some(Pending::Cancel) => {
                card.pending = None;
                card.confirm = false;
                card.menu = false;
                card.focus = None;
                if let Some(e) = &mut card.event {
                    e.state = "cancelled".into();
                }
                None
            }
            view => Some(view),
        }
    }
    /// The one way into an event's card: it opens at once and fills when
    /// the event arrives, or says it is gone.
    pub fn open_event(&mut self, id: String) {
        let op = Op::Agenda(Request::Calendar(Calendar::Get(id.clone())));
        self.tools.show(web!("event.tag"), "", vec![run("", op)]);
        self.choose(0);
        self.tools.agenda = Some(Box::new(Sheet::card(Card::loading(id))));
    }
    /// Opens the list of coming events: under `anchor` when a row in the
    /// rail asks for it, else at the corner of the room.
    pub fn open_events(&mut self, anchor: Option<(i32, i32)>) {
        self.tools.show(
            web!("event.list"),
            "",
            vec![local("", super::Step::Events(anchor))],
        );
        self.choose(0);
    }
    /// An event on another server opens once the app is there: the app takes
    /// this after asking to switch, and opens the card when it arrives.
    pub fn take_event_after_switch(&mut self) -> Option<(usize, String)> {
        self.tools.after_switch.take()
    }
    /// Opens an event from a notice: here at once, or after switching to its
    /// server, as the web does.
    pub(in crate::chat_ops) fn open_event_on(&mut self, server: Option<usize>, id: String) {
        match server.filter(|i| *i != self.shell.server) {
            Some(i) => {
                self.tools = Tools::default();
                self.tools.after_switch = Some((i, id));
                self.action = Some(Action::Server(i));
            }
            None => self.open_event(id),
        }
    }
    fn open_card_with(&mut self, e: Meeting) {
        let id = e.id.clone();
        show_event(&mut self.tools, e);
        self.tools.watch = Some(stellarr_client::live::Target::Meeting(id));
    }
}
/// Shows an event in its card, keeping what the card holds open. A reply to
/// the event sheet's save closes it, as the web's window closes.
pub(super) fn show_event(t: &mut Tools, e: Meeting) {
    if t.agenda.as_ref().is_some_and(|s| s.event.is_some()) {
        *t = Tools::default();
        return;
    }
    let mut card = t
        .agenda
        .take()
        .and_then(|s| s.card)
        .map(|b| *b)
        .filter(|c| c.id == e.id)
        .unwrap_or_else(|| Card::loading(e.id.clone()));
    if card.pending != Some(Pending::Cancel) {
        card.pending = None;
    }
    card.event = Some(e);
    let error = std::mem::take(&mut t.error);
    t.show(web!("event.tag"), "", vec![]);
    t.error = error;
    t.agenda = Some(Box::new(Sheet::card(card)));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::chat_ops) enum Item {
    New,
    Row(usize),
}
/// The coming and running events, soonest first, beside where it was opened.
#[derive(Default)]
pub(in crate::chat_ops) struct List {
    pub rows: Vec<Meeting>,
    loading: bool,
    pub focus: Option<Item>,
    down: Option<Item>,
    scroll: u32,
    /// Where it was opened from: its left edge and top.
    anchor: Option<(i32, i32)>,
    pub now: Option<Timestamp>,
    pub zone: Option<TimeZone>,
}
impl List {
    fn now(&self) -> Timestamp {
        self.now.unwrap_or_else(Timestamp::now)
    }
    /// Ended and cancelled ones leave the list.
    fn shown(&self) -> Vec<usize> {
        let now = self.now();
        let mut shown: Vec<usize> = (0..self.rows.len())
            .filter(|i| matches!(phase(&self.rows[*i], now), Phase::Upcoming | Phase::Live))
            .collect();
        shown.sort_by_key(|i| clock::parse(&self.rows[*i].starts_at));
        shown
    }
}
struct ListLayout {
    frame: Rect,
    body: Rect,
    new: Option<Rect>,
    rows: Vec<(usize, Rect)>,
    empty: Option<Rect>,
    limit: u32,
}
impl ListLayout {
    fn hit(&self, x: i32, y: i32) -> Option<Item> {
        if self.new.is_some_and(|r| r.contains(x, y)) {
            return Some(Item::New);
        }
        if !self.body.contains(x, y) {
            return None;
        }
        self.rows
            .iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|(i, _)| Item::Row(*i))
    }
}
impl ChatScene {
    fn events_list(&self) -> Option<&List> {
        let t = &self.tools;
        t.is_open().then_some(())?;
        t.agenda.as_deref()?.list.as_deref()
    }
    fn events_list_mut(&mut self) -> Option<&mut List> {
        self.tools.agenda.as_deref_mut()?.list.as_deref_mut()
    }
    fn events_list_items(&self) -> Vec<Item> {
        let Some(list) = self.events_list() else {
            return vec![];
        };
        let mut items = vec![];
        if self.suggestions.allowed("createEvents") {
            items.push(Item::New)
        }
        items.extend(list.shown().into_iter().map(Item::Row));
        items
    }
    fn events_list_layout(&self) -> Option<ListLayout> {
        let list = self.events_list()?;
        let g = &self.geometry;
        let narrow = g.w < 768;
        let w = g.w.saturating_sub(24).min(LIST);
        let shown = list.shown();
        let content = if list.loading {
            2 * ROW
        } else if shown.is_empty() {
            40
        } else {
            shown.len() as u32 * ROW
        };
        let head = 6 + 46;
        let (x, top, max_h) = if narrow {
            let max_h = 520.min(g.h.saturating_sub(120)).max(160);
            let h = (head + content + 6).min(max_h);
            (12, g.h as i32 - 12 - h as i32, max_h)
        } else {
            let (ax, ay) = list.anchor.unwrap_or((crate::SIDE + 8, crate::TOP + 6));
            let x = ax.min(g.w as i32 - w as i32 - 12).max(12);
            let top = ay.min(g.h as i32 - 280 - 12).max(12);
            (x, top, 520.min((g.h as i32 - top - 12).max(160) as u32))
        };
        let w = if narrow { g.w.saturating_sub(24) } else { w };
        let body_h = content.min(max_h.saturating_sub(head + 6));
        let frame = Rect::new(x, top, w, head + body_h + 6);
        let body = Rect::new(x + 6, top + head as i32, w - 12, body_h);
        let limit = content.saturating_sub(body_h);
        let new = self.suggestions.allowed("createEvents").then(|| {
            let label = web!("event.new");
            let bw = width(label, 13) + 40;
            Rect::new(x + w as i32 - 6 - 6 - bw as i32, top + 6 + 8, bw, 30)
        });
        let dy = body.y - list.scroll.min(limit) as i32;
        let rows = if list.loading {
            vec![]
        } else {
            shown
                .iter()
                .enumerate()
                .map(|(n, i)| {
                    (
                        *i,
                        Rect::new(body.x, dy + n as i32 * ROW as i32, body.width, ROW),
                    )
                })
                .collect()
        };
        let empty = (!list.loading && shown.is_empty()).then_some(body);
        Some(ListLayout {
            frame,
            body,
            new,
            rows,
            empty,
            limit,
        })
    }
    pub(in crate::chat_ops) fn draw_events_list(&self, s: &mut Surface) -> bool {
        let Some(l) = self.events_list_layout() else {
            return false;
        };
        let list = self.events_list().unwrap();
        let zone = list.zone.clone().unwrap_or_else(clock::zone);
        let now = list.now();
        let f = l.frame;
        s.rounded(f, 12, PANEL);
        s.border(f, 12, 1, LINE);
        draw(
            s,
            f.x + 16,
            f.y + 14 + centred(15, 30),
            web!("event.list"),
            15,
            INK,
        );
        if let Some(r) = l.new {
            let focused = list.focus == Some(Item::New);
            if focused {
                s.rounded(r, 7, OVER);
                s.border(r, 7, 1, LILAC);
            }
            stellarr_ui::icons::draw(s, "plus", r.x + 10, r.y + 8, 14, DIM);
            let y = r.y + centred(13, r.height);
            draw(s, r.x + 30, y, web!("event.new"), 13, BODY);
        }
        s.with_clip(l.body, |s| {
            if list.loading {
                for i in 0..2 {
                    let y = l.body.y + i * ROW as i32 + 10;
                    s.rounded(Rect::new(l.body.x + 10, y, 42, 44), 9, OVER);
                    s.rounded(Rect::new(l.body.x + 64, y + 8, 140, 8), 4, OVER);
                    s.rounded(Rect::new(l.body.x + 64, y + 26, 200, 7), 3, OVER);
                }
            }
            if let Some(r) = l.empty {
                draw(s, r.x + 10, r.y + 8, web!("event.listEmpty"), 13, DIM);
            }
            for (i, r) in &l.rows {
                let e = &list.rows[*i];
                let focused = list.focus == Some(Item::Row(*i));
                let hovered = self.pointer.is_some_and(|(x, y)| r.contains(x, y));
                if focused || hovered {
                    s.rounded(*r, 9, OVER);
                }
                if focused {
                    s.border(*r, 9, 1, LILAC);
                }
                let (weekday, day) = leaf(&e.starts_at, &zone);
                self.paint_inks(
                    s,
                    &[Ink::Leaf(
                        Rect::new(r.x + 10, r.y + 10, 42, 44),
                        weekday,
                        day,
                        false,
                    )],
                    None,
                    false,
                );
                let mark = if phase(e, now) == Phase::Live {
                    Some(web!("event.live"))
                } else {
                    match e.mine.as_deref() {
                        Some("signed") => Some(web!("event.signedUpButton")),
                        Some("waiting") => Some(web!("event.onWaitlist")),
                        _ => None,
                    }
                };
                let mark_w = mark.map_or(0, |m| width(m, 12) + 12);
                if let Some(m) = mark {
                    let mx = r.x + r.width as i32 - 10 - width(m, 12) as i32;
                    draw(s, mx, r.y + 24, m, 12, MINT);
                }
                let tw = r.width.saturating_sub(64 + 10 + mark_w);
                draw(s, r.x + 64, r.y + 12, &elide(&e.name, 14, tw), 14, INK);
                let line = list_line(e, &zone, &self.place_name(e));
                draw(s, r.x + 64, r.y + 37, &elide(&line, 12, tw), 12, DIM);
            }
        });
        true
    }
    fn press_events_list(&mut self, item: Item) {
        if self.tools.busy {
            return;
        }
        match item {
            Item::New => {
                self.tools.page = None;
                self.tools.busy = true;
                self.tools.error.clear();
                let op = Request::Calendar(Calendar::Edit(None));
                self.action = Some(Action::Chat(self.active, Op::Agenda(op)));
            }
            Item::Row(i) => {
                if let Some(e) = self.events_list().and_then(|l| l.rows.get(i)).cloned() {
                    self.open_card_with(e)
                }
            }
        }
    }
    pub(in crate::chat_ops) fn events_list_event(&mut self, e: &Event) -> bool {
        let Some(layout) = self.events_list_layout() else {
            return false;
        };
        let pointer = self.pointer;
        let items = self.events_list_items();
        let list = self.events_list_mut().unwrap();
        let focus = list.focus;
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => {
                list.down = None;
                self.pointer = None;
            }
            Event::Down => {
                // A press outside the list closes it, as the web's popover.
                if pointer.is_none_or(|(x, y)| !layout.frame.contains(x, y)) {
                    self.tools = Tools::default();
                    return false;
                }
                list.down = pointer.and_then(|(x, y)| layout.hit(x, y));
            }
            Event::Up => {
                let hit = pointer.and_then(|(x, y)| layout.hit(x, y));
                if let Some(item) = list.down.take().filter(|d| Some(*d) == hit) {
                    list.focus = Some(item);
                    self.press_events_list(item)
                }
            }
            Event::Scroll(d) => {
                list.scroll = list
                    .scroll
                    .min(layout.limit)
                    .saturating_add_signed((*d).clamp(-240, 240) as i32)
                    .min(layout.limit)
            }
            Event::Tab { .. } | Event::Key(Key::Up | Key::Down) if !items.is_empty() => {
                let back = matches!(e, Event::Tab { reverse: true } | Event::Key(Key::Up));
                let at = focus.and_then(|f| items.iter().position(|s| *s == f));
                let n = items.len();
                let next = match (at, back) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(a), false) => (a + 1) % n,
                    (Some(a), true) => (a + n - 1) % n,
                };
                list.focus = Some(items[next]);
                if let Item::Row(i) = items[next]
                    && let Some((_, r)) = layout.rows.iter().find(|(j, _)| *j == i)
                {
                    let top = r.y - layout.body.y;
                    let bottom = top + r.height as i32 - layout.body.height as i32;
                    let delta = if top < 0 { top } else { bottom.max(0) };
                    list.scroll = list
                        .scroll
                        .min(layout.limit)
                        .saturating_add_signed(delta)
                        .min(layout.limit);
                }
            }
            Event::Key(Key::Enter | Key::Submit) => {
                if let Some(item) = focus {
                    self.press_events_list(item)
                }
            }
            Event::Text(v) if v == " " => {
                if let Some(item) = focus {
                    self.press_events_list(item)
                }
            }
            Event::Key(Key::Escape) => self.tools = Tools::default(),
            _ => {}
        }
        true
    }
}
/// The list, open while its events are read. `anchor` is the left edge and
/// top of the row it opens beside, or None for its place beside the channels.
pub(super) fn loading_list(t: &mut Tools, anchor: Option<(i32, i32)>) {
    t.show(web!("event.list"), "", vec![]);
    t.agenda = Some(Box::new(Sheet::list(List {
        loading: true,
        anchor,
        ..List::default()
    })));
}
/// Shows the events in the list, keeping its place, focus and scroll.
pub(super) fn show_list(t: &mut Tools, rows: Vec<Meeting>) {
    let mut list = t
        .agenda
        .take()
        .and_then(|s| s.list)
        .map(|b| *b)
        .unwrap_or_default();
    // Focus follows its event, wherever the new rows put it.
    let focused = match list.focus {
        Some(Item::Row(i)) => list.rows.get(i).map(|e| e.id.clone()),
        _ => None,
    };
    list.rows = rows;
    list.loading = false;
    if let Some(id) = focused {
        list.focus = list.rows.iter().position(|e| e.id == id).map(Item::Row)
    }
    let error = std::mem::take(&mut t.error);
    t.show(web!("event.list"), "", vec![]);
    t.error = error;
    t.agenda = Some(Box::new(Sheet::list(list)));
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::language::{Locale, sign_in};
    use stellarr_client::chat_ops::agenda::{Place, events::Person};
    pub(crate) fn meeting(id: &str, starts: &str, ends: Option<&str>) -> Meeting {
        Meeting {
            revision: 1,
            time_zone: "Europe/Warsaw".into(),
            repeat: "none".into(),
            seats: None,
            announce_message_id: None,
            my_position: None,
            id: id.into(),
            server_id: "s1".into(),
            occurrence_id: format!("{id}-o"),
            name: format!("Event {id}"),
            description: None,
            place: Place {
                channel_id: None,
                text: Some("Park".into()),
            },
            starts_at: starts.into(),
            ends_at: ends.map(Into::into),
            mine: None,
            signed_up: 0,
            waiting: 0,
            state: "upcoming".into(),
            live_since: None,
            faces: vec![],
            created_by: None,
        }
    }
    fn at(s: &str) -> Timestamp {
        s.parse().unwrap()
    }
    fn warsaw() -> TimeZone {
        TimeZone::get("Europe/Warsaw").unwrap()
    }
    #[test]
    fn the_card_says_what_the_web_card_says() {
        sign_in(Locale::Pl);
        let now = at("2026-11-26T12:00:00Z");
        let mut e = meeting("e", "2026-11-28T19:00:00Z", Some("2026-11-28T21:00:00Z"));
        e.repeat = "weekly".into();
        assert_eq!(phase(&e, now), Phase::Upcoming);
        assert_eq!(
            when(&e, now, &warsaw(), None),
            "sobota, 28 listopada · 20:00–22:00 · co tydzień"
        );
        assert_eq!(leaf(&e.starts_at, &warsaw()), ("SOB".into(), "28".into()));
        assert_eq!(deed(&e, now), Deed::SignUp);
        assert_eq!(status(&e, now), "Nikt się jeszcze nie zapisał");
        e.seats = Some(10);
        e.signed_up = 8;
        assert_eq!(status(&e, now), "8 z 10 miejsc zajętych");
        assert_eq!(
            list_line(&e, &warsaw(), "Park"),
            "co tydzień · 20:00 · Park · 8 z 10 miejsc"
        );
        e.mine = Some("signed".into());
        assert_eq!(deed(&e, now), Deed::SignedUp);
        assert_eq!(status(&e, now), "8 z 10 · przypomnienie 15 min przed");
        e.mine = None;
        e.signed_up = 10;
        e.waiting = 2;
        assert_eq!(deed(&e, now), Deed::JoinWaitlist);
        assert_eq!(status(&e, now), "Komplet · 2 osoby czekają");
        e.mine = Some("waiting".into());
        e.my_position = Some(3);
        assert_eq!(deed(&e, now), Deed::OnWaitlist);
        assert_eq!(status(&e, now), "Jesteś 3. w kolejce");
        // Running on a voice channel: since when, and the door to it.
        let mut live = meeting("v", "2026-11-26T11:00:00Z", None);
        live.place = Place {
            channel_id: Some("voice-1".into()),
            text: None,
        };
        live.live_since = Some("2026-11-26T11:05:00Z".into());
        live.signed_up = 5;
        assert_eq!(phase(&live, now), Phase::Live);
        assert_eq!(
            when(&live, now, &warsaw(), Some(2)),
            "od 12:05 · 2 osoby na kanale"
        );
        assert_eq!(deed(&live, now), Deed::Join("voice-1".into()));
        assert_eq!(status(&live, now), "5 osób zapisanych");
        // The clock ends it before the server says so.
        let ended = meeting("x", "2026-11-26T09:00:00Z", Some("2026-11-26T10:00:00Z"));
        assert_eq!(phase(&ended, now), Phase::Ended);
        assert_eq!(deed(&ended, now), Deed::None);
        sign_in(Locale::En);
        assert_eq!(
            when(&e, now, &warsaw(), None),
            "Saturday 28 November · 20:00–22:00 · every week"
        );
        assert_eq!(status(&live, now), "5 people signed up");
        sign_in(Locale::De);
        assert_eq!(leaf(&e.starts_at, &warsaw()), ("SA".into(), "28".into()));
        assert_eq!(
            when(&e, now, &warsaw(), None),
            "Samstag, 28. November · 20:00–22:00 · jede Woche"
        );
        sign_in(Locale::Pl);
    }
    fn scene() -> ChatScene {
        sized(1280, 800)
    }
    fn sized(w: u32, h: u32) -> ChatScene {
        let mut c = ChatScene::connected(w, h, "S".into(), "Me".into(), vec!["general".into()]);
        c.shell.me_id = "me".into();
        c
    }
    fn open_events(c: &mut ChatScene) {
        c.open_events(None);
    }
    fn card(c: &mut ChatScene) -> &mut Card {
        c.event_card_mut().unwrap()
    }
    fn press(c: &mut ChatScene, spot: Spot) {
        let l = c.event_card_layout().unwrap();
        let r = l.spots.iter().find(|(s, _)| *s == spot).unwrap().1;
        for e in [Event::Move(r.x + 3, r.y + 3), Event::Down, Event::Up] {
            c.event(e, 0);
        }
    }
    fn opened(c: &mut ChatScene, e: Meeting) {
        c.open_event(e.id.clone());
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Agenda(Request::Calendar(Calendar::Get(id))))) if id == e.id
        ));
        card(c).now = Some(at("2026-11-26T12:00:00Z"));
        card(c).zone = Some(warsaw());
        c.chat_result(0, ResultView::Agenda(View::Meeting(Box::new(e))));
    }
    #[test]
    fn signing_up_changes_the_card_in_place() {
        let mut c = scene();
        let mut e = meeting("e", "2026-11-28T19:00:00Z", Some("2026-11-28T21:00:00Z"));
        e.faces = vec![Person {
            id: "u2".into(),
            display_name: "Ola".into(),
        }];
        opened(&mut c, e.clone());
        assert!(c.event_card().unwrap().event.is_some());
        assert!(
            !c.event_card_spots().contains(&Spot::More),
            "only its creator or a manager may change it"
        );
        press(&mut c, Spot::Act);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Agenda(Request::Attend(id, _, true)))) if id == "e"
        ));
        e.mine = Some("signed".into());
        e.signed_up = 1;
        c.chat_result(0, ResultView::Agenda(View::Meeting(Box::new(e.clone()))));
        assert!(card(&mut c).now.is_some(), "the same card stays");
        assert_eq!(card(&mut c).focus, Some(Spot::Act));
        c.event(Event::Key(Key::Enter), 0);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Agenda(Request::Attend(_, _, false))))
        ));
        // A refusal stays on the card in the web's words.
        c.chat_result(
            0,
            ResultView::Error(stellarr_client::chat_ops::agenda::events::OVER),
        );
        assert!(c.event_card().unwrap().event.is_some());
        assert_eq!(
            c.tools.error,
            "To wydarzenie już się skończyło albo zostało odwołane."
        );
        c.draw(&mut Surface::new(1280, 800));
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.tools.is_open());
    }
    #[test]
    fn its_creator_edits_and_cancels_from_the_menu() {
        let mut c = scene();
        let mut e = meeting("e", "2026-11-28T19:00:00Z", Some("2026-11-28T21:00:00Z"));
        e.created_by = Some("me".into());
        e.description = Some("Koc i termos".into());
        opened(&mut c, e.clone());
        c.event(Event::Tab { reverse: false }, 0);
        assert_eq!(card(&mut c).focus, Some(Spot::More));
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(card(&mut c).focus, Some(Spot::Edit));
        c.event(Event::Key(Key::Down), 0);
        assert_eq!(card(&mut c).focus, Some(Spot::Cancel));
        c.event(Event::Key(Key::Enter), 0);
        assert!(card(&mut c).confirm);
        assert_eq!(
            card(&mut c).focus,
            Some(Spot::Back),
            "the safe choice first"
        );
        c.draw(&mut Surface::new(1280, 800));
        press(&mut c, Spot::Confirm);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Agenda(Request::Calendar(Calendar::Cancel(v))))) if v.id == "e"
        ));
        c.chat_result(
            0,
            ResultView::Agenda(View::Changed("Odwołano wydarzenie", Request::Events)),
        );
        assert!(c.take_action().is_none(), "the list does not replace it");
        let e2 = c.event_card().unwrap().event.clone().unwrap();
        assert_eq!(phase(&e2, at("2026-11-26T12:00:00Z")), Phase::Cancelled);
        assert!(!c.event_card_spots().contains(&Spot::Act));
        // Edit opens the event sheet; its save closes everything, as on web.
        let mut c = scene();
        opened(&mut c, e);
        press(&mut c, Spot::More);
        press(&mut c, Spot::Edit);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(
                _,
                Op::Agenda(Request::Calendar(Calendar::Edit(Some(_))))
            ))
        ));
    }
    #[test]
    fn a_missing_event_says_it_is_gone() {
        let mut c = scene();
        c.open_event("e".into());
        c.take_action();
        assert!(c.draw_event_card(&mut Surface::new(800, 600)), "loading");
        c.chat_result(
            0,
            ResultView::Error(stellarr_client::chat_ops::agenda::events::GONE),
        );
        assert!(c.event_card().unwrap().event.is_none());
        assert_eq!(c.event_card_spots(), [Spot::Close]);
        c.event(Event::Tab { reverse: false }, 0);
        c.event(Event::Text(" ".into()), 0);
        assert!(!c.tools.is_open());
    }
    #[test]
    fn a_notice_from_another_server_switches_first() {
        let mut c = scene();
        c.servers(vec!["S".into(), "T".into()], 0);
        c.open_event_on(Some(1), "e".into());
        assert!(matches!(c.take_action(), Some(Action::Server(1))));
        assert_eq!(c.take_event_after_switch(), Some((1, "e".into())));
        c.open_event_on(Some(0), "e".into());
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(
                _,
                Op::Agenda(Request::Calendar(Calendar::Get(_)))
            ))
        ));
    }
    #[test]
    fn the_list_shows_coming_events_and_opens_their_cards() {
        let mut c = scene();
        open_events(&mut c);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Agenda(Request::Events)))
        ));
        assert!(
            c.draw_events_list(&mut Surface::new(1280, 800)),
            "loading rows"
        );
        let later = meeting("b", "2026-11-29T19:00:00Z", None);
        let mut soon = meeting("a", "2026-11-27T19:00:00Z", None);
        soon.mine = Some("signed".into());
        let gone = meeting("x", "2026-11-25T19:00:00Z", Some("2026-11-25T20:00:00Z"));
        c.chat_result(0, ResultView::Agenda(View::Events(vec![later, soon, gone])));
        let list = c.events_list_mut().unwrap();
        list.now = Some(at("2026-11-26T12:00:00Z"));
        assert_eq!(list.shown(), [1, 0], "soonest first, ended left out");
        assert!(
            !c.events_list_items().contains(&Item::New),
            "Nowe only for who may create"
        );
        c.event(Event::Key(Key::Down), 0);
        assert_eq!(c.events_list().unwrap().focus, Some(Item::Row(1)));
        c.draw(&mut Surface::new(1280, 800));
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(c.event_card().unwrap().event.as_ref().unwrap().id, "a");
        assert_eq!(
            c.tools.watch,
            Some(stellarr_client::live::Target::Meeting("a".into()))
        );
        // Empty, narrow, and with the right to create.
        let mut c = ChatScene::connected(600, 700, "S".into(), "Me".into(), vec!["g".into()]);
        c.composer_permissions(vec!["createEvents".into()]);
        open_events(&mut c);
        c.take_action();
        c.chat_result(0, ResultView::Agenda(View::Events(vec![])));
        let l = c.events_list_layout().unwrap();
        assert!(l.empty.is_some());
        assert_eq!(l.frame.x, 12, "the whole width from the bottom when narrow");
        assert_eq!(c.events_list_items(), [Item::New]);
        c.event(Event::Tab { reverse: false }, 0);
        c.event(Event::Key(Key::Enter), 0);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(
                _,
                Op::Agenda(Request::Calendar(Calendar::Edit(None)))
            ))
        ));
    }
    #[test]
    fn a_refresh_keeps_the_open_menu_and_the_list_focus() {
        use stellarr_client::live::{Changes, Page, Target};
        let channels = ["general".to_string()];
        let read = |c: &ChatScene, target: Target| {
            c.reads("me", "S", &channels, false)
                .into_iter()
                .find(|r| r.target == target)
                .unwrap()
        };
        let mut c = scene();
        let mut e = meeting("e", "2026-11-28T19:00:00Z", Some("2026-11-28T21:00:00Z"));
        e.created_by = Some("me".into());
        opened(&mut c, e.clone());
        press(&mut c, Spot::More);
        assert!(card(&mut c).menu);
        c.invalidate(Changes {
            events: true,
            ..Default::default()
        });
        let r = read(&c, Target::Meeting("e".into()));
        e.signed_up = 4;
        c.refreshed(&channels, r, Ok(Page::Agenda(View::Meeting(Box::new(e)))));
        assert!(card(&mut c).menu, "the menu stays open");
        assert_eq!(card(&mut c).focus, Some(Spot::Edit));
        assert_eq!(card(&mut c).event.as_ref().unwrap().signed_up, 4);

        let mut c = scene();
        open_events(&mut c);
        c.take_action();
        let a = meeting("a", "2026-11-27T19:00:00Z", None);
        let b = meeting("b", "2026-11-29T19:00:00Z", None);
        c.chat_result(
            0,
            ResultView::Agenda(View::Events(vec![a.clone(), b.clone()])),
        );
        c.events_list_mut().unwrap().now = Some(at("2026-11-26T12:00:00Z"));
        c.event(Event::Key(Key::Down), 0);
        c.event(Event::Key(Key::Down), 0);
        assert_eq!(c.events_list().unwrap().focus, Some(Item::Row(1)));
        c.invalidate(Changes {
            events: true,
            ..Default::default()
        });
        let r = read(&c, Target::Events);
        let new = meeting("c", "2026-11-28T19:00:00Z", None);
        c.refreshed(
            &channels,
            r,
            Ok(Page::Agenda(View::Events(vec![b, new, a]))),
        );
        let list = c.events_list().unwrap();
        assert_eq!(list.rows.len(), 3);
        assert_eq!(list.focus, Some(Item::Row(0)), "still on event b");
    }
    /// Who holds a seat or waits, as the sign-ups read answers.
    fn signups(e: &Meeting, people: &[(&str, &str)]) -> Signups {
        use stellarr_client::chat_ops::agenda::events::Entry;
        Signups {
            people: people
                .iter()
                .map(|(id, state)| Entry {
                    user: Person {
                        id: (*id).into(),
                        display_name: (*id).into(),
                    },
                    state: (*state).into(),
                    position: None,
                })
                .collect(),
            next_cursor: None,
            event: Some(e.version()),
        }
    }
    /// A voice event running on the fixture's channel, where Mira Lis,
    /// Norbert Rak and Stefan Król are.
    fn running(signed_up: u64) -> Meeting {
        let mut e = meeting("v", "2026-11-26T11:00:00Z", None);
        e.place = Place {
            channel_id: Some("Przy ognisku".into()),
            text: None,
        };
        e.signed_up = signed_up;
        e
    }
    fn foot(c: &ChatScene) -> Vec<String> {
        let l = c.event_card_layout().unwrap();
        l.inks
            .into_iter()
            .filter_map(|i| match i {
                Ink::Text(_, _, s, 13, _) => Some(s),
                _ => None,
            })
            .collect()
    }
    #[test]
    fn a_running_voice_event_counts_who_signed_up_and_is_not_there() {
        use stellarr_client::live::{Page, Target};
        sign_in(Locale::Pl);
        let channels = ["general".to_string()];
        let mut c = scene();
        c.voice = Some(stellarr_client::voice::fixture());
        let e = running(4);
        opened(&mut c, e.clone());
        // Read in the background, once for these sign-ups, as the web keys it.
        let read = c
            .reads("me", "S", &channels, false)
            .into_iter()
            .find(|r| matches!(r.target, Target::People(..)))
            .expect("who holds a seat");
        assert_eq!(read.target, Target::People(e.version(), None));
        assert!(!c.tools.busy);
        c.seats_asked();
        assert!(c.seats_wanted().is_none());
        assert!(foot(&c).contains(&"4 osoby zapisane".to_string()));
        let people = [
            ("Mira Lis", "signed"),
            ("Ola", "signed"),
            ("Ewa", "signed"),
            ("Jan", "waiting"),
        ];
        let page = View::People(signups(&e, &people));
        c.refreshed(&channels, read, Ok(Page::Agenda(page)));
        // Mira is on the channel and Jan only waits: two are missing.
        let said = foot(&c).join(" ");
        assert!(
            said.contains("2 zapisane osoby jeszcze nie dołączyły"),
            "{said}"
        );
        // New sign-ups: the old answer no longer counts, and it is read again.
        let mut more = e.clone();
        more.signed_up = 5;
        c.invalidate(stellarr_client::live::Changes {
            events: true,
            ..Default::default()
        });
        let card_read = c
            .reads("me", "S", &channels, false)
            .into_iter()
            .find(|r| r.target == Target::Meeting("v".into()))
            .unwrap();
        let view = View::Meeting(Box::new(more.clone()));
        c.refreshed(&channels, card_read, Ok(Page::Agenda(view)));
        assert!(foot(&c).contains(&"5 osób zapisanych".to_string()));
        assert_eq!(c.seats_wanted(), Some(more.version()));
        c.seats_asked();
        let everyone = [("Mira Lis", "signed"), ("Norbert Rak", "signed")];
        let mut page = signups(&more, &everyone);
        c.seats_read(&page);
        // All on the channel: the count of sign-ups stays.
        assert!(foot(&c).contains(&"5 osób zapisanych".to_string()));
        // Another event's answer is not this one's.
        page.event = Some(running(5).version());
        page.event.as_mut().unwrap().id = "other".into();
        page.people = signups(&more, &[("Ola", "signed")]).people;
        c.seats_read(&page);
        assert!(foot(&c).contains(&"5 osób zapisanych".to_string()));
        // Coming or elsewhere than a voice channel: nothing to read.
        let mut c = scene();
        opened(&mut c, meeting("p", "2026-11-26T11:00:00Z", None));
        assert!(c.seats_wanted().is_none());
        let mut c = scene();
        let mut soon = running(4);
        soon.starts_at = "2026-11-27T11:00:00Z".into();
        opened(&mut c, soon);
        assert!(c.seats_wanted().is_none());
    }
    #[test]
    fn a_loading_card_still_closes_with_escape() {
        let mut c = scene();
        c.open_event("e".into());
        assert!(c.tools.busy);
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.tools.is_open());
        open_events(&mut c);
        assert!(c.tools.busy);
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.tools.is_open());
        c.open_notifications();
        assert!(c.tools.busy);
        c.event(Event::Move(5, 5), 0);
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.tools.is_open(), "the loading inbox closes too");
    }
    #[test]
    #[ignore = "writes preview images"]
    fn preview_event_cards() {
        let Some(dir) = std::env::var_os("STELLARR_PREVIEW_DIR") else {
            return;
        };
        let mut e = meeting("e", "2026-11-28T19:00:00Z", Some("2026-11-28T21:00:00Z"));
        e.created_by = Some("me".into());
        e.repeat = "weekly".into();
        e.seats = Some(10);
        e.signed_up = 3;
        e.mine = Some("signed".into());
        e.description =
            Some("Gramy w planszówki. Weź coś do picia, przekąski są na miejscu.".into());
        e.faces = ["u1", "u2", "u3"]
            .map(|id| Person {
                id: id.into(),
                display_name: id.into(),
            })
            .into();
        for (name, w, h, layer) in [
            ("card-1280", 1280, 800, 0),
            ("card-menu-420", 420, 700, 1),
            ("card-confirm-680", 680, 700, 2),
            ("card-gone-420", 420, 700, 3),
        ] {
            let mut c = sized(w, h);
            if layer == 3 {
                c.open_event("e".into());
                c.take_action();
                c.chat_result(
                    0,
                    ResultView::Error(stellarr_client::chat_ops::agenda::events::GONE),
                );
            } else {
                opened(&mut c, e.clone());
            }
            if layer == 1 {
                card(&mut c).menu = true;
            }
            if layer == 2 {
                card(&mut c).confirm = true;
                c.tools.error = "To wydarzenie już się skończyło albo zostało odwołane.".into();
            }
            let mut s = Surface::new(w, h);
            c.draw(&mut s);
            write(&dir, name, &s);
        }
        let mut live = e.clone();
        live.starts_at = "2026-11-26T11:00:00Z".into();
        live.ends_at = None;
        live.place.channel_id = Some("Przy ognisku".into());
        live.place.text = None;
        live.mine = None;
        let mut c = sized(680, 700);
        c.voice = Some(stellarr_client::voice::fixture());
        opened(&mut c, live.clone());
        c.seats_asked();
        let seated = [("Mira Lis", "signed"), ("Ola", "signed"), ("Ewa", "signed")];
        c.seats_read(&signups(&live, &seated));
        let mut s = Surface::new(680, 700);
        c.draw(&mut s);
        write(&dir, "card-live-680", &s);
        let mut c = scene();
        open_events(&mut c);
        c.take_action();
        let mut live = meeting("v", "2026-11-26T11:00:00Z", None);
        live.name = "Wieczór gier".into();
        c.chat_result(0, ResultView::Agenda(View::Events(vec![e.clone(), live])));
        c.events_list_mut().unwrap().now = Some(at("2026-11-26T12:00:00Z"));
        let mut s = Surface::new(1280, 800);
        c.draw(&mut s);
        write(&dir, "events-list-1280", &s);
    }
    fn write(dir: &std::ffi::OsStr, name: &str, s: &Surface) {
        use std::io::Write;
        let (w, h) = (s.width(), s.height());
        let path = std::path::Path::new(dir).join(format!("{name}.ppm"));
        let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
        write!(out, "P6\n{w} {h}\n255\n").unwrap();
        for p in s.pixels().as_chunks::<4>().0 {
            out.write_all(&p[..3]).unwrap()
        }
    }
}
