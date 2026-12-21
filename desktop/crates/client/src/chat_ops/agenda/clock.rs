//! Translate native form values at the UI boundary. Stored commands keep UTC
//! minutes, so changing the OS timezone cannot shift an in-flight delivery.
use jiff::tz::AmbiguousOffset;
pub use jiff::{Timestamp, tz::TimeZone};
use std::sync::OnceLock;
type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "Wpisz datę i godzinę jako RRRR-MM-DD GG:MM.";
fn system() -> &'static TimeZone {
    static ZONE: OnceLock<TimeZone> = OnceLock::new();
    ZONE.get_or_init(|| {
        TimeZone::try_system()
            .ok()
            .filter(|z| z.iana_name().is_some())
            .unwrap_or(TimeZone::UTC)
    })
}
pub fn name() -> &'static str {
    system().iana_name().unwrap_or("UTC")
}
/// The reader's zone, which pickers read and write in. Tests pass their own.
pub fn zone() -> TimeZone {
    system().clone()
}

// Calendar days and clock times in a named zone, as the web client reads
// them. Every function takes the zone and the time, so tests do not depend
// on the machine they run on.
pub use jiff::civil::Date;
/// A scheduled message goes out at least a minute and at most this many days ahead.
pub const MAX_AHEAD_DAYS: i64 = 30;
const DAY_MS: i64 = 86_400_000;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wall {
    pub date: Date,
    pub hour: i8,
    pub minute: i8,
}
/// What a clock in `zone` shows at `at`.
pub fn wall(at: Timestamp, zone: &TimeZone) -> Wall {
    let local = at.to_zoned(zone.clone());
    Wall {
        date: local.date(),
        hour: local.hour(),
        minute: local.minute(),
    }
}
/// The instant a clock in `zone` shows `hour:minute` on `day`. A time skipped
/// when clocks go forward lands just after the skip; a time shown twice when
/// they go back is the first.
pub fn instant_at(day: Date, hour: i8, minute: i8, zone: &TimeZone) -> Option<Timestamp> {
    let time = jiff::civil::Time::new(hour, minute, 0, 0).ok()?;
    zone.to_ambiguous_timestamp(day.to_datetime(time))
        .compatible()
        .ok()
}
/// Whole days since 1970-01-01, for counting between calendar days.
pub fn ordinal(day: Date) -> i64 {
    let (m, d) = (i64::from(day.month()), i64::from(day.day()));
    let y = i64::from(day.year()) - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
pub fn add_days(day: Date, count: i64) -> Date {
    day.checked_add(jiff::Span::new().days(count))
        .unwrap_or(day)
}
/// 0 is Monday, 6 is Sunday.
pub fn weekday(day: Date) -> usize {
    day.weekday().to_monday_zero_offset() as usize
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Past,
    TooSoon,
    TooFar,
}
/// Why `at` cannot be a send time from `now`, or `None` when it can.
pub fn problem(at: Timestamp, now: Timestamp) -> Option<Problem> {
    let ahead = at.as_millisecond() - now.as_millisecond();
    if ahead <= 0 {
        Some(Problem::Past)
    } else if ahead < 60_000 {
        Some(Problem::TooSoon)
    } else if ahead > MAX_AHEAD_DAYS * DAY_MS {
        Some(Problem::TooFar)
    } else {
        None
    }
}
/// The last calendar day in `zone` that still has a time allowed.
pub fn last_allowed_day(now: Timestamp, zone: &TimeZone) -> Date {
    let end =
        Timestamp::from_millisecond(now.as_millisecond() + MAX_AHEAD_DAYS * DAY_MS).unwrap_or(now);
    wall(end, zone).date
}
/// The UTC minute the API requests carry, as `utc` parses it.
pub fn utc_minute(at: Timestamp) -> String {
    at.strftime("%Y-%m-%d %H:%M").to_string()
}
pub fn parse(value: &str) -> Option<Timestamp> {
    value.parse().ok()
}
/// Genitive Polish months for dates, nominative ones for a month's title.
pub const PL_MONTH_NAMES: [&str; 12] = [
    "styczeń",
    "luty",
    "marzec",
    "kwiecień",
    "maj",
    "czerwiec",
    "lipiec",
    "sierpień",
    "wrzesień",
    "październik",
    "listopad",
    "grudzień",
];
pub const EN_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
pub const PL_WEEKDAYS: [&str; 7] = [
    "poniedziałek",
    "wtorek",
    "środa",
    "czwartek",
    "piątek",
    "sobota",
    "niedziela",
];
pub const EN_WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
pub const DE_WEEKDAYS: [&str; 7] = [
    "Montag",
    "Dienstag",
    "Mittwoch",
    "Donnerstag",
    "Freitag",
    "Samstag",
    "Sonntag",
];
/// The day and month as dates are written in a sentence: "30 listopada",
/// "30 November", "30. November".
pub fn day_month(day: Date, locale: crate::language::Locale) -> String {
    use crate::language::Locale::*;
    let i = day.month() as usize - 1;
    match locale {
        Pl => format!("{} {}", day.day(), PL_MONTHS[i]),
        En => format!("{} {}", day.day(), EN_MONTHS[i]),
        De => format!("{}. {}", day.day(), DE_MONTHS[i]),
    }
}
/// "Grudzień 2026", over a month grid.
pub fn month_title(year: i16, month: i8, locale: crate::language::Locale) -> String {
    use crate::language::Locale::*;
    let i = (month.clamp(1, 12) - 1) as usize;
    let name = match locale {
        Pl => PL_MONTH_NAMES[i],
        En => EN_MONTHS[i],
        De => DE_MONTHS[i],
    };
    let mut chars = name.chars();
    let first = chars.next().map(|c| c.to_uppercase().collect::<String>());
    format!("{}{} {year}", first.unwrap_or_default(), chars.as_str())
}
/// "9:05": the hour without the zero some languages pad it with.
pub fn clock_label(at: Timestamp, zone: &TimeZone) -> String {
    let w = wall(at, zone);
    format!("{}:{:02}", w.hour, w.minute)
}
pub fn after(minutes: i64) -> String {
    stamp(&super::utc(&super::utc_after(minutes)).expect("future UTC minute"))
}
pub fn stamp(value: &str) -> String {
    display(value, system()).unwrap_or_else(|_| value.into())
}
pub fn stamp_in(value: &str, zone: &str) -> String {
    TimeZone::get(zone)
        .ok()
        .and_then(|tz| display(value, &tz).ok())
        .unwrap_or_else(|| {
            display(value, &TimeZone::UTC)
                .map(|t| format!("{t} UTC"))
                .unwrap_or_else(|_| value.into())
        })
}
// A history page can format thousands of these. Jiff has already resolved
// the calendar and time zone. Write only the fixed-width local minute here.
fn local_minute(local: &jiff::Zoned) -> String {
    let year = local.year();
    if !(0..=9999).contains(&year) {
        return local.strftime("%Y-%m-%d %H:%M").to_string();
    }
    let mut stamp = *b"0000-00-00 00:00";
    for (at, value) in [
        (0, (year / 100) as u8),
        (2, (year % 100) as u8),
        (5, local.month() as u8),
        (8, local.day() as u8),
        (11, local.hour() as u8),
        (14, local.minute() as u8),
    ] {
        stamp[at] += value / 10;
        stamp[at + 1] += value % 10;
    }
    String::from_utf8(stamp.to_vec()).expect("ASCII minute")
}

fn display(value: &str, zone: &TimeZone) -> Result<String> {
    let instant = value.parse::<Timestamp>().map_err(|_| INVALID)?;
    let local = instant.to_zoned(zone.clone());
    let mut stamp = local_minute(&local);
    if let AmbiguousOffset::Fold { before, .. } =
        zone.to_ambiguous_timestamp(local.datetime()).offset()
    {
        stamp.push_str(if local.offset() == before {
            " #1"
        } else {
            " #2"
        });
    }
    Ok(stamp)
}
pub fn to_utc(value: &str) -> Result<String> {
    resolve(value, system())
}
pub fn to_utc_in(value: &str, zone: &str) -> Result<String> {
    if value.trim().ends_with(" UTC") {
        return resolve(value, &TimeZone::UTC);
    }
    let zone = TimeZone::get(zone.trim())
        .map_err(|_| "Nieznana strefa IANA. Wpisz np. Europe/Warsaw lub UTC.")?;
    resolve(value, &zone)
}
fn resolve(value: &str, zone: &TimeZone) -> Result<String> {
    let raw = value.trim();
    if let Some(utc) = raw.strip_suffix(" UTC") {
        super::utc(utc)?;
        return Ok(utc.into());
    }
    let (base, which) = if let Some(v) = raw.strip_suffix(" #1") {
        (v, 1)
    } else if let Some(v) = raw.strip_suffix(" #2") {
        (v, 2)
    } else {
        (raw, 0)
    };
    super::utc(base).map_err(|_| INVALID)?;
    let dt = format!("{base}:00")
        .parse::<jiff::civil::DateTime>()
        .map_err(|_| INVALID)?;
    let local = zone.to_ambiguous_timestamp(dt);
    let time = match (local.offset(), which) {
        (AmbiguousOffset::Gap { .. }, _) => {
            return Err("Godzina nie istnieje po zmianie czasu. Wybierz inną.");
        }
        (AmbiguousOffset::Fold { .. }, 1) => local.earlier(),
        (AmbiguousOffset::Fold { .. }, 2) => local.later(),
        (AmbiguousOffset::Fold { .. }, _) => {
            return Err("Dopisz spację i #1 (wcześniej) lub #2 (później).");
        }
        (_, 0) => local.unambiguous(),
        _ => return Err("Usuń #1 lub #2. Godzina jest jednoznaczna."),
    }
    .map_err(|_| INVALID)?;
    Ok(time.strftime("%Y-%m-%d %H:%M").to_string())
}

/// Local calendar label for the channel transcript. Re-evaluate the relative
/// day on paint so leaving a channel open overnight keeps labels current.
pub fn day_heading(iso: &str, locale: crate::language::Locale) -> Option<String> {
    let date = iso.parse().ok()?;
    let today = Timestamp::now().to_zoned(system().clone()).date();
    Some(heading(date, today, locale))
}
const DE_MONTHS: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];
const PL_MONTHS: [&str; 12] = [
    "stycznia",
    "lutego",
    "marca",
    "kwietnia",
    "maja",
    "czerwca",
    "lipca",
    "sierpnia",
    "września",
    "października",
    "listopada",
    "grudnia",
];

/// Absolute day for member profiles, including the year even for recent dates.
pub fn profile_date(iso: &str) -> Option<String> {
    use crate::language::Locale::*;
    let date = iso
        .parse::<Timestamp>()
        .map(|t| t.to_zoned(system().clone()).date())
        .or_else(|_| iso.parse::<jiff::civil::Date>())
        .ok()?;
    let i = date.month() as usize - 1;
    Some(match crate::language::current() {
        Pl => format!("{} {} {}", date.day(), PL_MONTHS[i], date.year()),
        De => format!("{}. {} {}", date.day(), DE_MONTHS[i], date.year()),
        En => date.strftime("%-d %B %Y").to_string(),
    })
}
/// The day as settings panes write it, the web's `formatShortDate`:
/// "6.03.2026" in Polish and German, "6/03/2026" in English, in local
/// time, and nothing for a date that does not parse.
pub fn short_date(iso: &str) -> String {
    short_date_in(iso, system(), crate::language::current())
}
fn short_date_in(iso: &str, zone: &TimeZone, locale: crate::language::Locale) -> String {
    use crate::language::Locale::*;
    let date = match iso.parse::<Timestamp>() {
        Ok(at) => at.to_zoned(zone.clone()).date(),
        Err(_) => match iso.parse::<Date>() {
            Ok(day) => day,
            Err(_) => return String::new(),
        },
    };
    let mark = match locale {
        En => '/',
        Pl | De => '.',
    };
    format!(
        "{}{mark}{:02}{mark}{}",
        date.day(),
        date.month(),
        date.year()
    )
}
/// Coarse age under a name in a list, as the web client's `formatAgo`.
pub fn ago(iso: &str) -> Option<String> {
    ago_at(iso, Timestamp::now())
}
fn ago_at(iso: &str, now: Timestamp) -> Option<String> {
    use crate::language::Locale::*;
    let then = iso.parse::<Timestamp>().ok()?;
    let seconds = (now.as_second() - then.as_second()).max(0);
    let (minutes, hours, days) = (seconds / 60, seconds / 3600, seconds / 86400);
    // Polish and German plural forms, matching Intl.PluralRules.
    let few = |n: i64| (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100));
    let locale = crate::language::current();
    let unit = |n: i64, pl: [&str; 3], en: &str, de: [&str; 2]| match locale {
        Pl if n == 1 => format!("{n} {} temu", pl[0]),
        Pl if few(n) => format!("{n} {} temu", pl[1]),
        Pl => format!("{n} {} temu", pl[2]),
        En => format!("{n} {en}{} ago", if n == 1 { "" } else { "s" }),
        De => format!("vor {n} {}", de[usize::from(n != 1)]),
    };
    Some(if seconds < 60 {
        crate::tr!("przed chwilą", "just now", "gerade eben").into()
    } else if minutes < 60 {
        unit(
            minutes,
            ["minutę", "minuty", "minut"],
            "minute",
            ["Minute", "Minuten"],
        )
    } else if hours < 24 {
        unit(
            hours,
            ["godzinę", "godziny", "godzin"],
            "hour",
            ["Stunde", "Stunden"],
        )
    } else if days == 1 {
        crate::tr!("wczoraj", "yesterday", "gestern").into()
    } else if days < 30 {
        match locale {
            Pl => format!("{days} dni temu"),
            En => format!("{days} days ago"),
            De => format!("vor {days} Tagen"),
        }
    } else {
        return profile_date(iso);
    })
}
#[cfg(test)]
#[test]
fn ago_follows_the_web_steps_and_plural_forms() {
    let now: Timestamp = "2026-12-21T12:00:00Z".parse().unwrap();
    let at = |iso| ago_at(iso, now).unwrap();
    let previous = crate::language::activate(crate::language::Locale::Pl);
    assert_eq!(at("2026-12-21T11:59:30Z"), "przed chwilą");
    assert_eq!(at("2026-12-21T11:58:00Z"), "2 minuty temu");
    assert_eq!(at("2026-12-21T11:48:00Z"), "12 minut temu");
    assert_eq!(at("2026-12-21T09:00:00Z"), "3 godziny temu");
    assert_eq!(at("2026-12-20T10:00:00Z"), "wczoraj");
    assert_eq!(at("2026-12-16T12:00:00Z"), "5 dni temu");
    crate::language::activate(crate::language::Locale::En);
    assert_eq!(at("2026-12-21T11:00:00Z"), "1 hour ago");
    crate::language::activate(crate::language::Locale::De);
    assert_eq!(at("2026-12-21T11:58:00Z"), "vor 2 Minuten");
    crate::language::activate(previous);
}
fn heading(
    date: jiff::civil::Date,
    today: jiff::civil::Date,
    locale: crate::language::Locale,
) -> String {
    use crate::language::Locale::*;
    if date == today {
        return match locale {
            Pl => "Dziś",
            En => "Today",
            De => "Heute",
        }
        .into();
    }
    if today.yesterday().ok() == Some(date) {
        return match locale {
            Pl => "Wczoraj",
            En => "Yesterday",
            De => "Gestern",
        }
        .into();
    }
    if locale == En {
        return date.strftime("%A, %-d %B").to_string();
    }
    if locale == De {
        let days = [
            "Montag",
            "Dienstag",
            "Mittwoch",
            "Donnerstag",
            "Freitag",
            "Samstag",
            "Sonntag",
        ];
        return format!(
            "{}, {}. {}",
            days[date.weekday().to_monday_zero_offset() as usize],
            date.day(),
            DE_MONTHS[date.month() as usize - 1]
        );
    }
    let days = [
        "poniedziałek",
        "wtorek",
        "środa",
        "czwartek",
        "piątek",
        "sobota",
        "niedziela",
    ];
    format!(
        "{}, {} {}",
        days[date.weekday().to_monday_zero_offset() as usize],
        date.day(),
        PL_MONTHS[date.month() as usize - 1]
    )
}

#[test]
fn relative_days_follow_calendar_boundaries() {
    use jiff::civil::date;
    let today = date(2026, 1, 1);
    use crate::language::Locale::*;
    assert_eq!(
        heading(date(2025, 12, 30), today, En),
        "Tuesday, 30 December"
    );
    assert_eq!(
        heading(date(2025, 12, 30), today, De),
        "Dienstag, 30. Dezember"
    );
    assert_eq!(heading(date(2025, 12, 31), today, De), "Gestern");
    assert_eq!(heading(today, today, Pl), "Dziś");
    assert_eq!(heading(date(2025, 12, 31), today, Pl), "Wczoraj");
    assert_eq!(heading(date(2025, 12, 30), today, Pl), "wtorek, 30 grudnia");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_minutes_match_jiff_across_calendar_boundaries() {
        for value in [
            "-000001-01-02T03:04:05Z",
            "0000-02-29T00:00:00Z",
            "0024-09-10T09:08:07Z",
            "2024-02-29T23:59:59.999Z",
            "2026-03-29T01:00:00Z",
            "2026-10-25T00:30:00Z",
            "2026-10-25T01:30:00Z",
            "9999-12-30T00:00:00Z",
        ] {
            for zone in ["UTC", "Europe/Warsaw", "America/New_York", "Asia/Kathmandu"] {
                let t = value
                    .parse::<Timestamp>()
                    .unwrap()
                    .to_zoned(TimeZone::get(zone).unwrap());
                assert_eq!(local_minute(&t), t.strftime("%Y-%m-%d %H:%M").to_string());
            }
        }
        for invalid in [
            "",
            "not a timestamp",
            "2025-02-29T12:00:00Z",
            "10000-01-01T00:00:00Z",
        ] {
            assert_eq!(stamp(invalid), invalid);
        }
    }

    #[test]
    fn short_dates_follow_the_web() {
        use crate::language::Locale::*;
        let warsaw = TimeZone::get("Europe/Warsaw").unwrap();
        // Late on 30 November in UTC is already 1 December in Warsaw.
        assert_eq!(
            short_date_in("2026-11-30T23:30:00Z", &warsaw, Pl),
            "1.12.2026"
        );
        assert_eq!(
            short_date_in("2026-03-06T12:00:00Z", &warsaw, En),
            "6/03/2026"
        );
        assert_eq!(
            short_date_in("2026-03-06T12:00:00Z", &warsaw, De),
            "6.03.2026"
        );
        assert_eq!(short_date_in("2026-03-06", &warsaw, Pl), "6.03.2026");
        assert_eq!(short_date_in("not a date", &warsaw, Pl), "");
    }

    #[test]
    fn picked_clock_times_keep_across_a_change_of_season() {
        use jiff::civil::date;
        let warsaw = TimeZone::get("Europe/Warsaw").unwrap();
        let utc = |d, h, m| utc_minute(instant_at(d, h, m, &warsaw).unwrap());
        // 02:30 does not happen on the spring night: the next real time is 03:30.
        assert_eq!(utc(date(2026, 3, 29), 2, 30), "2026-03-29 01:30");
        // It happens twice on the autumn night: the first one.
        assert_eq!(utc(date(2026, 10, 25), 2, 30), "2026-10-25 00:30");
        assert_eq!(utc(date(2026, 10, 25), 3, 30), "2026-10-25 02:30");
        assert_eq!(utc(date(2026, 7, 1), 0, 5), "2026-06-30 22:05");
        assert!(instant_at(date(2026, 7, 1), 24, 0, &warsaw).is_none());
        let at = instant_at(date(2026, 3, 29), 3, 30, &warsaw).unwrap();
        assert_eq!(clock_label(at, &warsaw), "3:30");
        assert_eq!(wall(at, &warsaw).date, date(2026, 3, 29));
    }

    #[test]
    fn send_times_from_a_minute_to_thirty_days_ahead() {
        let now: Timestamp = "2026-11-26T15:30:00Z".parse().unwrap();
        let later = |ms: i64| Timestamp::from_millisecond(now.as_millisecond() + ms).unwrap();
        assert_eq!(problem(later(-1), now), Some(Problem::Past));
        assert_eq!(problem(now, now), Some(Problem::Past));
        assert_eq!(problem(later(59_000), now), Some(Problem::TooSoon));
        assert_eq!(problem(later(60_000), now), None);
        assert_eq!(problem(later(30 * DAY_MS), now), None);
        assert_eq!(problem(later(30 * DAY_MS + 1), now), Some(Problem::TooFar));
        let warsaw = TimeZone::get("Europe/Warsaw").unwrap();
        let tokyo = TimeZone::get("Asia/Tokyo").unwrap();
        assert_eq!(
            last_allowed_day(now, &warsaw),
            jiff::civil::date(2026, 12, 26)
        );
        assert_eq!(
            last_allowed_day(now, &tokyo),
            jiff::civil::date(2026, 12, 27)
        );
    }

    #[test]
    fn calendar_days_count_across_months_and_years() {
        use jiff::civil::date;
        assert_eq!(ordinal(date(1970, 1, 1)), 0);
        assert_eq!(ordinal(date(2000, 3, 1)) - ordinal(date(2000, 2, 28)), 2);
        assert_eq!(ordinal(date(2027, 1, 1)) - ordinal(date(2026, 12, 31)), 1);
        assert_eq!(add_days(date(2026, 12, 31), 1), date(2027, 1, 1));
        assert_eq!(add_days(date(2026, 3, 1), -1), date(2026, 2, 28));
        assert_eq!(weekday(date(2026, 11, 30)), 0);
        assert_eq!(weekday(date(2026, 11, 29)), 6);
        use crate::language::Locale::*;
        assert_eq!(month_title(2026, 12, Pl), "Grudzień 2026");
        assert_eq!(month_title(2026, 12, En), "December 2026");
        assert_eq!(month_title(2027, 3, De), "März 2027");
        assert_eq!(day_month(date(2026, 11, 30), Pl), "30 listopada");
        assert_eq!(day_month(date(2026, 11, 30), De), "30. November");
    }

    #[test]
    fn warsaw_gap_fold_and_midnight() {
        let z = "Europe/Warsaw";
        assert!(to_utc_in("2026-03-29 02:30", z).is_err());
        assert!(to_utc_in("2026-10-25 02:30", z).is_err());
        for (local, utc) in [
            ("2026-10-25 02:30 #1", "2026-10-25 00:30"),
            ("2026-10-25 02:30 #2", "2026-10-25 01:30"),
            ("2026-07-01 00:05", "2026-06-30 22:05"),
        ] {
            assert_eq!(to_utc_in(local, z).unwrap(), utc);
            assert_eq!(stamp_in(&super::super::utc(utc).unwrap(), z), local);
        }
        assert!(to_utc_in("2026-10-25 07:30 #1", z).is_err());
        assert!(to_utc_in("2026-01-01 00:00", "Unknown").is_err());
        assert_eq!(
            to_utc_in("2026-01-01 00:00 UTC", "Unknown").unwrap(),
            "2026-01-01 00:00"
        );
        assert_eq!(
            stamp_in("2026-01-01T00:00:00Z", "Unknown"),
            "2026-01-01 00:00 UTC"
        );
    }
}
