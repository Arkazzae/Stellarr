use super::*;
use crate::chat_ops::agenda::when;
use crate::code::head::{self, Space};
use crate::code::keys::Typed;
use crate::composer::chips::{self, Strip};
use crate::composer::{self, Go, Look, Site};
use crate::select::List;
use crate::smooth::{key_step, page_step};
use crate::transcript::EditPart;
use stellarr_client::chat_ops::agenda::clock::Timestamp;
use stellarr_ui::text::LineBox;

/// The reply composer at the foot of the thread, laid out like the channel
/// composer with web's 8 16 16 padding.
pub(crate) struct ThreadBox {
    pub frame: Rect,
    pub lead: Rect,
    pub text: Rect,
    pub slots: Vec<(Control, Rect)>,
    pub send: Option<Rect>,
    /// Where it stands, shown or not.
    go: Rect,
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
    /// What stands under the thread's field.
    pub(super) fn thread_told(&self) -> &str {
        let refusal = self.panel.reader.as_ref().and_then(|t| t.error.as_deref());
        let refusal = refusal.unwrap_or_default();
        let files = self.thread_place().is_some_and(|p| self.chips.any(p));
        self.thread_draft()
            .map_or(refusal, |d| d.told(refusal, files))
    }
    pub(crate) fn thread_box(&self, r: Rect) -> ThreadBox {
        use Control::*;
        let draft = self.thread_draft();
        let list = self
            .thread_place()
            .map_or(&[] as &[chips::Chip], |place| self.chips.list(place));
        let x = r.x + 16;
        let width = r.width.saturating_sub(32);
        // A command in the field takes the row between the plus and send.
        let command = self.argument_height(width, self.geometry.w);
        let words = draft.is_some_and(|d| !d.body.trim().is_empty());
        let payload = command.is_none() && (words || !list.is_empty());
        let touch = self.compact_composer(&self.geometry);
        let code = command.is_none() && draft.is_some_and(Draft::is_code);
        let slots: Vec<_> = if command.is_some() {
            Vec::new()
        } else if code {
            [
                Some(CodeMode),
                Some(Attach),
                self.gif_offered().then_some(Gif),
                Some(Record),
            ]
            .into_iter()
            .flatten()
            .collect()
        } else if touch {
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
        let fit = self.fit();
        let told = composer::refusal_height(self.thread_told(), width);
        // All the chips show, as on the web, as long as the box and a line
        // of the replies keep their room.
        let limit = (r.height.saturating_sub(52 + 24 + 88 + 54 + told)).max(50);
        let bottom = r.y + r.height as i32 - 16 - told as i32;
        // A recording takes the whole box, and its buttons are its own.
        if self.taping_thread()
            && let Some(height) = self.tape_height(width)
        {
            let frame = Rect::new(x, bottom - height as i32, width, height);
            return ThreadBox {
                frame,
                lead: Rect::default(),
                text: Rect::default(),
                slots: self.tape_knobs(frame),
                send: None,
                go: Rect::default(),
                touch,
                chips: chips::lay(list, x, frame.y, width, limit, touch),
                at: None,
                time: None,
                strip: 0,
            };
        }
        let probe = composer::row(
            Rect::new(x, 0, width, 54),
            1,
            fit,
            true,
            slots.len(),
            payload,
        );
        // A time takes room from the words, as on the channel's field: the
        // chip where the row has room for it, and the wider send button. Over
        // code it always waits over the box.
        let time = self.thread_time_label();
        let inline = width >= when::ROOM_FOR_TIME && !code;
        let shift = match &time {
            Some((_, label)) if inline => {
                when::chip_width(label, self.shell.coarse) + when::BESIDE_CHIP
            }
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
        let empty = Draft::new();
        let draft = draft.unwrap_or(&empty);
        let hand = self.draft_hand(draft, self.geometry.w);
        let lines = self.field_lines(
            draft,
            web!("room.threadPlaceholder"),
            narrowed(probe.text).width,
            hand,
        );
        // The field gives up rows before the strip does.
        let strip = |bottom| chips::lay(list, x, bottom, width, limit, touch);
        let lifted = strip(0).height;
        let room = r.height.saturating_sub(
            52 + 24 + 88 + self.thread_waiting_reserve() as u32 + strip_over + lifted + told,
        );
        let (frame, row) = if code {
            let space = Space {
                x,
                bottom,
                width,
                window: self.geometry.h,
                most: room + 54,
            };
            let send = payload.then_some(probe.send.width + grow);
            head::lay(space, (draft, hand), fit, slots.len(), send)
        } else {
            let field = hand.grown(lines, self.geometry.h, room + hand.tall(1));
            let height = command.unwrap_or_else(|| composer::box_height(field, fit));
            let frame = Rect::new(x, bottom - height as i32, width, height);
            let mut row = composer::row(frame, field, fit, true, slots.len(), payload);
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
            (frame, row)
        };
        let shown = time.as_ref().filter(|_| command.is_none() || !inline);
        let chip = shown.map(|(_, label)| {
            let words = inline.then_some(row.text.x - shift as i32);
            when::chip_rects(frame, words, label, self.shell.coarse)
        });
        ThreadBox {
            frame,
            lead: row.lead,
            text: row.text,
            slots: slots.into_iter().zip(row.actions).collect(),
            send: payload.then_some(row.send),
            go: row.send,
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
    /// What the panel's own things stand in: right of the line that a column
    /// has beside the room. The web's `.thread-panel-inner` keeps the width
    /// beside the room and lets its last pixel go; over the room it has
    /// what is left.
    pub(crate) fn thread_rect(&self) -> Rect {
        let r = self.panel_rect();
        let line = u32::from(self.geometry.w >= 1280);
        let docked = self.panel.docked(self.geometry.w);
        Rect {
            x: r.x + line as i32,
            width: if docked { r.width } else { r.width - line },
            ..r
        }
    }
    /// The transcript between the header and what stands on the field.
    fn thread_body_over(&self, r: Rect, b: &ThreadBox) -> Rect {
        let bottom = self.thread_field_top(b) - 8;
        Rect::new(r.x, r.y + 52, r.width, (bottom - r.y - 52).max(0) as u32)
    }
    /// The thread transcript between the header and the composer.
    pub(crate) fn thread_body(&self) -> Rect {
        let r = self.thread_rect();
        self.thread_body_over(r, &self.thread_box(r))
    }
    /// The way out of a thread that cannot be read while words wait in its
    /// field.
    pub(super) fn thread_discard(&self) -> Option<Rect> {
        let written = self.thread_draft().is_some_and(|d| !d.body.is_empty());
        let r = self.thread_rect();
        (self.panel.error.is_some() && written)
            .then(|| Rect::new(r.x + 16, r.y + 92, r.width.saturating_sub(32), 40))
    }
    /// What stands in place of messages still on their way.
    pub(crate) fn thread_loads(&self) -> Option<&'static str> {
        self.panel.error.is_none().then_some(web!("common.loading"))
    }
    pub(crate) fn thread_format(&self, b: &ThreadBox) -> Vec<(Control, Rect)> {
        let r = self.thread_rect();
        let corner = (r.x + r.width as i32 - 20, self.thread_field_top(b) - 4);
        composer::format_bar(corner, b.touch)
    }
    /// The button of the thread's box under the pointer, by the channel's
    /// name for it; none while one is held.
    pub(crate) fn thread_button_under(&self) -> Option<(Control, Rect)> {
        let reader = self.panel.reader.as_ref()?;
        let (x, y) = self.panel.pointer?;
        if self.panel.pressed.is_some() {
            return None;
        }
        let laid = self.thread_box(self.thread_rect());
        let mut list = if reader.format {
            self.thread_format(&laid)
        } else {
            Vec::new()
        };
        if let Some((picker, close)) = self.code_buttons() {
            list.push((Control::Language, picker));
            list.extend(close.map(|r| (Control::CodeOff, r)));
        } else {
            list.push((Control::Attach, laid.lead));
        }
        list.extend(laid.time.map(|(_, remove)| (Control::DropTime, remove)));
        list.extend(laid.slots);
        list.into_iter().find(|(_, r)| r.contains(x, y))
    }
    pub(crate) fn show_thread_format(&mut self, open: bool) {
        if let Some(t) = self.panel.reader.as_mut() {
            t.format = open
        }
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
            let (field, edit) = self.thread_edit_keys()?;
            Some((field, Some(&edit.draft)))
        } else {
            Some((
                self.thread_box(self.thread_rect()).text,
                self.thread_draft(),
            ))
        }
    }
    /// Whether the keys are in the thread's field, not an editor over one
    /// of its messages.
    pub(crate) fn thread_field_keys(&self) -> bool {
        self.panel.focused && self.panel.reader.as_ref().is_some_and(|t| !t.edit_keys)
    }
    pub(crate) fn insert_thread_emoji(&mut self, text: &str) {
        let Some(t) = &self.panel.reader else {
            return;
        };
        self.threads
            .drafts
            .entry(t.target.clone())
            .or_default()
            .insert_apart(text);
        self.fit_thread();
    }
    pub(in crate::channel_panel) fn thread_event(&mut self, e: &Event) -> bool {
        let (panel, r) = (self.panel_rect(), self.thread_rect());
        if self.thread_edit_event(e) {
            self.fit_thread();
            return true;
        }
        let typed;
        let e = match self.type_thread_code(e) {
            None | Some(Typed::On) => e,
            Some(Typed::Line) => {
                typed = Event::Text("\n".into());
                &typed
            }
            Some(sends) => {
                if sends == Typed::Send {
                    self.send_thread()
                }
                self.fit_thread();
                return true;
            }
        };
        if let Some(spent) = self.thread_keys(e, r) {
            return spent;
        }
        if self.carry_thread_chip(e, r) || self.thread_scroll_event(e) {
            return true;
        }
        let laid = self.thread_box(r);
        let b = self.thread_body_over(r, &laid);
        let show = self.thread_waiting_show(laid.base());
        let head = self.thread_head_buttons(r);
        let jump = self.thread_jump();
        let row_hit = if matches!(e, Event::Down | Event::Up) {
            self.panel
                .pointer
                .and_then(|(x, y)| self.transcript_hit(x, y))
        } else {
            None
        };
        let hover = match e {
            Event::Move(x, y) => self.thread_hover(*x, *y),
            _ => None,
        };
        let on_editor = matches!(&row_hit, Some((_, RowTarget::Entry(Part::Edit(_)))));
        let bar = if self.panel.reader.as_ref().is_some_and(|t| t.format) {
            self.thread_format(&laid)
        } else {
            Vec::new()
        };
        let taping = self.taping_thread();
        let discard = self.thread_discard();
        let turned = matches!(e, Event::Scroll(d) if self.roll_thread_edit(*d));
        let code = self.code_buttons();
        let empty = Draft::new();
        let draft = self.thread_draft().unwrap_or(&empty);
        let hand = self.draft_hand(draft, self.geometry.w);
        let covered = self.room_covered() && self.focus.focused != Some(Control::Query);
        // Escape closes a thread from where opening it leaves the keyboard.
        let left = matches!(
            self.focus.focused,
            None | Some(Control::ThreadRow(..) | Control::Thread(_))
        );
        let escapes =
            left && matches!(e, Event::Key(Key::Escape)) && (covered || !self.room_has_layers());
        let p = &mut self.panel;
        if !matches!(e, Event::Move(..)) {
            p.selecting = false
        }
        if let Event::Move(x, y) = e {
            p.pointer = Some((*x, *y))
        }
        let inside = p.pointer.is_some_and(|(x, y)| panel.contains(x, y));
        let current = p.reader.as_mut().unwrap();
        let key = &current.target;
        let (x, y) = p.pointer.unwrap_or_default();
        // A press held in an editor's words marks them.
        let held = match &current.down {
            Some((n, RowTarget::Entry(Part::Edit(EditPart::Field)))) => Some(*n),
            _ => None,
        };
        if let (Event::Move(..), Some(n)) = (e, held) {
            self.point_thread_edit(n, true);
            return true;
        }
        let on_bar = !bar.is_empty() && composer::bar_area(&bar).contains(x, y);
        let hit = if !inside {
            None
        } else if y < r.y + 52 {
            head.iter().find(|(_, b)| b.contains(x, y)).map(|b| b.0)
        } else if discard.is_some_and(|r| r.contains(x, y)) {
            Some(Hit::Discard)
        } else if on_bar {
            bar.iter()
                .find(|(_, b)| b.contains(x, y))
                .map(|&(c, _)| Hit::format(c))
        } else if jump.is_some_and(|j| j.contains(x, y)) {
            Some(Hit::Latest)
        } else if let Some((n, part)) = laid.chips.hit(x, y) {
            Some(Hit::Chip(n, part))
        } else if show.is_some_and(|s| s.contains(x, y)) {
            Some(Hit::ShowScheduled)
        } else if laid.time.is_some_and(|(_, remove)| remove.contains(x, y)) {
            Some(Hit::DropTime)
        } else if code.is_some_and(|(picker, _)| picker.contains(x, y)) {
            Some(Hit::Tool(Control::Language))
        } else if code.is_some_and(|(_, close)| close.is_some_and(|r| r.contains(x, y))) {
            Some(Hit::Tool(Control::CodeOff))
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
            // The button held since a press in the words selects them.
            Event::Move(x, y) if p.selecting => {
                let draft = self.threads.drafts.entry(key.clone()).or_default();
                draft.point(&mut self.clicks, (laid.text, hand), (*x, *y), true);
                return true;
            }
            Event::Move(..) if inside => {
                self.pointer = None;
                self.focus.hovered = None;
                current.hover = hover;
            }
            Event::Down if inside => {
                self.focus = Focus::default();
                p.focused = true;
                current.format &= on_bar || hit == Some(Hit::Format);
                p.pressed = hit;
                current.selected = None;
                // A press elsewhere gives the keys back to the field.
                current.edit_keys &= on_editor;
                current.down = if hit.is_none() && !on_bar {
                    row_hit
                } else {
                    None
                };
                if hit.is_none() && laid.text.width > 0 && laid.frame.contains(x, y) {
                    let draft = self.threads.drafts.entry(key.clone()).or_default();
                    draft.point(&mut self.clicks, (laid.text, hand), (x, y), false);
                    p.selecting = true
                }
                let field = match &current.down {
                    Some((n, RowTarget::Entry(Part::Edit(EditPart::Field)))) => Some(*n),
                    _ => None,
                };
                let words = matches!(current.down, None | Some((_, RowTarget::Text(_))));
                if let Some(n) = field {
                    self.point_thread_edit(n, false)
                } else if hit.is_none() && !on_bar && words && !self.code_bar_press(List::Thread) {
                    self.pick_press(List::Thread);
                }
            }
            Event::Down => {
                current.down = None;
                current.format = false;
                p.focused = false;
                self.preedit.clear();
                return false;
            }
            Event::Up if p.pressed.is_some() || current.down.is_some() || inside => {
                if let Some(down) = current.down.take() {
                    if hit.is_none() && row_hit.as_ref() == Some(&down) {
                        self.activate_thread_row(down.0, down.1)
                    }
                    return true;
                }
                if p.pressed.take() == hit {
                    match hit {
                        Some(Hit::Close) => self.close_channel_panel(),
                        Some(Hit::Latest) => self.catch_up_thread(),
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
                            self.close_channel_panel();
                        }
                        Some(Hit::Discard) => current.confirming = true,
                        Some(Hit::Extras) => {
                            current.format = false;
                            self.open_commands()
                        }
                        Some(Hit::Format) => current.format = !current.format,
                        Some(Hit::Emoji) => {
                            current.format = false;
                            self.toggle_emoji()
                        }
                        Some(Hit::Style(k)) => {
                            current.format = false;
                            let draft = self.threads.drafts.entry(key.clone()).or_default();
                            draft.remember();
                            draft.key_at(laid.text, hand, k, false);
                            self.panel.stop = None;
                        }
                        Some(Hit::Tool(Control::Spoiler)) => {
                            current.format = false;
                            let draft = self.threads.drafts.entry(key.clone()).or_default();
                            draft.remember();
                            draft.mark("||");
                            self.panel.stop = None;
                        }
                        Some(Hit::Tool(Control::Gif)) => {
                            current.format = false;
                            self.open_gifs()
                        }
                        Some(Hit::Tool(Control::CodeMode)) => self.toggle_code(),
                        Some(Hit::Tool(Control::CodeOff)) => self.write_code(false),
                        Some(Hit::Tool(Control::Language)) => self.ask_language(),
                        Some(Hit::Tool(Control::Attach)) => self.code_file(),
                        Some(Hit::Tool(Control::Record)) => {
                            current.format = false;
                            self.open_recorder()
                        }
                        Some(Hit::Tool(Control::Tape(knob))) => self.press_tape(knob),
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
            // A draft that does not fit its field turns under the wheel.
            Event::Scroll(d) | Event::Aside(d)
                if laid.text.contains(x, y)
                    && self.threads.drafts.get(key).is_some_and(|draft| {
                        draft.roll(laid.text, hand, *d, matches!(e, Event::Aside(_)))
                    }) =>
            {
                return true;
            }
            Event::Scroll(_) if turned => return true,
            Event::Scroll(d) if inside => {
                current.timeline.scroll_by(*d);
                self.stop_glide()
            }
            Event::Secondary if inside => {
                if let Some((x, y)) = p.pointer {
                    self.raise_thread_menu(x, y);
                }
            }
            Event::Key(Key::Escape) if current.selected.take().is_some() => {}
            Event::Key(Key::Escape) if current.format => {
                current.format = false;
                // The keyboard goes back to the button that opened the bar.
                if let Some(Hit::Style(_) | Hit::Tool(Control::Spoiler)) = p.stop {
                    p.stop = Some(Hit::Format)
                }
            }
            Event::Key(Key::Escape) if taping => self.close_tape(),
            Event::Key(Key::Escape) => self.close_channel_panel(),
            Event::Move(..) => {
                current.hover = None;
                return false;
            }
            Event::Up | Event::Scroll(_) | Event::Aside(_) => return false,
            // Nothing of the room shows then, so what scrolls it by keys
            // scrolls the thread.
            Event::Key(k) if covered && !p.focused && key_step(*k, b.height).is_some() => {
                let step = key_step(*k, b.height).unwrap_or_default();
                current.timeline.scroll_by(step)
            }
            _ if !p.focused && !escapes => return false,
            // There is no field to write in meanwhile.
            Event::Text(_) | Event::Preedit(_) | Event::Extend(_) if taping => {}
            Event::Key(k) if taping && !matches!(k, Key::PageUp | Key::PageDown) => {}
            Event::Key(_) if !self.preedit.is_empty() => return false,
            Event::Key(Key::Up | Key::Down)
                if !current.rows.is_empty()
                    && (current.selected.is_some()
                        || matches!(e, Event::Key(Key::Up))
                            && self
                                .threads
                                .drafts
                                .get(key)
                                .is_none_or(|d| d.body.is_empty() && !d.is_code())) =>
            {
                let n = match current.selected {
                    None => current.timeline.visible().end.saturating_sub(1),
                    Some(i) if matches!(e, Event::Key(Key::Up)) => i.saturating_sub(1),
                    Some(i) => i + 1,
                };
                current.selected = (n < current.rows.len()).then_some(n);
                if n < current.rows.len() {
                    current.reveal(n, b.height)
                }
            }
            Event::Key(Key::Enter) if current.selected.is_some() => {
                let n = current.selected.unwrap();
                self.activate_thread_row(n, RowTarget::Menu)
            }
            Event::Key(Key::Menu) if current.selected.is_some() => {
                let n = current.selected.unwrap();
                self.thread_menu_key(n);
            }
            Event::Key(Key::PageDown) => current.timeline.scroll_by(page_step(b.height)),
            Event::Key(Key::PageUp) => current.timeline.scroll_by(-page_step(b.height)),
            Event::Key(Key::Enter | Key::Submit) => self.send_thread(),
            Event::Preedit(text) => {
                current.selected = None;
                self.preedit.clone_from(text)
            }
            _ => {
                let d = self.threads.drafts.entry(key.clone()).or_default();
                d.remember();
                let before = d.body.len();
                match e {
                    Event::Key(k) | Event::Extend(k) => {
                        if let Some(data) =
                            d.key_at(laid.text, hand, *k, matches!(e, Event::Extend(_)))
                        {
                            self.action = Some(Action::Copy(data))
                        }
                    }
                    Event::Text(text) => {
                        current.selected = None;
                        self.preedit.clear();
                        let value = d.taken(text);
                        if !value.is_empty() {
                            d.write(&value)
                        }
                    }
                    _ => {}
                }
                if d.body.len() != before {
                    current.error = None;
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
    /// What the thread's field makes of a key while it holds code and has
    /// the keyboard.
    fn type_thread_code(&mut self, e: &Event) -> Option<Typed> {
        let field = self.thread_field_keys() && self.panel.stop.is_none();
        if !field || !self.preedit.is_empty() || self.taping_thread() {
            return None;
        }
        let target = &self.panel.reader.as_ref()?.target;
        let draft = self.threads.drafts.get_mut(target)?;
        let code = draft.is_code();
        code.then(|| draft.type_code(e, &mut self.shell.release_tab))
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
    pub(in crate::channel_panel) fn paint_thread(&self, s: &mut Surface, panel: Rect, t: &Reader) {
        let r = self.thread_rect();
        let x = r.x;
        let end = x + r.width as i32;
        let y = r.y;
        let laid = self.thread_box(r);
        let b = self.thread_body_over(r, &laid);
        s.with_clip(panel, |s| {
            if self.geometry.w >= 1280 {
                self.surface(s, panel, PANEL);
                s.border_start(Rect::new(panel.x, y, 1, r.height), LINE);
            } else {
                s.fill(panel, PANEL);
            }
            self.paint_thread_head(s, r, t);
            if let Some(b) = self.thread_discard() {
                s.rounded(b, 10, OVER);
                let top = LineBox::centred(14, b.y, 40);
                label(s, x + 26, top, end - 20, t.discard_words(), 14, RED);
                if self.keyed(self.panel.focused && self.panel.stop == Some(Hit::Discard)) {
                    self.rail_ring(s, b, 10, 1, true)
                }
            }
            if t.rows.is_empty() {
                let words = self.panel.error.or(self.thread_loads());
                label(s, x + 16, y + 65, end - 16, words.unwrap_or(""), 14, BODY)
            }
            let front = t.front(b, &self.geometry, self.appearance.style);
            let marks = self.marks(List::Thread);
            let held = self.thread_held_row();
            s.with_clip(b, |s| {
                for n in t.timeline.visible() {
                    let lit = held == Some(n) || t.hover.is_some_and(|(m, _)| m == n);
                    self.paint_row(s, &front, n, &marks, lit)
                }
                self.paint_thread_poll_tip(s, &front);
                self.paint_thread_word(s, &front);
                self.paint_head_ring(s, &front);
                self.paint_thread_bars(s, &front, t);
                self.paint_thread_scroll_bar(s, t);
                self.paint_thread_jump(s, t)
            });
            self.paint_refusal(s, laid.frame, self.thread_told());
            self.paint_thread_box(s, &laid, t);
            self.paint_thread_stop(s, r, &laid);
        })
    }
    fn paint_thread_box(&self, s: &mut Surface, laid: &ThreadBox, t: &Reader) {
        use Control::*;
        let pointer = self.panel.pointer;
        let look = |r: Rect| {
            let hover = pointer.is_some_and(|(x, y)| r.contains(x, y));
            Look {
                site: Site::Thread,
                hover,
                pressed: hover && self.panel.pressed.is_some(),
                ..Look::default()
            }
        };
        let empty = Draft::default();
        let draft = self.thread_draft().unwrap_or(&empty);
        let focused = self.panel.focused;
        let code = self.code_box().is_some();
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
        if self.taping_thread() {
            let stop = |k| focused && self.panel.stop == Some(Hit::Tool(Tape(k)));
            let within = matches!(self.panel.stop, Some(Hit::Tool(Tape(_))));
            return self.paint_tape(s, laid.frame, focused && within, |knob, r| Look {
                focus: stop(knob),
                ..look(r)
            });
        }
        if let Some(show) = self.thread_waiting_show(laid.base()) {
            let ring = focused && self.panel.stop == Some(Hit::ShowScheduled);
            self.paint_thread_waiting(s, laid.base(), (look(show).hover, ring));
        }
        self.paint_box(s, laid.frame, Site::Thread, typing, code);
        // The look of a button that Tab may have come to.
        let tool = |c: Control, r: Rect| Look {
            focus: code && focused && self.panel.stop == Some(Hit::Tool(c)),
            square: code && laid.touch,
            ..look(r)
        };
        if let Some((picker, close)) = self.code_buttons() {
            self.paint_code_head(s, Site::Thread, |c| match (c, close) {
                (CodeOff, Some(close)) => tool(c, close),
                _ => tool(c, picker),
            })
        } else {
            let lead = Look {
                active: self.plus_open(),
                ..look(laid.lead)
            };
            self.paint_lead(s, laid.lead, lead, focused);
        }
        if self.commanding() {
            self.paint_thread_time(s, laid);
            return self.paint_arguments(s);
        }
        let go = if t.rows.is_empty() || laid.send.is_none() {
            Go::Away
        } else if pending || place.as_ref().is_some_and(|p| self.sending_later(p)) {
            Go::Sending
        } else if blocked {
            Go::Waiting
        } else {
            Go::Ready
        };
        let timed = laid.at.is_some();
        self.paint_thread_time(s, laid);
        let send = Look {
            active: self.later_menu_layout().is_some(),
            focus: timed && focused && self.panel.stop == Some(Hit::Send),
            ..look(laid.go)
        };
        self.paint_send_as(s, laid.go, send, go, timed);
        let slide = if timed {
            0
        } else {
            self.send_slide(s, Site::Thread, go != Go::Away)
        };
        for &(c, r) in &laid.slots {
            let l = tool(c, r);
            let slide = if l.square { 0 } else { slide };
            let r = Rect::new(r.x + slide, r.y, r.width, r.height);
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
                CodeMode if code => self.paint_code_on(s, r, l),
                CodeMode => self.paint_round(s, r, "code", l),
                Attach => {
                    let disabled = self.file_told().is_some();
                    self.paint_round(s, r, "plus", Look { disabled, ..l })
                }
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
                        disabled: !self.recorder_available(),
                        ..l
                    },
                ),
                _ => {}
            }
        }
        let hand = self.draft_hand(draft, self.geometry.w);
        let hint = if code {
            web!("composer.codePlaceholder")
        } else {
            web!("room.threadPlaceholder")
        };
        let typing = typing && !self.keys_over_field();
        self.paint_draft(s, laid.text, draft, hand, hint, typing);
        if t.format {
            let bar = self.thread_format(laid);
            self.paint_format_bar(s, &bar, |c| {
                let r = bar
                    .iter()
                    .find(|p| p.0 == c)
                    .map(|p| p.1)
                    .unwrap_or_default();
                let keys = self.panel.focused && self.panel.stop == Some(Hit::format(c));
                (look(r).hover, self.keyed(keys))
            });
        }
    }
}
