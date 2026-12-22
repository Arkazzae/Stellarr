//! Account security in the settings, as the web client has it: the Login and
//! security pane, the Sessions and devices pane, and their step dialogs.
//!
//! The settings sheet shows the panes through `appearance/security.rs`: it
//! turns [`ChatScene::security_rows`] into the sheet's rows and controls
//! and paints each control with [`ChatScene::paint_security_control`]. The
//! questions and [`steps`] of a change sit over the sheet and have all input
//! while one is open.
use super::*;
use crate::appearance::rows;
use crate::chat_ops::card::{Entry, unmasked};
use crate::controls::{Place, State};
use stellarr_client::chat_ops::security::{Op as Task, View, say};
use stellarr_client::chat_ops::{Op, ResultView};
use stellarr_client::social::Secret;
use stellarr_ui::motion::Pose;
use stellarr_ui::text::Face;
mod access;
mod layout;
mod pages;
mod rules;
mod steps;
#[cfg(test)]
mod tests;
use crate::appearance::rows::{Rows, Seat};
use crate::controls::Asking;
pub(crate) use layout::{Piece, Said};
pub use steps::{Ceremony, Told};
use steps::{Confirm, Deed};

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
}
impl Target {
    /// Whether its button is a small one, as all are but an open form's.
    fn small(self) -> bool {
        !matches!(
            self,
            Target::Save | Target::Cancel | Target::Edit(Editing::Link)
        )
    }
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
    /// The question before a change.
    question: Option<Box<(Confirm, Asking)>>,
    /// The step the change that runs waits for.
    steps: Option<Box<Login>>,
    /// A request of another pane waits for a proof, whose steps come here.
    proving: bool,
    /// The dialog was closed, so whatever the change still asks is given up.
    leaving: bool,
    editing: Option<Editing>,
    fields: [Draft; 3],
    /// The way to set up that was pressed, until the change has begun.
    way: Option<Way>,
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
pub(super) fn shift(list: &mut [Piece], dy: i32) {
    for p in list {
        match p {
            Piece::Button(Seat { at: r, .. }, ..) | Piece::Field(r, ..) => r.y += dy,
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
        self.fields.iter_mut().for_each(wipe)
    }
    fn masked(&self, t: Target) -> bool {
        match (t, self.editing) {
            (Target::Input(_), Some(Editing::Password)) => true,
            (Target::Input(i), Some(Editing::Email)) => i == 1,
            _ => false,
        }
    }
    pub(super) fn draft(&self, t: Target) -> Option<(&Draft, bool)> {
        let Target::Input(i) = t else { return None };
        Some((self.fields.get(i)?, self.masked(t)))
    }
    /// What is typed in the box `r` of a form, and where in it the words go.
    fn entry(&self, t: Target, r: Rect) -> Option<(Rect, Entry<()>)> {
        let (draft, masked) = self.draft(t)?;
        // The web's fields set 14/400, and 16 on a phone.
        let face = Face::new(if r.height > 46 { 16 } else { 14 }, 400);
        let words = Rect::new(r.x + 15, r.y, r.width.saturating_sub(30), r.height);
        let entry = if masked {
            Entry::masked((), draft, face)
        } else {
            Entry::new((), Some(draft), "", face)
        };
        Some((words, entry))
    }
    /// What `key` is in a box, which has one line, and may show only dots.
    fn own_key(&self, t: Target, key: Key) -> Key {
        let key = in_line(key);
        if self.masked(t) { key.veiled() } else { key }
    }
    fn draft_mut(&mut self, t: Target) -> Option<&mut Draft> {
        let Target::Input(i) = t else { return None };
        let d = self.fields.get_mut(i)?;
        // Of all that is typed here only the address may stay behind to be
        // brought back: the others are passwords and a link that confirms.
        if i == 0 && self.editing == Some(Editing::Email) {
            d.remember()
        }
        Some(d)
    }
}
/// A line has nothing above or below: there the caret goes to its ends.
pub(crate) fn in_line(key: Key) -> Key {
    match key {
        Key::Up => Key::Home,
        Key::Down => Key::End,
        key => key,
    }
}
impl ChatScene {
    /// Where an input method puts its window in the box `r` of a form that has
    /// the keyboard. As in a browser, it has none in a password.
    pub(crate) fn security_form_ime(&self, r: Rect) -> Option<(i32, i32)> {
        let target = self.sheet_focus()?;
        let (words, entry) = self.account.entry(target, r)?;
        let foot = entry.composing(&self.preedit).caret_foot(words);
        (!self.account.masked(target)).then_some(foot)
    }
    pub(crate) fn sharing(&self) -> bool {
        self.voice
            .as_ref()
            .is_some_and(|v| v.source() == Some(stellarr_client::voice::Source::Screen))
    }
    fn security_send(&mut self, task: Task) {
        let a = &mut self.account;
        a.running = Spot::of(&task);
        if task.restarts_session() {
            a.busy = true;
            a.steps = None;
            a.leaving = false;
        } else {
            a.loading = true;
        }
        a.note = None;
        self.action = Some(Action::Chat(self.active, Op::Security(task)));
    }
    /// True while something on the worker waits for steps from this pane.
    pub fn security_waiting(&self) -> bool {
        self.account.busy || self.account.proving
    }
    /// Take a security outcome meant for the panes; anything else comes back.
    pub(crate) fn account_result(&mut self, result: ResultView) -> Option<ResultView> {
        let a = &mut self.account;
        match result {
            ResultView::Security(view) => {
                let spot = a.running.take();
                if std::mem::take(&mut a.busy) {
                    a.steps = None;
                }
                a.loading = false;
                a.unread = false;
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
                a.steps = None;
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
        self.resize_security();
        self.adopt_account(old);
        if !self.adopt_encryption(old)
            && let Some(page) = self.account.page
        {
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
            | Target::Untrust(_) => a.running.is_some(),
            Target::Edit(_) | Target::Input(_) | Target::Cancel => false,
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
            (Spot::Steps | Spot::Links, true, m) => steps::trouble(m),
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
                    self.paint_piece(s, &kit, &piece, state);
                }
            }
        };
        let card =
            |p: &Piece| matches!(p, Piece::Button(_, t, _, layout::Tone::Card) if *t == target);
        if state.off && laid.iter().any(card) {
            // `.sec-way:disabled`: the whole card at half strength.
            s.group(Pose::faded(0.5), at, draw);
        } else {
            draw(s);
        }
        true
    }
    /// Input while the sheet shows a pane; true when it was used. An open
    /// question or step takes all of it. A text box of the pane takes typing,
    /// editing keys and Enter; Escape closes an open form first.
    pub(crate) fn security_input(&mut self, e: &Event) -> bool {
        // A change goes on while another pane is looked at, and what it asks
        // stands over that one.
        if self.step_input(e) {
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
                | Key::Up
                | Key::Down
                | Key::Undo
                | Key::Redo
                | Key::SelectAll
                | Key::Far(_)),
            ) => {
                let own = self.account.own_key(t, *key);
                if let Some(d) = self.account.draft_mut(t) {
                    d.key_at(Rect::default(), Hand::ONE, own, false);
                }
                if key.erases() || matches!(key, Key::Undo | Key::Redo) {
                    self.unsay();
                }
            }
            Event::Extend(key) => {
                let own = self.account.own_key(t, *key);
                if let Some(d) = self.account.draft_mut(t) {
                    d.move_key(own, true)
                }
            }
            Event::Key(key @ (Key::Copy | Key::Cut)) => self.security_copy(t, *key == Key::Cut),
            _ => return false,
        }
        true
    }
    /// Copies what is selected in a box, or cuts it. A password stays there.
    fn security_copy(&mut self, t: Target, cut: bool) {
        let Some((d, false)) = self.account.draft(t) else {
            return;
        };
        let picked = d.selection();
        if picked.is_empty() {
            return;
        }
        self.action = Some(Action::Copy(d.body[picked].to_owned()));
        if cut && let Some(d) = self.account.draft_mut(t) {
            d.insert("");
            self.unsay()
        }
    }
    /// Puts the caret of the box `r` with the keyboard under the pointer, or
    /// selects as far.
    pub(crate) fn security_point(&mut self, r: Rect, at: (i32, i32), extend: bool) {
        let Some(t) = self.sheet_focus() else { return };
        let a = &mut self.account;
        let Some((words, entry)) = a.entry(t, r) else {
            return;
        };
        let to = self.clicks.point(&entry.under(words, true, at), extend);
        let masked = a.masked(t);
        let Some(d) = a.draft_mut(t) else { return };
        d.pick(if masked { unmasked(d, to) } else { to });
    }
    /// Typing in a form takes back what was said about it.
    fn unsay(&mut self) {
        let a = &mut self.account;
        if a.note.is_some_and(|n| Spot::form(a.editing) == Some(n.0)) {
            a.note = None;
        }
    }

    fn security_type(&mut self, target: Target, text: &str) {
        let a = &mut self.account;
        let (text, limit) = match (target, a.editing) {
            (Target::Input(0), Some(Editing::Email)) => (text.trim(), 320),
            (Target::Input(0), Some(Editing::Link)) => (text.trim(), 2048),
            _ => (text, 1024),
        };
        if let Some(d) = a.draft_mut(target) {
            d.insert_limited(text, limit);
            self.unsay();
        }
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

    /// A control of a pane was pressed.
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
        let Some(view) = &a.view else { return };
        let acc = &view.account;
        let has_password = acc.has_password;
        match target {
            Target::Way(way) => {
                a.way = Some(way);
                self.security_send(Task::Enroll);
            }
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
                self.wait_to_link(name);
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
            Target::Input(_) | Target::Edit(_) | Target::Save | Target::Cancel => {}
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
}
