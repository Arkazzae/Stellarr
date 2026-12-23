//! The second step of a sign-in and setting one up, after the web's
//! MfaChallengeStep, MfaEnrollStep and RecoveryCodesStep, and a page of the
//! app's own: the address a passkey is about to confirm, which on the web
//! the browser shows. The settings have the same steps in a [`dialog`].
use super::*;
use crate::accessibility::live::Kind;
use controls::{Choice, Look, Pick, Spot};
use pen::{Chip, End, Tile, Under};
use stellarr_ui::text::mono;

/// The ways to set a step up, by the place of their row.
pub(crate) const APP: usize = 0;
pub(crate) const PASSKEY: usize = 1;
pub(crate) const MAIL: usize = 2;
/// Lines of an address shown at a time.
const LINES: usize = 4;

/// A second step being set up.
pub(super) struct Making {
    passkey: bool,
    mail: bool,
    way: usize,
    key: AppKey,
}
/// The key for an authenticator app, which the server makes.
enum AppKey {
    Asked,
    /// None was asked for yet, or the server made none.
    Missing,
    Made(Secret, Option<Qr>),
}
impl Making {
    pub fn way(&self) -> usize {
        self.way
    }
    pub fn secret(&self) -> Option<&Secret> {
        match &self.key {
            AppKey::Made(secret, _) => Some(secret),
            _ => None,
        }
    }
}

/// macOS lends an app no passkeys of its own: there they are on USB keys only.
const ON_MAC: bool = cfg!(target_os = "macos");

/// A passkey is asked for.
pub(super) struct Prompt {
    /// The page it was asked for on.
    from: Page,
    /// The address it confirms, and the line it is read from.
    origin: String,
    pub line: usize,
    /// The person went back, which the page that asked will say.
    closed: bool,
}

impl Login {
    /// Whether a sign-in waits for its second step.
    pub(super) fn second_step(&self) -> bool {
        let page = match &self.prompt {
            Some(prompt) => prompt.from,
            None => self.page,
        };
        matches!(page, Page::Challenge | Page::Enroll | Page::Codes)
    }
    /// Accepts a step only while one is awaited, or on a fresh overlay that
    /// settings opened for it.
    fn awaiting(&self) -> bool {
        self.busy || self.fresh || self.second_step() || self.dialog.is_some()
    }
    /// Drops everything that belongs to a second step.
    pub(super) fn forget_step(&mut self) {
        self.trust = None;
        self.remember = false;
        self.ways.clear();
        self.key_available = false;
        self.way = 0;
        self.apps.close();
        self.someone = None;
        self.mailed = false;
        self.mailing = false;
        self.until = None;
        self.making = None;
        self.prompt = None;
        self.codes.clear();
    }

    pub fn challenge_with_key(&mut self, ways: Vec<Way>) {
        self.ask_step(ways, PASSKEYS)
    }
    pub fn challenge(&mut self, ways: Vec<Way>) {
        self.ask_step(ways, false)
    }
    /// Opens on a passkey where there is one, else on the app, which needs
    /// no round trip.
    fn ask_step(&mut self, ways: Vec<Way>, key: bool) {
        if !self.awaiting() {
            return;
        }
        self.owner_exists();
        self.forget_step();
        self.go(Page::Challenge);
        let first = |kind| ways.iter().position(|w| w.kind == kind);
        self.key_available = key;
        self.way = if key {
            ways.len()
        } else {
            first(WayKind::App)
                .or(first(WayKind::Email))
                .unwrap_or_default()
        };
        self.ways = ways;
        // A mailed code is asked for before it can be typed.
        if self.kind() != Some(WayKind::Email) {
            self.focus_code();
        }
    }
    /// What confirms this step; none for a passkey.
    fn kind(&self) -> Option<WayKind> {
        self.ways.get(self.way).map(|way| way.kind)
    }
    /// Whom the step on screen is for.
    pub fn asked(&mut self, someone: Someone) {
        if self.page == Page::Challenge {
            self.someone = Some(someone);
            self.access_scope = accessibility::fresh_scope();
            self.keep_in_sight();
        }
    }
    /// The step on screen may remember this device for `days`; `known` adds
    /// the web's button that answers with the device already remembered.
    pub fn trusted_device(&mut self, days: u32, known: bool) {
        if self.second_step() {
            self.trust = Some((days, known));
            self.access_scope = accessibility::fresh_scope();
            self.keep_in_sight();
        }
    }
    /// A code was mailed, or was asked for too soon; another may be in
    /// `wait` seconds.
    pub fn mailed(&mut self, sent: bool, wait: u32) {
        if !self.second_step() {
            return;
        }
        if !sent {
            let message = tr_fmt!(
                "Następny kod możesz wysłać za {} s.",
                "You can send another code in {} s.",
                "Sie können einen anderen Code in {} s senden.",
                wait
            );
            return self.challenge_message(&message);
        }
        self.answered();
        self.mailed = true;
        self.until = Some(Instant::now() + Duration::from_secs(wait.into()));
        if self.page == Page::Challenge {
            self.focus_code();
        } else {
            // The keyboard stays with the button, which counts down now: Tab
            // goes on to what has come under it.
            let came = [Field::Method, Field::Code].map(Id::Field);
            self.onward = came.into_iter().find(|id| self.rect(*id).is_some());
        }
    }
    /// The worker answered. A code sent while a mail was on its way is still
    /// being checked after the mail's answer.
    fn answered(&mut self) {
        if !std::mem::take(&mut self.mailing) {
            self.busy = false;
        }
    }
    /// Why the step was not taken; the page stays for another try.
    pub fn challenge_message(&mut self, message: &str) {
        if let Some(from) = self.prompt.as_ref().map(|prompt| prompt.from) {
            self.prompt = None;
            self.go(from);
        } else if !self.second_step() && self.page != Page::Provider {
            return;
        }
        self.answered();
        // A refused code goes, so the next one can be typed at once. The
        // code of a new step stays, as on the web.
        if self.page == Page::Challenge {
            wipe(self.draft_mut(Field::Code));
        }
        if let Some(making) = &mut self.making
            && matches!(making.key, AppKey::Asked)
        {
            making.key = AppKey::Missing;
        }
        self.problem = (!message.is_empty()).then(|| (None, message.to_owned()));
        self.focus_code();
    }
    /// Puts the caret where the code goes, on a page that takes one.
    fn focus_code(&mut self) {
        let id = Id::Field(Field::Code);
        if self.rect(id).is_some() {
            self.focus.focused = Some(id);
            self.reveal(id);
        }
    }

    /// A step to set up. It opens on the app, whose key is asked for.
    pub fn enrollment(&mut self, state: Enrollment) -> Option<LoginAction> {
        if !self.awaiting() {
            return None;
        }
        self.owner_exists();
        match state {
            Enrollment::Choose {
                email,
                passkey,
                recovery,
                account,
            } => {
                self.operator_reset = recovery;
                self.account = account;
                self.forget_step();
                let passkey = passkey && PASSKEYS;
                // The settings open on the way that was pressed there.
                let way = match self.dialog.as_ref().map(|d| d.first) {
                    Some(PASSKEY) if passkey => PASSKEY,
                    Some(MAIL) if email => MAIL,
                    _ => APP,
                };
                let key = if way == APP {
                    AppKey::Asked
                } else {
                    AppKey::Missing
                };
                self.making = Some(Making {
                    passkey,
                    mail: email,
                    way,
                    key,
                });
                self.go(Page::Enroll);
                return (way == APP).then_some(LoginAction::Enroll(Enroll::Start { email: false }));
            }
            Enrollment::Key(origin) => {
                self.prompt = Some(Prompt {
                    from: self.page,
                    origin,
                    line: 0,
                    closed: false,
                });
                self.go(Page::Key);
                self.focus.focused = self
                    .rect(Id::Field(Field::Pin))
                    .map(|_| Id::Field(Field::Pin));
            }
            Enrollment::Again(why) => {
                // Given up meanwhile, which its own answer will say.
                if self.prompt.as_ref().is_some_and(|prompt| !prompt.closed) {
                    self.answered();
                    wipe(self.draft_mut(Field::Pin));
                    self.problem = Some((None, language::worker_message(why).to_owned()));
                    let pin = Id::Field(Field::Pin);
                    if self.rect(pin).is_some() {
                        self.focus.focused = Some(pin);
                        self.reveal(pin);
                    }
                }
            }
            Enrollment::Enter(secret, qr) => {
                if let Some(making) = &mut self.making {
                    making.key = AppKey::Made(secret, qr);
                    self.access_scope = accessibility::fresh_scope();
                }
            }
            Enrollment::Save(codes) => {
                self.saved = false;
                self.codes = codes;
                self.go(Page::Codes);
            }
        }
        None
    }

    /// Takes another way to confirm, or to set a step up.
    pub(super) fn choose(&mut self, i: usize) -> Option<LoginAction> {
        self.problem = None;
        wipe(self.draft_mut(Field::Code));
        self.access_scope = accessibility::fresh_scope();
        // The row that was pressed is not among the others any more.
        self.focus.focused = None;
        self.onward = None;
        let mut ask = None;
        if let Some(making) = &mut self.making {
            making.way = i;
            self.copied = false;
            // The web makes a new key for each visit as well.
            if i == APP && !matches!(making.key, AppKey::Asked) {
                making.key = AppKey::Asked;
                ask = Some(LoginAction::Enroll(Enroll::Start { email: false }));
            }
        } else {
            self.way = i;
            self.focus_code();
        }
        self.rest();
        self.scroll = self.scroll.min(self.max_scroll());
        ask
    }
    /// Hands `use_it` the list of authenticator apps, where it is on screen.
    fn with_apps<T>(&self, use_it: impl FnOnce(&Spot) -> T) -> Option<T> {
        let field = self.rect(Id::Apps)?;
        let names = self.apps().map(|i| Choice::new(&self.ways[i].name));
        Some(use_it(&Spot {
            field,
            choices: &names.collect::<Vec<_>>(),
            chosen: self.apps().position(|i| i == self.way),
            screen: self.screen(),
            pointer: Some(self.pointer),
        }))
    }
    /// Whether the list of apps took the event: while it is open it has
    /// every one first, and closed its keys.
    pub(super) fn app_list(&mut self, event: &Event) -> bool {
        if self.busy || !(self.apps.is_open() || self.focus.focused == Some(Id::Apps)) {
            return false;
        }
        let now = self.clock();
        let mut list = std::mem::take(&mut self.apps);
        let pick = self.with_apps(|at| list.event(event, at, now));
        let Some(pick) = pick else {
            return false;
        };
        self.apps = list;
        if let Pick::Chosen(n) = pick {
            let way = self.apps().nth(n);
            self.way = way.unwrap_or(self.way);
        }
        pick != Pick::Ignored
    }
    /// The open list, over everything else.
    pub(super) fn draw_apps(&self, s: &mut Surface, kit: &controls::Kit) {
        if self.apps.is_open() {
            self.with_apps(|at| kit.list(s, &self.apps, at));
        }
    }
    pub(super) fn apps(&self) -> impl Iterator<Item = usize> {
        let ways = self.ways.iter().enumerate();
        ways.filter(|(_, way)| way.kind == WayKind::App)
            .map(|(i, _)| i)
    }

    /// Sends `command` and waits for what comes of it.
    pub(super) fn step(&mut self, command: Enroll) -> LoginAction {
        self.sending();
        LoginAction::Enroll(command)
    }
    /// Sends the code typed for the way at `index`.
    pub(super) fn verify(&mut self, index: usize) -> Option<LoginAction> {
        let code = self.value(Field::Code).trim().to_owned();
        if code.is_empty() {
            return self.fail(Field::Code, web!("auth.mfa.codeMissing"));
        }
        self.sending();
        Some(LoginAction::Verify(index, code))
    }
    pub(super) fn enroll(&mut self) -> Option<LoginAction> {
        let making = self.making.as_mut()?;
        match (making.way, &making.key) {
            (PASSKEY, _) => Some(self.step(Enroll::Passkey)),
            (MAIL, _) if !self.mailed => None,
            (MAIL, _) => self.verify(1),
            (_, AppKey::Made(..)) => self.verify(0),
            (_, AppKey::Asked) => None,
            (_, AppKey::Missing) => {
                making.key = AppKey::Asked;
                self.problem = None;
                Some(LoginAction::Enroll(Enroll::Start { email: false }))
            }
        }
    }
    /// Shows the rest of the address, then lets the key confirm it.
    pub(super) fn use_key(&mut self) -> Option<LoginAction> {
        let (_, more) = self.origin_lines(self.column());
        if more {
            self.prompt.as_mut()?.line += LINES;
            return None;
        }
        let pin = Secret::new(self.take(Field::Pin));
        Some(self.step(Enroll::UseKey(pin)))
    }
    /// Gives the passkey up; the page that asked comes back with the answer.
    pub(super) fn put_away(&mut self) -> Option<LoginAction> {
        let prompt = self.prompt.as_mut()?;
        if std::mem::replace(&mut prompt.closed, true) {
            return None;
        }
        Some(self.step(Enroll::Cancel))
    }
    /// The lines of the address on screen in a column `w` wide, and whether
    /// more follow.
    pub(super) fn origin_lines(&self, w: u32) -> (Vec<&str>, bool) {
        let Some(prompt) = &self.prompt else {
            return Default::default();
        };
        let mut lines = mono::wrap(&prompt.origin, 13, pen::plate_room(w)).skip(prompt.line);
        let shown = lines.by_ref().take(LINES).collect();
        (shown, lines.next().is_some())
    }

    /// The recovery codes as the web copies and saves them: a line naming
    /// the account, a blank line, then one code to a line.
    pub(super) fn codes_text(&self) -> Secret {
        let codes = &self.codes;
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
    pub(super) fn codes_file(&self) -> String {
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

    pub(super) fn challenge_page(&self, p: &mut Pen) {
        let way = self.ways.get(self.way);
        let address = |way: &Way| way.address.clone().unwrap_or_else(|| way.name.clone());
        let email = tr_fmt!(
            "Wyślemy 6 cyfr na adres {}. Sprawdzamy je od razu po ostatniej cyfrze.",
            "We will send 6 digits to {}. They are checked as soon as you type the last one.",
            "Wir werden 6 Ziffern an {} senden. Sie werden überprüft, sobald Sie die letzte eingeben.",
            way.map(address).unwrap_or_default()
        );
        let (title, description) = match self.kind() {
            None => (web!("auth.mfa.passkeyTitle"), key_from()),
            Some(WayKind::App) => (web!("auth.mfa.totpTitle"), web!("auth.mfa.totpDescription")),
            Some(WayKind::Email) => (web!("auth.mfa.emailTitle"), email.as_str()),
            Some(WayKind::Recovery) => (
                web!("auth.mfa.recoveryTitle"),
                web!("auth.mfa.recoveryDescription"),
            ),
        };
        self.header(p, title, description);
        if let Some(someone) = &self.someone {
            p.chip(Chip {
                tile: Tile::Face {
                    name: &someone.display_name,
                    color: pen::face_color(&someone.avatar_color, &someone.username),
                    small: false,
                },
                name: &someone.display_name,
                stand_in: false,
                under: Under::Login(&format!("@{}", someone.username)),
                end: Some(End::Mini(Id::Cancel, web!("auth.mfa.notMe"))),
                preview: false,
            });
            p.part();
        }
        // A device the instance remembers answers first.
        if let Some((_, true)) = self.trust {
            let known = web!("auth.mfa.useTrustedDevice");
            p.button(Id::Trusted, known, Look::Plain, None);
            p.part();
            p.divider(web!("auth.mfa.orCode"));
            p.part();
        }
        if self.kind() == Some(WayKind::App) && self.apps().count() > 1 {
            p.label(web!("auth.mfa.app"), None, None);
            p.select(Id::Apps, way.map_or("", |way| &way.name));
            p.space(16);
        }
        if self.kind() == Some(WayKind::Email) {
            self.send_button(p);
        }
        // Above the code, which goes as soon as its last digit is in.
        self.remember_box(p);
        match self.kind() {
            None => {}
            Some(WayKind::Recovery) => {
                self.field(p, Field::Code, web!("auth.mfa.recoveryCode"), "", None)
            }
            Some(kind) => {
                self.code(p);
                if kind == WayKind::Email && self.mailed {
                    p.done(web!("auth.mfa.emailSent"));
                    p.space(16);
                }
            }
        }
        self.problem(p);
        let submit = match self.kind() {
            None => web!("auth.mfa.usePasskey"),
            Some(_) => web!("auth.mfa.submit"),
        };
        self.primary(p, submit, web!("auth.mfa.pending"));

        let mut rows = Vec::new();
        if self.key_available {
            rows.push(row(self.ways.len(), "key", key_name(), key_detail()));
        }
        // One row to a kind: several apps are chosen from above the code.
        for (kind, icon) in [
            (WayKind::App, "mobile"),
            (WayKind::Email, "mail"),
            (WayKind::Recovery, "list"),
        ] {
            let Some(i) = self.ways.iter().position(|way| way.kind == kind) else {
                continue;
            };
            let (name, detail) = match kind {
                WayKind::App => (
                    web!("auth.mfa.wayTotp"),
                    web!("auth.mfa.wayTotpDetail").into(),
                ),
                WayKind::Email => (
                    web!("auth.mfa.wayEmail"),
                    tr_fmt!(
                        "Na adres {}",
                        "Sent to {}",
                        "Gesendet an {}",
                        address(&self.ways[i])
                    ),
                ),
                WayKind::Recovery => (
                    web!("auth.mfa.wayRecovery"),
                    web!("auth.mfa.wayRecoveryDetail").into(),
                ),
            };
            rows.push((Id::Way(i), icon, name, detail));
        }
        // The way on screen is no other way.
        let own = match self.kind() {
            None => self.ways.len(),
            Some(kind) => {
                let first = self.ways.iter().position(|way| way.kind == kind);
                first.unwrap_or_default()
            }
        };
        rows.retain(|row| row.0 != Id::Way(own));
        others(p, web!("auth.mfa.otherWays"), &rows);
        if self.someone.is_none() {
            self.leave_link(p);
        }
    }
    fn leave_link(&self, p: &mut Pen) {
        p.part();
        let label = if self.dialog.is_some() {
            web!("common.cancel")
        } else {
            web!("auth.mfa.cancel")
        };
        p.link(Id::Cancel, label);
    }
    fn code(&self, p: &mut Pen) {
        let value = self.value(Field::Code);
        let invalid = self.invalid(Field::Code);
        p.cells(
            Id::Field(Field::Code),
            web!("auth.mfa.code"),
            value,
            invalid,
        );
        p.space(16);
    }
    /// Mails a code, and counts down to when another may be.
    fn send_button(&self, p: &mut Pen) {
        let wait = self.wait();
        let label = if wait > 0 {
            tr_fmt!(
                "Ponowna wysyłka za {} s",
                "Send again in {} s",
                "Schicken Sie wieder in {} s",
                wait
            )
        } else if self.mailed {
            web!("auth.mfa.resendEmail").into()
        } else {
            web!("auth.mfa.sendEmail").into()
        };
        let off = self.busy || wait > 0;
        p.button_off(Id::Send, &label, Look::Plain, None, off);
        p.space(16);
    }
    /// The box to remember this device, when the step offers it.
    fn remember_box(&self, p: &mut Pen) {
        if let Some((days, _)) = self.trust {
            let label = tr_fmt!(
                "Nie pytaj o kod na tym urządzeniu przez {} dni",
                "Don't ask for a code on this device for {} days",
                "Auf diesem Gerät {} Tage lang nicht nach einem Code fragen",
                days
            );
            p.check(Id::Remember, &label, self.remember);
            p.space(16);
        }
    }

    pub(super) fn enroll_page(&self, p: &mut Pen) {
        let Some(making) = &self.making else {
            return;
        };
        // An operator's reset is why, when there was one.
        let (title, description) = if self.operator_reset {
            (
                web!("auth.enroll.recoveryTitle"),
                web!("auth.enroll.recoveryDescription"),
            )
        } else if self.dialog.is_some() {
            (
                web!("auth.enroll.voluntaryTitle"),
                web!("auth.enroll.voluntaryDescription"),
            )
        } else {
            (web!("auth.enroll.title"), web!("auth.enroll.description"))
        };
        self.header(p, title, description);
        let submit = match making.way {
            PASSKEY => {
                p.note(if ON_MAC {
                    tr!(
                        "Klucz dostępu zapisze się na kluczu sprzętowym USB, a nie na tym Macu ani w iCloud.",
                        "The passkey will be saved on a USB security key, not on this Mac or in iCloud.",
                        "Der Passkey wird auf einem USB-Sicherheitsschlüssel gespeichert, nicht auf diesem Mac oder in iCloud."
                    )
                } else {
                    tr!(
                        "System zapyta, gdzie zapisać klucz: na tym urządzeniu, w telefonie albo na kluczu sprzętowym.",
                        "Your system will ask where to save the passkey: on this device, on your phone or on a security key.",
                        "Ihr System fragt, wo der Passkey gespeichert werden soll: auf diesem Gerät, auf Ihrem Telefon oder auf einem Sicherheitsschlüssel."
                    )
                });
                p.space(16);
                self.method_name_field(p);
                Some(web!("auth.enroll.createPasskey"))
            }
            MAIL => {
                p.note(web!("auth.enroll.emailDescription"));
                p.space(16);
                self.send_button(p);
                self.mailed.then(|| {
                    self.method_name_field(p);
                    self.code(p);
                    p.done(web!("auth.mfa.emailSent"));
                    p.space(16);
                    web!("auth.enroll.confirm")
                })
            }
            _ => match &making.key {
                AppKey::Asked => {
                    p.checking(web!("auth.enroll.preparing"));
                    p.space(16);
                    None
                }
                // The web has no way on from here.
                AppKey::Missing => Some(web!("common.tryAgain")),
                AppKey::Made(secret, qr) => {
                    self.app_key(p, secret, qr.as_ref());
                    self.method_name_field(p);
                    self.code(p);
                    p.hint(web!("auth.enroll.codeHint"));
                    p.space(16);
                    Some(web!("auth.enroll.confirm"))
                }
            },
        };
        if submit.is_some() && !(making.way == APP && making.secret().is_none()) {
            self.remember_box(p);
        }
        self.problem(p);
        match submit {
            Some(submit) => self.primary(p, submit, web!("auth.mfa.pending")),
            None => p.space(-16),
        }
        let mut rows = Vec::new();
        if making.passkey {
            rows.push(row(PASSKEY, "key", key_name(), key_detail()));
        }
        let (name, detail) = (web!("auth.mfa.wayTotp"), web!("auth.mfa.wayTotpDetail"));
        rows.push(row(APP, "mobile", name, detail));
        // The web offers this where the instance cannot mail, too.
        if making.mail {
            let (name, detail) = (
                web!("auth.mfa.wayEmail"),
                web!("auth.enroll.wayEmailDetail"),
            );
            rows.push(row(MAIL, "mail", name, detail));
        }
        rows.retain(|row| row.0 != Id::Way(making.way));
        others(p, web!("auth.enroll.otherWays"), &rows);
        self.leave_link(p);
    }
    /// What to call the new step, which only the settings ask.
    fn method_name_field(&self, p: &mut Pen) {
        if self.dialog.is_some() {
            let hint = Some(web!("auth.enroll.nameHint"));
            self.field(p, Field::Method, web!("auth.enroll.name"), "", hint);
        }
    }
    fn app_key(&self, p: &mut Pen, secret: &Secret, qr: Option<&Qr>) {
        if let Some(qr) = qr {
            p.note(web!("auth.enroll.scan"));
            p.space(16);
            p.qr(qr, web!("auth.enroll.qrLabel"));
            p.space(16);
        }
        // "ABCD EFGH IJKL", which is easier to copy by eye than one long run.
        let groups: Vec<&str> = secret
            .reveal()
            .as_bytes()
            .chunks(4)
            .filter_map(|c| std::str::from_utf8(c).ok())
            .collect();
        let copy = if self.copied {
            web!("auth.enroll.copied")
        } else {
            web!("auth.enroll.copy")
        };
        p.key(web!("auth.enroll.key"), &groups, Id::Copy, copy);
        p.space(16);
    }

    pub(super) fn key_page(&self, p: &mut Pen) {
        self.header(
            p,
            web!("auth.mfa.passkeyTitle"),
            tr!(
                "Klucz potwierdzi tylko ten adres. Sprawdź go, zanim użyjesz klucza.",
                "The key confirms only this address. Check it before you use the key.",
                "Der Schlüssel bestätigt nur diese Adresse. Prüfen Sie sie, bevor Sie ihn verwenden."
            ),
        );
        let (lines, more) = self.origin_lines(p.w);
        let top = p.y;
        p.plate(&lines, 0);
        p.say(top, Kind::Copy, &lines.concat());
        p.space(16);
        if ON_MAC {
            p.note(tr!(
                "Podłącz klucz sprzętowy USB. Na Macu nie działa tu Touch ID ani klucze z iCloud.",
                "Plug in a USB security key. On a Mac, Touch ID and iCloud passkeys do not work here.",
                "Schließen Sie einen USB-Sicherheitsschlüssel an. Auf dem Mac funktionieren Touch ID und iCloud-Passkeys hier nicht."
            ));
            p.space(16);
        }
        if cfg!(target_os = "linux") || ON_MAC {
            let pin = tr!(
                "PIN klucza (puste dla biometrii)",
                "Key PIN (leave blank for biometrics)",
                "Schlüssel-PIN (leer für Biometrie)"
            );
            self.field(p, Field::Pin, pin, "", None);
        }
        if more {
            let more = tr!(
                "Dalsza część adresu",
                "Show more of the address",
                "Weitere Adresszeilen"
            );
            p.button(Id::Submit, more, Look::Plain, None);
        } else {
            let pending = if ON_MAC {
                tr!(
                    "Dotknij klucza, gdy miga…",
                    "Touch the key when it blinks…",
                    "Schlüssel berühren, wenn er blinkt…"
                )
            } else {
                tr!(
                    "Potwierdź na kluczu…",
                    "Confirm on your key…",
                    "Am Schlüssel bestätigen…"
                )
            };
            self.problem(p);
            self.primary(
                p,
                tr!("Użyj klucza", "Use the key", "Schlüssel verwenden"),
                pending,
            );
        }
        self.way_out(p);
    }

    pub(super) fn codes_page(&self, p: &mut Pen) {
        self.header(p, web!("auth.codes.title"), web!("auth.codes.description"));
        let codes: Vec<&str> = self.codes.iter().map(|c| c.reveal()).collect();
        p.codes(web!("auth.codes.title"), &codes);
        p.space(16);
        let copy = if self.copied {
            web!("auth.codes.copied")
        } else {
            web!("auth.codes.copy")
        };
        p.halves([
            (Id::Copy, copy),
            (Id::Download, web!("auth.codes.download")),
        ]);
        p.space(16);
        p.check(Id::Saved, web!("auth.codes.saved"), self.saved);
        p.space(16);
        self.problem(p);
        let done = if self.dialog.is_some() {
            web!("security.codesDone")
        } else {
            web!("auth.codes.continue")
        };
        let off = self.busy || !self.saved;
        p.button_off(Id::Submit, done, Look::Primary, None, off);
    }
}

/// Where a passkey may be, in the words of a page outside a browser.
fn key_from() -> &'static str {
    if ON_MAC {
        return tr!(
            "Użyj klucza dostępu z klucza sprzętowego USB. Na Macu nie działa tu Touch ID ani klucze z iCloud.",
            "Use a passkey from a USB security key. On a Mac, Touch ID and iCloud passkeys do not work here.",
            "Verwenden Sie einen Passkey von einem USB-Sicherheitsschlüssel. Auf dem Mac funktionieren Touch ID und iCloud-Passkeys hier nicht."
        );
    }
    tr!(
        "Użyj klucza dostępu z tego urządzenia, telefonu albo klucza sprzętowego.",
        "Use a passkey from this device, your phone or a security key.",
        "Verwenden Sie einen Passkey von diesem Gerät, Ihrem Telefon oder einem Sicherheitsschlüssel."
    )
}
fn key_name() -> &'static str {
    web!("auth.mfa.wayPasskey")
}
fn key_detail() -> &'static str {
    if ON_MAC {
        return tr!(
            "Z klucza sprzętowego USB",
            "From a USB security key",
            "Von einem USB-Sicherheitsschlüssel"
        );
    }
    web!("auth.mfa.wayPasskeyDetail")
}
type Row<'a> = (Id, &'a str, &'a str, String);
fn row<'a>(way: usize, icon: &'a str, name: &'a str, detail: &str) -> Row<'a> {
    (Id::Way(way), icon, name, detail.to_owned())
}
/// The ways that are not on screen, under a form.
fn others(p: &mut Pen, title: &str, rows: &[Row]) {
    if !rows.is_empty() {
        p.part();
        p.head(title);
        p.space(10);
        p.rows(rows);
    }
}
