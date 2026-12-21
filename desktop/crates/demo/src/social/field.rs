//! The message row of a direct conversation, laid out and painted like the
//! channel composer: the plus opens the commands, formatting, code and emoji
//! sit on the right with a microphone that stays disabled, as on web, and send
//! appears once there is text or a file to send. The phone's row keeps emoji,
//! and the microphone until send takes its place.
//!
//! A time chosen for the draft shows as the web's chip, in the row where the
//! field has room for it and over the box where it does not; the box takes
//! the accent edge and the send button says **Zaplanuj**. A command being
//! told its arguments has the row to itself, between the plus and its run.
//! Code has a head in the box, and its plus stands on the right.
use super::writing::HEAD;
use super::*;
use crate::chat_ops::agenda::{picker, when};
use crate::composer::{self, Go, Look, ROW, Site};
use stellarr_client::chat_ops::agenda::clock::{self, Timestamp};

pub(super) struct Row {
    pub frame: Rect,
    pub lead: Rect,
    /// The language over the code, where the draft is code.
    pub language: Option<Rect>,
    pub text: Rect,
    /// `None` is the microphone: shown, never active.
    pub slots: Vec<(Option<Button>, Rect)>,
    pub send: Option<Rect>,
    /// Where it stands, shown or not.
    pub go: Rect,
    /// The draft's time and its ×, in the row or over the box.
    pub chip: Option<(Rect, Rect)>,
    /// How far over the box what stands on it begins: the chip's strip.
    pub strip: i32,
}
impl Row {
    /// The box as the bar over it sees it: lifted by the chip's strip.
    pub fn base(&self) -> Rect {
        let f = self.frame;
        Rect::new(f.x, f.y - self.strip, f.width, f.height)
    }
}

impl ChatScene {
    /// The conversation composer, as opposed to the recovery code, the
    /// username field or a security step.
    pub(super) fn dm_composing(&self) -> bool {
        let p = &self.social;
        p.conversation.is_some()
            && self.talk_shown()
            && p.security.is_none()
            && !p.code()
            && p.editable()
    }
    /// The conversation whose field can schedule: a plain one, outside its
    /// history. An encrypted one cannot hold a message for later.
    pub(crate) fn dm_schedule_place(&self) -> Option<&str> {
        let p = &self.social;
        let c = p.current().filter(|c| c.plain() && !p.history)?;
        self.dm_composing().then_some(c.id.as_str())
    }
    /// **Pokaż** on the bar over the field: the conversation's scheduled
    /// messages in the dialog the channels use.
    pub(super) fn show_dm_scheduled(&mut self) {
        if let Some(id) = self.dm_schedule_place().map(str::to_owned) {
            self.social.hover = None;
            self.open_conversation_scheduled(id)
        }
    }
    /// The row for an area starting at `x`, `width` wide, resting on the
    /// window's lower edge.
    pub(super) fn dm_row(&self, x: i32, width: u32) -> Row {
        let p = &self.social;
        let command = self.argument_height(width, self.geometry.w);
        let alone = command.is_some();
        let payload = !alone && (!p.field.body.trim().is_empty() || !p.files.is_empty());
        let touch = self.compact_composer(&self.geometry);
        let code = !alone && p.language().is_some();
        // Beside a call the row is the phone's, at any window width.
        let phone = touch || self.chat_open();
        let write = |c: Control| Some(Button::Write(c));
        let slots: Vec<Option<Button>> = [
            (!phone && !code).then(|| write(Control::Format)),
            (!phone || code).then(|| write(Control::CodeMode)),
            Some(Some(if code { Button::Browse } else { Button::Emoji })),
            // The microphone, which gives way to send in the phone's row.
            (!phone || !payload && !code).then_some(None),
        ]
        .into_iter()
        .flatten()
        .filter(|_| !alone)
        .collect();
        let tray = if code { HEAD } else { 0 };
        let fit = self.fit();
        let probe = composer::row(
            Rect::new(x, 0, width, 54),
            1,
            fit,
            !code,
            slots.len(),
            payload,
        );
        // A time for the draft takes room from the words: the chip where
        // the row has room for it, and the wider send button.
        let later = self.dm_later_at();
        let grow = match later {
            Some(_) if payload => when::later_width().saturating_sub(probe.send.width),
            _ => 0,
        };
        // Over code it always waits over the box.
        let inline = width >= when::ROOM_FOR_TIME && !code;
        let label = later
            .filter(|_| !(alone && inline))
            .map(|at| picker::when_label(at, Timestamp::now(), &clock::zone()));
        let chip_w = label.as_deref().map_or(0, when::chip_width);
        let shift = if inline && label.is_some() {
            chip_w + 8
        } else {
            0
        };
        let narrowed = |t: Rect| {
            Rect::new(
                t.x + shift as i32,
                t.y,
                t.width.saturating_sub(grow + shift),
                t.height,
            )
        };
        let foot = self.field_foot();
        let bottom = self.geometry.h as i32 - foot;
        let room = (bottom - 54 - 95 - 120 - tray as i32).max(0) as u32;
        let text = narrowed(probe.text).width;
        let count = if p.field.body.is_empty() && text > 0 && text < 220 {
            wrap(&self.dm_hint(), 15, text).take(2).count().max(1)
        } else {
            let text = narrowed(probe.text);
            self.shell.wrapped.count_as(&p.field, text, code)
        };
        let rows = (count as u32)
            .min(composer::max_rows(self.geometry.h))
            .min(room / ROW + 1)
            .max(1);
        let height = command.unwrap_or_else(|| composer::box_height(rows, fit) + tray);
        let frame = Rect::new(x, bottom - height as i32, width, height);
        let under = Rect::new(x, frame.y + tray as i32, width, height - tray);
        let mut row = composer::row(under, rows, fit, !code, slots.len(), payload);
        // The send button widens to the left to say it schedules.
        row.send = Rect::new(
            row.send.x - grow as i32,
            row.send.y,
            row.send.width + grow,
            row.send.height,
        );
        for r in &mut row.actions {
            r.x -= grow as i32;
        }
        let words = row.text;
        row.text = narrowed(words);
        let strip = if label.is_some() && !inline {
            when::STRIP
        } else {
            0
        };
        let chip = label.map(|label| {
            // The strip is what a box too narrow for the time has.
            let most = if inline {
                width
            } else {
                when::ROOM_FOR_TIME - 1
            };
            let at = Rect::new(x, frame.y, width.min(most), height);
            when::chip_rects(at, words.x, &label)
        });
        Row {
            frame,
            lead: row.lead,
            language: code.then(|| Rect::new(x + 10, frame.y + 6, 86, 26)),
            text: row.text,
            slots: slots.into_iter().zip(row.actions).collect(),
            send: payload.then_some(row.send),
            go: row.send,
            chip,
            strip,
        }
    }
    pub(super) fn paint_dm_row(&self, s: &mut Surface, row: &Row) {
        let p = &self.social;
        // The emoji grid searches with the keyboard while it is open.
        let keys = self.field_has_keys() && !p.extra.open();
        let look = |b: &Button| Look {
            site: Site::Private,
            pressed: p.pressed.as_ref() == Some(b),
            hover: p.hover.as_ref() == Some(b),
            focus: p.home.focus.as_ref() == Some(b),
            ..Look::default()
        };
        let within = p
            .home
            .focus
            .as_ref()
            .map_or(keys, |b| matches!(b, Button::Input | Button::Submit));
        let bar = Button::ShowScheduled;
        self.paint_dm_waiting(s, row.base(), look(&bar).hover, look(&bar).focus);
        self.paint_box(s, row.frame, Site::Private, within);
        // A box that will schedule rather than send says so at its edge.
        if self.dm_later_at().is_some() {
            when::paint_scheduled_edge(s, row.frame);
        }
        if let (Some(chip), Some(at)) = (row.chip, self.dm_later_at()) {
            self.paint_time_chip(s, chip, at, look(&Button::DropTime));
        }
        if let Some(r) = row.language {
            self.paint_code_header(s, r, row.frame.x + row.frame.width as i32 - 10);
            if look(&Button::Write(Control::Language)).focus {
                s.border(r, 7, 2, LILAC)
            }
        } else {
            let lead = Look {
                active: self.plus_open(),
                ..look(&Button::Browse)
            };
            self.paint_lead(s, row.lead, lead, within);
        }
        if self.commanding() {
            return self.paint_arguments(s);
        }
        let busy = p.pending || p.transferring;
        let go = match row.send {
            None => Go::Away,
            Some(_) if busy => Go::Sending,
            Some(_) => Go::Ready,
        };
        let slide = if row.chip.is_some() {
            0
        } else {
            self.paint_send(s, row.go, look(&Button::Submit), go);
            self.send_slide(s, Site::Private, go != Go::Away)
        };
        for (button, r) in &row.slots {
            let r = Rect::new(r.x + slide, r.y, r.width, r.height);
            match button {
                Some(b @ Button::Write(Control::Format)) => {
                    let active = p.format;
                    self.paint_round(s, r, "textFormat", Look { active, ..look(b) })
                }
                Some(b @ Button::Write(_)) if p.language().is_some() => {
                    self.paint_code_on(s, r, look(b).focus)
                }
                Some(b @ Button::Write(_)) => self.paint_round(s, r, "code", look(b)),
                Some(b @ Button::Browse) => {
                    let disabled = !matches!(self.talk_files(), Some(Ok(())));
                    let look = Look {
                        disabled,
                        ..look(b)
                    };
                    self.paint_round(s, r, "plus", look)
                }
                Some(b) => {
                    let active = p.extra.picking();
                    self.paint_round(s, r, "smiley", Look { active, ..look(b) })
                }
                None => self.paint_round(
                    s,
                    r,
                    "mic",
                    Look {
                        site: Site::Private,
                        disabled: true,
                        ..Look::default()
                    },
                ),
            }
        }
        if let (Some(r), Some(_)) = (row.send, row.chip) {
            self.paint_later_send(s, r, look(&Button::Submit), busy);
        }
        if p.field.body.is_empty() && self.preedit.is_empty() {
            let t = row.text;
            s.with_clip(t, |s| {
                for (i, line) in wrap(&self.dm_hint(), 15, t.width).take(2).enumerate() {
                    draw(s, t.x, t.y + 1 + ROW as i32 * i as i32, line, 15, DIM)
                }
            });
        }
        let field = Some(Control::Input);
        self.paint_draft(s, row.text, &p.field, "", keys, field);
        let bar = self.talk_format(row);
        if !bar.is_empty() {
            self.paint_format_bar(s, &bar, |c| {
                let look = look(&Button::Write(c));
                (look.hover, look.focus)
            });
        }
    }
    /// Web `dm.writeTo`, or what code asks for.
    fn dm_hint(&self) -> String {
        if self.social.language().is_some() {
            return web!("composer.codePlaceholder").to_owned();
        }
        let name = self
            .social
            .current()
            .map_or("", |c| c.peer.display_name.as_str());
        tr_fmt!(
            "Napisz do @{name}",
            "Message @{name}",
            "Nachricht an @{name}"
        )
    }
}

#[cfg(test)]
impl ChatScene {
    /// The conversation row for tests: frame, send, slot names, draft text
    /// and the lower edge of the transcript area.
    pub(crate) fn dm_probe(&self) -> (Rect, Option<Rect>, Vec<&'static str>, String, i32) {
        let a = self.social_area();
        let row = self.dm_row(a.x, a.width);
        let names = row
            .slots
            .iter()
            .map(|(b, _)| match b {
                Some(Button::Emoji) => "emoji",
                Some(Button::Write(Control::Format)) => "format",
                Some(Button::Write(_)) => "code",
                Some(_) => "plus",
                None => "mic",
            })
            .collect();
        (
            row.frame,
            row.send,
            names,
            self.social.field.body.clone(),
            a.bottom,
        )
    }
    /// Where the conversation area starts and how wide it is.
    pub(crate) fn dm_area(&self) -> (i32, u32) {
        let a = self.social_area();
        (a.x, a.width)
    }
}
