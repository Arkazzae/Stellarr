//! Clicks in a field, as in a browser: a press puts the caret down and a drag
//! picks from there, by words once a second press came close to the first, and
//! by lines after a third.
use super::*;

/// Presses this close in time and place count on, as in Chrome.
const AGAIN: u64 = 500;
const NEAR: i32 = 2;
/// How long a drag held still waits before it goes on.
const STILL: u64 = 50;

/// Which in a row the last press in the window was, and what it took. Where a
/// selection goes it says as two places: where it begins, and its caret.
#[derive(Default)]
pub(crate) struct Clicks {
    /// Where the pointer is in the window, whatever has it.
    at: Option<(i32, i32)>,
    last: Option<(u64, (i32, i32))>,
    count: u8,
    /// Shift is held, and a press goes on from what is selected.
    shift: bool,
    took: Range<usize>,
    /// What it goes on by: letters after one press, words after two and lines
    /// after three.
    by: u8,
    /// When the window was last given anything.
    heard: u64,
    /// Where the drag that is held led last, and whether it was new.
    led: Option<(usize, usize)>,
    further: bool,
}
/// What of a field is under the pointer.
pub(crate) struct Under<'a> {
    /// What the field shows.
    body: &'a str,
    /// The place in it that the pointer is nearest to.
    at: usize,
    /// Where the letter it is on begins.
    letter: usize,
    /// Dots stand for the letters, and are one word.
    masked: bool,
    /// Where what is selected in it begins, and its caret.
    held: Option<(usize, usize)>,
}
impl<'a> Under<'a> {
    /// The pointer is nearest to byte `at` of `body`, on the line that begins
    /// at `from`, or `past` it: on the letter before.
    pub fn new(body: &'a str, from: usize, at: usize, past: bool) -> Self {
        let letters = &body[from..at];
        let letter = letters.grapheme_indices(true).next_back();
        Self {
            body,
            at,
            letter: match letter {
                Some((i, _)) if past => from + i,
                _ => at,
            },
            masked: false,
            held: None,
        }
    }
    /// What is `held` selected goes on under a press with Shift.
    pub fn held(self, held: (usize, usize)) -> Self {
        let held = Some(held);
        Self { held, ..self }
    }
    pub fn masked(self, masked: bool) -> Self {
        Self { masked, ..self }
    }
}

impl Clicks {
    /// Everything the window is given, before anything takes it.
    pub fn hear(&mut self, e: &Event, now: u64) {
        (self.heard, self.further) = (now, false);
        match e {
            Event::Move(x, y) => self.at = Some((*x, *y)),
            Event::Leave | Event::Blur => self.at = None,
            Event::Up => self.led = None,
            Event::Down => {
                self.led = None;
                let near = |a: i32, b: i32| (a - b).abs() <= NEAR;
                let last = self.last.zip(self.at);
                let on = last.is_some_and(|((then, a), b)| {
                    now.saturating_sub(then) <= AGAIN && near(a.0, b.0) && near(a.1, b.1)
                });
                self.count = if on { (self.count + 1).min(3) } else { 1 };
                self.last = self.at.map(|at| (now, at));
            }
            // What a key presses is pressed for the first time.
            Event::Key(_) | Event::Text(_) => self.count = 1,
            _ => {}
        }
    }
    pub fn hold_shift(&mut self, held: bool) {
        self.shift = held
    }
    /// The next press is the first in a row.
    pub fn forget(&mut self) {
        self.last = None
    }
    /// Which in a row the last press was, up to the third.
    pub fn count(&self) -> u8 {
        self.count.max(1)
    }
    /// The last press was not the first in a row.
    pub fn again(&self) -> bool {
        self.count > 1
    }
    fn takes(&self, u: &Under) -> Range<usize> {
        match self.by {
            0 | 1 => u.at..u.at,
            2 if !u.masked => word_at(u.body, u.letter),
            _ => {
                let (before, after) = u.body.split_at(u.at);
                let from = before.rfind('\n').map_or(0, |i| i + 1);
                let to = after.find('\n').map_or(u.body.len(), |i| u.at + i + 1);
                from..to
            }
        }
    }
    /// A press there. With Shift it is a drag that goes on from what is
    /// selected, by words where that is how it was made.
    pub fn press(&mut self, u: &Under) -> (usize, usize) {
        if let Some((from, caret)) = u.held.filter(|_| self.shift) {
            let Range { start, end } = self.took;
            if !(from == start && caret >= end || from == end && caret <= start) {
                (self.took, self.by) = (from..from, 1);
            }
            return self.drag(u);
        }
        self.by = self.count;
        self.took = self.takes(u);
        (self.took.start, self.took.end)
    }
    /// The pointer went on there from the last press, which never lets go of
    /// what it took.
    pub fn drag(&mut self, u: &Under) -> (usize, usize) {
        let (took, here) = (&self.took, self.takes(u));
        let to = if here.start < took.start {
            (took.end, here.start)
        } else {
            (took.start, here.end.max(took.end))
        };
        self.further = self.led.replace(to) != Some(to);
        to
    }
    /// Whether the drag that is held may lead on by itself. Past the edge of
    /// a field the caret brings in what follows, so the same place is on
    /// other words then, until the last.
    pub fn leads_on(&self) -> bool {
        self.further
    }
    /// The move that leads it on, once it is time.
    pub fn next_move(&self, now: u64) -> Option<Event> {
        let due = self.further && now.saturating_sub(self.heard) >= STILL;
        let (x, y) = self.at.filter(|_| due)?;
        Some(Event::Move(x, y))
    }
    /// The one or the other.
    pub fn point(&mut self, u: &Under, drag: bool) -> (usize, usize) {
        if drag { self.drag(u) } else { self.press(u) }
    }
}

impl Draft {
    /// What is at `(x, y)` in the field in `r`.
    pub(crate) fn under(&self, r: Rect, hand: Hand, (x, y): (i32, i32)) -> Under<'_> {
        let l = self.layout(r, hand);
        let i = l.at(r, y);
        let (from, line) = (l.lines[i].start, &self.body[l.lines[i].clone()]);
        let past = (x - l.left(r, i, l.x)).max(0);
        let at = hand.index(line, past as u32);
        let past = hand.reach(line, at) > past;
        Under::new(&self.body, from, from + at, past).held(self.held())
    }
    /// The button goes down `into` pixels past where the words begin in a
    /// field of one line written in `face`, or is held on there from the last
    /// press.
    pub(crate) fn point_along(&mut self, clicks: &mut Clicks, face: Face, into: i32, drag: bool) {
        let at = face.caret_at(&self.body, into.max(0) as u32);
        let past = face.caret_x(&self.body, at) as i32 > into;
        let under = Under::new(&self.body, 0, at, past).held(self.held());
        let to = clicks.point(&under, drag);
        self.pick(to)
    }
    /// Where what is selected begins, which is the caret when nothing is, and
    /// the caret.
    pub(crate) fn held(&self) -> (usize, usize) {
        (self.anchor.unwrap_or(self.caret), self.caret)
    }
    /// Selects from one place to the other, which gets the caret. Something
    /// may have been typed since they were found.
    pub(crate) fn pick(&mut self, (from, to): (usize, usize)) {
        if self.body.is_char_boundary(from) && self.body.is_char_boundary(to) {
            self.jump(from, false);
            if to != from {
                self.jump(to, true);
            }
        }
    }
    /// The button goes down at `at` in the field in `r`, or is held on there
    /// from the last press. A bar of the field takes the press, and what is
    /// dragged from it.
    pub(crate) fn point(
        &mut self,
        clicks: &mut Clicks,
        (r, hand): (Rect, Hand),
        at: (i32, i32),
        drag: bool,
    ) {
        if !self.pull(r, hand, at, drag) {
            let to = clicks.point(&self.under(r, hand, at), drag);
            self.pick(to)
        }
    }
}

#[cfg(test)]
mod tests;
