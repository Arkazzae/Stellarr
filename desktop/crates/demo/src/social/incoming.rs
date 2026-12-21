//! The receiving half of a direct call, as the web's `dm-call-banner`: the
//! caller's face and name, "calling you", then round answer and decline
//! buttons, over whatever is open. Answering joins straight away only where
//! the conversation's own checks allow a call: a plain conversation, or an
//! encrypted one already unlocked. Otherwise it opens the conversation, which
//! asks for what is missing, even when the OS activates our window.
use super::*;
use stellarr_ui::text::{Face, LineBox};

const ANSWER: Color = BRAND;
const ANSWER_HOT: Color = rgb(128, 118, 224);
const DECLINE: Color = rgb(196, 64, 76);
const DECLINE_HOT: Color = rgb(214, 82, 94);

impl ChatScene {
    /// The banner, its answer button and its decline button.
    pub(crate) fn banner(&self) -> Option<(Rect, Rect, Rect)> {
        // A private prompt or an operation under way keeps the window's attention.
        if self.social.ringing.is_empty()
            || self.social.pending
            || self.social.security.is_some()
            || self.social.open && self.social.conversation.is_some()
        {
            return None;
        }
        self.ringing_channel()?;
        let w = self.geometry.w.saturating_sub(24).min(420);
        if w < 200 {
            return None;
        }
        let x = (self.geometry.w - w) as i32 / 2;
        let side = if self.shell.coarse { 44 } else { 38 };
        let card = Rect::new(x, 16, w, 68);
        let mid = card.y + 34 - side as i32 / 2;
        let decline = Rect::new(x + w as i32 - 12 - side as i32, mid, side, side);
        let answer = Rect::new(decline.x - 11 - side as i32, mid, side, side);
        Some((card, answer, decline))
    }

    fn ringing_conversation(&self) -> Option<&Conversation> {
        let id = self.ringing_channel()?;
        self.social.list.conversations.iter().find(|c| c.id == id)
    }

    pub(crate) fn draw_incoming(&self, s: &mut Surface) {
        let Some((r, answer, decline)) = self.banner() else {
            return;
        };
        let Some(c) = self.ringing_conversation() else {
            return;
        };
        s.rounded(
            Rect::new(r.x - 2, r.y + 6, r.width + 4, r.height + 4),
            14,
            Color::rgba(0, 0, 0, 90),
        );
        s.rounded(r, 12, rgb(72, 78, 92));
        s.rounded(
            Rect::new(r.x + 1, r.y + 1, r.width - 2, r.height - 2),
            11,
            OVER,
        );
        view::avatar(self, s, r.x + 12, r.y + 14, 40, &c.peer.id, None);
        let left = r.x + 12 + 40 + 11;
        let end = answer.x - 11;
        let room = (end - left).max(0) as u32;
        // `.dm-call-copy b`: a bare `<b>` at the body's 15 px, so 700.
        let face = Face::new(15, 700);
        let name = crate::shell::ellipsize_face(&c.peer.display_name, face, room);
        // The two lines, 18.75 and 15 px tall, centred together in 68 px.
        let y = LineBox::below(15, 1875, r.y, 1712);
        view::label_face(s, left, y, end, &name, face, INK);
        let line = if c.plain() {
            web!("dm.callingYou").to_owned()
        } else {
            format!("{} · {}", web!("dm.callingYou"), web!("dm.callEncrypted"))
        };
        label(
            s,
            left,
            LineBox::below(12, 1500, r.y, 3587),
            end,
            &crate::shell::ellipsize(&line, 12, room),
            12,
            DIM,
        );
        let pointer = self.social.call_pointer;
        for (area, glyph, face, hot) in [
            (answer, "phone", ANSWER, ANSWER_HOT),
            (decline, "phoneX", DECLINE, DECLINE_HOT),
        ] {
            let over = pointer.is_some_and(|(x, y)| area.contains(x, y));
            s.rounded(area, area.width / 2, if over { hot } else { face });
            let size = 18;
            stellarr_ui::icons::draw(
                s,
                glyph,
                area.x + (area.width - size) as i32 / 2,
                area.y + (area.height - size) as i32 / 2,
                size,
                WHITE,
            );
        }
    }

    pub(crate) fn banner_hover(&self) -> bool {
        self.social.call_pointer.is_some_and(|(x, y)| {
            self.banner()
                .is_some_and(|(_, a, b)| a.contains(x, y) || b.contains(x, y))
        })
    }

    /// Answers where the conversation allows a call, else opens it.
    fn answer_call(&mut self) {
        let call = self
            .ringing_conversation()
            .filter(|c| self.social.callable(c))
            .map(|c| {
                let peer = &c.peer;
                (
                    c.id.clone(),
                    peer.display_name.clone(),
                    peer.id.clone(),
                    !c.plain(),
                )
            });
        match (call, self.voice.as_mut()) {
            (Some((id, name, peer, encrypted)), Some(v)) => {
                v.call(&id, &name, &peer, encrypted);
                self.relayout();
            }
            _ => self.action = self.follow_alert(None),
        }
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
        let hit = self.banner().and_then(|(r, answer, decline)| {
            let (x, y) = self.social.call_pointer?;
            r.contains(x, y)
                .then_some((answer.contains(x, y), decline.contains(x, y)))
        });
        match event {
            Event::Down if hit.is_some() => {
                let (answer, decline) = hit.unwrap();
                if answer || decline {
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
                        self.answer_call();
                    }
                }
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::social::{Encryption, State, User, View};
    use stellarr_client::voice::{self, Member, Roster, Update};

    #[test]
    fn incoming_call_answers_a_plain_conversation_at_once() {
        let mut scene = ChatScene::connected(
            960,
            640,
            "Klub".into(),
            "Leon".into(),
            vec!["ogólny".into()],
        );
        scene.voice = Some(voice::fixture());
        scene.social_result(View::Sync(State {
            conversations: vec![Conversation {
                id: "dm".into(),
                peer: User {
                    id: "maja".into(),
                    display_name: "Maja Nowak".into(),
                    ..Default::default()
                },
                unread: 0,
                encryption: Some(Encryption {
                    state: "off".into(),
                    requested_by_id: None,
                    enabled_at: None,
                    current_epoch_id: None,
                }),
                last_message: None,
            }],
            ..Default::default()
        }));
        scene.incoming_call(&Update::Roster(Roster {
            channel_id: "dm".into(),
            sequence: 1,
            participants: vec![Member {
                user_id: "maja".into(),
                display_name: "Maja Nowak".into(),
                muted: false,
                ..Default::default()
            }],
        }));
        let (card, answer, decline) = scene.banner().unwrap();
        // The web's banner: 420 px wide at most, centred, buttons on the right.
        assert_eq!((card.width, card.x), (420, 270));
        assert!(answer.x < decline.x && decline.x + 38 + 12 == card.x + 420);
        for e in [
            Event::Move(answer.x + 19, answer.y + 19),
            Event::Down,
            Event::Up,
        ] {
            scene.event(e, 0);
        }
        assert!(scene.take_action().is_none());
        assert_eq!(scene.voice.as_ref().unwrap().direct(), Some("dm"));
        assert!(scene.banner().is_none());
    }
}
