//! An invite link pressed in the app that leads to another instance. The web
//! opens it in a tab of its own; here the address page shows that address
//! over the app, and the app goes only once the person goes on from there.
use super::*;

/// An invite link to another instance, as someone wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invite {
    /// The address it leads to and the code in it.
    pub origin: String,
    pub code: String,
    pub url: String,
    /// The words that carry it.
    pub shown: String,
}

/// How the person came to the address page.
#[derive(Default)]
pub(super) struct Invited {
    /// The invite that led here, until it is read.
    pub invite: Option<Invite>,
    /// The address of the app that was open, to go back to.
    pub from: Option<String>,
    /// The language the app was in, as the page can be read in another.
    language: language::Locale,
}

impl Login {
    /// The address page of `invite`, over an app open at `from`.
    pub fn invited(w: u32, h: u32, invite: Invite, from: String) -> Self {
        let mut login = Self::new(w, h, String::new());
        login.set(Field::Origin, &invite.origin);
        // The page comes when that address has answered, so an Enter meant
        // for the app must not leave it.
        login.focus.focused = Some(Id::Cancel);
        login.invited = Invited {
            invite: Some(invite),
            from: Some(from),
            language: language::current(),
        };
        login
    }
    /// The language to go back to the app in.
    pub fn app_language(&self) -> language::Locale {
        self.invited.language
    }
    /// Whether an app open behind the page goes once the page connects.
    pub fn leaves_app(&self) -> bool {
        self.invited.from.is_some()
    }
    /// The invite's link, when the session kept for its address opened the
    /// app there before the page could show where the invite leads.
    pub fn unread_invite(&mut self) -> Option<String> {
        self.take_invite().map(|invite| invite.url)
    }
    /// The invite, unless another address was typed over its own.
    fn take_invite(&mut self) -> Option<Invite> {
        let invite = self.invited.invite.take()?;
        (invite.origin == self.origin).then_some(invite)
    }
    /// Asks where the invite leads, once its instance has answered.
    pub(super) fn read_link(&mut self) -> Option<LoginAction> {
        let invite = self.take_invite()?;
        self.set(Field::Invite, &invite.code);
        self.read_invite()
    }
    /// Back to the app that was open before the link.
    pub(super) fn way_back(&self) -> Option<LoginAction> {
        let from = self.invited.from.clone()?;
        (self.page == Page::Instance).then_some(LoginAction::Back(from))
    }
}
