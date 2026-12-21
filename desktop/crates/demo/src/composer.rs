//! Composer chrome shared by channel, thread and direct conversations.
//! Metrics follow web `composer.css`: a 54 px box with a 30 px plus, 34 px
//! round actions and a 34 px send shown only while there is something to
//! send. Narrow windows and touch use 44 px targets. The box grows to eight
//! rows or a third of the window, as `useAutosizedField` does.
use super::*;
use stellarr_ui::icons::draw as icon;
pub(crate) mod chips;
mod intake;

/// One line of composer text.
pub(crate) const ROW: u32 = 22;
const ROWS: u32 = 8;

/// Most visible lines: eight, or fewer when a third of the window is shorter.
pub(crate) fn max_rows(window: u32) -> u32 {
    ROWS.min((window / 3).saturating_sub(12) / ROW).max(1)
}

/// Box height for `rows` visible lines.
pub(crate) fn box_height(rows: u32, touch: bool) -> u32 {
    (if touch { 62 } else { 54 }) + ROW * rows.saturating_sub(1)
}

/// The wrapped line count of the last draft laid out. Thread and message
/// rows are laid out several times per event and wrapping is the costly
/// part, so the count is kept for one text and width.
#[derive(Default)]
pub(crate) struct LineMemo(std::cell::RefCell<Option<(String, u32, usize)>>);

impl LineMemo {
    pub(crate) fn count(&self, draft: &Draft, text: Rect) -> usize {
        let mut memo = self.0.borrow_mut();
        match &*memo {
            Some((body, width, count)) if *width == text.width && *body == draft.body => *count,
            _ => {
                let count = draft.lines(text, false).len();
                *memo = Some((draft.body.clone(), text.width, count));
                count
            }
        }
    }
}

pub(crate) struct Strip {
    pub lead: Rect,
    pub text: Rect,
    pub actions: Vec<Rect>,
    pub send: Rect,
}

/// Places the plus, the field, `actions` round buttons and send inside
/// `frame`. Everything is centred vertically, as in the web flex row.
pub(crate) fn row(
    frame: Rect,
    rows: u32,
    touch: bool,
    lead: bool,
    actions: usize,
    send: bool,
) -> Strip {
    let size = if touch { 44 } else { 34 };
    let plus = if touch { 44 } else { 30 };
    let mid = |h: u32| frame.y + (frame.height as i32 - h as i32) / 2;
    let right = frame.x + frame.width as i32 - 11;
    let send_rect = Rect::new(right - size as i32, mid(size), size, size);
    let mut end = if send { send_rect.x - 4 } else { right };
    let mut list = Vec::with_capacity(actions);
    for _ in 0..actions {
        end -= size as i32;
        list.push(Rect::new(end, mid(size), size, size));
        end -= 2;
    }
    list.reverse();
    let lead_rect = Rect::new(frame.x + if touch { 11 } else { 17 }, mid(plus), plus, plus);
    let x = if lead {
        lead_rect.x + plus as i32 + if touch { 2 } else { 6 }
    } else {
        frame.x + 17
    };
    let height = ROW * rows.max(1);
    Strip {
        lead: lead_rect,
        text: Rect::new(x, mid(height), (end - x).max(0) as u32, height),
        actions: list,
        send: send_rect,
    }
}

/// Web `.fmt-pop`: bold, italic, strike, spoiler and inline code in a
/// small bar right-aligned to `field`, ending 6 px above `top`.
pub(crate) fn format_bar(field: Rect, top: i32, touch: bool) -> Vec<(Control, Rect)> {
    use Control::*;
    let b = if touch { 44 } else { 32 };
    let w = 5 * b + 4 * 2 + 8;
    let x = field.x + field.width as i32 - w as i32;
    let y = top - 6 - (b + 8) as i32;
    [
        Style(Key::Bold),
        Style(Key::Italic),
        Style(Key::Strike),
        Spoiler,
        Style(Key::Code),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, c)| (c, Rect::new(x + 4 + i as i32 * (b as i32 + 2), y + 4, b, b)))
    .collect()
}

/// The formatting bar around its buttons.
pub(crate) fn bar_area(rects: &[(Control, Rect)]) -> Rect {
    let (Some(first), Some(last)) = (rects.first(), rects.last()) else {
        return Rect::default();
    };
    Rect::new(
        first.1.x - 4,
        first.1.y - 4,
        (last.1.x + last.1.width as i32 + 8 - first.1.x) as u32,
        first.1.height + 8,
    )
}

/// State of one round composer control.
#[derive(Clone, Copy, Default)]
pub(crate) struct Look {
    pub hover: bool,
    pub focus: bool,
    pub active: bool,
    pub disabled: bool,
}

fn circle(r: Rect) -> Rect {
    let d = r.width.min(r.height);
    Rect::new(
        r.x + (r.width - d) as i32 / 2,
        r.y + (r.height - d) as i32 / 2,
        d,
        d,
    )
}

impl ChatScene {
    /// A palette role with transparency, for web's translucent lines and
    /// disabled controls. Roles alone are always opaque.
    pub(crate) fn role_tint(&self, role: usize, alpha: u8) -> Color {
        let c = self.appearance.colors[role];
        Color::rgba(c.r, c.g, c.b, alpha)
    }
    /// Hover surfaces fade in with the main pointer. Panels that track their
    /// own pointer show them at once.
    fn hover_alpha(&self) -> u8 {
        if self.focus.hovered.is_some() {
            (255. * self.fade.value()) as u8
        } else {
            255
        }
    }
    /// The field: `line-subtle` at rest, `line` and the hover surface while
    /// anything inside it has focus. There is no separate ring.
    pub(crate) fn paint_box(&self, s: &mut Surface, r: Rect, focused: bool) {
        s.rounded(r, 16, if focused { OVER } else { FIELD });
        s.border(r, 16, 1, if focused { LINE } else { self.role_tint(4, 15) });
    }
    pub(crate) fn ring(s: &mut Surface, r: Rect) {
        let c = circle(r);
        s.border(
            Rect::new(c.x - 2, c.y - 2, c.width + 4, c.height + 4),
            c.width / 2 + 2,
            2,
            LILAC,
        );
    }
    /// A round action: faint at rest, full ink with the hover surface when
    /// pointed at or open.
    pub(crate) fn paint_round(&self, s: &mut Surface, r: Rect, name: &str, look: Look) {
        let c = circle(r);
        if look.active {
            s.rounded(c, c.width / 2, OVER)
        } else if look.hover && !look.disabled {
            s.rounded(c, c.width / 2, self.role_tint(10, self.hover_alpha()))
        }
        if look.focus {
            Self::ring(s, r)
        }
        let color = if look.disabled {
            self.role_tint(6, 140)
        } else if look.hover || look.active {
            INK
        } else {
            DIM
        };
        if name == "GIF" {
            draw(
                s,
                c.x + (c.width as i32 - width(name, 12) as i32) / 2,
                c.y + (c.height as i32 - 16) / 2,
                name,
                12,
                color,
            )
        } else {
            icon(
                s,
                name,
                c.x + (c.width as i32 - 18) / 2,
                c.y + (c.height as i32 - 18) / 2,
                18,
                color,
            )
        }
    }
    /// Send: an accent disc, dimmed while a send is in flight. A touch
    /// pointer gets the full 44 px disc, a narrow window keeps 34 px.
    pub(crate) fn paint_send(&self, s: &mut Surface, r: Rect, name: &str, look: Look, busy: bool) {
        let d = if r.width > 34 && !self.shell.coarse {
            34
        } else {
            r.width.min(r.height)
        };
        let c = Rect::new(
            r.x + (r.width - d) as i32 / 2,
            r.y + (r.height - d) as i32 / 2,
            d,
            d,
        );
        s.rounded(c, d / 2, if look.disabled { OVER } else { BRAND });
        icon(
            s,
            name,
            c.x + (d as i32 - 16) / 2,
            c.y + (d as i32 - 16) / 2,
            16,
            if look.disabled { DIM } else { ON_BRAND },
        );
        if busy {
            s.rounded(c, d / 2, self.role_tint(2, 115))
        }
        if look.focus {
            Self::ring(s, r)
        }
    }
    /// The bar over the field while replying, editing or deleting: web
    /// `.comp-reply`, with the verb faint and the author in ink.
    pub(crate) fn paint_bar(&self, s: &mut Surface, r: Rect, parts: [(&str, Color); 3], end: i32) {
        s.rounded(r, 10, PANEL);
        s.border(r, 10, 1, self.role_tint(4, 15));
        let mut x = r.x + 13;
        for (text, color) in parts {
            if text.is_empty() || x >= end {
                continue;
            }
            view::label(s, x, r.y + 9, end, text, 13, color);
            x += width(text, 13) as i32 + 5;
        }
    }
    /// Web `.comp-lead`: the plus, faint at rest and muted while the field
    /// has focus.
    pub(crate) fn paint_lead(&self, s: &mut Surface, r: Rect, look: Look, within: bool) {
        let c = circle(r);
        if look.hover {
            s.rounded(c, c.width / 2, self.role_tint(10, self.hover_alpha()))
        }
        if look.focus {
            Self::ring(s, r)
        }
        let rest = if within { BODY } else { DIM };
        icon(
            s,
            "plus",
            c.x + (c.width as i32 - 18) / 2,
            c.y + (c.height as i32 - 18) / 2,
            18,
            if look.hover { INK } else { rest },
        )
    }
    pub(crate) fn paint_close(&self, s: &mut Surface, r: Rect, look: Look) {
        let c = Rect::new(
            r.x + (r.width as i32 - 24) / 2,
            r.y + (r.height as i32 - 24) / 2,
            24,
            24,
        );
        if look.hover {
            s.rounded(c, 6, OVER)
        }
        if look.focus {
            s.border(Rect::new(c.x - 2, c.y - 2, 28, 28), 8, 2, LILAC)
        }
        icon(
            s,
            "x",
            c.x + 5,
            c.y + 5,
            14,
            if look.hover { INK } else { DIM },
        )
    }
}

// Channel composer.
impl ChatScene {
    pub(super) fn show_send(&self) -> bool {
        self.live.as_ref().is_none_or(|l| {
            l.pending[self.active].is_some()
                || !self.room().draft.body.trim().is_empty()
                    && !matches!(self.room().mode, Some(Mode::Delete(..)))
                || self.chips_go()
        })
    }
    /// The channel's chips go with the next message: a post or a reply,
    /// never an edit, which keeps its files as they are.
    pub(crate) fn chips_go(&self) -> bool {
        self.live.is_some()
            && self.chips.any(self.active)
            && !matches!(self.room().mode, Some(Mode::Edit(..) | Mode::Delete(..)))
    }
    pub(super) fn compact_composer(&self, g: &Geometry) -> bool {
        self.live.is_some() && (g.w < 768 || self.shell.coarse)
    }
    /// Right-hand actions in web order. The touch row keeps emoji and the
    /// microphone, which gives way to send once there is something to send;
    /// formatting, code and GIFs move to the plus menu.
    pub(super) fn composer_slots(&self, g: &Geometry) -> Vec<Control> {
        use Control::*;
        let room = self.room();
        if room.language().is_some() {
            return vec![CodeMode];
        }
        let editing = matches!(room.mode, Some(Mode::Edit(..) | Mode::Delete(..)));
        let record = self.live.is_some() && !editing;
        if self.compact_composer(g) {
            let payload = !room.draft.body.trim().is_empty() || self.chips_go();
            return [Some(Emoji), (record && !payload).then_some(Record)]
                .into_iter()
                .flatten()
                .collect();
        }
        [
            Some(Format),
            (!editing).then_some(CodeMode),
            self.gif_offered().then_some(Gif),
            Some(Emoji),
            record.then_some(Record),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
    pub(super) fn grow_field(&self, g: &mut Geometry) {
        let touch = self.compact_composer(g);
        let code = self.room().language().is_some();
        let lead = self.live.is_some();
        let slots = self.composer_slots(g);
        let send = self.show_send();
        let bottom = g.field.y + g.field.height as i32;
        let probe = row(g.field, 1, touch, lead, slots.len(), send).text;
        let count = if self.room().draft.body.is_empty() && probe.width > 0 && probe.width < 220 {
            wrap(&self.composer_hint(), 15, probe.width)
                .take(2)
                .count()
                .max(1) as u32
        } else {
            self.room().draft.lines(probe, code).len() as u32
        };
        let rows = count
            .min(max_rows(g.h))
            .min(g.viewport.height.saturating_sub(40) / ROW + 1)
            .max(1);
        let tray = if code { 32 } else { 0 };
        let height = box_height(rows, touch) + tray;
        g.field = Rect::new(g.field.x, bottom - height as i32, g.field.width, height);
        g.viewport.height = g.viewport.height.saturating_sub(height - 54);
        let inner = Rect::new(
            g.field.x,
            g.field.y + tray as i32,
            g.field.width,
            height - tray,
        );
        let r = row(inner, rows, touch, lead, slots.len(), send);
        g.lead = r.lead;
        g.text = r.text;
        g.send = r.send;
        g.slots = slots.into_iter().zip(r.actions).collect();
    }
    /// Web `.fmt-pop`: bold, italic, strike, spoiler and inline code in a
    /// small bar right-aligned over the composer.
    pub(super) fn format_rects(&self) -> Vec<(Control, Rect)> {
        let g = &self.geometry;
        let top = self.over_chips() - if self.room().mode.is_some() { 42 } else { 0 };
        format_bar(g.field, top, self.compact_composer(g))
    }
    /// The open formatting bar, padding included.
    pub(super) fn format_pop(&self) -> Option<Rect> {
        if !self.shell.format || self.room().language().is_some() {
            return None;
        }
        Some(bar_area(&self.format_rects()))
    }
    /// Cancel and, while deleting, confirm, inside the bar over the field;
    /// then the bar of scheduled messages under it.
    pub(super) fn bar_controls(&self, list: &mut Vec<(Control, Rect)>) {
        let g = &self.geometry;
        let Some(mode) = &self.room().mode else {
            self.chip_controls(list);
            return self.waiting_controls(list);
        };
        let y = self.over_chips() - 42;
        let cx = g.field.x + g.field.width as i32 - 23;
        let size = if self.compact_composer(g) { 44 } else { 30 };
        let cancel = Rect::new(cx - size / 2, y + 18 - size / 2, size as u32, size as u32);
        list.push((Control::Cancel, cancel));
        if matches!(mode, Mode::Delete(..)) {
            list.push((Control::Confirm, Rect::new(cancel.x - 70, y + 5, 64, 26)));
        }
        self.chip_controls(list);
        self.waiting_controls(list)
    }
    /// A press beside the formatting bar closes it, as `useDismissible` does.
    pub(super) fn close_popovers_outside(&mut self) {
        if self.shell.format
            && !matches!(
                self.focus.hovered,
                Some(Control::Format | Control::Style(_) | Control::Spoiler)
            )
        {
            self.shell.format = false
        }
    }
    /// Up in an empty channel draft edits your latest message. Web lacks
    /// this; it is the desktop chat habit.
    pub(super) fn edit_last_on_up(&mut self) -> bool {
        let room = self.room();
        if !room.draft.body.is_empty()
            || room.mode.is_some()
            || room.language().is_some()
            || self
                .live
                .as_ref()
                .is_some_and(|l| l.pending[self.active].is_some())
        {
            return false;
        }
        let live = self.live.is_some();
        let Some(i) = room
            .messages
            .iter()
            .rposition(|m| m.own() && (!live || m.remote.is_some()))
        else {
            return false;
        };
        self.activate(Control::Edit(i));
        true
    }
    /// Tab order of the composer, as in the web DOM: plus, field, code
    /// language, actions, send, then the formatting bar.
    pub(super) fn tab_rank(&self, c: Control) -> usize {
        use Control::*;
        match c {
            Attach => 0,
            Input => 1,
            Language => 2,
            Send => 3 + self.geometry.slots.len(),
            Style(Key::Bold) => 20,
            Style(Key::Italic) => 21,
            Style(Key::Strike) => 22,
            Spoiler => 23,
            Style(_) => 24,
            _ => self
                .geometry
                .slots
                .iter()
                .position(|p| p.0 == c)
                .map_or(usize::MAX, |i| 3 + i),
        }
    }
    fn composer_focused(&self) -> bool {
        use Control::*;
        matches!(
            self.focus.focused,
            Some(Input | Attach | Format | CodeMode | Gif | Emoji | Record | Send | Language)
        )
    }
    fn look(&self, c: Control) -> Look {
        Look {
            hover: self.focus.hovered == Some(c),
            focus: self.focus.focused == Some(c),
            ..Look::default()
        }
    }
    pub(super) fn paint_composer(&self, s: &mut Surface, list: &[(Control, Rect)]) {
        use Control::*;
        if self.no_text() || self.panel.reading() {
            return;
        }
        let g = &self.geometry;
        let control = |c: Control| list.iter().find(|p| p.0 == c).map(|p| p.1);
        if let Some(mode) = &self.room().mode {
            let bar = Rect::new(g.field.x, self.over_chips() - 42, g.field.width, 36);
            let end = control(Confirm)
                .or(control(Cancel))
                .map_or(bar.x + bar.width as i32 - 12, |r| r.x - 8);
            let flat;
            let parts = match mode {
                Mode::Reply(_, excerpt) => {
                    let (author, preview) =
                        excerpt.split_once(" · ").unwrap_or(("", excerpt.as_str()));
                    flat = preview.replace('\n', " ");
                    [
                        (web!("composer.replyingTo"), DIM),
                        (author, INK),
                        (flat.as_str(), DIM),
                    ]
                }
                Mode::Edit(..) => [
                    (
                        tr!(
                            "Edytujesz wiadomość",
                            "Editing message",
                            "Nachricht bearbeiten"
                        ),
                        DIM,
                    ),
                    ("", DIM),
                    ("", DIM),
                ],
                Mode::Delete(_, text) => {
                    flat = text.replace('\n', " ");
                    [
                        (
                            tr!("Usunąć wiadomość?", "Delete message?", "Nachricht löschen?"),
                            BODY,
                        ),
                        (flat.as_str(), DIM),
                        ("", DIM),
                    ]
                }
            };
            self.paint_bar(s, bar, parts, end);
            if let Some(r) = control(Cancel) {
                self.paint_close(s, r, self.look(Cancel));
            }
            if let Some(r) = control(Confirm) {
                s.rounded(r, 6, rgb(142, 47, 51));
                if self.focus.focused == Some(Confirm) || self.focus.hovered == Some(Confirm) {
                    s.border(r, 6, 2, LILAC)
                }
                let label = web!("common.remove");
                draw(
                    s,
                    r.x + (r.width as i32 - width(label, 13) as i32) / 2,
                    r.y + 4,
                    label,
                    13,
                    WHITE,
                )
            }
        }
        self.paint_chips(s);
        self.paint_waiting(s, list);
        self.paint_box(s, g.field, self.composer_focused());
        self.paint_edit(s, Input, g.text, &self.room().draft, &self.composer_hint());
        let pending = self
            .live
            .as_ref()
            .is_some_and(|l| l.pending[self.active].is_some());
        for &(c, r) in list {
            let look = self.look(c);
            match c {
                Attach => self.paint_lead(s, r, look, self.composer_focused()),
                Format => self.paint_round(
                    s,
                    r,
                    "textFormat",
                    Look {
                        active: self.shell.format,
                        ..look
                    },
                ),
                CodeMode if self.room().language().is_some() => {
                    let c = circle(r);
                    s.rounded(c, c.width / 2, SOFT);
                    if look.focus {
                        Self::ring(s, r)
                    }
                    icon(
                        s,
                        "code",
                        c.x + (c.width as i32 - 18) / 2,
                        c.y + (c.height as i32 - 18) / 2,
                        18,
                        LILAC,
                    )
                }
                CodeMode => self.paint_round(s, r, "code", look),
                Gif => self.paint_round(
                    s,
                    r,
                    "GIF",
                    Look {
                        active: self.gifs.open(),
                        ..look
                    },
                ),
                Emoji => self.paint_round(
                    s,
                    r,
                    "smiley",
                    Look {
                        active: self.emoji.is_open(),
                        ..look
                    },
                ),
                Record => self.paint_round(
                    s,
                    r,
                    "mic",
                    Look {
                        disabled: pending || !self.recorder_available() || self.chips_go(),
                        ..look
                    },
                ),
                Language => self.paint_code_header(s, r),
                Send => self.paint_send(
                    s,
                    r,
                    if matches!(self.room().mode, Some(Mode::Edit(..))) {
                        "tick"
                    } else {
                        "send"
                    },
                    Look {
                        disabled: !pending
                            && self.room().draft.body.trim().is_empty()
                            && !self.chips_go(),
                        ..look
                    },
                    // Web `.send.waiting`: dimmed until the files are up.
                    pending || self.chips_go() && self.chips.blocked(self.active),
                ),
                _ => {}
            }
        }
        if self.format_pop().is_some() {
            let hovered = self.focus.hovered;
            let focused = self.focus.focused;
            self.paint_format_bar(s, &self.format_rects(), |c| {
                (hovered == Some(c), focused == Some(c))
            });
        }
    }
    /// The formatting bar with its five buttons; `state` gives hover and focus.
    pub(crate) fn paint_format_bar(
        &self,
        s: &mut Surface,
        rects: &[(Control, Rect)],
        state: impl Fn(Control) -> (bool, bool),
    ) {
        use Control::*;
        let pop = bar_area(rects);
        s.rounded(pop, 10, PANEL);
        s.border(pop, 10, 1, LINE);
        for &(c, r) in rects {
            let (hover, focus) = state(c);
            if hover {
                s.rounded(r, 7, OVER)
            }
            if focus {
                s.border(r, 7, 2, LILAC)
            }
            let name = match c {
                Style(Key::Bold) => "bold",
                Style(Key::Italic) => "italic",
                Style(Key::Strike) => "strike",
                Spoiler => "spoiler",
                _ => "inlineCode",
            };
            icon(
                s,
                name,
                r.x + (r.width as i32 - 18) / 2,
                r.y + (r.height as i32 - 18) / 2,
                18,
                if hover { INK } else { BODY },
            )
        }
    }
}

#[cfg(test)]
mod tests;
