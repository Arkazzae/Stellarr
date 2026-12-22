//! A chosen command in the field in place of the draft: its name, then one
//! chip for each thing it is told, the web's `CommandArgs`. Tab and
//! Shift+Tab move between the chips. A person is picked from the list "@"
//! opens; typing over a picked person lets go of them.
use super::bot_name::BotName;
use super::commands::{Base, Flow, Hint, SLIDE, wide};
use super::offer::Offer;
use super::registry::{Entry, What};
use super::*;
use crate::accessibility::typed::Wrap;
use crate::composer::{self, Go, Look, Site};
use crate::editor::Under;
use std::borrow::Cow;
use stellarr_ui::icons::{draw as icon, list_arrow};
use stellarr_ui::text::{LineBox, centred, in_input};

/// `.commandName`, and the words of `.arg i`.
const NAME: Face = Face::new(15, 550);
const LABEL: Face = Face::new(13, 400);
/// `.args`: 6 px between what is in it.
const GAP: i32 = 6;
/// `.argumentHint`.
const HINT: u32 = 360;

/// What a press in the box reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// The name of the bot the command is of.
    Bot,
    Chip(usize),
    Cancel,
    Run,
}

#[derive(Default)]
struct Field {
    words: Draft,
    /// The person picked, whose name the words are.
    person: Option<String>,
}

pub(super) struct Active {
    pub entry: Entry,
    /// Typed after a slash, not chosen from the plus: going back leaves
    /// "/name" in the field to edit.
    typed: bool,
    base: Base,
    /// The composer it stands in.
    desk: Desk,
    fields: Vec<Field>,
    pub current: usize,
    /// The argument and the words the list of people last answered, and
    /// whether Escape put it away for them.
    seen: Option<(usize, String)>,
    dismissed: bool,
    pressed: Option<Part>,
    /// The press is on the words of an argument, and a drag selects them.
    pulls: bool,
    /// The button with the keys, which the next Enter presses: one a reader
    /// moved to, or the bot's name Shift+Tab went back to.
    pub held: Option<Part>,
    /// The words a true-or-false argument offers.
    pub offer: Offer,
}

/// What the row depends on besides its width.
#[derive(Clone, Copy)]
struct Fit {
    /// The row's, as with a draft.
    row: composer::Fit,
    /// One line that scrolls, under 768 px.
    narrow: bool,
}
impl Fit {
    fn chip(self) -> i32 {
        if self.row.coarse { 36 } else { 28 }
    }
    fn face(self) -> Face {
        Face::new(if self.row.coarse { 16 } else { 13 }, 400)
    }
}

struct Laid {
    /// The room for the name and the chips.
    view: Rect,
    name: (i32, i32),
    bot: Option<BotName>,
    /// Each chip with the words' part of it.
    chips: Vec<(Rect, Rect)>,
    cancel: Rect,
    run: Rect,
}

/// What stands after a command's name: its left edge and its width in 64ths
/// of a pixel, and its line.
type Spread = (i32, i32, i32);

/// The row of a command's box in `frame`: the plus, the arguments, the
/// cross and send. The cross is as large as send, small for a mouse at any
/// width, where a draft's round buttons grow under 768 px.
fn command_row(frame: Rect, fit: composer::Fit) -> composer::Strip {
    let mut row = composer::row(frame, 1, fit, true, 1, true);
    let size = row.send.width;
    if let Some(cross) = row.actions.first_mut() {
        let less = cross.width - size;
        let (x, y) = (cross.x + less as i32, cross.y + less as i32 / 2);
        *cross = Rect::new(x, y, size, size);
        row.text.width += less;
    }
    row
}

/// What a field of one line keeps of `text`.
pub(super) fn one_line(text: &str) -> String {
    let text = text.replace('\t', " ");
    text.chars().filter(|c| !c.is_control()).collect()
}

/// One line of words being typed, with the composition in its place.
pub(crate) struct Typed<'a> {
    pub draft: &'a Draft,
    pub ime: &'a str,
    pub face: Face,
}
impl<'a> Typed<'a> {
    fn text(&self) -> Cow<'_, str> {
        if self.ime.is_empty() {
            return Cow::Borrowed(&self.draft.body);
        }
        let mut text = self.draft.body.clone();
        text.insert_str(self.draft.caret, self.ime);
        Cow::Owned(text)
    }
    fn caret(&self) -> i32 {
        let at = self.draft.caret + self.ime.len();
        self.face.caret_x(&self.text(), at) as i32
    }
    /// How far the words move left in `r` to keep the caret in it. A field
    /// as wide as its words has no room after them, and they stay: the caret
    /// is on the last letter's edge then, as in the browser.
    fn shift(&self, r: Rect) -> i32 {
        let (caret, width) = (self.caret(), r.width as i32);
        if caret <= width + 1 {
            0
        } else {
            caret + 2 - width
        }
    }
    /// The caret's own pixel, from the left of `r`. In a field as wide as its
    /// words it takes the last whole one of them.
    pub(super) fn stands(&self, r: Rect) -> i32 {
        let (text, room) = (self.text(), r.width as i32);
        let at = self.draft.caret + self.ime.len();
        let words = (self.face.run_advance(&text) / 64) as i32;
        let end = if room <= words + 1 {
            room.min(words)
        } else {
            room
        };
        (self.face.caret_left(&text, at) as i32 - self.shift(r)).min(end - 1)
    }
    /// The place in the words under `x`.
    pub fn at(&self, r: Rect, x: i32) -> usize {
        let x = (x - r.x + self.shift(r)).max(0) as u32;
        self.face.caret_at(&self.draft.body, x)
    }
    /// What of the words is under `x`.
    pub fn under(&self, r: Rect, x: i32) -> Under<'a> {
        let (at, body) = (self.at(r, x), &self.draft.body);
        let past = self.face.caret_x(body, at) as i32 > x - r.x + self.shift(r);
        Under::new(body, 0, at, past).held(self.draft.held())
    }
    /// Where an input method puts its window.
    pub fn place(&self, r: Rect) -> (i32, i32) {
        (r.x + self.caret() - self.shift(r), r.y + r.height as i32)
    }
    /// `lit` says whether the caret shows while it blinks.
    pub fn paint(&self, s: &mut Surface, r: Rect, hint: &str, focused: bool, lit: bool) {
        let (face, text) = (self.face, self.text());
        let y = r.y + in_input(face.size(), r.height);
        let high = face.size() + 4;
        let x = r.x - if focused { self.shift(r) } else { 0 };
        let offset = |at: usize| face.caret_x(&text, at) as i32;
        s.with_clip(r, |s| {
            let marked = self.draft.selection();
            if focused && self.ime.is_empty() && !marked.is_empty() {
                let (from, to) = (offset(marked.start), offset(marked.end));
                s.fill(Rect::new(x + from, y, (to - from) as u32, high), BRAND);
            }
            if text.is_empty() {
                face.draw(s, x, y, hint, DIM);
            } else {
                face.draw(s, x, y, &text, INK);
            }
            if !focused {
                return;
            }
            let caret = self.caret();
            if !self.ime.is_empty() {
                let from = offset(self.draft.caret);
                let line = Rect::new(x + from, y + high as i32 - 1, (caret - from) as u32, 1);
                s.fill(line, LILAC);
            }
            if lit && marked.is_empty() {
                // As tall as the letters reach up and down, 1.26 em.
                let tall = (126 * face.size() + 50) / 100;
                s.fill(Rect::new(r.x + self.stands(r), y, 1, tall), INK);
            }
        });
    }
}

impl Active {
    /// The draft the command found.
    pub fn into_base(self) -> Base {
        self.base
    }
    /// What is typed in the argument with the keys. A bot's command may
    /// have none.
    pub fn words(&self) -> &str {
        let field = self.fields.get(self.current);
        field.map_or("", |field| &field.words.body)
    }
    /// What is typed in each argument.
    pub fn values(&self) -> Vec<String> {
        let words = self.fields.iter().map(|field| &field.words.body);
        words.cloned().collect()
    }
    fn typed<'a>(&'a self, i: usize, ime: &'a str, face: Face) -> Typed<'a> {
        Typed {
            draft: &self.fields[i].words,
            ime: if i == self.current { ime } else { "" },
            face,
        }
    }
    fn placeholder(&self, i: usize) -> &'static str {
        if self.entry.args[i].optional {
            web!("composer.commands.optional")
        } else {
            ""
        }
    }
    /// What the list of people answers, while the argument asks for one and
    /// has none: the whole of what is typed, with or without the "@".
    pub fn asked(&self) -> Option<String> {
        let arg = self.entry.args.get(self.current)?;
        if !arg.person || self.fields[self.current].person.is_some() || self.dismissed {
            return None;
        }
        let words = self.words().trim();
        Some(words.strip_prefix('@').unwrap_or(words).to_lowercase())
    }
    /// Escape on the list of people. False on an empty argument, whose list
    /// opened by itself.
    pub fn dismiss(&mut self) -> bool {
        self.dismissed = !self.words().is_empty();
        self.dismissed
    }
    fn problem(&self) -> Option<&'static str> {
        let there = self.current < self.fields.len();
        there.then(|| self.entry.problem(self.current, self.words()))?
    }
    /// Everything it needs is there, and all of it can be used.
    fn ready(&self) -> bool {
        let mut args = self.entry.args.iter().zip(&self.fields).enumerate();
        args.all(|(i, (arg, field))| {
            let given = if arg.person {
                field.person.is_some()
            } else {
                !field.words.body.trim().is_empty()
            };
            (arg.optional || given) && self.entry.problem(i, &field.words.body).is_none()
        })
    }
    /// In 64ths of a pixel.
    fn label(&self, i: usize) -> i32 {
        wide(LABEL, &self.entry.args[i].label) + 15 * 64
    }
    /// What a browser's arrow takes from the words of argument `i`, in 64ths
    /// of a pixel: its box is 1.34 em. An empty one's placeholder goes under.
    fn arrow(&self, i: usize, ime: &str, face: Face) -> i32 {
        if !self.entry.boolean(i) || self.typed(i, ime, face).text().is_empty() {
            return 0;
        }
        (134 * 64 * face.size() as i32 + 50) / 100
    }
    /// The bot's name and each chip in `space` pixels, after the command's
    /// name, and the number of lines.
    fn flow(&self, space: i32, fit: Fit, ime: &str) -> (Option<Spread>, Vec<Spread>, i32) {
        let (face, gap, space) = (fit.face(), GAP * 64, space * 64);
        let least = 4 * wide(face, "0");
        let pad = if fit.narrow { 4 * 64 } else { 0 };
        let mut x = pad + wide(NAME, &format!("/{}", self.entry.name)) + gap;
        let mut line = 0;
        let mut put = |wide: i32| {
            if !fit.narrow && x + wide > space {
                (x, line) = (0, line + 1);
            }
            let at = (x, line, wide);
            x += wide + gap;
            at
        };
        let bot = BotName::words(&self.entry, (space / 64) as u32);
        let bot = bot.map(|words| put(BotName::wide(&words)));
        let mut chips = Vec::with_capacity(self.fields.len());
        for i in 0..self.fields.len() {
            let typed = self.typed(i, ime, face);
            let text = typed.text();
            let shown = if text.is_empty() {
                self.placeholder(i)
            } else {
                &text
            };
            let words = wide(face, shown) + self.arrow(i, ime, face) + 16 * 64;
            let words = words.max(least);
            chips.push(put((2 * 64 + self.label(i) + words).min(space - 2 * pad)));
        }
        let last = chips.last().or(bot.as_ref());
        let lines = last.map_or(1, |(_, line, _)| line + 1);
        (bot, chips, lines)
    }
    fn lay(&self, frame: Rect, fit: Fit, ime: &str) -> Laid {
        let strip = command_row(frame, fit.row);
        let view = Rect::new(
            strip.text.x,
            frame.y + 1,
            strip.text.width,
            frame.height.saturating_sub(2),
        );
        let space = view.width as i32;
        let (bot, chips, lines) = self.flow(space, fit, ime);
        let high = fit.chip();
        let top = frame.y + (frame.height as i32 - lines * (high + GAP) + GAP) / 2;
        let px = |v: i32| (v + 32).div_euclid(64);
        // The line scrolls so that what has the keys is whole.
        let with_keys = match self.held {
            Some(Part::Bot) => bot.as_ref(),
            _ => chips.get(self.current),
        };
        let scroll = match with_keys {
            Some(&(x, _, wide)) if fit.narrow => {
                px(x + wide + 4 * 64 - space * 64).max(0).min(px(x) - 4)
            }
            _ => 0,
        };
        let pad = if fit.narrow { 4 } else { 0 };
        let left = |x: i32| 64 * (view.x - scroll) + x;
        let chip = |(i, (x, line, wide)): (usize, Spread)| {
            let x = left(x);
            let (from, end) = (px(x), px(x + wide));
            let words = px(x + self.label(i) + 8 * 64);
            let past = px(x + wide - 10 * 64 - self.arrow(i, ime, fit.face()));
            let y = top + line * (high + GAP);
            (
                Rect::new(from, y, (end - from) as u32, high as u32),
                Rect::new(words, y + 1, (past - words).max(0) as u32, high as u32 - 2),
            )
        };
        // It stands at the top of its line, which without a chip is as tall
        // as the command's name.
        let slack = if chips.is_empty() { (high - 24) / 2 } else { 0 };
        let bot = BotName::words(&self.entry, view.width)
            .zip(bot)
            .map(|(words, (x, line, _))| {
                let y = top + slack + line * (high + GAP);
                BotName::at(words, left(x), 100 * y)
            });
        Laid {
            view,
            name: (view.x + pad - scroll, top + centred(15, high as u32)),
            bot,
            chips: chips.into_iter().enumerate().map(chip).collect(),
            cancel: strip.actions[0],
            run: strip.send,
        }
    }
}

impl ChatScene {
    /// The command in the open field, if one is there.
    pub(super) fn command(&self) -> Option<&Active> {
        let active = self.suggestions.active.as_ref()?;
        (self.on_screen(&active.desk) && !self.wordless()).then_some(active)
    }
    /// A command stands in the open field in place of the draft.
    pub(crate) fn commanding(&self) -> bool {
        self.command().is_some()
    }
    fn argument_fit(&self, window: u32) -> Fit {
        Fit {
            row: self.fit_at(window),
            narrow: window < 768,
        }
    }
    /// The height of the box, `width` wide in a window as wide as `window`,
    /// while a command stands in it.
    pub(crate) fn argument_height(&self, width: u32, window: u32) -> Option<u32> {
        let active = self.command()?;
        let fit = self.argument_fit(window);
        let probe = Rect::new(0, 0, width, 54);
        let space = command_row(probe, fit.row).text.width;
        let (_, _, lines) = active.flow(space as i32, fit, &self.preedit);
        let high = (8 + lines * (fit.chip() + GAP) - GAP) as u32;
        Some(composer::box_height(high, fit.row))
    }
    fn argument_laid(&self, active: &Active) -> Laid {
        let fit = self.argument_fit(self.geometry.w);
        active.lay(self.field_box(), fit, &self.preedit)
    }
    /// Where the argument with the keys is typed in its chip.
    pub(super) fn argument_field(&self, active: &Active) -> Option<Rect> {
        let laid = self.argument_laid(active);
        let &(chip, words) = laid.chips.get(active.current)?;
        let (left, right) = (words.x - 7, chip.x + chip.width as i32);
        let wide = (right - left).max(0) as u32;
        Some(Rect::new(left, chip.y, wide, chip.height))
    }
    pub(super) fn argument_part(&self, (x, y): (i32, i32)) -> Option<Part> {
        let active = self.command()?;
        let laid = self.argument_laid(active);
        if laid.cancel.contains(x, y) {
            return Some(Part::Cancel);
        }
        if laid.run.contains(x, y) {
            return self.runs(active).then_some(Part::Run);
        }
        if !laid.view.contains(x, y) {
            return None;
        }
        if laid.bot.is_some_and(|name| name.rect().contains(x, y)) {
            return Some(Part::Bot);
        }
        let mut chips = laid.chips.iter();
        chips.position(|(r, _)| r.contains(x, y)).map(Part::Chip)
    }
    /// The command in the field and where its bot's name is, with no size
    /// while that is scrolled out of sight.
    pub(super) fn argument_bot(&self) -> Option<(&Entry, Rect)> {
        let active = self.command()?;
        let laid = self.argument_laid(active);
        let view = laid.view;
        let at = laid.bot?.rect().intersection(view);
        Some((&active.entry, at.unwrap_or(Rect::new(view.x, view.y, 0, 0))))
    }
    /// It can be run: everything is there, and no command is on its way.
    fn runs(&self, active: &Active) -> bool {
        active.ready() && self.suggestions.out.is_none()
    }
    /// Puts back a command as it was typed, with the draft it finds.
    pub(super) fn begin_with(&mut self, entry: Entry, base: Base, values: &[String]) {
        self.begin(entry, base, true);
        let Some(active) = &mut self.suggestions.active else {
            return;
        };
        for (field, value) in active.fields.iter_mut().zip(values) {
            field.words = Draft::kept(value);
        }
        self.follow_argument();
        self.refit();
    }
    /// The command's two buttons and what they do.
    pub(crate) fn argument_titles(&self) -> Vec<(Rect, &'static str)> {
        let Some(active) = self.command() else {
            return Vec::new();
        };
        let laid = self.argument_laid(active);
        vec![
            (laid.cancel, web!("composer.commands.cancel")),
            (laid.run, web!("composer.commands.run")),
        ]
    }
    /// Puts the command in the field to be given its arguments; `base` is
    /// the draft it leaves.
    pub(super) fn begin(&mut self, entry: Entry, base: Base, typed: bool) {
        let Some(desk) = self.open_desk() else {
            return;
        };
        // What was refused before is done with.
        if let Desk::Room(Place { room, thread: None }) = desk {
            self.refuse(room, "");
        }
        self.write_draft(&base);
        let fields = entry.args.iter().map(|_| Field::default()).collect();
        self.suggestions.active = Some(Active {
            entry,
            typed,
            base,
            desk,
            fields,
            current: 0,
            seen: None,
            dismissed: false,
            pressed: None,
            pulls: false,
            held: None,
            offer: Offer::default(),
        });
        self.enter_keys();
        self.follow_argument();
        self.refit();
    }
    /// Out of the command and back to writing. With `keep`, one typed after
    /// a slash stays as text; else the draft is as the command found it.
    fn leave_command(&mut self, keep: bool) {
        let Some(active) = self.suggestions.active.take() else {
            return;
        };
        let mut base = self.as_held(active.base);
        if keep && active.typed {
            let mut text = format!("/{}", active.entry.name);
            base.caret = text.len();
            if !base.text.is_empty() {
                text = text + " " + &base.text;
            }
            base.text = text;
        }
        self.write_draft(&base);
    }
    /// Neither a command nor the sheet goes along to another field, and a
    /// command not into code. The draft it found is already in its field.
    pub(super) fn drop_command_elsewhere(&mut self) {
        if self.suggestions.sheet.is_some() && self.command_sheet().is_none() {
            self.suggestions.sheet = None;
        }
        if self.suggestions.active.is_some() && !self.commanding() {
            self.suggestions.active = None;
            self.suggestions.people = People::default();
        }
    }
    /// Looks for the person being typed once the words or the argument with
    /// the keys have changed.
    pub(super) fn follow_argument(&mut self) {
        let p = &mut self.suggestions;
        let Some(active) = &mut p.active else {
            return;
        };
        let same = |(i, words): &(usize, String)| *i == active.current && words == active.words();
        if active.seen.as_ref().is_some_and(same) {
            return;
        }
        active.seen = Some((active.current, active.words().to_owned()));
        active.dismissed = false;
        p.people = People::default();
        p.find_people(&self.shell.me_id);
    }
    /// The person goes in the argument, and the keys to the next one.
    pub(super) fn pick_person(&mut self, i: usize) {
        let p = &mut self.suggestions;
        let (Some(active), Some(one)) = (&mut p.active, p.people.found.get(i)) else {
            return;
        };
        active.fields[active.current] = Field {
            words: Draft::kept(&one.name),
            person: Some(one.id.clone()),
        };
        self.go_to_argument(true);
    }
    fn go_to_argument(&mut self, on: bool) {
        let Some(active) = &mut self.suggestions.active else {
            return;
        };
        let to = if on {
            active.current + 1
        } else {
            active.current.saturating_sub(1)
        };
        self.go_to(to);
    }
    /// Gives the keys to argument `i`, or to the last one.
    pub(super) fn go_to(&mut self, i: usize) {
        let Some(active) = &mut self.suggestions.active else {
            return;
        };
        active.current = i.min(active.fields.len().saturating_sub(1));
        active.offer = Offer::default();
        // A picked person closes the list even where the keys stay.
        active.seen = None;
        self.follow_argument();
        self.refit();
    }
    pub(super) fn edit_argument(&mut self, edit: impl FnOnce(&mut Draft, usize) -> Option<String>) {
        let sent = self.suggestions.out.is_some();
        let Some(active) = &mut self.suggestions.active else {
            return;
        };
        let i = active.current;
        let (Some(arg), Some(field)) = (active.entry.args.get(i), active.fields.get_mut(i)) else {
            return;
        };
        let before = field.words.body.clone();
        field.words.remember();
        let copied = edit(&mut field.words, arg.most);
        if field.words.body != before {
            if sent {
                // Read only while the server takes it.
                field.words = Draft::kept(&before);
            } else {
                field.person = None;
                active.offer = Offer::of(!field.words.body.is_empty());
            }
        }
        if let Some(copied) = copied {
            self.action = Some(Action::Copy(copied));
        }
        self.follow_argument();
        self.refit();
    }
    fn run_active(&mut self) {
        let Some(active) = self.command().filter(|active| self.runs(active)) else {
            return;
        };
        // A bot's command stays in the field until the server has taken it.
        if let What::Bot(command) = &active.entry.what {
            let (command, base) = (command.clone(), active.base.clone());
            return self.give_command(&command, &active.values(), base);
        }
        let Some(active) = self.suggestions.active.take() else {
            return;
        };
        let given = |field: Field| field.person.unwrap_or(field.words.body);
        let given: Vec<_> = active.fields.into_iter().map(given).collect();
        let base = self.as_held(active.base);
        self.run_command(&active.entry.what, &given, base);
    }
    pub(super) fn argument_event(&mut self, event: &Event, now: u64) -> bool {
        let frame = self.field_box();
        let plus = self.plus_rect();
        let covers = |x: i32, y: i32| frame.contains(x, y) && !plus.contains(x, y);
        let over = self.list_pointer().filter(|&(x, y)| covers(x, y));
        match event {
            Event::Move(x, y) if covers(*x, *y) && self.focus.pressed.is_none() => {
                if self.pointer.is_none_or(|(x, y)| !covers(x, y)) {
                    self.leave_below(now);
                }
                self.pointer = Some((*x, *y));
                return true;
            }
            Event::Down if over.is_some() => {
                let part = over.and_then(|at| self.argument_part(at));
                self.enter_keys();
                self.point_argument(part, over);
                return true;
            }
            Event::Up => {
                let active = self.suggestions.active.as_mut();
                let Some(pressed) = active.and_then(|active| active.pressed.take()) else {
                    return false;
                };
                if over.and_then(|at| self.argument_part(at)) == Some(pressed) {
                    self.press_part(pressed)
                }
                return true;
            }
            Event::Secondary if over.is_some() => return true,
            Event::Key(_) | Event::Extend(_) | Event::Text(_) | Event::Preedit(_) => {}
            Event::Tab { .. } => {}
            _ => return false,
        }
        if !self.field_keys() {
            return false;
        }
        let active = self.suggestions.active.as_mut();
        let held = active.and_then(|active| active.held.take());
        if held == Some(Part::Bot) {
            return self.bot_name_event(event);
        }
        match event {
            Event::Key(Key::Enter | Key::Submit) if held.is_some() => {
                held.into_iter().for_each(|part| self.press_part(part))
            }
            Event::Preedit(text) => {
                self.preedit.clone_from(text);
                self.refit();
            }
            Event::Text(text) => {
                self.preedit.clear();
                self.edit_argument(|words, most| {
                    let units = |text: &str| text.encode_utf16().count();
                    let marked = units(&words.body[words.selection()]);
                    // The field is one line, and takes what fits.
                    let mut room = most
                        .saturating_add(marked)
                        .saturating_sub(units(&words.body));
                    let text = one_line(text);
                    let fits = |c: &char| match room.checked_sub(c.len_utf16()) {
                        Some(left) => {
                            room = left;
                            true
                        }
                        None => false,
                    };
                    let text: String = text.chars().take_while(fits).collect();
                    if !text.is_empty() {
                        words.insert(&text);
                    }
                    None
                });
            }
            Event::Key(Key::Find | Key::PageUp | Key::PageDown) => return false,
            Event::Key(_) | Event::Extend(_) | Event::Tab { .. } if !self.preedit.is_empty() => {}
            // Back from the first field is the bot's name.
            Event::Tab { reverse: true } if self.after_bot_name() => self.hold_bot_name(),
            Event::Tab { reverse } => self.go_to_argument(!reverse),
            Event::Key(Key::Escape) => self.leave_command(true),
            Event::Key(Key::Enter | Key::Submit) => self.run_active(),
            Event::Key(Key::Backspace) => self.erase_argument(),
            Event::Key(
                key @ (Key::SelectAll
                | Key::Copy
                | Key::Cut
                | Key::Undo
                | Key::Redo
                | Key::Delete
                | Key::Left
                | Key::Right
                | Key::Home
                | Key::End
                | Key::Far(_)),
            ) => {
                self.edit_argument(|words, _| words.key_at(Rect::default(), Hand::ONE, *key, false))
            }
            Event::Extend(key) => {
                self.edit_argument(|words, _| words.key_at(Rect::default(), Hand::ONE, *key, true));
            }
            // One line has no way up or down, and no formatting.
            Event::Key(Key::Up | Key::Down | Key::Bold | Key::Italic | Key::Strike | Key::Code) => {
            }
            _ => return false,
        }
        true
    }
    /// The keys are in the first field of a bot's command.
    fn after_bot_name(&self) -> bool {
        self.command().is_some_and(|active| {
            let bot = matches!(active.entry.what, What::Bot(_));
            bot && active.current == 0 && !active.fields.is_empty()
        })
    }
    /// The keys go to the bot's name.
    fn hold_bot_name(&mut self) {
        if let Some(active) = &mut self.suggestions.active {
            active.held = Some(Part::Bot);
        }
    }
    /// The keys while the bot's name has them. Tab leads on to the first
    /// field, and back out of the command's box.
    fn bot_name_event(&mut self, event: &Event) -> bool {
        match event {
            Event::Tab { reverse: true } => return false,
            Event::Tab { .. } => self.go_to(0),
            Event::Key(Key::Escape) => self.leave_command(true),
            Event::Key(Key::Find | Key::PageUp | Key::PageDown) => {
                self.hold_bot_name();
                return false;
            }
            _ => {
                self.hold_bot_name();
                let space = matches!(event, Event::Text(text) if text == " ");
                if space || matches!(event, Event::Key(Key::Enter | Key::Submit)) {
                    self.press_command_bot()
                }
            }
        }
        true
    }
    fn press_part(&mut self, part: Part) {
        match part {
            Part::Bot => self.press_command_bot(),
            Part::Cancel => self.leave_command(false),
            Part::Run => self.run_active(),
            Part::Chip(_) => {}
        }
    }
    /// The command as the web's group: a field for each thing it is told,
    /// then its two buttons. `picked` is the person chosen in the list.
    pub(crate) fn accessible_arguments(&self, tree: &mut Snapshot, picked: Option<usize>) -> bool {
        let Some(active) = self.command() else {
            return false;
        };
        let (laid, keys) = (self.argument_laid(active), self.field_keys());
        let name = format!("/{}", active.entry.name);
        let mut group = Node::new(Role::Group);
        group.set_label(tr_fmt!("Komenda {name}", "Command {name}", "Befehl {name}"));
        tree.plain(Target::Read, self.field_box(), group);
        let outer = tree.enter();
        self.accessible_command_bot(tree, keys && active.held == Some(Part::Bot));
        for (i, arg) in active.entry.args.iter().enumerate() {
            let (view, words) = (laid.view, &active.fields[i].words);
            let out = Rect::new(view.x, view.y, 0, 0);
            let r = laid.chips[i].0.intersection(view).unwrap_or(out);
            let target = Target::Argument(Part::Chip(i));
            let on = keys && active.held.is_none() && i == active.current;
            let node = tree.control(target, r, Role::TextInput, &arg.label, on);
            let problem = active.entry.problem(i, &words.body);
            if problem.is_some() {
                node.set_invalid(accesskit::Invalid::True);
            }
            if words.body.is_empty() && arg.optional {
                node.set_placeholder(active.placeholder(i));
            }
            if i == active.current && picked.is_none() {
                let hint: &str = &arg.hint;
                let hint = problem.map_or(hint.to_owned(), |why| format!("{hint} {why}"));
                node.set_description(hint);
            }
            tree.typed(words, Wrap::One);
            if i == active.current {
                tree.leads(picked);
            }
        }
        let run = web!("composer.commands.run");
        for (part, r, name) in [
            (Part::Cancel, laid.cancel, web!("composer.commands.cancel")),
            (Part::Run, laid.run, run),
        ] {
            let on = keys && active.held == Some(part);
            let node = tree.control(Target::Argument(part), r, Role::Button, name, on);
            if part == Part::Run && !self.runs(active) {
                node.set_disabled();
            }
        }
        tree.leave(outer);
        true
    }
    /// A reader moved to a part of the command.
    pub(crate) fn focus_argument(&mut self, part: Part) -> bool {
        if part == Part::Bot && self.choosing() {
            return self.point_hinted_bot();
        }
        let there = self.command().is_some_and(|active| match part {
            Part::Bot => matches!(active.entry.what, What::Bot(_)),
            Part::Chip(i) => i < active.fields.len(),
            Part::Cancel => true,
            Part::Run => self.runs(active),
        });
        if !there || !self.preedit.is_empty() {
            return false;
        }
        self.enter_keys();
        if let Some(active) = &mut self.suggestions.active {
            active.held = Some(part).filter(|part| !matches!(part, Part::Chip(_)));
            if let Part::Chip(i) = part {
                active.current = i;
                active.offer = Offer::default();
                self.follow_argument();
                self.refit();
            }
        }
        true
    }
    /// Puts the caret of the `i`th argument under the pointer, or selects as
    /// far.
    fn point_argument_words(&mut self, i: usize, x: i32, extend: bool) {
        let Some(active) = self.command() else {
            return;
        };
        let (_, r) = self.argument_laid(active).chips[i];
        let face = self.argument_fit(self.geometry.w).face();
        if let Some(active) = &mut self.suggestions.active {
            let under = active.typed(i, "", face).under(r, x);
            let to = self.clicks.point(&under, extend);
            active.fields[i].words.pick(to);
        }
    }
    /// The press on an argument's words goes on, wherever the pointer is.
    pub(super) fn pull_argument(&mut self, event: &Event) -> bool {
        let pulled = self.command().filter(|active| active.pulls);
        let (Event::Move(x, _), Some(Part::Chip(i))) =
            (event, pulled.and_then(|active| active.pressed))
        else {
            return false;
        };
        self.point_argument_words(i, *x, true);
        self.refit();
        true
    }
    /// A press on a chip gives it the keys, and puts the caret under it.
    fn point_argument(&mut self, part: Option<Part>, at: Option<(i32, i32)>) {
        let Some(active) = self.command() else {
            return;
        };
        let mut chip = None;
        if let (Some(Part::Chip(i)), Some((x, _))) = (part, at) {
            let (_, words) = self.argument_laid(active).chips[i];
            chip = Some((i, (x >= words.x).then_some(x)));
        }
        if let Some((i, Some(x))) = chip {
            self.point_argument_words(i, x, false)
        }
        let Some(active) = &mut self.suggestions.active else {
            return;
        };
        active.pressed = part;
        active.pulls = chip.is_some_and(|(_, x)| x.is_some());
        if let Some((i, _)) = chip {
            self.preedit.clear();
            active.current = i;
            active.offer = Offer::of(true);
            self.follow_argument();
            self.refit();
        }
    }
    /// Backspace: a picked person goes as a whole, and from an empty
    /// argument the keys go back to the one before it or to the draft.
    fn erase_argument(&mut self) {
        let Some(active) = &mut self.suggestions.active else {
            return;
        };
        let mut nothing = Field::default();
        let field = active.fields.get_mut(active.current);
        let field = field.unwrap_or(&mut nothing);
        if field.person.is_some() {
            *field = Field::default();
            self.follow_argument();
            return self.refit();
        }
        if !field.words.body.is_empty() {
            let key = Key::Backspace;
            return self
                .edit_argument(|words, _| words.key_at(Rect::default(), Hand::ONE, key, false));
        }
        if active.current == 0 {
            self.leave_command(true)
        } else {
            self.go_to_argument(false)
        }
    }
    /// Where the words with the keys are, for an input method's window.
    pub(super) fn argument_ime(&self) -> Option<(i32, i32)> {
        let active = self.command().filter(|_| self.field_keys())?;
        let (_, words) = *self.argument_laid(active).chips.get(active.current)?;
        let face = self.argument_fit(self.geometry.w).face();
        Some(
            active
                .typed(active.current, &self.preedit, face)
                .place(words),
        )
    }
    /// The command in the box, whose ground is drawn, beside the plus.
    pub(crate) fn paint_arguments(&self, s: &mut Surface) {
        let Some(active) = self.command() else {
            return;
        };
        let fit = self.argument_fit(self.geometry.w);
        let laid = self.argument_laid(active);
        let hot = self.list_pointer().and_then(|at| self.argument_part(at));
        let keys = self.field_keys();
        s.with_clip(laid.view, |s| {
            let (x, y) = laid.name;
            NAME.draw(s, x, y, &format!("/{}", active.entry.name), LILAC);
            let named = active.held == Some(Part::Bot);
            if let Some(name) = &laid.bot {
                self.paint_command_bot(s, name, keys && named)
            }
            let keys = keys && !named;
            for (i, &(r, words)) in laid.chips.iter().enumerate() {
                let here = i == active.current;
                if here {
                    let ring = Rect::new(r.x - 3, r.y - 3, r.width + 6, r.height + 6);
                    s.border(ring, 9, 3, self.appearance.tones.accent_soft);
                }
                // `--text` at 8 %, and at 6 % more under the label, inside
                // the edge, which shows on the current one only.
                s.rounded(r, 6, self.role_tint(4, 20));
                let inner = super::people::inside(r);
                let label = Rect::new(r.x, r.y, (words.x - 7 - r.x) as u32, r.height);
                s.with_clip(label, |s| s.rounded(inner, 5, self.role_tint(4, 15)));
                if here {
                    s.border(r, 6, 1, BRAND);
                }
                let y = LineBox::centred(13, r.y, r.height);
                LABEL.draw(s, r.x + 10, y, &active.entry.args[i].label, DIM);
                let typed = active.typed(i, &self.preedit, fit.face());
                let lit = here && keys && self.caret_lit(s);
                typed.paint(s, words, active.placeholder(i), here && keys, lit);
                // What offers words has the browser's arrow at its end, while
                // it has the keys or the pointer.
                let shows = here && keys || hot == Some(Part::Chip(i));
                if shows && active.entry.boolean(i) && self.suggestions.out.is_none() {
                    let size = fit.face().size();
                    let x = r.x + r.width as i32 - 10 - size as i32;
                    let y = r.y + (100 * r.height - 66 * size + 100) as i32 / 200;
                    list_arrow(s, x, y, size, INK);
                }
            }
        });
        let (r, on) = (laid.cancel, hot == Some(Part::Cancel));
        if on {
            s.rounded(r, r.width / 2, OVER);
        }
        let inset = (r.width as i32 - 16) / 2;
        let ink = if on { INK } else { DIM };
        icon(s, "x", r.x + inset, r.y + inset, 16, ink);
        let site = match &active.desk {
            Desk::Talk(_) => Site::Private,
            Desk::Room(place) if place.thread.is_some() => Site::Thread,
            Desk::Room(_) => Site::Channel,
        };
        let look = Look {
            site,
            hover: hot == Some(Part::Run),
            ..Look::default()
        };
        let go = if self.runs(active) {
            Go::Ready
        } else {
            Go::Waiting
        };
        self.paint_send(s, laid.run, look, go)
    }
    /// What goes in the argument with the keys, over the box: where the list
    /// of people is not.
    pub(super) fn argument_hint(&self) -> Option<Hint> {
        let active = self.command()?;
        let arg = active.entry.args.get(active.current)?;
        let (over, tones) = (self.field_box(), &self.appearance.tones);
        let wide = HINT.min(over.width.saturating_sub(2));
        let space = wide.saturating_sub(34);
        let mut flow = Flow::default();
        let optional = arg.optional.then_some(web!("composer.commands.optional"));
        flow.syntax(space, &arg.label, optional.into_iter());
        flow.gap(10);
        flow.text(0, space, &arg.hint, Face::new(13, 400), BODY);
        if let Some(problem) = active.problem() {
            flow.gap(10);
            flow.text(0, space, problem, Face::new(12, 400), tones.warn_text);
        }
        let top = 100 * (over.y - 7) - Hint::high(&flow);
        Some(Hint::new(over.x + 1, top.max(400), wide, flow))
    }
    pub(super) fn paint_argument_hint(&self, s: &mut Surface) {
        let Some(hint) = self.argument_hint() else {
            return;
        };
        let pose = s.play("argument.hint", (), &SLIDE);
        s.group(pose, hint.rect, |s| hint.paint(s, self));
    }
}
