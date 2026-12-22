//! A field that holds code (`ComposerCodeLayers`): the lines' numbers, which
//! stay beside the code as it turns aside, the code in its colours, and over
//! them what the browser draws of the field: the selection, the caret and
//! the bars.
use super::*;
use crate::inline::{CodeRow, draw_inked, inked};
use crate::shell::Bar;
use stellarr_ui::motion::Pose;

/// Between the numbers and the code, in tenths of a cell.
const APART: i64 = 14;
/// The selection lets 34 % of the accent over the letters.
const PICKED: u8 = 87;

impl ChatScene {
    pub(super) fn paint_code_field(
        &self,
        s: &mut Surface,
        r: Rect,
        draft: &Draft,
        hand: Hand,
        hint: &str,
        focused: bool,
    ) {
        let ime = if focused { self.preedit.as_str() } else { "" };
        let l = draft.layout(r, hand);
        let read = draft.read();
        let (own, ahead) = (hand.own, hand.code.unwrap_or_default());
        let cell = mono::run_advance("0", own) as i64;
        let first = l.first(r);
        let shown = hand.shown(l.scroll, r.height, l.lines.len());
        if read.numbered() {
            let gutter = read.gutter(own);
            let left = r.x - (gutter / 64) as i32;
            let area = Rect::new(left, r.y, (r.x - left) as u32, r.height);
            let end = 64 * i64::from(left) + gutter - APART * cell / 10;
            s.with_clip(area, |s| {
                s.group(Pose::faded(0.65), area, |s| {
                    for n in shown.clone() {
                        let number = (n + 1).to_string();
                        let x = end - mono::run_advance(&number, own) as i64;
                        mono::draw_run(s, x, hand.line_box(first, n), &number, own, DIM);
                    }
                })
            });
        }
        // What an input method composes stands in the field's own letters.
        let colours = (read.numbered() && ime.is_empty()).then(|| draft.colours());
        let colours = colours.as_ref().map_or(&[][..], |colours| &colours[..]);
        let start = 64 * i64::from(r.x - l.aside) + ahead;
        s.with_clip(r, |s| {
            if draft.body.is_empty() && ime.is_empty() {
                hand.face
                    .draw_run(s, start, hand.line_box(first, 0), hint, DIM);
            }
            for n in shown.clone() {
                let range = l.lines[n].clone();
                let y = hand.line_box(first, n);
                if n == l.current && !ime.is_empty() {
                    let (a, b) = draft.body[range.clone()].split_at(draft.caret - range.start);
                    let from = r.x - l.aside + l.x;
                    let to = from + hand.measure(ime) as i32;
                    mono::draw_run(s, start, y, a, own, BODY);
                    mono::draw(s, from, y, ime, own, BODY);
                    mono::draw(s, to, y, b, own, BODY);
                    let (top, tall) = hand.caret(first, n, s.scale());
                    let line = Rect::new(from, top + tall as i32 - 1, (to - from) as u32, 1);
                    s.fill(line, BODY);
                    continue;
                }
                let (top, next) = (first + hand.top(n), first + hand.top(n + 1));
                let height = (next - top) as u32;
                let row = CodeRow {
                    y,
                    size: own,
                    // The letters' baseline, which comments lean about.
                    base: top + (height + own * 7 / 10) as i32 / 2,
                    band: (top, height),
                };
                let parts = inked(&draft.body, range, colours, start, &row, r);
                draw_inked(s, &parts, &row, |kind| self.appearance.tones.syntax(kind));
            }
        });
        let port = Rect::new(r.x, r.y, l.port.0.max(0) as u32, l.port.1.max(0) as u32);
        let sel = draft.selection();
        let lit = focused && sel.is_empty() && self.caret_lit(s);
        s.with_clip(port, |s| {
            if focused && !sel.is_empty() {
                let ink = self.role_tint(7, PICKED);
                for n in shown {
                    let range = l.lines[n].clone();
                    if sel.end < range.start || sel.start > range.end {
                        continue;
                    }
                    let line = &draft.body[range.clone()];
                    let edge = |at: usize| {
                        let at = at.clamp(range.start, range.end) - range.start;
                        r.x - l.aside + hand.reach(line, at)
                    };
                    let from = edge(sel.start);
                    // A line break that is selected shows as a space.
                    let past = if sel.end > range.end {
                        (cell + 32) as i32 / 64
                    } else {
                        0
                    };
                    let wide = (edge(sel.end) + past - from).max(0) as u32;
                    let (top, next) = (first + hand.top(n), first + hand.top(n + 1));
                    s.fill(Rect::new(from, top, wide, (next - top) as u32), ink);
                }
            }
            if lit {
                let (top, tall) = hand.caret(first, l.current, s.scale());
                let caret = l.x + hand.measure(ime) as i32;
                let x = l.left(r, l.current, caret) + caret;
                let x = x.min(port.x + port.width as i32 - 1);
                s.fill(Rect::new(x, top, 1, tall), INK)
            }
        });
        s.with_clip(r, |s| {
            let along = Rect::new(r.x, r.y, r.width, port.height);
            scroll_mark(s, along, l.high, l.scroll);
            if l.most(true) > 0 {
                // The bar at the side, with right and down swapped.
                let view = Rect::new(r.y, r.x, r.height, port.width);
                let (tall, at) = (l.wide, l.aside);
                let mark = Bar { view, tall, at }.mark();
                s.fill(Rect::new(mark.y, mark.x, mark.height, mark.width), LINE)
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(body: &str) -> Draft {
        let mut draft = Draft::kept(body);
        draft.code.on = true;
        draft
    }
    fn hand(draft: &Draft) -> Hand {
        Hand::PLAIN.source(draft, false)
    }

    /// A long line does not break: the field turns aside to its caret, and
    /// both bars take their room from the other way.
    #[test]
    fn a_long_line_turns_the_field_aside() {
        let mut draft = code(&"0".repeat(60));
        let h = hand(&draft);
        let r = Rect::new(100, 20, 200, h.grown_code(&draft, 200, 900, 900));
        assert_eq!(r.height, h.tall(1) + BAR);
        let l = draft.layout(r, h);
        assert_eq!((l.lines.len(), l.port), (1, (200, h.tall(1) as i32)));
        assert_eq!(l.aside, l.x + 1 - 200, "the caret is at the edge");
        // The wheel leaves the caret behind, and a key brings it back.
        assert!(draft.roll(r, h, -10_000, true));
        assert!(!draft.roll(r, h, 50, false), "one line fits");
        assert_eq!(draft.layout(r, h).aside, 0);
        draft.move_key(Key::Left, false);
        assert!(draft.layout(r, h).aside > 0);
        // A press finds the letter that is under it now.
        let (cell, aside) = (mono::run_advance("0", 13) as i32, draft.layout(r, h).aside);
        draft.point(r, h, r.x + 50, r.y, false);
        let under = (64 * (aside + 50) + cell / 2) / cell;
        assert!(draft.caret.abs_diff(under as usize) <= 1);
    }

    #[test]
    fn a_tab_goes_to_the_next_stop_of_two_cells() {
        let draft = code("\ta\tb");
        let h = hand(&draft);
        let cells = |n: i64| {
            let cell = mono::run_advance("0", 13) as i64;
            crate::inline::px(h.code.unwrap() + n * cell)
        };
        let ends = [0, 1, 2, 3, 4].map(|at| h.reach(&draft.body, at));
        assert_eq!(ends, [0, 2, 3, 4, 5].map(cells));
        for (at, x) in ends.into_iter().enumerate() {
            assert_eq!(h.index(&draft.body, x.max(0) as u32), at);
        }
    }

    #[test]
    fn code_of_thousands_of_lines_has_no_numbers() {
        let few = code(&"a\n".repeat(120));
        // 121 lines: three digits and what parts them from the code.
        let cell = mono::run_advance("0", 13) as i64;
        assert_eq!(few.read().gutter(13), 3 * cell + 14 * cell / 10);
        let one = code("");
        assert_eq!(one.read().gutter(13), 4 * cell);
        let many = code(&"a\n".repeat(5000));
        assert!(!many.read().numbered());
        assert_eq!(many.read().gutter(13), 0);
    }

    #[test]
    fn the_field_of_code_grows_as_the_web_lets_it() {
        let tall = |lines: usize, window| {
            let draft = code(&vec!["a"; lines].join("\n"));
            hand(&draft).grown_code(&draft, 400, window, u32::MAX)
        };
        assert_eq!([1, 2, 5].map(|n| tall(n, 900)), [21, 42, 104]);
        assert_eq!(tall(40, 900), 250);
        // A third of the window with the head.
        assert_eq!(tall(40, 600), 158);
        assert_eq!(tall(40, 90), 21, "a line always shows");
    }
}
