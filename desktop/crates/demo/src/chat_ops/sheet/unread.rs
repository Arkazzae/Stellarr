//! What a pane shows while its list is not here: that it is on its way, or
//! that it did not come and a way to ask for it again.
use super::panes::{Block, Tone, button};
use super::*;

impl Sheet {
    /// Whether the pane's own list has not been read.
    pub(super) fn missing(&self, pane: Pane) -> bool {
        match pane {
            Pane::Invites => self.invites.is_none(),
            Pane::Bans => self.bans.is_none(),
            Pane::Audit => self.audit.is_none(),
            Pane::Emoji => self.emoji.is_none(),
            Pane::Sounds => self.board.is_none(),
            Pane::Webhooks => self.hooks.is_none(),
            Pane::Bots => self.bots.list.is_none(),
            Pane::Alerts => self.muted.is_none(),
            Pane::Access => self.rules.is_none(),
            _ => false,
        }
    }
    /// Why the open pane has nothing to show, once no answer that could
    /// bring it is awaited.
    pub(super) fn failure(&self) -> Option<&'static str> {
        // These dialogs do not wait for the server's own settings.
        if matches!(
            self.scope,
            Scope::Discover | Scope::Invite | Scope::NewServer
        ) || self
            .waits()
            .any(|w| matches!(w, Wait::Load | Wait::Stale) || w == Wait::List(self.pane))
        {
            return None;
        }
        if self.context.is_none() {
            return Some(web!("session.loadFailed"));
        }
        self.missing(self.pane).then(|| match self.pane {
            Pane::Sounds => web!("soundboard.loadFailed"),
            Pane::Webhooks => web!("srv.webhooks.loadFailed"),
            Pane::Bots => web!("srv.bots.loadFailed"),
            Pane::Alerts | Pane::Access => tr!(
                "Nie udało się wczytać tych ustawień.",
                "These settings could not be loaded.",
                "Diese Einstellungen konnten nicht geladen werden."
            ),
            _ => tr!(
                "Nie udało się wczytać tej listy.",
                "This list could not be loaded.",
                "Diese Liste konnte nicht geladen werden."
            ),
        })
    }
    /// The open pane under `title` without its list, or a short dialog,
    /// which has its title already, without anything.
    pub(super) fn unread(&self, title: &str, b: &mut Vec<Block>) {
        if !title.is_empty() {
            b.push(Block::Section(title.into()));
        }
        let Some(why) = self.failure() else {
            return b.push(Block::Note(
                match self.pane {
                    Pane::Webhooks => web!("srv.webhooks.loading"),
                    Pane::Bots => web!("srv.bots.loading"),
                    _ => web!("common.loading"),
                }
                .into(),
            ));
        };
        b.push(Block::Note(why.into()));
        let again = button(web!("common.retry"), Act::Reread, Tone::Plain);
        b.push(if title.is_empty() {
            Block::Head(vec![again])
        } else {
            Block::Foot(String::new(), vec![again])
        });
    }
}
impl ChatScene {
    /// Asks again for what the pane could not show.
    pub(super) fn reread_sheet(&mut self) {
        if self.sheet.context.is_none() {
            self.reload_sheet();
        } else {
            self.request_list();
        }
    }
}

#[cfg(test)]
mod tests;
