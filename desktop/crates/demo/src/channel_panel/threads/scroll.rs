//! A thread's messages laid out as the channel's list lays out its own, and
//! where the reader is in them: the scrollbar and the way back to the newest.
use super::*;
use crate::reading::AT_BOTTOM;
use crate::shell::{BAR, Bar, Turned, pull};
use crate::smooth::Goal;
use crate::transcript::{Front, Origin};

/// `.thread-panel .msg-group`: the room at both sides of the messages, and
/// the thread's own over the first of them.
const PAD: u32 = 16;

/// `.transcript`'s padding in a thread, its halves of the space between two
/// blocks left to the rows as in [Geometry::around].
fn around(g: &Geometry, style: Type) -> (u32, u32) {
    let tail = if g.h <= 300 { 4 } else { 8 };
    (PAD.saturating_sub(style.block), tail + style.block)
}

impl Reader {
    /// All the width a message has beside the face, before `--measure`
    /// holds its words back.
    pub(super) fn across(&self, view: Rect, g: &Geometry) -> u32 {
        let dots = 34 * u32::from(g.compact_actions);
        let taken = self.bar + 52 + 2 * PAD + dots;
        view.width.saturating_sub(taken).max(1)
    }
    /// The messages in `view`, as whatever draws or points at a message
    /// takes them.
    pub(super) fn front(&self, view: Rect, g: &Geometry, style: Type) -> Front<'_> {
        Front {
            messages: &self.rows,
            timeline: &self.timeline,
            view,
            bar: self.bar,
            pad: PAD as i32,
            column: self.across(view, g).min(g.measure),
            end: view.x + view.width as i32 - self.bar as i32,
            style,
            origin: Origin::Thread,
        }
    }
    fn measure(&mut self, view: Rect, g: &Geometry, style: Type) {
        let across = self.across(view, g);
        let column = across.min(g.measure);
        for edit in self.rows.iter_mut().filter_map(|row| row.edit.as_mut()) {
            edit.fit(across, style.coarse);
        }
        let rows = self.rows.iter();
        let heights: Vec<_> = rows.map(|row| row.height(column, style)).collect();
        if self.timeline.len() == heights.len() {
            self.timeline.set_padding(around(g, style));
            self.timeline.reflow(&heights, view.height)
        } else {
            self.timeline = Timeline::new(&heights, view.height).padded(around(g, style))
        }
    }
    fn overflows(&self) -> bool {
        self.timeline.max_offset() > 0
    }
    /// Whether the reader reads the latest, as the channel counts it.
    pub(super) fn at_bottom(&self) -> bool {
        let t = &self.timeline;
        t.max_offset() - t.offset() <= AT_BOTTOM as u64
    }
    /// The first message in view and where it stands, unless the thread is
    /// at its very end, which it keeps.
    pub(super) fn held(&self) -> Option<(String, i64)> {
        let t = &self.timeline;
        let away = t.offset() < t.max_offset();
        self.stands(t.visible().next().filter(|_| away)?)
    }
    /// Message `n` and where it stands.
    pub(super) fn stands(&self, n: usize) -> Option<(String, i64)> {
        Some((self.id(n)?.to_owned(), self.timeline.row_y(n)))
    }
    /// Puts the message where it stood.
    pub(super) fn hold(&mut self, (id, y): (String, i64)) {
        if let Some(n) = self.position(&id) {
            self.timeline.scroll_by(self.timeline.row_y(n) - y)
        }
    }
    /// Groups the messages as the web's `buildThreadTranscript`: the first
    /// one stands alone and its answers group among themselves.
    pub(super) fn group(&mut self) {
        for n in 0..self.rows.len() {
            let (before, rest) = self.rows.split_at_mut(n);
            rest[0].group(before.last());
            rest[0].grouped &= n > 1;
        }
    }
}

impl ChatScene {
    /// The open thread's rows.
    pub(crate) fn thread_front(&self) -> Option<Front<'_>> {
        let t = self.panel.reader.as_ref()?;
        Some(t.front(self.thread_body(), &self.geometry, self.appearance.style))
    }
    /// Measures the thread's messages again. The scrollbar takes its 8 px
    /// once they overflow and gives them back once they fit without it.
    pub(crate) fn reflow_thread(&mut self) {
        if self.panel.reader.is_none() {
            return;
        }
        let view = self.thread_body();
        let (g, style) = (&self.geometry, self.appearance.style);
        let Some(t) = self.panel.reader.as_mut() else {
            return;
        };
        t.measure(view, g, style);
        if t.overflows() != (t.bar > 0) && !t.rows.is_empty() {
            t.bar = if t.overflows() { BAR } else { 0 };
            t.measure(view, g, style);
            // A picture is taller in the wider column.
            if t.bar == 0 && t.overflows() {
                t.bar = BAR;
                t.measure(view, g, style)
            }
        }
        self.thread_scrolled()
    }
    /// Keeps the transcript above a composer that grew or shrank, or a bar
    /// that came or went over it.
    pub(crate) fn fit_thread(&mut self) {
        if self.panel.reader.is_none() {
            return;
        }
        let height = self.thread_body().height;
        let Some(t) = self.panel.reader.as_mut() else {
            return;
        };
        t.timeline.set_viewport_height(height);
        if t.overflows() != (t.bar > 0) {
            return self.reflow_thread();
        }
        self.thread_scrolled()
    }
    /// Nothing is missed once the reader is back at the end.
    pub(super) fn thread_scrolled(&mut self) {
        if let Some(t) = &mut self.panel.reader {
            t.missed &= !t.at_bottom()
        }
    }
    /// The way back to the thread's newest message, while its end is off
    /// screen.
    pub(super) fn thread_jump(&self) -> Option<Rect> {
        let t = self.panel.reader.as_ref().filter(|t| !t.at_bottom())?;
        Some(self.jump_place(self.thread_body(), t.missed))
    }
    /// Glides to the end, where nothing is missed, and gives the keys back
    /// to the field, as the channel's does.
    pub(super) fn catch_up_thread(&mut self) {
        if let Some(t) = &mut self.panel.reader {
            t.missed = false;
            t.selected = None;
            t.edit_keys = false
        }
        // The button leaves at the end, and the keyboard with it.
        self.panel.keys(Keys::Elsewhere);
        self.glide_to(Goal::Thread)
    }
    pub(super) fn paint_thread_jump(&self, s: &mut Surface, t: &Reader) {
        let Some(r) = self.thread_jump() else {
            return;
        };
        let over = |(x, y): (i32, i32)| r.contains(x, y) && !self.under_layer(x, y);
        let ring = self.panel.focused && self.panel.stop == Some(Hit::Latest);
        let hot = self.panel.pointer.is_some_and(over);
        self.paint_jump(s, r, Origin::Thread, t.missed, (hot, ring))
    }
    /// How far the open thread is from its end.
    pub(crate) fn thread_below(&self) -> i64 {
        let timeline = self.panel.reader.as_ref().map(|t| &t.timeline);
        timeline.map_or(0, |t| (t.max_offset() - t.offset()) as i64)
    }
    /// Scrolls the open thread, for a glide on its way there.
    pub(crate) fn scroll_thread(&mut self, by: i64) {
        if let Some(t) = &mut self.panel.reader {
            t.timeline.scroll_by(by)
        }
        self.thread_scrolled();
        self.rehover_thread()
    }
    /// None while everything fits.
    pub(super) fn thread_scroll_bar(&self) -> Option<Bar> {
        let t = self.panel.reader.as_ref().filter(|t| t.overflows())?;
        let px = |y: u64| i32::try_from(y).unwrap_or(i32::MAX);
        Bar {
            view: self.thread_body(),
            tall: px(t.timeline.full_height()),
            at: px(t.timeline.offset()),
        }
        .over()
    }
    /// Takes the thread's messages to `at`, as their scrollbar says.
    pub(crate) fn scroll_thread_to(&mut self, at: i32) {
        if let Some(t) = &mut self.panel.reader {
            t.timeline.scroll_to(at as u64);
            self.stop_glide();
            self.thread_scrolled()
        }
    }
    /// Takes the pointer while it holds the thumb, and a press on the bar.
    pub(super) fn thread_scroll_event(&mut self, e: &Event) -> bool {
        let bar = self.thread_scroll_bar();
        let Some(t) = &mut self.panel.reader else {
            return false;
        };
        let held = t.grab.is_some();
        if let (true, Event::Move(x, y)) = (held, e) {
            self.panel.pointer = Some((*x, *y))
        }
        let at = self.panel.pointer;
        let pulled = pull(bar, &mut t.grab, e, at);
        if let Some(Some(to)) = pulled {
            self.scroll_thread_to(to);
            if let (Event::Down, Some(bar), Some((_, y))) = (e, bar, at) {
                self.shell.turning.hold(Turned::Thread, bar, false, y)
            }
        }
        // A held thumb lights no message.
        match &mut self.panel.reader {
            Some(t) if t.grab.is_some() => t.hover = None,
            _ if held => self.rehover_thread(),
            _ => {}
        }
        pulled.is_some()
    }
    /// The bar's mark, under the pointer or while the keyboard is among the
    /// messages, as `:hover` and `:focus-within` have it.
    pub(super) fn paint_thread_scroll_bar(&self, s: &mut Surface, t: &Reader) {
        let Some(bar) = self.thread_scroll_bar() else {
            return;
        };
        let over = |r: Rect| {
            let on = |(x, y): (i32, i32)| r.contains(x, y) && !self.under_layer(x, y);
            self.panel.pointer.is_some_and(on)
        };
        if t.grab.is_none() && t.selected.is_none() && !over(bar.view) {
            return;
        }
        let ink = if t.grab.is_some() || over(bar.thumb()) {
            self.appearance.tones.line_strong
        } else {
            LINE
        };
        s.fill(bar.mark(), ink)
    }
}

#[cfg(test)]
mod tests;
