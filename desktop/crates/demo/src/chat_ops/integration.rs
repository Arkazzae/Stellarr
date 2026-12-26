use super::*;
use crate::roster::{Anchor, Answer, Posted};
use stellarr_client::chat_ops::admin::Bot;
use stellarr_client::chat_ops::integration::{Card, Integration};
use stellarr_ui::text::bidi;

/// Names a manifest's author wrote sit in a run isolated for direction, so
/// a directional character in them cannot reorder what is around them. Text
/// without one needs no isolation, and the marks would take its whole line
/// out of the app's own typeface.
pub(crate) fn isolate(text: &str) -> String {
    if text.lines().any(bidi::directional) {
        format!("\u{2068}{text}\u{2069}")
    } else {
        text.to_owned()
    }
}
pub(super) fn tag(kind: Integration) -> &'static str {
    match kind {
        Integration::Bot => "Bot",
        Integration::Webhook => "Webhook",
    }
}
/// What a bot that may read a channel's messages does there, said where it is
/// called and on its card.
pub(crate) fn reads_history() -> &'static str {
    tr!(
        "Czyta ostatnie wiadomości, gdy go zawołasz",
        "Reads recent messages here when called",
        "Liest hier die letzten Nachrichten, wenn Sie ihn rufen"
    )
}
/// Who wrote a message, as their card is opened from it.
struct Writer {
    message: String,
    id: String,
    name: String,
    kind: Option<Integration>,
}
impl Writer {
    fn of(row: &Row) -> Option<Self> {
        let meta = row.remote.as_ref()?;
        let from = row.wire().and_then(|m| m.integration.as_ref());
        Some(Self {
            message: meta.id.clone(),
            id: meta.author_id.clone(),
            name: meta.name.clone(),
            kind: from.map(|i| i.kind),
        })
    }
}
impl Row {
    pub(crate) fn tag(&self) -> Option<&'static str> {
        if self.private().is_some_and(|private| private.bot) {
            return Some(tag(Integration::Bot));
        }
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
        let Some(who) = Writer::of(&self.channel_front().messages[i]) else {
            return false;
        };
        let message = who.message.clone();
        self.show_writer(who, Anchor::Post { message, face })
    }
    /// The same of the open thread's message `n`, beside `at`.
    pub(crate) fn open_thread_author(&mut self, n: usize, at: Rect) -> bool {
        let who = self.panel.thread_row(n).and_then(Writer::of);
        who.is_some_and(|who| self.show_writer(who, at.into()))
    }
    fn show_writer(&mut self, who: Writer, anchor: Anchor) -> bool {
        if let Some(kind) = who.kind {
            let posted = Posted {
                kind,
                name: who.name,
                answer: Answer::Waiting,
            };
            let ask = Op::Integration(who.message);
            self.ask_integration(who.id, posted, anchor, ask);
            return true;
        }
        let Some(index) = self.shell.members.iter().position(|m| m.id == who.id) else {
            return false;
        };
        self.show_profile(index, anchor);
        true
    }
    /// The card of a bot whose command is chosen, beside its name there.
    pub(crate) fn open_command_bot(&mut self, bot: &Bot) {
        self.open_bot(bot.author_id.clone(), bot.name.clone(), Anchor::Command);
    }
    /// The card of the bot that writes as `author`.
    pub(crate) fn open_bot(&mut self, author: String, name: String, anchor: Anchor) {
        let posted = Posted {
            kind: Integration::Bot,
            name,
            answer: Answer::Waiting,
        };
        let ask = Op::BotCard(author.clone());
        self.ask_integration(author, posted, anchor, ask);
    }
    /// Shows what is known of an integration and asks the server for the
    /// rest of its card.
    fn ask_integration(&mut self, author: String, posted: Posted, anchor: Anchor, ask: Op) {
        self.show_posted(author, posted, anchor);
        if self.action.is_none() {
            self.action = Some(Action::Chat(self.active, ask));
        } else {
            self.integration_refused();
        }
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
