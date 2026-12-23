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
use crate::accessibility::{Snapshot, Target, live::Line, typed::Wrap};
use crate::composer::{Look, POP_IN};
use crate::controls::{self, Place, State};
use crate::lines::{Exact, px};
use accesskit::{Live, Node, Role};
use stellarr_client::chat_ops::agenda::clock::{self, Date, Timestamp};
use stellarr_ui::text::{Face, LineBox};

/// The popover's controls, in the web's Tab order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spot {
    Pick(Part),
    /// A day of the grid, which is one stop for the keyboard, as a reader
    /// presses it.
    Day(Date),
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
    pub(super) down: Option<Spot>,
}

/// Where the popover stands: its card, the month and time inside it, and
/// the two buttons at its foot.
pub(crate) struct Card {
    pub frame: Rect,
    pub area: Exact,
    pub cancel: Rect,
    pub confirm: Rect,
}

/// The field a popover stands over: the page's, or a thread's, whose panel
/// has padding of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Over {
    Page,
    Thread,
}

/// The card's padding and its line.
const PAD: i32 = 15;
/// What its two buttons keep from the note, and from each other.
const FOOT_GAP: i32 = 12;
const BETWEEN: i32 = 8;
/// Under this width the popover spans the field, as on a phone.
const NARROW: u32 = 768;
/// A field narrower than this keeps the chip over the box, as the web's
/// form does when its row has no room for the time beside the words.
pub(crate) const ROOM_FOR_TIME: u32 = 640;
/// The chip's strip over the box: 28 px and the 6 px under it.
pub(crate) const STRIP: i32 = 34;

/// The chip's words.
const CHIP: Face = Face::new(13, 550);
/// The chip's own margin and the row's gap, before the words beside it.
pub(crate) const BESIDE_CHIP: u32 = 10;
/// **Zaplanuj** on the send button.
const LATER: Face = Face::new(13, 600);

/// The ×, for a mouse and for a finger, whose × is taller than the chip.
fn remove_size(coarse: bool) -> u32 {
    if coarse { 36 } else { 22 }
}
/// The chip: 10 px, the clock, 6 px, the label, 6 px, the × and 4 px.
pub(crate) fn chip_width(label: &str, coarse: bool) -> u32 {
    10 + 14 + 6 + CHIP.width(label) + 6 + remove_size(coarse) + 4
}
/// **Zaplanuj** on the send button: the clock and the word, 12 px either side.
pub(crate) fn later_width() -> u32 {
    12 + 15 + 6 + LATER.width(web!("composer.schedule.send")) + 12
}
/// The chip and its ×: in the row of `frame`, before the words that would
/// start at `words`, or over the box where they have no room beside it.
pub(crate) fn chip_rects(
    frame: Rect,
    words: Option<i32>,
    label: &str,
    coarse: bool,
) -> (Rect, Rect) {
    let w = chip_width(label, coarse);
    let chip = match words {
        Some(x) => Rect::new(x, frame.y + (frame.height as i32 - 28) / 2, w, 28),
        None => Rect::new(frame.x, frame.y - STRIP, w, 28),
    };
    let size = remove_size(coarse);
    let x = chip.x + chip.width as i32 - 4 - size as i32;
    let y = chip.y + (28 - size as i32) / 2;
    (chip, Rect::new(x, y, size, size))
}

fn confirms() -> controls::Button<'static> {
    controls::Button::new(controls::Look::Primary, web!("composer.schedule.confirm"))
}
fn cancels() -> controls::Button<'static> {
    controls::Button::new(controls::Look::Plain, web!("common.cancel"))
}

impl Card {
    /// Whether the pointer is in the window and not over it.
    pub(crate) fn beside(&self, pointer: Option<(i32, i32)>) -> bool {
        pointer.is_some_and(|(x, y)| !self.frame.contains(x, y))
    }
    /// The card for `picker` from `x`, `width` wide; `top` puts a card as
    /// tall as it is told, both in hundredths of a pixel.
    pub(crate) fn new(picker: &Picker, x: i32, width: u32, top: impl FnOnce(i32) -> i32) -> Self {
        let inner = width.saturating_sub(2 * PAD as u32).max(1);
        let tall = picker.exact_height(inner);
        let high = picker.button(Place::Room.height(&confirms()));
        let height = tall + 100 * (high as i32 + 2 * PAD + FOOT_GAP);
        let y = top(height);
        let foot = px(y + tall) + PAD + FOOT_GAP;
        let frame = Exact {
            x: 100 * x,
            y,
            w: 100 * width as i32,
            h: height,
        };
        let wide = Place::Room.width(&confirms());
        let confirm = Rect::new(x + width as i32 - PAD - wide as i32, foot, wide, high);
        let wide = Place::Room.width(&cancels());
        Self {
            frame: frame.rect(),
            area: Exact {
                x: frame.x + 100 * PAD,
                y: y + 100 * PAD,
                w: 100 * inner as i32,
                h: tall,
            },
            cancel: Rect::new(confirm.x - BETWEEN - wide as i32, foot, wide, high),
            confirm,
        }
    }
}

impl When {
    pub(crate) fn new(initial: Option<Timestamp>, coarse: bool) -> Self {
        Self::on(Picker::schedule(clock::zone(), None, initial).touch(coarse))
    }
    /// Opened on the 21st of December 2026, on the day after.
    #[cfg(test)]
    pub(crate) fn sample() -> Self {
        let now = "2026-12-21T11:00:00Z".parse().unwrap();
        Self::on(Picker::schedule(clock::TimeZone::UTC, Some(now), None))
    }
    pub(crate) fn on(picker: Picker) -> Self {
        Self {
            picker,
            focus: Spot::Pick(Part::Grid),
            down: None,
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
    /// Right-aligned with the box `field` and 320 px wide, over `top`, the
    /// top of what stands on the box: 8 px off its form, whose own padding
    /// is between them. In a window under 768 px it is as wide as the box.
    pub(crate) fn card(&self, field: Rect, top: i32, window: u32, over: Over) -> Card {
        let narrow = window < NARROW;
        let gap = match over {
            Over::Thread => 16,
            Over::Page if narrow => 10,
            Over::Page => 12,
        };
        let (x, width) = if narrow {
            (field.x, field.width)
        } else {
            // It stands 20 px off the edge; a thread's box only 16.
            let inset = if over == Over::Thread { 4 } else { 0 };
            let width = window.saturating_sub(32).min(320);
            (field.x + field.width as i32 - inset - width as i32, width)
        };
        Card::new(&self.picker, x, width, |tall| {
            (100 * (top - gap) - tall).max(800)
        })
    }
    /// The six controls where they lie, with the web's names, one that can't
    /// be pressed now included; the grid is named by the days in it.
    fn places(&self, card: &Card) -> [(Spot, Rect, &'static str); 6] {
        let [prev, next, grid, time] = self.picker.parts(card.area).map(|(_, r)| r);
        [
            (
                Spot::Pick(Part::Prev),
                prev,
                web!("composer.schedule.previousMonth"),
            ),
            (
                Spot::Pick(Part::Next),
                next,
                web!("composer.schedule.nextMonth"),
            ),
            (Spot::Pick(Part::Grid), grid, ""),
            (Spot::Pick(Part::Time), time, web!("composer.schedule.time")),
            (Spot::Cancel, card.cancel, web!("common.cancel")),
            (
                Spot::Confirm,
                card.confirm,
                web!("composer.schedule.confirm"),
            ),
        ]
    }
    /// The ones Tab stops at, in its order.
    pub(crate) fn controls(&self, card: &Card) -> Vec<(Spot, Rect, &'static str)> {
        let order = self.order();
        let mut places = self.places(card).to_vec();
        places.retain(|(spot, ..)| order.contains(spot));
        places
    }
    /// The popover as a modal dialog named by its month, with its controls
    /// under the targets `at` gives them, and what the picked time means,
    /// said as it changes.
    pub(crate) fn read(&self, tree: &mut Snapshot, card: &Card, at: impl Fn(Spot) -> Target) {
        let p = &self.picker;
        let mut node = Node::new(Role::Dialog);
        node.set_label(p.month());
        node.set_modal();
        tree.plain(Target::Month, card.frame, node);
        tree.enter();
        let order = self.order();
        for (spot, r, label) in self.places(card) {
            let focused = self.focus == spot;
            let role = match spot {
                Spot::Pick(Part::Grid) => {
                    let at = |day: Option<Date>| at(day.map_or(spot, Spot::Day));
                    p.read_days(tree, card.area, focused, at);
                    continue;
                }
                Spot::Pick(Part::Time) => Role::TextInput,
                _ => Role::Button,
            };
            let node = tree.control(at(spot), r, role, label, focused);
            if !order.contains(&spot) {
                node.set_disabled();
            }
            if spot == Spot::Pick(Part::Time)
                && let Some(time) = &p.time
            {
                tree.typed(time, Wrap::One);
            }
        }
        self.say(tree);
    }
    /// A reader moved the focus to `spot`, or chose a day.
    pub(crate) fn aim(&mut self, spot: Spot) -> bool {
        if let Spot::Day(day) = spot {
            return self.choose(day);
        }
        let there = self.order().contains(&spot);
        if there {
            self.focus = spot;
        }
        there
    }
    /// The keyboard goes to a day that may be chosen.
    fn choose(&mut self, day: Date) -> bool {
        let chosen = self.picker.choose(day);
        if chosen {
            self.focus = Spot::Pick(Part::Grid);
        }
        chosen
    }
    /// Says what the time comes to, as the web does while it changes.
    fn say(&self, tree: &mut Snapshot) {
        tree.live(Line::When, self.picker.note().0, Live::Polite);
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
            Event::Leave | Event::Blur => self.down = None,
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
                        self.choose(day);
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
                | Key::SelectAll
                | Key::Far(_)),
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
            Spot::Day(day) => {
                self.choose(day);
            }
            Spot::Cancel => return Outcome::Cancelled,
            Spot::Confirm => {
                if let Ok(at) = self.picker.checked() {
                    return Outcome::Chosen(at);
                }
            }
        }
        Outcome::Open
    }
}

impl ChatScene {
    pub(crate) fn paint_when(&self, s: &mut Surface, when: &When, card: &Card) {
        let (focus, down) = (Some(when.focus), when.down);
        self.paint_schedule_card(s, "composer.schedule", &when.picker, card, focus, down);
    }
    /// The card that picks a time, over a field or over the list of
    /// scheduled messages, each under a `name` of its own: it rises as it
    /// opens. `focus` has the keyboard, and the press on `down` is held.
    pub(crate) fn paint_schedule_card(
        &self,
        s: &mut Surface,
        name: &'static str,
        picker: &Picker,
        card: &Card,
        focus: Option<Spot>,
        down: Option<Spot>,
    ) {
        let pose = s.play(name, (), &POP_IN);
        s.group(pose, card.frame, |s| {
            self.rail_pop_shadow(s, card.frame, 14, 255);
            s.rounded(card.frame, 14, PANEL);
            s.border(card.frame, 14, 1, self.appearance.tones.line_subtle);
            let part = match focus {
                Some(Spot::Pick(part)) => Some(part),
                _ => None,
            };
            self.paint_day_picker(s, picker, card.area, part);
            let kit = self.kit(Place::Room, PANEL);
            let blocked = picker.checked().is_err();
            for (spot, r, button, off) in [
                (Spot::Cancel, card.cancel, cancels(), false),
                (Spot::Confirm, card.confirm, confirms(), blocked),
            ] {
                let hot = !off && self.pointer.is_some_and(|(x, y)| r.contains(x, y));
                let state = State {
                    hot,
                    down: hot && down == Some(spot),
                    focus: self.keyed(focus == Some(spot)),
                    off,
                };
                kit.button(s, r, &button, state);
            }
        });
    }
    /// The draft's time, with the × that drops it; red once the time has
    /// passed or lies too far, until it is changed.
    pub(crate) fn paint_time_chip(
        &self,
        s: &mut Surface,
        (chip, remove): (Rect, Rect),
        at: Timestamp,
        look: Look,
    ) {
        let tones = &self.appearance.tones;
        let now = Timestamp::now();
        let (bg, ink, role) = if clock::problem(at, now).is_some() {
            (tones.danger_soft, RED, 12)
        } else {
            (tones.accent_soft, LILAC, 8)
        };
        s.rounded(chip, 6, bg);
        stellarr_ui::icons::draw(s, "clock", chip.x + 10, chip.y + 7, 14, ink);
        let words = picker::when_label(at, now, &clock::zone());
        let line = LineBox::centred(13, chip.y, chip.height);
        CHIP.draw(s, chip.x + 30, line, &words, ink);
        if look.hover {
            s.rounded(remove, 6, self.role_tint(role, 36));
        }
        if look.focus {
            self.rail_ring(s, remove, 6, 2, false);
        }
        let inset = (remove.width as i32 - 14) / 2;
        stellarr_ui::icons::draw(s, "x", remove.x + inset, remove.y + inset, 14, ink);
    }
    /// What the send button says while the draft has a time: the clock and
    /// **Zaplanuj**, on the box `r`.
    pub(crate) fn paint_later_words(&self, s: &mut Surface, r: Rect) {
        let y = r.y + (r.height as i32 - 15) / 2;
        stellarr_ui::icons::draw(s, "clock", r.x + 12, y, 15, ON_BRAND);
        let line = LineBox::centred(13, r.y, r.height);
        LATER.draw(s, r.x + 33, line, web!("composer.schedule.send"), ON_BRAND);
    }
    /// A box that will schedule rather than send says so at its edge: the
    /// accent border and the 3 px accent-soft ring of the web's `.scheduled`.
    pub(crate) fn paint_scheduled_edge(&self, s: &mut Surface, f: Rect) {
        self.paint_soft_ring(s, f, 16);
        s.border(f, 16, 1, BRAND);
    }
    /// 3 px of the soft accent round a box of `radius`: `0 0 0 3px
    /// var(--accent-soft)`.
    pub(crate) fn paint_soft_ring(&self, s: &mut Surface, r: Rect, radius: u32) {
        let ring = Rect::new(r.x - 3, r.y - 3, r.width + 6, r.height + 6);
        s.border(ring, radius + 3, 3, self.appearance.tones.accent_soft);
    }
}
