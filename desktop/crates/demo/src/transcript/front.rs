//! The transcript on screen, as a message's own code sees it: the rows and
//! where they lie. What draws or points at a row asks this, and never which
//! room the rows came from.
use super::*;

/// The face and the gap beside it, which a message's text starts after.
const FACE: i32 = 52;

/// Borrowed for one question or one frame.
#[derive(Clone, Copy)]
pub(crate) struct Front<'a> {
    pub messages: &'a [Row],
    pub timeline: &'a Timeline,
    /// The strip the rows are drawn in.
    pub view: Rect,
    /// The room at both sides of the rows.
    pub pad: i32,
    /// The widest a message's text gets.
    pub column: u32,
    /// Where the rows' own area ends, `pad` included.
    pub end: i32,
    /// The rows' text size and the air around them.
    pub style: Type,
}

impl Front<'_> {
    /// The left edge of the faces.
    pub(crate) fn left(&self) -> i32 {
        self.view.x + self.pad
    }
    /// The left edge of the names and the text.
    pub(crate) fn text(&self) -> i32 {
        self.left() + FACE
    }
    /// The top of row `i`. A history shorter than the strip sits at its
    /// bottom.
    pub(crate) fn row_y(&self, i: usize) -> i32 {
        let t = self.timeline;
        let short = i64::from(self.view.height) - t.row_y(t.len());
        self.view.y + t.row_y(i) as i32 + short.max(0) as i32
    }
    /// The bottom of row `i`, its padding included.
    pub(crate) fn row_end(&self, i: usize) -> i32 {
        self.row_y(i) + self.timeline.height(i) as i32
    }
    /// The web's `.msg-entry` of row `i`: the message itself, eight pixels
    /// wider than its column on both sides, under the author line.
    pub(crate) fn entry_rect(&self, i: usize) -> Rect {
        let head = self.messages[i].head(self.style);
        let x = self.text() - 8;
        let right = self.end - self.pad + 8;
        let h = self.timeline.height(i).saturating_sub(head);
        Rect::new(x, self.row_y(i) + head as i32, (right - x).max(0) as u32, h)
    }
    /// The row whose message, without what is drawn over it, holds `y`.
    pub(crate) fn row_at(&self, y: i32) -> Option<usize> {
        self.timeline.visible().find(|&i| {
            let over = self.messages[i].day_inset(self.style) as i32;
            y >= self.row_y(i) + over && y < self.row_y(i + 1)
        })
    }
}

impl ChatScene {
    /// The open channel's rows.
    pub(crate) fn channel_front(&self) -> Front<'_> {
        let (g, room) = (&self.geometry, self.room());
        Front {
            messages: &room.messages,
            timeline: &room.timeline,
            view: g.viewport,
            pad: g.padding(),
            column: g.column(),
            end: g.end(),
            style: self.appearance.style,
        }
    }
    /// The rows on screen.
    pub(crate) fn front(&self) -> Front<'_> {
        self.channel_front()
    }
}
