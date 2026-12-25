//! A poll in the conversation, as the web's `PollCard`: its answers to pick
//! from and a button that sends the vote, then the results as a bar under
//! each answer, with who chose it while the pointer or the keyboard is on
//! it. The card is laid out from a corner and a width, so the channel and a
//! thread draw and press the same one.
use super::*;
use crate::transcript::Front;
use stellarr_client::chat_ops::{
    Poll,
    agenda::{
        self as wire,
        clock::{self, Timestamp},
        events::Person,
    },
    polls,
};
use stellarr_ui::text::{Face, LineBox};
mod access;
mod paint;
#[cfg(test)]
mod tests;

/// `.card`: 420 px wide at most and 4 px under what is over it, with a one
/// pixel border and 12, 14 and 8 px of padding.
const CARD: u32 = 420;
const OVER_CARD: u32 = 4;
const PAD_X: i32 = 14;
/// What lies left of an answer's words: its mark or check, and the gap.
const MARK: u32 = 18;
const INSET: i32 = 28;
/// An answer's wash reaches 8 px past the words on both sides.
const BLEED: i32 = 8;
/// Between the count, the dot, the time and the buttons, across and down.
const FOOT_GAP: u32 = 6;
/// How tall a button and an answer to pick are, and for a finger.
const BUTTON: (u32, u32) = (28, 36);
const PICK: (u32, u32) = (36, 44);
/// The tint under a result, 6 px tall.
const TRACK: u32 = 6;
/// Names before "and N others" among those who chose an answer.
const NAMED: usize = 3;
const MINUTE_MS: i64 = 60_000;

const KIND: Face = Face::new(11, 600).tracking(40);
const QUESTION: Face = Face::new(15, 600);
const WORDS: Face = Face::new(14, 400);
const WINNER: Face = Face::new(14, 600);
const SHARE: Face = Face::new(13, 600).tabular();
const FOOT: Face = Face::new(12, 400).tabular();
/// `.action` and the names of `.tip`, then the rest of the tip and the
/// refusal.
const ACTION: Face = Face::new(12, 550).and_a_half();
const SMALL: Face = Face::new(12, 400).and_a_half();

/// What takes the pointer or the keyboard on a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// An answer by its place: picks it, or shows who chose it.
    Answer(u8),
    /// "Pokaż wyniki", before a vote.
    Reveal,
    /// Leaves the change of a vote.
    Cancel,
    Vote,
    /// "Zmień głos", or back to the answers after looking at the results.
    Change,
    End,
}

/// Where a card is drawn: its top left corner with the gap over it, the
/// width it may take, the pointer while nothing lies over the card, and the
/// part the keyboard is on.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Place {
    /// In the open thread, not in the channel.
    pub thread: bool,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub pointer: Option<(i32, i32)>,
    pub focus: Option<Part>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Vote,
    Results,
    Ended,
}

/// Those who chose an answer, asked for when it is first pointed at.
#[derive(Debug)]
enum List {
    Loading,
    /// Not asked for again while the pointer stays.
    Failed,
    Known {
        votes: u32,
        voters: Vec<Person>,
    },
}

/// What a card on screen remembers. It lives on the message's row, so the
/// same poll in the channel and in its thread is two cards, as on the web.
#[derive(Debug)]
pub(crate) struct Card {
    picked: Vec<u32>,
    revealed: bool,
    changing: bool,
    /// A vote is on its way.
    busy: bool,
    /// Why the last one was refused, before translation.
    problem: Option<&'static str>,
    lists: Vec<(u32, List)>,
    /// The time the card is read at, moved on once a minute and at the end.
    now: Timestamp,
    /// The reader wrote it, or may manage messages here: either may end it.
    own: bool,
    may: bool,
    /// A finger is the pointer, so what it presses is taller.
    coarse: bool,
}

fn closed(p: &Poll, now: Timestamp) -> bool {
    p.ended_at.is_some() || clock::parse(&p.ends_at).is_some_and(|end| end <= now)
}
fn mine(p: &Poll) -> &[u32] {
    p.mine.as_deref().unwrap_or_default()
}
/// An answer's share of the people who voted, in whole percents.
fn share(votes: u32, voters: u32) -> u32 {
    (200 * u64::from(votes) + u64::from(voters))
        .checked_div(2 * u64::from(voters))
        .unwrap_or(0) as u32
}
/// Whether an answer has the most votes: none before the first vote, all of
/// a tie.
fn leading(p: &Poll, a: &stellarr_client::chat_ops::Answer) -> bool {
    a.votes > 0 && p.answers.iter().all(|other| other.votes <= a.votes)
}

/// "Ankieta · jedna odpowiedź", over the question.
fn kind_words(p: &Poll, c: &Card) -> &'static str {
    match (closed(p, c.now), p.multiple) {
        (true, _) => web!("poll.kind.ended"),
        (_, true) => web!("poll.kind.multiple"),
        _ => web!("poll.kind.single"),
    }
}
/// "9 głosów" under a poll with one answer each, "14 osób" under one with
/// several.
fn count_words(p: &Poll) -> String {
    if p.multiple {
        language::counted(
            p.voters,
            ["osoba", "osoby", "osób"],
            ["person", "people"],
            ["Person", "Personen"],
        )
    } else {
        language::counted(
            p.voters,
            ["głos", "głosy", "głosów"],
            ["vote", "votes"],
            ["Stimme", "Stimmen"],
        )
    }
}
/// "zostały 23 godz.": minutes in the last hour, hours in the last two days,
/// days before.
fn left_words(end: Timestamp, now: Timestamp) -> String {
    let ms = end.as_millisecond() - now.as_millisecond();
    let minutes = (ms.max(1) as u64).div_ceil(MINUTE_MS as u64);
    let (n, day) = match minutes {
        ..60 => (minutes, false),
        60..2880 => (minutes / 60, false),
        _ => (minutes / 1440, true),
    };
    let unit = if day {
        language::plural(n, ["dzień", "dni", "dni"], ["day", "days"], ["Tag", "Tage"])
    } else if minutes < 60 {
        tr!("min", "min", "Min.")
    } else {
        language::plural(n, ["godz."; 3], ["hour", "hours"], ["Std."; 2])
    };
    let one = if day { "został" } else { "została" };
    let left = language::plural(n, [one, "zostały", "zostało"], [""; 2], [""; 2]);
    tr_fmt!("{left} {n} {unit}", "{n} {unit} left", "noch {n} {unit}")
}
/// "zakończona wczoraj o 21:15", in the reader's own time.
fn ended_words(at: Timestamp, now: Timestamp, zone: &clock::TimeZone) -> String {
    let (end, now) = (clock::wall(at, zone), clock::wall(now, zone));
    let time = format!("{:02}:{:02}", end.hour, end.minute);
    match clock::ordinal(now.date) - clock::ordinal(end.date) {
        0 => tr_fmt!(
            "zakończona dziś o {time}",
            "ended today at {time}",
            "heute um {time} beendet"
        ),
        1 => tr_fmt!(
            "zakończona wczoraj o {time}",
            "ended yesterday at {time}",
            "gestern um {time} beendet"
        ),
        _ => {
            let date = clock::day_month(end.date, language::current());
            tr_fmt!(
                "zakończona {date} o {time}",
                "ended {date} at {time}",
                "am {date} um {time} beendet"
            )
        }
    }
}
/// "i 3 inne osoby", after the names.
fn others_words(n: u64) -> String {
    let word = language::plural(
        n,
        ["inna osoba", "inne osoby", "innych"],
        ["other", "others"],
        ["weitere Person", "weitere"],
    );
    tr_fmt!("i {n} {word}", "and {n} {word}", "und {n} {word}")
}

impl Card {
    fn new(own: bool, now: Timestamp) -> Self {
        Self {
            picked: vec![],
            revealed: false,
            changing: false,
            busy: false,
            problem: None,
            lists: vec![],
            now,
            own,
            may: false,
            coarse: false,
        }
    }
    fn size(&self, (mouse, finger): (u32, u32)) -> u32 {
        if self.coarse { finger } else { mouse }
    }
    fn view(&self, p: &Poll) -> View {
        if closed(p, self.now) {
            View::Ended
        } else if self.changing {
            View::Vote
        } else if self.revealed || !mine(p).is_empty() {
            View::Results
        } else {
            View::Vote
        }
    }
    fn when_words(&self, p: &Poll) -> String {
        let at = p.ended_at.as_ref().unwrap_or(&p.ends_at);
        let Some(at) = clock::parse(at) else {
            return String::new();
        };
        if closed(p, self.now) {
            ended_words(at, self.now, &clock::zone())
        } else {
            left_words(at, self.now)
        }
    }
    /// How long until the card has to be read again: a minute, or its end.
    fn wait(&self, p: &Poll) -> Option<i64> {
        if closed(p, self.now) {
            return None;
        }
        let end = clock::parse(&p.ends_at)?;
        let left = end.as_millisecond() - self.now.as_millisecond() + 50;
        Some(left.clamp(1000, MINUTE_MS))
    }
    /// Whether the list under answer `a` has to be asked for.
    fn wants(&self, a: &stellarr_client::chat_ops::Answer) -> bool {
        a.votes > 0
            && match self.lists.iter().find(|(id, _)| *id == a.id) {
                None => true,
                Some((_, List::Known { votes, .. })) => *votes != a.votes,
                Some((_, List::Loading | List::Failed)) => false,
            }
    }
    fn put(&mut self, answer: u32, list: List) {
        self.lists.retain(|(id, _)| *id != answer);
        self.lists.push((answer, list));
    }
}

/// An answer in its row: the words broken into lines, right of its emoji.
struct Answer<'a> {
    wash: Rect,
    lines: Vec<&'a str>,
    /// Where the first line's box starts, in hundredths of a pixel.
    top: u32,
    x: i32,
    emoji: Option<Rect>,
    /// The mark to pick it with, or the check beside your own.
    mark: Rect,
    /// The share's words, the top of their line and the bar's track.
    result: Option<(String, u32, Rect)>,
}
struct Button {
    part: Part,
    rect: Rect,
    label: &'static str,
    on: bool,
}
/// A card laid out from its top left corner. Heights add up in hundredths
/// of a pixel, as the browser's do, and land on whole ones when drawn.
struct Layout<'a> {
    card: Rect,
    kind: u32,
    question: Vec<&'a str>,
    question_top: u32,
    answers: Vec<Answer<'a>>,
    count: (String, i32, u32),
    dot: Rect,
    when: (String, i32, u32),
    buttons: Vec<Button>,
    problem: Vec<&'a str>,
    problem_top: u32,
    height: u32,
    /// What it is taller than that, or lower, in 1/64 px.
    rest: i32,
}
const fn px(hundredths: u32) -> i32 {
    (hundredths as i32 + 50) / 100
}
/// The line of `face`, `line` hundredths tall, that starts `top` hundredths
/// under `y`.
const fn line_at(face: Face, y: i32, top: u32, line: u32) -> LineBox {
    face.line_below(line, y, top as i32)
}

fn layout<'a>(p: &'a Poll, c: &'a Card, w: u32) -> Layout<'a> {
    let w = w.min(CARD);
    let left = 1 + PAD_X;
    let inner = w.saturating_sub(2 * left as u32);
    let right = left + inner as i32;
    let view = c.view(p);
    let mut y = 100 * (OVER_CARD + 1 + 12);
    let kind = y;
    y += 1760 + 500;
    let question_top = y;
    let question: Vec<_> = QUESTION.wrap(&p.question, inner).collect();
    y += 2025 * question.len() as u32 + 1000;

    let mut answers = vec![];
    for a in &p.answers {
        // An emoji stands before the words, 10 px off them in a pick and 8
        // in a result. A character is drawn at 16 px, a picture at 18.
        let emoji = a.emoji.as_deref().map(|e| {
            if transcript::custom_code(e).is_some() {
                (18, 18)
            } else {
                (width(e, 16), 16)
            }
        });
        let gap = if view == View::Vote { 10 } else { 8 };
        let ahead = emoji.map_or(0, |(w, _)| w as i32 + gap);
        let x = left + INSET + ahead;
        let result = (view != View::Vote).then(|| format!("{}%", share(a.votes, p.voters)));
        let end = result
            .as_ref()
            .map_or(right, |text| right - SHARE.width(text) as i32 - 10);
        let face = if view == View::Ended && leading(p, a) {
            WINNER
        } else {
            WORDS
        };
        let lines: Vec<_> = face.wrap(&a.text, (end - x).max(1) as u32).collect();
        let text = 2240 * lines.len() as u32;
        let (tall, text_top) = if view == View::Vote {
            let tall = (text.max(1800) + 800).max(100 * c.size(PICK));
            (tall, y + (tall - text) / 2)
        } else {
            (text + 2500, y + 600)
        };
        let middle = |size: u32| px(text_top + text / 2 - 50 * size);
        let mark_y = if view == View::Vote {
            middle(MARK)
        } else {
            px(y + 700)
        };
        answers.push(Answer {
            wash: Rect::new(
                left - BLEED,
                px(y),
                inner + 2 * BLEED as u32,
                (px(y + tall) - px(y)) as u32,
            ),
            top: text_top,
            x,
            emoji: emoji.map(|(w, size)| Rect::new(left + INSET, middle(size), w.max(size), size)),
            mark: Rect::new(left, mark_y, MARK, MARK),
            result: result.map(|text_of| {
                let track = Rect::new(
                    left + INSET,
                    px(text_top + text + 600),
                    inner.saturating_sub(INSET as u32),
                    TRACK,
                );
                (text_of, text_top + text / 2 - 1040, track)
            }),
            lines,
        });
        y += tall;
    }

    y += 800;
    let buttons = match view {
        View::Ended => vec![],
        View::Vote => vec![
            if c.changing {
                (Part::Cancel, web!("common.cancel"), !c.busy)
            } else {
                (Part::Reveal, web!("poll.showResults"), !c.busy)
            },
            (
                Part::Vote,
                web!("poll.vote"),
                !c.busy && !c.picked.is_empty(),
            ),
        ],
        View::Results => {
            let again = if mine(p).is_empty() {
                web!("poll.vote")
            } else {
                web!("poll.changeVote")
            };
            let mut list = vec![(Part::Change, again, !c.busy)];
            if c.own || c.may {
                list.push((Part::End, web!("poll.end"), !c.busy));
            }
            list
        }
    };
    let sizes: Vec<u32> = (buttons.iter())
        .map(|(_, label, _)| ACTION.width(label) + 20)
        .collect();
    let group = sizes.iter().sum::<u32>() + FOOT_GAP * (sizes.len() as u32).saturating_sub(1);
    let (count, when) = (count_words(p), c.when_words(p));
    // `.foot` wraps: the words, then the buttons together at the right.
    let items = [FOOT.width(&count), 3, FOOT.width(&when), group];
    let items = &items[..if buttons.is_empty() { 3 } else { 4 }];
    let mut at = [(0, 0); 4];
    let (mut x, mut line) = (0, 0);
    for (n, &size) in items.iter().enumerate() {
        if x > 0 && x + size > inner {
            (x, line) = (0, line + 1);
        }
        at[n] = (left + x as i32, line);
        x += size + FOOT_GAP;
    }
    let button = c.size(BUTTON);
    let tall = |line: usize| {
        let on = |n: usize| n < items.len() && at[n].1 == line;
        if on(3) {
            100 * button
        } else if on(0) || on(2) {
            1920
        } else {
            300
        }
    };
    let last = at[items.len() - 1].1;
    // One line alone stretches to the foot's 32 px.
    let tops: Vec<(u32, u32)> = if last == 0 {
        vec![(y, tall(0).max(3200))]
    } else {
        let mut top = y;
        (0..=last)
            .map(|line| {
                let row = (top, tall(line));
                top += row.1 + 100 * FOOT_GAP;
                row
            })
            .collect()
    };
    let centre = |n: usize, h: u32| {
        let (top, tall) = tops[at[n].1];
        top + (tall - h) / 2
    };
    let mut bx = right - group as i32;
    let buttons = buttons
        .into_iter()
        .zip(sizes)
        .map(|((part, label, on), size)| {
            let rect = Rect::new(bx, px(centre(3, 100 * button)), size, button);
            bx += (size + FOOT_GAP) as i32;
            Button {
                part,
                rect,
                label,
                on,
            }
        })
        .collect();
    let (count, when) = (
        (count, at[0].0, centre(0, 1920)),
        (when, at[2].0, centre(2, 1920)),
    );
    let dot = Rect::new(at[1].0, px(centre(1, 300)), 3, 3);
    y = tops.last().map_or(y, |(top, tall)| top + tall);

    let mut problem = vec![];
    let mut problem_top = y;
    if let Some(words) = c.problem {
        problem_top = y + 400;
        problem = SMALL.wrap(language::worker_message(words), inner).collect();
        y = problem_top + 2000 * problem.len() as u32 + 200;
    }
    let height = px(y + 900) as u32;
    let over = (y + 900) as i32 - 100 * height as i32;
    Layout {
        card: Rect::new(0, OVER_CARD as i32, w, height - OVER_CARD),
        kind,
        question,
        question_top,
        answers,
        count,
        dot,
        when,
        buttons,
        problem,
        problem_top,
        height,
        rest: over * 64 / 100,
    }
}
impl Layout<'_> {
    /// Every part from the card's corner in the order a reader finds them, and
    /// whether it can be pressed.
    fn parts(&self, busy: bool) -> impl Iterator<Item = (Part, Rect, bool)> {
        let answers = self.answers.iter().enumerate().map(move |(n, a)| {
            let on = !busy || a.result.is_some();
            (Part::Answer(n as u8), a.wash, on)
        });
        answers.chain(self.buttons.iter().map(|b| (b.part, b.rect, b.on)))
    }
}

impl Row {
    fn poll_state(&self) -> Option<(&Poll, &Card)> {
        Some((self.wire()?.poll.as_ref()?, self.poll_card.as_deref()?))
    }
    /// Gives a message that holds a poll its card, and drops the card of one
    /// that holds none.
    pub(crate) fn follow_poll(&mut self) {
        if !self.poll() {
            self.poll_card = None
        } else if self.poll_card.is_none() {
            self.poll_card = Some(Box::new(Card::new(self.own(), Timestamp::now())))
        }
    }
    /// Carries over what an older copy of the message had on its card.
    pub(crate) fn keep_poll(&mut self, old: Card) {
        if let Some(new) = self.poll_card.as_deref_mut() {
            let own = new.own;
            *new = Card { own, ..old };
        }
    }
    /// The card with the gap over it, in a column `w` wide; 0 without a poll.
    pub(crate) fn poll_height(&self, w: u32) -> u32 {
        self.poll_state().map_or(0, |(p, c)| layout(p, c, w).height)
    }
    /// What it is over that, in 1/64 px.
    pub(crate) fn poll_rest(&self, w: u32) -> i32 {
        self.poll_state().map_or(0, |(p, c)| layout(p, c, w).rest)
    }
    /// The parts of a card drawn at `(x, y)` that can be pressed, in the
    /// order a reader finds them.
    pub(crate) fn poll_parts(&self, (x, y): (i32, i32), w: u32) -> Vec<(Part, Rect)> {
        let Some((p, c)) = self.poll_state() else {
            return vec![];
        };
        layout(p, c, w)
            .parts(c.busy)
            .filter(|(.., on)| *on)
            .map(|(part, r, _)| (part, moved(r, x, y)))
            .collect()
    }
    /// The answer of part `part`, when pointing at it shows who chose it.
    fn poll_voters_of(&self, part: Part) -> Option<&stellarr_client::chat_ops::Answer> {
        let (p, c) = self.poll_state()?;
        let Part::Answer(n) = part else { return None };
        (c.view(p) != View::Vote)
            .then(|| p.answers.get(usize::from(n)))?
            .filter(|a| a.votes > 0)
    }
    /// Reads the card at `now`, by the reader's rights and for a finger or a
    /// mouse. True when how it looks changed.
    fn poll_sync(&mut self, now: Timestamp, may: bool, coarse: bool) -> bool {
        let own = self.own();
        let Some(m) = self.remote.as_ref().and_then(|m| m.raw.as_ref()) else {
            return false;
        };
        let (Some(p), Some(c)) = (&m.poll, self.poll_card.as_deref_mut()) else {
            return false;
        };
        let look = |c: &Card| (c.own || c.may, c.coarse, c.view(p), c.when_words(p));
        let was = look(c);
        (c.own, c.may, c.coarse) = (own, may, coarse);
        if c.wait(p)
            .is_some_and(|ms| now.as_millisecond() - c.now.as_millisecond() >= ms)
        {
            c.now = now;
        }
        was != look(c)
    }
    /// When the card has to be read again.
    fn poll_due(&self) -> Option<i64> {
        let (p, c) = self.poll_state()?;
        Some(c.now.as_millisecond() + c.wait(p)?)
    }
}
fn moved(r: Rect, x: i32, y: i32) -> Rect {
    Rect::new(r.x + x, r.y + y, r.width, r.height)
}

/// What the polls on screen are waiting for.
#[derive(Default)]
pub(crate) struct Polls {
    asks: Vec<Ask>,
    /// The answer pointed at: whether in the thread, its message and place.
    pointed: Option<(bool, String, Part)>,
    /// A press on that answer put its list away again.
    away: bool,
    /// When a card on screen has to be read again, on the window's clock.
    due: Option<u64>,
}
/// An answer whose voters show: its row in the channel or the open thread.
#[derive(Clone, Copy)]
struct Spot {
    thread: bool,
    row: usize,
    part: Part,
}
struct Ask {
    tag: u64,
    room: usize,
    thread: bool,
    id: String,
    /// The answer whose voters were asked for and its votes then; a vote
    /// otherwise.
    list: Option<(u32, u32)>,
}

impl ChatScene {
    /// Where row `i` of `front` draws its card.
    fn poll_at_row(&self, front: &Front, i: usize) -> Place {
        if front.thread() {
            self.thread_poll_place(&front.messages[i], front.poll(i))
        } else {
            self.poll_place(i)
        }
    }
    /// Where row `i` of the channel draws its card, with the keyboard on it
    /// while its focus is visible.
    fn poll_place(&self, i: usize) -> Place {
        let front = self.front();
        let area = front.poll(i);
        let part = |c: Option<Control>| match c {
            Some(Control::Poll(j, part)) if i == j => Some(part),
            _ => None,
        };
        Place {
            thread: false,
            x: area.x,
            y: area.y,
            w: area.width,
            pointer: self.pointer.filter(|_| part(self.focus.hovered).is_some()),
            focus: part(self.focus.focused).filter(|_| self.focus_visible()),
        }
    }
    /// The parts of the card of row `i` of `front`, for the keyboard.
    pub(crate) fn poll_stops(&self, front: &Front, i: usize) -> Vec<(Control, Rect)> {
        let row = &front.messages[i];
        if row.poll_card.is_none() {
            return vec![];
        }
        let at = front.poll(i);
        row.poll_parts((at.x, at.y), at.width)
            .into_iter()
            .map(|(part, r)| (Control::Poll(i, part), r))
            .collect()
    }
    /// The same of a row on screen, for the pointer too.
    pub(crate) fn poll_controls(&self, i: usize) -> Vec<(Control, Rect)> {
        self.poll_stops(&self.front(), i)
    }
    /// A click or Enter on a part of channel row `i`'s card.
    pub(crate) fn poll_activate(&mut self, i: usize, part: Part) {
        let id = self.room().messages.get(i).and_then(Row::wire);
        if let Some(id) = id.map(|m| m.id.clone()) {
            self.poll_press(false, &id, part)
        }
    }
    fn poll_row(&mut self, room: usize, thread: bool, id: &str) -> Option<&mut Row> {
        if thread {
            return self.panel.thread_row_mut(room, id);
        }
        let rows = &mut self.rooms.get_mut(room)?.messages;
        rows.iter_mut()
            .find(|row| row.wire().is_some_and(|m| m.id == id))
    }
    /// Fits the row to its card after the card changed.
    pub(super) fn poll_refit(&mut self, room: usize, thread: bool, id: &str) {
        if thread {
            return self.reflow_thread();
        }
        let (column, style) = (self.geometry.column(), self.appearance.style);
        let Some(room) = self.rooms.get_mut(room) else {
            return;
        };
        let at = |row: &Row| row.wire().is_some_and(|m| m.id == id);
        if let Some(i) = room.messages.iter().position(at) {
            let height = room.messages[i].height(column, style);
            room.timeline.set_height(i, height);
        }
        self.refresh();
    }
    /// A click or Enter on `part` of the poll in message `id`, in the open
    /// thread or in the channel.
    pub(crate) fn poll_press(&mut self, thread: bool, id: &str, part: Part) {
        let room = self.active;
        let Some(row) = self.poll_row(room, thread, id) else {
            return;
        };
        let Some(m) = row.wire().cloned() else { return };
        let (Some(p), Some(c)) = (&m.poll, row.poll_card.as_deref_mut()) else {
            return;
        };
        let view = c.view(p);
        match part {
            Part::Answer(n) if view == View::Vote => {
                let Some(a) = p.answers.get(usize::from(n)).filter(|_| !c.busy) else {
                    return;
                };
                if !p.multiple {
                    c.picked = vec![a.id];
                } else if c.picked.contains(&a.id) {
                    c.picked.retain(|id| *id != a.id);
                } else {
                    c.picked.push(a.id);
                    c.picked.sort_unstable();
                }
            }
            // A finger has no hover: a tap shows who chose it, another
            // hides it.
            Part::Answer(_) => self.polls.away = !self.polls.away,
            Part::Reveal => c.revealed = true,
            Part::Cancel => c.changing = false,
            Part::Change => {
                // Back to the answers, with the vote already given picked.
                c.picked = mine(p).to_vec();
                c.revealed = false;
                c.changing = !c.picked.is_empty();
            }
            Part::Vote if c.busy || c.picked.is_empty() => return,
            Part::Vote => {
                c.busy = true;
                c.problem = None;
                let op = Op::Vote(m.id.clone(), c.picked.clone());
                self.poll_ask(thread, &m.id, None, op);
                if !thread {
                    self.leave_spent_button()
                }
            }
            Part::End => return self.ask_poll_end(m.id.clone(), thread.then(|| m.clone())),
        }
        self.poll_refit(room, thread, id);
    }
    fn poll_ask(&mut self, thread: bool, id: &str, list: Option<(u32, u32)>, op: Op) {
        let tag = self.next_tag();
        let room = self.active;
        self.polls.asks.push(Ask {
            tag,
            room,
            thread,
            id: id.into(),
            list,
        });
        self.action = Some(Action::Chat(room, Op::Tagged(tag, Box::new(op))));
    }
    /// The answer to a vote or to a list of voters; one under another number
    /// is handed back.
    pub(crate) fn poll_answer(&mut self, tag: u64, view: ResultView) -> Option<ResultView> {
        let Some(n) = self.polls.asks.iter().position(|a| a.tag == tag) else {
            return Some(view);
        };
        let ask = self.polls.asks.swap_remove(n);
        let row = self.poll_row(ask.room, ask.thread, &ask.id)?;
        let c = row.poll_card.as_deref_mut()?;
        match (ask.list, view) {
            (Some((answer, votes)), ResultView::Agenda(wire::View::Voters(_, _, page))) => {
                let voters = page.voters;
                c.put(answer, List::Known { votes, voters });
                return None;
            }
            (Some((answer, _)), _) => {
                c.put(answer, List::Failed);
                return None;
            }
            (None, ResultView::Error(why)) => {
                c.busy = false;
                c.problem = Some(match why {
                    polls::ENDED | polls::SELECTION | polls::FORBIDDEN => why,
                    _ => polls::OTHER,
                });
            }
            (None, _) => {
                c.busy = false;
                c.changing = false;
                c.picked.clear();
                if ask.thread {
                    self.thread_metadata(ask.room, &ask.id);
                }
            }
        }
        self.poll_refit(ask.room, ask.thread, &ask.id);
        None
    }
    /// The answer whose voters show: under the pointer, or under the
    /// keyboard while its focus is visible.
    fn poll_pointed(&self) -> Option<Spot> {
        let spot = |thread: bool, row: usize, part: Part| {
            let spot = Spot { thread, row, part };
            self.poll_at(spot)?.poll_voters_of(part).map(|_| spot)
        };
        if let Some((row, part)) = self.thread_poll_spot() {
            return spot(true, row, part);
        }
        let keyboard = self.focus.focused.filter(|_| self.focus_visible());
        [self.focus.hovered, keyboard]
            .into_iter()
            .flatten()
            .find_map(|c| match c {
                Control::Poll(i, part) => spot(false, i, part),
                _ => None,
            })
    }
    fn poll_at(&self, spot: Spot) -> Option<&Row> {
        if spot.thread {
            return self.panel.thread_row(spot.row);
        }
        self.room().messages.get(spot.row)
    }
    /// Asks for the voters of the answer pointed at, once no other request
    /// waits to go out.
    pub(crate) fn flush_polls(&mut self) {
        let pointed = self.poll_pointed().and_then(|spot| {
            let id = self.poll_at(spot)?.wire()?.id.clone();
            Some((spot.thread, id, spot.part))
        });
        let room = self.active;
        if self.polls.pointed != pointed {
            self.polls.away = false;
            // What failed is asked for again on the next visit.
            if let Some((thread, id, _)) = &pointed
                && let Some(row) = self.poll_row(room, *thread, id)
                && let Some(c) = &mut row.poll_card
            {
                c.lists.retain(|(_, list)| !matches!(list, List::Failed));
            }
            self.polls.pointed = pointed.clone();
        }
        let Some((thread, id, part)) = pointed.filter(|_| !self.polls.away) else {
            return;
        };
        let Some(row) = self.poll_row(room, thread, &id) else {
            return;
        };
        let Some(a) = row.poll_voters_of(part).cloned() else {
            return;
        };
        let Some(c) = row.poll_card.as_deref_mut().filter(|c| c.wants(&a)) else {
            return;
        };
        c.put(a.id, List::Loading);
        let request = wire::Request::Voters(id.clone(), a.id, None);
        self.poll_ask(thread, &id, Some((a.id, a.votes)), Op::Agenda(request));
    }
    /// Reads the polls on screen at the time it is; true when one says
    /// something else than before.
    pub(crate) fn poll_tick(&mut self, now: u64) -> bool {
        self.polls_at(now, Timestamp::now())
    }
    fn polls_at(&mut self, now: u64, at: Timestamp) -> bool {
        let may = self.suggestions.allowed("manageMessages");
        let coarse = self.shell.coarse;
        let (column, style) = (self.geometry.column(), self.appearance.style);
        let mut due = None::<i64>;
        let mut soonest = |row: &Row| {
            due = [due, row.poll_due()].into_iter().flatten().min();
        };
        let mut changed = false;
        if let Some(room) = self.rooms.get_mut(self.active) {
            for i in room.timeline.visible() {
                let row = &mut room.messages[i];
                if row.poll_sync(at, may, coarse) {
                    room.timeline.set_height(i, row.height(column, style));
                    changed = true;
                }
                soonest(row);
            }
        }
        let mut thread = false;
        for row in self.panel.shown_thread_rows_mut() {
            thread |= row.poll_sync(at, may, coarse);
            soonest(row);
        }
        if thread {
            self.reflow_thread();
        }
        if changed {
            self.refresh();
        }
        let ms = |due: i64| (due - at.as_millisecond()).max(0) as u64;
        self.polls.due = due.map(|due| now + ms(due));
        changed || thread
    }
    /// When a card on screen has to be read again: its time left moves on
    /// each minute, and it closes at its end.
    pub(crate) fn poll_deadline(&self) -> Option<u64> {
        self.polls.due
    }
    /// The question before poll `id` ends for everyone; `row` is its message
    /// when the open thread shows it.
    pub(in crate::chat_ops) fn ask_poll_end(&mut self, id: String, row: Option<Arc<Wire>>) {
        self.tools.show(web!("poll.endTitle"), "", vec![]);
        self.tools.thread_row = row.map(|m| (self.active, m));
        let words = ask::Words {
            title: web!("poll.endTitle"),
            detail: web!("poll.endDescription"),
            yes: web!("poll.end"),
            busy: web!("poll.ending"),
            failure: web!("poll.refused.other"),
            danger: false,
        };
        self.tools.ask(words, Op::End(id));
    }
}
