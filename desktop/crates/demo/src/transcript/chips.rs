//! `.reactions`: one chip per emoji under the message, wrapped at the
//! column, each one a toggle for your own reaction.
use super::*;
use std::cell::Cell;
use stellarr_client::Reaction;
use stellarr_ui::motion::{FAST, Keyframes, Pose, STANDARD};
use stellarr_ui::text::LineBox;

/// `.react-chip`: 24 px tall, 8 px inside on both ends, 5 px between the
/// emoji and its count, a one pixel border.
const CHIP: u32 = 24;
/// The same for a finger.
const CHIP_TOUCH: u32 = 44;
/// Between chips, across and down, and above the first row of them.
const GAP: i32 = 6;
/// `reactPop`: a chip whose count changed.
const POP: Keyframes<f32> = Keyframes::new(240, STANDARD, 1., &[(0., 0.6), (0.6, 1.15), (1., 1.)]);

/// A chip that pops: its emoji, and since when it has been drawn so.
pub(crate) type Pop = (String, Cell<Option<u64>>);
/// The chips that pop as a message's reactions change: those with another
/// count. The first ones a message gets do not.
pub(crate) fn popped(before: &[Reaction], now: &[Reaction]) -> Vec<Pop> {
    if before.is_empty() {
        return vec![];
    }
    let was = |emoji: &str| before.iter().find(|r| r.emoji == emoji).map(|r| r.count);
    now.iter()
        .filter(|r| was(&r.emoji) != Some(r.count))
        .map(|r| (r.emoji.clone(), Cell::new(None)))
        .collect()
}

/// A chip's width for `emoji` reacted `count` times. A server emoji is a
/// 16 px picture, a character is drawn at 13 px and the count at 12 px.
fn chip_width(emoji: &str, count: u32) -> u32 {
    let glyph = if custom_code(emoji).is_some() {
        16
    } else {
        width(emoji, 13)
    };
    glyph + view::reaction_face().width(&count.to_string()) + 5 + 16 + 2
}

impl Row {
    /// How large the chip of `emoji` is drawn while it pops.
    fn pop(&self, s: &mut Surface, emoji: &str) -> f32 {
        let pops = self.remote.as_ref().map_or(&[][..], |m| m.pops.as_slice());
        let Some((_, since)) = pops.iter().find(|(e, _)| e == emoji) else {
            return 1.;
        };
        since.set(since.get().or(s.now()));
        since.get().map_or(1., |at| s.play_from(at, &POP))
    }
    /// The chips laid out from the top-left of the strip, wrapping at
    /// `column` as `flex-wrap` does.
    pub(crate) fn chip_layout(&self, column: u32, style: Type) -> Vec<Rect> {
        let tall = if style.coarse { CHIP_TOUCH } else { CHIP };
        let mut out = vec![];
        let (mut x, mut y) = (0i32, 0i32);
        for (emoji, count, _) in self.reactions() {
            let w = chip_width(emoji, count);
            if x > 0 && x + w as i32 > column as i32 {
                x = 0;
                y += tall as i32 + GAP;
            }
            out.push(Rect::new(x, y, w, tall));
            x += w as i32 + GAP;
        }
        out
    }
    /// The strip's height with the 6 px over it; none without reactions.
    pub(crate) fn chip_height(&self, column: u32, style: Type) -> u32 {
        self.chip_layout(column, style)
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
        let (column, style) = (g.column(), self.appearance.style);
        let h = row.chip_height(column, style);
        if h == 0 {
            return vec![];
        }
        let x = g.viewport.x + g.padding() + 52;
        let top =
            self.row_y(i) + self.room().timeline.height(i) as i32 - style.pad as i32 - h as i32
                + GAP;
        row.chip_layout(column, style)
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
    /// `.react-chip`: raised, or tinted and edged with the accent when one
    /// is yours; the pointer brings the others a stronger line and lifts
    /// any of them a pixel.
    pub(crate) fn paint_reaction_chips(&self, s: &mut Surface, i: usize) {
        let Some(row) = self.room().messages.get(i) else {
            return;
        };
        let chips = self.chip_rects(i).into_iter().map(|(c, r)| {
            let hot = self.focus.hovered == Some(c);
            (r, hot, self.focus.focused == Some(c))
        });
        self.paint_chips_of(s, row, row.key(Source::Channel, self.active, i), chips)
    }
    /// `row`'s chips at their places, each with whether the pointer and
    /// the keyboard are on it, in either transcript.
    pub(crate) fn paint_chips_of(
        &self,
        s: &mut Surface,
        row: &Row,
        key: EntryKey,
        chips: impl Iterator<Item = (Rect, bool, bool)>,
    ) {
        let tones = &self.appearance.tones;
        for ((mut r, hot, ring), (emoji, count, mine)) in chips.zip(row.reactions()) {
            let line = match (mine, hot) {
                (true, _) => tones.accent_quiet,
                (false, true) => tones.line_strong,
                (false, false) => tones.line_subtle,
            };
            let line = s.ease("chip-line", (key, emoji), line, FAST);
            let ground = if mine { SOFT } else { PANEL };
            let ground = s.ease("chip-ground", (key, emoji), ground, FAST);
            let lift = if hot { -1. } else { 0. };
            let lift = s.ease("chip-lift", (key, emoji), lift, FAST);
            let size = row.pop(s, emoji);
            let pose = if size != 1. {
                Pose::REST.scaled(size)
            } else if lift == -1. {
                r.y -= 1;
                Pose::REST
            } else {
                Pose::REST.moved(0., lift)
            };
            s.group(pose, r, |s| {
                s.rounded(r, 12, ground);
                s.border(r, 12, 1, line);
                if ring {
                    self.rail_ring(s, r, 12, 2, false);
                }
                let mut x = r.x + 9;
                // What a finger's chip has over and under a plain one.
                let y = r.y + (r.height - CHIP) as i32 / 2;
                if custom_code(emoji).is_some() {
                    let cell = Rect::new(x, y + 4, 16, 16);
                    if !images::draw_emoji(s, &self.images.emoji, emoji, cell) {
                        s.rounded(cell, 4, OVER);
                    }
                    x += 16;
                } else {
                    draw(s, x, LineBox::centred(13, y, CHIP), emoji, 13, INK);
                    x += width(emoji, 13) as i32;
                }
                let color = if mine { INK } else { BODY };
                view::reaction_face().draw(s, x + 5, y + 4, &count.to_string(), color);
            });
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
