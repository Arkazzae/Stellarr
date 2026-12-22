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
    /// A private conversation's rows. Nothing that belongs to a channel, its
    /// toolbar and reactions, its marks, its older-history button, is drawn
    /// over them or answers for them.
    pub private: bool,
}

impl Front<'_> {
    /// The list its words are selected in and pressed by.
    pub(crate) fn list(&self) -> select::List {
        if self.private {
            select::List::Private
        } else {
            select::List::Front
        }
    }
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
    /// How far the day headings keep from both sides: `.day-sep` stays
    /// 20 px in beside a call too, where the messages stand closer.
    pub(crate) fn inset(&self) -> i32 {
        if self.private && !self.style.narrow {
            20
        } else {
            self.pad
        }
    }
    /// The face and the name over row `i`, when it starts a block.
    pub(crate) fn author(&self, i: usize) -> Option<[Rect; 2]> {
        let row = self.messages.get(i)?;
        if row.grouped || row.remote.is_none() || row.system() || row.notice().is_some() {
            return None;
        }
        let (y, style) = (self.row_y(i), self.style);
        let face = Rect::new(self.left(), y + row.face_top(style) as i32, 40, 40);
        let wide = view::name_face(row).width(row.name()).min(self.column);
        let top = y + row.author_top(style) as i32;
        Some([face, Rect::new(self.text(), top, wide, 24)])
    }
    /// The top of row `i`. A history shorter than the strip sits at its
    /// bottom.
    pub(crate) fn row_y(&self, i: usize) -> i32 {
        let t = self.timeline;
        self.view.y + t.row_y(i) as i32 + t.slack() as i32
    }
    /// The bottom of row `i`, its own padding included and what ends the
    /// transcript under it not.
    pub(crate) fn row_end(&self, i: usize) -> i32 {
        self.row_y(i) + self.timeline.height(i) as i32 - self.messages[i].tail() as i32
    }
    /// The web's `.msg-entry` of row `i`: the message itself, eight pixels
    /// wider than its column on both sides, under the author line.
    pub(crate) fn entry_rect(&self, i: usize) -> Rect {
        let head = self.messages[i].head(self.style);
        let x = self.text() - 8;
        let right = self.end - self.pad + 8;
        let top = self.row_y(i) + head as i32;
        let h = (self.row_end(i) - top).max(0) as u32;
        Rect::new(x, top, (right - x).max(0) as u32, h)
    }
    /// Where what lies under row `i`'s text starts, as wide as the column.
    pub(crate) fn material(&self, i: usize) -> Rect {
        let (row, style, w) = (&self.messages[i], self.style, self.column);
        let y = self.row_end(i) - style.pad as i32 - row.extra_height(w, style) as i32;
        Rect::new(self.text(), y, w, row.material_height(w, style))
    }
    /// What the words of row `i` have under `(x, y)`.
    pub(crate) fn text_hit(&self, i: usize, at: (i32, i32)) -> Option<inline::Hit> {
        let row = self.messages.get(i)?;
        row.text_hit(
            self.text(),
            self.row_y(i) + row.body_top(self.style) as i32,
            self.column,
            row.body_type(self.style),
            at,
        )
    }
    /// The row whose message, without what is drawn over it, holds `y`.
    pub(crate) fn row_at(&self, y: i32) -> Option<usize> {
        self.timeline.visible().find(|&i| {
            let over = self.messages[i].day_inset(self.style) as i32;
            y >= self.row_y(i) + over && y < self.row_end(i)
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
            private: false,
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
        self.pad_rooms();
        self.fit_inline_edit();
        if self.geometry.column() != column {
            self.measure_rooms();
        }
    }
    /// Puts the transcript's space around every room's rows, with this
    /// reader's own commands in it under the last one.
    pub(crate) fn pad_rooms(&mut self) {
        let (lead, tail) = self.geometry.around(self.appearance.style);
        for i in 0..self.rooms.len() {
            let tail = tail + self.given_height(i);
            self.rooms[i].timeline.set_padding((lead, tail));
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
    /// The rows on screen: the open conversation's, else the open channel's.
    /// Only drawing and reading ask this. What a press does asks for the
    /// channel's rows or the conversation's by name, so that neither one's
    /// place in a list is ever looked up in the other.
    pub(crate) fn front(&self) -> Front<'_> {
        self.private_front().unwrap_or_else(|| self.channel_front())
    }
    /// Whether the pointer and the keyboard are on part `c` of a row on
    /// screen.
    pub(crate) fn on_row(&self, c: Control) -> (bool, bool) {
        if self.front().private {
            return self.on_private_row(c);
        }
        (self.focus.hovered == Some(c), self.focus.focused == Some(c))
    }
}
