//! `.reactions`: one chip per emoji under the message, wrapped at the
//! column, each one a toggle for your own reaction.
use super::*;
use std::cell::Cell;
use stellarr_client::Reaction;
use stellarr_ui::motion::{FAST, Keyframes, Pose, STANDARD};
use stellarr_ui::text::{Face, LineBox};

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

/// How wide `emoji` is in a chip, in 1/64 pixels: a server emoji is a 16 px
/// picture, a character is drawn at 13 px.
fn glyph(emoji: &str) -> i64 {
    if custom_code(emoji).is_some() {
        16 << 6
    } else {
        Face::regular(13).run_advance(emoji) as i64
    }
}
/// A chip's width for `emoji` reacted `count` times, in 1/64 pixels.
fn chip_width(emoji: &str, count: u32) -> i64 {
    let count = view::reaction_face().run_advance(&count.to_string());
    glyph(emoji) + count as i64 + ((5 + 16 + 2) << 6)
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
        let (mut x, mut y) = (0_i64, 0_i32);
        // The browser rounds where each one starts and ends.
        let round = |x: i64| ((x + 32) >> 6) as i32;
        for (emoji, count, _) in self.reactions() {
            let w = chip_width(emoji, count);
            if x > 0 && x + w > i64::from(column) << 6 {
                x = 0;
                y += tall as i32 + GAP;
            }
            let left = round(x);
            out.push(Rect::new(left, y, (round(x + w) - left) as u32, tall));
            x += w + (i64::from(GAP) << 6);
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

/// The chips of row `i` of `front` where they are drawn.
pub(super) fn chip_stops(front: &Front, i: usize) -> impl Iterator<Item = (Control, Rect)> {
    let chips = front.chips(i).into_iter().enumerate();
    chips.map(move |(n, r)| (Control::ReactionChip(i, n as u8), r))
}
/// `message.reactionCount`: the emoji and how many reacted with it.
pub(super) fn chip_name(row: &Row, n: u8) -> Option<String> {
    let (emoji, count, _) = row.reactions().nth(usize::from(n))?;
    Some(tr_fmt!(
        "{emoji}, liczba reakcji: {count}",
        "{emoji}, reactions: {count}",
        "{emoji}, Reaktionen: {count}"
    ))
}

impl ChatScene {
    /// The chips of the channel's row `i` where they are drawn.
    pub(crate) fn chip_rects(&self, i: usize) -> Vec<(Control, Rect)> {
        chip_stops(&self.channel_front(), i).collect()
    }
    /// `.react-chip`: raised, or tinted and edged with the accent when one
    /// is yours; the pointer brings the others a stronger line and lifts
    /// any of them a pixel.
    pub(crate) fn paint_reaction_chips(&self, s: &mut Surface, front: &Front, i: usize) {
        let chips = front.chips(i).into_iter().enumerate();
        let chips = chips.map(|(n, r)| {
            let (hot, ring) = self.lit_part(front, Control::ReactionChip(i, n as u8));
            (r, hot, ring)
        });
        let key = front.key(self.active, i);
        s.nudged(front.end_nudge(s.scale(), i), |s| {
            self.paint_chips_of(s, &front.messages[i], key, chips)
        })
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
                let x = r.x + 9;
                // What a finger's chip has over and under a plain one.
                let y = r.y + (r.height - CHIP) as i32 / 2;
                if custom_code(emoji).is_some() {
                    let cell = Rect::new(x, y + 4, 16, 16);
                    if !images::draw_emoji(s, &self.images.emoji, emoji, cell) {
                        s.rounded(cell, 4, OVER);
                    }
                } else {
                    draw(s, x, LineBox::centred(13, y, CHIP), emoji, 13, INK);
                }
                let color = if mine { INK } else { BODY };
                let pen = (i64::from(x + 5) << 6) + glyph(emoji);
                let line = LineBox::centred(12, y, CHIP).on_pixels();
                view::reaction_face().draw_run(s, pen, line, &count.to_string(), color);
            });
        }
    }
}
