//! A time for the draft of a plain conversation, as the web's composer
//! keeps one: the schedule popover over the field picks it, the chip in the
//! field shows it until the message goes, and the send button says
//! **Zaplanuj** while it is set. The popover and the chip are the channel's
//! and the thread's, in `chat_ops::agenda::when`.
use super::*;
#[cfg(test)]
use crate::chat_ops::agenda::picker::{Hit, Part};
use crate::chat_ops::agenda::send_menu::{self, Item, SendMenu};
use crate::chat_ops::agenda::when::Card;
pub(super) use crate::chat_ops::agenda::when::Spot;
use crate::chat_ops::agenda::when::{Outcome, Over, When};
#[cfg(test)]
use crate::chat_ops::agenda::when::{ROOM_FOR_TIME, STRIP};
use crate::composer::later::Open;
use stellarr_client::chat_ops::agenda::clock::{self, Timestamp};
use stellarr_client::social::Plan;

/// What the draft holds for later.
#[derive(Default)]
pub(super) struct Later {
    /// When the draft goes out; without one it goes at once.
    pub at: Option<Timestamp>,
    /// The popover choosing it.
    pub when: Option<Box<When>>,
    /// The send button's **Wyślij później** menu.
    pub menu: Option<Box<SendMenu>>,
}

impl ChatScene {
    /// The draft's time, while the conversation's field can schedule.
    pub(super) fn dm_later_at(&self) -> Option<Timestamp> {
        self.social
            .later
            .at
            .filter(|_| self.dm_schedule_place().is_some())
    }
    pub(crate) fn dm_when(&self) -> Option<&When> {
        self.dm_schedule_place()?;
        self.social.later.when.as_deref()
    }
    /// Opens the popover on the draft's time, or tomorrow at 9:00.
    pub(super) fn open_dm_when(&mut self) {
        if self.dm_schedule_place().is_none() {
            return;
        }
        let p = &mut self.social;
        let when = When::new(p.later.at, self.shell.coarse);
        p.later.when = Some(Box::new(when));
        p.hover = None;
        p.pressed = None;
        p.notice = "";
    }
    /// Right-aligned with the box, 320 px wide, standing 12 px over the bar,
    /// the chip's strip or the box; under 768 px the width of the field.
    pub(crate) fn dm_when_card(&self) -> Option<Card> {
        let when = self.dm_when()?;
        let a = self.social_area();
        let row = self.dm_row(a.x, a.width);
        let over = row.frame.y - row.strip - self.dm_waiting_reserve();
        Some(when.card(row.frame, over, self.geometry.w, Over::Page))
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
        Some(self.dm_when()?.picker.day_name())
    }
    /// Closes the popover or the menu under a press beside it, which goes on
    /// to what is under it. Whether it did.
    pub(crate) fn dm_later_lets_by(&mut self, e: &Event) -> bool {
        let month = self.dm_when_card().map(|card| Open::Month(card.frame));
        let menu = || Some(Open::Menu(self.dm_menu_layout()?.card));
        let open = month.or_else(menu);
        if !open.is_some_and(|open| open.lets_by(e, self.pointer)) {
            return false;
        }
        if month.is_some() {
            self.close_dm_when()
        } else {
            self.close_dm_menu()
        }
        true
    }
    /// Takes every event while the popover is open, but for the pointer's
    /// moves and the wheel beside it. Escape cancels, as a press beside it
    /// does; the field keeps the time it had.
    pub(super) fn dm_when_event(&mut self, e: &Event) -> bool {
        let Some(card) = self.dm_when_card() else {
            self.social.later.when = None;
            return false;
        };
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave => self.pointer = None,
            _ => {}
        }
        let pointer = self.pointer;
        match e {
            Event::Move(..) | Event::Scroll(_) | Event::Aside(_) if card.beside(pointer) => {
                return false;
            }
            // What lies under it is no longer pointed at.
            Event::Move(..) => self.social.hover = None,
            _ => {}
        }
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
        !matches!(e, Event::Leave)
    }
    /// Back to the field, where typing goes on.
    fn close_dm_when(&mut self) {
        let p = &mut self.social;
        p.later.when = None;
        p.home.focus = None;
        p.hover = None;
        p.pressed = None;
        self.give_field_keys(true);
    }
    pub(super) fn dm_menu_layout(&self) -> Option<send_menu::Layout> {
        let menu = self.social.later.menu.as_deref()?;
        self.dm_schedule_place()?;
        Some(menu.layout((self.geometry.w, self.geometry.h), self.shell.coarse))
    }
    pub(crate) fn dm_menu(&self) -> Option<&SendMenu> {
        self.dm_schedule_place()?;
        self.social.later.menu.as_deref()
    }
    /// A right click on the send button, or the menu key while it has the
    /// keyboard, opens **Wyślij później** over it, as on the web: only while
    /// there is something to send.
    pub(super) fn dm_send_menu_opens(&mut self, e: &Event) -> bool {
        if !matches!(e, Event::Secondary | Event::Key(Key::Menu))
            || self.social.pending
            || self.dm_schedule_place().is_none()
        {
            return false;
        }
        let a = self.social_area();
        let Some(send) = self.dm_row(a.x, a.width).send else {
            return false;
        };
        let open = match e {
            Event::Secondary => self.pointer.is_some_and(|(x, y)| send.contains(x, y)),
            _ => self.social.home.focus == Some(Button::Submit),
        };
        if !open {
            return false;
        }
        let p = &mut self.social;
        let menu = SendMenu::new(send, Timestamp::now(), &clock::zone());
        p.later.menu = Some(Box::new(menu));
        p.hover = None;
        p.pressed = None;
        p.notice = "";
        true
    }
    /// Takes every event while the menu is open. A preset gives the draft
    /// its time, **Wybierz termin…** opens the popover on it, and the
    /// keyboard goes back to the field.
    pub(super) fn dm_send_menu_event(&mut self, e: &Event) -> bool {
        let Some(layout) = self.dm_menu_layout() else {
            self.social.later.menu = None;
            return false;
        };
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave => self.pointer = None,
            _ => {}
        }
        let pointer = self.pointer;
        let Some(menu) = self.social.later.menu.as_deref_mut() else {
            return false;
        };
        match menu.event(e, &layout, pointer) {
            send_menu::Outcome::Open => {}
            send_menu::Outcome::Closed => self.close_dm_menu(),
            send_menu::Outcome::Chosen(Item::At(at)) => {
                self.social.later.at = Some(at);
                self.close_dm_menu();
            }
            send_menu::Outcome::Chosen(Item::Pick) => {
                self.close_dm_menu();
                self.open_dm_when();
            }
        }
        true
    }
    fn close_dm_menu(&mut self) {
        let p = &mut self.social;
        p.later.menu = None;
        p.home.focus = None;
        p.hover = None;
        p.pressed = None;
        self.give_field_keys(true);
    }
    /// The menu's rows for the accessibility tree.
    pub(super) fn dm_menu_controls(&self) -> Option<Vec<(Button, Rect, &'static str)>> {
        let layout = self.dm_menu_layout()?;
        let rows = layout.rows.iter();
        Some(
            rows.filter_map(|&(r, i)| Some((Button::SendLater(i?), r, "")))
                .collect(),
        )
    }
    pub(super) fn paint_dm_send_menu(&self, s: &mut Surface) {
        if let (Some(menu), Some(layout)) = (self.dm_menu(), self.dm_menu_layout()) {
            self.paint_send_menu(s, menu, &layout)
        }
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
        let content = match p.content() {
            Ok(content) => content,
            Err(why) => {
                p.unsent = why;
                return true;
            }
        };
        if content.is_empty() && p.files.is_empty() {
            return true;
        }
        if !p.files_up() {
            p.unsent = web!("composer.waitForAttachments");
            return true;
        }
        if let Some(problem) = clock::problem(at, Timestamp::now()) {
            p.unsent = if matches!(problem, clock::Problem::TooFar) {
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
                files: p.files.clone(),
            },
        );
        p.notice = "";
        p.draft_leaves(true);
        p.pending = true;
        p.transferring = op.is_transfer();
        p.hover = None;
        self.action = Some(Action::Social(op));
        true
    }
    pub(super) fn paint_dm_when(&self, s: &mut Surface) {
        if let (Some(when), Some(card)) = (self.dm_when(), self.dm_when_card()) {
            self.paint_when(s, when, &card)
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
        scene.open_dm_when();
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
            // Over the field, 8 px above its form, as the web's stands:
            // right-aligned and 320 wide, or the field's width on a phone.
            let gap = if w >= 768 { 12 } else { 10 };
            assert_eq!(card.frame.y + card.frame.height as i32, field.y - gap);
            if w >= 768 {
                assert_eq!(card.frame.width, 320);
                assert_eq!(
                    card.frame.x + card.frame.width as i32,
                    field.x + field.width as i32
                );
            } else {
                assert_eq!(card.frame.x, field.x);
                assert_eq!(card.frame.width, field.width);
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
        // A press beside it, or beside the menu, closes it and lands.
        let mut slots = row(&scene).slots.into_iter();
        let format = Some(Button::Write(Control::Format));
        let (_, aa) = slots.find(|s| s.0 == format).unwrap();
        // The menu lies over the first pixels of the row it is raised in.
        let aa = Rect { y: aa.y + 12, ..aa };
        let send = row(&scene).send.unwrap();
        for menu in [false, true] {
            scene.event(Event::Move(send.x + 4, send.y + 4), 0);
            if menu {
                scene.event(Event::Secondary, 0);
                assert!(scene.dm_menu().is_some());
            } else {
                scene.open_dm_when()
            }
            click(&mut scene, aa);
            assert!(scene.dm_when().is_none() && scene.dm_menu().is_none());
            assert_eq!(scene.social.format, !menu, "Aa was pressed");
        }
        assert_eq!(scene.social.later.at, None);
        // A day pressed in the grid is chosen; Zaplanuj takes it. One after
        // tomorrow, whose 9:00 is still ahead, from the next month when this
        // one has none left.
        scene.open_dm_when();
        let later_day = |scene: &ChatScene| {
            let area = scene.dm_when_card().unwrap().area;
            let a = area.rect();
            let picker = &scene.dm_when().unwrap().picker;
            let tomorrow = clock::ordinal(picker.today()) + 1;
            (a.y..a.y + a.height as i32)
                .step_by(3)
                .flat_map(|y| (a.x..a.x + a.width as i32).step_by(3).map(move |x| (x, y)))
                .find_map(|(x, y)| match picker.hit(area, x, y) {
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
        scene.open_dm_when();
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
        assert!(scene.typing(), "and the caret is in the field");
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
            assert_eq!(scene.social.unsent, problem);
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
    fn the_send_button_offers_the_webs_presets_and_the_picker() {
        use crate::chat_ops::agenda::send_menu::{Preset, presets};
        crate::language::sign_in(crate::language::Locale::Pl);
        let mut scene = dm_plain(1280, 800);
        // With nothing to send there is no button and no menu.
        assert!(row(&scene).send.is_none());
        scene.event(Event::Secondary, 0);
        assert!(scene.dm_menu().is_none());
        scene.event(Event::Text("Później".into()), 0);
        // A reader hears that the button opens a menu, closed for now.
        let tree = Snapshot::new(1., None, Some(&scene));
        let submit = tree
            .items
            .iter()
            .find(|i| i.node.label() == Some(web!("composer.send")))
            .expect("the send button");
        assert_eq!(submit.node.has_popup(), Some(accesskit::HasPopup::Menu));
        assert_eq!(submit.node.is_expanded(), Some(false));
        let send = row(&scene).send.unwrap();
        scene.event(Event::Move(send.x + 4, send.y + 4), 0);
        scene.event(Event::Secondary, 0);
        // The web's presets for now, the rule, then Wybierz termin….
        let offered = presets(Timestamp::now(), &clock::zone());
        let menu = scene.dm_menu().expect("the menu");
        let items: Vec<Item> = menu.items().map(|(i, _)| i).collect();
        let want: Vec<Item> = offered
            .iter()
            .map(|&(_, at)| Item::At(at))
            .chain([Item::Pick])
            .collect();
        assert_eq!(items, want);
        assert_eq!(menu.cursor, 0, "the first row is lit, as on the web");
        // It opens up and to the left of the button's top right corner, as
        // far over it as the web's.
        use crate::context_menu::reach;
        let layout = scene.dm_menu_layout().unwrap();
        let card = layout.card;
        let corner = (send.x + send.width as i32, send.y);
        assert_eq!(card.x + card.width as i32, corner.0 + reach(card.width));
        assert_eq!(card.y + card.height as i32, corner.1 + reach(card.height));
        assert_eq!(layout.rows.iter().filter(|(_, i)| i.is_none()).count(), 1);
        // A screen reader hears a menu named as the web's, its rows inside.
        let tree = Snapshot::new(1., None, Some(&scene));
        let menu_node = tree
            .items
            .iter()
            .find(|i| i.node.label() == Some(web!("composer.schedule.menu")))
            .expect("the menu's node");
        assert_eq!(menu_node.node.role(), Role::Menu);
        let rows: Vec<_> = tree
            .items
            .iter()
            .filter(|i| i.node.role() == Role::MenuItem)
            .collect();
        assert_eq!(rows.len(), items.len());
        assert!(rows[0].focused);
        assert_eq!(
            rows.last().unwrap().node.label(),
            Some(web!("composer.schedule.pick"))
        );
        // Tomorrow at 9:00 gives the draft its time; nothing is sent.
        let (k, tomorrow) = offered
            .iter()
            .enumerate()
            .find_map(|(k, &(p, at))| (p == Preset::Tomorrow).then_some((k, at)))
            .unwrap();
        for _ in 0..k {
            key(&mut scene, Key::Down);
        }
        key(&mut scene, Key::Enter);
        assert!(scene.dm_menu().is_none());
        assert!(scene.take_action().is_none());
        assert_eq!(scene.social.later.at, Some(tomorrow));
        assert_eq!(scene.social.field.body, "Później");
        assert!(row(&scene).chip.is_some());
        // The menu key on the button opens it too; Wybierz termin… opens
        // the popover on the draft's time.
        scene.social.home.focus = Some(Button::Submit);
        key(&mut scene, Key::Menu);
        assert!(scene.dm_menu().is_some());
        key(&mut scene, Key::End);
        key(&mut scene, Key::Enter);
        assert!(scene.dm_menu().is_none());
        assert_eq!(scene.dm_when().unwrap().picker.at(), Some(tomorrow));
        key(&mut scene, Key::Escape);
        assert!(scene.dm_when().is_none());
        // Escape and a press beside it close it with the time kept.
        for close in [Event::Key(Key::Escape), Event::Down] {
            let send = row(&scene).send.unwrap();
            scene.event(Event::Move(send.x + 4, send.y + 4), 0);
            scene.event(Event::Secondary, 0);
            assert!(scene.dm_menu().is_some());
            scene.event(Event::Move(2, 2), 0);
            scene.event(close, 0);
            assert!(scene.dm_menu().is_none());
            assert_eq!(scene.social.later.at, Some(tomorrow));
        }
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
