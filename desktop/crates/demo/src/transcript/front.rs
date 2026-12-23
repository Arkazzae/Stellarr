//! The transcript on screen, as a message's own code sees it: the rows and
//! where they lie. What draws or points at a row asks this, and never which
//! room the rows came from.
use super::*;

/// The face and the gap beside it, which a message's text starts after.
const FACE: i32 = 52;

/// Whose rows they are. Nothing that belongs to a channel, its toolbar and
/// reactions, its marks, its older-history button, is drawn over the rows of
/// another or answers for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Origin {
    Channel,
    /// A private conversation, in the channel's place.
    Private,
    /// The open thread, beside the channel or over it.
    Thread,
}

/// Where a part of a row starts: the pixel, and how many device pixels under
/// it the browser has the part, across and down, for [Surface::nudged].
#[derive(Clone, Copy)]
pub(crate) struct Top {
    pub y: i32,
    pub nudge: (f64, f64),
}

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
    pub origin: Origin,
}

/// What is marked in the words of a list, asked for once a frame: what is
/// selected, what the pointer is on, and the block of code whose languages
/// are listed.
pub(crate) struct Marks {
    chosen: Option<select::Chosen>,
    lit: Option<(usize, inline::Touch)>,
    asks: Option<(usize, usize)>,
}
impl Marks {
    /// How the words of row `i` are drawn, whose message goes by `key`.
    pub(crate) fn look<'a>(
        &self,
        tones: &'a appearance::Tones,
        key: EntryKey<'a>,
        i: usize,
        row: &Row,
    ) -> inline::Look<'a> {
        fn at<T>(mark: Option<(usize, T)>, i: usize) -> Option<T> {
            mark.and_then(|(row, what)| (row == i).then_some(what))
        }
        inline::Look {
            tones,
            key,
            part: self.chosen.as_ref().and_then(|c| c.part(i, row)),
            lit: at(self.lit, i),
            asks: at(self.asks, i),
        }
    }
}

impl<'a> Front<'a> {
    pub(crate) fn private(&self) -> bool {
        self.origin == Origin::Private
    }
    pub(crate) fn thread(&self) -> bool {
        self.origin == Origin::Thread
    }
    /// The list its words are selected in and pressed by.
    pub(crate) fn list(&self) -> select::List {
        match self.origin {
            Origin::Channel => select::List::Front,
            Origin::Private => select::List::Private,
            Origin::Thread => select::List::Thread,
        }
    }
    /// What moves on row `i`, whose room is `room`, is known by.
    pub(crate) fn key(&self, room: usize, i: usize) -> EntryKey<'a> {
        let source = if self.thread() {
            Source::Thread
        } else {
            Source::Channel
        };
        self.messages[i].key(source, room, i)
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
        if self.private() && !self.style.narrow {
            20
        } else {
            self.pad
        }
    }
    /// The same of the unread line: `.unread-sep` stays 20 px in on a phone
    /// too, and only a thread moves it with its messages.
    pub(crate) fn unread_inset(&self) -> i32 {
        if self.thread() { self.pad } else { 20 }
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
    pub(crate) fn row_top(&self, i: usize) -> i32 {
        self.on_screen(self.timeline.row_y(i))
    }
    /// The pixel nearest to what is `rest` 1/64 px past the top of row `i`.
    pub(crate) fn past(&self, i: usize, rest: i32) -> i32 {
        self.on_screen(self.timeline.row_y_past(i, rest))
    }
    /// How many device pixels, `scale` of them to a pixel, the browser has
    /// that place from there, for [Surface::nudged] to draw what stands at
    /// it, or whole pixels away. The pointer goes by the pixels all the same:
    /// an edge is about one of them away at most.
    ///
    /// A block of messages is a box of its own on the page, which starts on a
    /// whole device pixel, and all in it is laid out from there; so are a day
    /// heading and the unread line. At 100 and 200 %, where a pixel is a
    /// whole number of the display's, the rows stay on ours.
    pub(crate) fn nudge(&self, scale: f32, i: usize, rest: i32) -> (f64, f64) {
        let head = (0..=i.min(self.messages.len())).rev();
        let mut head = head.filter(|&j| self.messages.get(j).is_none_or(|row| !row.grouped));
        let head = head.next().unwrap_or(0);
        let over = self.messages.get(head).map_or(0, |row| {
            64 * row.day_inset(self.style) as i32 + row.divider_rest()
        });
        self.nudge_in((head, over), scale, i, rest)
    }
    /// The same in the box that starts `box.1` 1/64 px past the top of row
    /// `box.0`.
    pub(crate) fn nudge_in(
        &self,
        (head, over): (usize, i32),
        scale: f32,
        i: usize,
        rest: i32,
    ) -> (f64, f64) {
        if scale.fract() == 0. {
            return (0., 0.);
        }
        let (rows, scale) = (self.timeline, f64::from(scale));
        let snap = |v: f64| (v + 0.5).floor();
        let top = snap(f64::from(self.view.y) * scale);
        let tall = f64::from(self.view.y + self.view.height as i32) * scale - top;
        let all = rows.laid_height() * scale;
        // What fits stands at the view's foot by its own height; the end of
        // what scrolls is as many whole pixels down as fit.
        let scrolled = if rows.offset() < rows.max_offset() {
            snap(rows.offset() as f64 * scale)
        } else if rows.offset() == 0 {
            all - tall
        } else {
            snap(all) - snap(tall)
        };
        let start = rows.place(head, over);
        let place = snap(start * scale - scrolled) + (rows.place(i, rest) - start) * scale;
        (0., top + place - f64::from(self.past(i, rest)) * scale)
    }
    /// The nudge of [Front::row_y].
    pub(crate) fn row_nudge(&self, scale: f32, i: usize) -> (f64, f64) {
        let row = self.messages.get(i);
        self.nudge(scale, i, row.map_or(0, |row| row.over_rest(self.style)))
    }
    /// The nudge of [Front::row_end], and of all that is counted up from it.
    /// The end is laid out with the row, whose block may go on after it.
    pub(crate) fn end_nudge(&self, scale: f32, i: usize) -> (f64, f64) {
        self.nudge(scale, i, self.timeline.tall(i).in_parts() as i32)
    }
    /// What the parts of its block count from, see [Row::origin].
    pub(crate) fn row_y(&self, i: usize) -> i32 {
        let row = self.messages.get(i);
        self.on_screen(row.map_or_else(
            || self.timeline.row_y(i),
            |row| row.origin(self.timeline, i, self.style),
        ))
    }
    /// The same for the answered message, which only the day and the unread
    /// line are over.
    pub(crate) fn reply_y(&self, i: usize) -> i32 {
        self.past(i, self.messages[i].divider_rest())
    }
    pub(crate) fn reply_nudge(&self, scale: f32, i: usize) -> (f64, f64) {
        self.nudge(scale, i, self.messages[i].divider_rest())
    }
    fn on_screen(&self, y: i64) -> i32 {
        self.view.y + y as i32 + self.timeline.slack() as i32
    }
    /// The bottom of row `i`, its own padding included and what ends the
    /// transcript under it not.
    pub(crate) fn row_end(&self, i: usize) -> i32 {
        self.row_top(i) + self.timeline.height(i) as i32 - self.messages[i].tail() as i32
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
        let y = self.past(i, self.material_top(i));
        let foot = self.event_foot(i);
        Rect::new(self.text(), y, self.column, (foot - y).max(0) as u32)
    }
    /// How far that is from the row's top, in 1/64 px. The files may end
    /// between two pixels; all that follows them is whole.
    pub(crate) fn material_top(&self, i: usize) -> i32 {
        let (row, style, w) = (&self.messages[i], self.style, self.column);
        let whole = row.extra_height(w, style) + style.pad + row.tail();
        let under = 64 * whole as i32 + row.files_rest(w, style);
        self.timeline.tall(i).in_parts() as i32 - under
    }
    /// The bottom of row `i`'s event, over the reaction chips.
    fn event_foot(&self, i: usize) -> i32 {
        let (row, style) = (&self.messages[i], self.style);
        self.row_end(i) - (style.pad + row.chip_height(self.column, style)) as i32
    }
    /// The corner of row `i`'s poll, under the files, and the width it may
    /// take.
    pub(crate) fn poll(&self, i: usize) -> Rect {
        let at = self.event(i);
        let tall = self.messages[i].poll_height(at.width);
        Rect::new(at.x, at.y - tall as i32, at.width, tall)
    }
    /// The same of its event, which stands under the poll.
    pub(crate) fn event(&self, i: usize) -> Rect {
        let w = self.column;
        let tall = self.messages[i].event_height(w);
        Rect::new(self.text(), self.event_foot(i) - tall as i32, w, tall)
    }
    /// Where row `i`'s words start, which its editor takes over.
    pub(crate) fn words(&self, i: usize) -> (i32, i32) {
        let top = self.row_y(i) + self.messages[i].body_top(self.style) as i32;
        (self.text(), top)
    }
    /// Row `i`'s reaction chips, under everything else in the entry.
    pub(crate) fn chips(&self, i: usize) -> Vec<Rect> {
        let Some(row) = self.messages.get(i) else {
            return vec![];
        };
        let (column, style) = (self.column, self.style);
        let chips = row.chip_layout(column, style);
        let Some(last) = chips.last() else {
            return chips;
        };
        let foot = self.row_end(i) - style.pad as i32;
        let (x, top) = (self.text(), foot - last.y - last.height as i32);
        let chips = chips.into_iter();
        chips
            .map(|r| Rect::new(x + r.x, top + r.y, r.width, r.height))
            .collect()
    }
    /// The phone's dots (`.msg-mobile-more`): 32 px in the entry's top-right
    /// corner, taking presses 6 px around it.
    pub(crate) fn dots(&self, i: usize) -> Rect {
        let e = self.entry_rect(i);
        Rect::new(e.x + e.width as i32 - 38, e.y - 6, 44, 44)
    }
    /// What the words of row `i` have under `(x, y)`.
    pub(crate) fn text_hit(&self, i: usize, at: (i32, i32)) -> Option<inline::Hit> {
        let row = self.messages.get(i)?;
        let (x, y) = self.words(i);
        row.text_hit(x, y, self.column, row.body_type(self.style), at)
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
            origin: Origin::Channel,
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
    /// What is marked in the words of `list`.
    pub(crate) fn marks(&self, list: select::List) -> Marks {
        Marks {
            chosen: self.pick_chosen(list),
            lit: self.lit_words(list),
            asks: self.asked_code(list),
        }
    }
    /// Whether the pointer and the keyboard are on part `c` of a row on
    /// screen.
    pub(crate) fn on_row(&self, c: Control) -> (bool, bool) {
        self.lit_part(&self.front(), c)
    }
    /// The same of a row of `front`.
    pub(crate) fn lit_part(&self, front: &Front, c: Control) -> (bool, bool) {
        match front.origin {
            Origin::Channel => (self.focus.hovered == Some(c), self.focus.focused == Some(c)),
            Origin::Private => self.on_private_row(c),
            Origin::Thread => self.on_thread_row(c),
        }
    }
}
