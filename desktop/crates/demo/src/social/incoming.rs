//! A click opens the conversation. Answering stays behind the normal DM
//! encryption checks, even when the OS activates our window.
use super::*;

impl ChatScene {
    pub(crate) fn banner(&self) -> Option<(Rect, Rect, Rect)> {
        if self.social.ringing.is_empty()
            || self.social.pending
            || self.social.security.is_some()
            || self.tools.is_open()
            || self.gallery_open()
            || self.appearance.open
            || self.shell.media_open
            || self.social.open && self.social.conversation.is_some()
        {
            return None;
        }
        self.ringing_channel()?;
        let w = self.geometry.w.saturating_sub(24).min(364);
        let x = (self.geometry.w - w) as i32 / 2;
        if w < 64 {
            return None;
        }
        let half = (w - 32) / 2;
        Some((
            Rect::new(x, 12, w, 92),
            Rect::new(x + 12, 62, half, 32),
            Rect::new(x + 20 + half as i32, 62, half, 32),
        ))
    }

    pub(crate) fn draw_incoming(&self, s: &mut Surface) {
        let Some((r, open, decline)) = self.banner() else {
            return;
        };
        let edge = r.x + r.width as i32;
        s.rounded(r, 15, LINE);
        s.rounded(
            Rect::new(r.x + 1, r.y + 1, r.width - 2, r.height - 2),
            14,
            PANEL,
        );
        s.rounded(Rect::new(r.x + 16, 33, 10, 10), 5, MINT);
        label(
            s,
            r.x + 38,
            26,
            edge - 12,
            tr!(
                "Połączenie przychodzące",
                "Incoming call",
                "Eingehender Anruf"
            ),
            16,
            INK,
        );
        for (area, text, color) in [
            (open, tr!("Otwórz DM", "Open DM", "DM öffnen"), MINT),
            (decline, tr!("Odrzuć", "Decline", "Ablehnen"), RED),
        ] {
            let hover = self
                .social
                .call_pointer
                .is_some_and(|(x, y)| area.contains(x, y));
            s.rounded(area, 8, if hover { LINE } else { FIELD });
            label(
                s,
                area.x + 14,
                area.y + 6,
                area.x + area.width as i32 - 5,
                text,
                14,
                color,
            );
        }
    }

    pub(crate) fn banner_hover(&self) -> bool {
        self.social.call_pointer.is_some_and(|(x, y)| {
            self.banner()
                .is_some_and(|(_, a, b)| a.contains(x, y) || b.contains(x, y))
        })
    }
    pub(crate) fn banner_event(&mut self, event: &Event) -> bool {
        match event {
            Event::Move(x, y) => self.social.call_pointer = Some((*x, *y)),
            Event::Blur | Event::Leave => {
                self.social.call_pointer = None;
                self.social.call_press = None;
            }
            _ => {}
        }
        let hit = self.banner().and_then(|(r, open, decline)| {
            let (x, y) = self.social.call_pointer?;
            r.contains(x, y)
                .then_some((open.contains(x, y), decline.contains(x, y)))
        });
        match event {
            Event::Down if hit.is_some() => {
                let (open, decline) = hit.unwrap();
                if open || decline {
                    self.social.call_press =
                        self.ringing_channel().map(|id| (id.to_owned(), decline))
                }
                true
            }
            Event::Up if self.social.call_press.is_some() => {
                let (id, decline) = self.social.call_press.take().unwrap();
                if self.ringing_channel() == Some(&id)
                    && hit == Some((!decline, decline))
                    && self.action.is_none()
                {
                    if decline {
                        self.social.pending = true;
                        self.action = Some(Action::Social(Op::Decline(id)));
                    } else {
                        self.action = self.follow_alert(None);
                    }
                }
                true
            }
            _ => false,
        }
    }
}
