//! What a draft with a time shows, shared by the conversation, channel and
//! thread composers as the web's composer shares it: the schedule popover
//! that picks the time (`SchedulePicker`), the chip that names it
//! (`WhenChip`), the send button that says **Zaplanuj** and the box's
//! accent edge.
//!
//! The popover is modal, as on the web: the keyboard starts on the chosen
//! day, Tab stays inside it, and Escape or a press beside it cancels.
//! **Zaplanuj** gives the draft its time; nothing is sent until the draft is.
use super::picker::{self, Hit, Part, Picker};
use super::*;
use crate::composer::Look;
use stellarr_client::chat_ops::agenda::clock::{self, Timestamp};
use stellarr_ui::text::centred;

/// The popover's controls, in the web's Tab order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spot {
    Pick(Part),
    Cancel,
    Confirm,
}

/// What an event did to the popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Open,
    /// Escape, **Anuluj** or a press beside it: the draft keeps its time.
    Cancelled,
    /// **Zaplanuj**: the draft's new time.
    Chosen(Timestamp),
}

pub(crate) struct When {
    pub picker: Picker,
    /// Where the keyboard is; it opens on the chosen day.
    pub focus: Spot,
    down: Option<Spot>,
    hover: Option<Spot>,
}

/// Where the popover stands: its card, the month and time inside it, and
/// the two buttons at its foot.
pub(crate) struct Card {
    pub frame: Rect,
    pub area: Rect,
    pub cancel: Rect,
    pub confirm: Rect,
}

/// Over the field the popover keeps this far from what stands on the box:
/// the web's 8 px under the form and the form's 4 px above the box.
const GAP: i32 = 12;
/// Under this width the popover spans the field, as on a phone.
const NARROW: u32 = 768;
/// A field narrower than this keeps the chip over the box, as the web's
/// form does when its row has no room for the time beside the words.
pub(crate) const ROOM_FOR_TIME: u32 = 640;
/// The chip's strip over the box: 28 px and the 6 px under it.
pub(crate) const STRIP: i32 = 34;

/// The chip: 10 px, the clock, 6 px, the label, 6 px and the 22 px ×, 4 px.
pub(crate) fn chip_width(label: &str) -> u32 {
    10 + 14 + 6 + width(label, 13) + 6 + 22 + 4
}
/// **Zaplanuj** on the send button: the clock and the word, 12 px either side.
pub(crate) fn later_width() -> u32 {
    12 + 15 + 6 + width(web!("composer.schedule.send"), 13) + 12
}
/// The chip for a field whose words start at `words` in `frame`: in the
/// row, before the words, where the field is at least 640 px wide, else
/// over the box. Returns the chip and its ×.
pub(crate) fn chip_rects(frame: Rect, words: i32, label: &str) -> (Rect, Rect) {
    let w = chip_width(label);
    let chip = if frame.width >= ROOM_FOR_TIME {
        Rect::new(words, frame.y + (frame.height as i32 - 28) / 2, w, 28)
    } else {
        Rect::new(frame.x, frame.y - STRIP, w, 28)
    };
    let remove = Rect::new(chip.x + chip.width as i32 - 26, chip.y + 3, 22, 22);
    (chip, remove)
}

impl When {
    pub(crate) fn new(initial: Option<Timestamp>) -> Self {
        Self {
            picker: Picker::schedule(clock::zone(), None, initial),
            focus: Spot::Pick(Part::Grid),
            down: None,
            hover: None,
        }
    }
    /// Tab's stops: the month's arrows while they can move, the grid, the
    /// time, **Anuluj**, and **Zaplanuj** while the time can be taken.
    pub(crate) fn order(&self) -> Vec<Spot> {
        let p = &self.picker;
        let mut list = Vec::with_capacity(6);
        if p.can_back() {
            list.push(Spot::Pick(Part::Prev));
        }
        if p.can_on() {
            list.push(Spot::Pick(Part::Next));
        }
        list.extend([Spot::Pick(Part::Grid), Spot::Pick(Part::Time), Spot::Cancel]);
        if p.checked().is_ok() {
            list.push(Spot::Confirm);
        }
        list
    }
    /// Right-aligned with the box `field`, 320 px wide, standing 12 px over
    /// `over`, the top of what stands on the box; in a window under 768 px
    /// the width of the field.
    pub(crate) fn card(&self, field: Rect, over: i32, window: u32) -> Card {
        let f = field;
        let (x, width) = if window < NARROW {
            (f.x - 4, f.width + 8)
        } else {
            let width = window.saturating_sub(32).min(320);
            (f.x + f.width as i32 - width as i32, width)
        };
        let inner = width.saturating_sub(28).max(1);
        let tall = self.picker.height(inner);
        let height = 14 + tall + 12 + 34 + 14;
        let y = (over - GAP - height as i32).max(8);
        let foot = y + 14 + tall as i32 + 12;
        let right = x + width as i32 - 14;
        let confirm = picker::button_width(web!("composer.schedule.confirm"));
        let cancel = picker::button_width(web!("common.cancel"));
        let confirm = Rect::new(right - confirm as i32, foot, confirm, 34);
        Card {
            frame: Rect::new(x, y, width, height),
            area: Rect::new(x + 14, y + 14, inner, tall),
            cancel: Rect::new(confirm.x - 8 - cancel as i32, foot, cancel, 34),
            confirm,
        }
    }
    /// The controls for the accessibility tree, in Tab's order, with the
    /// web's names; the grid's name is its focused day's, `day_name`.
    pub(crate) fn controls(&self, card: &Card) -> Vec<(Spot, Rect, &'static str)> {
        let p = &self.picker;
        let area = card.area;
        let prev = Rect::new(area.x + area.width as i32 - 62, area.y, 30, picker::HEAD);
        let next = Rect::new(area.x + area.width as i32 - 30, area.y, 30, picker::HEAD);
        let grid_top = area.y + picker::HEAD as i32 + 12;
        let time = p.time_rect(area);
        let grid = Rect::new(
            area.x,
            grid_top,
            area.width,
            (time.y - 12 - grid_top).max(0) as u32,
        );
        self.order()
            .into_iter()
            .map(|spot| {
                let (r, label) = match spot {
                    Spot::Pick(Part::Prev) => (prev, web!("composer.schedule.previousMonth")),
                    Spot::Pick(Part::Next) => (next, web!("composer.schedule.nextMonth")),
                    Spot::Pick(Part::Grid) => (grid, ""),
                    Spot::Pick(Part::Time) => (time, web!("composer.schedule.time")),
                    Spot::Cancel => (card.cancel, web!("common.cancel")),
                    Spot::Confirm => (card.confirm, web!("composer.schedule.confirm")),
                };
                (spot, r, label)
            })
            .collect()
    }
    /// The chosen day as the web names the grid's focused button:
    /// "poniedziałek, 30 listopada 2026".
    pub(crate) fn day_name(&self) -> String {
        let day = self.picker.day;
        let i = clock::weekday(day);
        let locale = language::current();
        let weekday = match locale {
            language::Locale::Pl => clock::PL_WEEKDAYS[i],
            language::Locale::En => clock::EN_WEEKDAYS[i],
            language::Locale::De => clock::DE_WEEKDAYS[i],
        };
        let date = clock::day_month(day, locale);
        format!("{weekday}, {date} {}", day.year())
    }
    fn spot_at(&self, card: &Card, x: i32, y: i32) -> Option<Spot> {
        if card.cancel.contains(x, y) {
            return Some(Spot::Cancel);
        }
        if card.confirm.contains(x, y) {
            return Some(Spot::Confirm);
        }
        match self.picker.hit(card.area, x, y) {
            Some(Hit::Part(part)) => Some(Spot::Pick(part)),
            _ => None,
        }
    }
    /// Takes every event while the popover is open; `pointer` is where the
    /// pointer is after it.
    pub(crate) fn event(&mut self, e: &Event, card: &Card, pointer: Option<(i32, i32)>) -> Outcome {
        let focus = self.focus;
        match e {
            Event::Move(x, y) => self.hover = self.spot_at(card, *x, *y),
            Event::Leave | Event::Blur => {
                self.hover = None;
                self.down = None;
            }
            Event::Down => {
                let Some((x, y)) = pointer else {
                    return Outcome::Open;
                };
                if !card.frame.contains(x, y) {
                    return Outcome::Cancelled;
                }
                self.down = None;
                match self.picker.hit(card.area, x, y) {
                    Some(Hit::Part(Part::Prev)) => self.down = Some(Spot::Pick(Part::Prev)),
                    Some(Hit::Part(Part::Next)) => self.down = Some(Spot::Pick(Part::Next)),
                    Some(Hit::Part(part)) => self.focus = Spot::Pick(part),
                    Some(Hit::Day(day)) => {
                        if self.picker.choose(day) {
                            self.focus = Spot::Pick(Part::Grid);
                        }
                    }
                    None => self.down = self.spot_at(card, x, y),
                }
            }
            Event::Up => {
                let down = self.down.take();
                if let (Some(spot), Some((x, y))) = (down, pointer)
                    && self.spot_at(card, x, y) == Some(spot)
                {
                    return self.press(spot);
                }
            }
            Event::Tab { reverse } => {
                let order = self.order();
                let n = order.len();
                let at = order.iter().position(|s| *s == focus);
                let next = match (at, reverse) {
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                    (None, false) => 0,
                    (None, true) => n - 1,
                };
                self.focus = order[next];
            }
            Event::Key(Key::Escape) => return Outcome::Cancelled,
            Event::Key(Key::Enter | Key::Submit) => return self.press(focus),
            Event::Text(v) if v == " " && focus != Spot::Pick(Part::Time) => {
                return self.press(focus);
            }
            Event::Text(v) if focus == Spot::Pick(Part::Time) => self.picker.text(v),
            Event::Key(
                k @ (Key::Left
                | Key::Right
                | Key::Home
                | Key::End
                | Key::Backspace
                | Key::Delete
                | Key::SelectAll),
            ) if focus == Spot::Pick(Part::Time) => self.picker.edit(*k),
            Event::Key(k) => {
                if let Spot::Pick(part) = focus {
                    self.picker.key(part, *k);
                }
            }
            _ => {}
        }
        Outcome::Open
    }
    /// A press on `spot`, from the pointer, Enter, Space or an assistive
    /// tool.
    pub(crate) fn press(&mut self, spot: Spot) -> Outcome {
        match spot {
            Spot::Pick(Part::Prev) => self.picker.shift(-1),
            Spot::Pick(Part::Next) => self.picker.shift(1),
            Spot::Pick(part) => self.focus = Spot::Pick(part),
            Spot::Cancel => return Outcome::Cancelled,
            Spot::Confirm => {
                if let Ok(at) = self.picker.checked() {
                    return Outcome::Chosen(at);
                }
            }
        }
        Outcome::Open
    }
    pub(crate) fn paint(&self, s: &mut Surface, card: &Card) {
        s.rounded(card.frame, 12, PANEL);
        s.border(card.frame, 12, 1, LINE);
        let part = match self.focus {
            Spot::Pick(part) => Some(part),
            _ => None,
        };
        self.picker.draw(s, card.area, part);
        let blocked = self.picker.checked().is_err();
        for (spot, r, label, style) in [
            (Spot::Cancel, card.cancel, web!("common.cancel"), 1),
            (
                Spot::Confirm,
                card.confirm,
                web!("composer.schedule.confirm"),
                0,
            ),
        ] {
            let lit = self.focus == spot || self.hover == Some(spot);
            let dim = spot == Spot::Confirm && blocked;
            picker::button(s, r, label, style, lit && !dim, dim);
        }
    }
}

impl ChatScene {
    /// The draft's time, with the × that drops it; red once the time has
    /// passed or lies too far, until it is changed.
    pub(crate) fn paint_time_chip(
        &self,
        s: &mut Surface,
        (chip, remove): (Rect, Rect),
        at: Timestamp,
        look: Look,
    ) {
        let now = Timestamp::now();
        let (bg, ink) = if clock::problem(at, now).is_some() {
            (self.role_tint(12, 40), RED)
        } else {
            (SOFT, LILAC)
        };
        s.rounded(chip, 6, bg);
        stellarr_ui::icons::draw(s, "clock", chip.x + 10, chip.y + 7, 14, ink);
        let words = picker::when_label(at, now, &clock::zone());
        let y = chip.y + centred(13, chip.height);
        draw(s, chip.x + 30, y, &words, 13, ink);
        if look.hover || look.focus {
            s.rounded(remove, 6, Color::rgba(ink.r, ink.g, ink.b, 36));
        }
        if look.focus {
            s.border(
                Rect::new(
                    remove.x - 2,
                    remove.y - 2,
                    remove.width + 4,
                    remove.height + 4,
                ),
                8,
                2,
                LILAC,
            );
        }
        stellarr_ui::icons::draw(s, "x", remove.x + 4, remove.y + 4, 14, ink);
    }
    /// The send button while the draft has a time: the clock and
    /// **Zaplanuj**, as the web's `.later`.
    pub(crate) fn paint_later_send(&self, s: &mut Surface, r: Rect, look: Look, busy: bool) {
        s.rounded(r, 8, BRAND);
        let y = r.y + (r.height as i32 - 15) / 2;
        stellarr_ui::icons::draw(s, "clock", r.x + 12, y, 15, ON_BRAND);
        let words = web!("composer.schedule.send");
        draw(
            s,
            r.x + 33,
            r.y + centred(13, r.height),
            words,
            13,
            ON_BRAND,
        );
        if busy {
            s.rounded(r, 8, self.role_tint(2, 115))
        }
        if look.focus {
            s.border(
                Rect::new(r.x - 2, r.y - 2, r.width + 4, r.height + 4),
                10,
                2,
                LILAC,
            );
        }
    }
}

/// A box that will schedule rather than send says so at its edge: the
/// accent border and the 3 px accent-soft ring of the web's `.scheduled`.
pub(crate) fn paint_scheduled_edge(s: &mut Surface, f: Rect) {
    s.border(
        Rect::new(f.x - 3, f.y - 3, f.width + 6, f.height + 6),
        19,
        3,
        SOFT,
    );
    s.border(f, 16, 1, BRAND);
}
