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
    /// What the rows scroll in, their scrollbar included.
    pub view: Rect,
    /// The scrollbar's width while the rows overflow, else 0.
    pub bar: u32,
    /// The room at both sides of the rows.
    pub pad: i32,
    /// The widest a message's text gets.
    pub column: u32,
    /// Where the rows' own area ends, `pad` included and the scrollbar not.
    pub end: i32,
    /// The rows' text size and the air around them.
    pub style: Type,
}

impl Front<'_> {
    /// The strip the rows lie in, beside the scrollbar.
    pub(crate) fn strip(&self) -> Rect {
        Rect {
            width: self.view.width.saturating_sub(self.bar),
            ..self.view
        }
    }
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
        self.view.y + t.row_y(i) as i32 + t.slack() as i32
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
            bar: g.bar,
            pad: g.padding(),
            column: g.column(),
            end: g.end() - g.bar as i32,
            style: self.appearance.style,
        }
    }
    /// Takes the scrollbar's 8 px from the open room's messages once they
    /// overflow and gives them back once they fit. An empty room keeps what
    /// it had, so that the next history is measured once.
    pub(crate) fn fit_room(&mut self) {
        // The stage's window has a geometry of its own.
        if self.in_popout() || self.room().messages.is_empty() {
            return;
        }
        let overflows = |c: &Self| c.room().timeline.max_offset() > 0;
        let on = overflows(self);
        if on == (self.geometry.bar > 0) {
            return;
        }
        self.lay_bar(on);
        // A picture is taller in the wider column. The browser keeps the
        // bar of what overflows without it.
        if !on && overflows(self) {
            self.lay_bar(true);
        }
    }
    fn lay_bar(&mut self, on: bool) {
        let column = self.geometry.column();
        self.geometry.bar = if on { shell::BAR } else { 0 };
        self.fit_inline_edit();
        if self.geometry.column() != column {
            self.measure_rooms();
        }
    }
    /// Measures every room's rows again for the column and the type of now.
    pub(crate) fn measure_rooms(&mut self) {
        let (column, style) = (self.geometry.column(), self.appearance.style);
        for room in &mut self.rooms {
            let rows = room.messages.iter();
            let heights: Vec<_> = rows.map(|m| m.height(column, style)).collect();
            let view = self.geometry.viewport.height;
            room.timeline.reflow(&heights, view);
        }
    }
    /// The rows on screen.
    pub(crate) fn front(&self) -> Front<'_> {
        self.channel_front()
    }
}
