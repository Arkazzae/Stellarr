//! A time for the draft of a plain conversation, as the web's composer
//! keeps one: the schedule popover over the field picks it, the chip in the
//! field shows it until the message goes, and the send button says
//! **Zaplanuj** while it is set.
//!
//! The popover is modal, as on the web: the keyboard starts on the chosen
//! day, Tab stays inside it, and Escape or a press beside it cancels.
//! **Zaplanuj** gives the draft its time; nothing is sent until the draft is.
use super::*;
use crate::chat_ops::agenda::picker::{self, Hit, Part, Picker};
use stellarr_client::chat_ops::agenda::clock::{self, Timestamp};
use stellarr_client::social::Plan;

/// The popover's controls, in the web's Tab order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Spot {
    Pick(Part),
    Cancel,
    Confirm,
}

pub(super) struct When {
    pub picker: Picker,
    /// Where the keyboard is; it opens on the chosen day.
    pub focus: Spot,
    down: Option<Spot>,
    hover: Option<Spot>,
}

/// What the draft holds for later.
#[derive(Default)]
pub(super) struct Later {
    /// When the draft goes out; without one it goes at once.
    pub at: Option<Timestamp>,
    /// The popover choosing it.
    pub when: Option<Box<When>>,
}

/// Where the popover stands: its card, the month and time inside it, and
/// the two buttons at its foot.
pub(super) struct Card {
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
pub(super) const ROOM_FOR_TIME: u32 = 640;
/// The chip's strip over the box: 28 px and the 6 px under it.
pub(super) const STRIP: i32 = 34;

impl When {
    fn new(initial: Option<Timestamp>) -> Self {
        Self {
            picker: Picker::schedule(clock::zone(), None, initial),
            focus: Spot::Pick(Part::Grid),
            down: None,
            hover: None,
        }
    }
    /// Tab's stops: the month's arrows while they can move, the grid, the
    /// time, **Anuluj**, and **Zaplanuj** while the time can be taken.
    fn order(&self) -> Vec<Spot> {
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
}

impl ChatScene {
    /// The draft's time, while the conversation's field can schedule.
    pub(super) fn dm_later_at(&self) -> Option<Timestamp> {
        self.social
            .later
            .at
            .filter(|_| self.dm_schedule_place().is_some())
    }
    pub(super) fn dm_when(&self) -> Option<&When> {
        self.dm_schedule_place()?;
        self.social.later.when.as_deref()
    }
    /// The clock opens the popover on the draft's time, or tomorrow at 9:00.
    pub(super) fn open_dm_when(&mut self) {
        if self.dm_schedule_place().is_none() {
            return;
        }
        let p = &mut self.social;
        p.later.when = Some(Box::new(When::new(p.later.at)));
        p.hover = None;
        p.pressed = None;
        p.notice = "";
    }
    /// Right-aligned with the box, 320 px wide, standing 12 px over the bar,
    /// the chip's strip or the box; under 768 px the width of the field.
    pub(super) fn dm_when_card(&self) -> Option<Card> {
        let when = self.dm_when()?;
        let a = self.social_area();
        let row = self.dm_row(a.x, a.width);
        let f = row.frame;
        let (x, width) = if self.geometry.w < NARROW {
            (f.x - 4, f.width + 8)
        } else {
            let width = self.geometry.w.saturating_sub(32).min(320);
            (f.x + f.width as i32 - width as i32, width)
        };
        let inner = width.saturating_sub(28).max(1);
        let tall = when.picker.height(inner);
        let height = 14 + tall + 12 + 34 + 14;
        let top = f.y - row.strip - self.dm_waiting_reserve() - GAP;
        let y = (top - height as i32).max(8);
        let foot = y + 14 + tall as i32 + 12;
        let right = x + width as i32 - 14;
        let confirm = picker::button_width(web!("composer.schedule.confirm"));
        let cancel = picker::button_width(web!("common.cancel"));
        let confirm = Rect::new(right - confirm as i32, foot, confirm, 34);
        Some(Card {
            frame: Rect::new(x, y, width, height),
            area: Rect::new(x + 14, y + 14, inner, tall),
            cancel: Rect::new(confirm.x - 8 - cancel as i32, foot, cancel, 34),
            confirm,
        })
    }
    /// The popover's controls for the accessibility tree, in Tab's order.
    pub(super) fn dm_when_controls(&self) -> Option<Vec<(Button, Rect, &'static str)>> {
        let when = self.dm_when()?;
        let card = self.dm_when_card()?;
        let p = &when.picker;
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
        let list = when
            .order()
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
                (Button::When(spot), r, label)
            })
            .collect();
        Some(list)
    }
    /// The chosen day as the web names the grid's focused button:
    /// "poniedziałek, 30 listopada 2026".
    pub(super) fn dm_when_day(&self) -> Option<String> {
        let day = self.dm_when()?.picker.day;
        let i = clock::weekday(day);
        let locale = language::current();
        let weekday = match locale {
            language::Locale::Pl => clock::PL_WEEKDAYS[i],
            language::Locale::En => clock::EN_WEEKDAYS[i],
            language::Locale::De => clock::DE_WEEKDAYS[i],
        };
        let date = clock::day_month(day, locale);
        Some(format!("{weekday}, {date} {}", day.year()))
    }
    /// Takes every event while the popover is open. A press beside it, or
    /// Escape, cancels; the field keeps the time it had.
    pub(super) fn dm_when_event(&mut self, e: &Event) -> bool {
        let Some(card) = self.dm_when_card() else {
            self.social.later.when = None;
            return false;
        };
        let pointer = self.pointer;
        let Some(when) = self.social.later.when.as_deref_mut() else {
            return false;
        };
        let spot_at = |x: i32, y: i32, when: &When| {
            if card.cancel.contains(x, y) {
                return Some(Spot::Cancel);
            }
            if card.confirm.contains(x, y) {
                return Some(Spot::Confirm);
            }
            match when.picker.hit(card.area, x, y) {
                Some(Hit::Part(part)) => Some(Spot::Pick(part)),
                _ => None,
            }
        };
        let focus = when.focus;
        match e {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                when.hover = spot_at(*x, *y, when);
            }
            Event::Leave | Event::Blur => {
                when.hover = None;
                when.down = None;
            }
            Event::Down => {
                let Some((x, y)) = pointer else { return true };
                if !card.frame.contains(x, y) {
                    self.close_dm_when();
                    return true;
                }
                when.down = None;
                match when.picker.hit(card.area, x, y) {
                    Some(Hit::Part(Part::Prev)) => when.down = Some(Spot::Pick(Part::Prev)),
                    Some(Hit::Part(Part::Next)) => when.down = Some(Spot::Pick(Part::Next)),
                    Some(Hit::Part(part)) => when.focus = Spot::Pick(part),
                    Some(Hit::Day(day)) => {
                        if when.picker.choose(day) {
                            when.focus = Spot::Pick(Part::Grid);
                        }
                    }
                    None => when.down = spot_at(x, y, when),
                }
            }
            Event::Up => {
                let down = when.down.take();
                if let (Some(spot), Some((x, y))) = (down, pointer)
                    && spot_at(x, y, when) == Some(spot)
                {
                    self.press_dm_when(spot);
                }
            }
            Event::Tab { reverse } => {
                let order = when.order();
                let n = order.len();
                let at = order.iter().position(|s| *s == focus);
                let next = match (at, reverse) {
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                    (None, false) => 0,
                    (None, true) => n - 1,
                };
                when.focus = order[next];
            }
            Event::Key(Key::Escape) => self.close_dm_when(),
            Event::Key(Key::Enter | Key::Submit) => self.press_dm_when(focus),
            Event::Text(v) if v == " " && focus != Spot::Pick(Part::Time) => {
                self.press_dm_when(focus)
            }
            Event::Text(v) if focus == Spot::Pick(Part::Time) => when.picker.text(v),
            Event::Key(
                k @ (Key::Left
                | Key::Right
                | Key::Home
                | Key::End
                | Key::Backspace
                | Key::Delete
                | Key::SelectAll),
            ) if focus == Spot::Pick(Part::Time) => when.picker.edit(*k),
            Event::Key(k) => {
                if let Spot::Pick(part) = focus {
                    when.picker.key(part, *k);
                }
            }
            _ => {}
        }
        true
    }
    fn press_dm_when(&mut self, spot: Spot) {
        let Some(when) = self.social.later.when.as_deref_mut() else {
            return;
        };
        match spot {
            Spot::Pick(Part::Prev) => when.picker.shift(-1),
            Spot::Pick(Part::Next) => when.picker.shift(1),
            Spot::Pick(part) => when.focus = Spot::Pick(part),
            Spot::Cancel => self.close_dm_when(),
            Spot::Confirm => {
                if let Ok(at) = when.picker.checked() {
                    self.social.later.at = Some(at);
                    self.close_dm_when();
                }
            }
        }
    }
    /// Back to the field, where typing goes on.
    fn close_dm_when(&mut self) {
        let p = &mut self.social;
        p.later.when = None;
        p.home.focus = None;
        p.hover = None;
        p.pressed = None;
    }
    /// The draft goes out at its time: refused under the field when that
    /// time has passed or lies too far, the words and the time kept.
    /// Returns whether the draft had a time.
    pub(super) fn schedule_dm_draft(&mut self) -> bool {
        let Some(at) = self.dm_later_at() else {
            return false;
        };
        let p = &mut self.social;
        let Some(c) = p.current() else { return true };
        let (id, peer) = (c.id.clone(), c.peer.id.clone());
        let content = p.field.body.trim().to_owned();
        if content.is_empty() && p.files.is_empty() {
            return true;
        }
        if let Some(problem) = clock::problem(at, Timestamp::now()) {
            p.notice = if matches!(problem, clock::Problem::TooFar) {
                web!("composer.schedule.tooFar")
            } else {
                web!("composer.schedule.passed")
            };
            return true;
        }
        let op = Op::Plan(
            id,
            peer,
            Plan {
                content,
                at: clock::utc_minute(at),
                paths: p.files.clone(),
            },
        );
        p.notice = "";
        p.pending = true;
        p.transferring = op.is_transfer();
        p.hover = None;
        self.action = Some(Action::Social(op));
        true
    }
    pub(super) fn paint_dm_when(&self, s: &mut Surface) {
        let (Some(when), Some(card)) = (self.dm_when(), self.dm_when_card()) else {
            return;
        };
        s.rounded(card.frame, 12, PANEL);
        s.border(card.frame, 12, 1, LINE);
        let part = match when.focus {
            Spot::Pick(part) => Some(part),
            _ => None,
        };
        when.picker.draw(s, card.area, part);
        let blocked = when.picker.checked().is_err();
        for (spot, r, label, style) in [
            (Spot::Cancel, card.cancel, web!("common.cancel"), 1),
            (
                Spot::Confirm,
                card.confirm,
                web!("composer.schedule.confirm"),
                0,
            ),
        ] {
            let lit = when.focus == spot || when.hover == Some(spot);
            let dim = spot == Spot::Confirm && blocked;
            picker::button(s, r, label, style, lit && !dim, dim);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::composer::{dm_plain, dm_press};
    use super::super::tests::click;
    use super::*;
    use crate::accessibility::Snapshot;
    use accesskit::Role;

    fn key(scene: &mut ChatScene, k: Key) {
        scene.event(Event::Key(k), 0);
    }
    fn tab(scene: &mut ChatScene, reverse: bool) {
        scene.event(Event::Tab { reverse }, 0);
    }
    fn focus(scene: &ChatScene) -> Spot {
        scene.dm_when().expect("the popover").focus
    }
    fn row(scene: &ChatScene) -> super::super::field::Row {
        let a = scene.social_area();
        scene.dm_row(a.x, a.width)
    }
    /// A plain conversation with "Do jutra" written and the popover open.
    fn opened(w: u32, h: u32) -> ChatScene {
        crate::language::sign_in(crate::language::Locale::Pl);
        let mut scene = dm_plain(w, h);
        scene.event(Event::Text("Do jutra".into()), 0);
        dm_press(&mut scene, Button::Queue);
        assert!(scene.take_action().is_none(), "nothing is read");
        scene
    }

    #[test]
    fn the_clock_opens_the_time_over_the_field_and_gives_the_draft_its_time() {
        let mut inline = [false; 2];
        for (w, h) in [(1600, 900), (1280, 800), (420, 760)] {
            let mut scene = opened(w, h);
            let field = row(&scene).frame;
            let card = scene.dm_when_card().expect("the popover's card");
            // Over the field, 12 px above it, as the web's stands over its form:
            // right-aligned and 320 wide, or the field's width on a phone.
            assert_eq!(card.frame.y + card.frame.height as i32, field.y - 12);
            if w >= 768 {
                assert_eq!(card.frame.width, 320);
                assert_eq!(
                    card.frame.x + card.frame.width as i32,
                    field.x + field.width as i32
                );
            } else {
                assert_eq!(card.frame.x, field.x - 4);
                assert_eq!(card.frame.width, field.width + 8);
            }
            assert!(card.cancel.x < card.confirm.x);
            // Tomorrow at 9:00, the keyboard on the chosen day.
            let tomorrow = {
                let p = &scene.dm_when().unwrap().picker;
                assert_eq!(p.time.as_ref().unwrap().body, "09:00");
                assert_eq!(p.day, clock::add_days(p.today(), 1));
                p.day
            };
            assert_eq!(focus(&scene), Spot::Pick(Part::Grid));
            // Tab walks the grid, the time and the two buttons, and stays.
            let order = scene.dm_when().unwrap().order();
            assert!(order.ends_with(&[
                Spot::Pick(Part::Grid),
                Spot::Pick(Part::Time),
                Spot::Cancel,
                Spot::Confirm
            ]));
            for want in [Spot::Pick(Part::Time), Spot::Cancel, Spot::Confirm] {
                tab(&mut scene, false);
                assert_eq!(focus(&scene), want);
            }
            tab(&mut scene, false);
            assert_eq!(focus(&scene), order[0]);
            tab(&mut scene, true);
            assert_eq!(focus(&scene), Spot::Confirm);
            // Arrows walk the days; the time takes typing and Up.
            while focus(&scene) != Spot::Pick(Part::Grid) {
                tab(&mut scene, true);
            }
            key(&mut scene, Key::Right);
            let day = clock::add_days(tomorrow, 1);
            assert_eq!(scene.dm_when().unwrap().picker.day, day);
            tab(&mut scene, false);
            key(&mut scene, Key::SelectAll);
            scene.event(Event::Text("14:30".into()), 0);
            key(&mut scene, Key::Up);
            key(&mut scene, Key::Enter);
            assert!(
                scene.dm_when().is_some(),
                "Enter in the time does not close"
            );
            tab(&mut scene, false);
            tab(&mut scene, false);
            assert_eq!(focus(&scene), Spot::Confirm);
            key(&mut scene, Key::Enter);
            // Zaplanuj gives the draft its time and sends nothing.
            assert!(scene.dm_when().is_none());
            assert!(scene.take_action().is_none());
            let at = clock::instant_at(day, 14, 45, &clock::zone()).unwrap();
            assert_eq!(scene.social.later.at, Some(at));
            assert_eq!(scene.social.field.body, "Do jutra");
            // The chip shows it, in the row where the field has room and over
            // the box where it does not; the send button says Zaplanuj.
            let r = row(&scene);
            let (chip, remove) = r.chip.expect("the chip");
            assert!(chip.contains(remove.x, remove.y));
            inline[usize::from(r.frame.width >= ROOM_FOR_TIME)] = true;
            if r.frame.width >= ROOM_FOR_TIME {
                assert!(r.frame.contains(chip.x, chip.y) && chip.x < r.text.x);
                assert_eq!(r.strip, 0);
            } else {
                assert_eq!(chip.y, r.frame.y - STRIP);
                assert_eq!(r.strip, STRIP);
            }
            let send = r.send.unwrap();
            assert!(send.width > 34);
            assert!(
                r.slots
                    .iter()
                    .all(|(_, s)| s.x + (s.width as i32) <= send.x)
            );
            // The draft goes out at its time.
            dm_press(&mut scene, Button::Submit);
            assert!(matches!(
                scene.take_action(),
                Some(Action::Social(Op::Plan(id, _, Plan { content, at: sent, .. })))
                    if id == "dm" && content == "Do jutra" && sent == clock::utc_minute(at)
            ));
            scene.social_result(View::Queued("dm".into()));
            assert_eq!(scene.social.later.at, None);
            assert!(row(&scene).chip.is_none());
        }
        assert_eq!(inline, [true, true], "both places of the chip");
    }

    #[test]
    fn the_time_popover_cancels_on_escape_and_beside_it_and_the_chip_drops_it() {
        let mut scene = opened(1280, 800);
        key(&mut scene, Key::Right);
        key(&mut scene, Key::Escape);
        assert!(scene.dm_when().is_none());
        assert_eq!(scene.social.later.at, None);
        // A press beside it cancels and goes no further.
        dm_press(&mut scene, Button::Queue);
        click(&mut scene, Rect::new(2, 2, 1, 1));
        assert!(scene.dm_when().is_none());
        assert!(scene.social.open);
        // A day pressed in the grid is chosen; Zaplanuj takes it. One after
        // tomorrow, whose 9:00 is still ahead, from the next month when this
        // one has none left.
        dm_press(&mut scene, Button::Queue);
        let later_day = |scene: &ChatScene| {
            let a = scene.dm_when_card().unwrap().area;
            let picker = &scene.dm_when().unwrap().picker;
            let tomorrow = clock::ordinal(picker.today()) + 1;
            (a.y..a.y + a.height as i32)
                .step_by(3)
                .flat_map(|y| (a.x..a.x + a.width as i32).step_by(3).map(move |x| (x, y)))
                .find_map(|(x, y)| match picker.hit(a, x, y) {
                    Some(Hit::Day(d)) if clock::ordinal(d) > tomorrow && picker.allowed(d) => {
                        Some((d, x, y))
                    }
                    _ => None,
                })
        };
        let (day, x, y) = match later_day(&scene) {
            Some(found) => found,
            None => {
                key(&mut scene, Key::PageDown);
                later_day(&scene).unwrap()
            }
        };
        click(&mut scene, Rect::new(x - 3, y - 4, 1, 1));
        assert_eq!(scene.dm_when().unwrap().picker.day, day);
        dm_press(&mut scene, Button::When(Spot::Confirm));
        let at = scene.social.later.at.expect("the time");
        // Reopened, it starts on the draft's time; Anuluj keeps it.
        dm_press(&mut scene, Button::Queue);
        assert_eq!(scene.dm_when().unwrap().picker.at(), Some(at));
        // A time that cannot be read cannot be taken: no stop, no press.
        tab(&mut scene, false);
        key(&mut scene, Key::SelectAll);
        scene.event(Event::Text("25:00".into()), 0);
        assert!(!scene.dm_when().unwrap().order().contains(&Spot::Confirm));
        let confirm = scene.dm_when_card().unwrap().confirm;
        click(&mut scene, confirm);
        assert!(scene.dm_when().is_some());
        dm_press(&mut scene, Button::When(Spot::Cancel));
        assert!(scene.dm_when().is_none());
        assert_eq!(scene.social.later.at, Some(at));
        // Leaving the conversation puts the time aside with the words, as
        // the web's draft keeps it; coming back brings both.
        let plain = || {
            let mut list = super::super::tests::state();
            list.conversations[0].encryption = Some(stellarr_client::social::Encryption {
                state: "off".into(),
                requested_by_id: None,
                enabled_at: None,
                current_epoch_id: None,
            });
            list
        };
        let page = super::super::tests::page(false);
        scene.social_result(View::List(plain()));
        assert_eq!(scene.social.later.at, None);
        scene.social_result(View::Conversation(plain(), "dm".into(), page));
        assert_eq!(scene.social.later.at, Some(at));
        assert_eq!(scene.social.field.body, "Do jutra");
        // The chip's × drops the time: the draft goes out at once again.
        dm_press(&mut scene, Button::DropTime);
        assert_eq!(scene.social.later.at, None);
        assert!(row(&scene).send.unwrap().width <= 34);
        dm_press(&mut scene, Button::Submit);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Send { text, .. })) if text == "Do jutra"
        ));
    }

    #[test]
    fn a_time_that_passed_or_lies_too_far_is_refused_and_kept() {
        crate::language::sign_in(crate::language::Locale::Pl);
        let mut scene = dm_plain(1280, 800);
        scene.event(Event::Text("Później".into()), 0);
        let now = Timestamp::now().as_millisecond();
        for (ms, problem) in [
            (-3_600_000, web!("composer.schedule.passed")),
            (40 * 86_400_000, web!("composer.schedule.tooFar")),
        ] {
            let at = Timestamp::from_millisecond(now + ms).unwrap();
            scene.social.later.at = Some(at);
            dm_press(&mut scene, Button::Submit);
            assert!(scene.take_action().is_none());
            assert_eq!(scene.social.notice, problem);
            assert_eq!(scene.social.field.body, "Później");
            assert_eq!(scene.social.later.at, Some(at));
        }
        // An encrypted conversation holds nothing for later: the time and
        // its chip are gone from its field.
        use super::super::tests::{page, state};
        scene.social_result(View::Conversation(state(), "dm".into(), page(true)));
        scene.social.later.at = Some(Timestamp::now());
        assert!(scene.dm_later_at().is_none());
        assert!(row(&scene).chip.is_none());
    }

    #[test]
    fn the_time_popover_reads_as_a_dialog_with_the_webs_names() {
        let scene = opened(1280, 800);
        let tree = Snapshot::new(1., None, Some(&scene));
        let named = |name: &str| {
            tree.items
                .iter()
                .find(|i| i.node.label() == Some(name))
                .unwrap_or_else(|| panic!("{name}"))
        };
        let month = scene.dm_when().unwrap().picker.month();
        assert_eq!(named(&month).node.role(), Role::Dialog);
        assert_eq!(
            named(web!("composer.schedule.time")).node.role(),
            Role::TextInput
        );
        assert!(named(web!("common.cancel")).node.role() == Role::Button);
        assert!(named(web!("composer.schedule.confirm")).node.role() == Role::Button);
        // The chosen day is focused, named as the browser names it.
        let day = scene.dm_when_day().unwrap();
        assert!(day.ends_with(&format!(" {}", scene.dm_when().unwrap().picker.day.year())));
        assert!(named(&day).focused);
        // The page under it is out of reach while it is open.
        assert!(
            scene
                .social_buttons()
                .iter()
                .all(|(b, ..)| matches!(b, Button::When(_)))
        );
    }

    #[test]
    #[ignore = "writes direct message time previews to STELLARR_PREVIEW_DIR"]
    fn preview_direct_message_time() {
        use stellarr_client::live::{Page as Read, Read as Ask};
        for (w, h) in [(1280, 800), (960, 640), (420, 760)] {
            let mut scene = opened(w, h);
            let read = Ask {
                target: stellarr_client::live::Target::AccountQueue,
                nonce: String::new(),
                user: "Leon".into(),
                server: "Klub".into(),
                channel: "ogólny".into(),
            };
            let view = stellarr_client::chat_ops::agenda::View::AccountQueue(
                super::super::composer::dm_rows(),
            );
            scene.refreshed(&["ogólny".into()], read, Ok(Read::Agenda(view)));
            let mut surface = Surface::new(w, h);
            scene.draw(&mut surface);
            crate::room_header::preview(&surface, &format!("dm-when-open-{w}"));
            key(&mut scene, Key::Right);
            tab(&mut scene, false);
            key(&mut scene, Key::Up);
            tab(&mut scene, false);
            tab(&mut scene, false);
            key(&mut scene, Key::Enter);
            let mut surface = Surface::new(w, h);
            scene.draw(&mut surface);
            crate::room_header::preview(&surface, &format!("dm-when-chosen-{w}"));
        }
    }
}
