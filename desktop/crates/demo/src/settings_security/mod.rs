//! Account security in the settings, as the web client has it: the Login and
//! security pane, the Sessions and devices pane, and their step dialogs.
//!
//! The settings sheet shows the panes through `appearance/security.rs`: it
//! turns [`ChatScene::security_pieces`] into the sheet's rows and controls
//! and paints each control with [`ChatScene::paint_security_control`]. Step
//! dialogs sit over the sheet: [`ChatScene::paint_security_step`] draws them
//! and [`ChatScene::security_input`] takes input while one is open.
use super::*;
use crate::controls::{Place, State};
use stellarr_client::chat_ops::security::{Op as Task, View, say};
use stellarr_client::chat_ops::{Op, ResultView};
use stellarr_client::social::Secret;
use stellarr_client::{Enrollment, Qr, WayKind};
mod access;
mod layout;
mod pages;
mod rules;
#[cfg(test)]
mod tests;
use layout::Flow;
pub(crate) use layout::{Piece, Said, meter};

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
    Reveal,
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
            Target::Reveal => (6, 0),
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
            6 => Target::Reveal,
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
    action: String,
    task: Task,
}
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
    /// A change runs on the worker; its steps and outcome come here.
    busy: bool,
    step: Option<Step>,
    editing: Option<Editing>,
    fields: [Draft; 3],
    inputs: [Draft; 2],
    shown: bool,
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
    note: Option<(bool, &'static str)>,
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
            Piece::Card(r)
            | Piece::Rule(r)
            | Piece::Button(r, ..)
            | Piece::Field(r, ..)
            | Piece::Cells(r, ..)
            | Piece::Meter(r, _)
            | Piece::Check(r, ..)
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
    fn wipe_fields(&mut self) {
        for d in self.fields.iter_mut().chain(self.inputs.iter_mut()) {
            wipe(d)
        }
    }
    fn masked(&self, t: Target) -> bool {
        match t {
            Target::Input(i) => match self.editing {
                Some(Editing::Password) => !self.shown,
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
        if task.restarts_session() {
            a.busy = true;
            a.trust = None;
            a.remember = false;
            a.set_step(Some(Step::Waiting));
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
                a.busy = false;
                a.loading = false;
                if finished || matches!(a.step, Some(Step::Waiting)) {
                    a.set_step(None);
                }
                if let Some(message) = view.message {
                    a.note = Some((false, message));
                    if a.editing.take().is_some() {
                        a.wipe_fields();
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
                if error != say::CANCELLED {
                    a.note = Some((true, error));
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
                a.note = Some((true, message));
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
        if let Some(page) = self.account.page {
            self.show_security(page)
        }
    }

    /// One pane laid out from `(x, y)` in a column `w` wide: its pieces and
    /// where it ends.
    pub(crate) fn security_pieces(&self, page: Page, x: i32, y: i32, w: u32) -> (Vec<Piece>, i32) {
        let a = &self.account;
        let mut f = Flow::new(x, y, w);
        if let Some((bad, text)) = a.note {
            // The web's result notes set 13 px.
            f.text(
                language::worker_message(text),
                13,
                if bad { RED } else { MINT },
                14,
            );
        }
        if self.sharing() {
            f.text(
                tr!(
                    "Zakończ udostępnianie ekranu, żeby zobaczyć zabezpieczenia konta.",
                    "Stop screen sharing to see the account's security.",
                    "Beenden Sie die Bildschirmfreigabe, um die Kontosicherheit zu sehen."
                ),
                15,
                BODY,
                0,
            );
        } else if a.view.is_none() {
            let text = if a.loading || a.page != Some(page) {
                tr!("Wczytywanie…", "Loading…", "Wird geladen…")
            } else {
                web!("security.loadFailed")
            };
            f.text(text, 13, DIM, 0);
        } else if page == Page::Login {
            self.login_page(&mut f)
        } else {
            self.sessions_page(&mut f)
        }
        (f.list, f.y)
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
            s.fill(
                Rect::new(0, 0, self.geometry.w, self.geometry.h),
                Color::rgba(0, 0, 0, 120),
            );
            s.rounded(*d, 14, ROOM);
            s.border(*d, 14, 1, LINE);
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
        if self.security_page().is_none() {
            return false;
        }
        if self.account.step.is_some() {
            self.step_event(e);
            return true;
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
            }
            _ => return false,
        }
        true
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
            (Target::Input(0), _) if editing == Some(Editing::Email) => (text.trim().into(), 254),
            (Target::Input(0), _) if editing == Some(Editing::Link) => (text.trim().into(), 2048),
            _ => (text.into(), 1024),
        };
        let Some(d) = a.draft_mut(target) else { return };
        d.insert_limited(&text, limit);
        let full = target == Target::Step(0) && code == Some(6) && d.body.len() == 6;
        if full {
            // Checked as soon as the last digit is in, as on the web.
            self.security_activate(Target::Primary)
        }
    }

    fn confirm(&mut self, title: &str, detail: &str, action: &str, task: Task) {
        self.account.set_step(Some(Step::Confirm(Box::new(Confirm {
            title: title.into(),
            detail: detail.into(),
            action: action.into(),
            task,
        }))));
        self.account.focus = Some(Target::Secondary);
    }

    /// A control of a pane or of its step dialog was pressed.
    pub(crate) fn security_activate(&mut self, target: Target) {
        let a = &mut self.account;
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
                let task = Task::RemoveMethod(m.id.clone());
                self.confirm(
                    web!("security.method.removeTitle"),
                    web!("security.method.removeDetail"),
                    web!("security.method.remove"),
                    task,
                );
            }
            Target::Regenerate => self.confirm(
                web!("security.codes.regenerateTitle"),
                web!("security.codes.regenerateDetail"),
                web!("security.codes.regenerate"),
                Task::Regenerate,
            ),
            Target::Unlink(i) => {
                let Some(identity) = acc.identities.get(i) else {
                    return;
                };
                let task = Task::Unlink(identity.id.clone(), None);
                self.confirm(
                    web!("security.identities.unlinkTitle"),
                    web!("security.identities.unlinkDetail"),
                    web!("security.identities.unlink"),
                    task,
                );
            }
            Target::Link(i) => {
                let Some(provider) = acc.identity_providers.get(i) else {
                    return;
                };
                let (id, name) = (provider.id.clone(), provider.display_name.clone());
                // The browser links through a password sign-in, which an
                // account without a password cannot make.
                if !has_password {
                    self.account.note = Some((true, say::LINK_IN_WEB));
                    return;
                }
                self.security_send(Task::Link(id));
                self.account.set_step(Some(Step::Browser(Some(name))));
            }
            Target::Revoke(i) => {
                let Some(session) = view.sessions.get(i) else {
                    return;
                };
                let task = Task::Revoke(session.id.clone());
                let device = pages::device_label(&session.device);
                self.confirm(
                    &tr_fmt!(
                        "Wylogować {device}?",
                        "Sign out {device}?",
                        "{device} abmelden?"
                    ),
                    tr!(
                        "Ta sesja zostanie zakończona i trzeba będzie zalogować się na niej ponownie.",
                        "That session ends and has to sign in again.",
                        "Diese Sitzung endet und muss sich erneut anmelden."
                    ),
                    web!("security.sessions.signOut"),
                    task,
                );
            }
            Target::RevokeOthers => self.confirm(
                web!("security.sessions.signOutOthersTitle"),
                tr!(
                    "Zalogowana zostanie tylko ta aplikacja.",
                    "Only this app stays signed in.",
                    "Nur diese App bleibt angemeldet."
                ),
                web!("security.sessions.signOutOthers"),
                Task::RevokeOthers,
            ),
            Target::Untrust(i) => {
                let Some(device) = acc.trusted_devices.get(i) else {
                    return;
                };
                let task = Task::Untrust(device.id.clone());
                self.security_send(task);
            }
            Target::Edit(kind) => {
                let reopen = a.editing != Some(kind);
                a.wipe_fields();
                a.shown = false;
                a.note = None;
                a.editing = reopen.then_some(kind);
                let first = usize::from(kind == Editing::Password && !has_password);
                self.focus_security(reopen.then_some(Target::Input(first)));
            }
            Target::Cancel => {
                a.editing = None;
                a.wipe_fields();
                stellarr_ui::text::clear_cache();
            }
            Target::Reveal => {
                a.shown = !a.shown;
                if !a.shown {
                    // Shown passwords outside the built-in glyphs were shaped.
                    stellarr_ui::text::clear_cache();
                }
            }
            Target::Save => self.security_save(),
            Target::Input(_) | Target::Step(_) => {}
            _ => self.step_activate(target),
        }
    }

    fn security_save(&mut self) {
        let a = &mut self.account;
        let Some(view) = &a.view else { return };
        let has_password = view.account.has_password;
        let problem = match a.editing {
            Some(Editing::Password) => {
                let new = a.fields[1].body.encode_utf16().count();
                if !(rules::MIN_PASSWORD..=rules::MAX_PASSWORD).contains(&new) {
                    Some(web!("account.passwordTooShort"))
                } else if a.fields[1].body != a.fields[2].body {
                    Some(web!("account.passwordMismatch"))
                } else if has_password && a.fields[0].body.is_empty() {
                    Some(web!("account.passwordWrongCurrent"))
                } else {
                    None
                }
            }
            Some(Editing::Email) => {
                let email = a.fields[0].body.trim();
                (email.len() < 3 || !email.contains('@')).then_some(web!("account.emailSaveFailed"))
            }
            Some(Editing::Link) => a.fields[0]
                .body
                .is_empty()
                .then_some("Wklej pełny link potwierdzający z tej instancji."),
            None => return,
        };
        if let Some(problem) = problem {
            a.note = Some((true, problem));
            return;
        }
        let task = match a.editing {
            Some(Editing::Password) if has_password => {
                wipe(&mut a.fields[2]);
                Task::Password(take(&mut a.fields[0]), take(&mut a.fields[1]))
            }
            Some(Editing::Password) => {
                wipe(&mut a.fields[2]);
                Task::FirstPassword(take(&mut a.fields[1]))
            }
            Some(Editing::Email) => {
                let password = take(&mut a.fields[1]);
                let password = (!password.reveal().is_empty()).then_some(password);
                Task::Email(take(&mut a.fields[0]), password)
            }
            _ => Task::ConfirmEmail(take(&mut a.fields[0])),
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
                self.security_send(confirm.task);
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
