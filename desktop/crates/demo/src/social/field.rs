//! The message row of a direct conversation, laid out and painted like the
//! channel composer: the plus picks files, emoji and scheduling sit on the
//! right with a microphone that stays disabled, as on web, and send appears
//! once there is text or a file to send. Touch drops the idle microphone to
//! keep the clock, which has no other entry point here.
use super::*;
use crate::composer::{self, Look, ROW};

pub(super) struct Row {
    pub frame: Rect,
    pub lead: Rect,
    pub text: Rect,
    /// `None` is the microphone: shown, never active.
    pub slots: Vec<(Option<Button>, Rect)>,
    pub send: Option<Rect>,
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
        let bottom = self.geometry.h.saturating_sub(self.voice_inset()) as i32 - 16;
        let room = (bottom - 54 - 95 - 120).max(0) as u32;
        let text = probe.text.width;
        let count = if p.field.body.is_empty() && text > 0 && text < 220 {
            wrap(&self.dm_hint(), 15, text).take(2).count().max(1)
        } else {
            self.shell.wrapped.count(&p.field, probe.text)
        };
        let rows = (count as u32)
            .min(composer::max_rows(self.geometry.h))
            .min(room / ROW + 1)
            .max(1);
        let height = composer::box_height(rows, touch);
        let frame = Rect::new(x, bottom - height as i32, width, height);
        let row = composer::row(frame, rows, touch, true, slots.len(), payload);
        Row {
            frame,
            lead: row.lead,
            text: row.text,
            slots: slots.into_iter().zip(row.actions).collect(),
            send: payload.then_some(row.send),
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
        self.paint_dm_waiting(s, row.frame, look(&bar).hover, look(&bar).focus);
        self.paint_box(s, row.frame, within);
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
        if let Some(r) = row.send {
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
