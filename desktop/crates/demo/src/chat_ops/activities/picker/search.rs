//! The words of the picker's search and the place a press has among them.
use super::*;
use crate::editor::{Clicks, Under};
use stellarr_ui::text::{Face, in_input};

/// The search as it is painted.
pub(super) struct Line {
    pub face: Face,
    /// What is typed, with what an input method writes at the caret.
    pub words: String,
    /// The part of the field they are seen through.
    pub clip: Rect,
    /// Where the first letter stands: left of `clip` when a long text has
    /// moved for its caret to show.
    pub start: i32,
    pub y: i32,
    pub caret: Rect,
}

impl Picker {
    /// The words of the search, whose field stands in `r`.
    pub(super) fn line(&self, r: Rect, small: bool) -> Line {
        let face = Face::new(if small { 16 } else { 13 }, 400);
        let clip = Rect::new(r.x + 35, r.y, r.width.saturating_sub(48), r.height);
        let (before, after) = self.query.body.split_at(self.query.caret);
        let words = format!("{before}{}{after}", self.preedit);
        let stop = |at| face.caret_x(&words, at) as i32;
        let (at, wide) = (
            stop(self.query.caret + self.preedit.len()),
            stop(words.len()),
        );
        let room = clip.width as i32;
        let aside = if self.preedit.is_empty() {
            self.query.aside(at, wide, room)
        } else {
            (at + 2 - room).max(0)
        };
        let start = clip.x - aside;
        let y = r.y + in_input(face.size(), r.height);
        let caret = Rect::new(start + at, y, 1, face.size() + 4);
        Line {
            face,
            words,
            clip,
            start,
            y,
            caret,
        }
    }
    /// The button goes down in the search, or is held on from there: the
    /// caret goes under the pointer, or selects as far. What an input method
    /// still writes stays where it is.
    pub(super) fn point(&mut self, clicks: &mut Clicks, l: &Layout, x: i32, drag: bool) {
        let Some(r) = l.search.filter(|_| self.preedit.is_empty()) else {
            return;
        };
        let line = self.line(r, l.small);
        let into = x - line.start;
        let at = line.face.caret_at(&line.words, into.max(0) as u32);
        let past = line.face.caret_x(&line.words, at) as i32 > into;
        let under = Under::new(&self.query.body, 0, at, past).held(self.query.held());
        let to = clicks.point(&under, drag);
        self.query.pick(to)
    }
}
