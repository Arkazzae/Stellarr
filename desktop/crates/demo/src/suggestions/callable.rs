//! Which bots answer in the open channel. The list is read when the channel
//! opens, as on the web, and again when the hub says that it changed: a
//! message has to know whether its `@name` calls a bot before anyone types.
use super::*;
use stellarr_client::chat_ops::admin::{Callable, Offer};

impl ChatScene {
    /// The number of the channel's list that `reads` is to bring, while
    /// nobody has asked for the open channel's yet.
    pub(crate) fn wanted_offer(&self) -> Option<u64> {
        let p = &self.suggestions;
        let known = p.request.is_some_and(|(room, _)| room == self.active);
        let opening = matches!(self.action, Some(Action::Select(_)));
        let wanted = self.live.is_some() && !self.no_text() && !known && !opening;
        wanted.then(|| p.generation.wrapping_add(1))
    }
    /// The open channel's list is asked for, under the number returned. What
    /// another channel's bots offer goes at once.
    pub(crate) fn next_offer(&mut self) -> u64 {
        let p = &mut self.suggestions;
        let elsewhere = p.request.is_none_or(|(room, _)| room != self.active);
        p.generation = p.generation.wrapping_add(1);
        let token = p.generation;
        p.request = Some((self.active, token));
        if elsewhere {
            p.bots.clear();
            self.know_bots(vec![]);
        }
        token
    }
    /// What the bots of the open channel offer. Nothing is an answer that did
    /// not come: no command stands then, and the bots known stay.
    pub(crate) fn receive_offer(&mut self, token: u64, offer: Option<Offer>) {
        if self.suggestions.request != Some((self.active, token)) {
            return;
        }
        let commands = match offer {
            Some(offer) => {
                self.know_bots(offer.bots);
                offer.commands
            }
            None => vec![],
        };
        self.receive_commands(token, commands);
    }
    /// What the bar over the field says while the message answered is one of
    /// a bot's that the answer calls. A message for later calls nobody.
    pub(crate) fn reply_calls(&self) -> Option<&'static str> {
        let Mode::Reply(id, _) = self.room().mode.as_ref()?;
        let mut rows = self.room().messages.iter().rev().filter_map(Row::wire);
        let bot = self.callable.of(&rows.find(|m| m.id == *id)?.author.id)?;
        let calls = bot.mentions && bot.online && self.channel_later_at().is_none();
        calls.then(|| {
            tr!(
                "Odpowiedź zawoła bota",
                "Your reply calls the bot",
                "Ihre Antwort ruft den Bot"
            )
        })
    }
    /// The bots that answer here are `bots`: the messages that name them are
    /// read again, and the list of names over the field.
    fn know_bots(&mut self, bots: Vec<Callable>) {
        let bots = inline::Bots(bots);
        if self.callable == bots {
            return;
        }
        self.callable = bots;
        self.read_words_again(Some(self.active), |row| row.body.contains('@'));
        self.look_for_people();
        self.refresh();
    }
}
