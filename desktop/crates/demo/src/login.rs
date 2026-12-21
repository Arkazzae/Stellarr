//! The account screens before the app shell, after the web AuthFrame pages:
//! the instance picker, sign-in, registration, owner setup, password recovery
//! and the second step. Each page is one column composed in [pages]; the
//! same pass measures it for hit tests and paints it.
use super::*;
use stellarr_client::{
    Access, Enroll, Enrollment, Recovery, Stop, Way, WayKind,
    entry::{self, Facts, Plan, Preview},
    social::Secret,
    trust::Refusal,
};
use stellarr_ui::{
    icons,
    text::{Face, centred},
};
mod cells;
pub(crate) mod check;
pub(crate) use check::local_invite;
mod instead;
pub(crate) use pen::art as sticker;
mod pages;
mod pen;
#[cfg(test)]
mod tests;
use pen::{Input, Pen};

pub enum LoginAction {
    Enroll(Enroll),
    Demo,
    /// An address for the system browser: an account made through a
    /// provider, which the web client finishes.
    Open(String),
    Cancel,
    /// Text the person asked to copy: an invite link, a key or recovery codes.
    Copy(Secret),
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
}
const FIELDS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Id {
    Field(Field),
    Show,
    #[default]
    Submit,
    Language,
    Demo,
    Change,
    Forgot,
    Passkey,
    /// One of the instance's identity providers, by its place in
    /// `Facts::providers`.
    Provider(usize),
    Invite,
    Owner,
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
    Reset,
    Changed,
    Offline,
    /// A certificate the person has not trusted, or one that differs from
    /// the certificate trusted for this address.
    Certificate,
    /// The session ended on an error in the app; offers to connect again.
    Failed,
    Invite,
    Server,
    Founded,
    Redeem,
    Challenge,
    Enroll,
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
    page: Page,
    origin: String,
    drafts: [Draft; FIELDS],
    shown: bool,
    focus: Focus<Id>,
    busy: bool,
    browser: bool,
    fresh: bool,
    invite_open: bool,
    named: bool,
    sent_to: Option<String>,
    problem: Option<(Option<Field>, String)>,
    notice: String,
    ways: Vec<Way>,
    key_available: bool,
    way: usize,
    enrollment: Option<Enrollment>,
    code_page: usize,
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
    /// The previewed invite; `Some(None)` when it cannot be used.
    preview: Option<Option<Preview>>,
    /// An invite code to join after password sign-in, and its server's name.
    joining: Option<(String, String)>,
    /// The invite form's request is the one running.
    inviting: bool,
    /// The running request asks the instance what it offers.
    probing: bool,
    /// The second step being set up replaces one an operator reset.
    operator_reset: bool,
    /// The username the server named with the step, for the codes file.
    account: String,
    voice: bool,
    link: Option<String>,
    copied: bool,
    scroll: i32,
    pointer: i32,
    certificate: Option<Refusal>,
    /// Whether this device keeps a session for an address.
    kept: fn(&str) -> bool,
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
    /// A masked field "Show" can lift, so the person can check what they typed.
    fn revealable(self) -> bool {
        matches!(self, Self::Password | Self::Recovery)
    }
}

impl Login {
    pub fn new(w: u32, h: u32, origin: String) -> Self {
        let mut login = Self {
            access_scope: accessibility::fresh_scope(),
            w,
            h,
            page: Page::Instance,
            origin: String::new(),
            drafts: Default::default(),
            shown: false,
            focus: Focus::default(),
            busy: false,
            browser: false,
            fresh: true,
            invite_open: false,
            named: false,
            sent_to: None,
            problem: None,
            notice: String::new(),
            ways: Vec::new(),
            key_available: false,
            way: 0,
            enrollment: None,
            code_page: 0,
            saved: false,
            keep: true,
            trust: None,
            remember: false,
            pending: None,
            facts: None,
            preview: None,
            joining: None,
            inviting: false,
            probing: false,
            operator_reset: false,
            account: String::new(),
            voice: true,
            link: None,
            copied: false,
            scroll: 0,
            pointer: 0,
            certificate: None,
            kept: stellarr_client::keeps_session,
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
    pub fn resize(&mut self, w: u32, h: u32) {
        self.w = w;
        self.h = h;
        if matches!(self.enrollment, Some(Enrollment::Key(_))) {
            self.code_page = 0;
        }
        self.focus.pressed = None;
        self.focus.hovered = None;
        self.scroll = self.scroll.min(self.max_scroll());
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

    /// Opens a page with a fresh accessibility scope, no message and the first
    /// field focused. Typed account details stay; secrets never do.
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
        if !matches!(page, Page::Challenge | Page::Enroll) {
            self.trust = None;
            self.remember = false;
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
        self.invite_open = false;
        self.copied = false;
        self.focus = Focus {
            focused: self.first_field(),
            ..Default::default()
        };
    }
    fn first_field(&self) -> Option<Id> {
        let hits = self.layout().0;
        hits.iter()
            .map(|h| h.id)
            .find(|id| matches!(id, Id::Field(_)))
            .or(hits.iter().map(|h| h.id).find(|&id| id == Id::Submit))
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
        id == Id::Cancel || (self.checking() && matches!(id, Id::Change | Id::Language))
    }
    fn second_step(&self) -> bool {
        matches!(self.page, Page::Challenge | Page::Enroll)
    }

    /// Shows the certificate the server presented, to be compared and
    /// trusted or refused.
    pub fn certificate(&mut self, refusal: Refusal) {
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

    pub fn recovery(&mut self, result: Recovery) {
        match result {
            Recovery::Requested if self.busy && self.page == Page::Forgot => {
                self.sent_to = Some(self.value(Field::Email).trim().to_owned());
                self.go(Page::Reset);
            }
            Recovery::Reset if self.busy && self.page == Page::Reset => {
                self.sent_to = None;
                self.go(Page::Changed);
            }
            Recovery::Instance(facts) if self.busy && self.probing => {
                let setup = facts.setup;
                let pending = self.pending.take();
                self.facts = Some(facts);
                self.go(if setup { Page::Setup } else { Page::SignIn });
                if let Some(msg) = pending {
                    self.error(&msg);
                }
            }
            Recovery::Invite(preview) if self.busy && self.inviting => {
                self.preview = Some(preview);
                self.go(Page::Invite);
            }
            Recovery::Redeem if self.busy && self.page == Page::SignIn && !self.inviting => {
                self.go(Page::Redeem)
            }
            // The person went back meanwhile: the answer is about a form
            // that is no longer on screen.
            _ => {}
        }
    }

    /// Accepts a step only while one is awaited, or on a fresh overlay that
    /// settings opened for it.
    fn awaiting(&self) -> bool {
        self.busy || self.fresh || self.second_step()
    }

    pub fn enrollment(&mut self, state: Enrollment) {
        if !self.awaiting() {
            return;
        }
        self.owner_exists();
        if let Enrollment::Choose {
            recovery, account, ..
        } = &state
        {
            self.operator_reset = *recovery;
            account.clone_into(&mut self.account);
            self.trust = None;
            self.remember = false;
        }
        self.ways.clear();
        self.key_available = false;
        self.code_page = 0;
        self.saved = false;
        self.enrollment = Some(state);
        self.go(Page::Enroll);
    }
    pub fn challenge_with_key(&mut self, ways: Vec<Way>) {
        if !self.awaiting() {
            return;
        }
        let codes = ways.iter().any(|w| w.kind != WayKind::Recovery);
        self.challenge(ways);
        self.key_available = true;
        if !codes {
            // A passkey-only account starts at the passkey.
            self.way = self.ways.len();
            self.focus.focused = Some(Id::Passkey);
        }
    }
    pub fn challenge(&mut self, ways: Vec<Way>) {
        if !self.awaiting() {
            return;
        }
        self.owner_exists();
        self.enrollment = None;
        self.ways = ways;
        self.key_available = false;
        self.way = 0;
        self.trust = None;
        self.remember = false;
        self.go(Page::Challenge);
    }
    /// The step on screen may remember this device for `days`; `known` adds
    /// the web's button that answers with the device already remembered.
    pub fn trusted_device(&mut self, days: u32, known: bool) {
        if !self.second_step() {
            return;
        }
        self.trust = Some((days, known));
        self.access_scope = accessibility::fresh_scope();
    }
    pub fn challenge_message(&mut self, message: &str) {
        if !self.second_step() {
            return;
        }
        self.busy = false;
        wipe(self.draft_mut(Field::Code));
        wipe(self.draft_mut(Field::Pin));
        if message == language::worker_message(stellarr_client::CODE_SENT) {
            self.notice = message.to_owned();
            self.problem = None;
        } else {
            self.notice.clear();
            self.problem = (!message.is_empty()).then(|| (Some(Field::Code), message.to_owned()));
        }
        self.focus = Focus {
            focused: self.first_field(),
            ..Default::default()
        };
    }
    /// The owner's account and server exist; the last setup step shows the
    /// first invite until the owner moves on.
    pub fn founded(&mut self, link: Option<String>) {
        // A second step the instance asked for may come between.
        if self.busy && matches!(self.page, Page::Server | Page::Challenge | Page::Enroll) {
            self.owner_exists();
            self.enrollment = None;
            self.ways.clear();
            self.key_available = false;
            self.link = link;
            self.go(Page::Founded);
        }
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
        self.go(Page::Failed);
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
        if self.second_step() || matches!(self.page, Page::Changed | Page::Founded) {
            self.enrollment = None;
            self.ways.clear();
            self.key_available = false;
            self.go(self.home());
        }
        // A refused server name keeps the owner's password for the retry.
        if self.page == Page::Server {
            self.shown = false;
        } else {
            self.clear_secrets();
        }
        self.busy = false;
        self.browser = false;
        self.inviting = false;
        self.probing = false;
        self.notice.clear();
        self.problem = match refusal {
            Some((_, field, text)) => Some((field, text.to_owned())),
            None => (!msg.is_empty()).then(|| (None, msg.to_owned())),
        };
        if let Some((Some(field), _)) = self.problem.as_ref().map(|(f, m)| (*f, m)) {
            self.focus = Focus {
                focused: Some(Id::Field(field)),
                ..Default::default()
            };
            self.reveal(Id::Field(field));
            return;
        }
        let hits = self.layout().0;
        self.focus = Focus {
            focused: hits
                .iter()
                .find(|h| matches!(h.id, Id::Field(f) if self.value(f).is_empty()))
                .map(|h| h.id)
                .or(self.first_field()),
            ..Default::default()
        };
    }

    pub fn cursor(&self) -> Cursor {
        match self.focus.hovered {
            Some(Id::Field(f)) if f != Field::Code || self.code_is_text() => Cursor::Text,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        }
    }
    /// A recovery code is typed as text; other second-step codes fill cells.
    fn code_is_text(&self) -> bool {
        self.page == Page::Challenge
            && self
                .ways
                .get(self.way)
                .is_some_and(|w| w.kind == WayKind::Recovery)
    }

    /// The text shown in a field and the caret's byte index in it.
    fn shown_value(&self, f: Field) -> (String, usize) {
        let d = self.draft(f);
        if f.secret() && !(f.revealable() && self.shown) {
            let n = d.body[..d.caret].chars().count();
            ("•".repeat(d.body.chars().count()), n * '•'.len_utf8())
        } else {
            (d.body.clone(), d.caret)
        }
    }
    fn input<'a>(&self, f: Field, shown: &'a (String, usize), placeholder: &'a str) -> Input<'a> {
        let id = Id::Field(f);
        Input {
            id,
            value: &shown.0,
            caret: (self.focus.focused == Some(id) && !self.busy).then_some(shown.1),
            placeholder,
            invalid: self.problem.as_ref().is_some_and(|(p, _)| *p == Some(f)),
            lead: match f {
                Field::Username => Some("@"),
                Field::Text => Some("#"),
                _ => None,
            },
            toggle: f.revealable().then(|| {
                if self.shown {
                    web!("auth.password.hideShort")
                } else {
                    web!("auth.password.showShort")
                }
            }),
            reveal: match (f, self.shown) {
                (Field::Recovery, true) => tr!(
                    "Ukryj kod odzyskiwania",
                    "Hide recovery code",
                    "Wiederherstellungscode ausblenden"
                ),
                (Field::Recovery, false) => tr!(
                    "Pokaż kod odzyskiwania",
                    "Show recovery code",
                    "Wiederherstellungscode anzeigen"
                ),
                (_, true) => web!("auth.password.hide"),
                (_, false) => web!("auth.password.show"),
            },
        }
    }

    pub fn ime_position(&self) -> Option<(i32, i32)> {
        let Some(Id::Field(f)) = self.focus.focused else {
            return None;
        };
        if self.busy || f.secret() || (f == Field::Code && !self.code_is_text()) {
            return None;
        }
        let r = self.rect(Id::Field(f))?;
        let shown = self.shown_value(f);
        let input = self.input(f, &shown, "");
        let inner = pen::inner(r, input.lead, input.toggle);
        let x = inner.x - pen::shift(&shown.0, shown.1, inner.width)
            + caret_x(&shown.0, 15, shown.1) as i32;
        Some((x, inner.y + 22))
    }

    fn place_caret(&mut self, f: Field) {
        let Some(r) = self.rect(Id::Field(f)) else {
            return;
        };
        if f == Field::Code && !self.code_is_text() {
            let d = self.draft_mut(f);
            d.caret = d.body.len();
            return;
        }
        let shown = self.shown_value(f);
        let input = self.input(f, &shown, "");
        let inner = pen::inner(r, input.lead, input.toggle);
        let origin = inner.x - pen::shift(&shown.0, shown.1, inner.width);
        let at = caret_at(
            &shown.0,
            15,
            self.pointer.saturating_sub(origin).max(0) as u32,
        );
        let masked = f.secret() && !(f.revealable() && self.shown);
        let d = self.draft_mut(f);
        d.anchor = None;
        d.caret = if masked {
            d.body
                .char_indices()
                .nth(at / '•'.len_utf8())
                .map_or(d.body.len(), |(n, _)| n)
        } else {
            at
        };
    }

    fn rect(&self, id: Id) -> Option<Rect> {
        self.layout()
            .0
            .into_iter()
            .find(|h| h.id == id)
            .map(|h| h.rect)
    }
    fn hit(&self, x: i32, y: i32) -> Option<Id> {
        self.layout()
            .0
            .into_iter()
            .rev()
            .find(|h| h.rect.contains(x, y))
            .map(|h| h.id)
    }
    fn reveal(&mut self, id: Id) {
        let Some(r) = self.rect(id) else { return };
        let h = self.h as i32;
        if r.y < 16 {
            self.scroll -= 16 - r.y;
        } else if r.y + r.height as i32 > h - 16 {
            self.scroll += r.y + r.height as i32 - (h - 16);
        }
        self.scroll = self.scroll.clamp(0, self.max_scroll());
    }

    pub fn event(&mut self, event: Event) -> Option<LoginAction> {
        self.fresh = false;
        if matches!(event, Event::Blur) {
            // The focused field keeps the keyboard for the return.
            self.focus.hovered = None;
            self.focus.pressed = None;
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
            Event::Move(x, y) => {
                self.pointer = x;
                self.focus.hovered = self.hit(x, y);
            }
            Event::Leave => self.focus.hovered = None,
            Event::Scroll(delta) => {
                self.scroll = (self.scroll + delta as i32).clamp(0, self.max_scroll());
                self.focus.hovered = None;
            }
            Event::Down => {
                self.focus.press();
                if let Some(Id::Field(f)) = self.focus.focused {
                    self.place_caret(f);
                }
            }
            Event::Up => {
                let id = self.focus.release()?;
                if !matches!(id, Id::Field(_)) {
                    return self.activate(id);
                }
            }
            Event::Tab { reverse } => {
                let hits = self.layout().0;
                let at = self
                    .focus
                    .focused
                    .and_then(|f| hits.iter().position(|h| h.id == f));
                let n = hits.len();
                let next = match (at, reverse) {
                    _ if n == 0 => None,
                    (None, false) => Some(0),
                    (None, true) => Some(n - 1),
                    (Some(i), false) => Some((i + 1) % n),
                    (Some(i), true) => Some((i + n - 1) % n),
                };
                self.focus.focused = next.map(|i| hits[i].id);
                if let Some(id) = self.focus.focused {
                    if let Id::Field(f) = id {
                        let d = self.draft_mut(f);
                        d.caret = d.body.len();
                        d.anchor = None;
                    }
                    self.reveal(id);
                }
            }
            Event::Key(Key::Enter) => {
                return match self.focus.focused {
                    Some(id) if !matches!(id, Id::Field(_)) => self.activate(id),
                    Some(Id::Field(Field::Invite)) if self.page == Page::SignIn => {
                        self.activate(Id::Invite)
                    }
                    _ => self.activate(Id::Submit),
                };
            }
            Event::Key(key) => {
                let Some(Id::Field(f)) = self.focus.focused else {
                    return None;
                };
                if self.busy {
                    return None;
                }
                if f == Field::Code && !self.code_is_text() {
                    if matches!(key, Key::Backspace) {
                        let d = self.draft_mut(f);
                        d.body.pop();
                        d.caret = d.body.len();
                    }
                } else {
                    self.draft_mut(f).edit(key);
                }
                self.edited(f);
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
        if f == Field::Code && !self.code_is_text() {
            let d = self.draft_mut(f);
            let room = 6usize.saturating_sub(d.body.len());
            d.body.push_str(&check::digits(&value, room));
            d.caret = d.body.len();
            self.problem = None;
            // Six digits are checked as soon as the last one lands, once.
            return if self.value(f).len() == 6 {
                self.activate(Id::Submit)
            } else {
                None
            };
        }
        if self.value(f).len() + value.len() > 4096 {
            self.problem = Some((
                Some(f),
                tr!("Za długi tekst", "Text too long", "Text zu lang").into(),
            ));
            return None;
        }
        self.draft_mut(f).insert(&value);
        self.edited(f);
        None
    }

    /// Typing clears the message about the field and keeps the suggested
    /// username following the display name until it is typed by hand.
    fn edited(&mut self, f: Field) {
        if self
            .problem
            .as_ref()
            .is_some_and(|(p, _)| p.is_none_or(|p| p == f))
        {
            self.problem = None;
        }
        self.notice.clear();
        match f {
            Field::Display if !self.named => {
                let suggestion = check::suggest_username(self.value(Field::Display));
                self.set(Field::Username, &suggestion);
            }
            Field::Username => self.named = !self.value(Field::Username).is_empty(),
            _ => {}
        }
    }

    fn escape(&mut self) -> Option<LoginAction> {
        if self.instead() {
            return None;
        }
        // Saved codes and a founded server have no way back.
        if (matches!(self.enrollment, Some(Enrollment::Save(_))) && self.page == Page::Enroll)
            || self.page == Page::Founded
        {
            return None;
        }
        if self.busy || self.second_step() {
            let page = if self.second_step() {
                self.home()
            } else {
                self.page
            };
            self.enrollment = None;
            self.ways.clear();
            self.key_available = false;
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
            Page::Reset if self.sent_to.is_none() => self.go(Page::Forgot),
            Page::Server => self.go(Page::Setup),
            Page::Invite => {
                self.preview = None;
                self.go(Page::SignIn)
            }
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
            Id::Demo => Some(LoginAction::Demo),
            Id::Show => {
                self.shown = !self.shown;
                if !self.shown {
                    stellarr_ui::text::clear_cache();
                }
                None
            }
            Id::Cancel => self.escape(),
            Id::Change => {
                // Nothing at this address is waited for any longer.
                let waited = self.busy || self.instead();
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
            Id::Copy => {
                let text = match (&self.page, &self.enrollment) {
                    // A loopback link is shared as its code, as shown.
                    (Page::Founded, _) => {
                        let link = self.link.as_deref()?;
                        check::local_invite(link).unwrap_or_else(|| link.to_owned())
                    }
                    (_, Some(Enrollment::Save(codes))) => {
                        return Some(LoginAction::Copy(self.codes_text(codes)));
                    }
                    (_, Some(Enrollment::Enter(Some(key), _))) => key.reveal().to_owned(),
                    _ => return None,
                };
                Some(LoginAction::Copy(Secret::new(text)))
            }
            Id::Download => {
                let Some(Enrollment::Save(codes)) = &self.enrollment else {
                    return None;
                };
                Some(LoginAction::Download {
                    name: self.codes_file(),
                    text: self.codes_text(codes),
                })
            }
            Id::Forgot => {
                let identifier = self.value(Field::Identifier).trim().to_owned();
                if identifier.contains('@') && self.value(Field::Email).is_empty() {
                    self.set(Field::Email, &identifier);
                }
                self.go(Page::Forgot);
                None
            }
            Id::Mail => {
                self.sent_to = None;
                self.go(Page::Reset);
                None
            }
            Id::Back => {
                let page = match self.page {
                    Page::Reset => Page::Forgot,
                    Page::Server => Page::Setup,
                    _ => self.home(),
                };
                self.sent_to = None;
                self.go(page);
                None
            }
            Id::Owner => {
                self.go(Page::Setup);
                None
            }
            Id::Home => {
                self.sent_to = None;
                // From registration, signing in still joins the invite.
                if self.page == Page::Register {
                    self.remember_invite();
                }
                self.preview = None;
                self.go(self.home());
                None
            }
            Id::Invite => self.invite(),
            Id::Saved => {
                self.saved = !self.saved;
                None
            }
            Id::Keep => {
                if !self.busy {
                    self.keep = !self.keep;
                }
                None
            }
            Id::Remember if self.trust.is_some() => {
                self.remember = !self.remember;
                Some(LoginAction::Enroll(Enroll::Remember(self.remember)))
            }
            Id::Trusted if matches!(self.trust, Some((_, true))) => {
                self.busy = true;
                self.problem = None;
                self.notice.clear();
                Some(LoginAction::Enroll(Enroll::Trusted))
            }
            Id::Remember | Id::Trusted => None,
            Id::Way(i) if self.page == Page::Enroll => self.choose(i),
            Id::Way(i) => {
                self.way = i;
                self.problem = None;
                self.notice.clear();
                wipe(self.draft_mut(Field::Code));
                self.access_scope = accessibility::fresh_scope();
                self.scroll = 0;
                self.focus.focused = self.first_field();
                None
            }
            Id::Send => {
                self.busy = true;
                self.problem = None;
                self.notice.clear();
                Some(LoginAction::SendEmail(self.way))
            }
            Id::Passkey if self.page == Page::Challenge => {
                self.busy = true;
                self.problem = None;
                Some(LoginAction::Enroll(Enroll::Passkey))
            }
            Id::Passkey => {
                self.clear_secrets();
                self.busy = true;
                self.problem = None;
                // A second Enter must not cancel what the first one sent.
                self.focus.focused = None;
                Some(LoginAction::Connect {
                    access: Access::Passkey,
                    origin: self.origin.clone(),
                    username: String::new(),
                    password: String::new(),
                })
            }
            Id::Provider(i) => {
                let provider = self.facts.as_ref()?.providers.get(i)?.clone();
                self.problem = None;
                if self.page == Page::Register {
                    // The account is made in the browser, which keeps the
                    // provider's answer; the app signs in once it exists.
                    // The web keeps an invite per tab, so the browser asks
                    // for the link again.
                    self.notice = tr_fmt!(
                        "W przeglądarce wybierz „Mam link zaproszenia” i wklej link, aby dokończyć zakładanie konta. Potem zaloguj się tutaj przez {}.",
                        "In the browser, choose “I have an invite link” and paste the link to finish creating the account. Then log in here with {}.",
                        "Wählen Sie im Browser „Ich habe einen Einladungslink“ und fügen Sie den Link ein, um die Registrierung abzuschließen. Melden Sie sich dann hier mit {} an.",
                        provider.name
                    );
                    return Some(LoginAction::Open(provider.sign_up_url(&self.origin)));
                }
                self.clear_secrets();
                self.busy = true;
                self.browser = true;
                // A second Enter must not cancel what the first one sent.
                self.focus.focused = None;
                Some(LoginAction::Connect {
                    access: Access::Provider {
                        login: provider.login,
                        join: self.joining.as_ref().map(|(code, _)| code.clone()),
                    },
                    origin: self.origin.clone(),
                    username: String::new(),
                    password: String::new(),
                })
            }
            Id::Submit => self.submit(),
        }
    }

    fn fail(&mut self, field: Field, message: &str) -> Option<LoginAction> {
        self.problem = Some((Some(field), message.to_owned()));
        self.focus.focused = Some(Id::Field(field));
        self.reveal(Id::Field(field));
        None
    }

    fn invite(&mut self) -> Option<LoginAction> {
        if !self.invite_open {
            self.invite_open = true;
            self.focus.focused = Some(Id::Field(Field::Invite));
            self.reveal(Id::Submit);
            self.reveal(Id::Field(Field::Invite));
            return None;
        }
        match check::invite_code(self.value(Field::Invite)) {
            Some(code) => {
                self.set(Field::Invite, &code);
                self.clear_secrets();
                self.busy = true;
                self.inviting = true;
                self.problem = None;
                self.focus.focused = None;
                Some(LoginAction::Connect {
                    access: Access::Invite { code },
                    origin: self.origin.clone(),
                    username: String::new(),
                    password: String::new(),
                })
            }
            None => self.fail(Field::Invite, web!("auth.invite.notALink")),
        }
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
                            "Gib die Serveradresse ein."
                        ),
                    );
                }
                if !origin.contains("://") {
                    origin.insert_str(0, "https://");
                }
                self.origin = origin;
                self.probe()
            }
            Page::Offline | Page::Failed => self.probe(),
            // Trust is given only by its own button, never by a stray Enter,
            // and nor is an app that stopped left by one.
            Page::Certificate | Page::Loading | Page::Stopped(_) => None,
            Page::SignIn => {
                let username = self.value(Field::Identifier).trim().to_owned();
                if username.is_empty() {
                    return self.fail(Field::Identifier, web!("auth.login.missing"));
                }
                if self.value(Field::Password).is_empty() {
                    return self.fail(Field::Password, web!("auth.login.missing"));
                }
                let access = match &self.joining {
                    Some((code, _)) => Access::Join { code: code.clone() },
                    None => Access::Password,
                };
                self.request(access, username)
            }
            Page::Invite => {
                if matches!(self.preview, Some(Some(_))) {
                    self.go(Page::Register);
                } else {
                    self.preview = None;
                    self.go(self.home());
                }
                None
            }
            Page::Server => self.found(),
            Page::Founded => {
                self.busy = true;
                self.focus.focused = None;
                Some(LoginAction::Enroll(Enroll::Acknowledge))
            }
            Page::Redeem => {
                if self.value(Field::Recovery).trim().is_empty() {
                    return self.fail(Field::Recovery, web!("auth.mfa.codeMissing"));
                }
                let credential = Secret::new(self.take(Field::Recovery).trim().to_owned());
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
                if !check::valid_email(&email) {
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
                let token = Secret::new(self.take(Field::Token));
                self.request(Access::Reset { token }, String::new())
            }
            Page::Changed => {
                self.go(Page::SignIn);
                None
            }
            Page::Challenge if self.way >= self.ways.len() => self.activate(Id::Passkey),
            Page::Challenge => {
                let code = self.value(Field::Code).trim().to_owned();
                if code.is_empty() {
                    return self.fail(Field::Code, web!("auth.mfa.codeMissing"));
                }
                wipe(self.draft_mut(Field::Code));
                self.busy = true;
                self.problem = None;
                self.notice.clear();
                Some(LoginAction::Verify(self.way, code))
            }
            Page::Enroll => self.enroll(),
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
        self.busy = true;
        self.probing = true;
        self.problem = None;
        self.facts = None;
        self.focus.focused = None;
        Some(LoginAction::Connect {
            access,
            origin: self.origin.clone(),
            username: String::new(),
            password: String::new(),
        })
    }

    /// The second setup step: the first server, checked like the web form.
    fn found(&mut self) -> Option<LoginAction> {
        if !check::password_length(self.value(Field::Password)) {
            self.go(Page::Setup);
            return self.fail(Field::Password, web!("auth.password.length"));
        }
        let name = self.value(Field::Server).trim().to_owned();
        if name.is_empty() || name.encode_utf16().count() > 80 {
            return self.fail(Field::Server, web!("auth.setup.invalidName"));
        }
        let description = self.value(Field::About).trim().to_owned();
        if description.encode_utf16().count() > 280 {
            return self.fail(Field::About, web!("auth.setup.serverRefused"));
        }
        let text = check::channel(self.value(Field::Text));
        if !check::valid_channel(&text) {
            return self.fail(Field::Text, web!("auth.setup.invalidChannel"));
        }
        let voice = self.voice.then(|| check::channel(self.value(Field::Voice)));
        if let Some(voice) = &voice {
            if !check::valid_channel(voice) {
                return self.fail(Field::Voice, web!("auth.setup.invalidChannel"));
            }
            if *voice == text {
                return self.fail(Field::Voice, web!("auth.setup.collision"));
            }
        }
        let access = Access::Found {
            email: self.value(Field::Email).trim().to_owned(),
            display_name: self.value(Field::Display).trim().to_owned(),
            code: Secret::new(self.value(Field::Setup).trim().to_owned()),
            server: Box::new(Plan {
                name,
                description,
                text,
                voice,
            }),
        };
        let username = self.value(Field::Username).trim().to_owned();
        // The password stays for a retry after a refused server name.
        let password = self.value(Field::Password).to_owned();
        self.send(access, username, password)
    }

    /// Remembers the previewed invite, so signing in joins its server.
    fn remember_invite(&mut self) {
        if let Some(Some(invite)) = self.preview.take() {
            let code = self.value(Field::Invite).to_owned();
            self.joining = Some((code, invite.server));
        }
    }

    fn request(&mut self, access: Access, username: String) -> Option<LoginAction> {
        let password = self.take(Field::Password);
        self.send(access, username, password)
    }
    fn send(&mut self, access: Access, username: String, password: String) -> Option<LoginAction> {
        self.busy = true;
        self.problem = None;
        self.notice.clear();
        self.shown = false;
        // A second Enter must not cancel what the first one sent.
        self.focus.focused = None;
        stellarr_ui::text::clear_cache();
        Some(LoginAction::Connect {
            access,
            origin: self.origin.clone(),
            username,
            password,
        })
    }

    /// The recovery codes as the web copies and saves them: a line naming
    /// the account, a blank line, then one code to a line.
    fn codes_text(&self, codes: &[Secret]) -> Secret {
        let head = if self.account.is_empty() {
            tr!(
                "Kody zapasowe Stellarr. Każdy działa jeden raz.",
                "Stellarr recovery codes. Each one works once.",
                "Stellarr-Wiederherstellungscodes. Jeder Code kann nur einmal verwendet werden."
            )
            .to_owned()
        } else {
            tr_fmt!(
                "Kody zapasowe Stellarr dla konta {}. Każdy działa jeden raz.",
                "Stellarr recovery codes for {}. Each one works once.",
                "Stellarr-Wiederherstellungscodes für {}. Jeder Code kann nur einmal verwendet werden.",
                self.account
            )
        };
        let size = head.len() + 2 + codes.iter().map(|c| c.reveal().len() + 1).sum::<usize>();
        // Sized once, so growing leaves no copy of a code behind.
        let mut text = String::with_capacity(size);
        text.push_str(&head);
        text.push('\n');
        for code in codes {
            text.push('\n');
            text.push_str(code.reveal());
        }
        text.push('\n');
        Secret::new(text)
    }
    /// The web's file name, with only safe characters of the username.
    fn codes_file(&self) -> String {
        let name: String = self
            .account
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            .collect();
        if name.is_empty() {
            "stellarr-recovery-codes.txt".into()
        } else {
            format!("stellarr-recovery-codes-{name}.txt")
        }
    }

    /// Lines of the passkey origin a narrow window has not shown yet.
    fn more_origin(&self) -> bool {
        matches!(&self.enrollment, Some(Enrollment::Key(origin))
            if wrap(origin, 13, pages::plate_width(self.geometry().w)).nth(self.code_page + 4).is_some())
    }

    fn choose(&mut self, i: usize) -> Option<LoginAction> {
        let Some(Enrollment::Choose { email, passkey, .. }) = self.enrollment else {
            return None;
        };
        let command = match i {
            0 => Enroll::Start { email: false },
            1 if passkey => Enroll::Passkey,
            2 if email => Enroll::Start { email: true },
            _ => return None,
        };
        self.busy = true;
        self.problem = None;
        Some(LoginAction::Enroll(command))
    }
    fn enroll(&mut self) -> Option<LoginAction> {
        let command = match self.enrollment.as_ref()? {
            Enrollment::Choose { .. } => return self.choose(0),
            Enrollment::Key(_) if self.more_origin() => {
                self.code_page += 4;
                return None;
            }
            Enrollment::Key(_) => Enroll::UseKey(Secret::new(self.take(Field::Pin))),
            Enrollment::Enter(..) => {
                let code = self.value(Field::Code).trim().to_owned();
                if code.is_empty() {
                    return self.fail(Field::Code, web!("auth.mfa.codeMissing"));
                }
                wipe(self.draft_mut(Field::Code));
                self.busy = true;
                self.problem = None;
                return Some(LoginAction::Verify(0, code));
            }
            Enrollment::Save(_) if !self.saved => {
                self.focus.focused = Some(Id::Saved);
                return None;
            }
            Enrollment::Save(_) => Enroll::Acknowledge,
        };
        self.busy = true;
        self.problem = None;
        Some(LoginAction::Enroll(command))
    }

    /// The page's words and its controls in the order drawn. Controls have
    /// their visible labels and fields what is typed in them, but for the
    /// secret ones. Secrets and recovery codes are password inputs; the code
    /// cells are one input named by their label.
    pub(super) fn accessible_login(&self, tree: &mut accessibility::Snapshot) {
        use accessibility::live::Kind;
        use accesskit::{Action, Live, Role, Toggled};
        self.accessible_instead(tree);
        let (hits, said) = self.reading();
        let speak = |tree: &mut accessibility::Snapshot, after: usize| {
            for (n, words) in said.iter().enumerate().filter(|(_, w)| w.after == after) {
                let (role, live) = match words.kind {
                    Kind::Heading => (Role::Heading, None),
                    Kind::Copy => (Role::Label, None),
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
                let n = said[..n].iter().filter(|w| w.kind == words.kind).count();
                tree.plain(
                    accessibility::Target::LoginWords(words.kind, n),
                    words.rect,
                    node,
                );
            }
        };
        for (i, hit) in hits.iter().enumerate() {
            speak(tree, i);
            let role = match hit.id {
                Id::Field(f) if f.secret() || (f == Field::Code && self.code_is_text()) => {
                    Role::PasswordInput
                }
                Id::Field(_) => Role::TextInput,
                Id::Saved | Id::Keep | Id::Remember => Role::CheckBox,
                Id::Voice => Role::Switch,
                _ => Role::Button,
            };
            let node = tree.control(
                accessibility::Target::Login(i),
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
            if !hit.about.is_empty() {
                node.set_description(hit.about.as_str());
            }
            if let Id::Field(f) = hit.id
                && f.read()
            {
                tree.typed(self.draft(f), accessibility::typed::Wrap::One);
            }
        }
        speak(tree, hits.len());
    }

    pub(super) fn focus_login(&mut self, i: usize) {
        if let Some(id) = self.layout().0.get(i).map(|h| h.id) {
            self.focus.focused = Some(id);
            self.focus.pressed = None;
            self.reveal(id);
        }
    }
}
