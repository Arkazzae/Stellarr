//! Account security in the settings, as the web client has it: the Login and
//! security pane, the Sessions and devices pane, and their step dialogs.
//!
//! The settings sheet shows the panes through `appearance/security.rs`: it
//! turns [`ChatScene::security_pieces`] into the sheet's rows and controls
//! and paints each control with [`ChatScene::paint_security_control`]. Step
//! dialogs sit over the sheet: [`ChatScene::paint_security_step`] draws them
//! and [`ChatScene::security_input`] takes input while one is open.
use super::*;
use crate::appearance::rows;
use crate::controls::{Place, State};
use stellarr_client::chat_ops::security::{Op as Task, View, say};
use stellarr_client::chat_ops::{Op, ResultView};
use stellarr_client::social::Secret;
use stellarr_client::{Enrollment, Qr, WayKind};
use stellarr_ui::motion::Pose;
mod access;
mod layout;
mod pages;
mod rules;
#[cfg(test)]
mod tests;
use crate::appearance::rows::Rows;
pub(crate) use layout::{Piece, Said};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Login,
    Sessions,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    Totp,
    Email,
    Passkey,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Editing {
    Password,
    Email,
    Link,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Way(Way),
    Remove(usize),
    Regenerate,
    Edit(Editing),
    Input(usize),
    Save,
    Cancel,
    Unlink(usize),
    /// Link the account to the provider at this index of the page's
    /// `identity_providers`.
    Link(usize),
    Revoke(usize),
    RevokeOthers,
    Untrust(usize),
    Step(usize),
    Primary,
    Secondary,
    Choice(usize),
    Passkey,
    Send,
    Copy,
    Saved,
    /// The box that remembers this device with the new method.
    Remember,
}
impl Target {
    /// A number for the settings sheet, which knows controls by it. It stays
    /// the same while the pane changes around the control.
    pub(crate) fn id(self) -> u16 {
        let (kind, n): (u16, usize) = match self {
            Target::Way(w) => (1, w as usize),
            Target::Remove(i) => (2, i),
            Target::Regenerate => (3, 0),
            Target::Edit(e) => (4, e as usize),
            Target::Input(i) => (5, i),
            Target::Save => (7, 0),
            Target::Cancel => (8, 0),
            Target::Unlink(i) => (9, i),
            Target::Revoke(i) => (10, i),
            Target::RevokeOthers => (11, 0),
            Target::Untrust(i) => (12, i),
            Target::Link(i) => (13, i),
            // Step controls stay in the step dialog.
            _ => (0, 0),
        };
        (kind << 12) | n.min(0xfff) as u16
    }
    pub(crate) fn from_id(id: u16) -> Option<Self> {
        let n = usize::from(id & 0xfff);
        Some(match id >> 12 {
            1 => Target::Way(*[Way::Totp, Way::Email, Way::Passkey].get(n)?),
            2 => Target::Remove(n),
            3 => Target::Regenerate,
            4 => Target::Edit(*[Editing::Password, Editing::Email, Editing::Link].get(n)?),
            5 => Target::Input(n),
            7 => Target::Save,
            8 => Target::Cancel,
            9 => Target::Unlink(n),
            10 => Target::Revoke(n),
            11 => Target::RevokeOthers,
            12 => Target::Untrust(n),
            13 => Target::Link(n),
            _ => return None,
        })
    }
}
pub(crate) struct Confirm {
    title: String,
    detail: String,
    /// What it is about: its name, a line about it and its icon.
    subject: Option<(String, String, &'static str)>,
    action: String,
    /// Whether it takes something away, which a red answer says.
    removes: bool,
    deed: Deed,
}
/// What a yes sets going.
pub(crate) enum Deed {
    Security(Task),
    /// The device with this id loses its encryption keys.
    Device(String),
}
/// Where the pane says how a change went, as the web keeps each answer by
/// the thing it is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spot {
    /// The second step's card, and the top of the sessions pane.
    Steps,
    Password,
    Email,
    /// The providers.
    Links,
}
impl Spot {
    fn of(task: &Task) -> Option<Self> {
        Some(match task {
            Task::Overview | Task::Activity => return None,
            Task::Password(..) | Task::FirstPassword(_) => Self::Password,
            Task::Email(..) | Task::ConfirmEmail(_) => Self::Email,
            Task::Unlink(..) | Task::Link(_) => Self::Links,
            _ => Self::Steps,
        })
    }
}
impl Spot {
    fn form(editing: Option<Editing>) -> Option<Self> {
        Some(match editing? {
            Editing::Password => Self::Password,
            Editing::Email | Editing::Link => Self::Email,
        })
    }
}
/// How a change went: where to say it, whether it failed, and the worker's
/// words for it.
type Note = (Spot, bool, &'static str);
pub(crate) struct Challenge {
    methods: Vec<(String, bool)>,
    key: bool,
    chosen: usize,
    error: Option<&'static str>,
    sent: bool,
}
pub(crate) struct Enter {
    secret: Option<Secret>,
    qr: Option<Qr>,
    error: Option<&'static str>,
}
pub(crate) struct Codes {
    codes: Vec<Secret>,
    saved: bool,
}
pub(crate) enum Step {
    Waiting,
    Confirm(Box<Confirm>),
    Password(Option<&'static str>),
    Challenge(Challenge),
    Choose {
        email: bool,
        passkey: bool,
    },
    Passkey,
    Key(String),
    Enter(Enter),
    Codes(Codes),
    /// A change on an account with no password, confirmed by signing in
    /// again at one of these providers, as the web's provider step.
    Provider(Vec<String>),
    /// The system browser is open for a provider's sign-in: to link the
    /// provider named here, or to confirm a change.
    Browser(Option<String>),
}

/// What a step dialog asks of the change running on the worker.
#[derive(Debug, PartialEq, Eq)]
pub enum Ceremony {
    Start {
        email: bool,
    },
    /// Create a passkey with this name.
    Passkey(Option<String>),
    Key(Secret),
    /// A code for the method at this index, and the new method's name.
    Verify(usize, Secret, Option<String>),
    SendEmail(usize),
    UsePasskey,
    Password(Secret),
    /// Sign in again at the provider at this index of the step's list.
    Provider(usize),
    /// Remember this device with the new method, as the web's box.
    Remember(bool),
    Acknowledge,
    Cancel,
}

#[derive(Default)]
pub(crate) struct Pane {
    /// The pane the settings sheet shows, once its list was asked for.
    pub page: Option<Page>,
    view: Option<View>,
    loading: bool,
    /// The last list could not be read.
    unread: bool,
    /// A change runs on the worker; its steps and outcome come here.
    busy: bool,
    /// Where the change that runs is answered. Nothing else starts until it
    /// has ended.
    running: Option<Spot>,
    /// The address the last link went to.
    sent_to: String,
    step: Option<Step>,
    editing: Option<Editing>,
    fields: [Draft; 3],
    inputs: [Draft; 2],
    copied: bool,
    way: Option<Way>,
    /// The days a new method may remember this device for, as the running
    /// change said, and whether the box is ticked.
    trust: Option<u32>,
    remember: bool,
    /// The step dialog's keyboard and pointer; the sheet keeps its own.
    focus: Option<Target>,
    pressed: Option<Target>,
    step_scroll: i32,
    /// The pieces the sheet last laid out, which its controls paint from.
    laid: std::cell::RefCell<Vec<Piece>>,
    note: Option<Note>,
    polled: Option<u64>,
}
const POLL_MS: u64 = 30_000;

fn wipe(d: &mut Draft) {
    drop(Secret::new(std::mem::take(&mut d.body)));
    d.caret = 0;
    d.anchor = None;
}
fn take(d: &mut Draft) -> Secret {
    let secret = Secret::new(std::mem::take(&mut d.body));
    d.caret = 0;
    d.anchor = None;
    secret
}
fn name(d: &mut Draft) -> Option<String> {
    let name = std::mem::take(&mut d.body).trim().to_owned();
    d.caret = 0;
    (!name.is_empty()).then_some(name)
}
pub(super) fn shift(list: &mut [Piece], dy: i32) {
    for p in list {
        match p {
            Piece::Button(r, ..)
            | Piece::Field(r, ..)
            | Piece::Cells(r, ..)
            | Piece::Check(r, ..)
            | Piece::Subject(r, ..)
            | Piece::Qr(r) => r.y += dy,
            Piece::Text(_, y, ..) | Piece::Icon(_, _, y, ..) => *y += dy,
            Piece::Said(..) => {}
        }
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        self.wipe_fields()
    }
}
impl Pane {
    fn has_password(&self) -> bool {
        self.view.as_ref().is_none_or(|v| v.account.has_password)
    }
    fn close_form(&mut self) {
        self.editing = None;
        self.wipe_fields();
        stellarr_ui::text::clear_cache();
    }
    /// The two new passwords differ, said as soon as the second has a
    /// letter in it.
    pub(super) fn mismatch(&self) -> bool {
        let [_, new, again] = &self.fields;
        !again.body.is_empty() && new.body != again.body
    }
    /// The open form can be sent, as the web enables its button.
    fn ready(&self, saved: &str) -> bool {
        let [first, second, third] = [0, 1, 2].map(|i| self.fields[i].body.as_str());
        if self.running.is_some() {
            return false;
        }
        match self.editing {
            Some(Editing::Password) => {
                let long = rules::MIN_PASSWORD..=rules::MAX_PASSWORD;
                long.contains(&second.encode_utf16().count())
                    && second == third
                    && (!first.is_empty() || !self.has_password())
            }
            Some(Editing::Email) => {
                let new = first.trim();
                !new.is_empty() && new != saved && (!second.is_empty() || !self.has_password())
            }
            Some(Editing::Link) => !first.trim().is_empty(),
            None => false,
        }
    }
    /// A box whose value was refused, or does not fit the one beside it.
    pub(super) fn refused(&self, t: Target) -> bool {
        let wrong = |spot| self.note == Some((spot, true, say::WRONG_CURRENT));
        match (t, self.editing) {
            (Target::Input(0), Some(Editing::Password)) => wrong(Spot::Password),
            (Target::Input(2), Some(Editing::Password)) => self.mismatch(),
            (Target::Input(1), Some(Editing::Email)) => wrong(Spot::Email),
            _ => false,
        }
    }
    fn wipe_fields(&mut self) {
        for d in self.fields.iter_mut().chain(self.inputs.iter_mut()) {
            wipe(d)
        }
    }
    fn masked(&self, t: Target) -> bool {
        match t {
            Target::Input(i) => match self.editing {
                Some(Editing::Password) => true,
                Some(Editing::Email) => i == 1,
                _ => false,
            },
            Target::Step(0) => matches!(self.step, Some(Step::Password(_) | Step::Key(_))),
            _ => false,
        }
    }
    pub(super) fn draft(&self, t: Target) -> Option<(&Draft, bool)> {
        let d = match t {
            Target::Input(i) => self.fields.get(i)?,
            Target::Step(i) => self.inputs.get(i)?,
            _ => return None,
        };
        Some((d, self.masked(t)))
    }
    fn draft_mut(&mut self, t: Target) -> Option<&mut Draft> {
        match t {
            Target::Input(i) => self.fields.get_mut(i),
            Target::Step(i) => self.inputs.get_mut(i),
            _ => None,
        }
    }
    /// Six digits for app and mail codes, a recovery code, or free text.
    fn code(&self) -> Option<usize> {
        match &self.step {
            Some(Step::Enter(_)) => Some(6),
            Some(Step::Challenge(c)) if c.chosen + 1 == c.methods.len() => Some(0),
            Some(Step::Challenge(_)) => Some(6),
            _ => None,
        }
    }
    fn set_step(&mut self, step: Option<Step>) {
        if matches!(self.step, Some(Step::Enter(_) | Step::Codes(_))) {
            // Drop shaped copies of the key and codes with the dialog.
            stellarr_ui::text::clear_cache();
        }
        for d in &mut self.inputs {
            wipe(d)
        }
        self.copied = false;
        self.step_scroll = 0;
        self.focus = match &step {
            Some(Step::Passkey) => Some(Target::Step(1)),
            Some(Step::Password(_) | Step::Key(_) | Step::Enter(_)) => Some(Target::Step(0)),
            Some(Step::Challenge(c)) if !c.methods.get(c.chosen).is_some_and(|m| m.1) => {
                Some(Target::Step(0))
            }
            Some(Step::Provider(names)) if !names.is_empty() => Some(Target::Choice(0)),
            Some(Step::Provider(_) | Step::Browser(_)) => Some(Target::Secondary),
            _ => None,
        };
        self.step = step;
    }
}
impl ChatScene {
    fn sharing(&self) -> bool {
        self.voice
            .as_ref()
            .is_some_and(|v| v.source() == Some(stellarr_client::voice::Source::Screen))
    }
    fn security_send(&mut self, task: Task) {
        let a = &mut self.account;
        a.running = Spot::of(&task);
        if task.restarts_session() {
            a.busy = true;
            a.trust = None;
            a.remember = false;
            a.set_step(None);
        } else {
            a.loading = true;
        }
        a.note = None;
        self.action = Some(Action::Chat(self.active, Op::Security(task)));
    }
    fn ceremony(&mut self, c: Ceremony) {
        self.action = Some(Action::Ceremony(c));
    }

    /// True while a change on the worker waits for steps from this pane.
    pub fn security_waiting(&self) -> bool {
        self.account.busy
    }
    /// Take a security outcome meant for the panes; anything else comes back.
    pub(crate) fn account_result(&mut self, result: ResultView) -> Option<ResultView> {
        let a = &mut self.account;
        match result {
            ResultView::Security(view) => {
                let finished = a.busy;
                let spot = a.running.take();
                a.busy = false;
                a.loading = false;
                a.unread = false;
                if finished || matches!(a.step, Some(Step::Waiting)) {
                    a.set_step(None);
                }
                if let (Some(spot), Some(message)) = (spot, view.message) {
                    // A list that changed says so itself, as on the web.
                    let said =
                        matches!(spot, Spot::Password | Spot::Email) || message == say::LINKED;
                    a.note = said.then_some((spot, false, message));
                    // An answer that comes after the other form was opened
                    // leaves that one alone.
                    if Spot::form(a.editing) == Some(spot) {
                        a.close_form();
                    }
                }
                a.view = Some(*view);
                None
            }
            ResultView::Error(error) if a.busy || a.loading => {
                a.busy = false;
                a.loading = false;
                if !matches!(a.step, Some(Step::Confirm(_))) {
                    a.set_step(None);
                }
                match a.running.take() {
                    Some(_) if error == say::CANCELLED => {}
                    Some(spot) => a.note = Some((spot, true, error)),
                    None => a.unread = true,
                }
                None
            }
            other => Some(other),
        }
    }
    /// A step of the running change. Some steps answer themselves.
    pub fn security_enrollment(&mut self, state: Enrollment) -> Option<Ceremony> {
        let a = &mut self.account;
        let mut answer = None;
        let step = match state {
            Enrollment::Choose { email, passkey, .. } => match a.way.take() {
                Some(Way::Totp) => {
                    answer = Some(Ceremony::Start { email: false });
                    Step::Waiting
                }
                Some(Way::Email) if email => {
                    answer = Some(Ceremony::Start { email: true });
                    Step::Waiting
                }
                Some(Way::Passkey) if passkey => Step::Passkey,
                _ => Step::Choose { email, passkey },
            },
            Enrollment::Enter(secret, qr) => Step::Enter(Enter {
                secret,
                qr,
                error: None,
            }),
            Enrollment::Save(codes) => Step::Codes(Codes {
                codes,
                saved: false,
            }),
            Enrollment::Key(origin) => Step::Key(origin),
        };
        a.set_step(Some(step));
        answer
    }
    /// The running change may remember this device for `days` with the
    /// method it sets up, as the web's form offers.
    pub fn security_trust(&mut self, days: u32) {
        let a = &mut self.account;
        if a.busy {
            a.trust = Some(days);
        }
    }
    /// The change needs the account's password; `problem` says why it is
    /// asked again.
    pub fn security_password(&mut self, problem: Option<&'static str>) {
        self.account.set_step(Some(Step::Password(problem)));
    }
    /// The change needs a fresh sign-in: through one of these providers, the
    /// ones the account is linked to. None leaves only a way back.
    pub fn security_provider_proof(&mut self, names: Vec<String>) {
        self.account.set_step(Some(Step::Provider(names)));
    }
    /// The system browser was opened for the running change; the step says
    /// what to do there until it comes back.
    pub fn security_browser_opened(&mut self) {
        let a = &mut self.account;
        if !matches!(a.step, Some(Step::Browser(_))) {
            a.set_step(Some(Step::Browser(None)));
        }
    }
    /// The ways to confirm a change, named in the chosen language: the
    /// recovery code last, as the worker sends them.
    pub fn security_challenge(&mut self, ways: Vec<stellarr_client::Way>, key: bool) {
        let methods = ways
            .into_iter()
            .map(|w| {
                let (kind, detail) = match w.kind {
                    WayKind::App => (web!("auth.mfa.app"), Some(w.name)),
                    WayKind::Email => (web!("auth.mfa.wayEmail"), w.address.or(Some(w.name))),
                    WayKind::Recovery => (web!("auth.mfa.wayRecovery"), None),
                };
                let label = match detail.filter(|d| !d.is_empty()) {
                    Some(detail) => format!("{kind} · {detail}"),
                    None => kind.to_owned(),
                };
                (label, w.kind == WayKind::Email)
            })
            .collect();
        self.account.set_step(Some(Step::Challenge(Challenge {
            methods,
            key,
            chosen: 0,
            error: None,
            sent: false,
        })));
    }
    pub fn security_message(&mut self, message: &'static str) {
        let a = &mut self.account;
        match &mut a.step {
            Some(Step::Enter(e)) => e.error = Some(message),
            Some(Step::Challenge(c)) => {
                if message.starts_with("Wysłano") {
                    c.sent = true;
                    c.error = None;
                    a.focus = Some(Target::Step(0));
                    return;
                }
                c.error = Some(message)
            }
            _ => {
                a.note = Some((a.running.unwrap_or(Spot::Steps), true, message));
                return;
            }
        }
        wipe(&mut a.inputs[0]);
    }
    pub fn security_cancelled(&mut self) {
        let a = &mut self.account;
        if !matches!(a.step, Some(Step::Confirm(_))) {
            a.set_step(None)
        }
    }
    /// When the panes next want a list: as soon as the sheet shows another
    /// one of them, then every 30 seconds while Sessions stays open.
    pub fn security_deadline(&self) -> Option<u64> {
        let a = &self.account;
        let shown = self.security_page();
        if shown != a.page {
            // A running change keeps its pane; nothing to ask until it ends.
            return (!a.busy).then_some(0);
        }
        (shown == Some(Page::Sessions) && !a.busy && !a.loading)
            .then(|| a.polled.map_or(0, |t| t + POLL_MS))
    }
    /// The list for a pane the sheet just showed, and later fresh lists so
    /// sessions ended elsewhere disappear. Leaving the panes wipes what was
    /// typed in them, as the web forgets an unmounted form.
    pub fn poll_security(&mut self, now: u64) -> Option<(usize, Op)> {
        let shown = self.security_page();
        let active = self.active;
        let a = &mut self.account;
        if shown != a.page {
            if a.busy {
                return None;
            }
            a.page = shown;
            a.polled = None;
            a.note = None;
            if a.editing.take().is_some() || a.fields.iter().any(|d| !d.body.is_empty()) {
                a.wipe_fields();
                stellarr_ui::text::clear_cache();
            }
            shown?;
        } else if shown != Some(Page::Sessions)
            || a.busy
            || a.loading
            || a.polled.is_some_and(|t| now < t + POLL_MS)
        {
            return None;
        }
        a.polled = Some(now);
        a.loading = true;
        Some((active, Op::Security(Task::Overview)))
    }
    /// Keep the open pane and its running change across a scene rebuilt on a
    /// new session.
    pub fn adopt_security(&mut self, old: &mut ChatScene) {
        std::mem::swap(&mut self.account, &mut old.account);
        self.adopt_account(old);
        if let Some(page) = self.account.page {
            self.show_security(page)
        }
    }

    /// One pane's rows, and the controls in them.
    pub(crate) fn security_rows(&self, page: Page, f: &mut Rows) -> Vec<Piece> {
        let mut out = vec![];
        if self.sharing() {
            f.loose(
                tr!(
                    "Zakończ udostępnianie ekranu, żeby zobaczyć zabezpieczenia konta.",
                    "Stop screen sharing to see the account's security.",
                    "Beenden Sie die Bildschirmfreigabe, um die Kontosicherheit zu sehen."
                ),
                rows::NOTE.tint(BODY),
            );
        } else if page == Page::Login {
            self.login_page(f, &mut out)
        } else {
            self.sessions_page(f, &mut out)
        }
        out
    }
    /// The address on the account, known before the pane's own list is.
    fn account_email(&self) -> &str {
        let own = match &self.account.view {
            Some(v) => v.me.email.as_deref(),
            None => self.known_email(),
        };
        own.unwrap_or_default()
    }
    /// The control cannot be used now: another change runs, or its form is
    /// not filled in. What only closes or opens a form always can.
    pub(crate) fn security_off(&self, target: Target) -> bool {
        let a = &self.account;
        match target {
            Target::Save => !a.ready(self.account_email()),
            Target::Way(_)
            | Target::Remove(_)
            | Target::Regenerate
            | Target::Unlink(_)
            | Target::Link(_)
            | Target::Revoke(_)
            | Target::RevokeOthers
            | Target::Untrust(_) => a.running.is_some() && a.step.is_none(),
            Target::Primary => matches!(&a.step, Some(Step::Codes(c)) if !c.saved),
            _ => false,
        }
    }
    /// What a note says: the web's sentence for it, where it has one.
    fn answer(&self, (spot, bad, message): Note) -> String {
        let text = match (spot, bad, message) {
            (Spot::Email, false, say::EMAIL_SENT) => {
                let email = &self.account.sent_to;
                return tr_fmt!(
                    "Wysłaliśmy link na {email}. Adres zmieni się, gdy go otworzysz.",
                    "We sent a link to {email}. The address changes when you open it.",
                    "Wir haben einen Link an {email} geschickt. Die Adresse ändert sich, wenn Sie sie öffnen."
                );
            }
            (Spot::Password, false, say::PASSWORD_CHANGED) => web!("account.passwordChanged"),
            (Spot::Password, false, say::PASSWORD_SET) => web!("account.passwordSet"),
            (Spot::Password | Spot::Email, true, say::WRONG_CURRENT) => {
                web!("account.passwordWrongCurrent")
            }
            (Spot::Password, true, say::FRESH) if self.account.has_password() => {
                web!("account.passwordSecondStep")
            }
            (Spot::Password, true, say::FRESH) => web!("account.passwordProofNeeded"),
            (Spot::Password, true, say::SHORT) => web!("account.passwordTooShort"),
            (Spot::Password, true, say::SAME_PASSWORD) => web!("account.passwordSame"),
            (Spot::Email, true, say::FRESH) => web!("account.emailSecondStep"),
            (Spot::Email, true, say::SAME_EMAIL) => web!("account.emailSame"),
            (Spot::Email, true, say::TAKEN) => web!("account.emailTaken"),
            (Spot::Email, true, say::NO_MAIL) => web!("account.emailMailUnavailable"),
            // Whatever else went wrong, the web says the same.
            (Spot::Password, true, m) if m != say::EXPIRED => {
                if self.account.has_password() {
                    web!("account.passwordChangeFailed")
                } else {
                    web!("account.passwordSetFailed")
                }
            }
            (Spot::Email, true, m)
                if m != say::EXPIRED && self.account.editing != Some(Editing::Link) =>
            {
                web!("account.emailSaveFailed")
            }
            _ => language::worker_message(message),
        };
        text.to_owned()
    }
    /// Remember what the sheet laid out, for painting its controls.
    pub(crate) fn keep_security_pieces(&self, pieces: Vec<Piece>) {
        *self.account.laid.borrow_mut() = pieces;
    }
    /// Paints the control `target` where the sheet put it, with what sits
    /// inside it; false when the last layout has no such control.
    pub(crate) fn paint_security_control(
        &self,
        s: &mut Surface,
        target: Target,
        at: Rect,
        state: State,
    ) -> bool {
        let state = State {
            off: self.security_off(target),
            ..state
        };
        let laid = self.account.laid.borrow();
        let Some((r, _)) = laid
            .iter()
            .filter_map(Piece::target)
            .find(|(_, t)| *t == target)
        else {
            return false;
        };
        let dy = at.y - r.y;
        let kit = self.kit(Place::Sheet, ROOM);
        let draw = |s: &mut Surface| {
            for piece in laid.iter() {
                let own = match piece {
                    Piece::Text(x, y, ..) | Piece::Icon(_, x, y, ..) => r.contains(*x, *y),
                    other => other.target().is_some_and(|(_, t)| t == target),
                };
                if own {
                    let mut piece = piece.clone();
                    shift(std::slice::from_mut(&mut piece), dy);
                    self.paint_piece(s, &kit, &piece, None, state);
                }
            }
        };
        if state.off && matches!(target, Target::Way(_)) && r.height > 32 {
            // `.sec-way:disabled`: the whole card at half strength.
            s.group(Pose::faded(0.5), at, draw);
        } else {
            draw(s);
        }
        true
    }
    /// The pointer over an open step dialog.
    pub(crate) fn security_cursor(&self) -> Option<Cursor> {
        let a = &self.account;
        a.step.as_ref()?;
        Some(if matches!(a.focus, Some(Target::Step(_))) {
            Cursor::Text
        } else {
            Cursor::Pointer
        })
    }
    /// The step dialog over whatever frame holds the pane.
    pub(crate) fn paint_security_step(&self, s: &mut Surface) {
        let a = &self.account;
        if let Some((d, list)) = self.step_pieces().as_ref() {
            let window = Rect::new(0, 0, self.geometry.w, self.geometry.h);
            s.backdrop(window, 0, crate::dialog::FAR);
            s.fill(
                Rect::new(0, 0, self.geometry.w, self.geometry.h),
                self.appearance.tones.scrim_strong,
            );
            // `--elev-modal`.
            s.shadow(*d, 16, 34, 90, self.appearance.tones.elev_modal);
            s.rounded(*d, 16, ROOM);
            s.border(*d, 16, 1, self.appearance.tones.line_subtle);
            let qr = match &a.step {
                Some(Step::Enter(e)) => e.qr.as_ref(),
                _ => None,
            };
            s.with_clip(*d, |s| self.paint_pieces(s, list, qr));
        }
    }

    /// Input while the sheet shows a pane; true when it was used. An open
    /// step dialog takes all of it. A text box of the pane takes typing,
    /// editing keys and Enter; Escape closes an open form first.
    pub(crate) fn security_input(&mut self, e: &Event) -> bool {
        // A change goes on while another pane is looked at, and what it asks
        // stands over that one.
        if self.account.step.is_some() {
            self.step_event(e);
            return true;
        }
        if self.security_page().is_none() {
            return false;
        }
        if matches!(e, Event::Key(Key::Escape)) && self.account.editing.is_some() {
            self.security_activate(Target::Cancel);
            self.focus_security(None);
            return true;
        }
        let Some(t @ Target::Input(_)) = self.sheet_focus() else {
            return false;
        };
        match e {
            Event::Key(Key::Enter | Key::Submit) => self.security_save(),
            Event::Text(text) => self.security_type(t, text),
            Event::Key(
                key @ (Key::Backspace
                | Key::Delete
                | Key::Left
                | Key::Right
                | Key::Home
                | Key::End
                | Key::SelectAll),
            ) => {
                if let Some(d) = self.account.draft_mut(t) {
                    if *key == Key::SelectAll {
                        d.anchor = Some(0);
                        d.caret = d.body.len();
                    } else {
                        d.edit(*key)
                    }
                }
                if matches!(key, Key::Backspace | Key::Delete) {
                    self.unsay();
                }
            }
            _ => return false,
        }
        true
    }
    /// Typing in a form takes back what was said about it.
    fn unsay(&mut self) {
        let a = &mut self.account;
        if a.note.is_some_and(|n| Spot::form(a.editing) == Some(n.0)) {
            a.note = None;
        }
    }

    fn step_event(&mut self, e: &Event) {
        let Some((frame, list)) = self.step_pieces() else {
            return;
        };
        let hit = |pos: Option<(i32, i32)>| {
            let (x, y) = pos?;
            if !frame.contains(x, y) {
                return None;
            }
            list.iter()
                .rev()
                .filter_map(Piece::target)
                .find(|(r, _)| r.contains(x, y))
                .map(|(_, t)| t)
        };
        let order: Vec<Target> = list.iter().filter_map(Piece::target).map(|p| p.1).collect();
        let bottom = list
            .iter()
            .filter_map(Piece::target)
            .map(|(t, _)| t.y + t.height as i32)
            .max()
            .unwrap_or(frame.y);
        let step_max =
            (bottom + 20 - (frame.y + frame.height as i32) + self.account.step_scroll).max(0);
        let mut activate = None;
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => {
                self.pointer = None;
                self.account.pressed = None;
            }
            Event::Down => {
                let target = hit(self.pointer);
                let a = &mut self.account;
                a.pressed = target;
                a.focus = target;
                if let Some(t @ Target::Step(_)) = target
                    && let Some(d) = a.draft_mut(t)
                {
                    d.caret = d.body.len();
                    d.anchor = None;
                }
            }
            Event::Up => {
                let target = hit(self.pointer);
                activate = self.account.pressed.take().filter(|t| Some(*t) == target);
            }
            Event::Scroll(delta) => {
                let a = &mut self.account;
                a.step_scroll = (i64::from(a.step_scroll) + delta).clamp(0, step_max.into()) as i32;
            }
            Event::Tab { reverse } => {
                let a = &mut self.account;
                let n = order.len();
                if n > 0 {
                    let i = order.iter().position(|t| Some(*t) == a.focus).map_or(
                        if *reverse { n - 1 } else { 0 },
                        |i| {
                            if *reverse {
                                (i + n - 1) % n
                            } else {
                                (i + 1) % n
                            }
                        },
                    );
                    a.focus = Some(order[i]);
                }
            }
            Event::Key(Key::Escape) => {
                let a = &mut self.account;
                if matches!(a.step, Some(Step::Codes(_))) {
                } else if matches!(a.step, Some(Step::Confirm(_))) {
                    a.set_step(None)
                } else {
                    activate = Some(Target::Secondary)
                }
            }
            Event::Key(Key::Enter | Key::Submit) => {
                activate = match self.account.focus {
                    Some(Target::Step(_)) => Some(Target::Primary),
                    other => other,
                };
            }
            Event::Text(text) => {
                if let Some(t) = self.account.focus {
                    self.security_type(t, text)
                }
            }
            Event::Key(
                key @ (Key::Backspace
                | Key::Delete
                | Key::Left
                | Key::Right
                | Key::Home
                | Key::End
                | Key::SelectAll),
            ) => {
                let a = &mut self.account;
                if let Some(t) = a.focus
                    && let Some(d) = a.draft_mut(t)
                {
                    if *key == Key::SelectAll {
                        d.anchor = Some(0);
                        d.caret = d.body.len();
                    } else {
                        d.edit(*key)
                    }
                }
            }
            _ => {}
        }
        if let Some(target) = activate {
            self.security_activate(target)
        }
    }

    fn security_type(&mut self, target: Target, text: &str) {
        let code = self.account.code();
        let editing = self.account.editing;
        let a = &mut self.account;
        let (text, limit) = match (target, code) {
            (Target::Step(0), Some(6)) => (
                text.chars()
                    .filter(char::is_ascii_digit)
                    .collect::<String>(),
                6,
            ),
            (Target::Step(0), Some(_)) => (
                text.chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
                    .collect(),
                32,
            ),
            (Target::Step(1), _) => (text.into(), 256),
            (Target::Input(0), _) if editing == Some(Editing::Email) => (text.trim().into(), 320),
            (Target::Input(0), _) if editing == Some(Editing::Link) => (text.trim().into(), 2048),
            _ => (text.into(), 1024),
        };
        let Some(d) = a.draft_mut(target) else { return };
        d.insert_limited(&text, limit);
        if matches!(target, Target::Input(_)) {
            self.unsay();
            return;
        }
        let full = target == Target::Step(0) && code == Some(6) && d.body.len() == 6;
        if full {
            // Checked as soon as the last digit is in, as on the web.
            self.security_activate(Target::Primary)
        }
    }

    fn confirm(&mut self, confirm: Confirm) {
        self.account
            .set_step(Some(Step::Confirm(Box::new(confirm))));
        self.account.focus = Some(Target::Secondary);
    }
    /// Asks before the device `id`, called `name`, loses its keys.
    pub(crate) fn ask_device_removal(&mut self, id: String, name: String, detail: String) {
        self.confirm(Confirm {
            title: web!("e2ee.settings.removeTitle").into(),
            detail: tr!(
                "To urządzenie zostanie wylogowane i nie odczyta już nowych zaszyfrowanych wiadomości.",
                "That device is signed out and can no longer read new encrypted messages.",
                "Dieses Gerät wird abgemeldet und kann keine neuen verschlüsselten Nachrichten mehr lesen."
            )
            .into(),
            subject: Some((name, detail, "key")),
            action: web!("e2ee.settings.remove").into(),
            removes: true,
            deed: Deed::Device(id),
        });
    }

    /// A control of a pane or of its step dialog was pressed.
    pub(crate) fn security_activate(&mut self, target: Target) {
        if self.security_off(target) {
            return;
        }
        match target {
            Target::Edit(kind) => return self.security_edit(kind),
            Target::Cancel => return self.account.close_form(),
            Target::Save => return self.security_save(),
            _ => {}
        }
        let a = &mut self.account;
        // A step can stand over another pane, before the account's own list
        // was ever asked for.
        if a.step.is_some() && !matches!(target, Target::Way(_)) {
            return self.step_activate(target);
        }
        let Some(view) = &a.view else { return };
        let acc = &view.account;
        let has_password = acc.has_password;
        match target {
            Target::Way(way) if a.step.is_none() => {
                a.way = Some(way);
                self.security_send(Task::Enroll);
            }
            Target::Way(way) => match way {
                Way::Passkey => a.set_step(Some(Step::Passkey)),
                _ => {
                    a.set_step(Some(Step::Waiting));
                    self.ceremony(Ceremony::Start {
                        email: way == Way::Email,
                    })
                }
            },
            Target::Remove(i) => {
                let Some(m) = acc.methods.get(i) else { return };
                let confirm = Confirm {
                    title: web!("security.method.removeTitle").into(),
                    detail: web!("security.method.removeDetail").into(),
                    subject: Some((
                        pages::method_name(m),
                        pages::method_added(m),
                        pages::method_glyph(m),
                    )),
                    action: web!("security.method.remove").into(),
                    removes: true,
                    deed: Deed::Security(Task::RemoveMethod(m.id.clone())),
                };
                self.confirm(confirm);
            }
            Target::Regenerate => self.confirm(Confirm {
                title: web!("security.codes.regenerateTitle").into(),
                detail: web!("security.codes.regenerateDetail").into(),
                subject: None,
                action: web!("security.codes.regenerate").into(),
                removes: false,
                deed: Deed::Security(Task::Regenerate),
            }),
            Target::Unlink(i) => {
                let Some(identity) = acc.identities.get(i) else {
                    return;
                };
                let confirm = Confirm {
                    title: web!("security.identities.unlinkTitle").into(),
                    detail: web!("security.identities.unlinkDetail").into(),
                    subject: Some((identity.name.clone(), pages::linked(identity), "link")),
                    action: web!("security.identities.unlink").into(),
                    removes: true,
                    deed: Deed::Security(Task::Unlink(identity.id.clone(), None)),
                };
                self.confirm(confirm);
            }
            Target::Link(i) => {
                let Some(provider) = acc.identity_providers.get(i) else {
                    return;
                };
                let (id, name) = (provider.id.clone(), provider.display_name.clone());
                // The browser links through a password sign-in, which an
                // account without a password cannot make.
                if !has_password {
                    self.account.note = Some((Spot::Links, true, say::LINK_IN_WEB));
                    return;
                }
                self.security_send(Task::Link(id));
                self.account.set_step(Some(Step::Browser(Some(name))));
            }
            Target::Revoke(i) => {
                // Nothing is lost: that device signs in again.
                let Some(session) = view.sessions.get(i) else {
                    return;
                };
                let task = Task::Revoke(session.id.clone());
                self.security_send(task);
            }
            Target::RevokeOthers => self.confirm(Confirm {
                title: web!("security.sessions.signOutOthersTitle").into(),
                detail: tr!(
                    "Zalogowana zostanie tylko ta aplikacja.",
                    "Only this app stays signed in.",
                    "Nur diese App bleibt angemeldet."
                )
                .into(),
                subject: None,
                action: web!("security.sessions.signOutOthers").into(),
                removes: false,
                deed: Deed::Security(Task::RevokeOthers),
            }),
            Target::Untrust(i) => {
                let Some(device) = acc.trusted_devices.get(i) else {
                    return;
                };
                let task = Task::Untrust(device.id.clone());
                self.security_send(task);
            }
            Target::Input(_) | Target::Step(_) => {}
            _ => self.step_activate(target),
        }
    }

    /// Opens the form of one row, closing the other's.
    fn security_edit(&mut self, kind: Editing) {
        let saved = self.account_email().to_owned();
        // A press leaves the keyboard where it was, as in a browser; someone
        // on the keyboard goes on into the form.
        let typing = self.keyed(true);
        let a = &mut self.account;
        a.wipe_fields();
        a.editing = Some(kind);
        self.unsay();
        let a = &mut self.account;
        if kind == Editing::Email {
            a.fields[0].insert_limited(&saved, 320);
        }
        let first = usize::from(kind == Editing::Password && !a.has_password());
        self.focus_security(typing.then_some(Target::Input(first)));
    }

    fn security_save(&mut self) {
        if self.security_off(Target::Save) {
            return;
        }
        let a = &mut self.account;
        let has_password = a.has_password();
        // What was typed stays in the form until the change has gone
        // through, so a wrong password does not take the rest with it.
        let typed = |i: usize| Secret::new(a.fields[i].body.clone());
        let task = match a.editing {
            Some(Editing::Password) if has_password => Task::Password(typed(0), typed(1)),
            Some(Editing::Password) => Task::FirstPassword(typed(1)),
            Some(Editing::Email) => {
                let new = a.fields[0].body.trim().to_owned();
                if !new.contains('@') {
                    // The browser says this over the field before anything
                    // is sent.
                    a.note = Some((Spot::Email, true, "Podaj adres e-mail."));
                    return;
                }
                let password = has_password.then(|| typed(1));
                a.sent_to.clone_from(&new);
                Task::Email(Secret::new(new), password)
            }
            Some(Editing::Link) => Task::ConfirmEmail(typed(0)),
            None => return,
        };
        self.security_send(task);
    }

    fn step_activate(&mut self, target: Target) {
        let a = &mut self.account;
        let Some(step) = &mut a.step else { return };
        match (step, target) {
            (Step::Confirm(_), Target::Primary) => {
                let Some(Step::Confirm(confirm)) = a.step.take() else {
                    return;
                };
                a.set_step(None);
                match confirm.deed {
                    Deed::Security(task) => self.security_send(task),
                    Deed::Device(id) => self.remove_encryption_device(id),
                }
            }
            (Step::Confirm(_), Target::Secondary) => a.set_step(None),
            (Step::Waiting | Step::Codes(_), Target::Secondary) => {}
            (_, Target::Secondary) => {
                a.set_step(Some(Step::Waiting));
                self.ceremony(Ceremony::Cancel)
            }
            (Step::Password(_), Target::Primary) => {
                if a.inputs[0].body.is_empty() {
                    return;
                }
                let given = take(&mut a.inputs[0]);
                a.set_step(Some(Step::Waiting));
                self.ceremony(Ceremony::Password(given))
            }
            (Step::Challenge(c), Target::Choice(i)) => {
                c.chosen = i;
                c.error = None;
                c.sent = false;
                let email = c.methods.get(i).is_some_and(|m| m.1);
                wipe(&mut a.inputs[0]);
                a.focus = Some(if email { Target::Send } else { Target::Step(0) });
            }
            (Step::Challenge(c), Target::Send) => {
                let index = c.chosen;
                self.ceremony(Ceremony::SendEmail(index))
            }
            (Step::Provider(names), Target::Choice(i)) if i < names.len() => {
                a.set_step(Some(Step::Browser(None)));
                self.ceremony(Ceremony::Provider(i))
            }
            (Step::Challenge(_), Target::Passkey) => {
                a.set_step(Some(Step::Waiting));
                self.ceremony(Ceremony::UsePasskey)
            }
            (Step::Challenge(c), Target::Primary) => {
                if a.inputs[0].body.is_empty() {
                    c.error = Some("Wpisz kod.");
                    return;
                }
                c.error = None;
                let index = c.chosen;
                let code = take(&mut a.inputs[0]);
                self.ceremony(Ceremony::Verify(index, code, None))
            }
            (Step::Passkey | Step::Enter(_), Target::Remember) if a.trust.is_some() => {
                a.remember = !a.remember;
                let on = a.remember;
                self.ceremony(Ceremony::Remember(on))
            }
            (Step::Passkey, Target::Primary) => {
                let named = name(&mut a.inputs[1]);
                a.set_step(Some(Step::Waiting));
                self.ceremony(Ceremony::Passkey(named))
            }
            (Step::Key(_), Target::Primary) => {
                let pin = take(&mut a.inputs[0]);
                a.set_step(Some(Step::Waiting));
                self.ceremony(Ceremony::Key(pin))
            }
            (Step::Enter(e), Target::Copy) => {
                if let Some(secret) = &e.secret {
                    let copy = Secret::new(secret.reveal().to_owned());
                    a.copied = true;
                    self.action = Some(Action::CopySecret(copy));
                }
            }
            (Step::Enter(e), Target::Primary) => {
                if a.inputs[0].body.len() != 6 {
                    e.error = Some("Wpisz kod.");
                    return;
                }
                e.error = None;
                let code = take(&mut a.inputs[0]);
                let named = name(&mut a.inputs[1]);
                self.ceremony(Ceremony::Verify(0, code, named))
            }
            (Step::Codes(c), Target::Copy) => {
                let username = a.view.as_ref().map_or("", |v| v.me.username.as_str());
                let mut text = tr_fmt!(
                    "Kody zapasowe Stellarr dla konta {username}. Każdy działa jeden raz.",
                    "Stellarr recovery codes for {username}. Each one works once.",
                    "Stellarr-Wiederherstellungscodes für {username}. Jeder Code kann nur einmal verwendet werden."
                );
                text.push_str("\n\n");
                for code in &c.codes {
                    text.push_str(code.reveal());
                    text.push('\n');
                }
                a.copied = true;
                self.action = Some(Action::CopySecret(Secret::new(text)));
            }
            (Step::Codes(c), Target::Saved) => c.saved = !c.saved,
            (Step::Codes(c), Target::Primary) => {
                if c.saved {
                    a.set_step(Some(Step::Waiting));
                    self.ceremony(Ceremony::Acknowledge)
                } else {
                    a.focus = Some(Target::Saved)
                }
            }
            _ => {}
        }
    }
}
