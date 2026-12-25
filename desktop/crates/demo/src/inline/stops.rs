//! What takes the keyboard within a message's words, as on the web's page:
//! its links, its covered spoilers, its code with its buttons, and those that
//! unfold a long text.
use super::canvas::Fold;
use super::layout::Set;
use super::listing::Button;
use super::*;
use crate::controls::Place;
use crate::transcript::Front;
use crate::translation::Line;

/// One of them, counted among its kind from the message's start. The links
/// under a covered spoiler count too, so uncovering it renames none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    Link(usize),
    Spoiler(usize),
    /// A button of the block of code at this place in the message.
    Code(usize, Button),
    /// The code itself, which the arrows scroll.
    View(usize),
    /// What unfolds the block of words at this place.
    Fold(usize),
    /// The button of the line under the words.
    Translation,
    /// A bot called on, by the block of its name and where it starts there.
    Bot(usize, usize),
}
/// Where [`Stop::Fold`] starts in its block: no words start there.
pub(super) const FOLD: usize = usize::MAX;
/// Where [`Stop::View`] does, past the buttons.
pub(super) const VIEW: usize = FOLD - 1;
/// The block that [`Stop::Translation`] goes by: no words have so many.
pub(super) const TRANSLATION: usize = usize::MAX;

/// The boxes a layout meets: the block, where the run starts in it, and one
/// box for each line the run is on.
#[derive(Default)]
pub(super) struct Laid {
    pub block: usize,
    pub boxes: Vec<(usize, usize, Rect)>,
}
impl Laid {
    pub fn add(&mut self, at: usize, r: Rect) {
        self.boxes.push((self.block, at, r));
    }
}

/// A run by its block and where it starts in it.
type Part = (usize, usize);

impl Rich {
    /// The stops in the order they are read, each with the runs it is made
    /// of. `held` is the spoiler the keyboard uncovered a moment ago: it
    /// keeps its place until the keyboard goes on.
    fn stops(&self, held: Option<Stop>) -> Vec<(Stop, Vec<Part>)> {
        let mut out: Vec<(Stop, Vec<Part>)> = vec![];
        let mut add = |stop: Stop, part: Part| match out.iter_mut().find(|(s, _)| *s == stop) {
            Some((_, parts)) => parts.push(part),
            None => out.push((stop, vec![part])),
        };
        let mut links = 0;
        for (b, block) in self.blocks.iter().enumerate() {
            let p = match block {
                Block::Text(p) => p,
                Block::Code {
                    source, listing, ..
                } => {
                    let buttons = listing.buttons(source);
                    let mut parts: Vec<_> = buttons
                        .map(|button| (Stop::Code(b, button), button as usize))
                        .collect();
                    // The code stands between its head and its foot.
                    parts.insert(2, (Stop::View(b), VIEW));
                    for (stop, at) in parts {
                        add(stop, (b, at));
                    }
                    continue;
                }
            };
            for run in &p.runs {
                let part = (b, run.range.start);
                let covered = run.style.spoiler.filter(|&n| !self.revealed[n]);
                if let Some(n) = run.style.spoiler
                    && (covered.is_some() || held == Some(Stop::Spoiler(n)))
                {
                    add(Stop::Spoiler(n), part);
                }
                if run.href.is_some() {
                    if covered.is_none() {
                        add(Stop::Link(links), part);
                    }
                    links += 1;
                } else if run.bot.is_some() && covered.is_none() {
                    add(Stop::Bot(part.0, part.1), part);
                }
            }
            add(Stop::Fold(b), (b, FOLD));
        }
        out
    }
    fn parts(&self, stop: Stop) -> Vec<Part> {
        let mut stops = self.stops(Some(stop)).into_iter();
        stops
            .find(|(s, _)| *s == stop)
            .map_or(vec![], |(_, parts)| parts)
    }
    fn run(&self, (b, at): Part) -> Option<(&Prose, &Run)> {
        let Some(Block::Text(p)) = self.blocks.get(b) else {
            return None;
        };
        let run = p.runs.iter().find(|r| r.range.start == at)?;
        Some((p, run))
    }
}

impl Row {
    /// The stops of the words laid out from `x`, `y`, each with the boxes
    /// it takes, one for each line. `folds` is whether any of them may be
    /// long enough to fold. Words that have no other stop then need no
    /// layout, which every frame would do again for every message.
    pub(super) fn word_stops(
        &self,
        (x, y): (i32, i32),
        column: u32,
        style: Type,
        held: Option<Stop>,
        folds: bool,
    ) -> Vec<(Stop, Vec<Rect>)> {
        if !self.has_words() {
            return vec![];
        }
        let mut stops = match &self.rich {
            Some(rich) => rich.stops(held),
            None => vec![(Stop::Fold(0), vec![(0, FOLD)])],
        };
        stops.retain(|(stop, _)| folds || !matches!(stop, Stop::Fold(_)));
        // While the translation is made the line has no button, but the
        // keyboard that pressed it stays there.
        if self.line.button().is_some()
            || self.line == Line::Waiting && held == Some(Stop::Translation)
        {
            stops.push((Stop::Translation, vec![(TRANSLATION, 0)]));
        }
        if stops.is_empty() {
            return vec![];
        }
        let mut canvas = Canvas::new(x, y, column, style);
        canvas.stops = Some(Laid::default());
        canvas.layout(self);
        let laid = canvas.stops.unwrap_or_default().boxes;
        let boxes = |parts: Vec<Part>| {
            let mut list: Vec<Rect> = vec![];
            for &(b, at, r) in &laid {
                if !parts.contains(&(b, at)) {
                    continue;
                }
                match list.last_mut() {
                    Some(last) if last.y == r.y => {
                        let end = (last.x + last.width as i32).max(r.x + r.width as i32);
                        last.x = last.x.min(r.x);
                        last.width = (end - last.x) as u32;
                    }
                    _ => list.push(r),
                }
            }
            list
        };
        // What is folded away is not there, nor is a button that folds
        // nothing.
        let stops = stops.into_iter().map(|(stop, parts)| (stop, boxes(parts)));
        stops.filter(|(_, boxes)| !boxes.is_empty()).collect()
    }
    /// What a stop is called: a link by its words, a covered spoiler and a
    /// button by the web's labels, an uncovered spoiler by what it hid.
    pub(crate) fn word_name(&self, stop: Stop) -> Option<String> {
        if let Stop::Fold(n) = stop {
            return Some(Fold::label(self.unfolded(n)).into());
        }
        if stop == Stop::Translation {
            return self.line.button().or(self.line.told()).map(Into::into);
        }
        let rich = self.rich.as_ref()?;
        match stop {
            Stop::Code(n, _) | Stop::View(n) => {
                let Block::Code {
                    lang,
                    source,
                    listing,
                } = rich.blocks.get(n)?
                else {
                    return None;
                };
                let name = |button| listing.name(button, lang, source);
                return Some(match stop {
                    Stop::Code(_, Button::Language) => {
                        let shown = name(Button::Language);
                        [web!("attachment.highlightLanguage"), ": ", &shown].concat()
                    }
                    Stop::Code(_, button) => name(button),
                    _ => language::filled(
                        web_form!("attachment.codeLabel"),
                        &[("language", &name(Button::Language))],
                    ),
                });
            }
            Stop::Spoiler(n) if !*rich.revealed.get(n)? => {
                return Some(web!("message.spoiler").into());
            }
            Stop::Bot(block, at) => {
                let (_, run) = rich.run((block, at))?;
                return Some(crate::suggestions::opens_card(run.shown.as_ref()?));
            }
            _ => {}
        }
        let mut name = String::new();
        for part in rich.parts(stop) {
            let (p, run) = rich.run(part)?;
            match &run.icon {
                Some((_, code)) => name.extend([":", &**code, ":"]),
                None => name.push_str(&p.text[run.range.clone()]),
            }
        }
        Some(name)
    }
    /// Whether a stop that opens something has it open. A list of languages
    /// is the scene's, which knows better.
    pub(crate) fn word_open(&self, stop: Stop) -> Option<bool> {
        match stop {
            Stop::Fold(n) => Some(self.unfolded(n)),
            Stop::Code(_, Button::Language) => Some(false),
            Stop::Code(n, Button::More) => match self.rich.as_ref()?.blocks.get(n)? {
                Block::Code { listing, .. } => Some(listing.is_open()),
                Block::Text(_) => None,
            },
            _ => None,
        }
    }
    /// What pressing a stop does: nothing for a spoiler once it is
    /// uncovered, which stays so, as on the web.
    pub(crate) fn word_press(&self, stop: Stop) -> Option<Hit> {
        if let Stop::Fold(n) = stop {
            return Some(Hit::Fold(n));
        }
        if stop == Stop::Translation {
            return self.line.button().map(|_| Hit::Translation);
        }
        let rich = self.rich.as_ref()?;
        match stop {
            Stop::Fold(_) | Stop::View(_) | Stop::Translation => None,
            Stop::Code(n, button) => Some(Hit::Button(n, button)),
            Stop::Spoiler(n) => (!*rich.revealed.get(n)?).then_some(Hit::Spoiler(n)),
            Stop::Link(_) => {
                let (p, run) = rich.run(*rich.parts(stop).first()?)?;
                let shown = p.text[run.range.clone()].to_owned();
                run.href.clone().map(|href| Hit::Link(href, shown))
            }
            Stop::Bot(block, at) => {
                let (_, run) = rich.run((block, at))?;
                run.bot.as_ref().map(|_| Hit::Bot(block, at))
            }
        }
    }
}

impl Row {
    /// The bot called on where the run `part` of the words starts: whose
    /// messages its are, and its name.
    fn called_bot(&self, part: Part) -> Option<(&str, &str)> {
        let (_, run) = self.rich.as_ref()?.run(part)?;
        run.bot.as_deref().zip(run.shown.as_deref())
    }
    /// The names of all the bots its words call on.
    pub(crate) fn called_bots(&self) -> impl Iterator<Item = &str> {
        let blocks = self.rich.iter().flat_map(|rich| &rich.blocks);
        let runs = blocks.flat_map(|block| match block {
            Block::Text(p) => &p.runs[..],
            Block::Code { .. } => &[],
        });
        runs.filter(|run| run.bot.is_some())
            .filter_map(|run| run.shown.as_deref())
    }
}

impl Front<'_> {
    /// Whether any words of row `i` may be long enough to fold, by how tall
    /// the row came out when it was measured.
    fn may_fold(&self, i: usize) -> bool {
        let (row, style) = (&self.messages[i], self.style);
        let words = row.body_type(style);
        let least = Fold::least(Set::of(words, self.column), words);
        let line = row.line.tall(self.column, words);
        let around = row.body_top(style) + style.pad + row.foot(self.column) + line;
        // The lines over and under the words may be short of whole pixels.
        let tall = self.timeline.tall(i).rounded() + 1;
        let tall = tall.saturating_sub(around);
        // What stands under the words takes longer to ask for.
        tall >= least && tall.saturating_sub(row.extra_height(self.column, style)) >= least
    }
    /// The stops in the words of row `i`, where they stand in the window.
    /// `held` is the one that has the keyboard.
    pub(crate) fn word_stops(&self, i: usize, held: Option<Stop>) -> Vec<(Stop, Vec<Rect>)> {
        let Some(row) = self.messages.get(i) else {
            return vec![];
        };
        let style = row.body_type(self.style);
        row.word_stops(self.words(i), self.column, style, held, self.may_fold(i))
    }
}

impl ChatScene {
    /// The stops in the words of row `i` of `front`, where they stand in the
    /// window.
    pub(crate) fn words_of(&self, front: &Front, i: usize) -> Vec<(Stop, Vec<Rect>)> {
        let keyed = if front.thread() {
            self.thread_keyed()
        } else {
            self.focus.focused
        };
        let held = match keyed {
            Some(Control::Words(n, stop)) if n == i => Some(stop),
            _ => None,
        };
        front.word_stops(i, held)
    }
    /// The same of a row on screen.
    pub(crate) fn row_words(&self, i: usize) -> Vec<(Stop, Vec<Rect>)> {
        self.words_of(&self.front(), i)
    }
    /// Opens the card of the bot that row `i` of the channel calls on,
    /// beside its name there.
    pub(super) fn open_called_bot(&mut self, i: usize, block: usize, at: usize) {
        let front = self.channel_front();
        let stop = Stop::Bot(block, at);
        let bot = (front.messages.get(i)).and_then(|row| row.called_bot((block, at)));
        let Some((author, name)) = bot.map(|(a, n)| (a.to_owned(), n.to_owned())) else {
            return;
        };
        let boxes = front.word_stops(i, Some(stop)).into_iter();
        let mut boxes = boxes.filter(|(s, _)| *s == stop).flat_map(|(_, r)| r);
        if let Some(r) = boxes.next() {
            self.open_bot(author, name, r.into());
        }
    }
    pub(crate) fn press_words(&mut self, i: usize, stop: Stop) {
        let row = self.front().messages.get(i);
        if let Some(hit) = row.and_then(|row| row.word_press(stop)) {
            self.follow_text(List::Front, i, hit);
        }
    }
    /// The ring on the words the keyboard is on.
    pub(crate) fn paint_words_ring(&self, s: &mut Surface) {
        if let Some(Control::Words(i, stop)) = self.focus.focused {
            let stops = self.row_words(i);
            self.ring_word_boxes(s, stop, stops);
        }
    }
    /// `:focus-visible` round the `stop` among `stops`, a ring for each line.
    pub(crate) fn ring_word_boxes(
        &self,
        s: &mut Surface,
        stop: Stop,
        stops: Vec<(Stop, Vec<Rect>)>,
    ) {
        if !self.keyed(true) {
            return;
        }
        let kit = self.kit(Place::Room, ROOM);
        let boxes = stops.into_iter().filter(|(s, _)| *s == stop);
        // The code and the button under it are ringed inside their edges.
        let inside = matches!(stop, Stop::View(_) | Stop::Code(_, Button::More));
        for r in boxes.flat_map(|(_, boxes)| boxes) {
            if inside {
                s.border(r, 0, 2, self.appearance.tones.accent_quiet);
            } else {
                kit.ring(s, r, 4);
            }
        }
    }
}
