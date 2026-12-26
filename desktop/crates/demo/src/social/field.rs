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
use super::*;
use crate::chat_ops::agenda::{picker, when};
use crate::code::head::{self, Space};
use crate::composer::{self, Fit, Go, Look, Site};
use stellarr_client::chat_ops::agenda::clock::{self, Timestamp};

/// The space under the field, from its frame to the window's edge.
pub(super) const FOOT: i32 = 12;

pub(super) struct Row {
    pub frame: Rect,
    pub lead: Rect,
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
    pub(crate) fn dm_composing(&self) -> bool {
        let p = &self.social;
        p.conversation.is_some()
            && self.talk_shown()
            && p.security.is_none()
            && !p.code()
            && p.editable()
    }
    /// The conversation whose field can schedule: a plain one, outside its
    /// history. An encrypted one cannot hold a message for later, and with a
    /// bot it is not offered, as on the web.
    pub(crate) fn dm_schedule_place(&self) -> Option<&str> {
        let p = &self.social;
        let c = p.current().filter(|c| c.plain() && !p.history)?;
        if c.bot().is_some() {
            return None;
        }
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
    /// What stands under the open conversation's field.
    pub(super) fn dm_told(&self) -> &str {
        let p = &self.social;
        p.field.told(p.unsent, !p.files.is_empty())
    }
    /// The row for an area starting at `x`, `width` wide, resting on the
    /// window's lower edge, or on what stands under it.
    pub(super) fn dm_row(&self, x: i32, width: u32) -> Row {
        let p = &self.social;
        let command = self.argument_height(width, self.geometry.w);
        let alone = command.is_some();
        let payload = !alone && (!p.field.body.trim().is_empty() || !p.files.is_empty());
        let touch = self.compact_composer(&self.geometry);
        let code = !alone && p.as_code();
        // Beside a call the row is the phone's, at any window width.
        let phone = touch || self.chat_open();
        let write = |c: Control| Some(Button::Write(c));
        let slots: Vec<Option<Button>> = [
            (!phone && !code).then(|| write(Control::Format)),
            (!phone || code).then(|| write(Control::CodeMode)),
            Some(Some(if code { Button::Browse } else { Button::Emoji })),
            // The microphone, which gives way to send in the phone's row.
            (!phone || !payload || code).then_some(None),
        ]
        .into_iter()
        .flatten()
        .filter(|_| !alone)
        .collect();
        let fit = Fit {
            beside: self.chat_open() && !code,
            ..self.fit()
        };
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
        let coarse = self.shell.coarse;
        let shift = match &label {
            Some(label) if inline => when::chip_width(label, coarse) + when::BESIDE_CHIP,
            _ => 0,
        };
        let narrowed = |t: Rect| {
            Rect::new(
                t.x + shift as i32,
                t.y,
                t.width.saturating_sub(grow + shift),
                t.height,
            )
        };
        let told = composer::refusal_height(self.dm_told(), width);
        let bottom = self.geometry.h as i32 - FOOT - told as i32;
        let room = (bottom - 54 - 95 - 120).max(0) as u32;
        let hand = self.dm_hand();
        let (frame, row) = if code {
            let space = Space {
                x,
                bottom,
                width,
                window: self.geometry.h,
                most: room + 54,
            };
            let send = payload.then_some(probe.send.width + grow);
            head::lay(space, (&p.field, hand), fit, slots.len(), send)
        } else {
            let words = narrowed(probe.text).width;
            let lines = self.field_lines(&p.field, &self.dm_hint(), words, hand);
            let field = hand.grown(lines, self.geometry.h, room + hand.tall(1));
            let height = command.unwrap_or_else(|| composer::box_height(field, fit));
            let frame = Rect::new(x, bottom - height as i32, width, height);
            let mut row = composer::row(frame, field, fit, true, slots.len(), payload);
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
            row.text = narrowed(row.text);
            (frame, row)
        };
        let strip = if label.is_some() && !inline {
            when::STRIP
        } else {
            0
        };
        let beside = inline.then_some(row.text.x - shift as i32);
        let chip = label.map(|label| when::chip_rects(frame, beside, &label, coarse));
        Row {
            frame,
            lead: row.lead,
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
        // The emoji grid may have them, for its search.
        let keys = self.field_has_keys() && !self.grid_has_keys();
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
        let code = self.code_box().is_some();
        self.paint_box(s, row.frame, Site::Private, within, code);
        // A box that will schedule rather than send says so at its edge.
        if self.dm_later_at().is_some() {
            self.paint_scheduled_edge(s, row.frame);
        }
        if let (Some(chip), Some(at)) = (row.chip, self.dm_later_at()) {
            self.paint_time_chip(s, chip, at, look(&Button::DropTime));
        }
        if code {
            self.paint_code_head(s, Site::Private, |c| look(&Button::Write(c)));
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
            Some(_) if !p.files_up() => Go::Waiting,
            Some(_) => Go::Ready,
        };
        let timed = row.chip.is_some();
        let send = Look {
            active: self.dm_menu().is_some(),
            ..look(&Button::Submit)
        };
        self.paint_send_as(s, row.go, send, go, timed);
        let slide = if timed {
            0
        } else {
            self.send_slide(s, Site::Private, go != Go::Away)
        };
        let square = code && self.fit().compact;
        let slide = if square { 0 } else { slide };
        let look = |b: &Button| Look { square, ..look(b) };
        for (button, r) in &row.slots {
            let r = Rect::new(r.x + slide, r.y, r.width, r.height);
            match button {
                Some(b @ Button::Write(Control::Format)) => {
                    let active = p.format;
                    self.paint_round(s, r, "textFormat", Look { active, ..look(b) })
                }
                Some(b @ Button::Write(_)) if code => self.paint_code_on(s, r, look(b)),
                Some(b @ Button::Write(_)) => self.paint_round(s, r, "code", look(b)),
                Some(b @ Button::Browse) => {
                    let disabled = self.file_told().is_some();
                    let look = Look {
                        disabled,
                        ..look(b)
                    };
                    self.paint_round(s, r, "plus", look)
                }
                Some(b) => {
                    let active = self.emoji.is_open();
                    self.paint_round(s, r, "smiley", Look { active, ..look(b) })
                }
                None => self.paint_round(
                    s,
                    r,
                    "mic",
                    Look {
                        site: Site::Private,
                        disabled: true,
                        square,
                        ..Look::default()
                    },
                ),
            }
        }
        let keys = keys && !self.keys_over_field();
        self.paint_draft(s, row.text, &p.field, self.dm_hand(), &self.dm_hint(), keys);
        let bar = self.talk_format(row);
        if !bar.is_empty() {
            self.paint_format_bar(s, &bar, |c| {
                let look = look(&Button::Write(c));
                (look.hover, look.focus)
            });
        }
    }
    /// How a private message is written in. Beside a call its lines stand
    /// close, whatever the density.
    pub(crate) fn dm_hand(&self) -> Hand {
        let compact = self.fit().compact;
        let words = Hand::message(self.appearance.theme(), compact, self.chat_open());
        if self.social.as_code() {
            return words.source(&self.social.field, compact);
        }
        words
    }
    /// The box of the message's words and how they are set in it.
    pub(crate) fn dm_words(&self) -> Option<(Rect, Hand)> {
        let area = self.social_area();
        let row = |_| self.dm_row(area.x, area.width);
        let row = self.dm_composing().then_some(()).map(row)?;
        Some((row.text, self.dm_hand()))
    }
    /// Web `dm.writeTo`, or what code asks for.
    fn dm_hint(&self) -> String {
        if self.social.as_code() {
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
