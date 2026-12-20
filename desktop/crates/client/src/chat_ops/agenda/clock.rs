//! Translate native form values at the UI boundary. Stored commands keep UTC
//! minutes, so changing the OS timezone cannot shift an in-flight delivery.
use jiff::{
    Timestamp,
    tz::{AmbiguousOffset, TimeZone},
};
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
