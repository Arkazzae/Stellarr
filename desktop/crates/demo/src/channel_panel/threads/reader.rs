use super::*;
use crate::chat_ops::agenda::when;
use crate::composer::chips::{self, Strip};
use crate::composer::{self, Look, ROW};
use stellarr_client::chat_ops::agenda::clock::Timestamp;

pub(super) fn column(b: Rect) -> u32 {
    b.width.saturating_sub(84).max(1)
}

/// The reply composer at the foot of the thread, laid out like the channel
/// composer with web's 8 16 16 padding.
pub(crate) struct ThreadBox {
    pub frame: Rect,
    pub lead: Rect,
    pub text: Rect,
    pub slots: Vec<(Control, Rect)>,
    pub send: Option<Rect>,
    pub touch: bool,
    /// The thread's files, over the bar of scheduled replies as the web's
    /// chips stand over its bar.
    pub chips: Strip,
    /// The draft's time, and its chip with the chip's ×: in the row where
    /// the box has room, else on a strip over it.
    pub at: Option<Timestamp>,
    pub time: Option<(Rect, Rect)>,
    /// The chip's strip over a narrow box, or 0.
    pub strip: u32,
}

impl ThreadBox {
    /// Where what stands on the box begins: the bar of scheduled replies
    /// rests here, over the time's strip, and everything over the field
    /// stacks from it.
    pub(crate) fn top(&self) -> i32 {
        self.frame.y - self.strip as i32
    }
    /// The box as what stands on it sees it: its edges, lifted to `top`.
    pub(crate) fn base(&self) -> Rect {
        let f = self.frame;
        Rect::new(f.x, self.top(), f.width, f.height)
    }
}

impl ChatScene {
    pub(crate) fn thread_draft(&self) -> Option<&Draft> {
        let t = self.panel.reader.as_ref()?;
        self.threads.drafts.get(&t.target)
    }
    pub(crate) fn thread_box(&self, r: Rect) -> ThreadBox {
        use Control::*;
        let draft = self.thread_draft();
        let list = self
            .thread_place()
            .map_or(&[] as &[chips::Chip], |place| self.chips.list(place));
        let payload = draft.is_some_and(|d| !d.body.trim().is_empty()) || !list.is_empty();
        let touch = self.compact_composer(&self.geometry);
        let slots: Vec<_> = if touch {
            [Some(Emoji), (!payload).then_some(Record)]
                .into_iter()
                .flatten()
                .collect()
        } else {
            [
                Some(Format),
                Some(CodeMode),
                self.gif_offered().then_some(Gif),
                Some(Emoji),
                Some(Record),
            ]
            .into_iter()
            .flatten()
            .collect()
        };
        let x = r.x + 16;
        let width = r.width.saturating_sub(32);
        let probe = composer::row(
            Rect::new(x, 0, width, 54),
            1,
            touch,
            true,
            slots.len(),
            payload,
        );
        // A time takes room from the words, as on the channel's field: the
        // chip where the row has room for it, and the wider send button.
        let time = self.thread_time_label();
        let inline = width >= when::ROOM_FOR_TIME;
        let shift = match &time {
            Some((_, label)) if inline => when::chip_width(label) + 8,
            _ => 0,
        };
        let grow = if time.is_some() && payload {
            when::later_width().saturating_sub(probe.send.width)
        } else {
            0
        };
        let narrowed = |t: Rect| {
            Rect::new(
                t.x + shift as i32,
                t.y,
                t.width.saturating_sub(shift + grow),
                t.height,
            )
        };
        let strip_over = if time.is_some() && !inline {
            when::STRIP as u32
        } else {
            0
        };
        let count = draft.map_or(1, |d| {
            self.shell.wrapped.count(d, narrowed(probe.text)) as u32
        });
        // The strip never takes more than a quarter of the window, as over
        // the channel's field; the field gives up rows before it does.
        let limit = (self.geometry.h / 4).max(50);
        let strip = |bottom| chips::lay(list, x, bottom, width, limit, touch);
        let lifted = strip(0).height;
        let room = r.height.saturating_sub(
            52 + 24 + 88 + self.thread_waiting_reserve() as u32 + strip_over + lifted,
        );
        let rows = count
            .min(composer::max_rows(self.geometry.h))
            .min(room / ROW + 1)
            .max(1);
        let height = composer::box_height(rows, touch);
        let frame = Rect::new(x, r.y + r.height as i32 - 16 - height as i32, width, height);
        let mut row = composer::row(frame, rows, touch, true, slots.len(), payload);
        let chip = time.as_ref().map(|(_, label)| {
            let words = if inline { row.text.x } else { frame.x };
            when::chip_rects(frame, words, label)
        });
        row.text = narrowed(row.text);
        // The send button widens to the left to say it schedules.
        row.send = Rect::new(
            row.send.x - grow as i32,
            row.send.y,
            row.send.width + grow,
            row.send.height,
        );
        for a in &mut row.actions {
            a.x -= grow as i32;
        }
        ThreadBox {
            frame,
            lead: row.lead,
            text: row.text,
            slots: slots.into_iter().zip(row.actions).collect(),
            send: payload.then_some(row.send),
            touch,
            chips: strip(frame.y - strip_over as i32 - self.thread_waiting_reserve()),
            at: time.map(|(at, _)| at),
            time: chip,
            strip: strip_over,
        }
    }
    /// The top of what stands on the thread's field: its chips, the bar of
    /// scheduled replies under them, or the field itself.
    pub(crate) fn thread_field_top(&self, b: &ThreadBox) -> i32 {
        b.top() - self.thread_waiting_reserve() - b.chips.height as i32
    }
    /// The transcript between the header and what stands on the field.
    fn thread_body_over(&self, r: Rect, b: &ThreadBox) -> Rect {
        let bottom = self.thread_field_top(b) - 8;
        Rect::new(r.x, r.y + 52, r.width, (bottom - r.y - 52).max(0) as u32)
    }
    /// The thread transcript between the header and the composer.
    pub(super) fn thread_body_in(&self, r: Rect) -> Rect {
        self.thread_body_over(r, &self.thread_box(r))
    }
    pub(crate) fn thread_body(&self) -> Rect {
        self.thread_body_in(self.panel_rect())
    }
    /// Keeps the transcript above a composer that grew or shrank, or a bar
    /// that came or went over it.
    pub(crate) fn fit_thread(&mut self) {
        if self.panel.reader.is_none() {
            return;
        }
        let height = self.thread_body().height;
        if let Some(t) = self.panel.reader.as_mut() {
            t.timeline.set_viewport_height(height)
        }
    }
    pub(crate) fn thread_format(&self, b: &ThreadBox) -> Vec<(Control, Rect)> {
        composer::format_bar(b.frame, self.thread_field_top(b), b.touch)
    }
    /// Opens the formatting bar from the touch plus menu.
    pub(crate) fn open_thread_format(&mut self) {
        if let Some(t) = self.panel.reader.as_mut() {
            t.format = true;
            self.panel.focused = true;
        }
    }
    /// Where the keys write in the thread: the editor over a message while
    /// it has them, else the field.
    pub(crate) fn thread_editor(&self) -> Option<(Rect, Option<&Draft>)> {
        let t = self.panel.reader.as_ref()?;
        if !self.panel.focused {
            None
        } else if t.edit_keys {
            self.thread_edit_keys()
        } else {
            Some((self.thread_box(self.panel_rect()).text, self.thread_draft()))
        }
    }
    /// Whether the keys are in the thread's field, not an editor over one
    /// of its messages.
    pub(crate) fn thread_field_keys(&self) -> bool {
        self.panel.focused && self.panel.reader.as_ref().is_some_and(|t| !t.edit_keys)
    }
    pub(crate) fn insert_thread_emoji(&mut self, text: &str) -> bool {
        let Some(t) = &self.panel.reader else {
            return false;
        };
        self.threads
            .drafts
            .entry(t.target.clone())
            .or_default()
            .insert(text);
        self.fit_thread();
        true
    }
    pub(in crate::channel_panel) fn thread_event(&mut self, e: &Event, r: Rect) -> bool {
        if self.thread_edit_event(e) {
            self.fit_thread();
            return true;
        }
        if let Some(spent) = self.thread_keys(e, r) {
            return spent;
        }
        if self.carry_thread_chip(e, r) {
            return true;
        }
        let laid = self.thread_box(r);
        let b = self.thread_body_over(r, &laid);
        let show = self.thread_waiting_show(laid.base());
        let row_hit = if matches!(e, Event::Down | Event::Up) {
            self.panel
                .pointer
                .and_then(|(x, y)| self.transcript_hit(b, x, y))
        } else {
            None
        };
        let hover = match e {
            Event::Move(x, y) => self.thread_hover(b, *x, *y),
            _ => None,
        };
        let on_editor = matches!(&row_hit, Some((_, RowTarget::Entry(Part::Edit(_)))));
        let bar = if self.panel.reader.as_ref().is_some_and(|t| t.format) {
            self.thread_format(&laid)
        } else {
            Vec::new()
        };
        let p = &mut self.panel;
        if let Event::Move(x, y) = e {
            p.pointer = Some((*x, *y))
        }
        let inside = p.pointer.is_some_and(|(x, y)| r.contains(x, y));
        let current = p.reader.as_mut().unwrap();
        let key = &current.target;
        let (x, y) = p.pointer.unwrap_or_default();
        let end = r.x + r.width as i32;
        let on_bar = !bar.is_empty() && composer::bar_area(&bar).contains(x, y);
        let hit = if !inside {
            None
        } else if y < r.y + 52 {
            if x >= end - 42 {
                Some(Hit::Close)
            } else if x >= end - 84 {
                Some(Hit::Expand)
            } else {
                None
            }
        } else if p.error.is_some()
            && self
                .threads
                .drafts
                .get(key)
                .is_some_and(|d| !d.body.is_empty())
            && (r.y + 92..r.y + 132).contains(&y)
        {
            Some(Hit::Discard)
        } else if on_bar {
            bar.iter()
                .find(|(_, b)| b.contains(x, y))
                .map(|&(c, _)| match c {
                    Control::Style(k) => Hit::Style(k),
                    other => Hit::Tool(other),
                })
        } else if let Some((n, part)) = laid.chips.hit(x, y) {
            Some(Hit::Chip(n, part))
        } else if show.is_some_and(|s| s.contains(x, y)) {
            Some(Hit::ShowScheduled)
        } else if laid.time.is_some_and(|(_, remove)| remove.contains(x, y)) {
            Some(Hit::DropTime)
        } else if laid.lead.contains(x, y) {
            Some(Hit::Extras)
        } else if laid.send.is_some_and(|s| s.contains(x, y)) {
            Some(Hit::Send)
        } else {
            laid.slots
                .iter()
                .find(|(_, b)| b.contains(x, y))
                .map(|&(c, _)| match c {
                    Control::Format => Hit::Format,
                    Control::Emoji => Hit::Emoji,
                    other => Hit::Tool(other),
                })
        };
        match e {
            Event::Leave | Event::Blur => {
                current.down = None;
                current.hover = None;
                p.pointer = None;
                p.pressed = None;
                self.preedit.clear();
                return false;
            }
            Event::Move(..) if inside => {
                self.pointer = None;
                self.focus.hovered = None;
                current.hover = hover;
            }
            Event::Down if inside => {
                self.focus = Focus::default();
                p.focused = true;
                p.pressed = hit;
                current.selected = None;
                // A press elsewhere gives the keys back to the field.
                current.edit_keys &= on_editor;
                current.down = if hit.is_none() && !on_bar {
                    row_hit
                } else {
                    None
                };
                if hit.is_none() && laid.frame.contains(x, y) {
                    self.threads
                        .drafts
                        .entry(key.clone())
                        .or_default()
                        .point_draft(laid.text, x, y)
                }
            }
            Event::Down => {
                current.down = None;
                p.focused = false;
                self.preedit.clear();
                return false;
            }
            Event::Up if p.pressed.is_some() || current.down.is_some() || inside => {
                if let Some(down) = current.down.take() {
                    if hit.is_none() && row_hit.as_ref() == Some(&down) {
                        self.activate_thread_row(down.0, down.1, b)
                    }
                    return true;
                }
                if p.pressed.take() == hit {
                    match hit {
                        Some(Hit::Close) => self.close_channel_panel(),
                        Some(Hit::Expand) => {
                            current.expanded = !current.expanded;
                            self.relayout()
                        }
                        Some(Hit::Discard) if current.confirming => {
                            self.threads.drafts.remove(key);
                            self.timing.threads.remove(key);
                            // The draft's files go with its words.
                            self.chips.clear(&chips::Place {
                                room: key.0,
                                thread: Some(key.1.clone()),
                            });
                            if self.threads.rail == Some(key.0) {
                                self.threads.rows.retain(|row| row.id != key.1);
                            }
                            self.close_channel_panel();
                        }
                        Some(Hit::Discard) => current.confirming = true,
                        Some(Hit::Extras) => {
                            current.format = false;
                            self.thread_menu()
                        }
                        Some(Hit::Format) => current.format = !current.format,
                        Some(Hit::Emoji) => {
                            current.format = false;
                            self.emoji.open();
                            self.action = Some(Action::Social(stellarr_client::social::Op::Emoji))
                        }
                        Some(Hit::Style(k)) => {
                            current.format = false;
                            self.threads
                                .drafts
                                .entry(key.clone())
                                .or_default()
                                .key_at(laid.text, true, false, k, false);
                        }
                        Some(Hit::Tool(Control::Spoiler)) => {
                            current.format = false;
                            self.threads
                                .drafts
                                .entry(key.clone())
                                .or_default()
                                .spoiler();
                        }
                        Some(Hit::Tool(Control::Gif)) => {
                            current.format = false;
                            self.open_gifs()
                        }
                        Some(Hit::Tool(Control::CodeMode)) => {
                            current.format = false;
                            self.thread_code_menu()
                        }
                        Some(Hit::Tool(Control::Record)) if laid.send.is_none() => {
                            self.open_recorder()
                        }
                        Some(Hit::Send) => self.send_thread(),
                        Some(Hit::DropTime) => self.drop_thread_time(),
                        Some(Hit::Chip(n, part)) => {
                            let next = self.press_chip(n, part);
                            // A key press keeps the keyboard on the strip, as
                            // the channel's does, or gives it to the field.
                            if self.panel.stop.is_some() {
                                self.panel.stop = next.map(|(n, part)| Hit::Chip(n, part));
                            }
                        }
                        Some(Hit::ShowScheduled) => {
                            current.format = false;
                            self.open_thread_scheduled();
                            return true;
                        }
                        _ => {}
                    }
                }
            }
            Event::Scroll(d) if inside => current.timeline.scroll_by(*d),
            Event::Secondary if inside => {
                if let Some((x, y)) = p.pointer {
                    self.raise_thread_menu(x, y);
                }
            }
            Event::Key(Key::Escape) if current.selected.take().is_some() => {}
            Event::Key(Key::Escape) if current.format => current.format = false,
            Event::Key(Key::Escape) => self.close_channel_panel(),
            Event::Move(..) => {
                current.hover = None;
                return false;
            }
            Event::Up | Event::Scroll(_) => return false,
            _ if !p.focused => return false,
            Event::Key(_) if !self.preedit.is_empty() => return false,
            Event::Key(Key::Up | Key::Down)
                if !current.rows.is_empty()
                    && (current.selected.is_some()
                        || matches!(e, Event::Key(Key::Up))
                            && self
                                .threads
                                .drafts
                                .get(key)
                                .is_none_or(|d| d.body.is_empty())) =>
            {
                let n = match current.selected {
                    None => current.timeline.visible().end.saturating_sub(1),
                    Some(i) if matches!(e, Event::Key(Key::Up)) => i.saturating_sub(1),
                    Some(i) => i + 1,
                };
                current.selected = (n < current.rows.len()).then_some(n);
                if n < current.rows.len() {
                    let top = current.timeline.row_y(n);
                    let bottom = current.timeline.row_y(n + 1) - b.height as i64;
                    current
                        .timeline
                        .scroll_by(if top < 0 { top } else { bottom.max(0).min(top) });
                }
            }
            Event::Key(Key::Enter) if current.selected.is_some() => {
                let n = current.selected.unwrap();
                self.activate_thread_row(n, RowTarget::Menu, b)
            }
            Event::Key(Key::Menu) if current.selected.is_some() => {
                let n = current.selected.unwrap();
                self.thread_menu_key(n, b);
            }
            Event::Key(Key::PageDown) => current.timeline.scroll_by(b.height as i64),
            Event::Key(Key::PageUp) => current.timeline.scroll_by(-(b.height as i64)),
            Event::Key(Key::Enter | Key::Submit) => self.send_thread(),
            Event::Preedit(text) => {
                current.selected = None;
                self.preedit.clone_from(text)
            }
            _ => {
                let d = self.threads.drafts.entry(key.clone()).or_default();
                match e {
                    Event::Key(k) | Event::Extend(k) => {
                        if let Some(data) =
                            d.key_at(laid.text, true, false, *k, matches!(e, Event::Extend(_)))
                        {
                            self.action = Some(Action::Copy(data))
                        }
                    }
                    Event::Text(text) => {
                        current.selected = None;
                        self.preedit.clear();
                        let value = text
                            .replace("\r\n", "\n")
                            .replace('\r', "\n")
                            .replace('\t', " ");
                        let value: String = value
                            .chars()
                            .filter(|c| !c.is_control() || *c == '\n')
                            .collect();
                        if !value.is_empty() {
                            d.insert(&value)
                        }
                    }
                    _ => {}
                }
            }
        }
        self.fit_thread();
        // A wheel or a key may have moved the messages under the pointer.
        if !matches!(e, Event::Move(..)) {
            self.rehover_thread();
        }
        true
    }
    /// The thread strip's drag, ahead of the buttons under the pointer.
    fn carry_thread_chip(&mut self, e: &Event, r: Rect) -> bool {
        let Some(place) = self.thread_place() else {
            return false;
        };
        let pressed = matches!(e, Event::Down) && self.chip_place().as_ref() == Some(&place);
        if !self.chips.carrying(&place) && !pressed {
            return false;
        }
        let laid = self.thread_box(r);
        let spent = self.carry_chip(e, &laid.chips, place, self.panel.pointer);
        if spent {
            if let Event::Move(x, y) = e {
                self.panel.pointer = Some((*x, *y));
            }
            self.panel.pressed = None;
        }
        spent
    }
    pub(in crate::channel_panel) fn paint_thread(&self, s: &mut Surface, r: Rect, t: &Reader) {
        let x = r.x;
        let end = x + r.width as i32;
        let y = r.y;
        let laid = self.thread_box(r);
        let top = self.thread_field_top(&laid);
        let b = self.thread_body_over(r, &laid);
        s.with_clip(r, |s| {
            s.fill(r, PANEL);
            if self.geometry.w >= 1280 {
                s.fill(Rect::new(x, y, 1, r.height), LINE);
            }
            s.fill(Rect::new(x, y + 51, r.width, 1), LINE);
            stellarr_ui::text::draw_author(
                s,
                x + 16,
                y + centred(15, 51),
                web!("room.thread"),
                INK,
            );
            icon(
                s,
                if t.expanded { "collapse" } else { "expand" },
                end - 72,
                y + 17,
                18,
                BODY,
            );
            icon(s, "x", end - 30, y + 17, 18, BODY);
            if self.panel.error.is_some()
                && self
                    .threads
                    .drafts
                    .get(&t.target)
                    .is_some_and(|d| !d.body.is_empty())
            {
                s.rounded(
                    Rect::new(x + 16, y + 92, r.width.saturating_sub(32), 40),
                    10,
                    OVER,
                );
                label(
                    s,
                    x + 26,
                    y + 92 + centred(14, 40),
                    end - 20,
                    if t.confirming {
                        tr!(
                            "Potwierdź usunięcie szkicu",
                            "Confirm discard",
                            "Löschen bestätigen"
                        )
                    } else {
                        tr!("Usuń szkic", "Discard draft", "Entwurf löschen")
                    },
                    14,
                    RED,
                )
            }
            if t.rows.is_empty() {
                label(
                    s,
                    x + 16,
                    y + 65,
                    end - 16,
                    self.panel.error.unwrap_or(web!("common.loading")),
                    14,
                    BODY,
                )
            }
            s.with_clip(b, |s| {
                for n in t.timeline.visible() {
                    let row = &t.rows[n];
                    let at = t.at(b, n);
                    view::day_divider(s, row, b, at, 16);
                    self.paint_thread_wash(s, b, t, n);
                    let top = at + row.divider_inset() as i32 + 10;
                    let id = &row.remote.as_ref().unwrap().author_id;
                    view::avatar(self, s, x + 16, top, 40, id, None);
                    let left = x + 68;
                    let span = stellarr_ui::text::author_width(row.name()).min(column(b) / 2);
                    s.with_clip(Rect::new(left, top, span, 23), |s| {
                        stellarr_ui::text::draw_author(
                            s,
                            left,
                            top + 2,
                            row.name(),
                            if self.appearance.light() {
                                LILAC
                            } else {
                                view::identity(id).1
                            },
                        )
                    });
                    label(
                        s,
                        left + span as i32 + 8,
                        top + 5,
                        end - 44,
                        row.stamp(),
                        12,
                        DIM,
                    );
                    // A phone keeps the dots in the toolbar's place.
                    if self.geometry.compact_actions {
                        if t.selected == Some(n) {
                            s.border(Rect::new(end - 40, top - 5, 32, 32), 7, 2, LILAC)
                        }
                        icon(s, "dots", end - 33, top + 2, 18, DIM);
                    }
                    if row.edit.is_some() {
                        self.paint_thread_edit(s, b, t, n);
                    } else {
                        let style = self.appearance.style;
                        let end = row.paint_body(s, left, top + 23, column(b), style);
                        if row.edited {
                            draw(s, left, end + 1, web!("message.edited"), 12, DIM)
                        }
                    }
                    self.draw_row_extra(s, row, None, t.extra(b, n));
                    self.paint_thread_chips(s, b, t, n);
                }
                self.paint_thread_bars(s, b, t);
            });
            if let Some(msg) = &t.error
                && !t.format
            {
                s.fill(Rect::new(x + 1, top - 30, r.width - 1, 24), PANEL);
                label(s, x + 16, top - 26, end - 16, msg, 13, RED)
            }
            self.paint_thread_box(s, &laid, t);
            self.paint_thread_stop(s, r, &laid);
        })
    }
    fn paint_thread_box(&self, s: &mut Surface, laid: &ThreadBox, t: &Reader) {
        use Control::*;
        let pointer = self.panel.pointer;
        let look = |r: Rect| Look {
            hover: pointer.is_some_and(|(x, y)| r.contains(x, y)),
            ..Look::default()
        };
        let empty = Draft::default();
        let draft = self.thread_draft().unwrap_or(&empty);
        let focused = self.panel.focused;
        // The editor over a message has the keys, not the field.
        let typing = focused && !t.edit_keys;
        let pending = self
            .live
            .as_ref()
            .is_some_and(|l| l.pending[self.active].is_some());
        let place = self.thread_place();
        if let Some(place) = &place {
            self.paint_strip(s, &laid.chips, place, |n, part, r| {
                let ring = focused && self.panel.stop == Some(Hit::Chip(n, part));
                (look(r).hover, ring)
            });
        }
        // Web `.send.waiting`: dimmed until the files are up, and while a
        // reply sent for later waits for its answer.
        let blocked = place
            .as_ref()
            .is_some_and(|place| self.chips.blocked(place) || self.sending_later(place));
        if let Some(show) = self.thread_waiting_show(laid.base()) {
            let ring = focused && self.panel.stop == Some(Hit::ShowScheduled);
            self.paint_thread_waiting(s, laid.base(), (look(show).hover, ring));
        }
        self.paint_box(s, laid.frame, typing);
        self.paint_lead(s, laid.lead, look(laid.lead), focused);
        for &(c, r) in &laid.slots {
            let l = look(r);
            match c {
                Format => self.paint_round(
                    s,
                    r,
                    "textFormat",
                    Look {
                        active: t.format,
                        ..l
                    },
                ),
                CodeMode => self.paint_round(s, r, "code", l),
                Gif => self.paint_round(
                    s,
                    r,
                    "GIF",
                    Look {
                        active: self.gifs.open(),
                        ..l
                    },
                ),
                Emoji => self.paint_round(
                    s,
                    r,
                    "smiley",
                    Look {
                        active: self.emoji.is_open(),
                        ..l
                    },
                ),
                Record => self.paint_round(
                    s,
                    r,
                    "mic",
                    Look {
                        disabled: pending || laid.send.is_some() || !self.recorder_available(),
                        ..l
                    },
                ),
                _ => {}
            }
        }
        let busy = !t.rows.is_empty() && (pending || blocked);
        if let Some(r) = laid.send
            && laid.at.is_none()
        {
            self.paint_send(
                s,
                r,
                "send",
                Look {
                    disabled: t.rows.is_empty(),
                    ..look(r)
                },
                busy,
            );
        }
        self.paint_draft(
            s,
            laid.text,
            draft,
            web!("room.threadPlaceholder"),
            typing,
            None,
        );
        self.paint_thread_time(s, laid, busy);
        if t.format {
            let bar = self.thread_format(laid);
            self.paint_format_bar(s, &bar, |c| {
                let r = bar
                    .iter()
                    .find(|p| p.0 == c)
                    .map(|p| p.1)
                    .unwrap_or_default();
                (look(r).hover, false)
            });
        }
    }
    pub(crate) fn paint_thread_row(&self, s: &mut Surface, r: Rect, i: usize, n: usize) {
        let end = r.x + r.width as i32 - 8;
        let Some(card) = self.threads.rows.get(n) else {
            label(
                s,
                r.x + 32,
                r.y + centred(13, r.height),
                end,
                if self.threads.busy {
                    web!("common.loading")
                } else if self.threads.failed {
                    tr!("Ponów", "Retry", "Erneut versuchen")
                } else {
                    tr!("Brak wątków", "No threads", "Keine Threads")
                },
                13,
                DIM,
            );
            return;
        };
        let active = self
            .panel
            .reader
            .as_ref()
            .is_some_and(|t| t.target.0 == i && t.target.1 == card.id);
        if active || self.focus.hovered == Some(ThreadRow(i, n)) {
            s.rounded(r, 7, if active { SOFT } else { OVER })
        }
        icon(
            s,
            "thread",
            r.x + 22,
            r.y + 17,
            14,
            if active { LILAC } else { DIM },
        );
        label(s, r.x + 44, r.y + 5, end, &card.preview, 13, INK);
        label(s, r.x + 44, r.y + 24, end, &card.author, 12, DIM)
    }
}
