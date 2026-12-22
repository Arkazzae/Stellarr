//! The encryption pane, as the web's encryption settings show it: the
//! recovery code that protects the key backup, the encrypted conversations
//! and every device holding keys. Unlocking, a new code and a lost one open
//! dialogs over it, in [`dialogs`]; removing a device asks with the question
//! card the account's security has.
//!
//! A control is a `Target::Slot(Page::Encryption, n)`, and pressing it calls
//! `encryption_action`. Worker answers arrive through `encryption_report`
//! from `social_result`, and `encryption_dirty` holds the sheet open while a
//! code is on screen or something is typed.
//!
//! Secrets never become labels or decor: they are zeroized when the step
//! that needs them ends. Only a screen reader that runs has a copy of the
//! new code, which it reads out as it does on the web.
use super::pane::{Pane, Target};
use super::rows::{DETAIL, EMPTY, NAME, NOTE, Rows, Seat};
use super::*;
use crate::chat_ops::card::Hold;
use crate::controls::Well;
use std::borrow::Cow;
use stellarr_client::chat_ops::agenda::clock;
use stellarr_client::encryption::{
    BACKUP_DELETED, BACKUP_MISSING, BACKUP_UNUSABLE, Device, KEY_CHANGED, Keeping, NOT_A_CODE,
    NOT_REPLACED, Report, SECOND_STEP, Status, TOO_MANY, TRANSFER_FIRST, Task, UNREADABLE,
    WRONG_PASSWORD,
};
use stellarr_client::social::{Op as Social, Secret};
use stellarr_ui::text::Face;
mod dialogs;
use dialogs::Hit;

const SET: u16 = 0;
const CHANGE: u16 = 1;
const UNLOCK: u16 = 2;
const FORGOT: u16 = 3;
const RETRY: u16 = 4;
/// The removal button of device row `n` is `DEVICE + n`.
const DEVICE: u16 = 100;
/// The longest code or password the field takes, in bytes. Its buffer is
/// reserved up front, so typing never moves it and leaves no copy behind.
const LIMIT: usize = 256;
/// The digits of an old backup's PIN.
const PIN: usize = 6;

fn slot(id: u16) -> Target {
    Target::Slot(Page::Encryption, id)
}

enum Step {
    /// The pane alone.
    Status,
    /// The recovery code, or the six-digit PIN of a legacy backup.
    Unlock { pin: bool },
    /// What new keys cost, before asking for them.
    Forgot,
    /// A new code to save. With a ticket it replaces the backup, or the keys
    /// after a reset, once the account password confirms it.
    Code {
        code: Secret,
        ticket: Option<String>,
        legacy: bool,
        reset: bool,
        /// The account has a password to confirm the ticket with.
        password: bool,
        saved: bool,
    },
}

/// What the worker was asked for, as far as its answer needs to know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Run {
    Status,
    Unlock,
    /// A first code, to show or to save.
    Setup,
    /// A code in place of another, to show or to save.
    Replace,
    Remove,
}
impl Run {
    fn of(task: &Task) -> Self {
        match task {
            Task::Status => Self::Status,
            Task::Unlock(_) => Self::Unlock,
            Task::Prepare | Task::Setup(_) => Self::Setup,
            Task::Change(_) | Task::Replace(..) | Task::PrepareReset | Task::Reset(..) => {
                Self::Replace
            }
            Task::RemoveDevice(_) => Self::Remove,
        }
    }
    /// The web's sentence for a refusal: its own where there is one, else
    /// what this task says of any other trouble.
    fn trouble(self, error: &'static str) -> &'static str {
        const TOLD: [&str; 9] = [
            BACKUP_DELETED,
            BACKUP_MISSING,
            BACKUP_UNUSABLE,
            NOT_A_CODE,
            TOO_MANY,
            WRONG_PASSWORD,
            SECOND_STEP,
            TRANSFER_FIRST,
            KEY_CHANGED,
        ];
        match self {
            _ if TOLD.contains(&error) => error,
            Self::Status => error,
            Self::Unlock => UNREADABLE,
            Self::Setup => web!("e2ee.setup.failed"),
            Self::Replace => NOT_REPLACED,
            Self::Remove => web!("e2ee.settings.removeFailed"),
        }
    }
}

/// Why the last task failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Trouble {
    /// In the worker's words, or in words already in the person's language.
    Said(&'static str),
    /// The code or PIN was wrong, and this many attempts are left.
    Wrong(u32),
}
impl Trouble {
    fn words(self) -> Cow<'static, str> {
        match self {
            Self::Said(text) => language::worker_message(text).into(),
            Self::Wrong(left) => crate::social::wrong_code(left).into(),
        }
    }
}

pub(super) struct Encryption {
    status: Option<Status>,
    /// The dialog that is open, if any.
    step: Step,
    field: Draft,
    /// The dialog's own keyboard, press and scroll.
    hold: Hold<Hit>,
    /// What is with the worker; presses wait for its answer.
    running: Option<Run>,
    /// The status goes out once the action slot is free.
    wanted: bool,
    /// Said in the open dialog, or on the pane when there is none.
    error: Option<Trouble>,
}
impl Default for Encryption {
    fn default() -> Self {
        Self {
            status: None,
            step: Step::Status,
            field: Draft::default(),
            hold: Hold::new(None),
            running: None,
            wanted: false,
            error: None,
        }
    }
}

impl Encryption {
    /// The sheet was opened: the status is worth a fresh look.
    pub(super) fn open(&mut self) {
        self.wanted = self.running.is_none();
    }
    /// Takes what was typed, leaving an empty field with room reserved.
    fn take(&mut self) -> Secret {
        let typed = std::mem::replace(&mut self.field.body, String::with_capacity(LIMIT));
        self.field.caret = 0;
        self.field.anchor = None;
        Secret::new(typed)
    }
    /// Back to the status, zeroizing any code on screen and anything typed.
    fn back(&mut self) {
        if matches!(self.step, Step::Code { .. }) {
            stellarr_ui::text::clear_cache();
        }
        self.step = Step::Status;
        drop(self.take());
    }
    fn typed(&self) -> bool {
        !self.field.body.is_empty()
    }
    /// What the open dialog asked for is with the worker. Reading the status
    /// holds nothing.
    fn waiting(&self) -> bool {
        self.running.is_some_and(|run| run != Run::Status)
    }
    /// A key or typed text for the dialog's field.
    fn edit(&mut self, e: &Event) {
        let pin = matches!(self.step, Step::Unlock { pin: true });
        let d = &mut self.field;
        match e {
            Event::Text(text) if pin => {
                let room = PIN.saturating_sub(d.body.len() - d.selection().len());
                let digits = text.chars().filter(char::is_ascii_digit).take(room);
                d.insert_limited(Secret::new(digits.collect()).reveal(), PIN);
            }
            Event::Text(text) => {
                let clean = Secret::new(text.chars().filter(|c| !c.is_control()).collect());
                d.insert_limited(clean.reveal(), LIMIT);
            }
            Event::Key(Key::SelectAll) => {
                d.anchor = Some(0);
                d.caret = d.body.len();
            }
            // Nothing typed here is copied out, nor told by its dots.
            Event::Key(k) | Event::Extend(k) => {
                d.move_key(k.veiled(), matches!(e, Event::Extend(_)))
            }
            _ => {}
        }
    }
}

/// Tasks that show a new code or replace keys, which ends encrypted calls.
fn changes_keys(task: &Task) -> bool {
    matches!(
        task,
        Task::Prepare
            | Task::Setup(_)
            | Task::Change(_)
            | Task::Replace(..)
            | Task::PrepareReset
            | Task::Reset(..)
    )
}

fn call_first() -> &'static str {
    tr!(
        "Zakończ połączenie przed zmianą kodu.",
        "End the call before changing the code.",
        "Vor dem Codewechsel auflegen."
    )
}

fn keeping(keeping: Keeping) -> &'static str {
    match keeping {
        Keeping::Device => tr!(
            "Klucz konta zostaje zaszyfrowany na tym urządzeniu do wylogowania.",
            "The account key stays encrypted on this device until you sign out.",
            "Der Kontoschlüssel bleibt bis zur Abmeldung verschlüsselt auf diesem Gerät."
        ),
        Keeping::Session => tr!(
            "Klucz konta zostaje w pamięci do wylogowania lub zamknięcia.",
            "The account key stays in memory until you sign out or quit.",
            "Der Kontoschlüssel bleibt bis zur Abmeldung oder zum Beenden im Speicher."
        ),
        Keeping::Missing => tr!(
            "Brak systemowego magazynu kluczy. Klucz konta zostaje w pamięci do wylogowania lub zamknięcia.",
            "No system keystore. The account key stays in memory until you sign out or quit.",
            "Kein Schlüsselspeicher des Systems. Der Kontoschlüssel bleibt bis zur Abmeldung oder zum Beenden im Speicher."
        ),
        Keeping::Locked => tr!(
            "Systemowy magazyn kluczy jest zablokowany. Odblokuj go i zaloguj się ponownie, żeby zachować klucz.",
            "The system keystore is locked. Unlock it and sign in again to keep the key.",
            "Der Schlüsselspeicher des Systems ist gesperrt. Entsperren und erneut anmelden, um den Schlüssel zu behalten."
        ),
        Keeping::Refused => tr!(
            "Stellarr nie dostał dostępu do pęku kluczy. Uruchom go ponownie i wybierz „Zawsze pozwalaj”, żeby zachować klucz.",
            "Stellarr was not let into the keychain. Start it again and choose Always Allow to keep the key.",
            "Stellarr durfte nicht auf den Schlüsselbund zugreifen. Neu starten und „Immer erlauben“ wählen, um den Schlüssel zu behalten."
        ),
        Keeping::Failed => tr!(
            "Systemowy magazyn kluczy nie odpowiada. Klucz konta zostaje w pamięci do wylogowania lub zamknięcia.",
            "The system keystore does not respond. The account key stays in memory until you sign out or quit.",
            "Der Schlüsselspeicher des Systems antwortet nicht. Der Kontoschlüssel bleibt bis zur Abmeldung oder zum Beenden im Speicher."
        ),
    }
}

/// When a device got its keys, or how long ago it was here.
fn device_detail(d: &Device) -> String {
    if d.current {
        tr_fmt!(
            "To urządzenie. Klucze od {}.",
            "This device. Keys since {}.",
            "Dieses Gerät. Schlüssel seit {}.",
            clock::profile_date(&d.created_at).unwrap_or_default()
        )
    } else {
        tr_fmt!(
            "Ostatnio {}.",
            "Last seen {}.",
            "Zuletzt gesehen {}.",
            clock::ago(&d.last_seen_at).unwrap_or_default()
        )
    }
}

/// The recovery row's sentence and controls, checked in the web pane's order.
fn recovery(s: &Status) -> (&'static str, Vec<(u16, &'static str)>) {
    let detail = if !s.has_key {
        web!("e2ee.settings.pinNone")
    } else if s.migration && (s.unlocked || s.backup) {
        if s.unlocked {
            web!("e2ee.migrate.detail")
        } else {
            web!("e2ee.migrate.unlock")
        }
    } else if !s.unlocked {
        if s.backup {
            web!("e2ee.settings.pinLocked")
        } else {
            web!("e2ee.unlock.missing")
        }
    } else if !s.backup {
        web!("e2ee.settings.pinNoBackup")
    } else {
        web!("e2ee.settings.pinDetail")
    };
    let controls = if !s.has_key {
        vec![(SET, web!("e2ee.settings.set"))]
    } else if s.unlocked {
        vec![(CHANGE, web!("e2ee.settings.change"))]
    } else if s.backup {
        vec![
            (UNLOCK, web!("e2ee.settings.unlock")),
            (FORGOT, web!("e2ee.settings.forgot")),
        ]
    } else {
        vec![(FORGOT, web!("e2ee.settings.forgot"))]
    };
    (detail, controls)
}

/// The shared control a button of the pane is, the web's `size="sm"`.
pub(super) fn control(id: u16, label: &'static str) -> Button<'static> {
    let look = match id {
        FORGOT => Look::Quiet,
        id if id >= DEVICE => Look::Danger,
        _ => Look::Plain,
    };
    Button::new(look, label).small()
}

impl ChatScene {
    /// The rows stand from the start; what an answer brings fills them in.
    pub(super) fn encryption_pane(&self, p: &mut Pane) {
        let e = &self.appearance.encryption;
        let mut rows = Rows::new(p, self.geometry.w);
        let status = e.status.as_ref();
        let unread = status.is_some_and(|s| s.has_key && s.devices.is_none());
        // An open dialog says itself what went wrong.
        let error = e.error.filter(|_| matches!(e.step, Step::Status));
        let failed = match error {
            Some(error) => Some(error.words()),
            None => unread.then(|| web!("e2ee.settings.loadFailed").into()),
        };
        if let Some(text) = failed {
            rows.skip(8);
            rows.loose(&text, NOTE.tint(RED));
        }
        rows.group(web!("e2ee.settings.section"), |rows| {
            self.recovery_row(rows);
            rows.rule();
            let names = self.encrypted_with();
            let detail: Cow<'static, str> = if names.is_empty() {
                web!("e2ee.settings.conversationsNone").into()
            } else {
                tr_fmt!(
                    "{}. Szyfrowanie włączasz w profilu osoby w rozmowie; obie strony muszą je potwierdzić.",
                    "{}. You turn encryption on in the person's profile beside the conversation; both of you have to confirm it.",
                    "{}. Sie schalten die Verschlüsselung im Profil der Person neben der Konversation ein; beide müssen sie bestätigen.",
                    names.join(", ")
                )
                .into()
            };
            let title = web!("e2ee.settings.conversations");
            rows.item(&[(title, NAME), (&detail, DETAIL)], None);
        });
        let Some(s) = status.filter(|s| s.has_key) else {
            rows.done();
            return;
        };
        rows.group(web!("e2ee.settings.devices"), |rows| {
            // An unread list leaves the box empty, and the line above says why.
            let list = s.devices.as_deref().unwrap_or_default();
            if s.devices.is_some() && list.is_empty() {
                rows.item(&[(web!("e2ee.settings.devicesEmpty"), EMPTY)], None);
            }
            for (i, d) in list.iter().enumerate() {
                if i > 0 {
                    rows.rule();
                }
                device_row(rows, i, d);
            }
        });
        // This app alone can say where it keeps the key; it stands last, so
        // the web's rows are where the web has them.
        rows.loose(keeping(s.keeping), NOTE);
        rows.skip(30);
        rows.done();
    }
    /// The people whose conversations with this account are encrypted.
    fn encrypted_with(&self) -> Vec<&str> {
        let all = self.social.list.conversations.iter();
        all.filter(|c| c.encryption.as_ref().is_some_and(|e| e.state == "on"))
            .map(|c| c.peer.display_name.as_str())
            .collect()
    }
    /// The recovery row: its sentence, then its controls at the end, or under
    /// the sentence in a narrow window.
    fn recovery_row(&self, rows: &mut Rows) {
        let e = &self.appearance.encryption;
        let (detail, list) = match &e.status {
            Some(s) => recovery(s),
            None if self.live.is_none() => (
                tr!(
                    "Szyfrowanie jest dostępne po połączeniu z serwerem.",
                    "Encryption is available once connected to the server.",
                    "Verschlüsselung ist nach der Verbindung mit dem Server verfügbar."
                ),
                vec![],
            ),
            // Which of the sentences is true is not known yet.
            None if e.running.is_some() || e.wanted => ("", vec![]),
            None => (
                tr!(
                    "Nie wczytano ustawień szyfrowania.",
                    "Encryption settings not loaded.",
                    "Verschlüsselungseinstellungen nicht geladen."
                ),
                vec![(RETRY, web!("common.retry"))],
            ),
        };
        let wide = |b: &(u16, &'static str)| sheet_width(b.0, b.1);
        let total = list.iter().map(wide).sum::<u32>() + 8 * list.len().saturating_sub(1) as u32;
        let title = web!("e2ee.settings.pin");
        let copy = [(title, NAME), (detail, DETAIL)];
        let Some(r) = rows.item(&copy, (!list.is_empty()).then_some(total)) else {
            return;
        };
        let Seat { mut at, rest } = r;
        for (id, label) in list {
            at.width = sheet_width(id, label);
            rows.control(Seat { at, rest }, slot(id), label);
            at.x += at.width as i32 + 8;
        }
    }
    /// Whether the status waits for a free moment to be asked for.
    pub fn encryption_deadline(&self) -> Option<u64> {
        let e = &self.appearance.encryption;
        (e.wanted && e.running.is_none() && self.live.is_some()).then_some(0)
    }
    /// The status as the sheet wants it, once: asked for as the sheet opens,
    /// it has mostly come by the time the pane is looked at.
    pub fn poll_encryption(&mut self) -> Option<Social> {
        self.encryption_deadline()?;
        let e = &mut self.appearance.encryption;
        e.wanted = false;
        e.running = Some(Run::Status);
        Some(Social::Encryption(Task::Status))
    }

    /// A `Target::Slot` of the encryption pane was pressed. Only controls the
    /// pane shows now are taken, and none while the worker has a task.
    pub(super) fn encryption_action(&mut self, id: u16) {
        let shown = self
            .settings_layout()
            .items
            .iter()
            .any(|i| i.target == slot(id));
        if !shown || self.appearance.encryption.waiting() {
            return;
        }
        let e = &mut self.appearance.encryption;
        e.error = None;
        let pin = e.status.as_ref().is_some_and(|s| s.migration);
        match id {
            SET => self.encryption_task(Task::Prepare),
            // A PIN backup moves with its PIN: the kept key cannot open it.
            CHANGE if pin => self.encryption_step(Step::Unlock { pin }),
            CHANGE => self.encryption_task(Task::Change(Secret::new(String::new()))),
            UNLOCK => self.encryption_step(Step::Unlock { pin }),
            FORGOT => self.encryption_step(Step::Forgot),
            RETRY => self.encryption_status(),
            n => {
                let list = e.status.as_ref().and_then(|s| s.devices.as_ref());
                let device = list
                    .zip(n.checked_sub(DEVICE))
                    .and_then(|(list, i)| list.get(usize::from(i)))
                    .filter(|d| !d.current);
                if let Some(d) = device {
                    // The id is taken now: the list can change before the
                    // removal is confirmed.
                    let (id, name) = (d.id.clone(), d.label.clone());
                    let detail = device_detail(d);
                    self.ask_device_removal(id, name, detail)
                }
            }
        }
    }
    /// The question card's answer: the device loses its keys.
    pub(crate) fn remove_encryption_device(&mut self, id: String) {
        self.encryption_task(Task::RemoveDevice(id))
    }

    /// A code on screen or anything typed keeps the sheet open, as the web's
    /// dialog stays until it is closed.
    pub(super) fn encryption_dirty(&self) -> bool {
        let e = &self.appearance.encryption;
        matches!(e.step, Step::Code { .. }) || e.typed()
    }

    /// The page was opened: back to the status, asked for again.
    pub(super) fn encryption_entered(&mut self) {
        let e = &mut self.appearance.encryption;
        e.back();
        e.error = None;
        self.encryption_status();
    }

    /// The sheet closed or moved to another page; nothing secret stays.
    pub(super) fn encryption_left(&mut self) {
        self.appearance.encryption.back();
    }

    /// The server wants a fresh proof before it takes new keys, until the
    /// same comes with `false`. Its steps stand over the dialog that sent
    /// them; where none waits any more, the proof is given up.
    pub(crate) fn encryption_proof(&mut self, on: bool) {
        let waits = self.appearance.open && self.appearance.encryption.waiting();
        self.security_proof(on, waits)
    }
    /// The pane as it was before a new session rebuilt the scene, with a new
    /// code that is still to be saved. False when it was not open.
    pub(crate) fn adopt_encryption(&mut self, old: &mut ChatScene) -> bool {
        let open = old.appearance.open && old.appearance.page == Page::Encryption;
        if open {
            self.open_settings(Some(Page::Encryption));
        }
        let e = &mut self.appearance.encryption;
        std::mem::swap(e, &mut old.appearance.encryption);
        // What the old session asked for is answered no more.
        e.running = None;
        e.wanted = open;
        open
    }

    /// A worker answer for the pane. A late status only refreshes the rows;
    /// other answers the pane did not wait for are dropped. A new code shows
    /// only on the open pane and never on a shared screen.
    pub(crate) fn encryption_report(&mut self, report: Report) {
        let shown = self.appearance.open && self.appearance.page == Page::Encryption;
        let sharing = self.sharing_screen();
        let e = &mut self.appearance.encryption;
        let Some(run) = e.running.take() else {
            if let Report::Status(status) = report {
                e.status = Some(*status);
            }
            return;
        };
        match report {
            Report::Status(status) => {
                // The task is done, and its dialog with it.
                if run != Run::Status {
                    e.back();
                    e.error = None;
                }
                e.status = Some(*status);
            }
            Report::WrongCode(left) => {
                e.error = Some(Trouble::Wrong(left));
                drop(e.take());
            }
            Report::Error(error) => {
                e.error = Some(Trouble::Said(run.trouble(error)));
                // The next attempt starts empty; a password stays for
                // another try.
                if matches!(e.step, Step::Unlock { .. }) {
                    drop(e.take());
                }
            }
            Report::Code { .. } if !shown => {}
            Report::Proof(_) => {}
            Report::Code { .. } if sharing => {
                e.error = Some(Trouble::Said(tr!(
                    "Zakończ udostępnianie ekranu, żeby zobaczyć nowy kod.",
                    "Stop sharing your screen to see the new code.",
                    "Bildschirmfreigabe beenden, um den neuen Code zu sehen."
                )))
            }
            Report::Code {
                code,
                ticket,
                legacy,
                reset,
                password,
            } => self.encryption_step(Step::Code {
                code,
                ticket,
                legacy,
                reset,
                password,
                saved: false,
            }),
        }
    }

    fn in_call(&self) -> bool {
        self.voice
            .as_ref()
            .is_some_and(|v| v.current.is_some() || v.source().is_some())
    }

    fn sharing_screen(&self) -> bool {
        self.voice
            .as_ref()
            .is_some_and(|v| v.source() == Some(stellarr_client::voice::Source::Screen))
    }

    /// Opens another dialog, or the pane alone.
    fn encryption_step(&mut self, step: Step) {
        let e = &mut self.appearance.encryption;
        e.back();
        e.error = None;
        // Escape stops waiting for an answer that may never come.
        e.running = e.running.filter(|run| *run == Run::Status);
        e.step = step;
        // The keyboard starts in the field, or else on the way out, so that
        // a stray Enter costs nothing.
        let field = e.typing();
        e.hold = Hold::new(Some(if field { Hit::Input } else { Hit::Close }));
    }

    fn encryption_status(&mut self) {
        let e = &mut self.appearance.encryption;
        e.wanted = false;
        if self.live.is_none() || e.running.is_some() {
            return;
        }
        if self.action.is_some() {
            e.wanted = true;
            return;
        }
        e.running = Some(Run::Status);
        self.action = Some(Action::Social(Social::Encryption(Task::Status)));
    }

    /// Sends a task unless it would change keys during a call.
    fn encryption_task(&mut self, task: Task) {
        if changes_keys(&task) && self.in_call() {
            self.appearance.encryption.error = Some(Trouble::Said(call_first()));
            return;
        }
        let e = &mut self.appearance.encryption;
        if self.live.is_none() || e.running.is_some() {
            return;
        }
        e.error = None;
        e.running = Some(Run::of(&task));
        e.wanted = false;
        self.action = Some(Action::Social(Social::Encryption(task)));
    }
}

/// How wide a small button of the status rows is.
fn sheet_width(id: u16, label: &'static str) -> u32 {
    Place::Sheet.width(&control(id, label))
}

fn device_row(rows: &mut Rows, i: usize, d: &Device) {
    let label = web!("e2ee.settings.remove");
    let id = DEVICE + i as u16;
    let copy = [(d.label.as_str(), NAME), (&device_detail(d), DETAIL)];
    if let Some(r) = rows.item(&copy, (!d.current).then(|| sheet_width(id, label))) {
        rows.control(r, slot(id), label);
    }
}

#[cfg(test)]
mod tests;
