//! A new poll, as the web's `PollSheet`: the question, two to ten answers
//! with an emoji each if wanted, how long voting stays open and whether
//! several answers may be chosen. Answers left empty are not sent.
use super::*;
use crate::controls::{Choice as Offer, Pick as Picked, Place, Select, Spot, State};
use crate::social::EmojiPicker;
use crate::transcript::custom_code;
use fields::{Column, INPUT, Paper, TEXT, Well, edit, inside, laid, one_line, put, typed, units};
use stellarr_client::chat_ops::polls::Written;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::Pose;
use stellarr_ui::text::Face;
mod access;
pub(crate) use access::Stop;

/// `POLL_LIMITS`.
const QUESTION: usize = 300;
const ANSWER: usize = 55;
const FEWEST: usize = 2;
const MOST: usize = 10;
const DURATIONS: [&str; 6] = ["1h", "4h", "8h", "1d", "3d", "1w"];
/// A day, what a poll starts with.
const A_DAY: usize = 3;

/// `.add` and `.rowProblem`.
const ADD: Face = Face::new(13, 550).and_a_half();
const ROW_PROBLEM: Face = Face::new(12, 400);
/// The row over the shared grid of emoji that takes one off.
const NONE: u32 = 34;
const NONE_FACE: Face = Face::new(13, 400);

fn duration(i: usize) -> &'static str {
    [
        web!("composer.poll.duration.1h"),
        web!("composer.poll.duration.4h"),
        web!("composer.poll.duration.8h"),
        web!("composer.poll.duration.1d"),
        web!("composer.poll.duration.3d"),
        web!("composer.poll.duration.1w"),
    ][i % 6]
}

/// How much of the question is written.
fn question_used(sheet: &PollSheet) -> String {
    format!("{} / {QUESTION}", units(&sheet.question.body))
}
fn answers_used(count: usize) -> String {
    tr_fmt!("{} z {}", "{} of {}", "{} von {}", count, MOST)
}
fn answer_name(i: usize) -> String {
    let number = i + 1;
    tr_fmt!("Odpowiedź {number}", "Answer {number}", "Antwort {number}")
}

/// What takes the pointer or the keyboard, an answer's by its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Question,
    /// The box of an answer, around its field and buttons.
    Row(usize),
    Emoji(usize),
    Answer(usize),
    Grip(usize),
    Remove(usize),
    Add,
    Duration,
    Multiple,
    Cancel,
    Send,
}
impl Part {
    fn row(self) -> Option<usize> {
        match self {
            Part::Row(i) | Part::Emoji(i) | Part::Answer(i) | Part::Grip(i) | Part::Remove(i) => {
                Some(i)
            }
            _ => None,
        }
    }
}
/// What a press began on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Under {
    Part(Part),
    Card,
    Beside,
    /// "Bez emoji" over the grid.
    Off,
}

struct Answer {
    /// Its own through every move.
    key: u32,
    words: Draft,
    emoji: Option<String>,
    refused: bool,
}
/// The fields the server refused, but for the answers' own.
#[derive(Default)]
struct Refused {
    question: bool,
    answers: bool,
    duration: bool,
    files: bool,
}

pub(in crate::chat_ops) struct PollSheet {
    /// "Na kanale #ogólny".
    place: String,
    question: Draft,
    answers: Vec<Answer>,
    next: u32,
    duration: usize,
    multiple: bool,
    refused: Refused,
    /// The answers sent last, whose numbers a refusal names.
    sent: Vec<u32>,
    pub focus: Part,
    down: Option<Under>,
    /// The press marks words in a field.
    marking: bool,
    /// The answer in hand.
    carried: Option<usize>,
    list: Select,
    picker: EmojiPicker,
    /// The answer whose emoji is being chosen.
    picking: Option<u32>,
    scroll: u32,
}
impl PollSheet {
    pub fn new(question: &str, place: String) -> Self {
        let mut first = Draft::default();
        put(&mut first, question, QUESTION);
        let mut sheet = Self {
            place,
            question: first,
            answers: vec![],
            next: 0,
            duration: A_DAY,
            multiple: false,
            refused: Refused::default(),
            sent: vec![],
            focus: Part::Question,
            down: None,
            marking: false,
            carried: None,
            list: Select::default(),
            picker: EmojiPicker::default(),
            picking: None,
            scroll: 0,
        };
        for _ in 0..FEWEST {
            sheet.add();
        }
        sheet
    }
    fn add(&mut self) {
        self.answers.push(Answer {
            key: self.next,
            words: Draft::default(),
            emoji: None,
            refused: false,
        });
        self.next += 1;
    }
    fn filled(&self) -> impl Iterator<Item = &Answer> {
        (self.answers.iter()).filter(|a| !a.words.body.trim().is_empty())
    }
    fn ready(&self) -> bool {
        !self.question.body.trim().is_empty() && self.filled().count() >= FEWEST
    }
    /// The poll as it goes out; None while something is missing.
    pub fn op(&mut self, nonce: String) -> Option<Op> {
        if !self.ready() {
            return None;
        }
        self.sent = self.filled().map(|a| a.key).collect();
        self.refused = Refused::default();
        for a in &mut self.answers {
            a.refused = false;
        }
        let answers = self.filled().map(|a| Written {
            text: a.words.body.trim().to_owned(),
            emoji: a.emoji.clone(),
        });
        Some(Op::Poll {
            question: self.question.body.trim().to_owned(),
            answers: answers.collect(),
            multiple: self.multiple,
            duration: DURATIONS[self.duration],
            nonce,
        })
    }
    /// Puts what the server refused on the fields it named: an answer by
    /// its number among those sent. False where it named none of them.
    pub fn refuse(&mut self, names: &[String]) -> bool {
        let mut known = false;
        for name in names {
            let name = name.to_ascii_lowercase();
            let name = name.strip_prefix("poll.").unwrap_or(&name);
            let number = name.strip_prefix("answers[").and_then(|rest| {
                let digits = rest.split(']').next()?;
                digits.parse::<usize>().ok()
            });
            if let Some(key) = number.and_then(|n| self.sent.get(n)) {
                if let Some(a) = self.answers.iter_mut().find(|a| a.key == *key) {
                    a.refused = true;
                    known = true;
                }
                continue;
            }
            let field = match name {
                "question" => &mut self.refused.question,
                "answers" => &mut self.refused.answers,
                "duration" => &mut self.refused.duration,
                "attachmentids" => &mut self.refused.files,
                _ => continue,
            };
            (*field, known) = (true, true);
        }
        known
    }
    fn draft(&self, part: Part) -> Option<&Draft> {
        match part {
            Part::Question => Some(&self.question),
            Part::Answer(i) => self.answers.get(i).map(|a| &a.words),
            _ => None,
        }
    }
    fn draft_mut(&mut self, part: Part) -> Option<&mut Draft> {
        match part {
            Part::Question => Some(&mut self.question),
            Part::Answer(i) => self.answers.get_mut(i).map(|a| &mut a.words),
            _ => None,
        }
    }
    /// What was said of a field goes once the field changes.
    fn changed(&mut self, part: Part) {
        match part {
            Part::Question => self.refused.question = false,
            Part::Answer(i) | Part::Emoji(i) => self.answers[i].refused = false,
            _ => {}
        }
    }
    /// Puts the answer at `from` at `to`, the others keeping their order.
    fn carry(&mut self, from: usize, to: usize) {
        if from < self.answers.len() && to < self.answers.len() {
            let answer = self.answers.remove(from);
            self.answers.insert(to, answer);
        }
    }
    /// Takes an answer off. The keyboard goes to the one in its place, or to
    /// the one before the last.
    fn remove(&mut self, i: usize) -> bool {
        if self.answers.len() <= FEWEST || i >= self.answers.len() {
            return false;
        }
        self.answers.remove(i);
        self.focus = Part::Answer(i.min(self.answers.len() - 1));
        true
    }
    fn close_picker(&mut self) {
        self.picker.close();
        self.picking = None;
    }
    /// Takes the emoji off answer `i`.
    fn take_off(&mut self, i: usize) {
        self.answers[i].emoji = None;
        self.changed(Part::Emoji(i));
        self.close_picker();
    }
    /// The answer the grid is open for.
    fn picked_for(&self) -> Option<usize> {
        let key = self.picking.filter(|_| self.picker.is_open())?;
        self.answers.iter().position(|a| a.key == key)
    }
    /// The sheet from top to bottom.
    fn write(&self, c: &mut Column<Part>, phone: bool, coarse: bool, error: &str) {
        c.head(web!("composer.poll.title"), &self.place);
        c.label_with(web!("composer.poll.question"), &question_used(self), true);
        c.field(Part::Question, INPUT);
        if self.refused.question {
            c.problem(12, web!("composer.poll.problem.question"));
        }
        let count = self.answers.len();
        c.label_with(web!("composer.poll.answers"), &answers_used(count), true);
        for i in 0..count {
            if i > 0 {
                c.y += 600;
            }
            self.write_answer(c, i, coarse);
        }
        if count < MOST {
            c.y += 800;
            let wide = 8 + 16 + 8 + ADD.width(web!("composer.poll.addAnswer")) + 8;
            c.part(Part::Add, 0, wide, 3400);
            c.y += 3400;
        }
        if self.refused.answers {
            c.problem(12, web!("composer.poll.problem.answers"));
        }
        c.label(web!("composer.poll.duration"));
        let tall = fields::select_tall(phone);
        if phone {
            c.field(Part::Duration, tall);
            c.y += 1200;
            c.field(Part::Multiple, INPUT);
        } else {
            let half = c.wide.saturating_sub(12) / 2;
            c.part(Part::Duration, 0, half, tall);
            // `align-items: end`.
            c.y += tall - INPUT;
            c.part(Part::Multiple, (c.wide - half) as i32, half, INPUT);
            c.y += INPUT;
        }
        if self.refused.duration {
            c.problem(6, web!("composer.poll.problem.duration"));
        }
        if self.refused.files {
            c.problem(6, web!("composer.poll.problem.attachments"));
        } else if !error.is_empty() {
            c.problem(6, error);
        }
        let send = web!("composer.poll.send");
        c.foot((Part::Cancel, web!("common.cancel")), (Part::Send, send));
    }
    fn write_answer(&self, c: &mut Column<Part>, i: usize, coarse: bool) {
        // The line the buttons and the field stand on, inside a line of
        // 1 px and 6 px of padding.
        let (button, line) = if coarse { (44, 44) } else { (30, 40) };
        let (first, top, from) = (c.parts.len(), c.y, fields::px(c.y));
        let y = from + 1 + (line - button) / 2;
        let square = |x| Rect::new(x, y, button as u32, button as u32);
        let mut end = c.wide as i32 - 7;
        let mut buttons = vec![];
        if self.answers.len() > FEWEST {
            end -= button;
            buttons.push((Part::Remove(i), square(end)));
            end -= 2;
        }
        // A finger cannot start this drag.
        if !coarse {
            end -= button;
            buttons.push((Part::Grip(i), square(end)));
            end -= 2;
        }
        let x = 7 + button + 2;
        let field = Rect::new(x, from + 1, (end - x).max(0) as u32, line as u32);
        c.parts.push((Part::Emoji(i), square(7)));
        c.parts.push((Part::Answer(i), field));
        c.parts.extend(buttons.into_iter().rev());
        c.y = top + 100 * (line as u32 + 2);
        if self.answers[i].refused {
            c.y += 100;
            let room = c.wide.saturating_sub(43 + 7);
            let words = web!("composer.poll.problem.answer");
            c.text((43, room), words, ROW_PROBLEM, 1920, RED);
            c.y += 700;
        }
        let row = Rect::new(0, from, c.wide, (fields::px(c.y) - from) as u32);
        c.parts.insert(first, (Part::Row(i), row));
    }
}

/// The grid of emoji over the sheet, and the row that takes one off.
struct Grid {
    card: Rect,
    none: Option<Rect>,
    grid: Rect,
}

impl ChatScene {
    /// **/poll**: the sheet, with the question already written, for the
    /// channel or the open thread.
    pub(crate) fn open_poll(&mut self, question: &str) {
        let thread = self.panel.reply_target();
        let channel = self.channel(self.active);
        let place = if thread.is_some() {
            tr_fmt!(
                "W wątku na #{channel}",
                "In a thread in #{channel}",
                "In einem Thread in #{channel}"
            )
        } else {
            tr_fmt!("Na kanale #{channel}", "In #{channel}", "In #{channel}")
        };
        self.tools = Tools {
            thread,
            ..Tools::default()
        };
        let send = (web!("composer.poll.send").into(), Pick::Create);
        self.tools.show("", "", vec![send]);
        self.tools.title = web!("composer.poll.title").into();
        let sheet = PollSheet::new(question, place);
        self.tools.agenda = Some(Box::new(Sheet::poll(sheet)));
        self.preedit.clear();
    }
    #[cfg(test)]
    pub(crate) fn poll_question(&self) -> &str {
        &self.poll_sheet().unwrap().question.body
    }
    fn poll_sheet(&self) -> Option<&PollSheet> {
        let t = &self.tools;
        t.is_open().then_some(())?;
        t.agenda.as_deref()?.poll.as_deref()
    }
    fn poll_sheet_mut(&mut self) -> Option<&mut PollSheet> {
        self.tools.agenda.as_deref_mut()?.poll.as_deref_mut()
    }
    fn poll_paper(&self) -> Option<Paper<Part>> {
        let sheet = self.poll_sheet()?;
        let window = (self.geometry.w, self.geometry.h);
        let error = if self.tools.busy {
            ""
        } else {
            &self.tools.error
        };
        Some(laid(window, sheet.scroll, |c| {
            sheet.write(c, window.0 <= 767, self.shell.coarse, error)
        }))
    }
    /// Under the button it opened from, or over it where the window ends
    /// first; along the foot of a phone.
    fn poll_grid(&self, paper: &Paper<Part>) -> Option<Grid> {
        let sheet = self.poll_sheet()?;
        let i = sheet.picked_for()?;
        let button = paper.rect(Part::Emoji(i))?;
        let (w, h) = (self.geometry.w as i32, self.geometry.h as i32);
        let none = if sheet.answers[i].emoji.is_some() {
            NONE
        } else {
            0
        };
        // `.emo-pick` in the lines of `.picker`.
        let widest = if self.shell.coarse { 472 } else { 392 };
        let wide = (w - 32).clamp(0, widest) as u32;
        let under = if w < 560 { 152 } else { 124 };
        let high = (h - under).clamp(0, 438) as u32;
        let (over, tall) = (none as i32, high + none + 2);
        let card = if paper.phone {
            Rect::new(12, h - 12 - tall as i32, (w - 24).max(2) as u32, tall)
        } else {
            let below = button.y + button.height as i32 + 6;
            let y = if below + tall as i32 <= h - 8 {
                below
            } else {
                (button.y - 6 - tall as i32).max(8)
            };
            let x = button.x.min(w - wide as i32 - 10).max(8);
            Rect::new(x, y, wide + 2, tall)
        };
        let (x, y) = (card.x + 1, card.y + 1);
        Some(Grid {
            card,
            none: (none > 0).then_some(Rect::new(x, y, card.width - 2, none)),
            grid: Rect::new(x, y + over, wide, high),
        })
    }
    fn poll_offers(&self) -> [Offer<'static>; 6] {
        std::array::from_fn(|i| Offer::new(duration(i)))
    }
    fn poll_spot<'a>(&self, paper: &Paper<Part>, offers: &'a [Offer<'a>]) -> Option<Spot<'a>> {
        Some(Spot {
            field: paper.rect(Part::Duration)?,
            choices: offers,
            chosen: Some(self.poll_sheet()?.duration),
            screen: self.screen(),
            pointer: self.pointer,
        })
    }
    /// The parts Tab goes through. Moving and removing show on the answer
    /// under the pointer or with the keyboard, and take it only there.
    fn poll_order(&self, paper: &Paper<Part>) -> Vec<Part> {
        let Some(sheet) = self.poll_sheet() else {
            return vec![];
        };
        let ready = sheet.ready() && !self.tools.busy;
        let there = |part: &Part| match part {
            Part::Row(_) => false,
            Part::Grip(i) | Part::Remove(i) => self.poll_row_lit(paper, *i),
            Part::Send => ready,
            _ => true,
        };
        (paper.parts.iter().map(|(part, _)| *part))
            .filter(there)
            .collect()
    }
    /// Answer `i` has the pointer or the keyboard, or a finger is the
    /// pointer.
    fn poll_row_lit(&self, paper: &Paper<Part>, i: usize) -> bool {
        let focused = self.poll_sheet().is_some_and(|p| p.focus.row() == Some(i));
        focused || self.shell.coarse || self.poll_hot(paper).and_then(Part::row) == Some(i)
    }
    /// The part under the pointer, unless something lies over the sheet.
    fn poll_hot(&self, paper: &Paper<Part>) -> Option<Part> {
        let (sheet, at) = (self.poll_sheet()?, self.pointer?);
        let over = sheet.list.is_open()
            || self
                .poll_grid(paper)
                .is_some_and(|g| g.card.contains(at.0, at.1));
        paper.at(at).filter(|_| !over)
    }
    /// Scrolls the sheet so that the part with the keyboard is in sight.
    fn follow_poll(&mut self) {
        let Some(paper) = self.poll_paper() else {
            return;
        };
        let Some(sheet) = self.poll_sheet_mut() else {
            return;
        };
        if let Some(r) = paper.rect(sheet.focus) {
            sheet.scroll = paper.follow(r);
        }
    }
    fn press_poll(&mut self, part: Part) {
        let names: Vec<String> = {
            let mut names: Vec<_> = self.images.emoji.keys().map(|k| format!(":{k}:")).collect();
            names.sort();
            names
        };
        let recent = self.recent_emoji().to_vec();
        let busy = self.tools.busy;
        let Some(sheet) = self.poll_sheet_mut() else {
            return;
        };
        match part {
            Part::Question | Part::Row(_) | Part::Answer(_) | Part::Grip(_) => return,
            Part::Emoji(i) => {
                let key = sheet.answers.get(i).map(|a| a.key);
                if sheet.picking == key {
                    return sheet.close_picker();
                }
                sheet.picking = key;
                sheet.picker.recent(&recent);
                sheet.picker.server(names);
                sheet.picker.open();
                // The server's list, newest, replaces the one kept here.
                self.action = Some(Action::Social(stellarr_client::social::Op::Emoji));
                return;
            }
            Part::Remove(i) => {
                if !sheet.remove(i) {
                    return;
                }
            }
            Part::Add => {
                if sheet.answers.len() >= MOST {
                    return;
                }
                sheet.add();
                sheet.focus = Part::Answer(sheet.answers.len() - 1);
            }
            Part::Duration => return sheet.list.show(Some(sheet.duration)),
            Part::Multiple => sheet.multiple = !sheet.multiple,
            Part::Cancel => return self.close_poll(),
            Part::Send => {
                if sheet.ready() && !busy {
                    self.choose(0)
                }
                return;
            }
        }
        self.tools.nonce = new_message_id();
        self.follow_poll();
    }
    fn close_poll(&mut self) {
        self.preedit.clear();
        self.tools = Tools::default();
    }
    /// The server's emoji arrived for the open grid.
    pub(crate) fn poll_sheet_emoji(&mut self, names: &[String]) -> bool {
        match self.poll_sheet_mut() {
            Some(sheet) if sheet.picker.is_open() => {
                sheet.picker.server(names.to_vec());
                true
            }
            _ => false,
        }
    }
    /// The grid takes everything while it is open. A press beside it closes
    /// it and still counts where it landed; the button it opened from closes
    /// it itself.
    fn poll_grid_event(&mut self, e: &Event, paper: &Paper<Part>) -> bool {
        let Some(g) = self.poll_grid(paper) else {
            return false;
        };
        let at = self.pointer;
        let on = |r: Rect| at.is_some_and(|(x, y)| r.contains(x, y));
        let hit = at.and_then(|at| paper.at(at));
        let (inside, none) = (on(g.card), g.none.is_some_and(on));
        let place = self.emoji_place(g.grid, false);
        let sheet = self.poll_sheet_mut().unwrap();
        let i = sheet.picked_for().unwrap();
        match e {
            Event::Key(Key::Escape) => {
                sheet.close_picker();
                return true;
            }
            Event::Down if !inside => {
                sheet.close_picker();
                return hit == Some(Part::Emoji(i));
            }
            Event::Down if none => {
                sheet.down = Some(Under::Off);
                return true;
            }
            Event::Up if sheet.down.take() == Some(Under::Off) => {
                if none {
                    sheet.take_off(i);
                    self.tools.nonce = new_message_id();
                }
                return true;
            }
            // "Bez emoji" comes before the search, as on the web's page. The
            // keys are on it while they are away from the grid.
            Event::Tab { reverse } if sheet.picker.away() => {
                sheet.picker.come_back(place, *reverse);
                return true;
            }
            Event::Tab { reverse } if g.none.is_some() && sheet.picker.ends(place, *reverse) => {
                sheet.picker.rest();
                return true;
            }
            Event::Key(_) | Event::Text(_) | Event::Preedit(_) if sheet.picker.away() => {
                let space = matches!(e, Event::Text(t) if t == " ");
                if space || matches!(e, Event::Key(Key::Enter)) {
                    sheet.take_off(i);
                    self.tools.nonce = new_message_id();
                }
                return true;
            }
            Event::Up | Event::Secondary | Event::Scroll(_) | Event::Wheel(_) if !inside => {
                return true;
            }
            _ => {}
        }
        let mut clicks = std::mem::take(&mut self.clicks);
        let sheet = self.poll_sheet_mut().unwrap();
        let value = sheet.picker.input(e, place, &mut clicks);
        self.clicks = clicks;
        if let Some(value) = value {
            let sheet = self.poll_sheet_mut().unwrap();
            sheet.answers[i].emoji = Some(value.clone());
            sheet.changed(Part::Emoji(i));
            self.tools.nonce = new_message_id();
            self.remember_emoji(&value);
        }
        let sheet = self.poll_sheet_mut().unwrap();
        if !sheet.picker.is_open() {
            sheet.picking = None;
        }
        if let Some(source) = sheet.picker.take_preview() {
            self.emoji_gallery(source);
        }
        true
    }
    /// The list of times, and the keys of its closed field.
    fn poll_list_event(&mut self, e: &Event, paper: &Paper<Part>) -> bool {
        let offers = self.poll_offers();
        let Some(at) = self.poll_spot(paper, &offers) else {
            return false;
        };
        let now = clock::Timestamp::now().as_millisecond().max(0) as u64;
        let sheet = self.poll_sheet_mut().unwrap();
        if !sheet.list.is_open() && sheet.focus != Part::Duration {
            return false;
        }
        match sheet.list.event(e, &at, now) {
            Picked::Ignored => return false,
            Picked::Used | Picked::Closed => {}
            Picked::Chosen(i) => {
                sheet.duration = i;
                sheet.refused.duration = false;
                self.tools.nonce = new_message_id();
            }
        }
        true
    }
    /// The button goes down in the field of `part`, or is held on from there.
    /// False where `part` is no field.
    fn point_poll(&mut self, paper: &Paper<Part>, part: Part, x: i32, drag: bool) -> bool {
        let mut clicks = std::mem::take(&mut self.clicks);
        let field = paper.rect(part).map(|r| poll_words(part, r));
        let draft = self.poll_sheet_mut().and_then(|s| s.draft_mut(part));
        let done = field.zip(draft).map(|(r, draft)| {
            let to = clicks.point(&typed(draft, "").under(r, x), drag);
            draft.pick(to)
        });
        self.clicks = clicks;
        done.is_some()
    }
    /// Pointer, keyboard and text for the open sheet, also while the poll is
    /// on its way.
    pub(in crate::chat_ops) fn poll_sheet_event(&mut self, e: &Event) -> bool {
        let Some(paper) = self.poll_paper() else {
            return false;
        };
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => self.pointer = None,
            _ => {}
        }
        if self.poll_grid_event(e, &paper) || self.poll_list_event(e, &paper) {
            return true;
        }
        let at = self.pointer;
        let hit = at.and_then(|at| paper.at(at));
        let under = at.map(|(x, y)| match hit {
            Some(part) => Under::Part(part),
            None if paper.card.contains(x, y) => Under::Card,
            None => Under::Beside,
        });
        let ready = self.poll_order(&paper).contains(&Part::Send);
        let focus = self.poll_sheet().unwrap().focus;
        let composing = !self.preedit.is_empty();
        match e {
            Event::Move(x, _) => {
                if self.poll_sheet().unwrap().marking {
                    self.point_poll(&paper, focus, *x, true);
                }
                let sheet = self.poll_sheet_mut().unwrap();
                if let (Some(from), Some(to)) = (sheet.carried, hit.and_then(Part::row))
                    && from != to
                {
                    sheet.carry(from, to);
                    sheet.carried = Some(to);
                    sheet.focus = Part::Grip(to);
                    self.tools.nonce = new_message_id();
                }
            }
            Event::Leave | Event::Blur => {
                self.preedit.clear();
                let sheet = self.poll_sheet_mut().unwrap();
                (sheet.down, sheet.carried, sheet.marking) = (None, None, false);
            }
            Event::Down => {
                self.preedit.clear();
                let sheet = self.poll_sheet_mut().unwrap();
                sheet.down = under;
                let Some(part) = hit.filter(|p| *p != Part::Send || ready) else {
                    return true;
                };
                if let Part::Row(_) = part {
                    return true;
                }
                sheet.focus = part;
                if let Part::Grip(i) = part {
                    sheet.carried = Some(i);
                }
                let marking = at.is_some_and(|(x, _)| self.point_poll(&paper, part, x, false));
                self.poll_sheet_mut().unwrap().marking = marking;
            }
            // A press has to end where it began, beside the card too.
            Event::Up => {
                let sheet = self.poll_sheet_mut().unwrap();
                (sheet.carried, sheet.marking) = (None, false);
                match sheet.down.take().filter(|from| under == Some(*from)) {
                    Some(Under::Beside) => self.close_poll(),
                    Some(Under::Part(part)) => self.press_poll(part),
                    _ => {}
                }
            }
            Event::Scroll(by) | Event::Wheel(by) => {
                self.poll_sheet_mut().unwrap().scroll = paper.scrolled(*by);
            }
            Event::Preedit(text) => {
                if self.poll_sheet().unwrap().draft(focus).is_some() {
                    self.preedit.clone_from(text);
                }
            }
            Event::Text(text) => {
                self.preedit.clear();
                let limit = if focus == Part::Question {
                    QUESTION
                } else {
                    ANSWER
                };
                let sheet = self.poll_sheet_mut().unwrap();
                if let Some(d) = sheet.draft_mut(focus) {
                    put(d, &one_line(text), limit);
                    sheet.changed(focus);
                    self.tools.nonce = new_message_id();
                } else if text == " " {
                    self.press_poll(focus)
                }
            }
            Event::Key(_) | Event::Extend(_) | Event::Tab { .. } if composing => {}
            Event::Key(Key::Escape) => self.close_poll(),
            Event::Tab { reverse } => {
                let order = self.poll_order(&paper);
                let n = order.len();
                let next = match (order.iter().position(|p| *p == focus), reverse) {
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                    (None, _) => 0,
                };
                let sheet = self.poll_sheet_mut().unwrap();
                sheet.focus = order[next];
                if let Some(d) = sheet.draft_mut(order[next]) {
                    d.anchor = Some(0);
                    d.caret = d.body.len();
                }
                self.follow_poll();
            }
            Event::Key(Key::Enter | Key::Submit) => match focus {
                Part::Question => self.go_to_poll(Part::Answer(0)),
                // On to the next one, and past the last adds one.
                Part::Answer(i) if i + 1 < self.poll_sheet().unwrap().answers.len() => {
                    self.go_to_poll(Part::Answer(i + 1))
                }
                Part::Answer(_) => self.press_poll(Part::Add),
                part => self.press_poll(part),
            },
            Event::Key(k @ (Key::Up | Key::Down)) => {
                let sheet = self.poll_sheet_mut().unwrap();
                let Part::Grip(from) = focus else { return true };
                let to = if *k == Key::Up {
                    from.checked_sub(1)
                } else {
                    Some(from + 1).filter(|to| *to < sheet.answers.len())
                };
                if let Some(to) = to {
                    sheet.carry(from, to);
                    self.tools.nonce = new_message_id();
                    self.go_to_poll(Part::Grip(to));
                }
            }
            Event::Key(k @ (Key::PageUp | Key::PageDown)) => {
                let page = i64::from(paper.view.height.saturating_sub(40));
                let by = if *k == Key::PageUp { -page } else { page };
                self.poll_sheet_mut().unwrap().scroll = paper.scrolled(by);
            }
            e => {
                let sheet = self.poll_sheet_mut().unwrap();
                let Some(d) = sheet.draft_mut(focus) else {
                    return true;
                };
                let was = d.body.len();
                let copied = edit(d, e).flatten();
                if d.body.len() != was {
                    sheet.changed(focus);
                    self.tools.nonce = new_message_id();
                }
                if let Some(text) = copied {
                    self.action = Some(Action::Copy(text));
                }
            }
        }
        true
    }
    fn go_to_poll(&mut self, part: Part) {
        if let Some(sheet) = self.poll_sheet_mut() {
            sheet.focus = part;
        }
        self.follow_poll();
    }
    /// The pointer over the sheet.
    pub(super) fn poll_sheet_cursor(&self) -> Option<Cursor> {
        let paper = self.poll_paper()?;
        let sheet = self.poll_sheet()?;
        if sheet.carried.is_some() {
            return Some(Cursor::Grabbing);
        }
        if let (Some(g), Some((x, y))) = (self.poll_grid(&paper), self.pointer)
            && g.card.contains(x, y)
        {
            return Some(Cursor::Pointer);
        }
        Some(match self.poll_hot(&paper) {
            Some(Part::Question | Part::Answer(_)) => Cursor::Text,
            Some(Part::Grip(_)) => Cursor::Grab,
            None | Some(Part::Row(_)) => Cursor::Default,
            Some(_) => Cursor::Pointer,
        })
    }
    /// Where an input method puts its window.
    pub(super) fn poll_sheet_ime(&self) -> Option<(i32, i32)> {
        let sheet = self.poll_sheet()?;
        if let Some(g) = self.poll_grid(&self.poll_paper()?) {
            return Some(sheet.picker.caret(self.emoji_place(g.grid, false)));
        }
        let draft = sheet.draft(sheet.focus)?;
        let r = self.poll_paper()?.rect(sheet.focus)?;
        Some(typed(draft, &self.preedit).place(poll_words(sheet.focus, r)))
    }
    pub(in crate::chat_ops) fn draw_poll_sheet(&self, s: &mut Surface) -> bool {
        let paper = self.poll_paper();
        let open = paper.is_some();
        crate::dialog::show(
            s,
            "poll",
            &crate::dialog::SHEET,
            self.appearance.tones.scrim_strong,
            paper.map(|p| (p.card, p)),
            |s, paper| {
                self.paint_paper(s, &paper, |s| self.paint_poll_parts(s, &paper));
                let offers = self.poll_offers();
                let sheet = self.poll_sheet().unwrap();
                if let Some(at) = self.poll_spot(&paper, &offers) {
                    self.kit(Place::Room, ROOM).list(s, &sheet.list, &at);
                }
                self.paint_poll_grid(s, &paper);
            },
        );
        open
    }
    fn paint_poll_parts(&self, s: &mut Surface, paper: &Paper<Part>) {
        let sheet = self.poll_sheet().unwrap();
        let tones = &self.appearance.tones;
        let (hot, kit) = (self.poll_hot(paper), self.kit(Place::Room, ROOM));
        let state = |part: Part| State {
            hot: hot == Some(part),
            down: sheet.down == Some(Under::Part(part)),
            focus: self.keyed(sheet.focus == part),
            off: false,
        };
        for &(part, r) in &paper.parts {
            let rest = paper.rest(part);
            match part {
                Part::Question => {
                    let lit = sheet.focus == part;
                    let refused = sheet.refused.question;
                    self.paint_well(s, r, Well { lit, refused });
                    let hint = web!("composer.poll.questionPlaceholder");
                    let ime = if lit { &self.preedit } else { "" };
                    let words = poll_words(part, r);
                    let blink = lit && self.caret_lit(s);
                    typed(&sheet.question, ime).paint(s, words, hint, lit, blink);
                }
                Part::Row(i) => {
                    let away = sheet.carried == Some(i);
                    let pose = Pose::faded(if away { 0.55 } else { 1. });
                    s.group(pose, fields::grown(r, 3), |s| {
                        self.paint_poll_answer(s, paper, i, r, &state)
                    });
                }
                Part::Emoji(_) | Part::Answer(_) | Part::Grip(_) | Part::Remove(_) => {}
                Part::Add => {
                    let state = state(part);
                    if state.hot {
                        s.rounded(r, 8, tones.accent_soft);
                    }
                    icon(s, "plus", r.x + 8, r.y + 9, 16, LILAC);
                    let line = ADD.line_from(r.y, rest, r.height);
                    ADD.draw(s, r.x + 32, line, web!("composer.poll.addAnswer"), LILAC);
                    if state.focus {
                        kit.ring(s, r, 8);
                    }
                }
                Part::Duration => {
                    let offer = Offer::new(duration(sheet.duration));
                    let open = sheet.list.is_open();
                    kit.select(s, r, Some(&offer), "", open, state(part));
                    if sheet.refused.duration {
                        s.border(r, 10, 1, tones.danger_edge);
                    }
                }
                Part::Multiple => {
                    s.border(r, 10, 1, tones.line_subtle);
                    let line = TEXT.line_from(r.y, rest, r.height);
                    TEXT.draw(s, r.x + 13, line, web!("composer.poll.multiple"), INK);
                    let (wide, tall) = crate::controls::SWITCH;
                    let x = r.x + r.width as i32 - 13 - wide as i32;
                    let y = r.y + (r.height as i32 - tall as i32) / 2;
                    let at = Rect::new(x, y, wide, tall);
                    kit.switch(s, at, sheet.multiple, state(part));
                }
                Part::Cancel => {
                    let name = web!("common.cancel");
                    self.paint_sheet_foot(s, (r, rest), name, false, state(part))
                }
                Part::Send => {
                    let off = !sheet.ready() || self.tools.busy;
                    let state = State { off, ..state(part) };
                    let name = web!("composer.poll.send");
                    self.paint_sheet_foot(s, (r, rest), name, true, state);
                }
            }
        }
    }
    /// Answer `i` in its box `r`.
    fn paint_poll_answer(
        &self,
        s: &mut Surface,
        paper: &Paper<Part>,
        i: usize,
        r: Rect,
        state: &dyn Fn(Part) -> State,
    ) {
        let sheet = self.poll_sheet().unwrap();
        let answer = &sheet.answers[i];
        let within = sheet.focus.row() == Some(i);
        // With the keyboard in it a refused one is framed as any other.
        let refused = answer.refused && !within;
        self.paint_well(
            s,
            r,
            Well {
                lit: within,
                refused,
            },
        );
        let lit = self.poll_row_lit(paper, i);
        let hover = self.appearance.tones.surface_hover;
        let kit = self.kit(Place::Room, ROOM);
        for part in [Part::Emoji(i), Part::Grip(i), Part::Remove(i)] {
            let Some(at) = paper.rect(part) else { continue };
            let state = state(part);
            if part != Part::Emoji(i) && !lit {
                continue;
            }
            if state.hot {
                s.rounded(at, 7, hover);
            }
            let ink = if state.hot { INK } else { DIM };
            let mid = |size: u32| {
                let half = |side: u32| (side as i32 - size as i32) / 2;
                Rect::new(at.x + half(at.width), at.y + half(at.height), size, size)
            };
            match (part, &answer.emoji) {
                (Part::Emoji(_), Some(emoji)) => self.paint_poll_emoji(s, emoji, mid(18)),
                (Part::Emoji(_), None) => {
                    let row = self.poll_hot(paper).and_then(Part::row) == Some(i);
                    let pose = Pose::faded(if row || state.focus { 1. } else { 0.55 });
                    let at = mid(18);
                    s.group(pose, at, |s| icon(s, "smileyAdd", at.x, at.y, 18, ink));
                }
                (Part::Grip(_), _) => icon(s, "grip", mid(16).x, mid(16).y, 16, ink),
                _ => icon(s, "x", mid(16).x, mid(16).y, 16, ink),
            }
            if state.focus {
                kit.ring(s, at, 7);
            }
        }
        let part = Part::Answer(i);
        let Some(at) = paper.rect(part) else { return };
        let hint = answer_name(i);
        let lit = sheet.focus == part;
        let ime = if lit { &self.preedit } else { "" };
        let words = poll_words(part, at);
        let blink = lit && self.caret_lit(s);
        typed(&answer.words, ime).paint(s, words, &hint, lit, blink);
    }
    /// An answer's emoji: the character, or the server's own by its name.
    fn paint_poll_emoji(&self, s: &mut Surface, emoji: &str, r: Rect) {
        if custom_code(emoji).is_some() && images::draw_emoji(s, &self.images.emoji, emoji, r) {
            return;
        }
        let face = Face::new(16, 400);
        let x = r.x + (r.width as i32 - face.width(emoji) as i32) / 2;
        face.draw(s, x, face.line(r.y, r.height), emoji, INK);
    }
    fn paint_poll_grid(&self, s: &mut Surface, paper: &Paper<Part>) {
        let (Some(g), Some(sheet)) = (self.poll_grid(paper), self.poll_sheet()) else {
            return;
        };
        let tones = &self.appearance.tones;
        s.shadow(g.card, 12, 4, 14, tones.elev_pop);
        s.rounded(g.card, 12, tones.surface_pop);
        s.border(g.card, 12, 1, tones.line_subtle);
        if let Some(r) = g.none {
            let hot = self.pointer.is_some_and(|(x, y)| r.contains(x, y));
            if hot {
                s.with_clip(r, |s| {
                    let ground = Rect::new(r.x, r.y, r.width, r.height + 11);
                    s.rounded(ground, 11, tones.surface_hover);
                });
            }
            let ink = if hot { INK } else { BODY };
            icon(s, "x", r.x + 12, r.y + 10, 14, ink);
            let line = NONE_FACE.line(r.y, r.height - 1);
            NONE_FACE.draw(s, r.x + 32, line, web!("composer.poll.noEmoji"), ink);
            let end = Rect::new(r.x, r.y + r.height as i32 - 1, r.width, 1);
            s.border_end(end, tones.line_subtle);
            if self.keyed(sheet.picker.away()) {
                let ring = Rect::new(r.x + 3, r.y + 3, r.width - 6, r.height - 7);
                s.border(ring, 8, 2, tones.accent_quiet);
            }
        }
        // The grid's own shadow ends at the lines around it.
        let place = self.emoji_place(g.grid, false);
        s.with_clip(g.card, |s| {
            let ink = self.emoji_ink(s);
            sheet.picker.draw(s, place, &ink, &self.images.emoji);
        });
    }
}

/// Where a field's words are in its rectangle: the question's box is its
/// own, an answer's field has none.
fn poll_words(part: Part, r: Rect) -> Rect {
    match part {
        Part::Question => inside(r, 15, 15),
        _ => Rect::new(r.x + 6, r.y, r.width.saturating_sub(12), r.height),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::chat_ops::polls::Written;

    fn scene(w: u32, h: u32) -> ChatScene {
        let mut c = ChatScene::connected(w, h, "S".into(), "Me".into(), vec!["ogólny".into()]);
        c.open_poll("");
        c
    }
    fn sheet(c: &ChatScene) -> &PollSheet {
        c.poll_sheet().unwrap()
    }
    fn write(c: &mut ChatScene, text: &str) {
        c.event(Event::Text(text.into()), 0);
    }
    fn key(c: &mut ChatScene, key: Key) {
        c.event(Event::Key(key), 0);
    }
    fn tab(c: &mut ChatScene) -> Part {
        c.event(Event::Tab { reverse: false }, 0);
        sheet(c).focus
    }
    fn to(c: &mut ChatScene, part: Part) {
        let r = c.poll_paper().unwrap().rect(part).unwrap();
        let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
        c.event(Event::Move(x, y), 0);
    }
    fn press(c: &mut ChatScene, part: Part) {
        to(c, part);
        c.event(Event::Down, 0);
        c.event(Event::Up, 0);
    }
    fn words(c: &ChatScene) -> Vec<&str> {
        let answers = sheet(c).answers.iter();
        answers.map(|a| a.words.body.as_str()).collect()
    }
    fn filled(w: u32, h: u32, answers: &[&str]) -> ChatScene {
        let mut c = scene(w, h);
        write(&mut c, "Kiedy?");
        for text in answers {
            key(&mut c, Key::Enter);
            write(&mut c, text);
        }
        c
    }

    #[test]
    fn a_second_press_takes_a_word_and_goes_on_by_words() {
        let mut c = filled(1280, 900, &["raz dwa trzy"]);
        let r = c.poll_paper().unwrap().rect(Part::Answer(0)).unwrap();
        let r = poll_words(Part::Answer(0), r);
        let to = |s| Event::Move(r.x + TEXT.width(s) as i32, r.y + 9);
        for e in [to("raz d"), Event::Down, Event::Up, Event::Down] {
            c.event(e, 0);
        }
        assert_eq!(sheet(&c).answers[0].words.selection(), 4..7);
        for e in [to("ra"), Event::Up, to("raz dwa tr")] {
            c.event(e, 0);
        }
        assert_eq!(sheet(&c).answers[0].words.selection(), 0..7);
    }
    #[test]
    fn a_poll_is_written_from_the_keyboard_and_sent() {
        let mut c = scene(1280, 900);
        assert_eq!(sheet(&c).place, "Na kanale #ogólny");
        assert_eq!(sheet(&c).focus, Part::Question);
        c.event(Event::Text("Kiedy\ngramy?".into()), 0);
        // Nothing goes out before there are two answers.
        c.choose(0);
        assert!(c.take_action().is_none());
        for text in ["Dziś", "Jutro"] {
            key(&mut c, Key::Enter);
            write(&mut c, text);
        }
        key(&mut c, Key::Enter);
        assert_eq!(sheet(&c).focus, Part::Answer(2));
        assert!(c.poll_order(&c.poll_paper().unwrap()).contains(&Part::Send));
        // Through what the row has, and on to the time.
        let row = [Part::Grip(2), Part::Remove(2), Part::Add, Part::Duration];
        assert_eq!(row.map(|_| tab(&mut c)), row);
        key(&mut c, Key::Enter);
        key(&mut c, Key::Down);
        key(&mut c, Key::Enter);
        assert_eq!(tab(&mut c), Part::Multiple);
        write(&mut c, " ");
        assert_eq!(tab(&mut c), Part::Cancel);
        assert_eq!(tab(&mut c), Part::Send);
        key(&mut c, Key::Enter);
        let Some(Action::Chat(0, op)) = c.take_action() else {
            panic!("the poll goes out")
        };
        let Op::Poll {
            question,
            answers,
            multiple,
            duration,
            ..
        } = op
        else {
            panic!("a poll")
        };
        let written = |text: &str| Written {
            text: text.into(),
            emoji: None,
        };
        assert_eq!(question, "Kiedy gramy?");
        assert_eq!(answers, [written("Dziś"), written("Jutro")]);
        assert!(multiple && duration == "3d");
        c.chat_result(0, ResultView::Done);
        assert!(!c.tools.is_open());
    }
    #[test]
    fn answers_move_and_go() {
        let mut c = filled(1280, 900, &["A", "B", "C"]);
        // Carried by its grip over the others.
        to(&mut c, Part::Grip(2));
        c.event(Event::Down, 0);
        to(&mut c, Part::Answer(1));
        assert_eq!(words(&c), ["A", "C", "B"]);
        to(&mut c, Part::Answer(0));
        assert_eq!(words(&c), ["C", "A", "B"]);
        assert_eq!(c.cursor(), Cursor::Grabbing);
        c.event(Event::Up, 0);
        to(&mut c, Part::Answer(2));
        assert_eq!(words(&c), ["C", "A", "B"], "it was put down");
        assert_eq!(c.cursor(), Cursor::Text);
        // By the arrows, and no further than the end.
        assert_eq!(sheet(&c).focus, Part::Grip(0));
        for _ in 0..3 {
            key(&mut c, Key::Down);
        }
        assert_eq!(words(&c), ["A", "B", "C"]);
        // The keyboard goes to the one that takes its place.
        press(&mut c, Part::Remove(1));
        assert_eq!(
            (words(&c), sheet(&c).focus),
            (vec!["A", "C"], Part::Answer(1))
        );
        let two = c.poll_paper().unwrap();
        assert!(two.rect(Part::Remove(0)).is_none(), "two stay");
        for _ in 0..12 {
            press(&mut c, Part::Add);
            if c.poll_paper().unwrap().rect(Part::Add).is_none() {
                break;
            }
        }
        assert_eq!(words(&c).len(), 10);
    }
    #[test]
    fn a_field_keeps_its_limit_and_a_press_puts_the_caret() {
        let mut c = scene(1280, 900);
        write(&mut c, &"ż".repeat(400));
        assert_eq!(units(&sheet(&c).question.body), QUESTION);
        press(&mut c, Part::Answer(0));
        write(&mut c, &"a".repeat(80));
        assert_eq!(words(&c)[0].len(), ANSWER);
        key(&mut c, Key::SelectAll);
        key(&mut c, Key::Copy);
        assert!(matches!(c.take_action(), Some(Action::Copy(t)) if t.len() == ANSWER));
        write(&mut c, "Tak");
        let r = c.poll_paper().unwrap().rect(Part::Answer(0)).unwrap();
        c.event(Event::Move(r.x + 7, r.y + 10), 0);
        c.event(Event::Down, 0);
        c.event(Event::Up, 0);
        write(&mut c, "A ");
        assert_eq!(words(&c)[0], "A Tak");
        // An input method's words show before they are settled.
        c.event(Event::Preedit("ni".into()), 0);
        assert!(c.ime_position().is_some());
        key(&mut c, Key::Backspace);
        assert_eq!(words(&c)[0], "A Tak");
    }
    #[test]
    fn the_letter_that_talks_goes_into_the_poll() {
        let mut c = scene(1280, 900);
        // The window asks whether something is typed before it takes a key.
        assert!(c.typing() && c.ime_position().is_some());
        write(&mut c, "v");
        assert_eq!(sheet(&c).question.body, "v");
        key(&mut c, Key::Enter);
        write(&mut c, "v");
        assert_eq!(words(&c)[0], "v");
        // A button has no words, nor has the message field under the sheet.
        c.focus.focused = Some(Control::Input);
        while matches!(tab(&mut c), Part::Question | Part::Answer(_)) {}
        assert!(!c.typing() && c.ime_position().is_none());
    }
    #[test]
    fn an_answer_takes_an_emoji_and_lets_go_of_it() {
        // The grid has room under its button.
        let mut c = filled(1280, 1200, &["A", "B"]);
        press(&mut c, Part::Emoji(1));
        assert!(matches!(
            c.take_action(),
            Some(Action::Social(stellarr_client::social::Op::Emoji))
        ));
        assert!(c.channel_emoji(&[":fala:".into()]));
        key(&mut c, Key::Enter);
        assert_eq!(sheet(&c).answers[1].emoji.as_deref(), Some(":fala:"));
        assert!(sheet(&c).picking.is_none() && c.tools.is_open());
        assert_eq!(c.recent_emoji().first().map(String::as_str), Some(":fala:"));
        // Its button closes the grid it opened, and Escape only the grid.
        press(&mut c, Part::Emoji(1));
        assert!(sheet(&c).picker.is_open());
        press(&mut c, Part::Emoji(1));
        assert!(!sheet(&c).picker.is_open());
        press(&mut c, Part::Emoji(1));
        key(&mut c, Key::Escape);
        assert!(!sheet(&c).picker.is_open() && c.tools.is_open());
        press(&mut c, Part::Emoji(1));
        let none = c.poll_grid(&c.poll_paper().unwrap()).unwrap().none.unwrap();
        c.event(Event::Move(none.x + 40, none.y + 10), 0);
        c.event(Event::Down, 0);
        c.event(Event::Up, 0);
        assert_eq!(sheet(&c).answers[1].emoji, None);
        assert!(!sheet(&c).picker.is_open());
        // A reader has the grid by what it is for, and takes one from it.
        press(&mut c, Part::Emoji(1));
        let tree = crate::accessibility::Snapshot::new(1., None, Some(&c)).items;
        let name = tree[0].node.label();
        assert_eq!(name, Some(web!("composer.poll.answerEmoji")));
        let option = accesskit::Role::ListBoxOption;
        let one = tree.iter().rfind(|i| i.node.role() == option).unwrap();
        assert!(one.focus(None, Some(&mut c)));
        key(&mut c, Key::Enter);
        assert!(sheet(&c).answers[1].emoji.is_some() && !sheet(&c).picker.is_open());
        // "Bez emoji" stands before the search for the keyboard as well.
        press(&mut c, Part::Emoji(1));
        let held = |c: &ChatScene| {
            let tree = crate::accessibility::Snapshot::new(1., None, Some(c)).items;
            let mut held = tree.into_iter().filter(|i| i.focused);
            let one = held.next().and_then(|i| i.node.label().map(str::to_owned));
            one.filter(|_| held.next().is_none())
        };
        c.event(Event::Tab { reverse: true }, 0);
        assert_eq!(held(&c).as_deref(), Some(web!("composer.poll.noEmoji")));
        c.event(Event::Tab { reverse: false }, 0);
        assert_eq!(held(&c).as_deref(), Some(web!("emoji.search")));
        c.event(Event::Tab { reverse: true }, 0);
        key(&mut c, Key::Enter);
        assert!(sheet(&c).answers[1].emoji.is_none() && !sheet(&c).picker.is_open());
    }
    #[test]
    fn a_refusal_stands_under_its_field_until_it_changes() {
        let mut c = filled(1280, 900, &["", "A", "B"]);
        c.choose(0);
        c.take_action();
        let nonce = c.tools.nonce.clone();
        let names = ["poll.answers[1]", "poll.question"].map(String::from);
        c.chat_result(0, ResultView::Refused(names.to_vec()));
        assert!(!c.tools.busy && c.tools.is_open());
        // The second one sent is the third on the sheet.
        let refused: Vec<_> = sheet(&c).answers.iter().map(|a| a.refused).collect();
        assert_eq!(refused, [false, false, true]);
        assert!(sheet(&c).refused.question);
        assert_eq!(c.tools.error, "");
        press(&mut c, Part::Answer(2));
        write(&mut c, "!");
        assert!(!sheet(&c).answers[2].refused && sheet(&c).refused.question);
        assert_ne!(c.tools.nonce, nonce, "another poll now");
        // Anything else is said over the buttons, in the sheet's words.
        c.choose(0);
        c.chat_result(0, ResultView::Error("Brak połączenia."));
        assert_eq!(c.tools.error, web!("composer.poll.problem.other"));
    }
    #[test]
    fn it_closes_beside_the_card_and_on_a_phone_stands_on_its_foot() {
        let mut c = filled(1280, 900, &["A"]);
        c.event(Event::Move(10, 10), 0);
        c.event(Event::Down, 0);
        to(&mut c, Part::Question);
        c.event(Event::Up, 0);
        assert!(c.tools.is_open(), "a press has to end where it began");
        c.event(Event::Move(10, 10), 0);
        c.event(Event::Down, 0);
        c.event(Event::Up, 0);
        assert!(!c.tools.is_open());

        let mut c = filled(390, 700, &["A", "B", "C", "D", "E", "F"]);
        c.pointer_coarse(true);
        let paper = c.poll_paper().unwrap();
        assert_eq!((paper.card.x, paper.card.width), (0, 390));
        assert_eq!(paper.card.y + paper.card.height as i32, 700);
        assert!(paper.limit > 0);
        assert!(paper.rect(Part::Grip(0)).is_none());
        assert_eq!(paper.rect(Part::Remove(0)).unwrap().width, 44);
        // The keyboard takes the sheet along.
        c.go_to_poll(Part::Send);
        let paper = c.poll_paper().unwrap();
        let send = paper.rect(Part::Send).unwrap();
        assert!(paper.view.contains(send.x, send.y + 35));
        for (w, h) in [(1280, 900), (420, 800), (290, 400)] {
            c.resize(w, h);
            assert!(c.draw_poll_sheet(&mut Surface::new(w, h)));
        }
    }

    #[test]
    fn a_reader_writes_a_poll_field_by_field() {
        use crate::accessibility::{Item, Snapshot};
        use accesskit::{Invalid, Toggled};
        crate::language::sign_in(crate::language::Locale::Pl);
        let mut c = filled(1280, 900, &["Dziś"]);
        let read = |c: &ChatScene| Snapshot::new(1., None, Some(c)).items;
        let find = |c: &ChatScene, name: &str| {
            let named = |i: &Item| i.node.label() == Some(name);
            read(c).into_iter().find(named).expect(name)
        };
        let press = |c: &mut ChatScene, name: &str| {
            assert!(find(c, name).focus(None, Some(c)), "{name}");
            key(c, Key::Enter);
        };
        assert_eq!(read(&c)[0].node.label(), Some("Nowa ankieta"));
        let first = find(&c, "Odpowiedź 1");
        assert!(first.focused && first.node.value() == Some("Dziś"));
        // One answer is not enough, and a reader cannot go to the button.
        let send = find(&c, web!("composer.poll.send"));
        assert!(send.node.is_disabled() && !send.focus(None, Some(&mut c)));
        // Every answer has its buttons, also away from the pointer.
        let moves = web!("composer.poll.moveAnswer");
        let moves = |i: &&Item| i.node.label() == Some(moves);
        assert_eq!(read(&c).iter().filter(moves).count(), 2);
        press(&mut c, web!("composer.poll.addAnswer"));
        assert!(find(&c, "Odpowiedź 3").focused);
        write(&mut c, "Jutro");
        let several = web!("composer.poll.multiple");
        press(&mut c, several);
        assert_eq!(find(&c, several).node.toggled(), Some(Toggled::True));
        // The open list says the row the arrows are on, and goes with the
        // keyboard.
        let time = web!("composer.poll.duration");
        press(&mut c, time);
        key(&mut c, Key::Down);
        let list = find(&c, time).node;
        assert_eq!(
            (list.value(), list.is_expanded()),
            (Some("3 dni"), Some(true))
        );
        press(&mut c, web!("composer.poll.send"));
        assert!(!sheet(&c).list.is_open());
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Poll { .. }))
        ));
        // What the server would not take stands on its answer: the second
        // one that was sent.
        c.tools.refused(&["poll.answers[1]".into()]);
        let tree = read(&c);
        let third = tree
            .iter()
            .position(|i| i.node.label() == Some("Odpowiedź 3"));
        let third = third.unwrap();
        assert_eq!(tree[third].node.invalid(), Some(Invalid::True));
        let why = web!("composer.poll.problem.answer");
        assert_eq!(tree[third + 1].node.value(), Some(why));
    }
}
