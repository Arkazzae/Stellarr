//! A day from a month grid and a time, in the reader's zone, as the web's
//! schedule picker and the event sheet's day picker draw them. Monday comes
//! first in every language. Days out of reach cannot be chosen: those before
//! today for a message or an event, those to come for a day to look back to.
//! The note says when a message goes out or why it cannot.
use super::*;
use crate::accessibility::{Snapshot, Target};
use crate::controls::{Place, Screen};
use crate::lines::{Exact, px, text_y};
use accesskit::{Action, AriaCurrent, Node, Role, Toggled};
use stellarr_client::chat_ops::agenda::clock::{self, Date, Problem, TimeZone, Timestamp};
use stellarr_ui::text::{Face, in_input};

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
    /// A finger works it (`pointer: coarse`): taller days and time.
    coarse: bool,
}
/// The month's name between its arrows, and an arrow.
const HEAD: u32 = 30;
/// What the head, the grid, the time and the note stand apart.
const GAP: u32 = 12;
/// Between two days, both ways.
const SPACE: u32 = 2;
/// The weekdays' line, in hundredths of a pixel, and what is over and under
/// it.
const WEEKDAY: i32 = 1760;
const OVER_WEEKDAY: i32 = 400;
/// From the top of the weekdays to the days.
const LABELS: i32 = WEEKDAY + 2 * OVER_WEEKDAY + 100 * SPACE as i32;
/// The time zone's distance from the time.
const BESIDE: u32 = 8;
/// The note is 13 px at 1.45, in hundredths of a pixel.
const NOTE: Face = Face::regular(13);
const NOTE_LINE: i32 = 1885;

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
    Draft::kept(&body)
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
/// "poniedziałek, 30 listopada 2026".
fn day_name(day: Date) -> String {
    let weekday = super::queue::weekday_name(day);
    let date = clock::day_month(day, language::current());
    format!("{weekday}, {date} {}", day.year())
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
            coarse: false,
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
            coarse: false,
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
    /// The picker for a finger, or for a mouse.
    pub(crate) fn touch(self, coarse: bool) -> Self {
        Self { coarse, ..self }
    }
    /// Sets it for a finger, or for a mouse, once it is open.
    pub(crate) fn set_touch(&mut self, coarse: bool) {
        self.coarse = coarse
    }
    fn cell(&self) -> u32 {
        if self.coarse { 40 } else { 32 }
    }
    fn time_height(&self) -> u32 {
        if self.coarse { 44 } else { 38 }
    }
    /// How tall a button of `tall` px is under it.
    pub(crate) fn button(&self, tall: u32) -> u32 {
        let touch = self.coarse;
        Screen {
            touch,
            ..Screen::of(0, 0)
        }
        .button(tall)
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
    /// The part takes a press now: a month's arrow with days to show.
    pub(crate) fn can(&self, part: Part) -> bool {
        match part {
            Part::Prev => self.can_back(),
            Part::Next => self.can_on(),
            _ => true,
        }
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
        self.show(day);
        true
    }
    /// Opens on `day` anew, also on one that can no longer be chosen.
    pub(super) fn show(&mut self, day: Date) {
        self.day = day;
        self.view = first_of(day);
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
    pub(super) fn note(&self) -> (String, bool) {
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
    fn grid_height(&self) -> i32 {
        LABELS + 100 * (self.rows() * (self.cell() + SPACE) - SPACE) as i32
    }
    /// Height of the head and the grid, and with a time its row and note, in
    /// hundredths of a pixel.
    pub(super) fn exact_height(&self, w: u32) -> i32 {
        let base = 100 * (HEAD + GAP) as i32 + self.grid_height();
        if self.time.is_none() {
            return base;
        }
        let lines = NOTE.line_count(&self.note().0, w.max(1)).max(1);
        base + 100 * (GAP + self.time_height() + GAP) as i32 + lines as i32 * NOTE_LINE
    }
    /// The whole pixels that takes.
    pub(crate) fn height(&self, w: u32) -> u32 {
        (self.exact_height(w) as u32).div_ceil(100)
    }
    /// Column `i` of the seven that share `area`.
    fn column(area: Exact, i: i32) -> Exact {
        let space = 100 * SPACE as i32;
        let [left, next] = [i, i + 1].map(|i| i * (area.w + space) / 7);
        Exact {
            x: area.x + left,
            w: (next - space - left).max(0),
            ..area
        }
    }
    fn cells(&self, area: Exact) -> impl Iterator<Item = (Date, Exact)> + '_ {
        let top = area.y + 100 * (HEAD + GAP) as i32 + LABELS;
        let lead = clock::weekday(self.view) as i64;
        let high = self.cell();
        (0..month_length(self.view)).map(move |i| {
            let n = (lead + i) as i32;
            let cell = Exact {
                y: top + n / 7 * 100 * (high + SPACE) as i32,
                h: 100 * high as i32,
                ..Self::column(area, n % 7)
            };
            (clock::add_days(self.view, i), cell)
        })
    }
    /// An arrow, whose left edge is `back` px before the right one's end.
    fn arrow(area: Exact, back: i32) -> Rect {
        let arrow = Exact {
            x: area.x + area.w - 100 * back,
            w: 3000,
            h: 100 * HEAD as i32,
            ..area
        };
        arrow.rect()
    }
    pub(crate) fn prev_rect(area: Exact) -> Rect {
        Self::arrow(area, 62)
    }
    pub(crate) fn next_rect(area: Exact) -> Rect {
        Self::arrow(area, 30)
    }
    /// The weekdays and the days under them.
    fn grid(&self, area: Exact) -> Exact {
        Exact {
            y: area.y + 100 * (HEAD + GAP) as i32,
            h: self.grid_height(),
            ..area
        }
    }
    /// The line of the weekdays' letters.
    fn weekdays(&self, area: Exact) -> Exact {
        Exact {
            y: self.grid(area).y + OVER_WEEKDAY,
            h: WEEKDAY,
            ..area
        }
    }
    fn time_field(&self, area: Exact) -> Exact {
        let zone = width(&self.zone_name(), 12) + BESIDE;
        let grid = self.grid(area);
        Exact {
            y: grid.y + grid.h + 100 * GAP as i32,
            w: (area.w - 100 * zone as i32).max(0),
            h: 100 * self.time_height() as i32,
            ..area
        }
    }
    fn zone_name(&self) -> String {
        self.zone.iana_name().unwrap_or("UTC").replace('_', " ")
    }
    /// Where its parts stand in `area`, the days as one.
    pub(crate) fn parts(&self, area: Exact) -> [(Part, Rect); 4] {
        [
            (Part::Prev, Self::prev_rect(area)),
            (Part::Next, Self::next_rect(area)),
            (Part::Grid, self.grid(area).rect()),
            (Part::Time, self.time_field(area).rect()),
        ]
    }
    /// The chosen day as the web names the grid's focused button:
    /// "poniedziałek, 30 listopada 2026".
    pub(crate) fn day_name(&self) -> String {
        day_name(self.day)
    }
    /// The days in `area` for a reader, as the web's grid has them: a group
    /// named by the month with a button for each. Only the chosen day takes
    /// the keyboard, `focused` when it is there; a press on another chooses
    /// it. The group has the keyboard itself while that day is in another
    /// month. `at` gives the target of a day, and of the group for None.
    pub(super) fn read_days(
        &self,
        tree: &mut Snapshot,
        area: Exact,
        focused: bool,
        at: impl Fn(Option<Date>) -> Target,
    ) {
        let away = first_of(self.day) != self.view;
        let mut grid = Node::new(Role::Group);
        grid.set_label(self.month());
        if away {
            grid.add_action(Action::Focus);
        }
        tree.push(at(None), self.grid(area).rect(), grid, focused && away);
        let outer = tree.enter();
        let today = self.today();
        for (day, cell) in self.cells(area) {
            let (chosen, name) = (day == self.day, day_name(day));
            let held = focused && chosen;
            let node = tree.control(at(Some(day)), cell.rect(), Role::Button, &name, held);
            node.set_toggled(Toggled::from(chosen));
            if !chosen {
                node.remove_action(Action::Focus);
            }
            if day == today {
                node.set_aria_current(AriaCurrent::Date);
            }
            if !self.allowed(day) {
                node.set_disabled();
            }
        }
        tree.leave(outer);
    }
    pub(crate) fn hit(&self, area: Exact, x: i32, y: i32) -> Option<Hit> {
        if Self::prev_rect(area).contains(x, y) {
            return Some(Hit::Part(Part::Prev));
        }
        if Self::next_rect(area).contains(x, y) {
            return Some(Hit::Part(Part::Next));
        }
        if self.time.is_some() && self.time_field(area).rect().contains(x, y) {
            return Some(Hit::Part(Part::Time));
        }
        self.cells(area)
            .find(|(_, cell)| cell.rect().contains(x, y))
            .map(|(day, _)| Hit::Day(day))
    }
}

impl ChatScene {
    /// The month with its days in `area`, and with a time its field and the
    /// note under it. `focus` is the part that has the keyboard.
    pub(crate) fn paint_day_picker(
        &self,
        s: &mut Surface,
        p: &Picker,
        area: Exact,
        focus: Option<Part>,
    ) {
        let tones = &self.appearance.tones;
        let hot = |r: Rect| self.pointer.is_some_and(|(x, y)| r.contains(x, y));
        let head = Exact {
            h: 100 * HEAD as i32,
            ..area
        };
        let (left, right) = (px(area.x), px(area.x + area.w));
        Face::new(14, 600).draw(s, left, head.line(14), &p.month(), INK);
        for (part, at, icon, on) in [
            (Part::Prev, Picker::prev_rect(area), "caretL", p.can_back()),
            (Part::Next, Picker::next_rect(area), "caretR", p.can_on()),
        ] {
            let lit = on && hot(at);
            if lit {
                s.rounded(at, 6, OVER);
            }
            if self.keyed(focus == Some(part)) {
                self.rail_ring(s, at, 6, 2, false);
            }
            let color = match (on, lit) {
                (false, _) => self.role_tint(6, 89),
                (_, true) => INK,
                _ => DIM,
            };
            stellarr_ui::icons::draw(s, icon, at.x + 7, at.y + 7, 16, color);
        }
        let weekdays = p.weekdays(area);
        let face = Face::regular(11);
        for i in 0..7 {
            let at = Picker::column(weekdays, i);
            let name = weekday_short(i as usize);
            face.draw_run(s, at.amid(face, name), at.line(11), name, DIM);
        }
        let today = p.today();
        for (day, at) in p.cells(area) {
            let cell = at.rect();
            let (chosen, open) = (day == p.day, p.allowed(day));
            if chosen {
                s.rounded(cell, 6, BRAND);
            } else if open && hot(cell) {
                s.rounded(cell, 6, OVER);
            }
            if day == today {
                s.border(cell, 6, 1, tones.line_strong);
            }
            if chosen && self.keyed(focus == Some(Part::Grid)) {
                self.rail_ring(s, cell, 6, 2, false);
            }
            let (face, color) = match (chosen, open) {
                (true, _) => (Face::new(13, 600), ON_BRAND),
                (_, true) => (Face::regular(13), INK),
                _ => (Face::regular(13), self.role_tint(6, 115)),
            };
            let (face, label) = (face.tabular(), day.day().to_string());
            face.draw_run(s, at.amid(face, &label), at.line(13), &label, color);
        }
        let Some(time) = &p.time else { return };
        let row = p.time_field(area);
        let field = row.rect();
        let focused = focus == Some(Part::Time);
        let edge = if focused {
            tones.line_strong
        } else {
            tones.line_subtle
        };
        s.rounded(field, 10, FIELD);
        s.border(field, 10, 1, edge);
        let size = if p.coarse { 16 } else { 14 };
        let face = Face::new(size, 400);
        let (x, y) = (field.x + 13, field.y + in_input(size, field.height));
        let bar = Rect::new(
            x,
            field.y + (field.height as i32 - size as i32 - 6) / 2,
            1,
            size + 6,
        );
        self.kit(Place::Room, ROOM).clock(s, field, 13, size);
        s.with_clip(field, |s| {
            if focused && time.anchor.is_some() && !time.body.is_empty() {
                let all = Rect::new(bar.x, bar.y, face.width(&time.body), bar.height);
                s.fill(all, BRAND);
            }
            face.draw(s, x, y, &time.body, INK);
            if focused {
                let caret = face.caret_left(&time.body, time.caret) as i32;
                s.fill(Rect::new(x + caret, bar.y, bar.width, bar.height), INK);
            }
        });
        let zone = p.zone_name();
        let x = right - width(&zone, 12) as i32;
        draw(s, x, row.line(12), &zone, 12, DIM);
        let (note, problem) = p.note();
        let color = if problem { tones.warn_text } else { DIM };
        let mut top = row.y + row.h + 100 * GAP as i32;
        for line in NOTE.wrap(&note, (right - left).max(1) as u32) {
            NOTE.draw(s, left, text_y(13, top, NOTE_LINE), line, color);
            top += NOTE_LINE;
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
    /// The web's card over a field stands on its foot and is 396.45 px tall:
    /// it starts between two pixels, and so does everything in it.
    #[test]
    fn a_card_that_stands_on_its_foot_keeps_its_fractions() {
        crate::language::sign_in(crate::language::Locale::Pl);
        let now = at("2026-12-21T11:00:00Z");
        let p = Picker::schedule(warsaw(), Some(now), None);
        let card = when::Card::new(&p, 880, 320, |tall| 68_700 - tall);
        assert_eq!((card.frame.y, card.frame.height), (291, 396));
        assert_eq!(card.confirm.y + card.confirm.height as i32, 687 - 15);
        let first = p.cells(card.area).next().unwrap().1.rect();
        assert_eq!((Picker::prev_rect(card.area).y, first.y), (306, 375));
        // Where the web has the weekdays' line, too.
        let weekdays = p.weekdays(card.area);
        assert_eq!((weekdays.y, weekdays.h), (35_155, WEEKDAY));
        // A finger's buttons are taller, and the card grows by as much.
        let card = when::Card::new(&p.touch(true), 880, 320, |tall| 68_700 - tall);
        assert_eq!((card.confirm.height, card.cancel.height), (44, 44));
        assert_eq!(card.confirm.y + 44, 687 - 15);
        assert!(card.area.y + card.area.h < 100 * card.confirm.y);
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
        let (first, cell) = p.cells(r.into()).next().unwrap();
        let cell = cell.rect();
        assert_eq!(first, jiff_date(2026, 11, 1));
        assert_eq!(
            p.hit(r.into(), cell.x + 3, cell.y + 3),
            Some(Hit::Day(first))
        );
        assert!(cell.x > r.x + 200);
        assert_eq!(p.height(292), 30 + 12 + 28 + 6 * 34 - 2);
        // The seven columns fill the width, whatever is left over by seven.
        for wide in 280..=294 {
            let r = Rect::new(10, 20, wide, 400);
            let column = |i| Picker::column(r.into(), i).rect();
            let end = |r: Rect| r.x + r.width as i32;
            assert_eq!((column(0).x, end(column(6))), (r.x, end(r)));
            for i in 0..6 {
                assert_eq!(end(column(i)) + 2, column(i + 1).x);
            }
        }
        // A finger gets days of 40 px.
        let tall = Picker::days(warsaw(), Some(now), jiff_date(2026, 11, 28), 365).touch(true);
        assert_eq!(tall.cells(r.into()).next().unwrap().1.h, 4000);
        assert_eq!(tall.height(292), 30 + 12 + 28 + 6 * 42 - 2);
        assert_eq!(
            p.hit(r.into(), r.x + r.width as i32 - 10, r.y + 10),
            Some(Hit::Part(Part::Next))
        );
        assert!(p.allowed(clock::add_days(p.today(), 365)));
        assert!(!p.allowed(clock::add_days(p.today(), 366)));
        crate::language::sign_in(crate::language::Locale::Pl);
    }
}
