//! A time for the draft of a plain conversation, as the web's composer
//! keeps one: the schedule popover over the field picks it, the chip in the
//! field shows it until the message goes, and the send button says
//! **Zaplanuj** while it is set. The popover and the chip are the channel's
//! and the thread's, in `chat_ops::agenda::when`.
use super::*;
#[cfg(test)]
use crate::chat_ops::agenda::picker::{Hit, Part};
use crate::chat_ops::agenda::when::Card;
pub(super) use crate::chat_ops::agenda::when::Spot;
use crate::chat_ops::agenda::when::{Outcome, When};
#[cfg(test)]
use crate::chat_ops::agenda::when::{ROOM_FOR_TIME, STRIP};
use stellarr_client::chat_ops::agenda::clock::{self, Timestamp};
use stellarr_client::social::Plan;

/// What the draft holds for later.
#[derive(Default)]
pub(super) struct Later {
    /// When the draft goes out; without one it goes at once.
    pub at: Option<Timestamp>,
    /// The popover choosing it.
    pub when: Option<Box<When>>,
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
        let over = row.frame.y - row.strip - self.dm_waiting_reserve();
        Some(when.card(row.frame, over, self.geometry.w))
    }
    /// The popover's controls for the accessibility tree, in Tab's order.
    pub(super) fn dm_when_controls(&self) -> Option<Vec<(Button, Rect, &'static str)>> {
        let when = self.dm_when()?;
        let card = self.dm_when_card()?;
        let list = when.controls(&card);
        Some(
            list.into_iter()
                .map(|(spot, r, label)| (Button::When(spot), r, label))
                .collect(),
        )
    }
    /// The chosen day as the web names the grid's focused button:
    /// "poniedziałek, 30 listopada 2026".
    pub(super) fn dm_when_day(&self) -> Option<String> {
        Some(self.dm_when()?.day_name())
    }
    /// Takes every event while the popover is open. A press beside it, or
    /// Escape, cancels; the field keeps the time it had.
    pub(super) fn dm_when_event(&mut self, e: &Event) -> bool {
        let Some(card) = self.dm_when_card() else {
            self.social.later.when = None;
            return false;
        };
        if let Event::Move(x, y) = e {
            self.pointer = Some((*x, *y));
        }
        let pointer = self.pointer;
        let Some(when) = self.social.later.when.as_deref_mut() else {
            return false;
        };
        match when.event(e, &card, pointer) {
            Outcome::Open => {}
            Outcome::Cancelled => self.close_dm_when(),
            Outcome::Chosen(at) => {
                self.social.later.at = Some(at);
                self.close_dm_when();
            }
        }
        true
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
        if let (Some(when), Some(card)) = (self.dm_when(), self.dm_when_card()) {
            when.paint(s, &card)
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
