//! `Tooltip`: the short dark note on a control.
use super::*;
use std::hash::Hash;
use stellarr_ui::text::LineBox;

const FACE: Face = Face::new(12, 400);

/// A note's place beside its anchor, the tip of its arrow and its lines.
pub(super) fn placed(anchor: Rect, text: &str, window: (u32, u32)) -> (Rect, i32, bool, Vec<&str>) {
    let lines: Vec<_> = FACE.wrap(text, 256 - 24).collect();
    let wide = lines.iter().map(|l| FACE.width(l)).max().unwrap_or(0) + 24;
    let tall = 16 * lines.len() as u32 + 12;
    // The arrow is as tall as its square and stands in the gap.
    let gap = 4 + 10;
    let above = anchor.y - gap;
    let below = window.1 as i32 - foot(anchor) - gap;
    let up = tall as i32 <= above || above >= below;
    let middle = anchor.x + anchor.width as i32 / 2;
    let x = (middle - wide as i32 / 2)
        .min(window.0 as i32 - wide as i32)
        .max(0);
    let y = if up {
        above - tall as i32
    } else {
        foot(anchor) + gap
    };
    let tip = middle.clamp(x + 5, x + wide as i32 - 5);
    (Rect::new(x, y, wide, tall), tip, up, lines)
}

impl Kit<'_> {
    /// The note `text` on `anchor`: above it, or below where only that has
    /// the room. When it appears is the scene's: 300 ms after the pointer
    /// came to rest, at once with the keyboard.
    pub fn tip(&self, s: &mut Surface, anchor: Rect, text: &str, window: (u32, u32)) {
        let (r, tip, up, lines) = placed(anchor, text, window);
        s.shadow(r, 10, 4, 14, self.tones.elev_pop);
        s.rounded(r, 10, INK);
        // A 10 px square on its corner, its middle 2 px inside the edge.
        let edge = if up { foot(r) - 2 } else { r.y + 2 };
        for i in 0..7 {
            let y = if up { edge + i } else { edge - i - 1 };
            s.fill(Rect::new(tip - (7 - i), y, 2 * (7 - i) as u32, 1), INK);
        }
        for (i, line) in lines.iter().enumerate() {
            let y = LineBox::centred_in(12, 1600, r.y + 6 + 16 * i as i32, 16);
            FACE.draw(s, r.x + 12, y, line, ROOM);
        }
    }
}

impl ChatScene {
    /// The web's `title`: `words` on what the pointer rests on, as long
    /// after it came there as a browser takes, and until it is pressed.
    /// Another `id` waits anew.
    pub(crate) fn title_note(&self, s: &mut Surface, id: impl Hash, at: Rect, words: &str) {
        if self.title_hushed(words) {
            return;
        }
        let shown = s.ease_in("title", id, 0., 1., FAST.after(500));
        if shown > 0. {
            let window = (self.geometry.w, self.geometry.h);
            let all = Rect::new(0, 0, window.0, window.1);
            s.group(Pose::faded(shown), all, |s| {
                self.kit(Place::Sheet, ROOM).tip(s, at, words, window)
            });
        }
    }
}
