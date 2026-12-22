//! Code cells after web CodeCells: one digits-only value shown a digit per
//! cell, the next empty cell ringed while the row has focus, and a wider gap
//! in the middle, as authenticator apps show the code. Typing, paste and
//! Backspace edit the single value; the caller keeps it digits only.
use super::*;
use crate::controls::{Kit, State, Well};
use stellarr_ui::text::{LineBox, mono};

pub(super) const HEIGHT: i32 = 54;
pub(super) const COUNT: usize = 6;
const DIGIT: u32 = 22;

/// Six equal columns 8 px apart; the fourth cell gives 10 px of its own to
/// the gap before it.
pub(super) fn rects(r: Rect) -> [Rect; COUNT] {
    let count = COUNT as i32;
    let cell = r.width as i32 - 8 * (count - 1);
    let edge = |i: i32| r.x + (cell * i + count / 2) / count + 8 * i;
    std::array::from_fn(|i| {
        let extra = if i == COUNT / 2 { 10 } else { 0 };
        let (from, to) = (edge(i as i32) + extra, edge(i as i32 + 1) - 8);
        Rect::new(from, r.y, (to - from).max(1) as u32, r.height)
    })
}

/// The cell the next digit after `value` goes in.
pub(super) fn next(r: Rect, value: &str) -> Rect {
    rects(r)[value.chars().count().min(COUNT - 1)]
}

pub(super) fn paint(s: &mut Surface, kit: &Kit, r: Rect, value: &str, focus: bool, invalid: bool) {
    let current = value.chars().count().min(COUNT - 1);
    let digits = value.chars().map(Some).chain(std::iter::repeat(None));
    for (i, (cell, digit)) in rects(r).into_iter().zip(digits).enumerate() {
        // The next cell keeps its ring among refused ones.
        let state = State {
            focus: focus && i == current,
            ..Default::default()
        };
        kit.field(s, cell, Well::Auth, state, invalid && !state.focus);
        if let Some(d) = digit {
            let mut buffer = [0; 4];
            let d = d.encode_utf8(&mut buffer);
            let x = cell.x + (cell.width as i32 - mono::width(d, DIGIT) as i32) / 2;
            let y = LineBox::centred(DIGIT, cell.y, cell.height);
            mono::draw(s, x, y, d, DIGIT, INK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cells_fill_the_row_and_split_in_the_middle() {
        for width in [280, 283, 392] {
            let r = Rect::new(20, 0, width, HEIGHT as u32);
            let cells = rects(r);
            let end = |i: usize| cells[i].x + cells[i].width as i32;
            assert_eq!((cells[0].x, end(5)), (20, 20 + width as i32));
            assert_eq!(cells[3].x - end(2), 18);
            assert_eq!(cells[1].x - end(0), 8);
            // Only the fourth is narrower.
            assert!(cells[3].width < cells[2].width - 8);
            assert!(cells[4].width.abs_diff(cells[2].width) <= 1);
        }
    }
}
