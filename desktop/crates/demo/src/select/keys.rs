//! The arrows, Home, End, Page Up and Page Down with Shift carry on what is
//! selected, as a browser's do on a page: the end that moves goes by letters,
//! words, lines and pages, out of one message into the next, and the list
//! scrolls to it.
use super::*;
use crate::inline::select::{Span, Strip};
use crate::smooth::page_step;
use stellarr_ui::input::System;

impl Page<'_> {
    /// Walks the painted lines of row `i` until `visit` has had enough.
    fn strips(&self, i: usize, visit: &mut dyn FnMut(Strip) -> bool) {
        match self {
            Page::List(list) => {
                let row = &list.rows[i];
                row.strips(list.column, (list.size)(row, list.style), visit)
            }
            Page::Card(card) => card.words.strips(visit),
        }
    }
    fn spans(&self, i: usize) -> Vec<Span> {
        let mut spans = vec![];
        self.strips(i, &mut |strip| {
            spans.push(strip.span());
            true
        });
        spans
    }
    /// What `read` finds on line `n` of row `i`.
    fn on_line<T>(&self, i: usize, n: usize, read: impl Fn(&Strip) -> T) -> Option<T> {
        let (mut found, mut k) = (None, 0);
        self.strips(i, &mut |strip| {
            if k == n {
                found = Some(read(&strip));
            }
            k += 1;
            k <= n
        });
        found
    }
    fn words_end(&self, i: usize) -> At {
        match self {
            Page::List(list) => list.rows[i].words_end(),
            Page::Card(card) => card.words.words_end(),
        }
    }
    /// The next row with words after row `i`, or before it if `back`.
    fn row_beside(&self, i: usize, back: bool) -> Option<usize> {
        match self {
            Page::List(list) if back => (0..i).rev().find(|&j| list.rows[j].has_words()),
            Page::List(list) => list.after(i),
            Page::Card(_) => None,
        }
    }
    /// The place a letter or a word on from another, see
    /// [`Worded::place_beside`]. At the ends of the list it stays.
    fn beside(&self, (i, at): Spot, back: bool, word: Option<System>) -> Spot {
        let step = |i: usize, at| match self {
            Page::List(list) => list.rows[i].place_beside(at, back, word),
            Page::Card(card) => card.words.place_beside(at, back, word),
        };
        if let Some(at) = step(i, at) {
            return (i, at);
        }
        let Some(j) = self.row_beside(i, back) else {
            return (i, at);
        };
        let edge = match back {
            true => self.words_end(j),
            false => At::default(),
        };
        // On Windows a word further is where the next one begins.
        let further = word.is_some_and(|system| back || system != System::Windows);
        let at = if further { step(j, edge) } else { None };
        (j, at.unwrap_or(edge))
    }
    /// Where `key` takes the end at a place, and how far along the lines it
    /// keeps while it goes from one to another, `along` if it did before.
    fn led(
        &self,
        (i, at): Spot,
        key: Key,
        along: Option<i32>,
        system: System,
    ) -> Option<(Spot, Option<i32>)> {
        let back = leads_back(key);
        let to = match key {
            Key::Left | Key::Right => self.beside((i, at), back, None),
            Key::Far(Far::WordLeft | Far::WordRight) => self.beside((i, at), back, Some(system)),
            Key::Far(Far::Top) => self.all()?.start,
            Key::Far(Far::Bottom) => self.all()?.end,
            Key::PageUp | Key::PageDown => return self.page_beside((i, at), back, along),
            _ if !key.by_line() || key.erases() => return None,
            _ => {
                let spans = self.spans(i);
                let n = line_of(&spans, at);
                match key {
                    Key::Home => (i, spans.get(n)?.from),
                    Key::End => (i, spans.get(n)?.to),
                    _ => {
                        let along = match along {
                            Some(x) => x,
                            None => self.on_line(i, n, |strip| strip.along(at.byte))?,
                        };
                        let paragraph = matches!(key, Key::Far(_));
                        let to = self.line_beside(i, &spans, n, back, paragraph);
                        let to = match to {
                            Some((j, k)) => (j, self.on_line(j, k, |strip| strip.at_along(along))?),
                            // Past the last line is the end of the words.
                            None if back => self.all()?.start,
                            None => self.all()?.end,
                        };
                        return Some((to, Some(along)));
                    }
                }
            }
        };
        Some((to, None))
    }
    /// The line after line `n` of row `i`, or before it if `back`; the
    /// nearest of another `paragraph` if that is asked for.
    fn line_beside(
        &self,
        i: usize,
        spans: &[Span],
        n: usize,
        back: bool,
        paragraph: bool,
    ) -> Option<(usize, usize)> {
        let begins = |k: &usize| !paragraph || spans[*k].begins;
        let own = match back {
            true => (0..=n).rev().find(begins).and_then(|k| k.checked_sub(1)),
            false => (n + 1..spans.len()).find(begins),
        };
        if let Some(k) = own {
            return Some((i, k));
        }
        let j = self.row_beside(i, back)?;
        let last = if back { self.spans(j).len() } else { 1 };
        Some((j, last.checked_sub(1)?))
    }
    /// The place a page on from another, as far `along` its line. As in
    /// Chrome that is the last line whose middle a page of the view reaches,
    /// and none when the next one is further, past a tall picture.
    fn page_beside(
        &self,
        (i, at): Spot,
        back: bool,
        along: Option<i32>,
    ) -> Option<(Spot, Option<i32>)> {
        let middle = |i, line: &Span| self.words_top(i) + line.y + line.height as i32 / 2;
        let mut spans = self.spans(i);
        let (mut row, mut n) = (i, line_of(&spans, at));
        let from = middle(row, spans.get(n)?);
        let along = match along {
            Some(x) => x,
            None => self.on_line(i, n, |strip| strip.along(at.byte))?,
        };
        let page = page_step(self.view().height);
        let mut last = None;
        while let Some((j, k)) = self.line_beside(row, &spans, n, back, false) {
            if j != row {
                spans = self.spans(j)
            }
            (row, n) = (j, k);
            let gone = (middle(row, spans.get(n)?) - from).abs();
            if i64::from(gone) > page {
                let (j, k) = last?;
                let to = self.on_line(j, k, |strip| strip.at_along(along))?;
                return Some(((j, to), Some(along)));
            }
            last = Some((row, n));
        }
        let all = self.all()?;
        Some((if back { all.start } else { all.end }, Some(along)))
    }
    /// Where the words of row `i` start in the window.
    fn words_top(&self, i: usize) -> i32 {
        match self {
            Page::List(list) => list.row_top(i),
            Page::Card(card) => card.top,
        }
    }
    /// How far the page has to scroll for the line with a place to be seen.
    fn off(&self, (i, at): Spot) -> Option<i32> {
        let spans = self.spans(i);
        let line = spans.get(line_of(&spans, at))?;
        let (view, top) = (self.view(), self.words_top(i) + line.y);
        let tall = line.height as i32;
        Some(into_view(view.y, view.height as i32, top, tall))
    }
}
/// The line that a place is on, by its number.
fn line_of(spans: &[Span], at: At) -> usize {
    let on = spans.iter().rposition(|line| line.from <= at);
    on.unwrap_or(0)
}
/// Whether the key goes towards the start of the words.
fn leads_back(key: Key) -> bool {
    matches!(key.near(), Key::Left | Key::Up | Key::Home | Key::PageUp)
}

impl ChatScene {
    /// Whether the arrows with Shift are for what is selected: something is,
    /// in sight, and no field has the keyboard.
    pub(crate) fn pick_has_keys(&self) -> bool {
        let Some(s) = &self.picked.selection else {
            return false;
        };
        if self.tools.is_open() || self.appearance.open {
            return false;
        }
        let field = if self.shell.card.is_some() {
            self.profile_ime().is_some()
        } else if s.list == List::Thread && self.thread_field_keys() {
            // A press on the thread's words leaves its field the keyboard for
            // what is typed next.
            self.gifs.open() || self.emoji.field().is_some() || self.command_ime().is_some()
        } else {
            self.typing()
        };
        !field && (s.keyed || self.pick_chosen(s.list).is_some())
    }
    /// An arrow, Home, End, Page Up or Page Down with Shift carries on what
    /// is selected.
    pub(crate) fn pick_extend(&mut self, event: &Event) -> bool {
        self.pick_extend_as(event, System::HERE)
    }
    pub(super) fn pick_extend_as(&mut self, event: &Event, system: System) -> bool {
        let key = match event {
            Event::Extend(key) => *key,
            // They come as without Shift, since no field takes them.
            Event::Key(key @ (Key::PageUp | Key::PageDown)) if self.picked.shift => *key,
            _ => return false,
        };
        if !self.pick_has_keys() {
            return false;
        }
        let Some((selection, off)) = self.pick_led(key, system) else {
            return false;
        };
        let list = selection.list;
        self.picked.selection = Some(selection);
        if off != 0 {
            self.pick_scroll(list, off.into());
        }
        true
    }
    /// The selection as `key` leaves it, and how far the list has to scroll
    /// for the end that moved to be seen.
    fn pick_led(&self, key: Key, system: System) -> Option<(Selection, i32)> {
        let s = self.picked.selection.as_ref()?;
        let range = self.pick_range(s.list)?;
        let page = self.pick_page(s.list)?;
        let upward = if system == System::Mac && !s.keyed {
            // There the mouse gives a selection no direction: the first key
            // moves the end on its own side.
            leads_back(key)
        } else {
            page.spot(&s.moving.start)? < page.spot(&s.fixed.start)?
        };
        let (from, at) = match upward {
            true => (range.end, range.start),
            false => (range.start, range.end),
        };
        let (to, along) = page.led(at, key, s.along, system)?;
        let selection = Selection {
            keyed: true,
            along,
            ..self.pick_new(s.list, By::Letters, from..from, to..to)?
        };
        Some((selection, page.off(to)?))
    }
}
