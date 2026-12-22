//! A day from a month grid and a time, in the reader's zone, as the web's
//! schedule picker and the event sheet's day picker draw them. Monday comes
//! first in every language. Days out of reach cannot be chosen: those before
//! today for a message or an event, those to come for a day to look back to.
//! The note says when a message goes out or why it cannot.
use super::*;
use stellarr_client::chat_ops::agenda::clock::{self, Date, Problem, TimeZone, Timestamp};
use stellarr_ui::text::centred;

/// How far ahead a day may be picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    /// A scheduled message: from a minute to thirty days ahead.
    Schedule,
    /// An event's first date: from today to this many days ahead.
    Days(i64),
    /// A day that has begun: today or any before it.
    Past,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Part {
    Prev,
    Next,
    #[default]
    Grid,
    Time,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    Part(Part),
    Day(Date),
}
pub(crate) struct Picker {
    zone: TimeZone,
    /// Tests hold the clock still; the app reads it on every use.
    fixed: Option<Timestamp>,
    reach: Reach,
    view: Date,
    pub day: Date,
    /// Absent where only a day is picked.
    pub time: Option<Draft>,
}
pub(crate) const HEAD: u32 = 30;
const GAP: u32 = 12;
const CELL: u32 = 32;
const LABELS: u32 = 22;
const TIME: u32 = 38;
const LINE_H: u32 = 19;

fn first_of(day: Date) -> Date {
    clock::add_days(day, 1 - i64::from(day.day()))
}
fn month_length(first: Date) -> i64 {
    let next = clock::add_days(first, 32);
    clock::ordinal(first_of(next)) - clock::ordinal(first)
}
pub(crate) fn read_time(value: &str) -> Option<(i8, i8)> {
    let (h, m) = value.trim().split_once(':')?;
    if !(1..=2).contains(&h.len()) || m.len() != 2 {
        return None;
    }
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if !digits(h) || !digits(m) {
        return None;
    }
    let (h, m) = (h.parse::<i8>().ok()?, m.parse::<i8>().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}
pub(crate) fn draft(body: String) -> Draft {
    Draft {
        caret: body.len(),
        body,
        anchor: None,
    }
}
pub(crate) fn weekday_short(i: usize) -> &'static str {
    [
        web!("scheduled.weekdayShort.1"),
        web!("scheduled.weekdayShort.2"),
        web!("scheduled.weekdayShort.3"),
        web!("scheduled.weekdayShort.4"),
        web!("scheduled.weekdayShort.5"),
        web!("scheduled.weekdayShort.6"),
        web!("scheduled.weekdayShort.7"),
    ][i % 7]
}
fn on_weekday(i: usize) -> &'static str {
    [
        web!("scheduled.onWeekday.1"),
        web!("scheduled.onWeekday.2"),
        web!("scheduled.onWeekday.3"),
        web!("scheduled.onWeekday.4"),
        web!("scheduled.onWeekday.5"),
        web!("scheduled.onWeekday.6"),
        web!("scheduled.onWeekday.7"),
    ][i % 7]
}
/// "tomorrow at 9:00", "on Monday, 30 November at 9:00": inside a sentence.
pub(crate) fn when_phrase(at: Timestamp, now: Timestamp, zone: &TimeZone) -> String {
    let time = clock::clock_label(at, zone);
    let day = clock::wall(at, zone).date;
    match clock::ordinal(day) - clock::ordinal(clock::wall(now, zone).date) {
        0 => tr_fmt!("dziś o {}", "today at {}", "heute um {}", time),
        1 => tr_fmt!("jutro o {}", "tomorrow at {}", "morgen um {}", time),
        _ => {
            let date = clock::day_month(day, language::current());
            let on = on_weekday(clock::weekday(day));
            tr_fmt!("{} {} o {}", "{}, {} at {}", "{}, {} um {}", on, date, time)
        }
    }
}
/// A button of the picker's card and the lists around it: the label with
/// 14 px either side.
pub(crate) fn button_width(label: &str) -> u32 {
    width(label, 13) + 28
}
/// Paints a card's button: 0 primary, 1 secondary; `dim` while it cannot be
/// pressed.
pub(crate) fn button(s: &mut Surface, r: Rect, label: &str, style: u8, focused: bool, dim: bool) {
    let (bg, ink) = match style {
        0 => (BRAND, ON_BRAND),
        _ => (OVER, INK),
    };
    s.rounded(r, 8, bg);
    if style == 1 {
        s.border(r, 8, 1, LINE)
    }
    if focused {
        s.border(r, 8, 1, LILAC)
    }
    let x = r.x + (r.width.saturating_sub(width(label, 13)) / 2) as i32;
    let ink = if dim { DIM } else { ink };
    s.with_clip(r, |s| {
        draw(s, x, r.y + centred(13, r.height), label, 13, ink)
    });
}
/// "Dziś, 18:00", "Jutro, 9:00", "Poniedziałek, 9:00", "12 gru, 9:00": the
/// chosen time in the field, as the web's chip names it.
pub(crate) fn when_label(at: Timestamp, now: Timestamp, zone: &TimeZone) -> String {
    let time = clock::clock_label(at, zone);
    let day = clock::wall(at, zone).date;
    let ahead = clock::ordinal(day) - clock::ordinal(clock::wall(now, zone).date);
    match ahead {
        0 => tr_fmt!("Dziś, {}", "Today, {}", "Heute, {}", time),
        1 => tr_fmt!("Jutro, {}", "Tomorrow, {}", "Morgen, {}", time),
        2..7 => {
            let i = clock::weekday(day);
            let name = match language::current() {
                language::Locale::Pl => clock::PL_WEEKDAYS[i],
                language::Locale::En => clock::EN_WEEKDAYS[i],
                language::Locale::De => clock::DE_WEEKDAYS[i],
            };
            let mut chars = name.chars();
            let first: String = chars
                .next()
                .into_iter()
                .flat_map(char::to_uppercase)
                .collect();
            format!("{first}{}, {time}", chars.as_str())
        }
        _ => format!("{}, {time}", short_date(day)),
    }
}
/// "30 lis", "30 Nov", "30. Nov.": the day and the short month, as the
/// browser writes them in each language.
pub(crate) fn short_date(day: Date) -> String {
    const PL: [&str; 12] = [
        "sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru",
    ];
    const EN: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sept", "Oct", "Nov", "Dec",
    ];
    const DE: [&str; 12] = [
        "Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.",
        "Dez.",
    ];
    let i = (day.month().clamp(1, 12) - 1) as usize;
    match language::current() {
        language::Locale::Pl => format!("{} {}", day.day(), PL[i]),
        language::Locale::En => format!("{} {}", day.day(), EN[i]),
        language::Locale::De => format!("{}. {}", day.day(), DE[i]),
    }
}
impl Picker {
    /// Opens on `initial`, or tomorrow at 9:00.
    pub(crate) fn schedule(
        zone: TimeZone,
        fixed: Option<Timestamp>,
        initial: Option<Timestamp>,
    ) -> Self {
        let now = fixed.unwrap_or_else(Timestamp::now);
        let (day, time) = match initial.map(|at| clock::wall(at, &zone)) {
            Some(w) => (w.date, format!("{:02}:{:02}", w.hour, w.minute)),
            None => (
                clock::add_days(clock::wall(now, &zone).date, 1),
                "09:00".into(),
            ),
        };
        Self {
            zone,
            fixed,
            reach: Reach::Schedule,
            view: first_of(day),
            day,
            time: Some(draft(time)),
        }
    }
    pub(crate) fn days(zone: TimeZone, fixed: Option<Timestamp>, day: Date, reach: i64) -> Self {
        Self {
            zone,
            fixed,
            reach: Reach::Days(reach),
            view: first_of(day),
            day,
            time: None,
        }
    }
    /// Opens on `day`, or today when there is none or it is yet to come.
    pub(crate) fn past(zone: TimeZone, fixed: Option<Timestamp>, day: Option<Date>) -> Self {
        let mut it = Self::days(zone, fixed, Date::default(), 0);
        it.reach = Reach::Past;
        let today = it.today();
        it.day = day.filter(|day| it.allowed(*day)).unwrap_or(today);
        it.view = first_of(it.day);
        it
    }
    /// "Grudzień 2026": the month on show, which names the dialog around it.
    pub(crate) fn month(&self) -> String {
        clock::month_title(self.view.year(), self.view.month(), language::current())
    }
    pub(crate) fn now(&self) -> Timestamp {
        self.fixed.unwrap_or_else(Timestamp::now)
    }
    pub(crate) fn today(&self) -> Date {
        clock::wall(self.now(), &self.zone).date
    }
    fn last(&self) -> Date {
        match self.reach {
            Reach::Schedule => clock::last_allowed_day(self.now(), &self.zone),
            Reach::Days(n) => clock::add_days(self.today(), n),
            Reach::Past => self.today(),
        }
    }
    fn first(&self) -> Date {
        match self.reach {
            Reach::Schedule | Reach::Days(_) => self.today(),
            // Whole months, long before there was anything to copy.
            Reach::Past => Date::constant(1970, 1, 1),
        }
    }
    pub(crate) fn allowed(&self, day: Date) -> bool {
        let d = clock::ordinal(day);
        clock::ordinal(self.first()) <= d && d <= clock::ordinal(self.last())
    }
    pub(crate) fn can_back(&self) -> bool {
        clock::ordinal(self.view) > clock::ordinal(first_of(self.first()))
    }
    pub(crate) fn can_on(&self) -> bool {
        clock::ordinal(self.view) < clock::ordinal(first_of(self.last()))
    }
    pub(crate) fn shift(&mut self, by: i64) {
        if (by < 0 && self.can_back()) || (by > 0 && self.can_on()) {
            self.view = first_of(clock::add_days(clock::add_days(self.view, 14), by * 30));
        }
    }
    /// Chooses a day, moving the month along when it lies in another.
    pub(crate) fn choose(&mut self, day: Date) -> bool {
        if !self.allowed(day) {
            return false;
        }
        self.day = day;
        self.view = first_of(day);
        true
    }
    pub(crate) fn clock(&self) -> Option<(i8, i8)> {
        read_time(&self.time.as_ref()?.body)
    }
    /// The chosen instant; a time skipped by a change of season lands after it.
    pub(crate) fn at(&self) -> Option<Timestamp> {
        let (h, m) = self.clock()?;
        clock::instant_at(self.day, h, m, &self.zone)
    }
    /// The send time, or what is wrong with it now.
    pub(crate) fn checked(&self) -> Result<Timestamp, &'static str> {
        let Some(at) = self.at() else {
            return Err(web!("composer.schedule.noTime"));
        };
        match clock::problem(at, self.now()) {
            None => Ok(at),
            Some(Problem::TooFar) => Err(web!("composer.schedule.tooFar")),
            Some(Problem::Past | Problem::TooSoon) => Err(web!("composer.schedule.passed")),
        }
    }
    fn note(&self) -> (String, bool) {
        match self.checked() {
            Ok(at) => (
                format!(
                    "{} {}",
                    tr_fmt!(
                        "Wyjdzie {}.",
                        "It goes out {}.",
                        "Sie wird {} gesendet.",
                        when_phrase(at, self.now(), &self.zone)
                    ),
                    web!("composer.schedule.limit")
                ),
                false,
            ),
            Err(problem) => (problem.into(), true),
        }
    }
    /// Arrows walk the days of the grid; only allowed days take them.
    pub(crate) fn key(&mut self, part: Part, key: Key) -> bool {
        match (part, key) {
            (Part::Grid, Key::Left | Key::Right | Key::Up | Key::Down) => {
                let step = match key {
                    Key::Left => -1,
                    Key::Right => 1,
                    Key::Up => -7,
                    _ => 7,
                };
                self.choose(clock::add_days(self.day, step));
                true
            }
            (Part::Grid | Part::Prev | Part::Next, Key::PageUp | Key::PageDown) => {
                self.shift(if key == Key::PageUp { -1 } else { 1 });
                true
            }
            (Part::Time, Key::Up | Key::Down) => {
                let (h, m) = self.clock().unwrap_or((9, 0));
                let step = if key == Key::Up { 15 } else { -15 };
                let total = (i32::from(h) * 60 + i32::from(m) + step).rem_euclid(1440);
                self.time = Some(draft(format!("{:02}:{:02}", total / 60, total % 60)));
                true
            }
            _ => false,
        }
    }
    /// Typing into the time: digits and a colon, at most five characters.
    pub(crate) fn text(&mut self, value: &str) {
        if let Some(t) = &mut self.time {
            let clean: String = value
                .chars()
                .map(|c| if c == '.' { ':' } else { c })
                .filter(|c| c.is_ascii_digit() || *c == ':')
                .collect();
            t.insert_limited(&clean, 5);
        }
    }
    pub(crate) fn edit(&mut self, key: Key) {
        if let Some(t) = &mut self.time {
            if key == Key::SelectAll {
                t.anchor = Some(0);
                t.caret = t.body.len();
            } else {
                t.edit(key)
            }
        }
    }
    fn rows(&self) -> u32 {
        let lead = clock::weekday(self.view) as i64;
        ((lead + month_length(self.view) + 6) / 7) as u32
    }
    fn grid_height(&self) -> u32 {
        LABELS + self.rows() * (CELL + 2)
    }
    /// Height of the head and the grid, and with a time its row and note.
    pub(crate) fn height(&self, w: u32) -> u32 {
        let base = HEAD + GAP + self.grid_height();
        if self.time.is_none() {
            return base;
        }
        let lines = wrap(&self.note().0, 13, w.max(1)).count() as u32;
        base + GAP + TIME + GAP + lines.max(1) * LINE_H
    }
    fn cells(&self, r: Rect) -> impl Iterator<Item = (Date, Rect)> + '_ {
        let col = r.width.saturating_sub(12) / 7;
        let top = r.y + (HEAD + GAP + LABELS) as i32;
        let lead = clock::weekday(self.view) as i64;
        (0..month_length(self.view)).map(move |i| {
            let n = lead + i;
            let rect = Rect::new(
                r.x + (n % 7) as i32 * (col + 2) as i32,
                top + (n / 7) as i32 * (CELL + 2) as i32,
                col,
                CELL,
            );
            (clock::add_days(self.view, i), rect)
        })
    }
    fn prev_rect(r: Rect) -> Rect {
        Rect::new(r.x + r.width as i32 - 62, r.y, 30, HEAD)
    }
    fn next_rect(r: Rect) -> Rect {
        Rect::new(r.x + r.width as i32 - 30, r.y, 30, HEAD)
    }
    pub(crate) fn time_rect(&self, r: Rect) -> Rect {
        let zone = width(&self.zone_name(), 12) + 8;
        Rect::new(
            r.x,
            r.y + (HEAD + GAP + self.grid_height() + GAP) as i32,
            r.width.saturating_sub(zone),
            TIME,
        )
    }
    fn zone_name(&self) -> String {
        self.zone.iana_name().unwrap_or("UTC").replace('_', " ")
    }
    pub(crate) fn hit(&self, r: Rect, x: i32, y: i32) -> Option<Hit> {
        if Self::prev_rect(r).contains(x, y) {
            return Some(Hit::Part(Part::Prev));
        }
        if Self::next_rect(r).contains(x, y) {
            return Some(Hit::Part(Part::Next));
        }
        if self.time.is_some() && self.time_rect(r).contains(x, y) {
            return Some(Hit::Part(Part::Time));
        }
        self.cells(r)
            .find(|(_, cell)| cell.contains(x, y))
            .map(|(day, _)| Hit::Day(day))
    }
    pub(crate) fn draw(&self, s: &mut Surface, r: Rect, focus: Option<Part>) {
        draw(s, r.x, r.y + centred(15, HEAD), &self.month(), 15, INK);
        for (part, rect, icon, on) in [
            (Part::Prev, Self::prev_rect(r), "caretL", self.can_back()),
            (Part::Next, Self::next_rect(r), "caretR", self.can_on()),
        ] {
            if focus == Some(part) {
                s.rounded(rect, 6, OVER);
                s.border(rect, 6, 1, LILAC);
            }
            let color = if !on {
                LINE
            } else if focus == Some(part) {
                INK
            } else {
                DIM
            };
            stellarr_ui::icons::draw(s, icon, rect.x + 7, rect.y + 7, 16, color);
        }
        let col = r.width.saturating_sub(12) / 7;
        let labels = r.y + (HEAD + GAP) as i32;
        for i in 0..7 {
            let name = weekday_short(i);
            let x = r.x
                + i as i32 * (col + 2) as i32
                + (col.saturating_sub(width(name, 11)) / 2) as i32;
            draw(s, x, labels + 5, name, 11, DIM);
        }
        let today = self.today();
        for (day, cell) in self.cells(r) {
            let chosen = day == self.day;
            if chosen {
                s.rounded(cell, 6, BRAND);
                if focus == Some(Part::Grid) {
                    s.border(cell, 6, 1, LILAC);
                }
            } else if day == today {
                s.border(cell, 6, 1, DIM);
            }
            let label = day.day().to_string();
            let color = if chosen {
                ON_BRAND
            } else if self.allowed(day) {
                INK
            } else {
                LINE
            };
            let x = cell.x + (cell.width.saturating_sub(width(&label, 13)) / 2) as i32;
            draw(s, x, cell.y + 8, &label, 13, color);
        }
        let Some(time) = &self.time else { return };
        let field = self.time_rect(r);
        let focused = focus == Some(Part::Time);
        s.rounded(field, 8, FIELD);
        s.border(field, 8, 1, if focused { LILAC } else { LINE });
        s.with_clip(field, |s| {
            if focused && time.anchor.is_some() && !time.body.is_empty() {
                s.fill(
                    Rect::new(field.x + 12, field.y + 9, width(&time.body, 14), 20),
                    BRAND,
                );
            }
            draw(s, field.x + 12, field.y + 10, &time.body, 14, INK);
            if focused {
                let caret = caret_x(&time.body, 14, time.caret) as i32;
                s.fill(Rect::new(field.x + 12 + caret, field.y + 9, 1, 20), LILAC);
            }
        });
        let zone = self.zone_name();
        draw(
            s,
            r.x + r.width as i32 - width(&zone, 12) as i32,
            field.y + centred(12, TIME),
            &zone,
            12,
            DIM,
        );
        let (note, problem) = self.note();
        let mut y = field.y + (TIME + GAP) as i32;
        for line in wrap(&note, 13, r.width.max(1)) {
            draw(s, r.x, y + 1, line, 13, if problem { RED } else { DIM });
            y += LINE_H as i32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn warsaw() -> TimeZone {
        TimeZone::get("Europe/Warsaw").unwrap()
    }
    fn at(value: &str) -> Timestamp {
        value.parse().unwrap()
    }
    #[test]
    fn opens_tomorrow_at_nine_and_keeps_thirty_days() {
        crate::language::sign_in(crate::language::Locale::Pl);
        // Thursday 26 November 2026, 16:30 in Warsaw.
        let now = at("2026-11-26T15:30:00Z");
        let mut p = Picker::schedule(warsaw(), Some(now), None);
        assert_eq!(p.day, jiff_date(2026, 11, 27));
        assert_eq!(clock::utc_minute(p.checked().unwrap()), "2026-11-27 08:00");
        assert_eq!(p.note().0, "Wyjdzie jutro o 9:00. Najpóźniej za 30 dni.");
        assert!(!p.choose(jiff_date(2026, 11, 25)));
        assert!(p.choose(jiff_date(2026, 12, 26)));
        assert!(!p.choose(jiff_date(2026, 12, 27)));
        assert_eq!(p.view, jiff_date(2026, 12, 1));
        p.shift(1);
        assert_eq!(p.view, jiff_date(2026, 12, 1));
        p.shift(-1);
        p.shift(-1);
        assert_eq!(p.view, jiff_date(2026, 11, 1));
        p.choose(jiff_date(2026, 11, 26));
        p.time = Some(draft("16:30".into()));
        assert_eq!(p.checked(), Err(web!("composer.schedule.passed")));
        p.time = Some(draft("16:32".into()));
        assert!(p.checked().is_ok());
        p.time = Some(draft("25:00".into()));
        assert_eq!(p.checked(), Err(web!("composer.schedule.noTime")));
        p.choose(jiff_date(2026, 12, 26));
        p.time = Some(draft("16:31".into()));
        assert_eq!(p.checked(), Err(web!("composer.schedule.tooFar")));
        p.choose(jiff_date(2026, 11, 30));
        p.time = Some(draft("9:00".into()));
        assert_eq!(
            p.note().0,
            "Wyjdzie w poniedziałek 30 listopada o 9:00. Najpóźniej za 30 dni."
        );
    }
    #[test]
    fn the_chip_names_the_time_as_the_web_does() {
        // Thursday 26 November 2026, 16:30 in Warsaw.
        let now = at("2026-11-26T15:30:00Z");
        let label = |utc: &str| when_label(at(utc), now, &warsaw());
        crate::language::sign_in(crate::language::Locale::Pl);
        assert_eq!(label("2026-11-26T17:00:00Z"), "Dziś, 18:00");
        assert_eq!(label("2026-11-27T08:00:00Z"), "Jutro, 9:00");
        assert_eq!(label("2026-11-30T08:05:00Z"), "Poniedziałek, 9:05");
        assert_eq!(label("2026-12-03T08:00:00Z"), "3 gru, 9:00");
        crate::language::sign_in(crate::language::Locale::En);
        assert_eq!(label("2026-11-27T08:00:00Z"), "Tomorrow, 9:00");
        assert_eq!(label("2026-12-01T08:00:00Z"), "Tuesday, 9:00");
        assert_eq!(label("2026-12-24T08:00:00Z"), "24 Dec, 9:00");
        crate::language::sign_in(crate::language::Locale::De);
        assert_eq!(label("2026-11-26T17:00:00Z"), "Heute, 18:00");
        assert_eq!(label("2026-12-24T08:00:00Z"), "24. Dez., 9:00");
        crate::language::sign_in(crate::language::Locale::Pl);
    }
    fn jiff_date(y: i16, m: i8, d: i8) -> Date {
        Date::new(y, m, d).unwrap()
    }
    #[test]
    fn warsaw_seasons_in_the_grid() {
        crate::language::sign_in(crate::language::Locale::En);
        let now = at("2026-03-20T10:00:00Z");
        let mut p = Picker::schedule(warsaw(), Some(now), None);
        p.choose(jiff_date(2026, 3, 29));
        p.time = Some(draft("02:30".into()));
        // The skipped half hour goes out at 3:30, and the note says so.
        assert_eq!(clock::utc_minute(p.at().unwrap()), "2026-03-29 01:30");
        assert!(p.note().0.contains("on Sunday, 29 March at 3:30"));
        let now = at("2026-10-20T10:00:00Z");
        let mut p = Picker::schedule(warsaw(), Some(now), None);
        p.choose(jiff_date(2026, 10, 25));
        p.time = Some(draft("02:30".into()));
        assert_eq!(clock::utc_minute(p.at().unwrap()), "2026-10-25 00:30");
        // Arrows walk across a month and a change of season.
        p.key(Part::Grid, Key::Down);
        assert_eq!(p.day, jiff_date(2026, 11, 1));
        assert_eq!(p.view, jiff_date(2026, 11, 1));
        assert_eq!(clock::utc_minute(p.at().unwrap()), "2026-11-01 01:30");
        p.key(Part::Time, Key::Down);
        assert_eq!(p.time.as_ref().unwrap().body, "02:15");
        crate::language::sign_in(crate::language::Locale::Pl);
    }
    #[test]
    fn a_past_day_is_picked_up_to_today() {
        let now = at("2026-11-26T15:30:00Z");
        let mut p = Picker::past(warsaw(), Some(now), None);
        assert_eq!((p.day, p.can_on()), (jiff_date(2026, 11, 26), false));
        assert!(!p.choose(jiff_date(2026, 11, 27)));
        assert!(p.choose(jiff_date(2024, 2, 29)));
        p.shift(-1);
        assert_eq!(p.view, jiff_date(2024, 1, 1));
        assert!(p.key(Part::Grid, Key::Right));
        assert_eq!(p.day, jiff_date(2024, 3, 1));
        // A day to come, such as one typed in, is not opened on.
        let p = Picker::past(warsaw(), Some(now), Some(jiff_date(2027, 1, 1)));
        assert_eq!(p.day, jiff_date(2026, 11, 26));
    }
    #[test]
    fn grid_starts_on_monday_and_hits_each_day() {
        crate::language::sign_in(crate::language::Locale::De);
        let now = at("2026-11-26T15:30:00Z");
        let p = Picker::days(warsaw(), Some(now), jiff_date(2026, 11, 28), 365);
        assert_eq!(weekday_short(0), "Mo");
        let r = Rect::new(10, 20, 292, 400);
        // November 2026 starts on a Sunday: six rows, the first day in the last column.
        assert_eq!(p.rows(), 6);
        let (first, cell) = p.cells(r).next().unwrap();
        assert_eq!(first, jiff_date(2026, 11, 1));
        assert_eq!(p.hit(r, cell.x + 3, cell.y + 3), Some(Hit::Day(first)));
        assert!(cell.x > r.x + 200);
        assert_eq!(p.height(292), HEAD + GAP + LABELS + 6 * (CELL + 2));
        assert_eq!(
            p.hit(r, r.x + r.width as i32 - 10, r.y + 10),
            Some(Hit::Part(Part::Next))
        );
        assert!(p.allowed(clock::add_days(p.today(), 365)));
        assert!(!p.allowed(clock::add_days(p.today(), 366)));
        crate::language::sign_in(crate::language::Locale::Pl);
    }
}
