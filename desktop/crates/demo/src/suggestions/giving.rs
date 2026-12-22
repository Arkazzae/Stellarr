//! Giving a bot its command, as the web's composer does: the command stays
//! in the field until the server has taken it, a refusal is said under the
//! field, and one that ended without an answer comes back to be sent again.
use super::commands::Base;
use super::registry::{Entry, What};
use super::*;
use crate::chat_ops::given::Order;
use stellarr_client::chat_ops::{
    ResultView,
    admin::{
        Panel,
        commands::{Limit, Refusal},
    },
};

/// A command on its way, which the server has not taken yet.
pub(super) struct Out {
    tag: u64,
    order: Order,
    /// The draft it leaves behind.
    base: Base,
    /// The draft over it meanwhile.
    seen: String,
}

/// Why the server did not take `command`.
fn refused(why: &Refusal, command: &BotCommand) -> String {
    match why {
        Refusal::Unavailable => web!("composer.command.bot.refused.unavailable").into(),
        // Without the seconds nothing is known but that there is a wait.
        Refusal::Wait(_, None) => web!("composer.command.bot.refused.waitSoon").into(),
        Refusal::Wait(limit, Some(seconds)) => match limit {
            None => tr_fmt!(
                "Odczekaj {seconds} s i spróbuj jeszcze raz.",
                "Wait {seconds} s and try again.",
                "Warten Sie {seconds} s und versuchen Sie es noch einmal."
            ),
            Some(Limit::SlowMode) => tr_fmt!(
                "Na tym kanale działa tryb powolny. Spróbuj za {seconds} s.",
                "Slow mode is on in this channel. Try again in {seconds} s.",
                "In diesem Kanal gilt der langsame Modus. Versuchen Sie es in {seconds} s noch einmal."
            ),
            Some(Limit::Pending) => tr_fmt!(
                "Ten bot wciąż pracuje nad innymi komendami. Spróbuj za {seconds} s.",
                "This bot is still working on other commands. Try again in {seconds} s.",
                "Dieser Bot bearbeitet noch andere Befehle. Versuchen Sie es in {seconds} s noch einmal."
            ),
            Some(Limit::Rate) => tr_fmt!(
                "Za dużo komend naraz. Spróbuj za {seconds} s.",
                "Too many commands at once. Try again in {seconds} s.",
                "Zu viele Befehle auf einmal. Versuchen Sie es in {seconds} s noch einmal."
            ),
            Some(Limit::Saturated) => tr_fmt!(
                "Ten bot jest zajęty poleceniami z wielu serwerów. Spróbuj za {seconds} s.",
                "This bot is busy with commands from many servers. Try again in {seconds} s.",
                "Dieser Bot ist mit Befehlen von vielen Servern ausgelastet. Versuchen Sie es in {seconds} s noch einmal."
            ),
        },
        Refusal::Values(_) => match why.option(&command.options) {
            None => web!("composer.command.bot.refused.values").into(),
            Some(n) => {
                let option = &command.options[n].name;
                tr_fmt!(
                    "Bot nie przyjął wartości pola {option}. Sprawdź ją i wyślij jeszcze raz.",
                    "The bot did not accept the value of {option}. Check it and send again.",
                    "Der Bot hat den Wert von {option} nicht angenommen. Prüfen Sie ihn und senden Sie erneut."
                )
            }
        },
        Refusal::Reused => web!("composer.command.bot.refused.reused").into(),
        Refusal::Gone => web!("composer.command.bot.refused.gone").into(),
        Refusal::Failed => web!("composer.command.bot.refused.failed").into(),
    }
}

impl ChatScene {
    /// Sends `command` with what it was given. It stays where it is until
    /// the answer, and nothing is sent beside it.
    pub(super) fn give_command(&mut self, command: &Arc<BotCommand>, given: &[String], base: Base) {
        if self.suggestions.out.is_some() {
            return;
        }
        let order = Order {
            room: self.active,
            command: command.clone(),
            values: given.to_vec(),
        };
        let request = match command.invoke(given, stellarr_client::new_message_id()) {
            Ok(request) => request,
            Err(why) => return self.refuse(self.active, language::worker_message(why)),
        };
        self.refuse(self.active, "");
        let tag = self.next_tag();
        let op = Op::Tagged(tag, Box::new(Op::Admin(request)));
        self.action = Some(Action::Chat(self.active, op));
        self.suggestions.out = Some(Out {
            tag,
            order,
            base,
            seen: self.room().draft.body.clone(),
        });
    }
    /// What the server says to the command on its way; an answer under
    /// another number is handed back.
    pub(crate) fn command_answer(&mut self, tag: u64, view: ResultView) -> Option<ResultView> {
        let Some(out) = self.suggestions.out.take_if(|out| out.tag == tag) else {
            return Some(view);
        };
        let Out {
            order, base, seen, ..
        } = out;
        let here = order.room == self.active;
        match view {
            // The draft is what the command found, as after any other.
            ResultView::Admin(Panel::Interaction(taken)) => {
                if here && !self.panel.reading() {
                    self.suggestions.active = None;
                    self.write_draft(&base);
                } else if let Some(room) = self.rooms.get_mut(order.room)
                    && room.draft.body == seen
                {
                    room.draft = base.draft();
                }
                self.command_taken(taken, order);
            }
            view => {
                let why = match view {
                    ResultView::Admin(Panel::Refused(why)) => why,
                    _ => Refusal::Failed,
                };
                if !here {
                    return None;
                }
                self.refuse(order.room, &refused(&why, &order.command));
                if let Some(n) = why.option(&order.command.options)
                    && self.commanding()
                {
                    self.go_to(n);
                }
            }
        }
        None
    }
    /// Puts a command that ended without an answer back in the channel's
    /// field as it was typed, once the bots' list is there to find it in.
    pub(crate) fn put_command_back(&mut self) {
        if self.panel.reading() || self.no_text() || self.live.is_none() {
            return;
        }
        let Some((id, order)) = self.given.returning(self.active) else {
            return;
        };
        let p = &self.suggestions;
        if p.request.is_none_or(|(room, _)| room != self.active) {
            return self.ask_for_bots(true);
        }
        let (id, order) = (id.to_owned(), order.clone());
        let same = |command: &&Arc<BotCommand>| {
            command.installation_id == order.command.installation_id
                && command.name == order.command.name
        };
        let found = p.bots.iter().find(same).cloned();
        // An empty list may still be on its way.
        if p.bots.is_empty() {
            return;
        }
        self.given.returned(&id);
        let code = self.room().draft.is_code();
        let Some(command) = found.filter(|_| !code) else {
            return;
        };
        // An option goes by its name, whatever the bot offers beside it now.
        let old = &order.command.options;
        let value = |name: &str| {
            let at = old.iter().position(|option| option.name == name)?;
            order.values.get(at).cloned()
        };
        let values: Vec<_> = (command.options.iter())
            .map(|option| value(&option.name).unwrap_or_default())
            .collect();
        let entry = Entry::of(&What::Bot(command));
        if entry.args.is_empty() {
            let text = format!("/{}", entry.name);
            let caret = text.len();
            self.write_draft(&Base { text, caret });
            self.enter_keys();
            // Enter takes it from the list, as if it had been typed.
            return self.follow_commands();
        }
        let base = Base::of(&self.room().draft);
        self.begin_with(entry, base, &values);
    }
}
