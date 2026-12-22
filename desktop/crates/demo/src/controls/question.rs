//! `ConfirmDialog`: one question, the thing it is about and two answers.
//!
//! The scene keeps the question until its answer is in: while the deed runs
//! the card stays, and it says so when the deed failed. With it the scene
//! keeps an [`Asking`], which has the keyboard and the press, lays the card
//! out and hears every input. [`Kit::question`] draws it, inside
//! [`crate::dialog::show`], which has the scrim and the way in and out.
use super::*;
use crate::accessibility::{Snapshot, Target};
use accesskit::{Live, Node, Role};

/// What a question is about, as a row under its sentence. Its picture is the
/// scene's, painted into [`Asked::lead`].
#[derive(Clone, Copy)]
pub(crate) enum Subject<'a> {
    /// A person, a channel, a server, a role or a thing: its name, and a
    /// line under it unless empty.
    Row { name: &'a str, detail: &'a str },
    /// A message: who wrote it and at most two lines of it.
    Quote { name: &'a str, text: &'a str },
    /// A section and its channels, a voice one marked, or what is said of a
    /// section without any. It has no picture.
    Section {
        name: &'a str,
        channels: &'a [(String, bool)],
        empty: &'a str,
    },
}

/// The line of text a deed takes.
#[derive(Clone, Copy)]
pub(crate) struct Line<'a> {
    pub label: &'a str,
    /// Under the field, or empty.
    pub hint: &'a str,
    pub needs: Needs,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Needs {
    /// An empty answer will do, and the label says so.
    Nothing,
    /// Exactly these words, and whether they are there: a tick says so.
    Match(bool),
    /// One of a list, and whether one was picked. The scene paints its closed
    /// list there and has its keys.
    Pick(bool),
}

#[derive(Clone, Copy)]
pub(crate) struct Question<'a> {
    pub title: &'a str,
    /// The consequence, or empty.
    pub detail: &'a str,
    pub about: Option<Subject<'a>>,
    pub field: Option<Line<'a>>,
    /// Why the last attempt failed.
    pub failed: Option<&'a str>,
    /// The deed, or empty for a notice, which only closes.
    pub yes: &'a str,
    pub no: &'a str,
    /// It destroys something.
    pub danger: bool,
    /// The answer was given and the deed runs.
    pub busy: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Yes,
    No,
}
/// What an input did to an open question, which lets none through to what is
/// under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reply {
    Used,
    /// It belongs to the field: typing, the caret's keys, a press in it.
    Field,
    Answered(Answer),
}
/// Where the keyboard can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    Field,
    No,
    Yes,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Under {
    Stop(Stop),
    Card,
    Beside,
}

/// Where everything on a card is.
#[derive(Clone, Copy)]
pub(crate) struct Asked {
    pub card: Rect,
    /// The part over the answers. What is painted into the field stays
    /// inside it: a window too short for the whole card cuts it.
    pub body: Rect,
    /// 36 px for the picture of what it is about.
    pub lead: Option<Rect>,
    pub field: Option<Rect>,
    pub no: Rect,
    pub yes: Option<Rect>,
    /// How much of the body is cut, and how far it is scrolled.
    over: i32,
    scroll: i32,
    /// From the body's whole pixel, in hundredths of one.
    title: i32,
    detail: i32,
    label: i32,
    hint: i32,
    about: Option<Rect>,
    /// From that part's own whole pixel to its words.
    words: i32,
    failed: i32,
    /// How far under their whole pixel the answers begin, in 64ths.
    rest: i32,
    round: u32,
}

const TITLE: Face = Face::new(20, 700).tracking(-5);
const DETAIL: Face = Face::new(14, 400);
const SMALL: Face = Face::new(13, 400);
const NAME: Face = Face::new(14, 600);
const LABEL: Face = Face::new(13, 550);
const CHANNEL: Face = Face::new(14, 500);
/// `.group-caption`.
const CAPTION: Face = Face::new(11, 600).tracking(80);
/// Their lines, in hundredths of a pixel.
const TITLE_LINE: u32 = 2500;
const DETAIL_LINE: u32 = 2100;
const SMALL_LINE: u32 = 1885;
const NAME_LINE: u32 = 1750;
const UNDER_LINE: u32 = 1755;
const QUOTE_LINE: u32 = 1820;
const LABEL_LINE: u32 = 2080;
const CHANNEL_LINE: u32 = 1890;
const CAPTION_LINE: u32 = 1760;

impl Subject<'_> {
    /// The height of its text in `room` px, in hundredths of a pixel.
    fn text(&self, room: u32) -> u32 {
        match self {
            Subject::Row { detail: "", .. } => NAME_LINE,
            Subject::Row { .. } => NAME_LINE + 200 + UNDER_LINE,
            Subject::Quote { text, .. } => {
                NAME_LINE + 200 + QUOTE_LINE * SMALL.strict_count(text, room).clamp(1, 2)
            }
            Subject::Section {
                channels: [],
                empty: "",
                ..
            } => CAPTION_LINE + 200,
            Subject::Section { channels: [], .. } => CAPTION_LINE + 400 + UNDER_LINE,
            Subject::Section { channels, .. } => {
                CAPTION_LINE + 200 + channels.len() as u32 * (200 + CHANNEL_LINE)
            }
        }
    }
    fn led(&self) -> bool {
        !matches!(self, Subject::Section { .. })
    }
    fn words(&self) -> String {
        match self {
            Subject::Row { name, detail: "" } => (*name).to_owned(),
            Subject::Row { name, detail } => format!("{name}, {detail}"),
            Subject::Quote { name, text } => format!("{name}: {text}"),
            Subject::Section {
                name,
                channels: [],
                empty: "",
            } => (*name).to_owned(),
            Subject::Section {
                name,
                channels: [],
                empty,
            } => format!("{name}, {empty}"),
            Subject::Section { name, channels, .. } => {
                let channels: Vec<_> = channels.iter().map(|(name, _)| name.as_str()).collect();
                format!("{name}: {}", channels.join(", "))
            }
        }
    }
}

/// A part's top moved down by whole hundredths of a pixel.
fn down(r: Rect, by: i32) -> Rect {
    Rect::new(r.x, r.y + by, r.width, r.height)
}

impl Question<'_> {
    /// The card in the middle of the window, or at a phone's foot. A window
    /// too short for it cuts the question and keeps the answers in reach.
    pub fn laid(&self, screen: Screen) -> Asked {
        let (w, h, phone) = (screen.w, screen.h, screen.phone());
        // `.wrap`'s padding, then the card's border and padding.
        let (edge, air, most) = if phone {
            (12, 16 + 12, 520)
        } else {
            (24, 24 + 24, 440)
        };
        let (side, top, end) = if phone { (19, 21, 17) } else { (25, 25, 25) };
        // A phone's body scrolls, with 4 px round it for a field's ring. Its
        // margin takes them back at the top and the sides, not under it.
        let under = if phone { 4 } else { 0 };
        let width = w.saturating_sub(2 * edge).min(most);
        let room = width.saturating_sub(2 * side).max(1);
        // Down from the body's top.
        let mut y = TITLE.strict_count(self.title, room) * TITLE_LINE;
        let detail = y + 600;
        if !self.detail.is_empty() {
            y = detail + DETAIL.strict_count(self.detail, room) * DETAIL_LINE;
        }
        let about = self.about.map(|about| {
            let from = y + 1600;
            let (lead, least) = if about.led() { (48, 3600) } else { (0, 0) };
            let text = about.text(room.saturating_sub(26 + lead));
            y = from + 2200 + text.max(least);
            // Its text is centred beside the picture.
            (from, y - from, text)
        });
        let label = y + 1600;
        let mut hint = 0;
        let field = self.field.map(|line| {
            let from = label + LABEL_LINE + 700;
            y = from + line.tall(screen);
            hint = y + 700;
            if !line.hint.is_empty() {
                y = hint + SMALL.strict_count(line.hint, room) * SMALL_LINE;
            }
            // A list is no wider than in the settings.
            let wide = match line.needs {
                Needs::Pick(_) if !phone => room.min(320),
                _ => room,
            };
            (from, wide, line.tall(screen))
        });
        // The card's middle is the window's to a fraction of a pixel, and
        // everything on it takes the pixel nearest to its own place.
        let told = self.failed.map_or(0, |why| {
            let lines = SMALL.strict_count(why, room.saturating_sub(24));
            1600 + lines * SMALL_LINE
        });
        let (alone, stacked) = (self.yes.is_empty(), w <= 560);
        let tall = if stacked { 46 } else { screen.button(40) };
        let both = tall + if stacked && !alone { tall + 8 } else { 0 };
        let rest = 100 * (top + under + 24 + both + end) + told;
        let shown = y.min((100 * h).saturating_sub(100 * air + rest));
        let height = shown + rest;
        let left = (w - width) as i32 / 2;
        let above = if phone {
            (100 * h).saturating_sub(1200 + height)
        } else {
            (100 * h).saturating_sub(height) / 2
        };
        let x = left + side as i32;
        // From `from` to `tall` under it, on whole pixels.
        let span = |x: i32, from: u32, width: u32, tall: u32| {
            Rect::new(x, px(from), width, (px(from + tall) - px(from)) as u32)
        };
        let begins = above + 100 * top;
        let body = span(x, begins, room, shown);
        let below = begins + shown + 100 * under;
        let foot = below + told + 2400;
        let row = |x: i32, down: u32, width: u32| Rect::new(x, px(foot) + down as i32, width, tall);
        let (no, yes) = if alone {
            (row(x, 0, room), None)
        } else if stacked {
            // The harmless one nearest the thumb.
            (row(x, tall + 8, room), Some(row(x, 0, room)))
        } else {
            // They share the row equally but for the border, which the
            // accent's button has not.
            let half = room.saturating_sub(10) / 2;
            let more = u32::from(!self.danger);
            let (no, yes) = (half + more, half - more.min(half));
            (row(x, 0, no), Some(row(x + (room - yes) as i32, 0, yes)))
        };
        let led = self.about.is_some_and(|about| about.led());
        // A place on the body, from the pixel that the body begins on.
        let down = |y: u32| (begins + y) as i32 - 100 * body.y;
        let asked = Asked {
            card: span(left, above, width, height),
            body,
            lead: about.filter(|_| led).map(|(from, tall, _)| {
                let from = begins + from + (tall - 3600) / 2;
                Rect::new(x + 13, px(from), 36, 36)
            }),
            field: field.map(|(from, wide, tall)| span(x, begins + from, wide, tall)),
            no,
            yes,
            over: (y - shown).div_ceil(100) as i32,
            scroll: 0,
            title: down(0),
            detail: down(detail),
            label: down(label),
            hint: down(hint),
            about: about.map(|(from, tall, _)| span(x, begins + from, room, tall)),
            words: about.map_or(0, |(from, tall, text)| {
                let from = begins + from;
                (from + (tall - text) / 2) as i32 - 100 * px(from)
            }),
            failed: px(below + 1600),
            rest: (foot as i32 - 100 * px(foot)) * 16 / 25,
            round: if phone { 18 } else { 16 },
        };
        // The field is the body's last part, and stays in sight.
        asked.scrolled(if self.field.is_some() { asked.over } else { 0 })
    }
    /// Whether it can be answered yes: nothing runs, and its field holds
    /// what the deed needs.
    pub fn ready(&self) -> bool {
        let filled = self.field.is_none_or(|line| match line.needs {
            Needs::Nothing => true,
            Needs::Match(there) | Needs::Pick(there) => there,
        });
        !self.yes.is_empty() && !self.busy && filled
    }
    /// The card for a reader, alone: nothing under it can be reached.
    /// `target` names the card and its stops; `typed` tells the words in the
    /// field, right after its node.
    pub fn read(
        &self,
        tree: &mut Snapshot,
        l: &Asked,
        at: Stop,
        target: impl Fn(Option<Stop>) -> Target,
        typed: impl FnOnce(&mut Snapshot),
    ) {
        let mut card = Node::new(Role::Dialog);
        card.set_modal();
        card.set_label(self.title);
        let about = self.about.map(|about| about.words()).unwrap_or_default();
        let said = [self.detail, &about].join(" ");
        if !said.trim().is_empty() {
            card.set_description(said.trim());
        }
        if self.busy {
            card.set_busy();
        }
        tree.plain(target(None), l.card, card);
        let outer = tree.enter();
        if let (Some(line), Some(r)) = (&self.field, l.field) {
            let stop = Stop::Field;
            let on = at == stop;
            let role = match line.needs {
                Needs::Pick(_) => Role::ComboBox,
                _ => Role::TextInput,
            };
            let node = tree.control(target(Some(stop)), r, role, line.label, on);
            if !line.hint.is_empty() {
                node.set_description(line.hint);
            }
            if self.busy {
                node.set_read_only();
            }
            typed(tree);
        }
        for (stop, r, name) in [
            (Stop::No, Some(l.no), self.no),
            (Stop::Yes, l.yes, self.yes),
        ] {
            let Some(r) = r else { continue };
            let on = at == stop;
            let node = tree.control(target(Some(stop)), r, Role::Button, name, on);
            if self.stopped(stop) {
                node.set_disabled();
            }
        }
        if let Some(why) = self.failed {
            tree.notice(l.card, why, Live::Assertive);
        }
        tree.leave(outer);
    }
    /// `disabled`: "yes" keeps the keyboard while it runs.
    fn stopped(&self, stop: Stop) -> bool {
        match stop {
            Stop::Field => false,
            Stop::No => self.busy,
            Stop::Yes => !self.busy && !self.ready(),
        }
    }
}

impl Asked {
    /// The same card with its body scrolled by `y`.
    fn scrolled(self, y: i32) -> Self {
        let scroll = y.clamp(0, self.over);
        let by = self.scroll - scroll;
        let moved = |r: Option<Rect>| r.map(|r| down(r, by));
        Self {
            scroll,
            lead: moved(self.lead),
            field: moved(self.field),
            about: moved(self.about),
            ..self
        }
    }
    fn under(&self, (x, y): (i32, i32)) -> Under {
        let on = |r: Option<Rect>| r.is_some_and(|r| r.contains(x, y));
        if on(Some(self.no)) {
            Under::Stop(Stop::No)
        } else if on(self.yes) {
            Under::Stop(Stop::Yes)
        } else if on(self.field) && self.body.contains(x, y) {
            Under::Stop(Stop::Field)
        } else if self.card.contains(x, y) {
            Under::Card
        } else {
            Under::Beside
        }
    }
}

/// The keyboard and the press in an open question.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Asking {
    pub at: Stop,
    down: Option<Under>,
    /// How far a cut body was scrolled by hand.
    scroll: Option<i32>,
}
impl Asking {
    /// A new question: the keyboard is in its field, or on the harmless
    /// answer, so that a stray Enter costs nothing.
    pub fn new(field: bool) -> Self {
        Self {
            at: if field { Stop::Field } else { Stop::No },
            down: None,
            scroll: None,
        }
    }
    pub fn laid(&self, q: &Question, screen: Screen) -> Asked {
        let laid = q.laid(screen);
        self.scroll.map_or(laid, |y| laid.scrolled(y))
    }
    /// What `stop` looks like; `keyed` is [`ChatScene::keyboard_led`].
    pub fn state(&self, l: &Asked, stop: Stop, pointer: Option<(i32, i32)>, keyed: bool) -> State {
        let on = Some(Under::Stop(stop));
        State {
            hot: pointer.map(|at| l.under(at)) == on,
            down: self.down == on,
            // A text field shows that it has the caret, however it got it.
            focus: self.at == stop && (keyed || stop == Stop::Field),
            off: false,
        }
    }
    /// Hears an input, all of which an open question takes. The scene moves
    /// its pointer first.
    pub fn hear(
        &mut self,
        q: &Question,
        l: &Asked,
        pointer: Option<(i32, i32)>,
        e: &Event,
    ) -> Reply {
        let under = pointer.map(|at| l.under(at));
        match e {
            Event::Leave | Event::Blur => self.down = None,
            Event::Down => {
                self.down = under;
                if let Some(Under::Stop(stop)) = under
                    && !q.stopped(stop)
                {
                    self.at = stop;
                    if stop == Stop::Field {
                        return Reply::Field;
                    }
                }
            }
            // A press has to end where it began, beside the card too.
            Event::Up => {
                let from = self.down.take();
                match from.filter(|_| from == under) {
                    Some(Under::Stop(Stop::No) | Under::Beside) => return q.dismissed(),
                    Some(Under::Stop(Stop::Yes)) => return q.agreed(),
                    _ => {}
                }
                if from == Some(Under::Stop(Stop::Field)) {
                    return Reply::Field;
                }
            }
            Event::Scroll(by) | Event::Wheel(by) if l.over > 0 => {
                let by = (*by).clamp(-i64::from(l.over), i64::from(l.over)) as i32;
                self.scroll = Some((l.scroll + by).clamp(0, l.over));
            }
            Event::Tab { reverse } => self.step(q, *reverse),
            Event::Key(Key::Escape) => return q.dismissed(),
            Event::Key(Key::Enter | Key::Submit) => {
                return match self.at {
                    Stop::Field if q.picks() => Reply::Field,
                    Stop::No => q.dismissed(),
                    Stop::Field | Stop::Yes => q.agreed(),
                };
            }
            Event::Text(text) if text == " " && self.at != Stop::Field => {
                return match self.at {
                    Stop::No => q.dismissed(),
                    _ => q.agreed(),
                };
            }
            Event::Text(_) | Event::Preedit(_) | Event::Key(_) | Event::Extend(_)
                if self.at == Stop::Field && !q.busy =>
            {
                return Reply::Field;
            }
            // A drag that marks words goes on outside the field.
            Event::Move(..) if self.down == Some(Under::Stop(Stop::Field)) => {
                return Reply::Field;
            }
            _ => {}
        }
        Reply::Used
    }
    fn step(&mut self, q: &Question, back: bool) {
        let all = [
            (Stop::Field, q.field.is_some()),
            (Stop::No, true),
            (Stop::Yes, !q.yes.is_empty()),
        ];
        let stops: Vec<_> = (all.into_iter())
            .filter(|&(stop, there)| there && !q.stopped(stop))
            .map(|(stop, _)| stop)
            .collect();
        let Some(last) = stops.len().checked_sub(1) else {
            return;
        };
        let here = stops.iter().position(|&stop| stop == self.at);
        self.at = stops[match (here, back) {
            (Some(0), true) | (None, true) => last,
            (Some(i), true) => i - 1,
            (Some(i), false) if i < last => i + 1,
            _ => 0,
        }];
    }
}
impl Line<'_> {
    /// How tall its box is, in hundredths of a pixel: a line of its text at
    /// 1.6, 11 px over and under it and its border.
    fn tall(&self, screen: Screen) -> u32 {
        match self.needs {
            Needs::Pick(_) => (select_height(screen.large()) * 100 / 64) as u32,
            _ => 2400 + 160 * typed_face(screen).size(),
        }
    }
}
/// What a field on a card is typed in.
pub(crate) fn typed_face(screen: Screen) -> Face {
    Face::new(if screen.large() { 16 } else { 14 }, 400)
}
impl Question<'_> {
    fn picks(&self) -> bool {
        (self.field.as_ref()).is_some_and(|line| matches!(line.needs, Needs::Pick(_)))
    }
    /// Escape, "no" and a press beside the card. Once the answer was given
    /// closing would hide whether it worked.
    fn dismissed(&self) -> Reply {
        if self.busy {
            Reply::Used
        } else {
            Reply::Answered(Answer::No)
        }
    }
    fn agreed(&self) -> Reply {
        if self.ready() {
            Reply::Answered(Answer::Yes)
        } else {
            Reply::Used
        }
    }
}

impl Kit<'_> {
    /// The card with everything but what is typed into its field, on a kit
    /// of [`Place::Dialog`] over the room's surface. `state` is
    /// [`Asking::state`], `lead` paints the picture of what it is about.
    pub fn question(
        &self,
        s: &mut Surface,
        q: &Question,
        l: &Asked,
        state: impl Fn(Stop) -> State,
        lead: impl FnOnce(&mut Surface, Rect),
    ) {
        s.shadow(l.card, l.round, 34, 90, self.tones.elev_modal);
        s.rounded(l.card, l.round, ROOM);
        s.border(l.card, l.round, 1, self.tones.line_subtle);
        // Room for the field's ring at the cut.
        let clip = if l.over > 0 { grown(l.body, 4) } else { l.card };
        s.with_clip(clip, |s| self.asked(s, q, l, &state, lead));
        let x = l.body.x;
        if let Some(why) = q.failed {
            icon(s, "warning", x, l.failed + 1, 16, RED);
            let room = l.body.width.saturating_sub(24);
            for (i, words) in SMALL.wrap_strictly(why, room).enumerate() {
                let line = SMALL.line_below(SMALL_LINE, l.failed, i as i32 * SMALL_LINE as i32);
                SMALL.draw(s, x + 24, line, words, RED);
            }
        }
        let button = |stop: Stop, look: Look, label| {
            let mut at = state(stop);
            at.off = q.stopped(stop);
            at.hot &= !q.busy;
            let button = Button {
                rest: l.rest,
                ..Button::new(look, label)
            };
            (button, at)
        };
        let (no, at) = button(Stop::No, Look::Plain, q.no);
        self.button(s, l.no, &no, at);
        if let Some(r) = l.yes {
            let look = if q.danger {
                Look::Destroy
            } else {
                Look::Primary
            };
            let (yes, at) = button(Stop::Yes, look, q.yes);
            // Busy it keeps its colour, and takes no press.
            let pose = Pose::faded(if q.busy { 0.75 } else { 1. });
            s.group(pose, r, |s| self.button(s, r, &yes.busy(q.busy), at));
        }
    }
    /// What is over the answers.
    fn asked(
        &self,
        s: &mut Surface,
        q: &Question,
        l: &Asked,
        state: &impl Fn(Stop) -> State,
        lead: impl FnOnce(&mut Surface, Rect),
    ) {
        let (x, room) = (l.body.x, l.body.width);
        let top = l.body.y - l.scroll;
        let words = |s: &mut Surface, face: Face, line: u32, from: i32, text: &str, ink| {
            for (i, words) in face.wrap_strictly(text, room).enumerate() {
                let below = from + (i as u32 * line) as i32;
                face.draw(s, x, face.line_below(line, top, below), words, ink);
            }
        };
        words(s, TITLE, TITLE_LINE, l.title, q.title, INK);
        words(s, DETAIL, DETAIL_LINE, l.detail, q.detail, BODY);
        if let (Some(about), Some(r)) = (&q.about, l.about) {
            self.subject(s, about, r, l.words);
            if let Some(r) = l.lead {
                lead(s, r);
            }
        }
        let (Some(line), Some(r)) = (&q.field, l.field) else {
            return;
        };
        let at = LABEL.line_below(LABEL_LINE, top, l.label);
        LABEL.draw(s, x, at, line.label, INK);
        if line.needs == Needs::Nothing {
            let x = x + LABEL.width(line.label) as i32 + 6;
            SMALL.draw(s, x, at, web!("confirm.optional"), DIM);
        }
        if !q.picks() {
            self.field(s, r, Well::Set, state(Stop::Field), false);
        }
        if line.needs == Needs::Match(true) {
            let x = r.x + r.width as i32 - 13 - 16;
            icon(s, "tick", x, r.y + (r.height as i32 - 16) / 2, 16, MINT);
        }
        words(s, SMALL, SMALL_LINE, l.hint, line.hint, DIM);
    }
    /// `.subject`, whose words begin `from` hundredths of a pixel under the
    /// top of `r`.
    fn subject(&self, s: &mut Surface, about: &Subject, r: Rect, from: i32) {
        s.rounded(r, 10, FIELD);
        s.border(r, 10, 1, self.tones.line_subtle);
        let x = r.x + 13 + if about.led() { 48 } else { 0 };
        let end = r.x + r.width as i32 - 13;
        let room = (end - x).max(0) as u32;
        let cut =
            |s: &mut Surface, x: i32, (line, below): (u32, u32), text: &str, face: Face, ink| {
                let words = crate::shell::ellipsize_face(text, face, (end - x).max(0) as u32);
                let at = face.line_below(line, r.y, from + below as i32);
                face.draw(s, x, at, &words, ink);
            };
        let second = NAME_LINE + 200;
        match about {
            Subject::Row { name, detail } => {
                cut(s, x, (NAME_LINE, 0), name, NAME, INK);
                cut(s, x, (UNDER_LINE, second), detail, SMALL, DIM);
            }
            Subject::Quote { name, text } => {
                cut(s, x, (NAME_LINE, 0), name, NAME, INK);
                let lines: Vec<_> = SMALL.wrap_strictly(text, room).collect();
                for (i, line) in lines.iter().take(2).enumerate() {
                    let at = (QUOTE_LINE, second + i as u32 * QUOTE_LINE);
                    if i == 1 && lines.len() > 2 {
                        let more = format!("{}…", line.trim_end());
                        cut(s, x, at, &more, SMALL, BODY);
                    } else {
                        cut(s, x, at, line, SMALL, BODY);
                    }
                }
            }
            Subject::Section {
                name,
                channels,
                empty,
            } => {
                cut(s, x, (CAPTION_LINE, 0), &name.to_uppercase(), CAPTION, DIM);
                let second = CAPTION_LINE + 400;
                if channels.is_empty() && !empty.is_empty() {
                    cut(s, x, (UNDER_LINE, second), empty, SMALL, DIM);
                }
                for (i, (name, voice)) in channels.iter().enumerate() {
                    let below = second + i as u32 * (200 + CHANNEL_LINE);
                    let at = (CHANNEL_LINE, below);
                    if *voice {
                        let y = r.y + px(from as u32 + below + (CHANNEL_LINE - 1600) / 2);
                        icon(s, "speaker", x - 1, y, 16, DIM);
                    } else {
                        let hash = x + (14 - CHANNEL.width("#") as i32) / 2;
                        cut(s, hash, at, "#", CHANNEL, DIM);
                    }
                    cut(s, x + 20, at, name, CHANNEL, BODY);
                }
            }
        }
    }
    /// `.tile`: what a question is about when it has no picture of its own,
    /// such as an icon, painted into the middle 26 px.
    pub fn tile(&self, s: &mut Surface, r: Rect, paint: impl FnOnce(&mut Surface, Rect)) {
        s.rounded(r, 10, OVER);
        paint(s, Rect::new(r.x + 5, r.y + 5, 26, 26));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASK: Question = Question {
        title: "Odwołać wydarzenie?",
        detail: "Zapisane osoby dostaną powiadomienie.",
        about: None,
        field: None,
        failed: None,
        yes: "Odwołaj wydarzenie",
        no: "Anuluj",
        danger: true,
        busy: false,
    };
    const TYPED: Question = Question {
        about: Some(Subject::Row {
            name: "Serwer",
            detail: "8 osób",
        }),
        field: Some(Line {
            label: "Nazwa serwera",
            hint: "Wpisz nazwę, żeby potwierdzić.",
            needs: Needs::Match(false),
        }),
        ..ASK
    };
    const WIDE: Screen = Screen::of(1280, 800);

    fn end(r: Rect) -> i32 {
        r.y + r.height as i32
    }
    fn middle(r: Rect) -> Option<(i32, i32)> {
        Some((r.x + r.width as i32 / 2, r.y + r.height as i32 / 2))
    }

    #[test]
    fn the_answers_share_the_row_and_stack_on_a_phone() {
        let l = ASK.laid(WIDE);
        let yes = l.yes.unwrap();
        assert_eq!((l.card.width, l.card.height), (440, 25 + 52 + 24 + 40 + 25));
        assert_eq!(l.card.y, (800 - l.card.height as i32) / 2);
        assert_eq!((l.no.width, yes.width, l.no.y), (190, 190, yes.y));
        let failure = Some("Nie udało się. Spróbuj ponownie.");
        let told = Question {
            failed: failure,
            ..ASK
        };
        // 34.85 px more, half of them over the middle.
        let high = told.laid(WIDE).card;
        assert_eq!((high.y, end(high)), (300, 500));
        // Along the foot, the harmless answer nearest the thumb.
        let l = ASK.laid(Screen::of(420, 800));
        let yes = l.yes.unwrap();
        assert_eq!((l.card.x, l.card.width, end(l.card)), (12, 396, 788));
        assert!(l.no.y > yes.y && l.no.width == yes.width);
        // Its scrolling body leaves 4 px more over them than a wide card's.
        let tall = 21 + 52 + 4 + 24 + 46 + 8 + 46 + 17;
        assert_eq!((l.card.height, yes.y - end(l.body)), (tall, 28));
        let refused = told.laid(Screen::of(420, 800));
        assert_eq!(refused.failed - end(refused.body), 20);
        assert_eq!(refused.yes.unwrap().y - refused.failed, 19 + 24);
        // A notice has one answer, as wide as the card.
        let l = Question { yes: "", ..ASK }.laid(WIDE);
        assert!(l.yes.is_none() && l.no.width == 390);
    }

    /// Chrome's places of the question before a server goes: the card is
    /// 352.25 px tall, so it and what is on it begin between two pixels.
    #[test]
    fn a_card_between_two_pixels_puts_each_part_on_its_own() {
        let mut ask = TYPED;
        ask.title = "Usunąć ten serwer?";
        ask.detail = "Kanały, wiadomości, pliki, role i zaproszenia znikną dla wszystkich i nie da się ich przywrócić.";
        ask.field.as_mut().unwrap().hint = "";
        let l = ask.laid(WIDE);
        assert_eq!((l.card.y, end(l.card)), (224, 576));
        let (about, field) = (l.about.unwrap(), l.field.unwrap());
        assert_eq!((about.y, field.y, l.no.y), (338, 441, 511));
        let l = ask.laid(Screen::of(420, 720));
        assert_eq!((l.card.y, end(l.card), l.no.y), (301, 708, 645));
    }

    /// The room is 380 px, and the sentence less than half a pixel wider.
    #[test]
    fn a_sentence_a_hair_too_wide_takes_another_line() {
        let detail = "Nie masz konta? Na serwer Stellarr dołącza się z\u{a0}zaproszenia.";
        let high = |detail| {
            let ask = Question { detail, ..ASK };
            ask.laid(Screen::of(442, 800)).card.height
        };
        assert_eq!(high(detail) - high("Tak."), 21);
    }

    /// Handing a server over, whose field is a list. The answer in the
    /// accent has no border, and is narrower by it.
    #[test]
    fn a_card_with_a_list_stands_as_in_the_browser() {
        let hand_over = Question {
            title: web!("srv.transfer.title"),
            detail: web!("srv.transfer.detail"),
            field: Some(Line {
                label: web!("srv.transfer.pick"),
                hint: "",
                needs: Needs::Pick(false),
            }),
            danger: false,
            ..ASK
        };
        let l = hand_over.laid(WIDE);
        let (field, yes) = (l.field.unwrap(), l.yes.unwrap());
        assert_eq!((l.card.y, end(l.card)), (263, 537));
        assert_eq!((field.y, end(field), l.no.y), (405, 448, 472));
        assert_eq!((l.no.width, yes.x, yes.width), (191, 646, 189));
    }

    #[test]
    fn a_finger_gets_taller_answers_and_a_taller_field() {
        let finger = |screen: Screen| Screen {
            touch: true,
            ..screen
        };
        let l = ASK.laid(finger(WIDE));
        assert_eq!((l.no.height, l.yes.unwrap().height), (44, 44));
        assert_eq!(l.card.height, 25 + 52 + 24 + 44 + 25);
        let field = |screen| TYPED.laid(screen).field.unwrap().height;
        assert!(field(finger(WIDE)) > field(WIDE));
        // Along a phone's foot they are tall enough for both.
        let phone = Screen::of(420, 800);
        assert_eq!(field(finger(phone)), field(phone));
        assert_eq!(ASK.laid(finger(phone)).card, ASK.laid(phone).card);
    }

    #[test]
    fn a_short_window_keeps_the_field_and_the_answers() {
        let l = TYPED.laid(WIDE);
        assert!(l.over == 0 && l.lead.is_some());
        let l = TYPED.laid(Screen::of(320, 300));
        let field = l.field.unwrap();
        assert!(l.card.y >= 0 && end(l.no) <= 300 && l.over > 0);
        assert!(
            field.y >= l.body.y && end(field) <= end(l.body),
            "{field:?}"
        );
        // The wheel brings the sentence back.
        let mut asking = Asking::new(true);
        asking.hear(&TYPED, &l, None, &Event::Wheel(-500));
        assert_eq!(asking.laid(&TYPED, Screen::of(320, 300)).scroll, 0);
    }

    #[test]
    fn a_stray_enter_costs_nothing_and_a_press_ends_where_it_began() {
        use Answer::*;
        let l = ASK.laid(WIDE);
        let mut asking = Asking::new(false);
        let mut hear = |at, e| asking.hear(&ASK, &l, at, &e);
        assert_eq!(hear(None, Event::Key(Key::Submit)), Reply::Answered(No));
        hear(None, Event::Tab { reverse: false });
        assert_eq!(hear(None, Event::Key(Key::Submit)), Reply::Answered(Yes));
        let (no, yes) = (middle(l.no), middle(l.yes.unwrap()));
        hear(yes, Event::Down);
        assert_eq!(hear(no, Event::Up), Reply::Used);
        hear(yes, Event::Down);
        assert_eq!(hear(yes, Event::Up), Reply::Answered(Yes));
        let beside = Some((2, 2));
        hear(beside, Event::Down);
        assert_eq!(hear(beside, Event::Up), Reply::Answered(No));
        // Once answered it stays until the server has, whatever is pressed.
        let busy = Question { busy: true, ..ASK };
        for e in [Event::Key(Key::Escape), Event::Key(Key::Submit)] {
            assert_eq!(asking.hear(&busy, &l, None, &e), Reply::Used);
        }
        asking.hear(&busy, &l, beside, &Event::Down);
        assert_eq!(asking.hear(&busy, &l, beside, &Event::Up), Reply::Used);
    }

    #[test]
    fn a_field_takes_the_keys_and_answers_only_once_it_is_filled() {
        let l = TYPED.laid(WIDE);
        let mut asking = Asking::new(true);
        let text = Event::Text(" ".into());
        assert_eq!(asking.hear(&TYPED, &l, None, &text), Reply::Field);
        let enter = Event::Key(Key::Submit);
        assert_eq!(asking.hear(&TYPED, &l, None, &enter), Reply::Used);
        // "Yes" cannot be pressed yet, so Tab goes round without it.
        let tab = Event::Tab { reverse: false };
        asking.hear(&TYPED, &l, None, &tab);
        assert_eq!(asking.at, Stop::No);
        asking.hear(&TYPED, &l, None, &tab);
        assert_eq!(asking.at, Stop::Field);
        let mut filled = TYPED;
        filled.field.as_mut().unwrap().needs = Needs::Match(true);
        let yes = Reply::Answered(Answer::Yes);
        assert_eq!(asking.hear(&filled, &l, None, &enter), yes);
        // The tick lies on the field's box, not under it.
        let scene = ChatScene::new(1280, 800, 1);
        let mut s = Surface::recorder(1280, 800);
        let kit = scene.kit(Place::Dialog, ROOM);
        kit.question(&mut s, &filled, &l, |_| State::default(), |_, _| {});
        let tick = s.commands().iter().rposition(|c| c.color == MINT);
        let field = s.commands().iter().rposition(|c| c.color == FIELD);
        assert!(tick > field, "{tick:?} {field:?}");
    }
}
