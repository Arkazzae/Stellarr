//! The commands this reader gave a bot and has not seen the end of, and the
//! private notices some of them became, after the web's `invocations.ts`.
//! Nothing is stored: closing the app forgets every line.
use super::*;
use stellarr_client::chat_ops::admin::{
    BotCommand, Panel, Request,
    commands::{Interaction, Outcome, Refusal},
};
mod paint;
mod unanswered;
use unanswered::Ended;
pub(crate) use unanswered::{Note, unavailable};

/// How a line stands. One that is answered leaves: the reply is an ordinary
/// message in its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Pending,
    /// The bot said no, with its own words for it or none.
    Declined(Option<String>),
    Timeout,
    Invalid,
}

/// A command as it was given.
#[derive(Clone)]
pub(crate) struct Order {
    pub room: usize,
    pub command: Arc<BotCommand>,
    /// What went into each option, as typed.
    pub values: Vec<String>,
}
impl Order {
    /// The slash and the name, then each option that was given.
    pub fn typed(&self) -> String {
        let values = self.values.iter().map(|value| value.trim());
        let mut typed = format!("/{}", self.command.name);
        for value in values.filter(|value| !value.is_empty()) {
            typed.push(' ');
            typed.push_str(value);
        }
        typed
    }
}

pub(crate) struct Line {
    pub id: String,
    /// Which of the lines so far it is, counted from the first.
    pub seq: usize,
    pub order: Order,
    pub phase: Phase,
    /// It ended without an answer and goes back into the field, once.
    back: bool,
}
impl Line {
    /// What an end makes of the line. False when it leaves.
    fn settle(&mut self, end: Outcome) -> bool {
        let (phase, back) = match end {
            Outcome::Pending => return true,
            Outcome::Answered => return false,
            Outcome::Declined(why) => (Phase::Declined(why), false),
            Outcome::Timeout => (Phase::Timeout, true),
            Outcome::Invalid => (Phase::Invalid, true),
        };
        (self.phase, self.back) = (phase, back);
        true
    }
}

/// The most ends kept without a line. They wait for the answer that makes
/// it, so a few are plenty.
const EARLY: usize = 16;

#[derive(Default)]
pub(crate) struct Given {
    /// Oldest first, of every channel.
    lines: Vec<Line>,
    next: usize,
    /// Ends the hub told before the server's answer to the command itself.
    early: Vec<Interaction>,
    /// The messages that called a bot and got no answer, oldest first.
    ended: Vec<Ended>,
    /// Lines to ask the server about, and the question on its way.
    doubts: Vec<String>,
    asked: Option<(u64, String)>,
}
impl Given {
    /// The lines of channel `room`.
    pub fn lines(&self, room: usize) -> impl Iterator<Item = &Line> {
        self.lines
            .iter()
            .filter(move |line| line.order.room == room)
    }
    /// The server took a command: its line is there from now to its end.
    fn accept(&mut self, taken: Interaction, order: Order) {
        // A repeat of a request can answer a state that is already an end,
        // without its reason.
        if taken.outcome != Outcome::Pending {
            self.doubts.push(taken.id.clone());
        }
        let mut line = Line {
            id: taken.id,
            seq: self.next,
            order,
            phase: Phase::Pending,
            back: false,
        };
        self.next += 1;
        let early = self.early.iter().position(|end| end.id == line.id);
        let stays = early.is_none_or(|n| line.settle(self.early.remove(n).outcome));
        if stays {
            self.lines.push(line);
        }
    }
    fn finish(&mut self, end: Interaction) {
        if end.outcome == Outcome::Pending {
            return;
        }
        let Some(n) = self.lines.iter().position(|line| line.id == end.id) else {
            self.early.retain(|other| other.id != end.id);
            self.early.push(end);
            if self.early.len() > EARLY {
                self.early.remove(0);
            }
            return;
        };
        // A second word about a line that has ended changes nothing.
        if self.lines[n].phase == Phase::Pending && !self.lines[n].settle(end.outcome) {
            self.lines.remove(n);
        }
    }
    fn dismiss(&mut self, id: &str) {
        self.lines.retain(|line| line.id != id);
    }
    /// Lines still pending may have ended while the connection was down,
    /// and the hub does not say it again.
    pub(super) fn doubt(&mut self) {
        let pending = |line: &&Line| line.phase == Phase::Pending;
        let ids = self.lines.iter().filter(pending).map(|l| l.id.clone());
        self.doubts = ids.collect();
        self.asked = None;
    }
    /// The lines of the scene before this one, whose channels `place` finds
    /// among the ones now.
    pub(crate) fn adopt(&mut self, old: Self, place: impl Fn(usize) -> Option<usize>) {
        for mut line in old.lines {
            if let Some(room) = place(line.order.room) {
                line.order.room = room;
                self.lines.push(line);
            }
        }
        self.next = old.next;
        self.early = old.early;
        self.ended = old.ended;
        self.doubt();
    }
    /// The command waiting to go back into the field of `room`: the newest,
    /// so one that cannot does not hold the others up.
    pub(crate) fn returning(&self, room: usize) -> Option<(&str, &Order)> {
        let mut lines = self.lines.iter().rev();
        let line = lines.find(|line| line.back && line.order.room == room)?;
        Some((&line.id, &line.order))
    }
    /// The field took it, or cannot have it any more.
    pub(crate) fn returned(&mut self, id: &str) {
        if let Some(line) = self.lines.iter_mut().find(|line| line.id == id) {
            line.back = false;
        }
    }
}

impl ChatScene {
    /// A command the server took, whose line goes under the last message.
    pub(crate) fn command_taken(&mut self, taken: Interaction, order: Order) {
        let room = order.room;
        self.given.accept(taken, order);
        self.given_changed();
        // Like a message of one's own, it brings the end of the channel.
        if room == self.active {
            self.stop_glide();
        }
        self.rooms[room].timeline.scroll_to_end();
    }
    /// How a command ended, as the hub says it.
    pub(super) fn command_ended(&mut self, end: Interaction) {
        self.given.finish(end);
        self.given_changed();
    }
    fn dismiss_command(&mut self, id: &str) {
        self.given.dismiss(id);
        self.given_changed();
    }
    /// "Zamknij" on line `seq`, which has ended.
    pub(crate) fn given_activate(&mut self, seq: usize) {
        let ended = |line: &&Line| line.seq == seq && line.phase != Phase::Pending;
        if let Some(line) = self.given.lines.iter().find(ended) {
            let id = line.id.clone();
            self.focus.focused = None;
            self.dismiss_command(&id);
        }
    }
    fn given_changed(&mut self) {
        self.put_command_back();
        self.pad_rooms();
        self.fit_room();
        self.refresh();
    }
    /// Asks about the lines in doubt, one at a time.
    pub(crate) fn flush_given(&mut self) {
        // A command may wait for the reader to come back to its channel.
        self.put_command_back();
        if self.action.is_some() || self.given.asked.is_some() {
            return;
        }
        while let Some(id) = self.given.doubts.pop() {
            let line = self.given.lines.iter().find(|line| line.id == id);
            let Some(room) = line.map(|line| line.order.room) else {
                continue;
            };
            let tag = self.next_tag();
            let op = Op::Tagged(tag, Box::new(Op::Admin(Request::Status(id.clone()))));
            self.given.asked = Some((tag, id));
            self.action = Some(Action::Chat(room, op));
            return;
        }
    }
    /// The answer about a line in doubt; one under another number is handed
    /// back.
    pub(super) fn given_answer(&mut self, tag: u64, view: ResultView) -> Option<ResultView> {
        let Some((_, id)) = self.given.asked.take_if(|(asked, _)| *asked == tag) else {
            return Some(view);
        };
        match view {
            ResultView::Admin(Panel::Interaction(end)) => self.command_ended(end),
            // Nothing more will be said about it.
            ResultView::Admin(Panel::Refused(Refusal::Gone)) => self.dismiss_command(&id),
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(room: usize, values: &[&str]) -> Order {
        let command = serde_json::json!({
            "installationId": "i", "name": "pogoda", "description": "Pogoda",
            "bot": {"name": "Chmurka", "slug": "chmurka"},
            "options": [
                {"name": "miasto", "description": "Gdzie?", "type": "string", "required": true},
                {"name": "dni", "description": "Ile dni?", "type": "integer", "required": false},
            ],
        });
        Order {
            room,
            command: Arc::new(serde_json::from_value(command).unwrap()),
            values: values.iter().map(|v| (*v).to_owned()).collect(),
        }
    }
    fn says(id: &str, outcome: Outcome) -> Interaction {
        let id = id.into();
        Interaction { id, outcome }
    }
    fn phases(given: &Given, room: usize) -> Vec<Phase> {
        given.lines(room).map(|line| line.phase.clone()).collect()
    }

    #[test]
    fn a_line_says_what_was_typed() {
        assert_eq!(order(0, &["  Kraków ", ""]).typed(), "/pogoda Kraków");
        assert_eq!(order(0, &["Kraków", "3"]).typed(), "/pogoda Kraków 3");
    }
    #[test]
    fn an_answer_takes_the_line_and_another_end_makes_it_a_notice() {
        let mut g = Given::default();
        for id in ["a", "b", "c"] {
            g.accept(says(id, Outcome::Pending), order(0, &["Kraków", ""]));
        }
        g.accept(says("d", Outcome::Pending), order(1, &["Łódź", ""]));
        g.finish(says("a", Outcome::Answered));
        let why = Some("Za daleko".to_owned());
        g.finish(says("b", Outcome::Declined(why.clone())));
        g.finish(says("c", Outcome::Timeout));
        assert_eq!(phases(&g, 0), [Phase::Declined(why), Phase::Timeout]);
        assert_eq!(phases(&g, 1), [Phase::Pending]);
        // Only a pending line ends.
        g.finish(says("c", Outcome::Answered));
        assert_eq!(phases(&g, 0).len(), 2);
        // A declined command does not go back, one without an answer does,
        // once.
        let back = |g: &Given| g.returning(0).map(|(id, _)| id.to_owned());
        assert_eq!(back(&g).as_deref(), Some("c"));
        assert!(g.returning(1).is_none());
        g.returned("c");
        assert_eq!(back(&g), None);
        g.dismiss("b");
        assert_eq!(phases(&g, 0), [Phase::Timeout]);
    }
    #[test]
    fn an_end_may_come_before_the_answer_that_makes_the_line() {
        let mut g = Given::default();
        g.finish(says("a", Outcome::Answered));
        g.finish(says("b", Outcome::Invalid));
        g.accept(says("a", Outcome::Pending), order(0, &["", ""]));
        g.accept(says("b", Outcome::Pending), order(0, &["", ""]));
        assert_eq!(phases(&g, 0), [Phase::Invalid]);
        assert!(g.early.is_empty() && g.doubts.is_empty());
        for n in 0..EARLY + 3 {
            g.finish(says(&n.to_string(), Outcome::Answered));
        }
        assert_eq!(g.early.len(), EARLY);
        assert_eq!(g.early[0].id, "3");
    }
    #[test]
    fn the_lines_stand_under_the_last_message_until_they_are_dismissed() {
        let mut c = ChatScene::connected(980, 700, "s".into(), "me".into(), vec!["room".into()]);
        let tall = |c: &ChatScene| c.room().timeline.full_height();
        let before = tall(&c);
        for id in ["a", "b"] {
            c.command_taken(says(id, Outcome::Pending), order(0, &["Kraków", ""]));
        }
        // The day, then two boxes of 55.5 px with 8 px over and under each.
        let lines = crate::reading::DAY_LINE + 143;
        assert_eq!(c.given_height(0), lines);
        assert_eq!(tall(&c), before + u64::from(lines));
        assert!(c.given_controls().is_empty(), "a pending line stays");
        c.command_ended(says("b", Outcome::Declined(None)));
        let [(control, r)] = c.given_controls()[..] else {
            panic!("one line has ended")
        };
        assert_eq!(control, Control::Given(1));
        c.pointer = Some((r.x + 4, r.y + 4));
        assert_eq!(c.hit(), Some(control));
        // Its own number is on it, whatever leaves before it.
        c.command_ended(says("a", Outcome::Answered));
        assert_eq!(c.given_controls()[0].0, control);
        c.activate(control);
        assert_eq!((c.given_height(0), tall(&c)), (0, before));
        // The bot's reason is a line of its own.
        c.command_taken(says("c", Outcome::Pending), order(0, &["Kraków", ""]));
        let without = c.given_height(0);
        c.command_ended(says("c", Outcome::Declined(Some("Za\ndaleko".into()))));
        assert_eq!(c.given_height(0), without + 19);
        let tree = crate::accessibility::Snapshot::new(1., None, Some(&c));
        let note = (tree.items.iter()).find(|i| i.node.role() == accesskit::Role::Note);
        assert_eq!(
            note.and_then(|i| i.node.label()),
            Some(
                "Bot Chmurka odrzucił komendę /pogoda Kraków\n\
                 Powód podany przez bota: Za daleko\nWidzisz to tylko ty"
            )
        );
    }
    #[test]
    fn lines_left_pending_are_asked_about_one_at_a_time() {
        let mut c = ChatScene::connected(980, 700, "s".into(), "me".into(), vec!["room".into()]);
        for id in ["a", "b", "c"] {
            let taken = says(id, Outcome::Pending);
            c.command_taken(taken, order(0, &["Kraków", ""]));
        }
        c.command_ended(says("c", Outcome::Declined(None)));
        c.take_action();
        c.invalidate(stellarr_client::live::Changes {
            given: true,
            ..Default::default()
        });
        let mut asked = |answer: Panel| {
            let Some(Action::Chat(0, Op::Tagged(tag, op))) = c.take_action() else {
                panic!("nothing is asked")
            };
            let Op::Admin(Request::Status(id)) = *op else {
                panic!("not about a line")
            };
            assert!(c.take_action().is_none(), "one at a time");
            let view = Box::new(ResultView::Admin(answer));
            c.chat_result(0, ResultView::Tagged(tag, view));
            (id, phases(&c.given, 0).len())
        };
        // The server does not know it any more, so its line goes.
        assert_eq!(asked(Panel::Refused(Refusal::Gone)), ("b".into(), 2));
        // Any other refusal leaves it for the next time.
        assert_eq!(asked(Panel::Refused(Refusal::Failed)), ("a".into(), 2));
        assert!(c.take_action().is_none());
    }
}
