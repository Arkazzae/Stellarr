use super::*;
use crate::roster::{Anchor, Answer, Posted};
use stellarr_client::chat_ops::integration::{Card, Integration};

pub(super) fn tag(kind: Integration) -> &'static str {
    match kind {
        Integration::Bot => "Bot",
        Integration::Webhook => "Webhook",
    }
}
impl Row {
    pub(crate) fn tag(&self) -> Option<&'static str> {
        self.wire()?.integration.as_ref().map(|i| tag(i.kind))
    }
}
impl ChatScene {
    /// The author name or face under the pointer in row `i`.
    pub(crate) fn author_target(&self, i: usize) -> Option<Rect> {
        let (x, y) = self.pointer?;
        let places = self.author_places(i)?;
        places.into_iter().find(|r| r.contains(x, y))
    }
    /// The author's face and name over the channel's row `i`, where they
    /// open a card.
    pub(crate) fn author_places(&self, i: usize) -> Option<[Rect; 2]> {
        self.channel_front().author(i)
    }
    pub(crate) fn author_card(&mut self, i: usize) -> bool {
        let (Some(target), Some([face, _])) = (self.author_target(i), self.author_places(i)) else {
            return false;
        };
        self.open_author(i, target == face)
    }
    /// The card of the author of row `i`, beside their face or their name.
    pub(crate) fn open_author(&mut self, i: usize, face: bool) -> bool {
        let row = &self.channel_front().messages[i];
        let Some(meta) = &row.remote else {
            return false;
        };
        let anchor = Anchor::Post {
            message: meta.id.clone(),
            face,
        };
        if let Some(from) = row.wire().and_then(|m| m.integration.as_ref()) {
            let posted = Posted {
                kind: from.kind,
                name: meta.name.clone(),
                answer: Answer::Waiting,
            };
            let ask = Action::Chat(self.active, Op::Integration(meta.id.clone()));
            let author = meta.author_id.clone();
            self.show_posted(author, posted, anchor);
            if self.action.is_none() {
                self.action = Some(ask);
            } else {
                self.integration_refused();
            }
            return true;
        }
        let Some(index) = self
            .shell
            .members
            .iter()
            .position(|m| m.id == meta.author_id)
        else {
            return false;
        };
        self.show_profile(index, anchor);
        true
    }
    /// The server's answer about the integration whose card is open. One
    /// about another, asked for before, is dropped.
    pub(super) fn integration_answer(&mut self, details: Box<Card>) {
        if let Some(card) = &mut self.shell.card
            && card.about() == details.id
            && let Some(posted) = &mut card.posted
            && posted.kind == details.kind
        {
            posted.answer = Answer::Here(details);
        }
    }
    /// Says on a card still waiting that its answer will not come.
    pub(super) fn integration_refused(&mut self) -> bool {
        let posted = self.shell.card.as_mut().and_then(|c| c.posted.as_mut());
        let waiting = posted.filter(|p| matches!(p.answer, Answer::Waiting));
        waiting.map(|p| p.answer = Answer::Refused).is_some()
    }
    /// `.mp-banner` under a banner of someone's own: their hue from light to
    /// dark at 160 degrees, `w` by `h`.
    pub(crate) fn banner_ground(id: &str, w: u32, h: u32) -> Vec<u8> {
        let hue = view::hue(id);
        let (across, down) = (160f32.to_radians().sin(), -160f32.to_radians().cos());
        let length = w as f32 * across + h as f32 * down;
        // A gradient of so few colours needs each of them only once.
        const STEPS: usize = 256;
        let colors: Vec<Color> = (0..STEPS)
            .map(|i| {
                let t = i as f32 / (STEPS - 1) as f32;
                activities::oklch(0.55 - 0.17 * t, 0.16 - 0.06 * t, hue)
            })
            .collect();
        let mut rgba = Vec::with_capacity((4 * w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                let dx = x as f32 + 0.5 - w as f32 / 2.;
                let dy = y as f32 + 0.5 - h as f32 / 2.;
                let t = (dx * across + dy * down) / length + 0.5;
                let c = colors[(t.clamp(0., 1.) * (STEPS - 1) as f32).round() as usize];
                rgba.extend([c.r, c.g, c.b, 255]);
            }
        }
        rgba
    }
}
