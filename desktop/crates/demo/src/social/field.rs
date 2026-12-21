//! The message row of a direct conversation, laid out and painted like the
//! channel composer: the plus picks files, emoji and scheduling sit on the
//! right with a microphone that stays disabled, as on web, and send appears
//! once there is text or a file to send. Touch drops the idle microphone to
//! keep the clock, which has no other entry point here.
//!
//! A time chosen for the draft shows as the web's chip, in the row where the
//! field has room for it and over the box where it does not; the box takes
//! the accent edge and the send button says **Zaplanuj**.
use super::*;
use crate::chat_ops::agenda::picker;
use crate::composer::{self, Look, ROW};
use stellarr_client::chat_ops::agenda::clock::{self, Timestamp};

pub(super) struct Row {
    pub frame: Rect,
    pub lead: Rect,
    pub text: Rect,
    /// `None` is the microphone: shown, never active.
    pub slots: Vec<(Option<Button>, Rect)>,
    pub send: Option<Rect>,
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
/// The chip: 10 px, the clock, 6 px, the label, 6 px and the 22 px ×, 4 px.
fn chip_width(label: &str) -> u32 {
    10 + 14 + 6 + width(label, 13) + 6 + 22 + 4
}
/// **Zaplanuj** on the send button: the clock and the word, 12 px either side.
fn later_width() -> u32 {
    12 + 15 + 6 + width(web!("composer.schedule.send"), 13) + 12
}

impl ChatScene {
    /// The conversation composer, as opposed to the recovery code, the
    /// username field or a security step.
    pub(super) fn dm_composing(&self) -> bool {
        let p = &self.social;
        p.conversation.is_some()
            && p.security.is_none()
            && !p.extra.open()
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
        let payload = !p.field.body.trim().is_empty() || !p.files.is_empty();
        let touch = self.compact_composer(&self.geometry);
        let plain = p.current().is_some_and(Conversation::plain);
        let slots: Vec<Option<Button>> = [
            Some(Some(Button::Emoji)),
            plain.then_some(Some(Button::Queue)),
            (!touch).then_some(None),
        ]
        .into_iter()
        .flatten()
        .collect();
        let probe = composer::row(
            Rect::new(x, 0, width, 54),
            1,
            touch,
            true,
            slots.len(),
            payload,
        );
        // A time for the draft takes room from the words: the chip where
        // the row has room for it, and the wider send button.
        let later = self.dm_later_at();
        let grow = match later {
            Some(_) if payload => later_width().saturating_sub(probe.send.width),
            _ => 0,
        };
        let label = later.map(|at| picker::when_label(at, Timestamp::now(), &clock::zone()));
        let inline = width >= super::later::ROOM_FOR_TIME;
        let chip_w = label.as_deref().map_or(0, chip_width);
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
        let bottom = self.geometry.h.saturating_sub(self.voice_inset()) as i32 - 16;
        let room = (bottom - 54 - 95 - 120).max(0) as u32;
        let text = narrowed(probe.text).width;
        let count = if p.field.body.is_empty() && text > 0 && text < 220 {
            wrap(&self.dm_hint(), 15, text).take(2).count().max(1)
        } else {
            self.shell.wrapped.count(&p.field, narrowed(probe.text))
        };
        let rows = (count as u32)
            .min(composer::max_rows(self.geometry.h))
            .min(room / ROW + 1)
            .max(1);
        let height = composer::box_height(rows, touch);
        let frame = Rect::new(x, bottom - height as i32, width, height);
        let mut row = composer::row(frame, rows, touch, true, slots.len(), payload);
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
            super::later::STRIP
        } else {
            0
        };
        let chip = label.map(|_| {
            let chip = if inline {
                Rect::new(
                    words.x,
                    frame.y + (frame.height as i32 - 28) / 2,
                    chip_w,
                    28,
                )
            } else {
                Rect::new(frame.x, frame.y - strip, chip_w, 28)
            };
            let remove = Rect::new(chip.x + chip.width as i32 - 26, chip.y + 3, 22, 22);
            (chip, remove)
        });
        Row {
            frame,
            lead: row.lead,
            text: row.text,
            slots: slots.into_iter().zip(row.actions).collect(),
            send: payload.then_some(row.send),
            chip,
            strip,
        }
    }
    pub(super) fn paint_dm_row(&self, s: &mut Surface, row: &Row) {
        let p = &self.social;
        let look = |b: &Button| Look {
            hover: p.hover.as_ref() == Some(b),
            focus: p.home.focus.as_ref() == Some(b),
            ..Look::default()
        };
        let within = p
            .home
            .focus
            .as_ref()
            .is_none_or(|b| matches!(b, Button::Input | Button::Submit));
        let bar = Button::ShowScheduled;
        self.paint_dm_waiting(s, row.base(), look(&bar).hover, look(&bar).focus);
        self.paint_box(s, row.frame, within);
        // A box that will schedule rather than send says so at its edge.
        if row.chip.is_some() {
            let f = row.frame;
            s.border(
                Rect::new(f.x - 3, f.y - 3, f.width + 6, f.height + 6),
                19,
                3,
                SOFT,
            );
            s.border(f, 16, 1, BRAND);
        }
        if let Some((chip, remove)) = row.chip {
            self.paint_dm_chip(s, chip, remove, look(&Button::DropTime));
        }
        self.paint_lead(s, row.lead, look(&Button::Browse), within);
        for (button, r) in &row.slots {
            match button {
                Some(Button::Emoji) => self.paint_round(s, *r, "smiley", look(&Button::Emoji)),
                Some(b) => self.paint_round(s, *r, "clock", look(b)),
                None => self.paint_round(
                    s,
                    *r,
                    "mic",
                    Look {
                        disabled: true,
                        ..Look::default()
                    },
                ),
            }
        }
        if let (Some(r), Some(_)) = (row.send, row.chip) {
            self.paint_dm_later_send(s, r, look(&Button::Submit), p.pending || p.transferring);
        } else if let Some(r) = row.send {
            self.paint_send(
                s,
                r,
                "send",
                look(&Button::Submit),
                p.pending || p.transferring,
            );
        }
        if p.field.body.is_empty() && self.preedit.is_empty() {
            let t = row.text;
            s.with_clip(t, |s| {
                for (i, line) in wrap(&self.dm_hint(), 15, t.width).take(2).enumerate() {
                    draw(s, t.x, t.y + 1 + ROW as i32 * i as i32, line, 15, DIM)
                }
            });
        }
        self.paint_draft(s, row.text, &p.field, "", true, None);
    }
    /// The draft's time, with the × that drops it; red once the time has
    /// passed or lies too far, until it is changed.
    fn paint_dm_chip(&self, s: &mut Surface, chip: Rect, remove: Rect, look: Look) {
        let Some(at) = self.dm_later_at() else { return };
        let now = Timestamp::now();
        let (bg, ink) = if clock::problem(at, now).is_some() {
            (self.role_tint(12, 40), RED)
        } else {
            (SOFT, LILAC)
        };
        s.rounded(chip, 6, bg);
        stellarr_ui::icons::draw(s, "clock", chip.x + 10, chip.y + 7, 14, ink);
        let words = picker::when_label(at, now, &clock::zone());
        draw(s, chip.x + 30, chip.y + 5, &words, 13, ink);
        if look.hover || look.focus {
            s.rounded(remove, 6, Color::rgba(ink.r, ink.g, ink.b, 36));
        }
        if look.focus {
            s.border(
                Rect::new(
                    remove.x - 2,
                    remove.y - 2,
                    remove.width + 4,
                    remove.height + 4,
                ),
                8,
                2,
                LILAC,
            );
        }
        stellarr_ui::icons::draw(s, "x", remove.x + 4, remove.y + 4, 14, ink);
    }
    /// The send button while the draft has a time: the clock and
    /// **Zaplanuj**, as the web's `.later`.
    fn paint_dm_later_send(&self, s: &mut Surface, r: Rect, look: Look, busy: bool) {
        s.rounded(r, 8, BRAND);
        let y = r.y + (r.height as i32 - 15) / 2;
        stellarr_ui::icons::draw(s, "clock", r.x + 12, y, 15, ON_BRAND);
        let words = web!("composer.schedule.send");
        draw(
            s,
            r.x + 33,
            r.y + (r.height as i32 - 18) / 2,
            words,
            13,
            ON_BRAND,
        );
        if busy {
            s.rounded(r, 8, self.role_tint(2, 115))
        }
        if look.focus {
            s.border(
                Rect::new(r.x - 2, r.y - 2, r.width + 4, r.height + 4),
                10,
                2,
                LILAC,
            );
        }
    }
    /// Web `dm.writeTo`.
    fn dm_hint(&self) -> String {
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
                Some(_) => "queue",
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
