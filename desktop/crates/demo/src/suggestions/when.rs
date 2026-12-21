//! Reads the time typed after /zaplanuj, as the web's
//! `lib/schedule/scheduleTime`: a day and a time ("jutro 9:00"), a time
//! alone (today, or tomorrow once it has passed), a day alone (at 9:00) or
//! an amount of time ("za 2 h"). A weekday is the next one still ahead.
use crate::language::Locale;
use crate::login::check;
use stellarr_client::chat_ops::agenda::clock::{
    Problem, TimeZone, Timestamp, add_days, instant_at, problem, wall, weekday,
};

const MORNING: (i8, i8) = (9, 0);

/// The words of one language, folded. English works in every language; the
/// reader's own adds its words.
struct Words {
    today: &'static [&'static str],
    tomorrow: &'static [&'static str],
    day_after: &'static [&'static str],
    /// "in" before an amount of time.
    within: &'static [&'static str],
    /// Words that may stand before a day or a time and mean nothing more.
    filler: &'static [&'static str],
    hours: &'static [&'static str],
    minutes: &'static [&'static str],
    /// Monday first.
    weekdays: [&'static [&'static str]; 7],
}
static ENGLISH: Words = Words {
    today: &["today"],
    tomorrow: &["tomorrow", "tmrw", "tmr"],
    day_after: &[],
    within: &["in"],
    filler: &["at", "on", "next"],
    hours: &["h", "hr", "hrs", "hour", "hours"],
    minutes: &["m", "min", "mins", "minute", "minutes"],
    weekdays: [
        &["mon", "monday"],
        &["tue", "tues", "tuesday"],
        &["wed", "weds", "wednesday"],
        &["thu", "thur", "thurs", "thursday"],
        &["fri", "friday"],
        &["sat", "saturday"],
        &["sun", "sunday"],
    ],
};
static POLISH: Words = Words {
    today: &["dzis", "dzisiaj"],
    tomorrow: &["jutro"],
    day_after: &["pojutrze"],
    within: &["za"],
    filler: &["o", "w", "we", "na", "godz"],
    hours: &["h", "g", "godz", "godzina", "godzine", "godziny", "godzin"],
    minutes: &["m", "min", "minuta", "minute", "minuty", "minut"],
    weekdays: [
        &["pn", "pon", "poniedzialek"],
        &["wt", "wto", "wtorek"],
        &["sr", "sroda", "srode"],
        &["cz", "czw", "czwartek"],
        &["pt", "pia", "piatek"],
        &["sb", "sob", "sobota", "sobote"],
        &["nd", "ndz", "niedz", "niedziela", "niedziele"],
    ],
};
static GERMAN: Words = Words {
    today: &["heute"],
    tomorrow: &["morgen"],
    day_after: &["ubermorgen", "uebermorgen"],
    within: &["in"],
    filler: &["um", "am", "nachsten", "naechsten"],
    hours: &["h", "std", "stunde", "stunden"],
    minutes: &["m", "min", "minute", "minuten"],
    weekdays: [
        &["mo", "montag"],
        &["di", "dienstag"],
        &["mi", "mittwoch"],
        &["do", "donnerstag"],
        &["fr", "freitag"],
        &["sa", "samstag"],
        &["so", "sonntag"],
    ],
};

/// Why no time came of what was typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refused {
    Unknown,
    Time(Problem),
}

/// "9", "9:30", "9.30", "9am".
fn clock_time(word: &str) -> Option<(i8, i8)> {
    let (word, half) = match (word.strip_suffix("am"), word.strip_suffix("pm")) {
        (Some(word), _) => (word, Some(0)),
        (_, Some(word)) => (word, Some(12)),
        _ => (word, None),
    };
    let digits = |s: &str, most: usize| {
        let plain = s.bytes().all(|b| b.is_ascii_digit());
        (plain && (1..=most).contains(&s.len()))
            .then(|| s.parse::<i8>().ok())
            .flatten()
    };
    let (hour, minute) = match word.split_once([':', '.']) {
        Some((hour, minute)) if minute.len() == 2 => (digits(hour, 2)?, digits(minute, 2)?),
        Some(_) => return None,
        None => (digits(word, 2)?, 0),
    };
    let hour = match half {
        Some(_) if !(1..=12).contains(&hour) => return None,
        Some(half) => hour % 12 + half,
        None => hour,
    };
    (hour <= 23 && minute <= 59).then_some((hour, minute))
}

/// "2 h" or "30min" after the word for "in", in milliseconds.
fn amount(rest: &str, has: impl Fn(fn(&Words) -> &[&str], &str) -> bool) -> Option<i64> {
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=4).contains(&digits) {
        return None;
    }
    let (count, unit) = rest.split_at(digits);
    let unit = unit.trim_start();
    let step = if has(|w| w.hours, unit) {
        3_600_000
    } else if has(|w| w.minutes, unit) {
        60_000
    } else {
        return None;
    };
    let count: i64 = count.parse().ok()?;
    (count > 0).then_some(count * step)
}

pub(super) fn parse(
    input: &str,
    now: Timestamp,
    zone: &TimeZone,
    locale: Locale,
) -> Result<Timestamp, Refused> {
    let lists: &[&Words] = match locale {
        Locale::En => &[&ENGLISH],
        Locale::Pl => &[&POLISH, &ENGLISH],
        Locale::De => &[&GERMAN, &ENGLISH],
    };
    let has = |pick: fn(&Words) -> &[&str], word: &str| {
        lists.iter().any(|words| pick(words).contains(&word))
    };
    let mut words: Vec<String> = Vec::new();
    for word in check::fold(input).replace(',', " ").split_whitespace() {
        // "9 am" and "9am" are the same time.
        match words.last_mut() {
            Some(last)
                if matches!(word, "am" | "pm") && last.ends_with(|c: char| c.is_ascii_digit()) =>
            {
                *last += word
            }
            _ => words.push(word.into()),
        }
    }
    let first = words.first().ok_or(Refused::Unknown)?;
    let checked = |at: Option<Timestamp>| {
        let at = at.ok_or(Refused::Unknown)?;
        match problem(at, now) {
            None => Ok(at),
            Some(why) => Err(Refused::Time(why)),
        }
    };
    if has(|w| w.within, first) {
        let ahead = amount(&words[1..].join(" "), has).ok_or(Refused::Unknown)?;
        return checked(Timestamp::from_millisecond(now.as_millisecond() + ahead).ok());
    }
    let today = wall(now, zone).date;
    let (mut day, mut named, mut time) = (None, None, None);
    for word in &words {
        let free = day.is_none() && named.is_none();
        let of_week = || {
            let mut lists = lists.iter();
            lists.find_map(|l| l.weekdays.iter().position(|d| d.contains(&word.as_str())))
        };
        if has(|w| w.filler, word) {
            continue;
        }
        if free && has(|w| w.today, word) {
            day = Some(today)
        } else if free && has(|w| w.tomorrow, word) {
            day = Some(add_days(today, 1))
        } else if free && has(|w| w.day_after, word) {
            day = Some(add_days(today, 2))
        } else if let Some(i) = of_week().filter(|_| free) {
            named = Some(i)
        } else if let Some(at) = clock_time(word).filter(|_| time.is_none()) {
            time = Some(at)
        } else {
            return Err(Refused::Unknown);
        }
    }
    let at = |days, (hour, minute): (i8, i8)| instant_at(add_days(today, days), hour, minute, zone);
    let ahead = |at: Option<Timestamp>| at.is_some_and(|at| problem(at, now).is_none());
    if let Some(i) = named {
        let time = time.unwrap_or(MORNING);
        let days = (i + 7 - weekday(today)) as i64 % 7;
        // The same weekday as today means today while that time is ahead.
        let next = at(days, time);
        return checked(if ahead(next) || days != 0 {
            next
        } else {
            at(7, time)
        });
    }
    if let Some(day) = day {
        let (hour, minute) = time.unwrap_or(MORNING);
        return checked(instant_at(day, hour, minute, zone));
    }
    // Words that only fill mean no time.
    let time = time.ok_or(Refused::Unknown)?;
    let next = at(0, time);
    checked(if ahead(next) { next } else { at(1, time) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read on Thursday 26 November 2026 at 16:30 in Warsaw.
    fn at(input: &str, locale: Locale) -> String {
        let now = "2026-11-26T15:30:00Z".parse().unwrap();
        let warsaw = TimeZone::get("Europe/Warsaw").unwrap();
        match parse(input, now, &warsaw, locale) {
            Ok(at) => at.strftime("%Y-%m-%d %H:%M").to_string(),
            Err(Refused::Unknown) => "unknown".into(),
            Err(Refused::Time(why)) => format!("{why:?}"),
        }
    }
    fn all(locale: Locale, cases: &[(&str, &str)]) {
        for (input, want) in cases {
            assert_eq!(at(input, locale), *want, "{input}");
        }
    }

    #[test]
    fn a_day_and_a_time_with_or_without_accents() {
        let cases = [
            ("jutro 9:00", "2026-11-27 08:00"),
            ("jutro o 9", "2026-11-27 08:00"),
            ("pon 18:00", "2026-11-30 17:00"),
            ("dziś 18:00", "2026-11-26 17:00"),
            ("dzis 18:00", "2026-11-26 17:00"),
            ("środa 12:15", "2026-12-02 11:15"),
            ("pojutrze, 7.45", "2026-11-28 06:45"),
        ];
        all(Locale::Pl, &cases);
    }
    #[test]
    fn an_amount_of_time_ahead() {
        assert_eq!(at("za 2 h", Locale::Pl), "2026-11-26 17:30");
        assert_eq!(at("za 30 min", Locale::Pl), "2026-11-26 16:00");
        assert_eq!(at("in 2h", Locale::En), "2026-11-26 17:30");
        assert_eq!(at("in 2 std", Locale::De), "2026-11-26 17:30");
        assert_eq!(at("za 0 h", Locale::Pl), "unknown");
        assert_eq!(at("za 2 h 30 min", Locale::Pl), "unknown");
    }
    #[test]
    fn english_works_everywhere_and_other_words_only_in_their_language() {
        assert_eq!(at("tomorrow 9:00", Locale::Pl), "2026-11-27 08:00");
        assert_eq!(at("mon 6pm", Locale::En), "2026-11-30 17:00");
        assert_eq!(at("mon 6 pm", Locale::En), "2026-11-30 17:00");
        assert_eq!(at("morgen 9:00", Locale::De), "2026-11-27 08:00");
        assert_eq!(at("mo 18:00", Locale::De), "2026-11-30 17:00");
        assert_eq!(at("jutro 9:00", Locale::De), "unknown");
        assert_eq!(at("morgen 9:00", Locale::En), "unknown");
    }
    #[test]
    fn a_time_or_a_day_alone_is_the_next_one() {
        let cases = [
            ("18:00", "2026-11-26 17:00"),
            ("10:00", "2026-11-27 09:00"),
            // Thursday at 10:00 has passed this Thursday.
            ("czw 10:00", "2026-12-03 09:00"),
            ("czw 18:00", "2026-11-26 17:00"),
            ("jutro", "2026-11-27 08:00"),
        ];
        all(Locale::Pl, &cases);
    }
    #[test]
    fn what_cannot_be_used_says_why() {
        let cases = [
            ("dziś 10:00", "Past"),
            ("za 800 h", "TooFar"),
            ("kiedyś", "unknown"),
            ("jutro 25:00", "unknown"),
            ("jutro 9:5", "unknown"),
            ("13pm", "unknown"),
            ("o", "unknown"),
            ("", "unknown"),
        ];
        all(Locale::Pl, &cases);
    }
}
