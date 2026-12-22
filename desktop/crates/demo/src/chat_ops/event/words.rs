//! What an event's card says and offers, decided in one place from the
//! event, the time and what the client knows of its voice channel, as the
//! web's `lib/events/eventCard.ts` does. The card, the list and the dialog
//! draw from it and hold nothing of their own.
use super::*;
use clock::Date;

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
/// The line beside the button: seats, the reader's place, or who is still
/// missing: `absent` hold a seat and are not on the running event's channel.
pub(in crate::chat_ops) fn status(e: &Meeting, now: Timestamp, absent: Option<u64>) -> String {
    let count = signed(e.signed_up);
    match phase(e, now) {
        Phase::Cancelled => String::new(),
        Phase::Live => absent.filter(|n| *n > 0).map_or(count, not_joined),
        Phase::Ended => count,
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
pub(in crate::chat_ops) fn place_link(e: &Meeting) -> Option<String> {
    let text = e.place.text.as_deref()?.trim();
    e.place
        .channel_id
        .is_none()
        .then(|| stellarr_client::chat_ops::safe_link(text))
        .flatten()
}
