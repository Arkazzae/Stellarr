//! What a reader does to a block of code: colours it as another language and
//! scrolls it, each for this reader alone.
//!
//! A wheel or a touchpad scrolls what it began over until it rests, as in
//! Chrome: code that comes under the pointer while the messages go by leaves
//! them going, and what began in code does not go on to the messages.
use super::listing::{Button, Plan};
use super::stops::Stop;
use super::*;
use crate::code::languages::Language;
use crate::controls::{Choice, Pick, Place, Select, Spot};
use crate::select::Words as Listed;
use crate::shell::{Bar, Turned};
use crate::smooth::{LINE_STEP, page_step};

/// The open list of languages and the block it colours.
pub(crate) struct CodeMenu {
    list: List,
    row: String,
    block: usize,
    select: Select,
}

/// A held scrollbar of a block of code, as it was when the button went down,
/// and how far into its thumb that was.
pub(crate) struct CodeThumb {
    list: List,
    row: String,
    block: usize,
    across: bool,
    bar: Bar,
    grab: i32,
}

/// How long after a wheel's notch the next one still goes where it did
/// (`kDefaultMouseWheelLatchingTransaction`), and after a touchpad's move,
/// which tells no end of its own.
const NOTCHES_MS: u64 = 500;
const MOVES_MS: u64 = 100;
/// How far the pointer may go meanwhile (`kWheelLatchingSlopRegion`).
const SLOP: i32 = 10;

/// A block of code by its list, its message's row and its place there.
type Code = (List, usize, usize);

/// A scroll under way: until when, where the pointer was as it began, and
/// the code it is in, or None for the messages.
pub(crate) struct Turning {
    until: u64,
    from: (i32, i32),
    code: Option<(List, String, usize)>,
}

/// The languages under what the list does, as the web heads it.
fn languages() -> Vec<Choice<'static>> {
    let named = Language::all().map(|language| Choice::new(language.label()));
    let mut choices: Vec<_> = named.collect();
    if let Some(first) = choices.first_mut() {
        first.group = Some(web!("attachment.highlightLanguage"));
    }
    choices
}

impl ChatScene {
    /// Lists the languages for a block of code shown as `language`.
    pub(super) fn ask_code_language(
        &mut self,
        list: List,
        row: String,
        block: usize,
        language: Language,
    ) {
        let mut select = Select::default();
        select.show_quiet(Language::all().position(|other| other == language));
        self.code_menu = Some(CodeMenu {
            list,
            row,
            block,
            select,
        });
    }
    fn code_menu_row(&self) -> Option<(Listed<'_>, usize)> {
        let menu = self.code_menu.as_ref()?;
        let words = self.pick_words(menu.list)?;
        let row = words.place(&menu.row)?;
        Some((words, row))
    }
    /// Where the list hangs: under the language of its block while that is
    /// on screen.
    fn code_spot<'a>(&self, choices: &'a [Choice<'a>]) -> Option<Spot<'a>> {
        let menu = self.code_menu.as_ref()?;
        let (words, i) = self.code_menu_row()?;
        let row = &words.rows[i];
        let style = (words.size)(row, words.style);
        let at = (words.left, words.row_top(i));
        let stops = row.word_stops(at, words.column, style, None, false);
        let asks = Stop::Code(menu.block, Button::Language);
        let (_, boxes) = stops.into_iter().find(|(stop, _)| *stop == asks)?;
        let field = *boxes.first()?;
        field.intersection(words.view)?;
        let Block::Code {
            lang,
            source,
            listing,
        } = row.rich.as_ref()?.blocks.get(menu.block)?
        else {
            return None;
        };
        let shown = listing.language(lang, source);
        Some(Spot {
            field,
            choices,
            chosen: Language::all().position(|language| language == shown),
            screen: self.screen(),
            pointer: self.pointer,
        })
    }
    /// The block of code whose languages are listed, by its row.
    pub(crate) fn asked_code(&self, list: List) -> Option<(usize, usize)> {
        let menu = self.code_menu.as_ref().filter(|menu| menu.list == list)?;
        Some((self.code_menu_row()?.1, menu.block))
    }
    /// The language the arrows are on in the list that `stop` of row `i`
    /// has opened.
    pub(crate) fn lit_language(&self, list: List, i: usize, stop: Stop) -> Option<&'static str> {
        let Stop::Code(block, Button::Language) = stop else {
            return None;
        };
        let menu = self.code_menu.as_ref()?;
        let open = self.asked_code(list) == Some((i, block));
        let lit = Language::all().nth(menu.select.lit()).filter(|_| open)?;
        Some(lit.label())
    }
    pub(crate) fn code_menu_card(&self) -> Option<Rect> {
        let choices = languages();
        let at = self.code_spot(&choices)?;
        self.code_menu.as_ref()?.select.card(&at)
    }
    pub(crate) fn paint_code_menu(&self, s: &mut Surface) {
        let Some(menu) = &self.code_menu else { return };
        let choices = languages();
        if let Some(at) = self.code_spot(&choices) {
            self.kit(Place::Room, ROOM).list(s, &menu.select, &at);
        }
    }
    /// The open list has every event first.
    pub(crate) fn code_menu_event(&mut self, e: &Event, now_ms: u64) -> bool {
        if self.code_menu.is_none() {
            return false;
        }
        if let Event::Move(x, y) = e {
            self.pointer = Some((*x, *y));
        }
        let choices = languages();
        let at = self.code_spot(&choices);
        let (Some(at), Some(mut menu)) = (at, self.code_menu.take()) else {
            self.code_menu = None;
            return false;
        };
        let pick = menu.select.event(e, &at, now_ms);
        if let Pick::Chosen(n) = pick
            && let Some(language) = Language::all().nth(n)
        {
            self.colour_code(&menu, language);
        }
        if menu.select.is_open() {
            self.code_menu = Some(menu);
        }
        pick != Pick::Ignored
    }
    /// The code of a message, by the message's row in a list.
    fn listing(&mut self, list: List, i: usize, block: usize) -> Option<&mut Listing> {
        let rich = self.listed_row(list, i)?.rich.as_mut()?;
        match rich.blocks.get_mut(block)? {
            Block::Code { listing, .. } => Some(listing),
            Block::Text(_) => None,
        }
    }
    /// The code whose scrollbar is held, and its row.
    fn held_code(&self) -> Option<usize> {
        let held = self.code_thumb.as_ref()?;
        self.pick_words(held.list)?.place(&held.row)
    }
    pub(crate) fn code_bar_held(&self) -> bool {
        self.code_thumb.is_some()
    }
    /// What a held scrollbar keeps lit.
    pub(super) fn held_thumb(&self, list: List) -> Option<(usize, Touch, Rect)> {
        let held = self.code_thumb.as_ref().filter(|held| held.list == list)?;
        let touch = Touch::Thumb(held.block, held.across);
        Some((self.held_code()?, touch, held.bar.view))
    }
    /// Drags the thumb of code that is held.
    pub(crate) fn code_bar_drag(&mut self, e: &Event) -> bool {
        let Some(held) = &self.code_thumb else {
            return false;
        };
        match e {
            Event::Move(x, y) => {
                let along = if held.across { x } else { y };
                let to = held.bar.under(along - held.grab);
                let (list, block, across) = (held.list, held.block, held.across);
                self.pointer = Some((*x, *y));
                if let Some(i) = self.held_code()
                    && let Some(listing) = self.listing(list, i, block)
                {
                    listing.scroll_to(across, to);
                }
                true
            }
            Event::Up | Event::Down | Event::Blur | Event::Key(Key::Escape) => {
                self.code_thumb = None;
                self.focus.hovered = self.hit();
                matches!(e, Event::Up)
            }
            _ => false,
        }
    }
    /// The button goes down over a list: takes the thumb of a scrollbar of
    /// code or turns a page there. False when it is not on one.
    pub(crate) fn code_bar_press(&mut self, list: List) -> bool {
        let Some((words, at)) = self.words_under(list) else {
            return false;
        };
        let Some((i, block, plan)) = words.code(at) else {
            return false;
        };
        let Some((across, on_thumb)) = plan.bar_at(at) else {
            return false;
        };
        let Some(bar) = plan.bar(across) else {
            return false;
        };
        let row = words.rows[i].word_key(i);
        let along = if across { at.0 } else { at.1 };
        if on_thumb {
            let grab = along - bar.thumb().y;
            self.code_thumb = Some(CodeThumb {
                list,
                row,
                block,
                across,
                bar,
                grab,
            });
        } else {
            self.scroll_code_to((list, &row, block), across, bar.paged(along));
            let code = Turned::Code(list, row, block);
            self.shell.turning.hold(code, bar, across, along)
        }
        true
    }
    /// Takes a block of code of the message `row` down to `at`, or `across`.
    pub(crate) fn scroll_code_to(
        &mut self,
        (list, row, block): (List, &str, usize),
        across: bool,
        at: i32,
    ) {
        let i = self.pick_words(list).and_then(|words| words.place(row));
        if let Some(listing) = i.and_then(|i| self.listing(list, i, block)) {
            listing.scroll_to(across, at)
        }
    }
    fn colour_code(&mut self, menu: &CodeMenu, language: Language) {
        let Some(words) = self.pick_words(menu.list) else {
            return;
        };
        let Some(i) = words.place(&menu.row) else {
            return;
        };
        if let Some(listing) = self.listing(menu.list, i, menu.block) {
            listing.choose(language);
        }
    }
    /// How a block of code is laid out, wherever it stands.
    fn code_plan(&self, (list, i, block): Code) -> Option<Plan> {
        let words = self.pick_words(list)?;
        let row = words.rows.get(i)?;
        let Block::Code {
            lang,
            source,
            listing,
        } = row.rich.as_ref()?.blocks.get(block)?
        else {
            return None;
        };
        let style = (words.size)(row, words.style);
        Some(listing.plan(lang, source, (0, 0), (words.column, style)))
    }
    /// Scrolls code down or `across`, and says whether it had any way left.
    fn slide_code(&mut self, code: Code, across: bool, by: i64) -> bool {
        let Some(plan) = self.code_plan(code) else {
            return false;
        };
        let by = by.clamp(i32::MIN.into(), i32::MAX.into()) as i32;
        let by = if across { (by, 0) } else { (0, by) };
        let (list, i, block) = code;
        let listing = self.listing(list, i, block);
        listing.is_some_and(|listing| listing.scroll(&plan, by))
    }
    /// The code under the pointer, or None for its place among messages.
    fn code_under(&self) -> Option<((i32, i32), Option<Code>)> {
        let lists = match self.social.open {
            true => &[List::Private][..],
            false => &[List::Thread, List::Front],
        };
        lists.iter().find_map(|&list| {
            let (words, at) = self.words_under(list)?;
            let code = words.code(at).map(|(i, block, _)| (list, i, block));
            words.view.contains(at.0, at.1).then_some((at, code))
        })
    }
    /// The pointer is on code that scrolls to the side.
    pub fn code_slides(&self) -> bool {
        let code = self.code_under().and_then(|(_, code)| code);
        let plan = code.and_then(|code| self.code_plan(code));
        plan.is_some_and(|plan| plan.way(true).1 > 0)
    }
    /// Scrolls the code under the pointer. False leaves the event to the
    /// messages.
    pub(crate) fn code_turn(&mut self, e: &Event, now: u64) -> bool {
        let (across, by) = match *e {
            Event::Scroll(by) => (false, by),
            Event::Aside(by) => (true, by),
            _ => return false,
        };
        let held = self.code_turning.take();
        let Some((at, under)) = self.code_under() else {
            return false;
        };
        let near = |from: (i32, i32)| {
            let (x, y) = (at.0 - from.0, at.1 - from.1);
            x * x + y * y <= SLOP * SLOP
        };
        let held = held.filter(|held| now < held.until && near(held.from));
        let (from, code, taken) = match held {
            Some(Turning { from, code, .. }) => {
                if let Some((list, key, block)) = &code
                    && let Some(i) = self.pick_words(*list).and_then(|words| words.place(key))
                {
                    self.slide_code((*list, i, *block), across, by);
                }
                let taken = code.is_some();
                (from, code, taken)
            }
            None => {
                let under = under.filter(|&code| self.slide_code(code, across, by));
                let code = under.and_then(|(list, i, block)| {
                    let row = self.pick_words(list)?.rows[i].word_key(i);
                    Some((list, row, block))
                });
                (at, code, under.is_some())
            }
        };
        let until = now + MOVES_MS;
        self.code_turning = Some(Turning { until, from, code });
        taken
    }
    /// A wheel turned at `now`, whose next notch may take longer to come
    /// than a touchpad's next move.
    pub(crate) fn wheel_turned(&mut self, now: u64) {
        if let Some(turning) = &mut self.code_turning {
            turning.until = now + NOTCHES_MS;
        }
    }
    /// The code that has the keyboard.
    fn code_keyed(&self) -> Option<Code> {
        let (list, (i, stop)) = if self.social.open {
            let reached = self.talk_reachable();
            (List::Private, self.talk_word_focused().filter(|_| reached)?)
        } else if let Some(focused) = self.thread_word_focused() {
            (List::Thread, focused)
        } else if let Some(Control::Words(i, stop)) = self.focus.focused {
            (List::Front, (i, stop))
        } else {
            return None;
        };
        let Stop::View(block) = stop else {
            return None;
        };
        Some((list, i, block))
    }
    /// Scrolls the code that has the keyboard, and says whether it moved.
    pub(crate) fn step_code(&mut self, across: bool, by: i64) -> bool {
        let code = self.code_keyed();
        code.is_some_and(|code| self.slide_code(code, across, by))
    }
    /// The keys that scroll, for code that has the keyboard. At its ends
    /// they go on to its messages, as in Chrome.
    pub(crate) fn code_key(&mut self, e: &Event, now: u64) -> bool {
        let Some(code) = self.code_keyed() else {
            return false;
        };
        let Some(plan) = self.code_plan(code) else {
            return false;
        };
        let page = page_step(plan.view.height);
        let (across, by) = match e {
            Event::Key(Key::Left) => (true, -LINE_STEP),
            Event::Key(Key::Right) => (true, LINE_STEP),
            Event::Key(Key::Up) => (false, -LINE_STEP),
            Event::Key(Key::Down) => (false, LINE_STEP),
            Event::Key(Key::PageUp) => (false, -page),
            Event::Key(Key::PageDown) => (false, page),
            Event::Key(Key::Home) => (false, i64::MIN),
            Event::Key(Key::End) => (false, i64::MAX),
            // In a conversation what is typed goes to its field.
            Event::Text(t) if t == " " && code.0 != List::Private => (false, page),
            _ => return false,
        };
        let way = plan.way(across);
        let end = if by < 0 { 0 } else { way.1 };
        if way.0 != end {
            self.key_scroll_code(across, way, by, now);
        } else if !across {
            match code.0 {
                List::Front => self.key_scroll(by, now),
                List::Private => self.key_scroll_talk(by, now),
                List::Thread => self.pick_scroll_thread(by),
                List::Card => {}
            }
        }
        true
    }
}

impl Listed<'_> {
    /// Whether a point is on a scrollbar of code.
    pub fn on_code_bar(&self, at: (i32, i32)) -> bool {
        let code = self.code(at);
        code.is_some_and(|(_, _, plan)| plan.bar_at(at).is_some())
    }
    /// The code at a point: its row, its place there and how it is laid out.
    fn code(&self, at: (i32, i32)) -> Option<(usize, usize, Plan)> {
        let (i, top) = self.row_under(at)?;
        let row = &self.rows[i];
        let style = (self.size)(row, self.style);
        let mut canvas = Canvas::new(self.left, top, self.column, style);
        canvas.pointer = Some(at);
        canvas.layout(row);
        let (block, plan) = canvas.code?;
        Some((i, block, plan))
    }
}
