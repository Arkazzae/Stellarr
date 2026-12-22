//! A time for the channel's draft, as the web's composer keeps one: the
//! schedule popover over the field picks it, from **/schedule** or from the
//! send button's **Wyślij później** menu; the chip shows it in the row where
//! the field has room and over the box where it does not; the box takes the
//! accent edge and the send button says **Zaplanuj**. Sending then schedules
//! the words, the files and the reply instead of posting them, and only a
//! saved message takes them and the time from the field. An open thread's
//! field takes a time the same way, from its plus menu's **Zaplanuj
//! wiadomość**.
use super::*;
use crate::accessibility::{Snapshot, Target};
use crate::chat_ops::agenda::send_menu::{self, Item, SendMenu};
use crate::chat_ops::agenda::when::{self, Card, Outcome, Over, When};
use crate::chat_ops::agenda::{picker, schedule_refusal};
use crate::composer::chips::{Chip, Place};
use accesskit::{Node, Role};
use stellarr_client::chat_ops::agenda::clock::{self, Timestamp};
use stellarr_client::chat_ops::agenda::{Request, View};
use stellarr_client::chat_ops::{Op, ResultView};

/// The popover and menu of the open field, the channel's or a thread's,
/// and the message on its way. A channel draft's time is its room's.
#[derive(Default)]
pub(crate) struct Timing {
    when: Option<Box<When>>,
    menu: Option<Box<SendMenu>>,
    /// The field the popover or the menu opened for: either goes once
    /// that field is no longer the open one.
    place: Option<Place>,
    /// The message sent for later and waiting for its answer.
    out: Option<Out>,
    /// The number the last one went under.
    tag: u64,
    /// The times of the threads' drafts, by channel and first message.
    pub(crate) threads: std::collections::HashMap<(usize, String), Timestamp>,
}
impl Timing {
    fn close(&mut self) {
        self.when = None;
        self.menu = None;
        self.place = None;
    }
}

/// What a message sent for later took from its field, under the number
/// its answer comes back with.
struct Out {
    tag: u64,
    place: Place,
    chips: Vec<u64>,
    words: String,
}

/// What stands open over a message field for its time, with its card.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Open {
    Month(Rect),
    Menu(Rect),
}
impl Open {
    /// Whether `e`, with the pointer there, closes it and goes on to what is
    /// under it: a press beside it, and under the menu the wheel, as on the
    /// web, where `useLayer` only listens to them.
    pub fn lets_by(self, e: &Event, pointer: Option<(i32, i32)>) -> bool {
        let (Self::Month(card) | Self::Menu(card)) = self;
        let heard = match e {
            Event::Down | Event::Secondary => true,
            Event::Scroll(_) => matches!(self, Self::Menu(_)),
            _ => false,
        };
        heard && pointer.is_some_and(|(x, y)| !card.contains(x, y))
    }
}

impl ChatScene {
    /// Whether the channel's draft can take a time: a channel to write in
    /// and its field on screen.
    pub(crate) fn channel_schedules(&self) -> bool {
        self.live.is_some() && !self.no_text() && !self.panel.reading()
    }
    /// The channel draft's time, while its field can schedule.
    pub(crate) fn channel_later_at(&self) -> Option<Timestamp> {
        self.room()
            .send_at
            .filter(|_| self.channel_schedules() && !self.taping())
    }
    fn channel_time_label(&self) -> Option<String> {
        let at = self.channel_later_at()?;
        Some(picker::when_label(at, Timestamp::now(), &clock::zone()))
    }
    /// Whether the time stands in the row of a box `wide`, before the words:
    /// not in a narrow one, and never beside code.
    fn channel_time_inline(&self, wide: u32) -> bool {
        wide >= when::ROOM_FOR_TIME && !self.room().draft.is_code()
    }
    /// The chip's strip over a box `field`, while the time is not in it.
    pub(crate) fn channel_time_strip_at(&self, field: Rect) -> u32 {
        if self.channel_later_at().is_some() && !self.channel_time_inline(field.width) {
            when::STRIP as u32
        } else {
            0
        }
    }
    /// The box as what stands over it sees it: lifted by the chip's strip.
    pub(crate) fn channel_base(&self) -> Rect {
        let f = self.geometry.field;
        let strip = self.channel_time_strip_at(f) as i32;
        Rect::new(f.x, f.y - strip, f.width, f.height)
    }
    /// What a time takes from the words: the chip's room before them when
    /// it stands in the row, and the wider send button.
    pub(crate) fn channel_time_room(&self, field: Rect, send: Option<u32>) -> (u32, u32) {
        let Some(label) = self.channel_time_label() else {
            return (0, 0);
        };
        let shift = if self.channel_time_inline(field.width) {
            when::chip_width(&label, self.shell.coarse) + when::BESIDE_CHIP
        } else {
            0
        };
        let grow = send.map_or(0, |w| when::later_width().saturating_sub(w));
        (shift, grow)
    }
    /// The chip and its ×: before the words in the row, or over the box.
    pub(crate) fn channel_time_chip(&self) -> Option<(Rect, Rect)> {
        let label = self.channel_time_label()?;
        let (g, coarse) = (&self.geometry, self.shell.coarse);
        if !self.channel_time_inline(g.field.width) {
            return Some(when::chip_rects(g.field, None, &label, coarse));
        }
        // A command in the row has the words' room to itself.
        if self.commanding() {
            return None;
        }
        let wide = when::chip_width(&label, coarse) + when::BESIDE_CHIP;
        let words = g.text.x - wide as i32;
        Some(when::chip_rects(g.field, Some(words), &label, coarse))
    }
    /// The chip's ×, after the plus and before the field.
    pub(crate) fn channel_time_controls(&self, list: &mut Vec<(Control, Rect)>) {
        if let Some((_, remove)) = self.channel_time_chip() {
            list.push((Control::DropTime, remove));
        }
    }
    /// The × drops the time: the draft goes out at once again.
    pub(crate) fn drop_channel_time(&mut self) {
        self.rooms[self.active].send_at = None;
        self.rooms[self.active].refusal.clear();
        self.focus.focused = Some(Control::Input);
        self.relayout();
    }
    /// The open field that can take a time: the thread's while one is
    /// read, as the web's composer moves into the thread, or else the
    /// channel's.
    pub(crate) fn later_place(&self) -> Option<Place> {
        if !self.panel.reading() {
            return self.channel_schedules().then(|| self.active.into());
        }
        let (room, root) = self.thread_later_key()?;
        Some(Place {
            room,
            thread: Some(root),
        })
    }
    /// The open field's time.
    fn later_at(&self) -> Option<Timestamp> {
        if self.panel.reading() {
            self.thread_later_at()
        } else {
            self.channel_later_at()
        }
    }
    fn set_later_at(&mut self, at: Option<Timestamp>) {
        if !self.panel.reading() {
            self.rooms[self.active].send_at = at;
            return self.relayout();
        }
        let Some(key) = self.thread_later_key() else {
            return;
        };
        match at {
            Some(at) => self.timing.threads.insert(key, at),
            None => self.timing.threads.remove(&key),
        };
        self.fit_thread();
    }
    /// **/schedule**, the thread's **Zaplanuj wiadomość** and **Wybierz
    /// termin…** open the popover on the draft's time, or tomorrow at 9:00.
    pub(crate) fn open_later_when(&mut self) {
        let Some(place) = self.later_place() else {
            return;
        };
        self.timing.place = Some(place);
        let when = When::new(self.later_at(), self.shell.coarse);
        self.timing.when = Some(Box::new(when));
        self.timing.menu = None;
        self.focus.hovered = None;
        self.focus.pressed = None;
    }
    /// Whether the field the popover or the menu opened for is still the
    /// open one: a thread that closed under them takes them along.
    fn timing_here(&self) -> bool {
        self.timing.place.is_some() && self.later_place() == self.timing.place
    }
    /// The month stands over a message field: the keys are in it, and the
    /// box has lost its light with them.
    pub(crate) fn choosing_time(&self) -> bool {
        self.later_when().is_some() || self.dm_when().is_some()
    }
    /// The month or the menu of times took the keys from the field.
    pub(crate) fn timing_open(&self) -> bool {
        self.choosing_time() || self.later_menu().is_some() || self.dm_menu().is_some()
    }
    pub(crate) fn later_when(&self) -> Option<&When> {
        let when = self.timing.when.as_deref()?;
        self.timing_here().then_some(when)
    }
    /// Right-aligned with the box, over the bar, the files and what else
    /// stands on it, as the web's popover stands over its form.
    pub(crate) fn later_when_card(&self) -> Option<Card> {
        let when = self.later_when()?;
        if self.panel.reading() {
            let (field, over) = self.thread_when_place()?;
            return Some(when.card(field, over, self.geometry.w, Over::Thread));
        }
        let (g, top) = (&self.geometry, self.over_bar());
        Some(when.card(g.field, top, g.w, Over::Page))
    }
    fn later_menu(&self) -> Option<&SendMenu> {
        let menu = self.timing.menu.as_deref()?;
        self.timing_here().then_some(menu)
    }
    pub(crate) fn later_menu_layout(&self) -> Option<send_menu::Layout> {
        let menu = self.later_menu()?;
        let g = &self.geometry;
        Some(menu.layout((g.w, g.h), self.shell.coarse))
    }
    /// Whether the send button offers **Wyślij później**: there is
    /// something to send and nothing is on its way.
    fn later_menu_offered(&self) -> bool {
        let Some(place) = self.later_place() else {
            return false;
        };
        let free = self
            .live
            .as_ref()
            .is_some_and(|l| l.pending[self.active].is_none())
            && !self.sending_later(&place)
            && !self.tools.is_open();
        if place.thread.is_some() {
            return free && self.thread_send_rect().is_some();
        }
        free && self.show_send() && (!self.room().draft.body.trim().is_empty() || self.chips_go())
    }
    /// Whether a message the field at `place` sent for later waits for its
    /// answer: the field sends nothing more until it comes.
    pub(crate) fn sending_later(&self, place: &Place) -> bool {
        self.timing.out.as_ref().is_some_and(|o| o.place == *place)
    }
    pub(crate) fn channel_sending_later(&self, room: usize) -> bool {
        self.sending_later(&room.into())
    }
    /// The card of what is open here, the month or the menu.
    fn later_card(&self) -> Option<Open> {
        let month = self.later_when_card().map(|card| Open::Month(card.frame));
        month.or_else(|| Some(Open::Menu(self.later_menu_layout()?.card)))
    }
    /// Closes the month or the menu under a press beside it, which goes on
    /// to what is under it. Whether it did.
    pub(crate) fn channel_later_lets_by(&mut self, e: &Event) -> bool {
        // Until it moves, only the thread knows where the pointer is.
        let pointer = self.pointer.or(self.panel.pointed());
        let open = self.later_card();
        let beside = open.is_some_and(|open| open.lets_by(e, pointer));
        if beside {
            self.close_later()
        }
        beside
    }
    /// Back to the field, where typing goes on.
    fn close_later(&mut self) {
        self.timing.close();
        self.focus.hovered = None;
        self.focus.pressed = None;
        if self.panel.reading() {
            self.thread_field_focus();
        } else {
            self.focus.focused = Some(Control::Input);
        }
    }
    pub(crate) fn choose_later_time(&mut self, at: Timestamp) {
        if let Some(place) = self.later_place() {
            self.field_notice(&place, "");
        }
        self.set_later_at(Some(at));
        self.close_later();
    }
    /// The popover and the menu take every event while open, but for the
    /// pointer's moves and the wheel beside the popover, which the web's
    /// `SchedulePicker` leaves alone. Closed, a right click on the send
    /// button or the menu key on it opens the menu.
    pub(crate) fn channel_timing_event(&mut self, e: &Event) -> bool {
        if self.timing.when.is_some() {
            let Some(card) = self.later_when_card() else {
                self.timing.close();
                return false;
            };
            match e {
                Event::Move(x, y) => self.pointer = Some((*x, *y)),
                Event::Leave => self.pointer = None,
                _ => {}
            }
            // Beside it, only the thread knows where the pointer is.
            let pointer = self.pointer.or(self.panel.pointed());
            match e {
                Event::Move(..) | Event::Scroll(_) | Event::Aside(_) if card.beside(pointer) => {
                    return false;
                }
                // What lies under it is no longer pointed at.
                Event::Move(..) => {
                    self.panel.unpoint();
                    self.refresh()
                }
                _ => {}
            }
            let Some(when) = self.timing.when.as_deref_mut() else {
                return false;
            };
            match when.event(e, &card, pointer) {
                Outcome::Open => {}
                Outcome::Cancelled => self.close_later(),
                Outcome::Chosen(at) => self.choose_later_time(at),
            }
            return !matches!(e, Event::Leave);
        }
        if self.timing.menu.is_some() {
            let Some(layout) = self.later_menu_layout() else {
                self.timing.close();
                return false;
            };
            match e {
                Event::Move(x, y) => self.pointer = Some((*x, *y)),
                Event::Leave => self.pointer = None,
                _ => {}
            }
            let pointer = self.pointer;
            let Some(menu) = self.timing.menu.as_deref_mut() else {
                return false;
            };
            match menu.event(e, &layout, pointer) {
                send_menu::Outcome::Open => {}
                send_menu::Outcome::Closed => self.close_later(),
                send_menu::Outcome::Chosen(Item::At(at)) => self.choose_later_time(at),
                send_menu::Outcome::Chosen(Item::Pick) => {
                    self.timing.menu = None;
                    self.open_later_when();
                }
            }
            return true;
        }
        let reading = self.panel.reading();
        let open = match e {
            Event::Secondary if reading => self.thread_send_pointed(),
            Event::Secondary => self.hit() == Some(Control::Send),
            Event::Key(Key::Menu) if reading => self.thread_send_focused(),
            Event::Key(Key::Menu) => self.focus.focused == Some(Control::Send),
            _ => false,
        };
        if !open || !self.later_menu_offered() {
            return false;
        }
        let send = if reading {
            self.thread_send_rect()
        } else {
            Some(self.geometry.send)
        };
        let Some(send) = send else {
            return false;
        };
        let menu = SendMenu::new(send, Timestamp::now(), &clock::zone());
        self.timing.menu = Some(Box::new(menu));
        self.timing.place = self.later_place();
        self.focus.hovered = None;
        self.focus.pressed = None;
        true
    }
    /// Sends the draft for later: its words, the files once all are up, and
    /// the reply, at its time. Refused under the field when that time has
    /// passed or lies too far, with everything kept. The words, the files
    /// and the time leave the field only once the server keeps the message.
    pub(crate) fn schedule_channel_draft(&mut self) {
        let Some(at) = self.channel_later_at() else {
            return;
        };
        let room = self.active;
        if self.live.as_ref().is_none_or(|l| l.pending[room].is_some())
            || self.timing.out.is_some()
            || !self.preedit.is_empty()
        {
            return;
        }
        let draft = &self.room().draft;
        let (words, content) = (draft.body.clone(), draft.content());
        let files = if self.chips_go() {
            match self.chips.ready(room) {
                Some(ready) => ready,
                None => return,
            }
        } else {
            vec![]
        };
        if words.trim().is_empty() && files.is_empty() {
            return;
        }
        if let Some(problem) = clock::problem(at, Timestamp::now()) {
            let why = if matches!(problem, clock::Problem::TooFar) {
                web!("composer.schedule.tooFar")
            } else {
                web!("composer.schedule.passed")
            };
            return self.refuse(room, why);
        }
        if let Some(why) = Draft::refused(&content) {
            return self.refuse(room, why);
        }
        let (chips, ids): (Vec<u64>, Vec<String>) = files.into_iter().unzip();
        let request = later_request(ids, content, at);
        let op = match &self.room().mode {
            Some(Mode::Reply(id, _)) => Op::ThreadPost(id.clone(), Box::new(Op::Agenda(request))),
            _ => Op::Agenda(request),
        };
        self.refuse(room, "");
        self.send_later(room.into(), chips, words, op);
        self.focus.focused = Some(Control::Input);
    }
    /// The open thread's draft for later, as the channel's: its words and
    /// its files once all are up, as a reply to the thread's first message.
    /// Refused over its field when the time has passed or lies too far.
    pub(crate) fn schedule_thread_draft(&mut self) {
        let (Some(at), Some((room, root))) = (self.thread_later_at(), self.thread_later_key())
        else {
            return;
        };
        if self.live.as_ref().is_none_or(|l| l.pending[room].is_some())
            || self.timing.out.is_some()
            || !self.preedit.is_empty()
        {
            return;
        }
        let place = Place {
            room,
            thread: Some(root.clone()),
        };
        let draft = self.thread_draft();
        let (words, content) = draft.map_or_else(Default::default, |draft| {
            (draft.body.clone(), draft.content())
        });
        if words.trim().is_empty() && !self.chips.any(&place) {
            return;
        }
        let Some(files) = self.chips.ready(&place) else {
            return;
        };
        if let Some(problem) = clock::problem(at, Timestamp::now()) {
            let said = if matches!(problem, clock::Problem::TooFar) {
                web!("composer.schedule.tooFar")
            } else {
                web!("composer.schedule.passed")
            };
            return self.field_notice(&place, said);
        }
        if let Some(why) = Draft::refused(&content) {
            return self.field_notice(&place, why);
        }
        let (chips, ids): (Vec<u64>, Vec<String>) = files.into_iter().unzip();
        let request = later_request(ids, content, at);
        let op = Op::ThreadPost(root, Box::new(Op::Agenda(request)));
        self.field_notice(&place, "");
        self.send_later(place, chips, words, op);
    }
    /// The number of the next operation whose answer comes back under one.
    pub(crate) fn next_tag(&mut self) -> u64 {
        self.timing.tag += 1;
        self.timing.tag
    }
    /// Sends `op` under a new number and keeps what it took from the field
    /// at `place` until its answer comes back under that number.
    fn send_later(&mut self, place: Place, chips: Vec<u64>, words: String, op: Op) {
        let tag = self.next_tag();
        let room = place.room;
        self.timing.out = Some(Out {
            tag,
            place,
            chips,
            words,
        });
        self.action = Some(Action::Chat(room, Op::Tagged(tag, Box::new(op))));
    }
    /// The answer to a message sent for later, known by its number: saved,
    /// its words, files, reply and time leave the field; refused, they all
    /// stay and the notice says why. An answer under another number is
    /// one the scene stopped waiting for.
    pub(crate) fn channel_later_answer(&mut self, tag: u64, view: ResultView) {
        let Some(out) = self.timing.out.take_if(|o| o.tag == tag) else {
            return;
        };
        let ResultView::Agenda(View::Changed(..)) = view else {
            if let ResultView::Error(e) = view {
                self.field_notice(&out.place, schedule_refusal(e));
            }
            return;
        };
        let used = |c: &Chip| out.chips.contains(&c.id);
        while let Some(n) = self.chips.list(&out.place).iter().position(used) {
            self.chips.remove(&out.place, n);
        }
        match out.place.thread {
            Some(root) => self.thread_later_saved((out.place.room, root), &out.words),
            None => {
                let r = &mut self.rooms[out.place.room];
                r.draft.consume(&out.words);
                r.send_at = None;
                r.cancel();
                r.refusal.clear();
            }
        }
        self.chips_moved();
    }
    /// An assistive tool's focus on a control of the popover or the menu.
    pub(crate) fn channel_timing_focus(&mut self, c: Control) -> bool {
        match c {
            Control::TimeSpot(spot) => {
                let when = self.timing.when.as_deref_mut();
                when.is_some_and(|when| when.aim(spot))
            }
            Control::LaterRow(i) => {
                if let Some(menu) = self.timing.menu.as_deref_mut() {
                    menu.cursor = usize::from(i);
                }
                true
            }
            _ => false,
        }
    }
    /// The popover as a modal dialog named by its month, or the menu named
    /// as the web's, with their controls. False while neither is open.
    pub(crate) fn accessible_channel_timing(&self, tree: &mut Snapshot) -> bool {
        if let (Some(when), Some(card)) = (self.later_when(), self.later_when_card()) {
            let at = |spot| Target::Shell(Control::TimeSpot(spot));
            when.read(tree, &card, at);
            return true;
        }
        let (Some(menu), Some(layout)) = (self.later_menu(), self.later_menu_layout()) else {
            return false;
        };
        let mut node = Node::new(Role::Menu);
        node.set_label(web!("composer.schedule.menu"));
        tree.plain(Target::Read, layout.card, node);
        tree.enter();
        for &(r, i) in &layout.rows {
            let (Some(i), Some(name)) = (i, i.and_then(|i| menu.name(i))) else {
                continue;
            };
            let focused = menu.cursor == i;
            let target = Target::Shell(Control::LaterRow(i as u8));
            tree.control(target, r, Role::MenuItem, &name, focused);
        }
        true
    }
    pub(crate) fn paint_channel_timing(&self, s: &mut Surface) {
        if let (Some(when), Some(card)) = (self.later_when(), self.later_when_card()) {
            self.paint_when(s, when, &card);
        }
        if let (Some(menu), Some(layout)) = (self.later_menu(), self.later_menu_layout()) {
            self.paint_send_menu(s, menu, &layout);
        }
    }
    /// The accent edge and the chip.
    pub(crate) fn paint_channel_time(&self, s: &mut Surface) {
        let Some(at) = self.channel_later_at() else {
            return;
        };
        self.paint_scheduled_edge(s, self.geometry.field);
        if let Some(chip) = self.channel_time_chip() {
            self.paint_time_chip(s, chip, at, self.look(Control::DropTime));
        }
    }
}

/// The message for later: the words at the time's minute, with the files
/// when there are any.
fn later_request(ids: Vec<String>, content: String, at: Timestamp) -> Request {
    let minute = clock::utc_minute(at);
    if ids.is_empty() {
        Request::Save(content, minute)
    } else {
        Request::Attached(ids, content, minute)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_ops::agenda::{send_menu::presets, when::Spot};

    /// A channel with "Lunch" in its field.
    fn scene(w: u32) -> ChatScene {
        crate::language::sign_in(crate::language::Locale::Pl);
        let mut scene = ChatScene::connected(
            w,
            800,
            "S".into(),
            "Me".into(),
            vec!["general".into(), "other".into()],
        );
        scene.focus.focused = Some(Control::Input);
        scene.event(Event::Text("Lunch".into()), 0);
        scene
    }
    fn key(scene: &mut ChatScene, k: Key) {
        scene.event(Event::Key(k), 0);
    }
    fn tomorrow_at_nine() -> Timestamp {
        let zone = clock::zone();
        let today = clock::wall(Timestamp::now(), &zone).date;
        clock::instant_at(clock::add_days(today, 1), 9, 0, &zone).unwrap()
    }
    fn named(scene: &ChatScene, c: Control) -> Option<String> {
        let tree = Snapshot::new(1., None, Some(scene));
        let item = tree
            .items
            .iter()
            .find(|i| *i.target() == Target::Shell(c))?;
        item.node.label().map(str::to_owned)
    }
    /// The message the field sent for later, and the number its answer
    /// comes back under.
    fn later(scene: &mut ChatScene) -> (u64, Op) {
        match scene.take_action() {
            Some(Action::Chat(0, Op::Tagged(tag, op))) => (tag, *op),
            other => panic!("{other:?}"),
        }
    }
    fn answer(scene: &mut ChatScene, tag: u64, view: ResultView) {
        scene.chat_result(0, ResultView::Tagged(tag, Box::new(view)));
    }
    fn saved(scene: &mut ChatScene, tag: u64) {
        let view = View::Changed("Zapisano wiadomość", Request::AccountQueue);
        answer(scene, tag, ResultView::Agenda(view));
    }
    fn notice(scene: &ChatScene) -> &str {
        &scene.room().refusal
    }

    /// Each day of the month is a button of a group, as on the web: one that
    /// can be chosen by a reader's press, though Tab has a single stop there.
    #[test]
    fn a_reader_has_every_day_of_the_month() {
        use accesskit::{Action as Request, AriaCurrent, Toggled};
        let mut scene = scene(1280);
        scene.run_named("schedule");
        scene.timing.when = Some(Box::new(When::sample()));
        let read = |scene: &ChatScene| Snapshot::new(1., None, Some(scene)).items;
        let items = read(&scene);
        let at = |name: &str| {
            let place = items.iter().position(|i| i.node.label() == Some(name));
            place.unwrap_or_else(|| panic!("{name}"))
        };
        let chosen = at("wtorek, 22 grudnia 2026");
        let grid = items[chosen].inside.unwrap();
        assert_eq!(items[grid].node.role(), Role::Group);
        assert_eq!(items[grid].node.label(), Some("Grudzień 2026"));
        let days: Vec<_> = items.iter().filter(|i| i.inside == Some(grid)).collect();
        assert_eq!(days.len(), 31);
        let on = Some(Toggled::True);
        assert_eq!(days.iter().filter(|i| i.node.toggled() == on).count(), 1);
        assert!(items[chosen].node.toggled() == on && items[chosen].focused);
        let today = &items[at("poniedziałek, 21 grudnia 2026")].node;
        assert_eq!(today.aria_current(), Some(AriaCurrent::Date));
        assert!(!today.supports_action(Request::Focus));
        let past = &items[at("niedziela, 20 grudnia 2026")];
        assert!(past.node.is_disabled());
        assert!(!past.focus(None, Some(&mut scene)));
        let day = &items[at("czwartek, 24 grudnia 2026")];
        assert!(day.node.supports_action(Request::Click));
        assert!(day.focus(None, Some(&mut scene)));
        scene.event(day.press(), 0);
        let focused = |scene: &ChatScene| {
            let item = read(scene).into_iter().find(|i| i.focused).unwrap();
            (item.node.role(), item.node.label().unwrap().to_owned())
        };
        let day = "czwartek, 24 grudnia 2026".to_owned();
        assert_eq!(focused(&scene), (Role::Button, day));
        // With the chosen day in another month its grid has the keyboard.
        key(&mut scene, Key::PageDown);
        assert_eq!(focused(&scene), (Role::Group, "Styczeń 2027".into()));
    }

    #[test]
    fn slash_schedule_gives_the_draft_a_time_that_its_send_schedules() {
        let mut inline = [false; 2];
        for w in [1280, 560] {
            let mut scene = scene(w);
            scene.run_named("schedule");
            let card = scene.later_when_card().expect("the popover");
            assert!(scene.keys_over_field(), "no caret under the month");
            let field = scene.geometry.field;
            // Over the field, right-aligned with it or as wide on a phone.
            let gap = if w < 768 { 10 } else { 12 };
            assert_eq!(card.frame.y + card.frame.height as i32, field.y - gap);
            let right = field.x + field.width as i32;
            assert_eq!(card.frame.x + card.frame.width as i32, right);
            assert_eq!(card.frame.width, if w < 768 { field.width } else { 320 });
            // A modal dialog named by its month, the chosen day focused and
            // the page under it out of reach.
            let popover = scene.later_when().unwrap();
            assert_eq!(popover.focus, Spot::Pick(picker::Part::Grid));
            let month = popover.picker.month();
            let tree = Snapshot::new(1., None, Some(&scene));
            let dialog = tree.items.iter().find(|i| i.node.label() == Some(&month));
            assert_eq!(dialog.expect("the dialog").node.role(), Role::Dialog);
            assert_eq!(tree.around(), Some(month.as_str()));
            // An arrow that leads nowhere is there all the same.
            let back = web!("composer.schedule.previousMonth");
            let back = tree.items.iter().find(|i| i.node.label() == Some(back));
            let off = back.expect("the arrow").node.is_disabled();
            assert_eq!(off, !popover.picker.can_back());
            // What the time comes to is told as it changes.
            let note = tree.items.iter().find(|i| i.node.live().is_some());
            let note = note.and_then(|i| i.node.label()).unwrap();
            assert!(note.contains(web!("composer.schedule.limit")), "{note}");
            assert!(
                tree.items
                    .iter()
                    .all(|i| *i.target() != Target::Shell(Control::Input))
            );
            // Tab to Zaplanuj and press it: the draft has its time, nothing
            // goes and the words stay.
            for _ in 0..8 {
                if scene.later_when().unwrap().focus == Spot::Confirm {
                    break;
                }
                scene.event(Event::Tab { reverse: false }, 0);
            }
            key(&mut scene, Key::Enter);
            assert!(scene.later_when().is_none());
            assert!(scene.take_action().is_none());
            assert_eq!(scene.room().send_at, Some(tomorrow_at_nine()));
            assert_eq!(scene.room().draft.body, "Lunch");
            assert_eq!(scene.focus.focused, Some(Control::Input));
            // The chip in the row where the field has room, over the box
            // where it does not; the send button says Zaplanuj.
            let g = &scene.geometry;
            let (chip, remove) = scene.channel_time_chip().expect("the chip");
            assert!(chip.contains(remove.x, remove.y));
            let wide = g.field.width >= when::ROOM_FOR_TIME;
            inline[usize::from(wide)] = true;
            if wide {
                assert!(g.field.contains(chip.x, chip.y) && chip.x < g.text.x);
                assert_eq!(scene.over_field(), g.field.y);
            } else {
                assert_eq!(chip.y, g.field.y - when::STRIP);
                assert_eq!(scene.over_field(), g.field.y - when::STRIP);
            }
            assert_eq!(g.send.width, when::later_width());
            assert!(
                g.slots
                    .iter()
                    .all(|(_, s)| s.x + (s.width as i32) <= g.send.x)
            );
            assert!(g.text.x + g.text.width as i32 <= g.send.x);
            assert_eq!(
                named(&scene, Control::Send).as_deref(),
                Some(web!("composer.schedule.send"))
            );
            assert_eq!(
                named(&scene, Control::DropTime).as_deref(),
                Some(web!("composer.schedule.remove"))
            );
            scene.draw(&mut Surface::new(w, 800));
            // Enter schedules the words at the time; only a saved message
            // takes the words and the time from the field.
            key(&mut scene, Key::Enter);
            let minute = clock::utc_minute(tomorrow_at_nine());
            let (tag, op) = later(&mut scene);
            assert!(matches!(
                op,
                Op::Agenda(Request::Save(text, at)) if text == "Lunch" && at == minute
            ));
            key(&mut scene, Key::Enter);
            assert!(scene.take_action().is_none(), "one at a time");
            assert_eq!(
                named(&scene, Control::Send).as_deref(),
                Some(web!("composer.sending"))
            );
            assert_eq!(scene.room().draft.body, "Lunch");
            saved(&mut scene, tag);
            assert!(scene.room().draft.body.is_empty());
            assert_eq!(scene.room().send_at, None);
            assert_eq!(notice(&scene), "");
            assert!(scene.channel_time_chip().is_none());
        }
        assert_eq!(inline, [true, true], "both places of the chip");
    }

    #[test]
    fn a_refused_or_late_time_keeps_the_words_the_reply_and_the_time() {
        let mut scene = scene(1280);
        // Passed already: refused under the field, nothing sent.
        let now = Timestamp::now().as_millisecond();
        scene.rooms[0].send_at = Some(Timestamp::from_millisecond(now - 60_000).unwrap());
        scene.relayout();
        key(&mut scene, Key::Enter);
        assert!(scene.take_action().is_none());
        assert_eq!(notice(&scene), web!("composer.schedule.passed"));
        // A reply goes for later as a reply.
        let at = tomorrow_at_nine();
        scene.rooms[0].send_at = Some(at);
        scene.rooms[0].mode = Some(Mode::Reply("m1".into(), "Ola · hej".into()));
        scene.relayout();
        key(&mut scene, Key::Enter);
        let (tag, op) = later(&mut scene);
        assert!(
            matches!(&op, Op::ThreadPost(root, op)
                if root == "m1"
                    && matches!(&**op, Op::Agenda(Request::Save(text, _)) if text == "Lunch")),
            "{op:?}"
        );
        // Refused: everything stays, and the notice says why.
        let slow = stellarr_client::chat_ops::agenda::refused::SLOW;
        answer(&mut scene, tag, ResultView::Error(slow));
        assert_eq!(scene.room().draft.body, "Lunch");
        assert_eq!(scene.room().send_at, Some(at));
        assert!(matches!(scene.room().mode, Some(Mode::Reply(..))));
        let why = web!("composer.schedule.refused.slowMode");
        assert_eq!(notice(&scene), why);
        // Saved: the reply is settled with the words and the time.
        key(&mut scene, Key::Enter);
        let (tag, _) = later(&mut scene);
        saved(&mut scene, tag);
        assert!(scene.room().mode.is_none());
        assert_eq!(scene.room().send_at, None);
        assert!(scene.room().draft.body.is_empty());
        // The chip's × drops a time; the next Enter posts at once.
        scene.event(Event::Text("Teraz".into()), 0);
        scene.rooms[0].send_at = Some(at);
        scene.relayout();
        scene.activate(Control::DropTime);
        assert_eq!(scene.room().send_at, None);
        key(&mut scene, Key::Enter);
        assert!(matches!(scene.take_action(), Some(Action::Send(0, text)) if text == "Teraz"));
    }

    #[test]
    fn only_its_own_answer_settles_a_message_sent_for_later() {
        let mut scene = scene(1280);
        let at = tomorrow_at_nine();
        scene.rooms[0].send_at = Some(at);
        scene.rooms[0].mode = Some(Mode::Reply("m1".into(), "Ola · hej".into()));
        scene.relayout();
        key(&mut scene, Key::Enter);
        let (tag, _) = later(&mut scene);
        // Another request of the room is answered while it waits: the
        // words, the time and the reply stay, and it still waits.
        scene.chat_result(0, ResultView::Error("offline"));
        let other = View::Changed("Zaplanowano", Request::AccountQueue);
        scene.chat_result(0, ResultView::Agenda(other));
        assert_eq!(scene.room().draft.body, "Lunch");
        assert_eq!(scene.room().send_at, Some(at));
        assert!(matches!(scene.room().mode, Some(Mode::Reply(..))));
        assert!(scene.channel_sending_later(0));
        // Nothing more goes meanwhile, not even at once without the time.
        key(&mut scene, Key::Enter);
        assert!(scene.take_action().is_none());
        scene.activate(Control::DropTime);
        key(&mut scene, Key::Enter);
        assert!(scene.take_action().is_none());
        // An answer under another number settles nothing either.
        answer(&mut scene, tag + 1, ResultView::Error("offline"));
        assert!(scene.channel_sending_later(0));
        assert_eq!(scene.room().draft.body, "Lunch");
        // Its own does, even after the channel changed.
        scene.active = 1;
        saved(&mut scene, tag);
        assert!(!scene.channel_sending_later(0));
        assert!(scene.rooms[0].draft.body.is_empty());
        assert!(scene.rooms[0].mode.is_none());
    }

    #[test]
    fn the_send_button_offers_the_webs_presets_and_the_picker() {
        let mut scene = scene(1280);
        // A reader hears that the button opens a menu, closed for now.
        let tree = Snapshot::new(1., None, Some(&scene));
        let send = tree
            .items
            .iter()
            .find(|i| *i.target() == Target::Shell(Control::Send));
        let send = send.expect("the send button");
        assert_eq!(send.node.has_popup(), Some(accesskit::HasPopup::Menu));
        assert_eq!(send.node.is_expanded(), Some(false));
        let send = scene.geometry.send;
        scene.event(Event::Move(send.x + 4, send.y + 4), 0);
        scene.event(Event::Secondary, 0);
        // Up and to the left of the button's top right corner, as far over
        // it as the web's.
        use crate::context_menu::reach;
        let card = scene.later_menu_layout().expect("the menu").card;
        let corner = (send.x + send.width as i32, send.y);
        assert_eq!(card.x + card.width as i32, corner.0 + reach(card.width));
        assert_eq!(card.y + card.height as i32, corner.1 + reach(card.height));
        // A screen reader hears a menu named as the web's, its rows inside
        // and the first lit; the page under it is out of reach.
        let tree = Snapshot::new(1., None, Some(&scene));
        let menu = tree
            .items
            .iter()
            .find(|i| i.node.label() == Some(web!("composer.schedule.menu")))
            .expect("the menu's node");
        assert_eq!(menu.node.role(), Role::Menu);
        let rows: Vec<_> = tree
            .items
            .iter()
            .filter(|i| i.node.role() == Role::MenuItem)
            .collect();
        let offered = presets(Timestamp::now(), &clock::zone());
        assert_eq!(rows.len(), offered.len() + 1);
        assert!(rows[0].focused);
        assert_eq!(
            rows.last().unwrap().node.label(),
            Some(web!("composer.schedule.pick"))
        );
        assert!(
            tree.items
                .iter()
                .all(|i| *i.target() != Target::Shell(Control::Input))
        );
        // The first preset gives the draft its time; nothing is sent.
        key(&mut scene, Key::Enter);
        assert!(scene.later_menu_layout().is_none());
        assert!(scene.take_action().is_none());
        assert_eq!(scene.room().send_at, Some(offered[0].1));
        assert_eq!(scene.room().draft.body, "Lunch");
        // Writing on with a time set tells nobody, as on the web.
        assert_eq!(scene.take_typing(), Some(0));
        scene.event(Event::Text("!".into()), 10_000);
        assert_eq!(scene.take_typing(), None);
        // The menu key on the button opens it too; Wybierz termin… opens
        // the popover on the draft's time, and Escape keeps the time.
        scene.focus.focused = Some(Control::Send);
        key(&mut scene, Key::Menu);
        assert!(scene.later_menu_layout().is_some());
        key(&mut scene, Key::End);
        key(&mut scene, Key::Enter);
        assert!(scene.later_menu_layout().is_none());
        let picked = scene.later_when().expect("the popover").picker.at();
        assert_eq!(picked, Some(offered[0].1));
        key(&mut scene, Key::Escape);
        assert!(scene.later_when().is_none());
        assert_eq!(scene.room().send_at, Some(offered[0].1));
        // Escape and a press beside it close it with the time kept.
        for close in [Event::Key(Key::Escape), Event::Down] {
            let send = scene.geometry.send;
            scene.event(Event::Move(send.x + 4, send.y + 4), 0);
            scene.event(Event::Secondary, 0);
            assert!(scene.later_menu_layout().is_some());
            assert!(scene.keys_over_field(), "no caret under the menu");
            scene.event(Event::Move(2, 2), 0);
            scene.event(close, 0);
            assert!(scene.later_menu_layout().is_none());
            assert_eq!(scene.room().send_at, Some(offered[0].1));
        }
        // With nothing to send there is no menu.
        scene.rooms[0].draft = Draft::default();
        scene.relayout();
        scene.focus.focused = Some(Control::Send);
        key(&mut scene, Key::Menu);
        assert!(scene.later_menu_layout().is_none());
    }

    #[test]
    fn a_press_beside_the_menu_or_the_month_lands_on_what_is_under_it() {
        for month in [false, true] {
            let mut scene = scene(1280);
            let send = scene.geometry.send;
            // The menu lies over the first pixels of the row it is raised in.
            let open = |scene: &mut ChatScene| {
                scene.event(Event::Move(send.x + 4, send.y + 16), 0);
                if month {
                    scene.open_later_when()
                } else {
                    scene.event(Event::Secondary, 0);
                }
                assert!(scene.timing_open());
            };
            open(&mut scene);
            let mut slots = scene.geometry.slots.iter();
            let (_, aa) = *slots.find(|s| s.0 == Control::Format).unwrap();
            for e in [Event::Move(aa.x + 4, aa.y + 16), Event::Down, Event::Up] {
                scene.event(e, 0);
            }
            assert!(!scene.timing_open());
            assert!(scene.shell.format, "the button under it was pressed");
            assert_eq!(scene.room().send_at, None);
            // A right click on the send button opens its menu over again.
            open(&mut scene);
            scene.event(Event::Secondary, 0);
            assert!(scene.later_when().is_none() && scene.later_menu().is_some());
            // One elsewhere only closes it.
            scene.event(Event::Move(aa.x + 4, aa.y + 16), 0);
            scene.event(Event::Secondary, 0);
            assert!(!scene.timing_open());
        }
    }

    /// The web's `SchedulePicker` hears no scrolling: the page turns under it
    /// and it stays. The menu of times goes with the first turn.
    #[test]
    fn the_wheel_beside_the_month_turns_the_messages_and_leaves_it_open() {
        let mut scene = scene(1280);
        let ids: Vec<String> = (0..80).map(|n| n.to_string()).collect();
        let rows = ids.iter().map(|id| crate::Message {
            raw: None,
            id: id.as_str(),
            name: "Ola",
            author_id: "ola",
            created_at: "2026-12-19 17:40",
            own: false,
            edited: false,
            likes: 0,
            liked: false,
            reply: None,
            content: "Kto idzie?",
        });
        scene.snapshot(0, rows, false);
        let offset = |s: &ChatScene| s.room().timeline.offset();
        scene.open_later_when();
        let card = scene.later_when_card().unwrap().frame;
        let first = scene.entry_rect(scene.room().timeline.visible().start + 2);
        let before = offset(&scene);
        // What is beside it is pointed at, what is under it is not.
        scene.event(Event::Move(first.x + 40, first.y + 4), 0);
        assert!(scene.pointed_entry().is_some());
        scene.event(Event::Scroll(-120), 0);
        assert_eq!(before - offset(&scene), 120);
        assert!(scene.later_when().is_some());
        scene.event(Event::Move(card.x + 40, card.y + 40), 0);
        assert!(scene.pointed_entry().is_none() && scene.hit().is_none());
        scene.event(Event::Scroll(-120), 0);
        assert_eq!(before - offset(&scene), 120);
        assert!(scene.later_when().is_some());
    }

    #[test]
    fn the_chips_cross_drops_the_time_by_pointer_and_keyboard() {
        for w in [1280, 560] {
            let mut scene = scene(w);
            scene.rooms[0].send_at = Some(tomorrow_at_nine());
            scene.relayout();
            // Over a narrow box the × comes before the plus, as its strip
            // does on the web; in the row it comes after.
            let wide = scene.geometry.field.width >= when::ROOM_FOR_TIME;
            let (first, then) = if wide {
                (Control::Attach, Control::DropTime)
            } else {
                (Control::DropTime, Control::Attach)
            };
            scene.focus.focused = Some(first);
            scene.event(Event::Tab { reverse: false }, 0);
            assert_eq!(scene.focus.focused, Some(then));
            // A press on the × drops the time and goes back to the words.
            let (_, remove) = scene.channel_time_chip().unwrap();
            let (x, y) = (
                remove.x + remove.width as i32 / 2,
                remove.y + remove.height as i32 / 2,
            );
            scene.event(Event::Move(x, y), 0);
            assert_eq!(scene.hit(), Some(Control::DropTime));
            scene.event(Event::Down, 0);
            scene.event(Event::Up, 0);
            assert_eq!(scene.room().send_at, None);
            assert_eq!(scene.room().draft.body, "Lunch");
            assert_eq!(scene.focus.focused, Some(Control::Input));
        }
    }

    /// The web's `timeOverBox`: code has the whole row to itself.
    #[test]
    fn beside_code_the_time_waits_over_the_box() {
        let mut scene = scene(1280);
        scene.rooms[0].send_at = Some(tomorrow_at_nine());
        scene.relayout();
        let (text, over) = (scene.geometry.text, scene.over_field());
        assert_eq!(over, scene.geometry.field.y);
        scene.activate(Control::CodeMode);
        let g = &scene.geometry;
        assert!(scene.room().draft.is_code());
        let (chip, _) = scene.channel_time_chip().expect("the chip");
        assert_eq!((chip.x, chip.y), (g.field.x, g.field.y - when::STRIP));
        assert_eq!(scene.over_field(), chip.y);
        assert!(g.text.x < text.x, "the words have the chip's room again");
    }

    /// A day lights up under the pointer, and so does an arrow, but only
    /// what can be pressed.
    #[test]
    fn only_a_day_within_reach_lights_up() {
        let mut scene = scene(1280);
        scene.run_named("schedule");
        let card = scene.later_when_card().unwrap();
        let picker = &scene.later_when().unwrap().picker;
        let (area, r) = (card.area, card.area.rect());
        let day = |far: i64| {
            let wanted = Some(picker::Hit::Day(clock::add_days(picker.today(), far)));
            let across = || (r.x..r.x + r.width as i32).step_by(8);
            (r.y..r.y + r.height as i32)
                .step_by(8)
                .flat_map(|y| across().map(move |x| (x, y)))
                .find(|&(x, y)| picker.hit(area, x, y) == wanted)
        };
        let (open, shut) = (day(2).or(day(0)), day(-1).or(day(31)));
        let arrow = |r: Rect| Some((r.x + 15, r.y + 15));
        let (prev, next) = (
            picker::Picker::prev_rect(area),
            picker::Picker::next_rect(area),
        );
        let cases = [
            (open, true),
            (shut, false),
            (arrow(prev), picker.can_back()),
            (arrow(next), picker.can_on()),
        ];
        let mut shot = |at: Option<(i32, i32)>| {
            scene.pointer = at;
            let mut s = Surface::new(1280, 800);
            scene.draw(&mut s);
            s.pixels().to_vec()
        };
        let rest = shot(None);
        for (at, lights) in cases {
            if at.is_some() {
                assert_eq!(shot(at) != rest, lights, "{at:?}");
            }
        }
    }

    #[test]
    fn files_go_for_later_once_up_and_leave_only_when_saved() {
        use crate::composer::chips::uploaded;
        let mut scene = scene(1280);
        scene.event(Event::Drop("a.png".into()), 0);
        let Some((0, Op::Attach(chip, _))) = scene.take_uploads().pop() else {
            panic!("the upload")
        };
        let at = tomorrow_at_nine();
        scene.rooms[0].send_at = Some(at);
        scene.rooms[0].mode = Some(Mode::Reply("m1".into(), "Ola · hej".into()));
        scene.relayout();
        // Still uploading: the send waits, as the web's does.
        key(&mut scene, Key::Enter);
        assert!(scene.take_action().is_none());
        assert_eq!(notice(&scene), "");
        // Up: the words and the file go for later as the reply.
        scene.chat_result(0, uploaded(chip, "f1"));
        key(&mut scene, Key::Enter);
        let minute = clock::utc_minute(at);
        let (tag, op) = later(&mut scene);
        assert!(
            matches!(&op, Op::ThreadPost(root, op)
                if root == "m1" && matches!(&**op,
                    Op::Agenda(Request::Attached(ids, text, when))
                        if ids == &["f1"] && text == "Lunch" && when == &minute)),
            "{op:?}"
        );
        // Refused: the file stays with the rest.
        answer(&mut scene, tag, ResultView::Error("offline"));
        assert!(scene.chips.any(0));
        assert_eq!(scene.room().send_at, Some(at));
        assert!(matches!(scene.room().mode, Some(Mode::Reply(..))));
        // Saved: the file, the words, the reply and the time leave.
        key(&mut scene, Key::Enter);
        let (tag, _) = later(&mut scene);
        saved(&mut scene, tag);
        assert!(!scene.chips.any(0));
        assert!(scene.room().draft.body.is_empty());
        assert!(scene.room().mode.is_none());
        assert_eq!(scene.room().send_at, None);
    }

    #[test]
    #[ignore = "writes channel time previews to STELLARR_PREVIEW_DIR"]
    fn preview_channel_time() {
        use crate::composer::chips::uploaded;
        use stellarr_client::chat_ops::agenda::{Destination, Scheduled};
        let shot = |scene: &ChatScene, name: &str| {
            let g = &scene.geometry;
            let mut surface = Surface::new(g.w, g.h);
            scene.draw(&mut surface);
            crate::room_header::preview(&surface, name);
        };
        for w in [1280, 560] {
            let mut scene = scene(w);
            scene.rooms[0].send_at = Some(tomorrow_at_nine());
            scene.relayout();
            shot(&scene, &format!("channel-time-{w}"));
            // The bar, a file and a reply stacked over the time and the box.
            scene.take_scheduled(vec![Scheduled {
                reply_to_message_id: None,
                attachments: vec![],
                failure: None,
                id: "a".into(),
                content: Some("Words".into()),
                send_at: tomorrow_at_nine().to_string(),
                state: "pending".into(),
                target: Destination {
                    kind: "channel".into(),
                    channel_name: Some("general".into()),
                    server_name: Some("S".into()),
                    conversation_id: None,
                    channel_id: Some("c".into()),
                    server_id: Some("s1".into()),
                    elsewhere: false,
                    channel_index: Some(0),
                },
            }]);
            scene.event(Event::Drop("a.png".into()), 0);
            if let Some((0, Op::Attach(chip, _))) = scene.take_uploads().pop() {
                scene.chat_result(0, uploaded(chip, "f1"));
            }
            scene.rooms[0].mode = Some(Mode::Reply("m1".into(), "Ola · hej".into()));
            scene.relayout();
            shot(&scene, &format!("channel-time-stack-{w}"));
            scene.open_later_when();
            shot(&scene, &format!("channel-time-popover-{w}"));
            key(&mut scene, Key::Escape);
            scene.focus.focused = Some(Control::Send);
            key(&mut scene, Key::Menu);
            shot(&scene, &format!("channel-time-menu-{w}"));
        }
    }
}
