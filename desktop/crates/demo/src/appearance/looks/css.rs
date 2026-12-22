//! "Własny motyw CSS", the dialog of the web's `ThemeCssRow.tsx`: the palette
//! as a style sheet to change by hand. Nothing is taken from it until "Zapisz".
use super::write;
use super::*;
use crate::accessibility::typed::Wrap;
use crate::accessibility::{Snapshot, Target as Access};
use crate::controls::{Button, Look, Place, Screen, State, Well};
use crate::dialog::{QUESTION, show};
use crate::editor::Under;
use accesskit::{Live, Node, Role};
use std::ops::Range as Span;
use stellarr_client::chat_ops::appearance::Problem;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, LineBox, mono};

const DOCS: &str = "https://arkazzae.github.io/Stellarr/themes.html#write-a-css-theme";
/// `line-height: 1.55` at 14 px, in hundredths of a pixel.
const LINE: i32 = 2170;
const PAD: (i32, i32) = (15, 12);
/// More than the account keeps, so that too much can be pasted and cut down.
const MOST: usize = 32768;

/// How tall so many lines are, to the nearest pixel.
fn tall_of(lines: usize) -> i32 {
    (LINE * lines as i32 + 50) / 100
}

/// What the keyboard or the pointer is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    Text,
    Docs,
    No,
    Yes,
}
const SPOTS: [Spot; 4] = [Spot::Text, Spot::Docs, Spot::No, Spot::Yes];

pub(super) struct Editor {
    words: Draft,
    /// How far the text is scrolled, in pixels.
    scroll: i32,
    on: Spot,
    /// Where a press began: None beside the card and its controls.
    down: Option<Option<Spot>>,
    problem: Option<String>,
}
struct Card {
    frame: Rect,
    title: i32,
    help: Vec<(i32, &'static str)>,
    label: i32,
    text: Rect,
    docs: Rect,
    problem: Vec<(i32, String)>,
    no: Rect,
    yes: Rect,
}
impl Card {
    fn at(&self, spot: Spot) -> Rect {
        match spot {
            Spot::Text => self.text,
            Spot::Docs => self.docs,
            Spot::No => self.no,
            Spot::Yes => self.yes,
        }
    }
    /// How wide a line may be, and how much of the text shows.
    fn room(&self) -> (u32, i32) {
        (
            self.text.width.saturating_sub(2 * PAD.0 as u32),
            self.text.height as i32 - 2 * PAD.1,
        )
    }
}

impl Editor {
    pub fn new(source: &str) -> Self {
        let mut words = Draft::kept(source);
        words.caret = 0;
        Self {
            words,
            scroll: 0,
            on: Spot::Text,
            down: None,
            problem: None,
        }
    }
    /// The keyboard is in the text.
    pub fn writes(&self) -> bool {
        self.on == Spot::Text
    }
    /// It as an input method composes `ime` in the text, and what of the text
    /// is still the method's.
    fn composing(&self, ime: &str, room: (u32, i32)) -> (Self, Span<usize>) {
        let (words, own) = self.words.composing(ime);
        let mut editor = Self {
            words: words.into_owned(),
            problem: None,
            ..*self
        };
        editor.follow(room);
        (editor, own)
    }
    pub fn source(&self) -> &str {
        &self.words.body
    }
    pub fn refuse(&mut self, why: Problem) {
        self.problem = Some(match why {
            Problem::Size => web!("theme.css.size").into(),
            Problem::Syntax => web!("theme.css.syntax").into(),
            Problem::Property(name) => tr_fmt!(
                "Nieznana zmienna palety {}.",
                "Unknown palette variable {}.",
                "Unbekannte Palettenvariable {}.",
                name
            ),
            Problem::Colour(name) => tr_fmt!(
                "Podaj kolor szesnastkowy dla {}. Akcent musi być nieprzezroczysty.",
                "Enter a hex colour for {}. The accent must be opaque.",
                "Geben Sie eine Hex-Farbe für {} ein. Der Akzent muss undurchsichtig sein.",
                name
            ),
        })
    }
    /// The lines as they are wrapped, each a part of the text.
    fn lines(&self, room: u32) -> Vec<Span<usize>> {
        let mut start = 0;
        let mut lines = vec![];
        for line in self.words.body.split('\n') {
            let mut at = start;
            for part in broken(line, room) {
                lines.push(at..at + part.len());
                at += part.len();
            }
            start += line.len() + 1;
        }
        lines
    }
    /// The line the caret is on, at the end of one rather than before the
    /// one it was wrapped into.
    fn row(&self, lines: &[Span<usize>]) -> usize {
        let holds = |l: &Span<usize>| l.start <= self.words.caret && self.words.caret <= l.end;
        lines.iter().position(holds).unwrap_or_default()
    }
    fn put(&mut self, caret: usize, extend: bool) {
        let from = self.words.anchor.unwrap_or(self.words.caret);
        self.words.anchor = extend.then_some(from);
        self.words.caret = caret;
    }
    /// Up, down, and to either end of the line.
    fn step(&mut self, key: Key, extend: bool, (room, tall): (u32, i32)) -> bool {
        let lines = self.lines(room);
        let row = self.row(&lines);
        let line = lines[row].clone();
        let page = (100 * tall / LINE).max(1) as usize;
        let next = match key {
            Key::Home => return self.jump(line.start, extend),
            Key::End => return self.jump(line.end, extend),
            Key::Up => row.checked_sub(1),
            Key::Down => Some(row + 1).filter(|i| *i < lines.len()),
            Key::PageUp => Some(row.saturating_sub(page)),
            Key::PageDown => Some((row + page).min(lines.len() - 1)),
            _ => return false,
        };
        let Some(next) = next else {
            let end = if key == Key::Up {
                0
            } else {
                self.words.body.len()
            };
            return self.jump(end, extend);
        };
        let x = mono::width(&self.words.body[line.start..self.words.caret], 14);
        let to = &lines[next];
        let at = to.start + mono::caret_at(&self.words.body[to.clone()], 14, x);
        self.jump(at, extend)
    }
    fn jump(&mut self, to: usize, extend: bool) -> bool {
        self.put(to, extend);
        true
    }
    /// What of the text is under the pointer.
    fn under(&self, card: &Card, (x, y): (i32, i32)) -> Under<'_> {
        let lines = self.lines(card.room().0);
        let row = (100 * (y - card.text.y - PAD.1 + self.scroll)).div_euclid(LINE);
        let line = lines[row.clamp(0, lines.len() as i32 - 1) as usize].clone();
        let x = (x - card.text.x - PAD.0).max(0) as u32;
        let text = &self.words.body[line.clone()];
        let at = mono::caret_at(text, 14, x);
        let past = mono::width(&text[..at], 14) > x;
        Under::new(&self.words.body, line.start, line.start + at, past)
    }
    /// Keeps the caret in sight.
    fn follow(&mut self, (room, tall): (u32, i32)) {
        let row = self.row(&self.lines(room));
        let (top, end) = (tall_of(row), tall_of(row + 1));
        self.scroll = self.scroll.clamp((end - tall).min(top), top);
    }
    fn roll(&mut self, by: i64, (room, tall): (u32, i32)) {
        let most = (tall_of(self.lines(room).len()) - tall).max(0);
        let to = i64::from(self.scroll).saturating_add(by);
        self.scroll = to.clamp(0, i64::from(most)) as i32;
    }
}

/// A line broken as the web's text area breaks it: after spaces, which hang
/// over the end, and after hyphens before a letter. A word is cut only where
/// it is longer than a line.
fn broken(line: &str, room: u32) -> impl Iterator<Item = &str> {
    let mut rest = Some(line);
    std::iter::from_fn(move || {
        let line = rest.take()?;
        let fits = mono::wrap(line, 14, room).next().map_or(0, str::len);
        let over = &line[fits..];
        let mut cut = line.len() - over.trim_start_matches(' ').len();
        if cut == fits && !over.is_empty() {
            let ends = |&at: &usize| {
                line.is_char_boundary(at)
                    && (line[..at].ends_with(' ')
                        || line[..at].ends_with('-') && line[at..].starts_with(char::is_alphabetic))
            };
            cut = (1..=fits).rev().find(ends).unwrap_or(fits);
        }
        let (row, after) = line.split_at(cut);
        rest = Some(after).filter(|after| !after.is_empty());
        Some(row)
    })
}

fn title() -> Face {
    Face::new(20, 700).tracking(-5)
}
fn docs() -> Face {
    Face::regular(13)
}
fn answers() -> [(Spot, Button<'static>); 2] {
    [
        (Spot::No, Button::new(Look::Plain, web!("common.cancel"))),
        (Spot::Yes, Button::new(Look::Primary, web!("common.save"))),
    ]
}

/// `.foot`: how tall the two answers are together.
pub(super) fn foot_height(screen: Screen) -> u32 {
    if screen.w <= 560 {
        2 * 46 + 8
    } else {
        screen.button(40)
    }
}
/// The harmless answer and the other one beside each other, or under each
/// other in a narrow window, the harmless one nearest the thumb.
pub(super) fn foot_answers(screen: Screen, left: i32, y: i32, inner: u32) -> (Rect, Rect) {
    if screen.w <= 560 {
        return (
            Rect::new(left, y + 54, inner, 46),
            Rect::new(left, y, inner, 46),
        );
    }
    let (half, tall) = (inner.saturating_sub(10) / 2, screen.button(40));
    (
        Rect::new(left, y, half, tall),
        Rect::new(left + (inner - half) as i32, y, half, tall),
    )
}
impl ChatScene {
    fn css_card(&self, editor: &Editor) -> Card {
        let (width, height) = (self.geometry.w, self.geometry.h);
        // On a phone the card lies at the window's foot, as every question.
        let narrow = width < 768;
        let side = if narrow { 12 } else { 24 };
        let pad = if narrow { 18 } else { 24 };
        let w = width.saturating_sub(2 * side).min(620);
        let inner = w.saturating_sub(2 * (pad + 1)).max(1);
        let mut y = 1 + if narrow { 20 } else { 24 };
        let head = y;
        y += 25 + 6;
        let help: Vec<_> = Face::regular(14)
            .wrap(web!("theme.css.help"), inner)
            .map(|line| {
                y += 21;
                (y - 21, line)
            })
            .collect();
        y += 16;
        let label = y;
        y += 21 + 7;
        let above = y;
        let mut foot = 7 + 21;
        let docs = 7;
        let mut problem = vec![];
        if let Some(text) = &editor.problem {
            foot += 16;
            for line in Face::regular(13).wrap(text, inner.saturating_sub(24).max(1)) {
                problem.push((foot, line.to_owned()));
                foot += 19;
            }
        }
        let buttons = foot + 24;
        let end = buttons + foot_height(self.screen()) as i32 + 1 + if narrow { 16 } else { 24 };
        // `min-height: min(240px, 35dvh)`, and less where even that is too
        // much for the window.
        let rest = (above + end) as u32 + 2 * side;
        let text = (height * 35 / 100)
            .min(240)
            .min(height.saturating_sub(rest))
            .max((tall_of(1) + 2 * PAD.1) as u32);
        let h = (above + end) as u32 + text;
        let x = ((width - w) / 2) as i32;
        let top = if narrow {
            height.saturating_sub(side + h) as i32
        } else {
            (height.saturating_sub(h) / 2) as i32
        };
        let left = x + (pad + 1) as i32;
        let under = top + above + text as i32;
        let (no, yes) = foot_answers(self.screen(), left, under + buttons, inner);
        let link = self::docs().width(web!("theme.css.docs")).min(inner);
        let line = |(y, line): (i32, &'static str)| (top + y, line);
        Card {
            frame: Rect::new(x, top, w, h),
            title: top + head,
            help: help.into_iter().map(line).collect(),
            label: top + label,
            text: Rect::new(left, top + above, inner, text),
            docs: Rect::new(left, under + docs, link, 21),
            problem: problem.into_iter().map(|(y, l)| (under + y, l)).collect(),
            no,
            yes,
        }
    }
    /// While the dialog is open it takes every input of the sheet.
    pub(super) fn css_event(&mut self, e: &Event) -> bool {
        let Some(card) = (self.appearance.looks.css.as_ref()).map(|c| self.css_card(c)) else {
            return false;
        };
        if let Event::Move(x, y) = e {
            self.pointer = Some((*x, *y));
        }
        let pointer = self.pointer;
        let Some(editor) = &mut self.appearance.looks.css else {
            return false;
        };
        let spot = |(x, y)| SPOTS.into_iter().find(|s| card.at(*s).contains(x, y));
        let over = pointer.and_then(spot);
        let outside = pointer.is_some_and(|(x, y)| !card.frame.contains(x, y));
        let mut answer = None;
        match e {
            Event::Move(..) if editor.down == Some(Some(Spot::Text)) => {
                if let Some(p) = pointer {
                    let to = self.clicks.drag(&editor.under(&card, p));
                    editor.words.pick(to);
                }
                editor.follow(card.room());
            }
            Event::Leave | Event::Blur => {
                self.pointer = None;
                editor.down = None;
            }
            Event::Down => {
                editor.down = Some(over);
                if let Some(spot) = over {
                    editor.on = spot;
                }
                if let (Some(Spot::Text), Some(p)) = (over, pointer) {
                    let to = self.clicks.press(&editor.under(&card, p));
                    editor.words.pick(to);
                }
            }
            // A press has to end where it began, beside the card too.
            Event::Up => match editor.down.take() {
                Some(Some(spot)) if over == Some(spot) => answer = Some(spot),
                Some(None) if outside => answer = Some(Spot::No),
                _ => {}
            },
            Event::Scroll(by) if over == Some(Spot::Text) => editor.roll(*by, card.room()),
            Event::Tab { reverse } => {
                let i = SPOTS.iter().position(|s| *s == editor.on).unwrap_or(0);
                editor.on = SPOTS[(i + if *reverse { 3 } else { 1 }) % 4];
            }
            Event::Key(Key::Escape) => answer = Some(Spot::No),
            _ if editor.on == Spot::Text => {
                let copied = editor.written(e, card.room());
                if let Some(text) = copied {
                    self.action = Some(Action::Copy(text))
                }
            }
            Event::Key(Key::Enter) => answer = Some(editor.on),
            Event::Text(text) if text == " " && editor.on != Spot::Docs => answer = Some(editor.on),
            _ => {}
        }
        match answer {
            Some(Spot::Docs) => self.action = Some(Action::OpenWeb(DOCS.into())),
            Some(Spot::No) => self.appearance.looks.css = None,
            Some(Spot::Yes) => self.take_css(),
            _ => {}
        }
        true
    }
    pub(super) fn paint_css(&self, s: &mut Surface) {
        let open = self.appearance.looks.css.as_ref();
        let open = open.map(|editor| (self.css_card(editor), editor));
        let scrim = self.appearance.tones.scrim_strong;
        // A `Modal` without `exitMs`.
        let how = QUESTION.gone_at_once();
        let card = open.map(|(card, editor)| (card.frame, (card, editor)));
        show(s, "theme css", &how, scrim, card, |s, (card, editor)| {
            self.paint_css_card(s, &card, editor)
        });
    }
    fn paint_css_card(&self, s: &mut Surface, card: &Card, editor: &Editor) {
        let tones = &self.appearance.tones;
        let frame = card.frame;
        let radius = if self.geometry.w < 768 { 18 } else { 16 };
        s.shadow(frame, radius, 34, 90, tones.elev_modal);
        s.rounded(frame, radius, ROOM);
        s.border(frame, radius, 1, tones.line_subtle);
        let x = card.text.x;
        let end = x + card.text.width as i32;
        let line = LineBox::centred_in(20, 2500, card.title, 25);
        view::label_face(s, x, line, end, web!("theme.css.title"), title(), INK);
        for (y, line) in &card.help {
            let at = LineBox::centred_in(14, 2100, *y, 21);
            draw(s, x, at, line, 14, BODY);
        }
        let label = Face::new(13, 550);
        let y = LineBox::centred_in(13, 2080, card.label, 21);
        label.draw(s, x, y, web!("theme.css.source"), INK);
        let hot = |spot| {
            let on = |(x, y)| card.at(spot).contains(x, y);
            self.pointer.is_some_and(on)
        };
        let kit = self.kit(Place::Dialog, ROOM);
        let writing = State {
            focus: editor.on == Spot::Text,
            ..State::default()
        };
        kit.field(s, card.text, Well::Set, writing, editor.problem.is_some());
        self.paint_source(s, card, editor);
        let y = LineBox::centred_in(13, 2080, card.docs.y, 21);
        docs().draw(s, x, y, web!("theme.css.docs"), LILAC);
        if self.keyed(editor.on == Spot::Docs) {
            kit.ring(s, card.docs, 2);
        }
        for (i, (y, line)) in card.problem.iter().enumerate() {
            if i == 0 {
                icon(s, "warning", x, y + 1, 16, RED);
            }
            let at = LineBox::centred_in(13, 1885, *y, 19);
            docs().draw(s, x + 24, at, line, RED);
        }
        for (spot, button) in answers() {
            let state = State {
                hot: hot(spot),
                down: editor.down == Some(Some(spot)),
                focus: self.keyed(editor.on == spot),
                off: false,
            };
            kit.button(s, card.at(spot), &button, state);
        }
    }
    fn paint_source(&self, s: &mut Surface, card: &Card, editor: &Editor) {
        let (room, _) = card.room();
        let writing = editor.writes();
        let composed = (writing && !self.preedit.is_empty())
            .then(|| editor.composing(&self.preedit, card.room()));
        let (editor, own) = (composed.as_ref()).map_or((editor, 0..0), |(e, own)| (e, own.clone()));
        let x = card.text.x + PAD.0;
        // The text goes on under the padding, up to the line of the field.
        let well = card.text;
        let (edge, foot) = (well.y + 1, well.y + well.height as i32 - 1);
        let top = well.y + PAD.1 - editor.scroll;
        let body = editor.source();
        let lines = editor.lines(room);
        let row = editor.row(&lines);
        let chosen = editor.words.selection();
        let shown = Rect::new(x - 1, edge, room + 2, (foot - edge).max(0) as u32);
        s.with_clip(shown, |s| {
            for (i, line) in lines.iter().enumerate() {
                let (y, end) = (top + tall_of(i), top + tall_of(i + 1));
                if end <= edge || y >= foot {
                    continue;
                }
                let text = &body[line.clone()];
                let across = |at: usize| {
                    let at = at.clamp(line.start, line.end) - line.start;
                    x + mono::width(&text[..at], 14) as i32
                };
                if writing && !chosen.is_empty() {
                    let (a, b) = (across(chosen.start), across(chosen.end));
                    s.fill(Rect::new(a, y, (b - a) as u32, (end - y) as u32), BRAND);
                }
                let line = LineBox::below(14, LINE as u32, top, LINE * i as i32);
                mono::draw(s, x, line, text, 14, BODY);
                let (from, to) = (across(own.start), across(own.end));
                if from < to {
                    s.fill(Rect::new(from, y + 18, (to - from) as u32, 1), BODY);
                }
                if writing && i == row {
                    s.fill(Rect::new(across(editor.words.caret), y + 2, 1, 18), INK);
                }
            }
        });
    }
    /// Where an input method puts its window in the text.
    pub(in crate::appearance) fn css_ime(&self) -> Option<(i32, i32)> {
        let editor = self.appearance.looks.css.as_ref().filter(|e| e.writes())?;
        let card = self.css_card(editor);
        let (room, tall) = card.room();
        let (editor, _) = editor.composing(&self.preedit, (room, tall));
        let lines = editor.lines(room);
        let row = editor.row(&lines);
        let before = &editor.source()[lines[row].start..editor.words.caret];
        let x = card.text.x + PAD.0 + mono::width(before, 14) as i32;
        let y = card.text.y + PAD.1 - editor.scroll + tall_of(row) + 20;
        Some((x, y))
    }
    /// The dialog alone, for a reader: nothing under it can be reached.
    pub(in crate::appearance) fn accessible_css(&self, tree: &mut Snapshot) -> bool {
        let Some(editor) = &self.appearance.looks.css else {
            return false;
        };
        let card = self.css_card(editor);
        let mut node = Node::new(Role::Dialog);
        node.set_modal();
        node.set_label(web!("theme.css.title"));
        node.set_description(web!("theme.css.help"));
        tree.plain(Access::Settings, card.frame, node);
        tree.enter();
        for (k, spot) in SPOTS.into_iter().enumerate() {
            let (role, name) = match spot {
                Spot::Text => (Role::MultilineTextInput, web!("theme.css.source")),
                Spot::Docs => (Role::Link, web!("theme.css.docs")),
                Spot::No => (Role::Button, web!("common.cancel")),
                Spot::Yes => (Role::Button, web!("common.save")),
            };
            let on = editor.on == spot;
            let node = tree.control(Access::Setting(k), card.at(spot), role, name, on);
            if spot == Spot::Docs {
                node.add_action(accesskit::Action::Click);
            }
            if spot == Spot::Text {
                tree.typed(&editor.words, Wrap::Paragraphs);
            }
        }
        if let Some(why) = &editor.problem {
            tree.notice(card.frame, why, Live::Assertive);
        }
        true
    }
    /// Moves the dialog's focus to its `k`-th control; None without it.
    pub(in crate::appearance) fn css_focus(&mut self, k: usize) -> Option<bool> {
        let editor = self.appearance.looks.css.as_mut()?;
        let spot = SPOTS.get(k).copied();
        editor.on = spot.unwrap_or(editor.on);
        Some(spot.is_some())
    }
}

impl Editor {
    /// Writes in the text; what it gives is to be copied.
    fn written(&mut self, e: &Event, room: (u32, i32)) -> Option<String> {
        let before = self.words.body.len();
        let fits = |text: &str| text.len() <= MOST;
        let copied = match e {
            Event::Key(Key::Enter) => write(&mut self.words, &Event::Text("\n".into()), fits),
            Event::Key(key) if self.step(*key, false, room) => None,
            Event::Extend(key) if self.step(*key, true, room) => None,
            // A file from Windows ends its lines with two characters.
            Event::Text(text) if text.contains('\r') => {
                let plain = text.replace("\r\n", "\n").replace('\r', "\n");
                write(&mut self.words, &Event::Text(plain), fits)
            }
            e => write(&mut self.words, e, fits),
        };
        let undone = matches!(e, Event::Key(Key::Undo | Key::Redo));
        if self.words.body.len() != before || undone || matches!(e, Event::Text(_)) {
            self.problem = None;
        }
        self.follow(room);
        copied.flatten()
    }
}

#[test]
fn css_breaks_between_words_and_keeps_every_letter() {
    // Rounded up: `width` rounds to the nearest pixel, which in some faces is
    // too little for the last letter.
    let room = |n: usize| mono::run_advance(&"x".repeat(n), 14).div_ceil(64) as u32;
    let rows = |line, letters| broken(line, room(letters)).collect::<Vec<_>>();
    assert_eq!(rows("  --dark: #18181b;", 12), ["  --dark: ", "#18181b;"]);
    // Spaces hang over the end, and a word that is too long is cut.
    assert_eq!(rows("ab   cd", 2), ["ab   ", "cd"]);
    assert_eq!(rows("abcdef", 4), ["abcd", "ef"]);
    assert_eq!(rows("--soft-line", 7), ["--soft-", "line"]);
    assert_eq!(rows("", 4), [""]);
}
