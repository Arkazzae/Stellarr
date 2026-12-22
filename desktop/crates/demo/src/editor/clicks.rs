//! Clicks in a field, as in a browser: a press puts the caret down and a drag
//! picks from there, by words once a second press came close to the first, and
//! by lines after a third.
use super::*;

/// Presses this close in time and place count on, as in Chrome.
const AGAIN: u64 = 500;
const NEAR: i32 = 2;

/// Which in a row the last press in the window was, and what it took. Where a
/// selection goes it says as two places: where it begins, and its caret.
#[derive(Default)]
pub(crate) struct Clicks {
    last: Option<(u64, (i32, i32))>,
    count: u8,
    took: Range<usize>,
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
        }
    }
    pub fn masked(self, masked: bool) -> Self {
        Self { masked, ..self }
    }
}

impl Clicks {
    pub fn hear(&mut self, e: &Event, pointer: Option<(i32, i32)>, now: u64) {
        if !matches!(e, Event::Down) {
            return;
        }
        let near = |a: i32, b: i32| (a - b).abs() <= NEAR;
        let last = self.last.zip(pointer);
        let on = last.is_some_and(|((then, a), b)| {
            now.saturating_sub(then) <= AGAIN && near(a.0, b.0) && near(a.1, b.1)
        });
        self.count = if on { (self.count + 1).min(3) } else { 1 };
        self.last = pointer.map(|at| (now, at));
    }
    /// The last press was not the first in a row.
    pub fn again(&self) -> bool {
        self.count > 1
    }
    fn takes(&self, u: &Under) -> Range<usize> {
        match self.count {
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
    /// A press there.
    pub fn press(&mut self, u: &Under) -> (usize, usize) {
        self.took = self.takes(u);
        (self.took.start, self.took.end)
    }
    /// The pointer went on there from the last press, which never lets go of
    /// what it took.
    pub fn drag(&self, u: &Under) -> (usize, usize) {
        let (took, here) = (&self.took, self.takes(u));
        if here.start < took.start {
            (took.end, here.start)
        } else {
            (took.start, here.end.max(took.end))
        }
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
        Under::new(&self.body, from, from + at, hand.reach(line, at) > past)
    }
    /// Selects from one place to the other, which gets the caret. Something
    /// may have been typed since they were found.
    pub(crate) fn pick(&mut self, (from, to): (usize, usize)) {
        if self.body.is_char_boundary(from) && self.body.is_char_boundary(to) {
            self.jump(from, false);
            self.jump(to, true);
        }
    }
}

#[cfg(test)]
mod tests;
