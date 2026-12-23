//! The account screens before the app shell, after the web AuthFrame pages:
//! the instance picker, sign-in, registration, owner setup, password recovery
//! and the second step. Each page is one column composed in [pages]; the
//! same pass measures it for hit tests and paints it.
use super::*;
use crate::field_menu::{self, FieldMenu, Fields, Took};
use crate::{appearance::DeviceTheme, controls::Select, editor::Clicks};
use std::time::{Duration, Instant};
use stellarr_client::{
    Access, Enroll, Enrollment, Qr, Recovery, Someone, Stop, Way, WayKind,
    entry::{self, Facts, Plan, Preview},
    social::Secret,
    trust::Refusal,
};
use stellarr_ui::{
    animation::{ScrollCurve, ScrollDuration},
    icons,
    text::Face,
};
mod call;
pub use call::{CallAsk, CallBehind};
mod cells;
pub(crate) mod check;
pub(crate) use check::local_invite;
mod dialog;
mod instead;
mod invited;
pub use invited::Invite;
mod joining;
mod layout;
pub(crate) use pen::sticker;
mod pages;
mod pen;
mod pick;
mod steps;
#[cfg(test)]
mod tests;
mod version;
use dialog::Dialog;
use joining::Link;
use pen::{Input, Lead, Pen, Script};
pub(crate) use steps::{APP, MAIL, PASSKEY};
use steps::{Making, Prompt};

/// Whether this system can ask for a passkey. The tests draw its steps
/// everywhere.
pub(crate) const PASSKEYS: bool =
    cfg!(any(windows, target_os = "linux", target_os = "macos", test));
/// How long until a link to a new password may be mailed again, as the web's
/// page counts.
const RESEND: Duration = Duration::from_secs(60);

pub enum LoginAction {
    Enroll(Enroll),
    /// An address for the system browser: an account made through a
    /// provider, which the web client finishes.
    Open(String),
    Cancel,
    /// Back to the app at this address, which an invite led away from.
    Back(String),
    /// Something of the call that goes on behind an invite's page.
    Call(CallAsk),
    /// Text the person asked to copy: an invite link, a key or recovery codes.
    Copy(Secret),
    /// The words cut or copied out of a field.
    Clip(Secret),
    /// Recovery codes the person asked to save, under the web's file name.
    Download {
        name: String,
        text: Secret,
    },
    Verify(usize, String),
    SendEmail(usize),
    /// The person compared the certificate and trusts it for its address.
    Trust(Refusal),
    /// The person picked the screens' language; the app keeps it for the
    /// next start, as the web keeps it in the browser.
    Language(language::Locale),
    Connect {
        access: Access,
        origin: String,
        username: String,
        password: String,
    },
    /// What the person wants of the app's updates.
    Update(crate::UpdatePress),
    /// Opens the app again, after it stopped.
    Reload,
    /// Signs out of an app that is not on screen.
    Logout,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Field {
    Origin,
    Identifier,
    Password,
    Display,
    Username,
    Email,
    Invite,
    Setup,
    Token,
    Code,
    Pin,
    Recovery,
    Server,
    About,
    Text,
    Voice,
    /// What a new second step is called in the account's list.
    Method,
}
const FIELDS: usize = 17;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Id {
    Field(Field),
    Show,
    #[default]
    Submit,
    Language,
    Change,
    Forgot,
    Passkey,
    /// One of the instance's identity providers, by its place in
    /// `Facts::providers`.
    Provider(usize),
    Invite,
    Mail,
    Back,
    Home,
    Way(usize),
    Send,
    Saved,
    /// The web's "keep me signed in" box.
    Keep,
    /// The second step's box to remember this device.
    Remember,
    /// Answers the second step with the device the instance remembers.
    Trusted,
    Cancel,
    Copy,
    Download,
    Account,
    Voice,
    Trust,
    /// Opens the app again, and signs out of it, from the card in its place.
    Again,
    Leave,
    /// The guide to letting friends in, on the web.
    Guide,
    /// What there is to do about a new version of the app.
    Update,
    /// Which authenticator app the code is from.
    Apps,
    /// The cross of the dialog the steps stand in over the settings.
    Close,
    /// Mutes the call behind an invite's page, or lets it be heard, and ends
    /// what it shows of the person.
    Mute,
    StopVideo,
}
impl Id {
    /// What works while a request runs, because it leaves the page.
    fn leaves(self) -> bool {
        matches!(
            self,
            Self::Forgot
                | Self::Mail
                | Self::Home
                | Self::Cancel
                | Self::Change
                | Self::Language
                | Self::Close
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Page {
    /// The app's outline while it opens, and the card that says why it did
    /// not; both stand for the app itself.
    Loading,
    Stopped(Stop),
    Instance,
    SignIn,
    Register,
    Setup,
    Forgot,
    /// The mail with a link to a new password is on its way.
    Sent,
    Reset,
    Changed,
    Offline,
    /// A certificate the person has not trusted, or one that differs from
    /// the certificate trusted for this address.
    Certificate,
    /// The session ended on an error in the app; offers to connect again.
    Failed,
    /// An invite is being read.
    Checking,
    Invite,
    Server,
    Founded,
    Redeem,
    Challenge,
    Enroll,
    /// A passkey is about to confirm an address, which the person checks.
    Key,
    /// The recovery codes a new second step ends with.
    Codes,
    /// What a change in the settings may ask for before it: the password, a
    /// fresh sign-in at a provider, and to go on in the browser. They stand
    /// only in a [`Dialog`].
    Password,
    Provider,
    Browser,
}

pub(super) struct Hit {
    pub id: Id,
    pub rect: Rect,
    pub label: String,
    /// What a choice says under its name.
    pub about: String,
}

pub struct Login {
    pub(super) access_scope: u64,
    w: u32,
    h: u32,
    /// A finger is the main pointer.
    touch: bool,
    page: Page,
    origin: String,
    drafts: [Draft; FIELDS],
    /// What an input method composes in the field with the keyboard.
    preedit: String,
    shown: bool,
    focus: Focus<Id>,
    /// Where Tab goes while nothing has the keyboard: on from a control that
    /// went away, as in a browser. The first stop without one.
    onward: Option<Id>,
    /// The keyboard was used last, which shows where the focus is.
    keyed: bool,
    busy: bool,
    browser: bool,
    fresh: bool,
    invite_open: bool,
    named: bool,
    problem: Option<(Option<Field>, String)>,
    notice: String,
    ways: Vec<Way>,
    key_available: bool,
    way: usize,
    /// The list of authenticator apps, and when the clock of its typing and
    /// of the wheel began.
    apps: Select,
    began: Instant,
    /// Whom the second step is for.
    someone: Option<Someone>,
    /// A code was mailed for this step.
    mailed: bool,
    /// One was asked for, while the step can be used on.
    mailing: bool,
    /// When another mail may be asked for.
    until: Option<Instant>,
    making: Option<Making>,
    prompt: Option<Prompt>,
    codes: Vec<Secret>,
    saved: bool,
    /// Keep the session on this device, as the web's box, checked at first.
    keep: bool,
    /// The second step may remember this device for so many days; `true`
    /// when the instance already remembers it.
    trust: Option<(u32, bool)>,
    /// Remember this device with the second step's answer.
    remember: bool,
    /// Said once the instance has answered, after the session it replaces ended.
    pending: Option<String>,
    facts: Option<Facts>,
    /// The invite that was read; none on its page when it cannot be used.
    preview: Option<Preview>,
    /// An invite code to join after password sign-in, and its server's name.
    joining: Option<(String, String)>,
    /// The server did not answer about an invite, which is asked again.
    inviting: bool,
    /// The link in the app that led here, if one did.
    invited: invited::Invited,
    /// The running request asks the instance what it offers.
    probing: bool,
    /// The second step being set up replaces one an operator reset.
    operator_reset: bool,
    /// The username the server named with the step, for the codes file.
    account: String,
    voice: bool,
    link: Link,
    copied: bool,
    scroll: i32,
    /// The wheel's scroll under way, on the clock of `began`.
    glide: Option<ScrollCurve>,
    /// The system asks for less motion.
    calm: bool,
    pointer: (i32, i32),
    /// The last presses, which the next ones and a drag go on from.
    clicks: Clicks,
    /// How far the text of the field with the keyboard is scrolled left.
    slid: i32,
    /// How far down its thumb the scrollbar is held.
    drag: Option<i32>,
    certificate: Option<Refusal>,
    /// Whether this device keeps a session for an address.
    kept: fn(&str) -> bool,
    /// The steps stand in a dialog over the settings, not on a page.
    dialog: Option<Dialog>,
    pub(super) field_menu: FieldMenu,
    /// Its paste was chosen, which the app carries out.
    pastes: bool,
    news: version::News,
}
impl Drop for Login {
    fn drop(&mut self) {
        stellarr_ui::text::clear_cache();
        for draft in &mut self.drafts {
            wipe(draft);
        }
    }
}

/// Overwrites a draft's text before it is freed.
fn wipe(draft: &mut Draft) {
    drop(Secret::new(std::mem::take(&mut draft.body)));
    draft.caret = 0;
    draft.anchor = None;
}

impl Field {
    fn secret(self) -> bool {
        matches!(
            self,
            Self::Password | Self::Token | Self::Pin | Self::Recovery
        )
    }
    /// Whether a reader may have what is typed. A code the web shows as it
    /// is typed, from an app, a mail or the server's log, is a secret too.
    fn read(self) -> bool {
        !self.secret() && !matches!(self, Self::Code | Self::Setup)
    }
    /// Shown as dots. The operator's code is typed off paper, in the open.
    fn masked(self) -> bool {
        self.secret() && self != Self::Recovery
    }
    /// The most it takes, in the UTF-16 units the web counts.
    fn limit(self) -> usize {
        match self {
            Self::Display | Self::Code | Self::Method => 64,
            Self::Username | Self::Setup => 32,
            Self::Server => 80,
            Self::About => 280,
            Self::Text | Self::Voice => 60,
            _ => 4096,
        }
    }
}

impl Login {
    pub fn new(w: u32, h: u32, origin: String) -> Self {
        let mut login = Self {
            access_scope: accessibility::fresh_scope(),
            w,
            h,
            touch: false,
            page: Page::Instance,
            origin: String::new(),
            drafts: Default::default(),
            preedit: String::new(),
            shown: false,
            focus: Focus::default(),
            onward: None,
            keyed: false,
            busy: false,
            browser: false,
            fresh: true,
            invite_open: false,
            named: false,
            problem: None,
            notice: String::new(),
            ways: Vec::new(),
            key_available: false,
            way: 0,
            apps: Select::default(),
            began: Instant::now(),
            someone: None,
            mailed: false,
            mailing: false,
            until: None,
            making: None,
            prompt: None,
            codes: Vec::new(),
            saved: false,
            keep: true,
            trust: None,
            remember: false,
            pending: None,
            facts: None,
            preview: None,
            joining: None,
            inviting: false,
            invited: Default::default(),
            probing: false,
            operator_reset: false,
            account: String::new(),
            voice: true,
            link: Link::Making,
            copied: false,
            scroll: 0,
            glide: None,
            calm: false,
            pointer: (-1, -1),
            clicks: Default::default(),
            slid: 0,
            drag: None,
            certificate: None,
            kept: stellarr_client::keeps_session,
            dialog: None,
            field_menu: FieldMenu::default(),
            pastes: false,
            news: Default::default(),
        };
        let origin = origin.trim().to_owned();
        login.set(Field::Origin, &origin);
        if origin.is_empty() {
            login.focus.focused = Some(Id::Field(Field::Origin));
        } else {
            login.origin = origin;
            login.page = Page::SignIn;
            login.focus.focused = Some(Id::Field(Field::Identifier));
        }
        login
    }
    /// Opens the app when this device keeps a session for the given address.
    /// Otherwise asks the address what it offers before the form is used, as
    /// one typed in on the first page would be.
    pub fn start(&mut self) -> Option<LoginAction> {
        if self.page != Page::SignIn || self.origin.is_empty() || self.busy || self.facts.is_some()
        {
            return None;
        }
        self.probe()
    }
    /// The form after a session ended for `msg`: a given address is asked
    /// again what it offers, and `msg` is said with its answer.
    pub fn restart(&mut self, msg: &str) -> Option<LoginAction> {
        if self.app_ended(msg) {
            return None;
        }
        if self.instead() {
            self.go(self.home());
        }
        if self.page != Page::SignIn || self.origin.is_empty() || self.busy || self.facts.is_some()
        {
            self.error(msg);
            return None;
        }
        self.pending = (!msg.is_empty()).then(|| msg.to_owned());
        self.ask(Access::Probe)
    }
    /// Whether a sign-in from this form keeps its session on this device: as
    /// the box says on the sign-in page, always for an account made here, as
    /// the web's stays signed in, and never for the operator's credential.
    pub fn keep_signed_in(&self) -> bool {
        match self.page {
            Page::SignIn => self.keep,
            Page::Register | Page::Setup | Page::Server => true,
            _ => false,
        }
    }
    fn screen(&self) -> controls::Screen {
        controls::Screen {
            touch: self.touch,
            ..controls::Screen::of(self.w, self.h)
        }
    }
    /// See [`ChatScene::pointer_coarse`].
    pub fn pointer_coarse(&mut self, coarse: bool) -> bool {
        let changed = std::mem::replace(&mut self.touch, coarse) != coarse;
        if changed {
            self.resize(self.w, self.h)
        }
        changed
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        self.w = w;
        self.h = h;
        if let Some(prompt) = &mut self.prompt {
            prompt.line = 0;
        }
        self.drag = None;
        self.focus.pressed = None;
        self.rest();
        self.scroll = self.scroll.min(self.max_scroll());
        self.field_menu.close();
    }

    fn draft(&self, f: Field) -> &Draft {
        &self.drafts[f as usize]
    }
    fn draft_mut(&mut self, f: Field) -> &mut Draft {
        &mut self.drafts[f as usize]
    }
    fn value(&self, f: Field) -> &str {
        &self.draft(f).body
    }
    fn set(&mut self, f: Field, value: &str) {
        let d = self.draft_mut(f);
        wipe(d);
        d.body.push_str(value);
        d.caret = d.body.len();
    }
    fn take(&mut self, f: Field) -> String {
        let d = self.draft_mut(f);
        d.caret = 0;
        d.anchor = None;
        std::mem::take(&mut d.body)
    }
    fn clear_secrets(&mut self) {
        for f in [
            Field::Password,
            Field::Token,
            Field::Code,
            Field::Pin,
            Field::Recovery,
        ] {
            wipe(self.draft_mut(f));
        }
        self.shown = false;
        stellarr_ui::text::clear_cache();
    }

    /// Opens a page with a fresh accessibility scope and no message. Typed
    /// account details stay; secrets never do.
    fn go(&mut self, page: Page) {
        // The owner's password waits while the setup steps go back and forth.
        if matches!(
            (self.page, page),
            (Page::Setup | Page::Server, Page::Setup | Page::Server)
        ) {
            self.shown = false;
            stellarr_ui::text::clear_cache();
        } else {
            self.clear_secrets();
        }
        if !matches!(
            page,
            Page::Challenge | Page::Enroll | Page::Key | Page::Codes
        ) {
            self.forget_step();
        }
        self.page = page;
        self.access_scope = accessibility::fresh_scope();
        self.problem = None;
        self.pending = None;
        self.notice.clear();
        self.busy = false;
        self.browser = false;
        self.inviting = false;
        self.probing = false;
        self.scroll = 0;
        self.glide = None;
        self.drag = None;
        self.field_menu.close();
        self.invite_open = false;
        self.copied = false;
        self.onward = None;
        // The fields the web's pages focus as they open.
        self.focus = Focus {
            focused: match page {
                Page::Instance => Some(Id::Field(Field::Origin)),
                Page::SignIn => Some(Id::Field(Field::Identifier)),
                _ => None,
            },
            ..Default::default()
        };
        self.keep_in_sight();
    }
    /// Seconds until another mail may be asked for.
    fn wait(&self) -> u32 {
        let left = self.until.map_or(Duration::ZERO, |at| {
            at.saturating_duration_since(Instant::now())
        });
        left.as_millis().div_ceil(1000) as u32
    }
    /// Asks for a frame when the seconds on the button change.
    fn count_down(&self, s: &mut Surface) {
        let left = self.until.map_or(Duration::ZERO, |at| {
            at.saturating_duration_since(Instant::now())
        });
        if let Some(now) = s.now()
            && !left.is_zero()
        {
            let ms = left.as_millis() as u64;
            s.wake(now + (ms - 1) % 1000 + 1);
        }
    }

    /// Where the sign-in flow returns after a cancelled or failed step.
    fn home(&self) -> Page {
        match &self.facts {
            _ if self.origin.is_empty() => Page::Instance,
            Some(facts) if facts.setup => Page::Setup,
            _ => Page::SignIn,
        }
    }
    /// Whether the instance is asked, or the app opens, in the sign-in page.
    fn checking(&self) -> bool {
        self.busy && self.probing && self.page == Page::SignIn
    }
    /// Whether a control works while a request runs.
    fn answers(&self, id: Id) -> bool {
        id.leaves() || (id == Id::Copy && self.page == Page::Enroll)
    }

    /// Shows the certificate the server presented, to be compared and
    /// trusted or refused.
    pub fn certificate(&mut self, refusal: Refusal) {
        // Going back to the app behind the page meets it again.
        if self.app_ended("") {
            return;
        }
        self.certificate = Some(refusal);
        self.go(Page::Certificate);
    }
    /// Once its certificate is trusted, signs in to the server again with the
    /// session kept for it, or asks what it offers.
    pub fn trusted(&mut self) -> Option<LoginAction> {
        self.certificate = None;
        let origin = self.origin.clone();
        self.set(Field::Origin, &origin);
        self.go(Page::Instance);
        self.probe()
    }

    /// What the instance answered. The request that follows, when an invite
    /// led to it.
    pub fn recovery(&mut self, result: Recovery) -> Option<LoginAction> {
        if self.app_ended("") {
            return None;
        }
        match result {
            Recovery::Requested if self.busy && matches!(self.page, Page::Forgot | Page::Sent) => {
                if self.page == Page::Forgot {
                    self.go(Page::Sent);
                }
                self.busy = false;
                self.until = Some(Instant::now() + RESEND);
            }
            Recovery::Reset if self.busy && self.page == Page::Reset => self.go(Page::Changed),
            Recovery::Instance(facts) if self.busy && self.probing => {
                let setup = facts.setup;
                let pending = self.pending.take();
                self.facts = Some(facts);
                self.go(if setup { Page::Setup } else { Page::SignIn });
                if let Some(msg) = pending {
                    self.error(&msg);
                }
                if !setup {
                    return self.read_link();
                }
            }
            Recovery::Invite(preview) if self.busy && self.page == Page::Checking => {
                self.preview = preview;
                self.go(Page::Invite);
            }
            Recovery::Redeem if self.busy && self.page == Page::SignIn => self.go(Page::Redeem),
            // The person went back meanwhile: the answer is about a form
            // that is no longer on screen.
            _ => {}
        }
        None
    }

    /// The instance has its owner once the server answers past the
    /// registration, so a failed later step returns to sign-in, not setup.
    fn owner_exists(&mut self) {
        if self.busy
            && self.page == Page::Server
            && let Some(facts) = &mut self.facts
        {
            facts.setup = false;
        }
    }
    /// The codes file was written, or the save failed; a closed dialog
    /// reports neither.
    pub fn downloaded(&mut self, done: bool) {
        if !done {
            self.problem = Some((
                None,
                tr!(
                    "Nie udało się zapisać pliku.",
                    "Could not save the file.",
                    "Datei konnte nicht gespeichert werden."
                )
                .into(),
            ));
        }
    }
    pub fn copied(&mut self, done: bool) {
        self.copied = done;
        if !done {
            self.problem = Some((
                None,
                tr!(
                    "Nie udało się skopiować do schowka.",
                    "Could not copy to the clipboard.",
                    "Kopieren in die Zwischenablage fehlgeschlagen."
                )
                .into(),
            ));
        }
    }

    /// A refusal the worker names by field, as the web form shows it: the
    /// page it belongs on, the field and the web text.
    fn refusal(msg: &str) -> Option<(Option<Page>, Option<Field>, &'static str)> {
        let is = |raw: &'static str| msg == language::worker_message(raw);
        Some(if is(entry::SETUP_REFUSED) {
            (
                Some(Page::Setup),
                Some(Field::Setup),
                web!("auth.setup.codeRefused"),
            )
        } else if is(entry::NAME_REFUSED) {
            (
                None,
                Some(Field::Display),
                web!("auth.register.displayNameInvalid"),
            )
        } else if is(entry::USERNAME_TAKEN) {
            (
                None,
                Some(Field::Username),
                web!("auth.register.usernameTaken"),
            )
        } else if is(entry::EMAIL_REFUSED) {
            (None, Some(Field::Email), web!("auth.register.emailRefused"))
        } else if is(entry::PASSWORD_REFUSED) {
            (None, Some(Field::Password), web!("auth.password.length"))
        } else if is(entry::INVITE_REFUSED) {
            (None, None, web!("auth.register.inviteRefused"))
        } else if is(entry::SERVER_REFUSED) {
            (
                Some(Page::Server),
                Some(Field::Server),
                web!("auth.setup.serverRefused"),
            )
        } else if is(entry::CHANNEL_REFUSED) {
            (
                Some(Page::Server),
                Some(Field::Text),
                web!("auth.setup.invalidChannel"),
            )
        } else if is(entry::TOO_MANY) {
            (None, None, web!("auth.register.tooMany"))
        } else if is(entry::REDEEM_REFUSED) {
            (None, Some(Field::Recovery), web!("auth.recover.invalid"))
        } else {
            return None;
        })
    }

    /// The session ended on an error in the app itself. Connecting again
    /// goes to the same server as the first page does: with the session
    /// kept on this device, or by asking what it offers.
    pub fn failed(&mut self) {
        if !self.app_ended(language::worker_message(stellarr_client::FAILED)) {
            self.go(Page::Failed)
        }
    }

    pub fn error(&mut self, msg: &str) {
        stellarr_ui::text::clear_cache();
        if self.busy && self.probing {
            use stellarr_client::{BAD_ORIGIN, NETWORK, OUTDATED};
            let is = |raw: &'static str| msg == language::worker_message(raw);
            if is(BAD_ORIGIN) || is(OUTDATED) {
                // Only another address or app helps: said beside the address.
                self.go(Page::Instance);
            } else if self.page != Page::Instance || is(NETWORK) {
                // Nothing can be offered until the instance has answered.
                let pending = self.pending.take();
                self.go(Page::Offline);
                self.pending = pending;
                return;
            }
        }
        if self.page == Page::Checking {
            // Not a refusal of the invite, so it is asked about again.
            self.go(Page::Offline);
            self.inviting = true;
            return;
        }
        self.pending = None;
        if self.instead() {
            self.go(self.home());
        }
        let refusal = Self::refusal(msg);
        let owner = matches!(
            refusal,
            Some((
                None,
                Some(Field::Display | Field::Username | Field::Email | Field::Password),
                _
            ))
        );
        if let Some((page, _, _)) = refusal
            && self.page == Page::Server
            && (page == Some(Page::Setup) || owner)
        {
            self.go(Page::Setup);
        }
        // What was typed stays, to be corrected, unless its page is over.
        if self.second_step() || matches!(self.page, Page::Key | Page::Changed | Page::Founded) {
            self.go(self.home());
        }
        self.busy = false;
        self.browser = false;
        self.probing = false;
        self.notice.clear();
        self.problem = match refusal {
            Some((_, field, text)) => Some((field, text.to_owned())),
            None => (!msg.is_empty()).then(|| (None, self.worded(msg).to_owned())),
        };
        let field = match (&self.problem, self.page) {
            (Some((Some(field), _)), _) => Some(*field),
            (_, Page::Instance) => Some(Field::Origin),
            (_, Page::SignIn) => Some(Field::Identifier),
            _ => None,
        };
        self.focus = Focus {
            focused: field.map(Id::Field),
            ..Default::default()
        };
        if let Some(field) = field {
            self.reveal(Id::Field(field));
        }
    }
    /// A refusal in the words the web's page has for it.
    fn worded<'a>(&self, msg: &'a str) -> &'a str {
        let is = |raw: &'static str| msg == language::worker_message(raw);
        match self.page {
            Page::Forgot | Page::Sent => web!("auth.forgot.failed"),
            _ if is(stellarr_client::NETWORK) => match self.page {
                Page::Register | Page::Setup | Page::Server => web!("auth.register.failed"),
                _ => web!("session.network"),
            },
            Page::Reset => web!("auth.reset.invalid"),
            _ if is(entry::LOGIN_REFUSED) => web!("session.loginInvalid"),
            _ if is(entry::LOGIN_FAILED) => web!("session.loginFailed"),
            _ if is(stellarr_client::BROKEN) => web!("session.server"),
            _ if is(stellarr_client::LIMITED) => web!("session.rateLimited"),
            _ if is(stellarr_client::INVALID) => web!("session.malformed"),
            _ => msg,
        }
    }

    pub fn cursor(&self) -> Cursor {
        if let Some(cursor) = self.field_menu.cursor(self.window()) {
            return cursor;
        }
        // On the web a box's label keeps the hand while the box waits.
        let ticks = |id: &Id| matches!(id, Id::Keep | Id::Remember | Id::Saved);
        let waits = || self.under(self.all_hits()).filter(ticks);
        match self.hovered().or_else(waits) {
            Some(Id::Field(_)) => Cursor::Text,
            Some(id) if ticks(&id) && self.over_box(id) => Cursor::Default,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        }
    }
    /// Whether the pointer is on the box of this label and not on its words:
    /// a browser's own box has the arrow, whatever its label has.
    fn over_box(&self, id: Id) -> bool {
        let (x, y) = self.pointer;
        let label = self.all_hits().into_iter().find(|h| h.id == id);
        label.is_some_and(|h| pen::tick(h.rect).contains(x, y + self.ahead()))
    }
    /// A recovery code is typed as text; other second-step codes fill cells.
    fn code_is_text(&self) -> bool {
        self.page == Page::Challenge
            && self
                .ways
                .get(self.way)
                .is_some_and(|w| w.kind == WayKind::Recovery)
    }

    /// What an input method composes in `f`.
    fn composed(&self, f: Field) -> &str {
        if self.focus.focused == Some(Id::Field(f)) {
            &self.preedit
        } else {
            ""
        }
    }
    /// Whether the message on the page is about `f`.
    fn invalid(&self, f: Field) -> bool {
        let Some((field, _)) = &self.problem else {
            return false;
        };
        match (self.page, field) {
            (_, Some(Field::Invite)) => f == Field::Invite,
            (Page::SignIn, _) => f != Field::Invite,
            (Page::Forgot | Page::Reset | Page::Redeem | Page::Password, None) => true,
            (Page::Challenge | Page::Enroll, _) => true,
            (_, field) => *field == Some(f),
        }
    }
    /// The letters a field is typed in, larger in a small window and for a
    /// finger.
    fn script(&self, f: Field) -> Script {
        let large = self.screen().large();
        match f {
            Field::Username | Field::Setup | Field::Invite | Field::Recovery | Field::Code => {
                Script::Mono(if large { 16 } else { 14 })
            }
            _ => Script::Sans(Face::new(if large { 16 } else { 15 }, 400)),
        }
    }
    fn input<'a>(&self, f: Field, shown: &'a (String, usize), placeholder: &'a str) -> Input<'a> {
        let id = Id::Field(f);
        let bare = self.shown && !self.shared();
        Input {
            id,
            value: &shown.0,
            caret: (self.focus.focused == Some(id) && !self.busy).then_some(shown.1),
            picked: self.shown_selection(f),
            slid: self.slid,
            composed: self.composed(f).len(),
            placeholder,
            invalid: self.invalid(f),
            lead: match f {
                Field::Username => Lead::At,
                Field::Text => Lead::Icon("hash"),
                Field::Voice => Lead::Icon("speaker"),
                _ => Lead::None,
            },
            toggle: (f == Field::Password).then(|| {
                if bare {
                    web!("auth.password.hideShort")
                } else {
                    web!("auth.password.showShort")
                }
            }),
            reveal: if bare {
                web!("auth.password.hide")
            } else {
                web!("auth.password.show")
            },
            script: self.script(f),
        }
    }

    pub fn ime_position(&self) -> Option<(i32, i32)> {
        let Some(Id::Field(f)) = self.focus.focused else {
            return None;
        };
        if self.busy || f.secret() {
            return None;
        }
        let r = self.rect(Id::Field(f))?;
        if self.in_cells(f) {
            let next = cells::next(r, self.value(f));
            return Some((next.x + next.width as i32 / 2, next.y + next.height as i32));
        }
        let shown = self.shown_value(f);
        let input = self.input(f, &shown, "");
        let inner = input.inner(r);
        let caret = input.script.caret_x(&shown.0, shown.1) as i32;
        let x = inner.x - input.shift(inner.width) + caret;
        Some((x, inner.y + inner.height as i32))
    }

    /// Whether what has the keyboard is one of the web's `input`s.
    pub(crate) fn typing(&self) -> bool {
        matches!(
            self.focus.focused,
            Some(Id::Field(_) | Id::Keep | Id::Remember | Id::Saved)
        )
    }

    /// Whether that one is for a secret.
    pub(crate) fn on_secret(&self) -> bool {
        matches!(self.focus.focused, Some(Id::Field(f)) if !f.read())
    }

    fn rect(&self, id: Id) -> Option<Rect> {
        self.hits().into_iter().find(|h| h.id == id).map(|h| h.rect)
    }
    /// What lies under the pointer, or will when the page comes to rest. The
    /// page moves under a resting pointer too, as when a refusal pushes the
    /// form down.
    fn hovered(&self) -> Option<Id> {
        self.under(self.hits())
    }
    /// How far a page on its way has yet to scroll.
    fn ahead(&self) -> i32 {
        let run = self.glide.as_ref();
        run.map_or(0, |run| run.target() as i32 - self.scrolled())
    }
    /// The one of `hits` that does.
    fn under(&self, hits: Vec<Hit>) -> Option<Id> {
        if self.drag.is_some() || self.apps.is_open() {
            return None;
        }
        // A drag in a field stays its own wherever the pointer goes.
        if let Some(held @ Id::Field(_)) = self.focus.pressed {
            return Some(held);
        }
        let ahead = self.ahead();
        let (x, y) = self.pointer;
        let mut hits = hits.into_iter().rev();
        // A dialog's cross stays where it is, and its page shows only so far.
        let there = |h: &Hit| match h.id {
            Id::Close => h.rect.contains(x, y),
            _ => h.rect.contains(x, y + ahead) && self.in_sight(x, y),
        };
        hits.find(there).map(|h| h.id)
    }
    /// Scrolls to what takes the keyboard as a browser does: not at all where
    /// it shows whole, to the nearer edge where a part of it shows, and to
    /// the middle of the window, or of a dialog's page, from out of sight.
    fn reveal(&mut self, id: Id) {
        self.rest();
        let Some(r) = self.rect(id).filter(|_| id != Id::Close) else {
            return;
        };
        let (top, bottom) = self.sight();
        let foot = r.y + r.height as i32;
        self.scroll += if r.y >= top && foot <= bottom {
            0
        } else if foot <= top || r.y >= bottom {
            (r.y + foot) / 2 - (top + bottom) / 2
        } else if r.y < top {
            r.y - top
        } else {
            foot - bottom
        };
        self.scroll = self.scroll.clamp(0, self.max_scroll());
    }

    /// Scrolls to the field that has the keyboard, when the page opened on it
    /// or something new stands above it.
    fn keep_in_sight(&mut self) {
        if let Some(id @ Id::Field(_)) = self.focus.focused {
            self.reveal(id);
        }
    }

    pub fn event(&mut self, event: Event) -> Option<LoginAction> {
        let event = match event {
            Event::WheelPage(pages) => {
                let page = smooth::page_step(self.h) as f64;
                Event::Wheel((pages * page).round() as i64)
            }
            event => event,
        };
        self.fresh = false;
        let now = self.clock();
        self.clicks.hear(&event, now);
        let took = field_menu::event(self, &event, 0);
        if !matches!(took, Took::Left) {
            self.clicks.forget()
        }
        match took {
            Took::Left => {}
            Took::Kept => return None,
            Took::Gives(key) => return self.event(Event::Key(key)),
            Took::Pastes => {
                self.pastes = true;
                return None;
            }
        }
        if let Event::Move(x, y) = event {
            self.pointer = (x, y);
        }
        if self.app_list(&event) {
            return None;
        }
        // A password keeps nothing of what is composed.
        if matches!(event, Event::Preedit(_)) && self.ime_position().is_none() {
            self.preedit.clear();
            return None;
        }
        if crate::editor::heard_composing(&mut self.preedit, &event) {
            return None;
        }
        if matches!(event, Event::Blur) {
            // The focused field keeps the keyboard for the return.
            self.pointer = (-1, -1);
            self.focus.pressed = None;
            self.drag = None;
            if self.shown {
                self.shown = false;
                stellarr_ui::text::clear_cache();
            }
            return None;
        }
        if matches!(event, Event::Key(Key::Escape)) {
            return self.escape();
        }
        match event {
            Event::Move(..) => {
                if let Some(held) = self.drag {
                    self.dragged(held)
                } else {
                    self.drag_field()
                }
            }
            Event::Leave => self.pointer = (-1, -1),
            Event::Wheel(delta) => self.wheel(delta as i32),
            Event::Scroll(delta) => {
                self.rest();
                self.scroll = (self.scroll + delta as i32).clamp(0, self.max_scroll());
            }
            Event::Down => {
                self.keyed = false;
                if self.grab() {
                    return None;
                }
                let before = self.focus.focused;
                self.focus.pressed = None;
                self.focus.hovered = self.hovered();
                self.focus.press();
                if let Some(id @ Id::Field(f)) = self.focus.focused {
                    self.press_field(f, before == Some(id));
                }
            }
            Event::Up => {
                if self.drag.take().is_some() {
                    return None;
                }
                self.focus.hovered = self.hovered();
                let id = self.focus.release()?;
                if !matches!(id, Id::Field(_)) {
                    return self.activate(id);
                }
            }
            Event::Tab { reverse } => {
                self.keyed = true;
                let hits = self.hits();
                let place = |id: Option<Id>| hits.iter().position(|h| Some(h.id) == id);
                let at = place(self.focus.focused);
                let onward = place(self.onward).unwrap_or_default();
                let n = hits.len();
                let next = match (at, reverse) {
                    _ if n == 0 => None,
                    (None, false) => Some(onward),
                    (None, true) => Some((onward + n - 1) % n),
                    (Some(i), false) => Some((i + 1) % n),
                    (Some(i), true) => Some((i + n - 1) % n),
                };
                self.focus.focused = next.map(|i| hits[i].id);
                if let Some(id) = self.focus.focused {
                    if let Id::Field(f) = id {
                        // Tab selects all of the field it comes to.
                        let d = self.draft_mut(f);
                        d.caret = d.body.len();
                        d.anchor = Some(0);
                    }
                    self.reveal(id);
                }
            }
            Event::Key(Key::Enter) => {
                return match self.focus.focused {
                    // On a check box it sends the form the box is in.
                    Some(Id::Keep | Id::Remember) => self.activate(Id::Submit),
                    Some(Id::Saved) => None,
                    Some(id) if !matches!(id, Id::Field(_)) => self.activate(id),
                    Some(Id::Field(Field::Invite)) if self.page == Page::SignIn => {
                        self.activate(Id::Invite)
                    }
                    _ => self.activate(Id::Submit),
                };
            }
            Event::Key(key) | Event::Extend(key) => {
                let Some(Id::Field(f)) = self.focus.focused else {
                    return None;
                };
                if !self.busy {
                    return self.key_field(f, key, matches!(event, Event::Extend(_)));
                }
            }
            Event::Text(value) => return self.text(value),
            _ => {}
        }
        None
    }

    fn text(&mut self, mut value: String) -> Option<LoginAction> {
        let id = self.focus.focused?;
        let Id::Field(f) = id else {
            return if value == " " {
                self.activate(id)
            } else {
                None
            };
        };
        if self.busy {
            return None;
        }
        value.retain(|c| !c.is_control());
        // A line break does not take the place of what is selected.
        if value.is_empty() {
            return None;
        }
        if self.in_cells(f) {
            let d = self.draft_mut(f);
            let before = d.body.len();
            let room = 6usize.saturating_sub(before - d.selection().len());
            d.insert(&check::digits(&value, room));
            d.caret = d.body.len();
            // At sign-in six digits are checked as soon as the last one
            // lands, once. Setting a step up, the box under them may follow.
            return if before < 6 && self.value(f).len() == 6 && self.page == Page::Challenge {
                self.activate(Id::Submit)
            } else {
                None
            };
        }
        let d = self.draft_mut(f);
        let kept = d.body.encode_utf16().count() - d.body[d.selection()].encode_utf16().count();
        let mut room = f.limit().saturating_sub(kept);
        // The rest of a paste that is too long is left out, as in a browser.
        let end = value.char_indices().find_map(|(i, c)| {
            let fits = c.len_utf16() <= room;
            room = room.saturating_sub(c.len_utf16());
            (!fits).then_some(i)
        });
        if let Some(end) = end {
            value.truncate(end);
        }
        d.insert(&value);
        self.edited(f);
        self.follow(f);
        None
    }

    /// Keeps the suggested username following the display name until one is
    /// typed by hand. A message stays until the form is sent again, as on
    /// the web, but for the address, which has no counterpart there.
    fn edited(&mut self, f: Field) {
        match f {
            Field::Origin => self.problem = None,
            Field::Display if !self.named => {
                let suggestion = check::suggest_username(self.value(Field::Display));
                self.set(Field::Username, &suggestion);
            }
            Field::Username => self.named = !self.value(Field::Username).is_empty(),
            _ => {}
        }
    }

    fn escape(&mut self) -> Option<LoginAction> {
        if self.dialog.is_some() {
            return self.give_up();
        }
        // Saved codes and a founded server have no way back.
        if self.instead() || matches!(self.page, Page::Codes | Page::Founded) {
            return None;
        }
        if let Some(back) = self.way_back() {
            return Some(back);
        }
        if self.page == Page::Key && self.second_step() {
            return self.put_away();
        }
        if self.busy || self.second_step() || self.page == Page::Key {
            let page = match self.page {
                Page::Checking => Page::SignIn,
                Page::Key => self.home(),
                _ if self.second_step() => self.home(),
                page => page,
            };
            self.go(page);
            return Some(LoginAction::Cancel);
        }
        match self.page {
            Page::Instance => {
                self.problem = None;
                self.focus.focused = Some(Id::Field(Field::Origin));
            }
            Page::SignIn if self.invite_open => {
                self.invite_open = false;
                self.focus.focused = Some(Id::Invite);
            }
            Page::SignIn => {
                wipe(self.draft_mut(Field::Password));
                self.shown = false;
                self.problem = None;
                self.focus.focused = Some(Id::Field(Field::Identifier));
            }
            Page::Sent => self.go(Page::Forgot),
            Page::Server => self.go(Page::Setup),
            Page::Invite => {
                self.preview = None;
                self.go(Page::SignIn)
            }
            Page::Offline if self.inviting => self.go(Page::SignIn),
            Page::Offline | Page::Failed | Page::Certificate => self.go(Page::Instance),
            _ => self.go(self.home()),
        }
        None
    }

    fn activate(&mut self, id: Id) -> Option<LoginAction> {
        if self.busy && !self.answers(id) {
            return None;
        }
        self.focus.focused = Some(id);
        // What leaves a page while its request runs gives the request up.
        let waited = self.busy || self.instead();
        match id {
            Id::Field(_) => None,
            Id::Language => {
                use language::Locale::*;
                let locale = match language::current() {
                    Pl => En,
                    En => De,
                    De => Pl,
                };
                language::sign_in(locale);
                self.problem = None;
                self.notice.clear();
                Some(LoginAction::Language(locale))
            }
            // A password does not come out on a shared screen.
            Id::Show if self.shared() => None,
            Id::Show => {
                self.shown = !self.shown;
                if !self.shown {
                    stellarr_ui::text::clear_cache();
                }
                None
            }
            Id::Cancel => self.escape(),
            Id::Mute | Id::StopVideo => self.call_asks(id),
            Id::Close => Some(LoginAction::Cancel),
            Id::Change => {
                let origin = self.origin.clone();
                self.set(Field::Origin, &origin);
                self.facts = None;
                self.preview = None;
                self.joining = None;
                self.go(Page::Instance);
                waited.then_some(LoginAction::Cancel)
            }
            Id::Again => self.again(),
            Id::Leave => {
                self.busy = true;
                Some(LoginAction::Logout)
            }
            Id::Voice => {
                self.voice = !self.voice;
                None
            }
            Id::Trust => self.certificate.clone().map(LoginAction::Trust),
            Id::Account => {
                self.remember_invite();
                self.go(Page::SignIn);
                None
            }
            Id::Guide => Some(LoginAction::Open(joining::GUIDE.into())),
            Id::Update => self.news_pressed(),
            Id::Copy => self.copy(),
            Id::Download if self.page == Page::Codes => Some(LoginAction::Download {
                name: self.codes_file(),
                text: self.codes_text(),
            }),
            Id::Download => None,
            Id::Forgot => {
                let identifier = self.value(Field::Identifier).trim().to_owned();
                if identifier.contains('@') && self.value(Field::Email).is_empty() {
                    self.set(Field::Email, &identifier);
                }
                self.go(Page::Forgot);
                waited.then_some(LoginAction::Cancel)
            }
            Id::Mail => {
                self.go(Page::Reset);
                waited.then_some(LoginAction::Cancel)
            }
            Id::Back => {
                self.go(Page::Setup);
                None
            }
            Id::Home => {
                // From registration, signing in still joins the invite.
                if self.page == Page::Register {
                    self.remember_invite();
                }
                self.preview = None;
                self.go(self.home());
                waited.then_some(LoginAction::Cancel)
            }
            Id::Invite => self.invite(),
            Id::Saved => {
                self.saved = !self.saved;
                None
            }
            Id::Keep => {
                self.keep = !self.keep;
                None
            }
            Id::Remember if self.trust.is_some() => {
                self.remember = !self.remember;
                Some(LoginAction::Enroll(Enroll::Remember(self.remember)))
            }
            Id::Trusted if matches!(self.trust, Some((_, true))) => {
                Some(self.step(Enroll::Trusted))
            }
            Id::Remember | Id::Trusted => None,
            Id::Way(i) => self.choose(i),
            Id::Apps => {
                let chosen = self.apps().position(|i| i == self.way);
                self.apps.show(chosen);
                None
            }
            Id::Send if self.wait() > 0 => None,
            Id::Send if self.page == Page::Sent => {
                let email = self.value(Field::Email).trim().to_owned();
                self.request(Access::Forgot { email }, String::new())
            }
            Id::Send if self.page == Page::Enroll => Some(self.step(Enroll::Start { email: true })),
            // The web asks for one more with each press; the server would
            // refuse the second.
            Id::Send if self.mailing => None,
            Id::Send => {
                self.problem = None;
                self.mailing = true;
                Some(LoginAction::SendEmail(self.way))
            }
            Id::Passkey => {
                self.sending();
                Some(LoginAction::Connect {
                    access: Access::Passkey,
                    origin: self.origin.clone(),
                    username: String::new(),
                    password: String::new(),
                })
            }
            Id::Provider(i) if self.dialog.is_some() => Some(self.step(Enroll::Provider(i))),
            Id::Provider(i) => self.provider(i),
            Id::Submit => self.submit(),
        }
    }
    fn copy(&self) -> Option<LoginAction> {
        let text = match (self.page, &self.link) {
            // A loopback link is shared as its code, as shown.
            (Page::Founded, Link::Ready(link)) => {
                Secret::new(check::local_invite(link).unwrap_or_else(|| link.clone()))
            }
            (Page::Codes, _) => self.codes_text(),
            (Page::Enroll, _) => Secret::new(self.making.as_ref()?.secret()?.reveal().to_owned()),
            _ => return None,
        };
        Some(LoginAction::Copy(text))
    }

    fn fail(&mut self, field: Field, message: &str) -> Option<LoginAction> {
        self.problem = Some((Some(field), message.to_owned()));
        self.focus.focused = Some(Id::Field(field));
        self.reveal(Id::Field(field));
        None
    }
    /// The page waits for an answer to what it is about to send.
    fn sending(&mut self) {
        self.busy = true;
        self.problem = None;
        self.notice.clear();
        self.apps.close();
        // A second Enter must not cancel what the first one sent.
        self.focus.focused = None;
        stellarr_ui::text::clear_cache();
    }

    /// Local checks in the web order, then the request.
    fn submit(&mut self) -> Option<LoginAction> {
        match self.page {
            Page::Instance => {
                let mut origin = self
                    .value(Field::Origin)
                    .trim()
                    .trim_end_matches('/')
                    .to_owned();
                if origin.is_empty() {
                    return self.fail(
                        Field::Origin,
                        tr!(
                            "Podaj adres serwera.",
                            "Enter the server address.",
                            "Geben Sie die Serveradresse ein."
                        ),
                    );
                }
                if !origin.contains("://") {
                    origin.insert_str(0, "https://");
                }
                self.origin = origin;
                self.probe()
            }
            Page::Offline if self.inviting => self.read_invite(),
            Page::Offline | Page::Failed => {
                // The web's page checks the session again, and says so.
                let pending = self.pending.take();
                self.go(Page::SignIn);
                self.pending = pending;
                self.probe()
            }
            // Trust is given only by its own button, never by a stray Enter,
            // and nor is an app that stopped left by one.
            Page::Certificate | Page::Loading | Page::Stopped(_) => None,
            Page::Checking | Page::Sent => None,
            Page::SignIn => {
                let username = self.value(Field::Identifier).trim().to_owned();
                if username.is_empty() || self.value(Field::Password).is_empty() {
                    return self.fail(Field::Identifier, web!("auth.login.missing"));
                }
                let access = match &self.joining {
                    Some((code, _)) => Access::Join { code: code.clone() },
                    None => Access::Password,
                };
                self.request(access, username)
            }
            Page::Invite => {
                if self.preview.is_some() {
                    self.go(Page::Register);
                } else {
                    self.go(self.home());
                }
                None
            }
            Page::Server => self.found(),
            Page::Founded => Some(self.step(Enroll::Acknowledge)),
            Page::Redeem => {
                if self.value(Field::Recovery).trim().is_empty() {
                    return self.fail(Field::Recovery, web!("auth.mfa.codeMissing"));
                }
                let credential = Secret::new(self.value(Field::Recovery).trim().to_owned());
                self.request(Access::Redeem { credential }, String::new())
            }
            Page::Register | Page::Setup => {
                let founder = self.page == Page::Setup;
                if founder && self.value(Field::Setup).trim().is_empty() {
                    return self.fail(Field::Setup, web!("auth.setup.codeMissing"));
                }
                let display_name = self.value(Field::Display).trim().to_owned();
                let username = self.value(Field::Username).trim().to_owned();
                let email = self.value(Field::Email).trim().to_owned();
                if display_name.is_empty() || display_name.encode_utf16().count() > 64 {
                    return self.fail(Field::Display, web!("auth.register.displayNameInvalid"));
                }
                if !check::valid_username(&username) {
                    return self.fail(Field::Username, web!("auth.register.usernameInvalid"));
                }
                if check::reserved_username(&username) {
                    return self.fail(Field::Username, web!("auth.register.usernameTaken"));
                }
                if !check::valid_email(&email) {
                    return self.fail(Field::Email, web!("auth.register.emailInvalid"));
                }
                if !check::password_length(self.value(Field::Password)) {
                    return self.fail(Field::Password, web!("auth.password.length"));
                }
                if founder {
                    if self.value(Field::Text).is_empty() {
                        self.set(Field::Text, web!("auth.setup.defaultText"));
                        self.set(Field::Voice, web!("auth.setup.defaultVoice"));
                    }
                    self.go(Page::Server);
                    return None;
                }
                let code = Secret::new(self.value(Field::Invite).trim().to_owned());
                self.request(
                    Access::Register {
                        email,
                        display_name,
                        code,
                        founder,
                    },
                    username,
                )
            }
            Page::Forgot => {
                let email = self.value(Field::Email).trim().to_owned();
                if email.is_empty() {
                    return self.fail(Field::Email, web!("auth.forgot.missing"));
                }
                self.request(Access::Forgot { email }, String::new())
            }
            Page::Reset => {
                if self.value(Field::Token).trim().is_empty() {
                    return self.fail(Field::Token, web!("auth.reset.missingDescription"));
                }
                if !check::password_length(self.value(Field::Password)) {
                    return self.fail(Field::Password, web!("auth.password.length"));
                }
                let token = Secret::new(self.value(Field::Token).to_owned());
                self.request(Access::Reset { token }, String::new())
            }
            Page::Changed => {
                self.go(Page::SignIn);
                None
            }
            Page::Challenge if self.way >= self.ways.len() => Some(self.step(Enroll::Passkey)),
            Page::Challenge => self.verify(self.way),
            Page::Enroll => self.enroll(),
            Page::Key => self.use_key(),
            Page::Password => self.send_password(),
            // Each provider has a button of its own.
            Page::Provider | Page::Browser => None,
            Page::Codes => {
                if !self.saved {
                    self.focus.focused = Some(Id::Saved);
                    return None;
                }
                Some(self.step(Enroll::Acknowledge))
            }
        }
    }

    /// Opens the app with the session this device kept for the instance, or
    /// asks what the instance offers when none is kept.
    fn probe(&mut self) -> Option<LoginAction> {
        if (self.kept)(&self.origin) {
            self.go(Page::Loading);
        }
        self.ask(Access::Restore)
    }
    fn ask(&mut self, access: Access) -> Option<LoginAction> {
        self.sending();
        self.probing = true;
        self.facts = None;
        Some(LoginAction::Connect {
            access,
            origin: self.origin.clone(),
            username: String::new(),
            password: String::new(),
        })
    }

    fn request(&mut self, access: Access, username: String) -> Option<LoginAction> {
        self.sending();
        // What was typed stays for a retry after a refusal.
        Some(LoginAction::Connect {
            access,
            origin: self.origin.clone(),
            username,
            password: self.value(Field::Password).to_owned(),
        })
    }

    /// The page's words and its controls in the order drawn. Controls have
    /// their visible labels and fields what is typed in them, but for the
    /// secret ones. Secrets and recovery codes are password inputs; the code
    /// cells are one input named by their label. New recovery codes are read,
    /// as they are shown this once to be written down.
    pub(super) fn accessible_login(&self, tree: &mut accessibility::Snapshot) {
        self.accessible_instead(tree);
        self.read(tree, accessibility::Target::Login);
    }
    /// Reads the page with each control as the target `at` its place.
    fn read(&self, tree: &mut accessibility::Snapshot, at: fn(usize) -> accessibility::Target) {
        use accessibility::live::Kind;
        use accesskit::{Action, Invalid, Live, Role, Toggled};
        let (hits, said) = self.reading();
        let speak = |tree: &mut accessibility::Snapshot, after: usize| {
            let mut outer = None;
            for (n, words) in said.iter().enumerate().filter(|(_, w)| w.after == after) {
                let (role, live) = match words.kind {
                    Kind::Heading => (Role::Heading, None),
                    Kind::Copy => (Role::Label, None),
                    Kind::List => (Role::List, None),
                    Kind::Item => (Role::ListItem, None),
                    Kind::Status => (Role::Status, Some(Live::Polite)),
                    Kind::Alert => (Role::Alert, Some(Live::Assertive)),
                };
                let mut node = accesskit::Node::new(role);
                if role == Role::Label {
                    node.set_value(words.words.as_str());
                } else {
                    node.set_label(words.words.as_str());
                }
                if let Some(live) = live {
                    node.set_live(live);
                    node.set_live_atomic();
                }
                if words.kind == Kind::Status && self.checking() {
                    node.set_busy();
                }
                if words.kind != Kind::Item {
                    outer.take().into_iter().for_each(|outer| tree.leave(outer));
                }
                let n = said[..n].iter().filter(|w| w.kind == words.kind).count();
                tree.plain(
                    accessibility::Target::LoginWords(words.kind, n),
                    words.rect,
                    node,
                );
                if words.kind == Kind::List {
                    outer = Some(tree.enter());
                }
            }
            outer.into_iter().for_each(|outer| tree.leave(outer));
        };
        let way = |hit: &Hit| matches!(hit.id, Id::Way(_));
        let mut outer = None;
        for (i, hit) in hits.iter().enumerate() {
            // The other ways are a part of the page, named by their heading.
            if !way(hit) {
                outer.take().into_iter().for_each(|outer| tree.leave(outer));
            } else if outer.is_none()
                && let Some(head) = said.iter().rfind(|w| w.after == i)
            {
                let rows = hits[i..].iter().take_while(|hit| way(hit));
                let mut part = accesskit::Node::new(Role::Region);
                part.set_label(head.words.as_str());
                let r = rows.map(|hit| hit.rect).fold(head.rect, Rect::union);
                tree.plain(accessibility::Target::Read, r, part);
                outer = Some(tree.enter());
            }
            speak(tree, i);
            let role = match hit.id {
                Id::Field(f) if f.secret() || (f == Field::Code && self.code_is_text()) => {
                    Role::PasswordInput
                }
                Id::Field(_) => Role::TextInput,
                Id::Saved | Id::Keep | Id::Remember => Role::CheckBox,
                Id::Voice => Role::Switch,
                Id::Apps => Role::ComboBox,
                _ => Role::Button,
            };
            let node = tree.control(
                at(i),
                hit.rect,
                role,
                &hit.label,
                self.focus.focused == Some(hit.id),
            );
            if matches!(role, Role::CheckBox | Role::Switch) {
                let on = match hit.id {
                    Id::Saved => self.saved,
                    Id::Keep => self.keep,
                    Id::Remember => self.remember,
                    _ => self.voice,
                };
                node.set_toggled(if on { Toggled::True } else { Toggled::False });
                node.add_action(Action::Click);
            }
            if hit.id == Id::Apps {
                if let Some(app) = self.ways.get(self.way) {
                    node.set_value(app.name.as_str());
                }
                node.set_expanded(self.apps.is_open());
                node.add_action(Action::Click);
            }
            // A refused field says why after its hint.
            let refused = matches!(hit.id, Id::Field(f) if self.invalid(f));
            let mut about = hit.about.clone();
            if refused && let Some((_, message)) = &self.problem {
                node.set_invalid(Invalid::True);
                if !about.is_empty() {
                    about.push(' ');
                }
                about.push_str(message);
            }
            if !about.is_empty() {
                node.set_description(about);
            }
            if let Id::Field(f) = hit.id
                && f.read()
            {
                tree.typed(self.draft(f), accessibility::typed::Wrap::One);
            }
        }
        outer.into_iter().for_each(|outer| tree.leave(outer));
        speak(tree, hits.len());
    }

    pub(super) fn focus_login(&mut self, i: usize) {
        if let Some(id) = self.hits().get(i).map(|h| h.id) {
            self.focus.focused = Some(id);
            self.focus.pressed = None;
            self.reveal(id);
        }
    }
}

impl Fields for Login {
    fn field_menu(&mut self) -> &mut FieldMenu {
        &mut self.field_menu
    }
    fn tree(&self) -> accessibility::Snapshot {
        accessibility::Snapshot::new(1., Some(self), None)
    }
    fn on_field(&self) -> bool {
        !self.busy && !self.apps.is_open()
    }
    fn caret(&self) -> Option<(i32, i32)> {
        self.ime_position()
    }
    fn window(&self) -> ((u32, u32), bool) {
        ((self.w, self.h), false)
    }
    fn give(&mut self, event: Event, _now: u64) {
        // The second button's press does not count on from the first's.
        self.clicks.forget();
        self.event(event);
    }
}
impl Login {
    /// See [`field_menu::word_under`].
    pub fn word_under(&mut self) -> bool {
        field_menu::word_under(self, 0)
    }
    /// See [`field_menu::offer`].
    pub fn offer_picked(&mut self) {
        field_menu::offer(self)
    }
    pub(super) fn field_menu_open(&self) -> bool {
        self.field_menu.is_open()
    }
    pub(super) fn point_field_menu(&mut self, i: usize) -> bool {
        self.field_menu.point(i)
    }
    pub(super) fn describe_field_menu(&self, tree: &mut accessibility::Snapshot) {
        self.field_menu.describe(tree, self.window())
    }
    fn paint_field_menu(&self, s: &mut Surface, theme: &DeviceTheme) {
        self.field_menu.paint(s, &theme.tones, self.window())
    }
    /// Whether a field is to have what the clipboard holds, once.
    pub fn takes_paste(&mut self) -> bool {
        std::mem::take(&mut self.pastes)
    }
}
