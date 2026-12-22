//! How long ago a conversation last moved, in the web rail's short words:
//! "now", minutes, hours, "yesterday", a weekday within the week, then a
//! date that names the year only when it is not this one.
use crate::language::{Locale, current};
use jiff::{Timestamp, ToSpan, tz::TimeZone};

const PL_MONTHS: [&str; 12] = [
    "sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru",
];
const EN_MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sept", "Oct", "Nov", "Dec",
];
const DE_MONTHS: [&str; 12] = [
    "Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez.",
];
const PL_DAYS: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const EN_DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const DE_DAYS: [&str; 7] = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];

/// The rail's time for an ISO 8601 instant, in the system time zone and the
/// interface language. Empty when the instant does not parse.
pub fn short_ago(iso: &str) -> String {
    let Ok(sent) = iso.parse::<Timestamp>() else {
        return String::new();
    };
    ago(sent, Timestamp::now(), &TimeZone::system(), current())
}

fn ago(sent: Timestamp, now: Timestamp, zone: &TimeZone, locale: Locale) -> String {
    use Locale::*;
    let minutes = now.duration_since(sent).as_secs().max(0) / 60;
    if minutes < 1 {
        return match locale {
            Pl => "teraz",
            En => "now",
            De => "jetzt",
        }
        .into();
    }
    if minutes < 60 {
        return match locale {
            Pl => format!("{minutes} min"),
            En if minutes == 1 => "1 min".into(),
            En => format!("{minutes} mins"),
            De => format!("{minutes} Min."),
        };
    }
    if minutes < 24 * 60 {
        let hours = minutes / 60;
        return match locale {
            Pl => format!("{hours} godz."),
            En if hours == 1 => "1 hr".into(),
            En => format!("{hours} hrs"),
            De => format!("{hours} Std."),
        };
    }
    let day = sent.to_zoned(zone.clone()).date();
    let today = now.to_zoned(zone.clone()).date();
    if today.yesterday().is_ok_and(|d| d == day) {
        return match locale {
            Pl => "wczoraj",
            En => "yesterday",
            De => "gestern",
        }
        .into();
    }
    if today.checked_sub(6.days()).is_ok_and(|start| day >= start) {
        let i = day.weekday().to_monday_zero_offset() as usize;
        return match locale {
            Pl => PL_DAYS[i],
            En => EN_DAYS[i],
            De => DE_DAYS[i],
        }
        .into();
    }
    let m = day.month() as usize - 1;
    let d = day.day();
    let year = (day.year() != today.year()).then_some(day.year());
    match (locale, year) {
        (Pl, None) => format!("{d} {}", PL_MONTHS[m]),
        (Pl, Some(y)) => format!("{d} {} {y}", PL_MONTHS[m]),
        // British order, as the web's `en-GB` writes it.
        (En, None) => format!("{d} {}", EN_MONTHS[m]),
        (En, Some(y)) => format!("{d} {} {y}", EN_MONTHS[m]),
        (De, None) => format!("{d}. {}", DE_MONTHS[m]),
        (De, Some(y)) => format!("{d}. {} {y}", DE_MONTHS[m]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(sent: &str, now: &str, locale: Locale) -> String {
        let zone = TimeZone::get("Europe/Warsaw").unwrap();
        ago(sent.parse().unwrap(), now.parse().unwrap(), &zone, locale)
    }

    #[test]
    fn words_follow_the_web_from_now_to_a_past_year() {
        // Monday 21 December 2026, 12:00 in Warsaw.
        let now = "2026-12-21T11:00:00Z";
        let cases = [
            ("2026-12-21T10:59:30Z", ["teraz", "now", "jetzt"]),
            ("2026-12-21T10:55:00Z", ["5 min", "5 mins", "5 Min."]),
            ("2026-12-21T10:59:00Z", ["1 min", "1 min", "1 Min."]),
            ("2026-12-21T08:00:00Z", ["3 godz.", "3 hrs", "3 Std."]),
            ("2026-12-21T09:30:00Z", ["1 godz.", "1 hr", "1 Std."]),
            ("2026-12-20T09:00:00Z", ["wczoraj", "yesterday", "gestern"]),
            ("2026-12-16T09:00:00Z", ["śr.", "Wed", "Mi"]),
            ("2026-12-10T09:00:00Z", ["10 gru", "10 Dec", "10. Dez."]),
            (
                "2025-03-02T09:00:00Z",
                ["2 mar 2025", "2 Mar 2025", "2. März 2025"],
            ),
            ("2026-09-12T09:00:00Z", ["12 wrz", "12 Sept", "12. Sept."]),
        ];
        for (sent, words) in cases {
            for (locale, word) in Locale::ALL.into_iter().zip(words) {
                assert_eq!(at(sent, now, locale), word, "{sent} in {locale:?}");
            }
        }
    }

    #[test]
    fn yesterday_follows_the_calendar_after_the_first_day() {
        // Thirty hours back lands on the previous calendar day.
        assert_eq!(
            at("2026-12-20T05:00:00Z", "2026-12-21T11:00:00Z", Locale::En),
            "yesterday"
        );
        // Two calendar days back but under a week is a weekday.
        assert_eq!(
            at("2026-12-19T22:30:00Z", "2026-12-21T11:00:00Z", Locale::En),
            "Sat"
        );
        assert_eq!(short_ago("not a time"), "");
    }
}
