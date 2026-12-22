//! What of the account's settings, and of the dialogs over them, takes typing:
//! where an input method puts its window, and which keys are no shortcuts.
use super::*;
use crate::settings_security as account;

impl ChatScene {
    /// The settings have the keyboard, or a dialog they opened.
    pub(crate) fn account_sheet_in_front(&self) -> bool {
        self.appearance.open && !self.tools.is_open()
    }
    /// Keeps what an input method composes in a field of the settings. True for
    /// what is the method's alone. The steps and the search of the bio's emoji
    /// keep it themselves.
    pub(super) fn account_sheet_composing(&mut self, e: &Event) -> bool {
        if self.security_step_open() || self.appearance.profile.emoji {
            return false;
        }
        // Without a place to write in, as in a password, none of it is kept.
        if matches!(e, Event::Preedit(_)) && self.account_sheet_ime().is_none() {
            self.preedit.clear();
            return true;
        }
        self.hear_composing(e)
    }
    /// Where an input method puts its window, while a field it may write in has
    /// the keyboard. As in a browser, a password is none.
    pub(crate) fn account_sheet_ime(&self) -> Option<(i32, i32)> {
        let a = &self.appearance;
        if self.security_step_open() {
            return self.security_step()?.ime_position();
        }
        if a.encryption.asks() {
            return self.encryption_ime();
        }
        if self.looks_covered() {
            let typing = a.looks.typing();
            let at = self.css_ime().or_else(|| self.bring_ime());
            return at.filter(|_| typing);
        }
        if a.profile.emoji {
            return self.bio_emoji_ime();
        }
        let l = self.settings_layout();
        let item = l.items.iter().find(|i| Some(i.target) == a.focus)?;
        match item.target {
            Target::Field(i) if a.profile.takes(i) => {
                let (r, words) = (item.rect, &a.profile.fields[i as usize]);
                let hand = self.profile_hand(i);
                Some(self.draft_foot(profile::text_rect(hand, r), words, hand))
            }
            Target::Looks(knob) => self.look_ime(knob, item.rect),
            Target::Slot(..) => self.security_form_ime(item.rect),
            _ => None,
        }
    }
    /// Whether what has the keyboard is one of the web's `input`s, text areas or
    /// `select`s, where no single key is a shortcut: least of all in a password.
    pub(crate) fn account_sheet_typing(&self) -> bool {
        let a = &self.appearance;
        if self.security_step_open() {
            return self.security_step().is_some_and(crate::Login::typing);
        }
        if a.encryption.asks() {
            return a.encryption.on_field();
        }
        if self.looks_covered() {
            return a.looks.typing();
        }
        if a.profile.emoji {
            return self.emoji.searching();
        }
        match a.focus {
            Some(Target::Field(i)) => a.profile.takes(i),
            Some(Target::Looks(knob)) => knob.typed() || knob.range().is_some(),
            Some(Target::Voice(knob)) => knob.list() || knob.range().is_some(),
            Some(Target::Slot(..)) => {
                matches!(self.sheet_focus(), Some(account::Target::Input(_)))
            }
            _ => false,
        }
    }
    /// Whether that is for a secret: a password, a code, a recovery key.
    pub(crate) fn account_sheet_secret(&self) -> bool {
        if self.security_step_open() {
            return self.security_step().is_some_and(crate::Login::on_secret);
        }
        if self.appearance.encryption.asks() {
            return self.appearance.encryption.on_field();
        }
        // A password of the page itself: the one field with no input method.
        matches!(self.appearance.focus, Some(Target::Slot(..)))
            && self.account_sheet_typing()
            && self.account_sheet_ime().is_none()
    }
    /// A dialog or a card of the Appearance pane is open over it.
    pub(super) fn looks_covered(&self) -> bool {
        self.appearance.page == Page::Appearance && self.appearance.looks.covered()
    }
}

#[cfg(test)]
mod tests;
