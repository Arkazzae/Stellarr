//! An invite link pressed in the app that leads to another instance. The web
//! opens it in a tab of its own; here the address page shows that address
//! over the app, and the app goes only once the person goes on from there.
use super::*;
use stellarr_client::Stop;

/// An invite link to another instance, as someone wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invite {
    /// The address it leads to and the code in it.
    pub origin: String,
    pub code: String,
    pub url: String,
}

/// The app that was open, while the address page lies over it. What happens to
/// it there waits for the way back, so the page and its invite stay.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Behind {
    /// None: the person went on from it, or came another way.
    #[default]
    Nothing,
    Open,
    /// Read anew from its start.
    Opening,
    /// It did not open again; its worker waits for what the person does.
    Stopped(Stop),
    /// Its session ended.
    Ended,
}

/// How the person came to the address page.
#[derive(Default)]
pub(super) struct Invited {
    /// The invite that led here, until it is read.
    pub invite: Option<Invite>,
    /// The address of the app that was open, to go back to.
    pub from: Option<String>,
    behind: Behind,
    /// The call that goes on there.
    pub call: Option<CallBehind>,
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
            behind: Behind::Open,
            call: None,
            language: language::current(),
        };
        login
    }
    /// The language to go back to the app in.
    pub fn app_language(&self) -> language::Locale {
        self.invited.language
    }
    /// Whether the app that was open waits behind the page.
    pub fn over_app(&self) -> bool {
        !matches!(self.invited.behind, Behind::Nothing | Behind::Ended)
    }
    /// The person goes on from the page, away from the app behind it. False
    /// when there is none.
    pub fn leave_app(&mut self) -> bool {
        self.app_is(Behind::Nothing)
    }
    /// The app behind the page is there again.
    pub fn app_open(&mut self) {
        self.app_is(Behind::Open);
    }
    /// The app behind the page is about to be read anew.
    pub(super) fn app_opens(&mut self) -> bool {
        self.app_is(Behind::Opening)
    }
    /// The app behind the page did not open again.
    pub(super) fn app_stopped(&mut self, stop: Stop) -> bool {
        self.app_is(Behind::Stopped(stop))
    }
    /// The session of the app behind the page ended, for `reason`. The focus
    /// stays, so a key meant for something else goes nowhere from there.
    pub(super) fn app_ended(&mut self, reason: &str) -> bool {
        let ended = self.app_is(Behind::Ended);
        if ended && !reason.is_empty() {
            self.problem = Some((None, reason.to_owned()))
        }
        ended
    }
    fn app_is(&mut self, now: Behind) -> bool {
        let over = self.over_app();
        if over {
            self.invited.behind = now
        }
        over
    }
    /// Whether the app that was open can't be gone back to as it was.
    pub(super) fn app_gone(&self) -> bool {
        matches!(self.invited.behind, Behind::Stopped(_) | Behind::Ended)
    }
    /// What shows once the person goes back to the app: None for the app
    /// itself, else what stands for it.
    pub fn in_place_of_app(&self) -> Option<Self> {
        let origin = self.invited.from.clone().unwrap_or_default();
        let waiting = || Self::waiting(self.w, self.h, origin);
        match self.invited.behind {
            Behind::Opening => Some(waiting()),
            Behind::Stopped(stop) => {
                let mut login = waiting();
                login.stopped(stop);
                Some(login)
            }
            _ => None,
        }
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
