//! A private conversation with a bot. The other end is a program: nobody to
//! befriend or to call, nowhere to be, and never encrypted, as whoever runs
//! it reads what it is sent. Here are the words that say so, and what only
//! such a conversation has: the line that says that the bot writes.
use super::*;
use crate::chat_ops::Tools;
use crate::typing::Typing;
use stellarr_client::chat_ops::admin::commands::Called;
use stellarr_client::social::{Bot, User};

/// The bot that writes in a conversation now.
#[derive(Default)]
pub(crate) struct Writes {
    conversation: String,
    pub(crate) typing: Typing,
}

/// `.msg-tag` at its name.
pub(super) fn tag() -> &'static str {
    web!("integration.tag.bot")
}
/// What the panel beside the conversation is called: there is no profile.
pub(super) fn about() -> &'static str {
    tr!("O tym bocie", "About this bot", "Über diesen Bot")
}
/// What the conversation says of itself, once, at its top.
pub(super) fn intro(bot: &Bot) -> String {
    let operator = crate::chat_ops::isolate(&bot.operator.name);
    tr_fmt!(
        "Bez szyfrowania od końca do końca. To, co tu piszesz, trafia do operatora bota: {operator}.",
        "Not end-to-end encrypted. What you write here goes to {operator}, who runs this bot.",
        "Nicht Ende-zu-Ende-verschlüsselt. Was Sie hier schreiben, geht an den Betreiber des Bots: {operator}."
    )
}

impl Panel {
    /// The conversation with the bot that writes as `u`, if it is one's.
    pub(super) fn bot_of(&self, u: &User) -> Option<&Conversation> {
        let mut all = self.list.conversations.iter();
        all.find(|c| c.peer.id == u.id && c.bot().is_some())
    }
    /// What stands for the other end of `c` beside its name: how reachable a
    /// person is, or that it is a bot.
    pub(super) fn state_of(&self, c: &Conversation) -> &'static str {
        if c.bot().is_some() {
            return tag();
        }
        friends::presence(self.user(&c.peer.id).unwrap_or(&c.peer))
    }
    /// The bot the open conversation is with.
    pub(super) fn bot(&self) -> Option<&Bot> {
        self.current()?.bot()
    }
    /// The page of whoever runs that bot, as given and as it opens.
    pub(super) fn operator_page(&self) -> Option<(String, String)> {
        let url = self.bot()?.operator.url.clone()?;
        let link = stellarr_client::chat_ops::safe_link(&url)?;
        Some((url, link))
    }
    /// Whether the bot of the open conversation wrote `message`.
    pub(super) fn by_bot(&self, message: &Message) -> bool {
        let peer = self.current().filter(|c| c.bot().is_some());
        peer.is_some_and(|c| c.peer.id == message.author.id)
    }
    /// The bot at the other end of `conversation`.
    pub(crate) fn called_in(&self, conversation: &str) -> Option<Called> {
        let mut all = self.list.conversations.iter();
        let c = all.find(|c| c.id == conversation && c.bot().is_some())?;
        Some(Called {
            name: c.peer.display_name.clone(),
            author_id: c.peer.id.clone(),
        })
    }
    /// The line under the messages while the bot writes in the open
    /// conversation.
    pub(crate) fn writes(&self) -> Option<&Typing> {
        let (id, _) = self.conversation.as_ref()?;
        let here = self.writes.conversation == *id && self.bot().is_some();
        Some(&self.writes.typing).filter(|typing| here && typing.height() > 0)
    }
}

impl ChatScene {
    /// Somebody writes in a private conversation until then, as the hub says
    /// it. Only a bot is said to. True when that shows.
    pub fn on_private_typing(
        &mut self,
        conversation: &str,
        id: String,
        name: String,
        until: u64,
    ) -> bool {
        let p = &mut self.social;
        let open = p.current().is_some_and(|c| c.id == conversation);
        if !open
            || p.called_in(conversation)
                .is_none_or(|bot| bot.author_id != id)
        {
            return false;
        }
        if p.writes.conversation != conversation {
            p.writes = Writes {
                conversation: conversation.into(),
                ..Writes::default()
            };
        }
        let changed = p.writes.typing.hear(id, name, until);
        if changed {
            self.follow_talk();
        }
        changed && self.social.open
    }
    /// Opens the conversation with the bot that writes as `author`, as its
    /// card offers it.
    pub(crate) fn write_to_bot(&mut self, author: String) {
        let p = &mut self.social;
        if p.open {
            let there = p.current().is_some_and(|c| c.peer.id == author);
            if there || p.pending || self.action.is_some() {
                return;
            }
            p.confirm = None;
            p.notice = "";
            p.pending = true;
            p.hover = None;
        } else {
            self.tools = Tools::default();
            self.activate(Control::Social);
        }
        self.action = Some(Action::Social(Op::Open(author)));
    }
}

#[cfg(test)]
mod tests;
