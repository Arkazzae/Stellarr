//! `.reactions`: one chip per emoji under the message, wrapped at the
//! column, each one a toggle for your own reaction.
use super::*;

/// `.react-chip`: 24 px tall, 8 px inside on both ends, 5 px between the
/// emoji and its count, a one pixel border.
const CHIP: u32 = 24;
/// Between chips, across and down, and above the first row of them.
const GAP: i32 = 6;

/// A chip's width for `emoji` reacted `count` times. A server emoji is a
/// 16 px picture, a character is drawn at 13 px and the count at 12 px.
fn chip_width(emoji: &str, count: u32) -> u32 {
    let glyph = if custom_code(emoji).is_some() {
        16
    } else {
        width(emoji, 13)
    };
    glyph + width(&count.to_string(), 12) + 5 + 16 + 2
}

impl Row {
    /// The chips laid out from the top-left of the strip, wrapping at
    /// `column` as `flex-wrap` does.
    pub(crate) fn chip_layout(&self, column: u32) -> Vec<Rect> {
        let mut out = vec![];
        let (mut x, mut y) = (0i32, 0i32);
        for (emoji, count, _) in self.reactions() {
            let w = chip_width(emoji, count);
            if x > 0 && x + w as i32 > column as i32 {
                x = 0;
                y += CHIP as i32 + GAP;
            }
            out.push(Rect::new(x, y, w, CHIP));
            x += w as i32 + GAP;
        }
        out
    }
    /// The strip's height with the 6 px over it; none without reactions.
    pub(crate) fn chip_height(&self, column: u32) -> u32 {
        self.chip_layout(column)
            .last()
            .map_or(0, |r| GAP as u32 + (r.y + r.height as i32) as u32)
    }
}

impl ChatScene {
    /// Row `i`'s chips where they are drawn, under everything else in the
    /// entry.
    pub(crate) fn chip_rects(&self, i: usize) -> Vec<(Control, Rect)> {
        let Some(row) = self.room().messages.get(i) else {
            return vec![];
        };
        let g = &self.geometry;
        let column = g.column();
        let h = row.chip_height(column);
        if h == 0 {
            return vec![];
        }
        let x = g.viewport.x + g.padding() + 52;
        let top = self.row_y(i) + self.room().timeline.height(i) as i32
            - self.appearance.style.pad as i32
            - h as i32
            + GAP;
        row.chip_layout(column)
            .into_iter()
            .enumerate()
            .map(|(n, r)| {
                (
                    Control::ReactionChip(i, n as u8),
                    Rect::new(x + r.x, top + r.y, r.width, r.height),
                )
            })
            .collect()
    }
    /// `.react-chip`: raised, or tinted with the accent when one is yours;
    /// the pointer brings the stronger line and lifts it a pixel.
    pub(crate) fn paint_reaction_chips(&self, s: &mut Surface, i: usize) {
        let Some(row) = self.room().messages.get(i) else {
            return;
        };
        let chips = self.chip_rects(i).into_iter().map(|(c, r)| {
            let hot = self.focus.hovered == Some(c);
            (r, hot, self.focus.focused == Some(c))
        });
        self.paint_chips_of(s, row, chips)
    }
    /// `row`'s chips at their places, each with whether the pointer and
    /// the keyboard are on it, in either transcript.
    pub(crate) fn paint_chips_of(
        &self,
        s: &mut Surface,
        row: &Row,
        chips: impl Iterator<Item = (Rect, bool, bool)>,
    ) {
        // `--line-subtle`, `--line-strong` and `--accent-quiet`.
        let subtle = self.role_tint(4, 26);
        let strong = shell::mix(self.rail_tone(LINE), self.rail_tone(INK), 46);
        let quiet = shell::mix(self.rail_tone(BRAND), Color::rgba(0, 0, 0, 255), 110);
        for ((mut r, hot, ring), (emoji, count, mine)) in chips.zip(row.reactions()) {
            if hot {
                r.y -= 1;
            }
            s.rounded(r, 12, if mine { SOFT } else { PANEL });
            let line = if hot {
                strong
            } else if mine {
                quiet
            } else {
                subtle
            };
            s.border(r, 12, 1, line);
            if ring {
                self.rail_ring(s, r, 12, 0, false);
            }
            let mut x = r.x + 9;
            if custom_code(emoji).is_some() {
                let cell = Rect::new(x, r.y + 4, 16, 16);
                if !images::draw_emoji(s, &self.images.emoji, emoji, cell) {
                    s.rounded(cell, 4, OVER);
                }
                x += 16;
            } else {
                draw(s, x, r.y + 3, emoji, 13, INK);
                x += width(emoji, 13) as i32;
            }
            let color = if mine { INK } else { BODY };
            view::reaction_face().draw(s, x + 5, r.y + 4, &count.to_string(), color);
        }
    }
    /// `message.reactionCount`: the emoji and how many reacted with it.
    pub(crate) fn chip_name(&self, i: usize, n: u8) -> Option<String> {
        let row = self.room().messages.get(i)?;
        let (emoji, count, _) = row.reactions().nth(usize::from(n))?;
        Some(tr_fmt!(
            "{emoji}, liczba reakcji: {count}",
            "{emoji}, reactions: {count}",
            "{emoji}, Reaktionen: {count}"
        ))
    }
}
