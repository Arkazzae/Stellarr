//! The send button's **Wyślij później** menu, as the web's composer opens
//! it with a right click or the menu key on the send button: this evening
//! while there is still time to write, tomorrow morning, next Monday
//! morning unless that is tomorrow anyway, then **Wybierz termin…**, which
//! opens the schedule popover on the draft's time.
//!
//! It is the web's titled `ContextMenu`: the name over the items, a short
//! date on the right of a row, one highlight that the pointer and the arrows
//! share, starting on the first item, and Escape or a press beside it
//! closing it.
use super::picker::{self, short_date};
use super::*;
use stellarr_client::chat_ops::agenda::clock::{self, Date, TimeZone, Timestamp};
use stellarr_ui::text::centred;

/// The web's `schedulePresets`: today at 18:00 while the hour is before 17,
/// tomorrow at 9:00, and Monday at 9:00 unless today is Sunday.
pub(crate) fn presets(now: Timestamp, zone: &TimeZone) -> Vec<(Preset, Timestamp)> {
    let today = clock::wall(now, zone);
    let at = |day: Date, hour: i8| clock::instant_at(day, hour, 0, zone);
    let weekday = clock::weekday(today.date);
    [
        (today.hour < 17)
            .then(|| at(today.date, 18).map(|t| (Preset::Today, t)))
            .flatten(),
        at(clock::add_days(today.date, 1), 9).map(|t| (Preset::Tomorrow, t)),
        (weekday != 6)
            .then(|| at(clock::add_days(today.date, 7 - weekday as i64), 9))
            .flatten()
            .map(|t| (Preset::Monday, t)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Preset {
    Today,
    Tomorrow,
    Monday,
}

/// What a row of the menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    /// Gives the draft this time.
    At(Timestamp),
    /// Opens the schedule popover on the draft's time.
    Pick,
}

/// What an event did to the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Open,
    Closed,
    Chosen(Item),
}

struct Row {
    item: Item,
    label: String,
    detail: Option<String>,
}

pub(crate) struct SendMenu {
    /// The send button's right edge and top, where the web opens it.
    at: (i32, i32),
    rows: Vec<Row>,
    /// The one highlighted row; the pointer moves it too.
    pub cursor: usize,
    down: Option<usize>,
}

/// The card, its title and each row; `None` stands for the rule before
/// **Wybierz termin…**.
pub(crate) struct Layout {
    pub card: Rect,
    pub title: Rect,
    pub rows: Vec<(Rect, Option<usize>)>,
}

const PAD: i32 = 5;
const TITLE: u32 = 26;
const RULE: u32 = 11;

impl SendMenu {
    /// The menu for a send button `send`, with the presets of `now`.
    pub(crate) fn new(send: Rect, now: Timestamp, zone: &TimeZone) -> Self {
        let mut rows: Vec<Row> = presets(now, zone)
            .into_iter()
            .map(|(preset, at)| {
                let day = clock::wall(at, zone).date;
                let detail = match preset {
                    Preset::Today => None,
                    Preset::Tomorrow => Some(picker::weekday_short(clock::weekday(day)).into()),
                    Preset::Monday => Some(short_date(day)),
                };
                Row {
                    item: Item::At(at),
                    label: picker::when_label(at, now, zone),
                    detail,
                }
            })
            .collect();
        rows.push(Row {
            item: Item::Pick,
            label: web!("composer.schedule.pick").into(),
            detail: None,
        });
        Self {
            at: (send.x + send.width as i32, send.y),
            rows,
            cursor: 0,
            down: None,
        }
    }
    #[cfg(test)]
    pub(crate) fn items(&self) -> impl Iterator<Item = (Item, &str)> {
        self.rows.iter().map(|r| (r.item, r.label.as_str()))
    }
    /// Opened at the send button's right edge and top, flipped against the
    /// window's edges as the web's menu is: up and to the left of it.
    pub(crate) fn layout(&self, window: (u32, u32), coarse: bool) -> Layout {
        let item_h: u32 = if coarse { 44 } else { 34 };
        let widest = self
            .rows
            .iter()
            .map(|r| {
                let detail = match (&r.detail, r.item) {
                    (Some(d), _) => 12 + width(d, 12),
                    (None, Item::Pick) => 12 + 15,
                    _ => 0,
                };
                width(&r.label, 14) + detail
            })
            .chain([width(web!("composer.schedule.menu"), 12)])
            .max()
            .unwrap_or(0);
        let w = (widest + 18 + 2 * PAD as u32).clamp(188, 260);
        let h = 2 * PAD as u32 + TITLE + RULE + item_h * self.rows.len() as u32;
        let (x, y) = self.at;
        let left = if x + w as i32 + 8 > window.0 as i32 {
            (x - w as i32).max(8)
        } else {
            x
        };
        let top = if y + h as i32 + 8 > window.1 as i32 {
            (y - h as i32).max(8)
        } else {
            y
        };
        let card = Rect::new(left, top, w, h);
        let inner = w - 2 * PAD as u32;
        let title = Rect::new(left + PAD, top + PAD, inner, TITLE);
        let mut y = title.y + TITLE as i32;
        let last = self.rows.len() - 1;
        let mut rows = Vec::with_capacity(self.rows.len() + 1);
        for i in 0..self.rows.len() {
            if i == last {
                rows.push((Rect::new(left + PAD, y, inner, RULE), None));
                y += RULE as i32;
            }
            rows.push((Rect::new(left + PAD, y, inner, item_h), Some(i)));
            y += item_h as i32;
        }
        Layout { card, title, rows }
    }
    fn row_at(layout: &Layout, x: i32, y: i32) -> Option<usize> {
        layout
            .rows
            .iter()
            .find(|(r, i)| i.is_some() && r.contains(x, y))
            .and_then(|(_, i)| *i)
    }
    /// Takes every event while the menu is open; `pointer` is where the
    /// pointer is after it.
    pub(crate) fn event(
        &mut self,
        e: &Event,
        layout: &Layout,
        pointer: Option<(i32, i32)>,
    ) -> Outcome {
        let n = self.rows.len();
        match e {
            Event::Move(x, y) => {
                if let Some(i) = Self::row_at(layout, *x, *y) {
                    self.cursor = i;
                }
            }
            Event::Down => {
                let Some((x, y)) = pointer else {
                    return Outcome::Open;
                };
                if !layout.card.contains(x, y) {
                    return Outcome::Closed;
                }
                self.down = Self::row_at(layout, x, y);
            }
            Event::Up => {
                let down = self.down.take();
                if let (Some(i), Some((x, y))) = (down, pointer)
                    && Self::row_at(layout, x, y) == Some(i)
                {
                    return Outcome::Chosen(self.rows[i].item);
                }
            }
            Event::Key(Key::Down) => self.cursor = (self.cursor + 1) % n,
            Event::Key(Key::Up) => self.cursor = (self.cursor + n - 1) % n,
            Event::Key(Key::Home) => self.cursor = 0,
            Event::Key(Key::End) => self.cursor = n - 1,
            Event::Key(Key::Enter | Key::Submit) => {
                return Outcome::Chosen(self.rows[self.cursor].item);
            }
            Event::Text(t) if t == " " => return Outcome::Chosen(self.rows[self.cursor].item),
            Event::Key(Key::Escape | Key::Menu)
            | Event::Tab { .. }
            | Event::Scroll(_)
            | Event::Blur
            | Event::Secondary => return Outcome::Closed,
            _ => {}
        }
        Outcome::Open
    }
    /// Row `i` as the web's button reads: its label and its short date.
    pub(crate) fn name(&self, i: usize) -> Option<String> {
        let r = self.rows.get(i)?;
        Some(match &r.detail {
            Some(d) => format!("{} {d}", r.label),
            None => r.label.clone(),
        })
    }
}

impl ChatScene {
    /// `.ctx`: the raised surface on the web's pop shadow, the faint title,
    /// the rows with their short dates on the right, the rule, and the
    /// calendar after **Wybierz termin…**.
    pub(crate) fn paint_send_menu(&self, s: &mut Surface, menu: &SendMenu, layout: &Layout) {
        let card = layout.card;
        self.rail_pop_shadow(s, card, 10, 255);
        s.rounded(card, 10, PANEL);
        let t = layout.title;
        draw(s, t.x + 9, t.y + 6, web!("composer.schedule.menu"), 12, DIM);
        for &(r, i) in &layout.rows {
            let Some(i) = i else {
                s.fill(Rect::new(r.x + 4, r.y + 5, r.width - 8, 1), LINE);
                continue;
            };
            let row = &menu.rows[i];
            let on = menu.cursor == i;
            if on {
                s.rounded(r, 6, OVER);
            }
            let mid = r.y + r.height as i32 / 2;
            let end = r.x + r.width as i32 - 9;
            let ink = if on { INK } else { BODY };
            let mut right = end;
            if let Some(detail) = &row.detail {
                right = end - width(detail, 12) as i32;
                draw(s, right, r.y + centred(12, r.height), detail, 12, DIM);
                right -= 12;
            } else if row.item == Item::Pick {
                right = end - 15;
                stellarr_ui::icons::draw(s, "calendar", right, mid - 7, 15, DIM);
                right -= 12;
            }
            let y = r.y + centred(14, r.height);
            view::label(s, r.x + 9, y, right, &row.label, 14, ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone() -> TimeZone {
        TimeZone::UTC
    }
    fn at(y: i16, m: i8, d: i8, h: i8, min: i8) -> Timestamp {
        clock::instant_at(Date::new(y, m, d).unwrap(), h, min, &zone()).unwrap()
    }

    #[test]
    fn the_presets_are_the_webs_for_each_day_and_hour() {
        crate::language::sign_in(crate::language::Locale::Pl);
        let z = zone();
        // A Monday morning: this evening, tomorrow and next Monday.
        let now = at(2026, 12, 21, 10, 0);
        let got = presets(now, &z);
        assert_eq!(
            got,
            [
                (Preset::Today, at(2026, 12, 21, 18, 0)),
                (Preset::Tomorrow, at(2026, 12, 22, 9, 0)),
                (Preset::Monday, at(2026, 12, 28, 9, 0)),
            ]
        );
        // From 17:00 the evening is no longer offered.
        let late = at(2026, 12, 21, 17, 0);
        assert_eq!(presets(late, &z)[0].0, Preset::Tomorrow);
        // On a Sunday next Monday is tomorrow anyway.
        let sunday = at(2026, 12, 27, 20, 0);
        assert_eq!(
            presets(sunday, &z),
            [(Preset::Tomorrow, at(2026, 12, 28, 9, 0))]
        );
        // A Saturday's Monday is two days away.
        let saturday = at(2026, 12, 26, 8, 0);
        assert_eq!(presets(saturday, &z)[2].1, at(2026, 12, 28, 9, 0));
    }
}
