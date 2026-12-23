//! Selecting the words of messages and of a profile card with the mouse and
//! copying them, as a browser does on the web's page: by letters, by words
//! after a double click, by lines after a triple one, over one message or
//! several. The arrow keys and the page keys with Shift carry on what is
//! selected.
//!
//! What is selected hangs on messages and places in their words, never on
//! places in the window, so it stays put while the list scrolls or grows. It
//! goes with its message, with other words in it, and with the list. On a
//! card it goes with the card.
use super::*;
use inline::profile::Profile;
use inline::select::{Found, Under, Worded};
use std::ops::Range;

mod keys;

/// How far the hand may slip on a link or a covered spoiler and still press
/// it.
const SLIP: i32 = 4;
/// A frame of Chrome's, which scrolls by how far the pointer is over the
/// edge once in each.
const FRAME_MS: i64 = 16;

/// A place in a message's words: a block, and a byte of its shown text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct At {
    pub block: usize,
    pub byte: usize,
}
impl At {
    pub(crate) fn new(block: usize, byte: usize) -> Self {
        Self { block, byte }
    }
}
/// What of one message is selected. Without an end it goes on past it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub from: At,
    pub to: Option<At>,
}

/// Where words can be selected. A row of one list is never looked up in
/// another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum List {
    /// The open channel's transcript.
    Front,
    /// The open conversation's.
    Private,
    /// The open thread.
    Thread,
    /// The card of a person, a bot or a webhook, which lies over the lists.
    Card,
}

/// One list of messages as the words in it are found.
pub(crate) struct Words<'a> {
    pub rows: &'a [Row],
    pub timeline: &'a Timeline,
    pub view: Rect,
    /// Where the timeline starts in the window.
    pub top: i32,
    /// The left edge and the width of the words.
    pub left: i32,
    pub column: u32,
    pub style: Type,
    /// From a row's top to its words, and the size they are set in.
    pub lead: fn(&Row, Type) -> u32,
    pub size: fn(&Row, Type) -> Type,
}

/// A place in a list: a message by its row, and a place in its words.
type Spot = (usize, At);

impl Words<'_> {
    pub(crate) fn row_top(&self, i: usize) -> i32 {
        let (row, style) = (&self.rows[i], self.style);
        let lead = (self.lead)(row, style);
        self.top + row.origin(self.timeline, i, style) as i32 + lead as i32
    }
    /// The words nearest to a point. Between two messages that is the
    /// start of the lower one, as in Chrome.
    fn find(&self, (x, y): (i32, i32)) -> Option<(usize, Found)> {
        let mut last = None;
        for i in self.timeline.visible() {
            let row = &self.rows[i];
            if !row.has_words() {
                continue;
            }
            // Only the row under the point is laid out.
            if y < self.top + self.timeline.row_y(i + 1) as i32 {
                let (top, style) = (self.row_top(i), (self.size)(row, self.style));
                let at = (x - self.left, y - top);
                if at.1 < row.body_height(self.column, style) as i32 {
                    return Some((i, row.place_at(self.column, style, at)?));
                }
            }
            last = Some(i);
        }
        let i = last?;
        let at = self.rows[i].words_end();
        let under = Under::Beside;
        Some((i, Found { at, under }))
    }
    /// What a press at the point would open.
    fn hit(&self, i: usize, at: (i32, i32)) -> Option<inline::Hit> {
        let row = &self.rows[i];
        let style = (self.size)(row, self.style);
        row.text_hit(self.left, self.row_top(i), self.column, style, at)
    }
    /// The next message with words after row `i`.
    fn after(&self, i: usize) -> Option<usize> {
        (i + 1..self.rows.len()).find(|&j| self.rows[j].has_words())
    }
    /// The row whose words go by `key`.
    pub(crate) fn place(&self, key: &str) -> Option<usize> {
        (0..self.rows.len()).find(|&i| self.rows[i].goes_by(i, key))
    }
    /// Where an end is now, while its message has the same words.
    fn spot(&self, end: &End) -> Option<Spot> {
        let there = |i: &usize| self.rows.get(*i).is_some_and(|r| r.goes_by(*i, &end.id));
        let i = Some(end.row)
            .filter(there)
            .or_else(|| self.place(&end.id))?;
        let row = &self.rows[i];
        (row.has_words() && row.words_stamp() == end.stamp).then_some((i, end.at))
    }
}

/// The words of the open card, which scrolls them with all else on it.
pub(crate) struct CardWords {
    pub words: Profile,
    pub view: Rect,
    /// Where the words start in the window.
    pub left: i32,
    pub top: i32,
    /// How far the card is scrolled, and how far it can be.
    pub at: i32,
    pub limit: i32,
}
impl CardWords {
    fn find(&self, (x, y): (i32, i32)) -> Option<Found> {
        self.words.place_at((x - self.left, y - self.top))
    }
    /// The link a press at the point would open.
    fn hit(&self, (x, y): (i32, i32)) -> Option<inline::Hit> {
        let links = self.words.links(self.left, self.top);
        let (_, leads) = links.into_iter().find(|(r, _)| r.contains(x, y))?;
        Some(inline::Hit::Link(leads.url, leads.shown))
    }
}

/// Words on screen that can be selected. Those of a card are its only row.
pub(crate) enum Page<'a> {
    List(Words<'a>),
    Card(CardWords),
}
impl Page<'_> {
    fn view(&self) -> Rect {
        match self {
            Page::List(list) => list.view,
            Page::Card(card) => card.view,
        }
    }
    /// How far it is scrolled, and how far it can be.
    fn scrolled(&self) -> (u64, u64) {
        match self {
            Page::List(list) => (list.timeline.offset(), list.timeline.max_offset()),
            Page::Card(card) => (card.at as u64, card.limit as u64),
        }
    }
    fn find(&self, at: (i32, i32)) -> Option<(usize, Found)> {
        match self {
            Page::List(list) => list.find(at),
            Page::Card(card) => Some((0, card.find(at)?)),
        }
    }
    fn hit(&self, i: usize, at: (i32, i32)) -> Option<inline::Hit> {
        match self {
            Page::List(list) => list.hit(i, at),
            Page::Card(card) => card.hit(at),
        }
    }
    fn round(&self, by: By, i: usize, at: At) -> Range<Spot> {
        match self {
            Page::List(list) => round(&list.rows[i], list.after(i), by, (i, at)),
            Page::Card(card) => round(&card.words, None, by, (i, at)),
        }
    }
    /// From the first of its words to the last.
    fn all(&self) -> Option<Range<Spot>> {
        match self {
            Page::List(list) => {
                let has = |i: &usize| list.rows[*i].has_words();
                let first = (0..list.rows.len()).find(has)?;
                let last = (first..list.rows.len()).rfind(has)?;
                Some((first, At::default())..(last, list.rows[last].words_end()))
            }
            Page::Card(card) => Some((0, At::default())..(0, card.words.words_end())),
        }
    }
    fn end(&self, (i, at): Spot) -> End {
        let (id, stamp) = match self {
            Page::List(list) => (list.rows[i].word_key(i), list.rows[i].words_stamp()),
            Page::Card(card) => (String::new(), card.words.words_stamp()),
        };
        End {
            id,
            row: i,
            stamp,
            at,
        }
    }
    /// Where an end is now, while the same words are there.
    fn spot(&self, end: &End) -> Option<Spot> {
        match self {
            Page::List(list) => list.spot(end),
            Page::Card(card) => (card.words.words_stamp() == end.stamp).then_some((0, end.at)),
        }
    }
    /// The pointer at a point: a text beam on letters, a hand on what a
    /// press opens.
    pub(crate) fn cursor(&self, at: (i32, i32)) -> Cursor {
        let on_bar = || matches!(self, Page::List(list) if list.on_code_bar(at));
        if !self.view().contains(at.0, at.1) || on_bar() {
            return Cursor::Default;
        }
        match self.find(at) {
            Some((i, _)) if self.hit(i, at).is_some() => Cursor::Pointer,
            Some((_, found)) if found.under == Under::Letters => Cursor::Text,
            _ => Cursor::Default,
        }
    }
}
/// What `by` takes of row `i` of a page round the place `at` in its `words`,
/// before the row `next` of the next words.
fn round(words: &impl Worded, next: Option<usize>, by: By, (i, at): Spot) -> Range<Spot> {
    match by {
        By::Letters => (i, at)..(i, at),
        By::Words => match (words.word_round(at), next) {
            (Some(word), _) => (i, word.start)..(i, word.end),
            // Past a message's last letter is the break after it, and past
            // the list's the last word.
            (None, Some(next)) => (i, at)..(next, At::default()),
            (None, None) => {
                let word = words.last_word().unwrap_or(at..at);
                (i, word.start)..(i, word.end)
            }
        },
        By::Lines => {
            let line = words.line_round(at);
            (i, line.start)..(i, line.end)
        }
    }
}

/// How a selection grows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    Letters,
    Words,
    Lines,
}

/// A place that outlives the rows: the message's own id, with the row it was
/// last in and a mark of its words.
struct End {
    id: String,
    row: usize,
    stamp: u64,
    at: At,
}

struct Selection {
    list: List,
    /// The channel, whether the messages side was open, and the thread's
    /// root, the conversation or whom the card is about.
    room: usize,
    private: bool,
    thread: Option<String>,
    by: By,
    /// What the first press took, and what the pointer is on now: a place, a
    /// word or a line each. All between them is selected.
    fixed: Range<End>,
    moving: Range<End>,
    /// The arrows carried it on last. It may be empty then and go on again.
    keyed: bool,
    /// How far along the lines they go up and down.
    along: Option<i32>,
    /// All the words of the card over the list are selected with it.
    with_card: bool,
}

/// The button that is down since a press on words.
struct Press {
    list: List,
    from: (i32, i32),
    pointer: (i32, i32),
    /// What it opens if it is let go there.
    on: Option<inline::Hit>,
    /// It was on what is selected, which goes when it is let go.
    inside: bool,
    /// It moved and selects or carries what is selected, and opens nothing
    /// any more. The clicks that take a word or a line still do.
    dragged: bool,
    /// How far the list was scrolled and when it last was from here.
    offset: u64,
    scrolled: u64,
}

#[derive(Default)]
pub(crate) struct Picked {
    selection: Option<Selection>,
    press: Option<Press>,
    /// Shift is held.
    shift: bool,
    /// When the input being handled came.
    now: u64,
}

impl Picked {
    pub(crate) fn clear(&mut self) {
        self.selection = None;
    }
    /// Ends what is selected on a card.
    pub(crate) fn clear_card(&mut self) {
        match &mut self.selection {
            Some(s) if s.list == List::Card => self.clear(),
            Some(s) => s.with_card = false,
            None => {}
        }
    }
}

/// What is selected of a list, by its rows.
pub(crate) struct Chosen(Range<Spot>);
impl Chosen {
    /// What of row `i` is selected.
    pub(crate) fn part(&self, i: usize, row: &Row) -> Option<Part> {
        let Range { start, end } = &self.0;
        if !(start.0..=end.0).contains(&i) || !row.has_words() {
            return None;
        }
        Some(Part {
            from: if i == start.0 { start.1 } else { At::default() },
            to: if i == end.0 {
                Some(end.1)
            } else {
                // The edited mark follows the words, not their break.
                row.edited.then(|| row.words_end())
            },
        })
    }
}

#[cfg(test)]
pub(crate) mod tests;

impl Row {
    /// What row `i` is found by again: its message's id, a private one's
    /// too, or its number.
    pub(crate) fn word_key(&self, i: usize) -> String {
        let private = self.private().map(|p| p.id().text().to_owned());
        private.unwrap_or_else(|| self.id(i))
    }
    fn goes_by(&self, i: usize, key: &str) -> bool {
        match (self.private(), &self.remote) {
            (Some(private), _) => private.id().text() == key,
            (None, Some(m)) => m.id == key,
            (None, None) => key.parse() == Ok(i),
        }
    }
}

impl ChatScene {
    /// Whether Shift is held, which a press on words carries on with.
    pub fn hold_shift(&mut self, held: bool) {
        self.picked.shift = held;
        self.clicks.hold_shift(held);
    }
    pub(crate) fn pick_words(&self, list: List) -> Option<Words<'_>> {
        let front = match list {
            List::Front if self.social.open => return None,
            List::Front => self.channel_front(),
            List::Private => self.private_front()?,
            List::Thread => self.pick_thread()?,
            List::Card => return None,
        };
        let rows = front.messages;
        (!rows.is_empty()).then(|| Words {
            rows,
            timeline: front.timeline,
            view: front.view,
            top: front.row_top(0) - front.timeline.row_y(0) as i32,
            left: front.text(),
            column: front.column,
            style: front.style,
            lead: Row::body_top,
            size: Row::body_type,
        })
    }
    fn pick_page(&self, list: List) -> Option<Page<'_>> {
        match list {
            List::Card => self.pick_card_words().map(Page::Card),
            list => self.pick_words(list).map(Page::List),
        }
    }
    /// The thread's messages or the card's words, when they are under the
    /// pointer.
    pub(crate) fn pick_view(&self) -> Option<Rect> {
        [List::Card, List::Thread].into_iter().find_map(|list| {
            let (x, y) = self.pick_pointer(list)?;
            let view = self.pick_page(list)?.view();
            view.contains(x, y).then_some(view)
        })
    }
    pub(crate) fn pick_pointer(&self, list: List) -> Option<(i32, i32)> {
        match list {
            List::Front | List::Card => self.pointer,
            List::Private => {
                (self.pointer).filter(|&(x, y)| self.talk_reachable() && !self.under_writing(x, y))
            }
            List::Thread => self.pick_thread_pointer(),
        }
    }
    /// The list's place among others: its channel, whether the messages
    /// side is open instead, and its thread, its conversation or whom the
    /// card is about.
    fn pick_place(&self, list: List) -> (usize, bool, Option<&str>) {
        let thread = match list {
            List::Front => None,
            List::Private => self.social.talk_id(),
            List::Thread => self.thread_history().map(|(root, _)| root),
            List::Card => self.shell.card.as_ref().map(|card| card.about()),
        };
        (self.active, self.social.open, thread)
    }
    /// What is selected of a list on screen, a mere caret included.
    fn pick_range(&self, list: List) -> Option<Range<Spot>> {
        let s = self.picked.selection.as_ref()?;
        if s.with_card && list == List::Card {
            return self.pick_page(list)?.all();
        }
        let place = (s.room, s.private, s.thread.as_deref());
        if s.list != list || self.pick_place(list) != place {
            return None;
        }
        let words = self.pick_page(list)?;
        let spot = |end| words.spot(end);
        let (a, b) = (spot(&s.fixed.start)?, spot(&s.fixed.end)?);
        let (c, d) = (spot(&s.moving.start)?, spot(&s.moving.end)?);
        Some(a.min(c)..b.max(d))
    }
    /// What is selected of a list, for its rows to draw.
    pub(crate) fn pick_chosen(&self, list: List) -> Option<Chosen> {
        self.picked.selection.as_ref()?;
        let range = self.pick_range(list)?;
        (range.start < range.end).then_some(Chosen(range))
    }
    /// What is selected of the open card's words, for it to draw.
    pub(crate) fn pick_on_card(&self) -> Option<Part> {
        let Chosen(Range { start, end }) = self.pick_chosen(List::Card)?;
        Some(Part {
            from: start.1,
            to: Some(end.1),
        })
    }
    /// The selected words as Chrome copies them.
    pub(crate) fn pick_text(&self) -> Option<String> {
        let mut out = String::new();
        let list = self.picked.selection.as_ref()?.list;
        if list != List::Card {
            self.pick_list_text(list, &mut out)?;
        }
        if let Some(part) = self.pick_on_card() {
            if !out.is_empty() {
                out.push('\n');
            }
            self.pick_card_words()?.words.picked_words(part, &mut out);
        }
        Some(out)
    }
    /// The selected words of a list's messages.
    fn pick_list_text(&self, list: List, out: &mut String) -> Option<()> {
        let (chosen, words) = (self.pick_chosen(list)?, self.pick_words(list)?);
        let mut first = true;
        let Range { start, end } = &chosen.0;
        for (i, row) in words.rows.iter().enumerate().take(end.0 + 1).skip(start.0) {
            let Some(part) = chosen.part(i, row) else {
                continue;
            };
            if !std::mem::take(&mut first) {
                out.push('\n');
            }
            row.picked_words(part, out);
        }
        Some(())
    }
    /// The copy key takes what is selected.
    pub(crate) fn pick_copy(&mut self, event: &Event) -> bool {
        if !matches!(event, Event::Key(Key::Copy)) {
            return false;
        }
        let Some(text) = self.pick_text().filter(|text| !text.is_empty()) else {
            return false;
        };
        self.action = Some(Action::Copy(text));
        true
    }

    fn pick_new(
        &self,
        list: List,
        by: By,
        fixed: Range<Spot>,
        moving: Range<Spot>,
    ) -> Option<Selection> {
        let words = self.pick_page(list)?;
        let ends = |range: Range<Spot>| words.end(range.start)..words.end(range.end);
        let (room, private, thread) = self.pick_place(list);
        Some(Selection {
            list,
            room,
            private,
            thread: thread.map(str::to_owned),
            by,
            fixed: ends(fixed),
            moving: ends(moving),
            keyed: false,
            along: None,
            with_card: false,
        })
    }
    /// Ctrl+A outside a field takes all the words of the transcript.
    pub(crate) fn pick_all(&mut self) -> bool {
        // A thread that covers the room is all there is to see.
        let covered = self.room_covered();
        self.pick_all_of(if covered { List::Thread } else { List::Front })
    }
    pub(crate) fn pick_all_of(&mut self, list: List) -> bool {
        let Some(Range { start, end }) = self.pick_page(list).and_then(|page| page.all()) else {
            return false;
        };
        self.picked.selection = self.pick_new(list, By::Letters, start..start, end..end);
        true
    }
    /// Ctrl+A beside the field of an open card takes the messages it lies
    /// over and the words on it. Over none, as in a call, it takes the card's
    /// alone.
    pub(crate) fn pick_all_round_card(&mut self) {
        let messages = if self.social.open {
            self.talk_reachable() && self.pick_all_of(List::Private)
        } else {
            !self.room_in_call() && self.pick_all()
        };
        if !messages {
            self.pick_all_of(List::Card);
        } else if let Some(s) = &mut self.picked.selection {
            s.with_card = true;
        }
    }

    /// The button goes down over a list. False when it is not on words, and
    /// what is selected then stays, as in Chrome.
    pub(crate) fn pick_press(&mut self, list: List) -> bool {
        let now = self.picked.now;
        let Some(at) = self.pick_pointer(list) else {
            return false;
        };
        let count = self.clicks.count();
        let Some(words) = self
            .pick_page(list)
            .filter(|w| w.view().contains(at.0, at.1))
        else {
            return false;
        };
        let Some((i, found)) = words.find(at).filter(|(_, f)| f.under != Under::Beside) else {
            return false;
        };
        if self.shell.finger {
            // A finger selects nothing: held still it asks for the menu.
            self.picked.clear();
            return false;
        }
        let spot = (i, found.at);
        let on = words.hit(i, at);
        let (offset, _) = words.scrolled();
        let range = self.pick_range(list);
        // Shift goes on from a place in the same words.
        let same = self.picked.selection.as_ref().map(|s| s.list) == Some(list);
        let shift = self.picked.shift && same && range.is_some();
        let inside =
            !shift && count == 1 && range.is_some_and(|r| r.start < r.end && r.contains(&spot));
        let mut dragged = false;
        if found.under == Under::Covered {
            // Nothing is selected from under a spoiler.
            self.picked.clear();
        } else if shift {
            let by = self.picked.selection.as_ref().map_or(By::Letters, |s| s.by);
            let to = words.round(by, i, found.at);
            let moving = words.end(to.start)..words.end(to.end);
            if let Some(s) = &mut self.picked.selection {
                s.moving = moving;
                s.with_card = false;
            }
            dragged = true;
        } else if !inside {
            let by = [By::Letters, By::Words, By::Lines][usize::from(count) - 1];
            let round = words.round(by, i, found.at);
            self.picked.selection = self.pick_new(list, by, round.clone(), round);
        }
        self.picked.press = Some(Press {
            list,
            from: at,
            pointer: at,
            on,
            inside,
            dragged,
            offset,
            scrolled: now,
        });
        true
    }
    /// What the pointer does while a press on words is held, wherever it
    /// goes and whatever has come up over the list since. True when the
    /// selection changed.
    pub(crate) fn pick_follow(&mut self, event: &Event, now: u64) -> bool {
        self.picked.now = now;
        let Some(press) = &mut self.picked.press else {
            return false;
        };
        match event {
            Event::Move(x, y) => {
                press.pointer = (*x, *y);
                self.pick_reach()
            }
            Event::Up => self.pick_release(),
            Event::Down | Event::Blur => {
                self.picked.press = None;
                false
            }
            _ => false,
        }
    }
    /// The selection reaches for the pointer.
    fn pick_reach(&mut self) -> bool {
        let (Some(press), Some(s)) = (&self.picked.press, &self.picked.selection) else {
            return false;
        };
        let (list, by, at) = (s.list, s.by, press.pointer);
        let slip = (at.0 - press.from.0).abs().max((at.1 - press.from.1).abs());
        if !press.dragged && slip <= SLIP && (press.on.is_some() || press.inside) {
            return false;
        }
        if press.inside {
            // Chrome carries the words off then, which nothing here takes.
            if let Some(press) = &mut self.picked.press {
                press.dragged = true;
            }
            return false;
        }
        let Some(before) = self.pick_range(list) else {
            return false;
        };
        let Some(words) = self.pick_page(list) else {
            return false;
        };
        let view = words.view();
        let bottom = view.y + view.height as i32 - 1;
        let y = at.1.clamp(view.y, bottom.max(view.y));
        let Some((i, found)) = words.find((at.0, y)) else {
            return false;
        };
        // Beside a line's letters there is no word to take whole.
        let by = match by {
            By::Words if found.under != Under::Letters => By::Letters,
            by => by,
        };
        let to = words.round(by, i, found.at);
        let moving = words.end(to.start)..words.end(to.end);
        if let Some(s) = &mut self.picked.selection {
            s.moving = moving;
        }
        let after = self.pick_range(list);
        let grown = after.as_ref().is_some_and(|r| r.start < r.end);
        if let Some(press) = &mut self.picked.press {
            press.dragged |= grown;
        }
        after != Some(before)
    }
    /// The button comes up: a press that selected opens nothing, and one
    /// that did not opens only what it went down on.
    fn pick_release(&mut self) -> bool {
        let Some(press) = self.picked.press.take() else {
            return false;
        };
        if press.inside && !press.dragged {
            self.picked.clear();
        }
        let still = self.pick_page(press.list).is_some_and(|words| {
            let row = words.find(press.pointer).map(|(i, _)| i);
            row.and_then(|i| words.hit(i, press.pointer)) == press.on
        });
        if press.dragged || !still {
            if matches!(self.focus.pressed, Some(Control::RowAt(_))) {
                self.focus = Focus {
                    hovered: self.focus.hovered,
                    ..Focus::default()
                };
            }
            self.social.let_go();
            self.pick_let_go_of_thread();
            self.pick_let_go_of_card();
        }
        press.inside
    }
    /// Once for a frame: a pointer held beyond the edge scrolls the list
    /// under it, and the selection keeps up with a list that scrolls. True
    /// while there is further to go.
    pub(crate) fn pick_tick(&mut self, now: u64) -> bool {
        if let Some(s) = &self.picked.selection
            && self.pick_range(s.list).is_none()
        {
            // Its words changed or went, or the reader left.
            self.picked.clear();
            return true;
        }
        let (Some(press), Some(s)) = (&self.picked.press, &self.picked.selection) else {
            return false;
        };
        let (list, y, inside) = (s.list, press.pointer.1, press.inside);
        let Some(words) = self.pick_page(list).filter(|_| !inside) else {
            return false;
        };
        let view = words.view();
        let bottom = view.y + view.height as i32;
        let over = (y - view.y).min(0) + (y - bottom + 1).max(0);
        let (offset, most) = words.scrolled();
        let Some(press) = &mut self.picked.press else {
            return false;
        };
        let room = if over < 0 { offset > 0 } else { offset < most };
        if over == 0 || !room || !press.dragged {
            press.scrolled = now;
            let moved = std::mem::replace(&mut press.offset, offset) != offset;
            return moved && self.pick_reach();
        }
        let ms = (now.saturating_sub(press.scrolled) as i64).min(100);
        let delta = i64::from(over) * ms / FRAME_MS;
        if delta != 0 {
            press.scrolled = now;
            self.pick_scroll(list, delta);
            let offset = self.pick_page(list).map(|w| w.scrolled().0);
            if let Some(press) = &mut self.picked.press {
                press.offset = offset.unwrap_or_default();
            }
            self.pick_reach();
        }
        true
    }
    fn pick_scroll(&mut self, list: List, delta: i64) {
        self.stop_glide();
        match list {
            List::Front => {
                self.scroll_by(delta);
                self.refresh();
            }
            List::Private => self.scroll_talk(delta),
            List::Thread => self.pick_scroll_thread(delta),
            List::Card => self.pick_scroll_card(delta),
        }
    }
    /// The window has one selection: a field that is pressed, written in or
    /// come to by Tab ends this one, and so do words selected there and a
    /// right click on other words.
    pub(crate) fn pick_yield(&mut self, field: bool) {
        if self.picked.selection.is_none() || self.picked.press.is_some() {
            return;
        }
        let elsewhere = |list| {
            let words = self.pick_page(list)?;
            let at = self
                .pick_pointer(list)
                .filter(|&(x, y)| words.view().contains(x, y))?;
            let (i, found) = words.find(at).filter(|(_, f)| f.under != Under::Beside)?;
            let range = self.pick_range(list);
            Some(!range.is_some_and(|r| r.contains(&(i, found.at))))
        };
        let card = self.pointer.zip(self.card_rect());
        let on_card = card.is_some_and(|((x, y), r)| r.contains(x, y));
        // What lies under the card is out of the pointer's reach.
        let lists = match on_card {
            true => &[List::Card][..],
            false => &[List::Front, List::Private, List::Thread],
        };
        let gone = if field {
            self.ime_position().is_some() && !self.thread_on_stop()
        } else {
            lists.iter().any(|&list| elsewhere(list) == Some(true))
        };
        if gone {
            self.picked.clear();
        }
    }
    /// The pointer over a list's words.
    pub(crate) fn pick_cursor(&self, list: List) -> Cursor {
        let at = self.pick_pointer(list);
        let page = at.and_then(|at| Some((self.pick_page(list)?, at)));
        page.map_or(Cursor::Default, |(page, at)| page.cursor(at))
    }
    /// Whether words are being selected, which keeps the text beam
    /// wherever the pointer goes.
    pub(crate) fn pick_dragging(&self) -> bool {
        self.picked
            .press
            .as_ref()
            .is_some_and(|p| p.dragged && !p.inside)
    }
}
