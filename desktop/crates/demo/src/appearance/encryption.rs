//! The encryption pane, as the web's encryption settings show it: the
//! recovery code that protects the key backup, the encrypted conversations
//! and every device holding keys. The steps the web opens as dialogs
//! (unlocking, a new code, a lost code, removing a device) take the pane's
//! place until they finish or are cancelled.
//!
//! A control is a `Target::Slot(Page::Encryption, n)`: pressing it calls
//! `encryption_action` and drawing it calls `paint_encryption_item`. Keys
//! reach `encryption_key` before the sheet's own handling, worker answers
//! arrive through `encryption_report` from `social_result`, and
//! `encryption_dirty` holds the sheet open while a code is on screen or
//! something is typed.
//!
//! Secrets never become labels or decor. The recovery code is drawn from its
//! `Secret` in `paint_encryption_item`, a typed code or password is drawn as
//! dots, and both are zeroized when the step ends.
use super::pane::{Decor, Item, Pane, Target};
use super::*;
use std::borrow::Cow;
use stellarr_client::encryption::{Device, Keeping, Report, Status, Task};
use stellarr_client::social::{Op as Social, Secret};
use stellarr_ui::text::{Face, centred, in_input, mono};

const SET: u16 = 0;
const CHANGE: u16 = 1;
const UNLOCK: u16 = 2;
const FORGOT: u16 = 3;
const RETRY: u16 = 4;
const INPUT: u16 = 10;
const SUBMIT: u16 = 11;
const CANCEL: u16 = 12;
const SAVED: u16 = 13;
const RESET: u16 = 14;
const REMOVE: u16 = 15;
const CODE: u16 = 16;
/// The removal button of device row `n` is `DEVICE + n`.
const DEVICE: u16 = 100;
/// The longest code or password the field takes, in bytes. Its buffer is
/// reserved up front, so typing never moves it and leaves no copy behind.
const LIMIT: usize = 256;
const BUTTON: u32 = 32;
const LINE_HEIGHT: u32 = 24;

fn slot(id: u16) -> Target {
    Target::Slot(Page::Encryption, id)
}

#[derive(Default)]
enum Step {
    #[default]
    Status,
    /// The recovery code, or the six-digit PIN of a legacy backup.
    Unlock { pin: bool },
    /// What new keys cost, before asking for them.
    Forgot,
    /// Confirms removing the keys of the device with this id.
    Remove {
        id: String,
        name: String,
        detail: String,
    },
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

#[derive(Default)]
pub(super) struct Encryption {
    status: Option<Status>,
    step: Step,
    field: Draft,
    /// A task is with the worker; presses wait for its answer.
    waiting: bool,
    /// The status goes out once the action slot is free.
    wanted: bool,
    error: Option<&'static str>,
    notice: Option<&'static str>,
}

impl Encryption {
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
    /// The field takes keys in this step.
    fn typing(&self) -> bool {
        matches!(
            self.step,
            Step::Unlock { .. }
                | Step::Code {
                    ticket: Some(_),
                    password: true,
                    ..
                }
        )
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
        Keeping::Failed => tr!(
            "Systemowy magazyn kluczy nie odpowiada. Klucz konta zostaje w pamięci do wylogowania lub zamknięcia.",
            "The system keystore does not respond. The account key stays in memory until you sign out or quit.",
            "Der Schlüsselspeicher des Systems antwortet nicht. Der Kontoschlüssel bleibt bis zur Abmeldung oder zum Beenden im Speicher."
        ),
    }
}

fn day(stamp: &str) -> String {
    stamp.get(..16).unwrap_or(stamp).replace('T', " ")
}

fn device_detail(d: &Device) -> String {
    if d.current {
        tr_fmt!(
            "To urządzenie. Klucze od {}.",
            "This device. Keys since {}.",
            "Dieses Gerät. Schlüssel seit {}.",
            day(&d.created_at)
        )
    } else {
        tr_fmt!(
            "Ostatnio {}.",
            "Last seen {}.",
            "Zuletzt gesehen {}.",
            day(&d.last_seen_at)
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

/// A button's type: the pane's are settings `Button`s at 13/550; a step's
/// are the web dialog's foot, 14/600, or 14/550 in the confirm dialog, and
/// forgetting the code is its 13/500 link.
fn button_face(step: &Step, id: u16) -> Face {
    match step {
        Step::Status => Face::new(13, 550),
        Step::Unlock { .. } if id == FORGOT => Face::new(13, 500),
        Step::Remove { .. } => Face::new(14, 550),
        _ => Face::new(14, 600),
    }
}

fn button_width(label: &str, face: Face) -> u32 {
    face.width(label) + 28
}

/// Buttons in one line, at the end of the column or its start, or one under
/// another where the line does not fit.
fn controls(p: &mut Pane, list: &[(u16, &'static str)], end: bool, step: &Step) {
    let room = p.width.saturating_sub(40);
    let widths: Vec<u32> = list
        .iter()
        .map(|b| button_width(b.1, button_face(step, b.0)))
        .collect();
    let total = widths.iter().sum::<u32>() + 8 * list.len().saturating_sub(1) as u32;
    if total <= room {
        let mut x = if end {
            p.end() - 20 - total as i32
        } else {
            p.x + 20
        };
        for (&(id, label), &w) in list.iter().zip(&widths) {
            p.item(Rect::new(x, p.y, w, BUTTON), slot(id), label);
            x += w as i32 + 8;
        }
        p.y += BUTTON as i32;
        return;
    }
    for (i, (&(id, label), &w)) in list.iter().zip(&widths).enumerate() {
        if i > 0 {
            p.y += 8;
        }
        p.item(
            Rect::new(p.x + 20, p.y, w.min(room), BUTTON),
            slot(id),
            label,
        );
        p.y += BUTTON as i32;
    }
}

/// A paragraph inside a group: 14 px for a step's lead, as the dialog's
/// head says it, 13 px otherwise.
fn paragraph(p: &mut Pane, text: impl Into<Cow<'static, str>>, size: u32, color: Color) {
    let text = text.into();
    let w = p.width.saturating_sub(40);
    let line = size + 6;
    let lines = wrap(&text, size, w).count().max(1) as u32;
    p.decor.push(Decor::Wrap(
        Rect::new(p.x + 20, p.y, w, lines * line),
        text,
        Face::regular(size),
        line,
        color,
    ));
    p.y += (lines * line) as i32;
}

/// A line above the sections, as the web's answer above the pane.
fn message(p: &mut Pane, text: &'static str, color: Color) {
    let w = p.width.saturating_sub(8);
    let lines = wrap(text, 13, w).count().max(1) as u32;
    p.decor.push(Decor::Wrap(
        Rect::new(p.x + 4, p.y, w, lines * 19),
        text.into(),
        Face::regular(13),
        19,
        color,
    ));
    p.y += (lines * 19) as i32 + 16;
}

/// A field's name above it, the web's `.fld-lab`: 11 px at 700, 0.09 em.
fn caption(p: &mut Pane, text: &'static str) {
    let end = p.end() - 20;
    let face = Face::new(11, 700).tracking(90);
    p.decor
        .push(Decor::Text(p.x + 20, p.y + 1, end, text.into(), face, BODY));
    p.y += 22;
}

/// The masked field.
fn field(p: &mut Pane, label: &'static str) {
    let w = p.width.saturating_sub(40);
    p.item(Rect::new(p.x + 20, p.y, w, 40), slot(INPUT), label);
    p.y += 40 + 16;
}

/// The step's error inside its group.
fn failure(p: &mut Pane, e: &Encryption) {
    if let Some(error) = e.error {
        paragraph(p, language::worker_message(error), 13, RED);
        p.y += 12;
    }
}

/// How many groups of the code fit on one line of `room` pixels.
fn per_line(room: u32) -> usize {
    [4, 2, 1]
        .into_iter()
        .find(|&n| mono::width(&"0".repeat(9 * n), 15) <= room)
        .unwrap_or(1)
}

/// The code in lines of `per` groups, each a slice of the secret. A line
/// keeps its trailing dash, so the lines joined are the code.
fn code_lines(code: &str, per: usize) -> Vec<&str> {
    let mut lines = vec![];
    let (mut start, mut groups) = (0, 0);
    for (i, c) in code.char_indices() {
        if c == '-' {
            groups += 1;
            if groups == per {
                lines.push(&code[start..=i]);
                start = i + 1;
                groups = 0;
            }
        }
    }
    if start < code.len() {
        lines.push(&code[start..]);
    }
    lines
}

/// What the main button of a step sends.
enum Plan {
    Unlock(bool),
    Setup(Secret),
    Confirm(String, bool),
}

impl ChatScene {
    pub(super) fn encryption_pane(&self, p: &mut Pane, _narrow: bool) {
        let e = &self.appearance.encryption;
        match &e.step {
            Step::Status => self.status_pane(p),
            Step::Unlock { pin } => unlock_pane(p, *pin, e),
            Step::Forgot => {
                p.heading(web!("e2ee.forgot.title"));
                p.open();
                p.y += 16;
                paragraph(p, web!("e2ee.forgot.detail"), 14, DIM);
                p.y += 20;
                failure(p, e);
                controls(
                    p,
                    &[
                        (CANCEL, web!("common.cancel")),
                        (RESET, web!("e2ee.forgot.submit")),
                    ],
                    true,
                    &e.step,
                );
                p.y += 20;
                p.close();
            }
            Step::Remove { name, detail, .. } => {
                p.heading(web!("e2ee.settings.removeTitle"));
                p.open();
                let end = p.end() - 20;
                p.decor.push(Decor::Text(
                    p.x + 20,
                    p.y + 17,
                    end,
                    name.clone().into(),
                    Face::new(14, 600),
                    INK,
                ));
                p.decor.push(Decor::Text(
                    p.x + 20,
                    p.y + 39,
                    end,
                    detail.clone().into(),
                    Face::regular(13),
                    DIM,
                ));
                p.y += 70;
                paragraph(
                    p,
                    tr!(
                        "To urządzenie zostanie wylogowane i nie odczyta już nowych zaszyfrowanych wiadomości.",
                        "That device is signed out and can no longer read new encrypted messages.",
                        "Dieses Gerät wird abgemeldet und kann keine neuen verschlüsselten Nachrichten mehr lesen."
                    ),
                    14,
                    DIM,
                );
                p.y += 20;
                failure(p, e);
                controls(
                    p,
                    &[
                        (CANCEL, web!("common.cancel")),
                        (REMOVE, web!("e2ee.settings.remove")),
                    ],
                    true,
                    &e.step,
                );
                p.y += 20;
                p.close();
            }
            Step::Code {
                code,
                ticket,
                legacy,
                reset,
                password,
                ..
            } => {
                p.heading(if *reset {
                    web!("e2ee.reset.title")
                } else {
                    web!("e2ee.setup.title")
                });
                p.open();
                p.y += 16;
                paragraph(
                    p,
                    if *legacy {
                        web!("e2ee.migrate.detail")
                    } else if *reset {
                        web!("e2ee.forgot.note")
                    } else {
                        web!("e2ee.setup.detail")
                    },
                    14,
                    DIM,
                );
                p.y += 16;
                caption(p, web!("e2ee.recovery.label"));
                let w = p.width.saturating_sub(40);
                // Only the number of groups is read here; the text is drawn
                // from the secret when painting.
                let groups = code.reveal().split('-').count();
                let lines = groups.div_ceil(per_line(w.saturating_sub(32))) as u32;
                let height = lines * LINE_HEIGHT + 20;
                p.item(Rect::new(p.x + 20, p.y, w, height), slot(CODE), "");
                p.y += height as i32 + 16;
                p.item(
                    Rect::new(p.x + 20, p.y, w, 24),
                    slot(SAVED),
                    web!("e2ee.recovery.saved"),
                );
                p.y += 24 + 16;
                if ticket.is_some() && *password {
                    caption(p, web!("e2ee.password.label"));
                    field(p, web!("e2ee.password.label"));
                }
                failure(p, e);
                let submit = if e.waiting {
                    web!("e2ee.setup.working")
                } else {
                    web!("e2ee.setup.done")
                };
                controls(
                    p,
                    &[(CANCEL, web!("common.cancel")), (SUBMIT, submit)],
                    true,
                    &e.step,
                );
                p.y += 20;
                p.close();
            }
        }
    }

    fn status_pane(&self, p: &mut Pane) {
        let e = &self.appearance.encryption;
        if let Some(error) = e.error {
            message(p, language::worker_message(error), RED);
        } else if let Some(notice) = e.notice {
            message(p, language::worker_message(notice), MINT);
        }
        let Some(s) = &e.status else {
            let loading = e.waiting || e.wanted;
            let (text, color) = if self.live.is_none() {
                (
                    tr!(
                        "Szyfrowanie jest dostępne po połączeniu z serwerem.",
                        "Encryption is available once connected to the server.",
                        "Verschlüsselung ist nach der Verbindung mit dem Server verfügbar."
                    ),
                    DIM,
                )
            } else if loading {
                (
                    tr!(
                        "Wczytywanie szyfrowania…",
                        "Loading encryption…",
                        "Verschlüsselung wird geladen…"
                    ),
                    DIM,
                )
            } else {
                (
                    tr!(
                        "Nie wczytano ustawień szyfrowania.",
                        "Encryption settings not loaded.",
                        "Verschlüsselungseinstellungen nicht geladen."
                    ),
                    RED,
                )
            };
            p.open();
            let end = p.end() - 20;
            p.decor.push(Decor::Text(
                p.x + 20,
                p.y + centred(13, 60),
                end,
                text.into(),
                Face::regular(13),
                color,
            ));
            p.y += 60;
            if self.live.is_some() && !loading {
                controls(p, &[(RETRY, web!("common.retry"))], false, &e.step);
                p.y += 20;
            }
            p.close();
            return;
        };
        p.heading(web!("e2ee.settings.section"));
        p.open();
        let (detail, list) = recovery(s);
        recovery_row(p, detail, &list);
        p.rule();
        let names: Vec<_> = self
            .social
            .list
            .conversations
            .iter()
            .filter(|c| c.encryption.as_ref().is_some_and(|e| e.state == "on"))
            .map(|c| c.peer.display_name.as_str())
            .collect();
        let conversations: Cow<'static, str> = if names.is_empty() {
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
        p.described_face(
            Face::new(14, 600),
            web!("e2ee.settings.conversations"),
            conversations,
            None,
            0,
        );
        p.close();
        p.y -= 20;
        p.note(keeping(s.keeping));
        p.y += 30;
        if !s.has_key {
            return;
        }
        p.heading(web!("e2ee.settings.devices"));
        p.open();
        match &s.devices {
            None => empty(p, web!("e2ee.settings.loadFailed"), RED),
            Some(list) if list.is_empty() => empty(p, web!("e2ee.settings.devicesEmpty"), DIM),
            Some(list) => {
                for (i, d) in list.iter().enumerate() {
                    if i > 0 {
                        p.rule();
                    }
                    device_row(p, i, d);
                }
            }
        }
        p.close();
    }

    /// A `Target::Slot` of the encryption pane was pressed. Only controls the
    /// pane shows now are taken, and none while the worker has a task.
    pub(super) fn encryption_action(&mut self, id: u16) {
        let shown = self
            .settings_layout()
            .items
            .iter()
            .any(|i| i.target == slot(id));
        if !shown || self.appearance.encryption.waiting {
            return;
        }
        let e = &mut self.appearance.encryption;
        if id != INPUT {
            e.error = None;
            e.notice = None;
        }
        match id {
            SET => self.encryption_task(Task::Prepare),
            // A PIN backup moves with its PIN: the kept key cannot open it.
            CHANGE if e.status.as_ref().is_some_and(|s| s.migration) => {
                self.encryption_step(Step::Unlock { pin: true })
            }
            CHANGE => self.encryption_task(Task::Change(Secret::new(String::new()))),
            UNLOCK => {
                let pin = e.status.as_ref().is_some_and(|s| s.migration);
                self.encryption_step(Step::Unlock { pin })
            }
            FORGOT => self.encryption_step(Step::Forgot),
            RETRY => self.encryption_status(),
            INPUT => self.appearance.focus = Some(slot(INPUT)),
            SUBMIT => self.encryption_submit(),
            CANCEL => self.encryption_step(Step::Status),
            SAVED => {
                if let Step::Code { saved, .. } = &mut e.step {
                    *saved = !*saved;
                }
            }
            RESET => self.encryption_task(Task::PrepareReset),
            REMOVE => {
                let device = match &e.step {
                    Step::Remove { id, .. } => id.clone(),
                    _ => return,
                };
                self.encryption_task(Task::RemoveDevice(device))
            }
            CODE => {}
            n => {
                // The id is taken now: the list can change before the
                // removal is confirmed.
                let step = n
                    .checked_sub(DEVICE)
                    .and_then(|i| e.status.as_ref()?.devices.as_ref()?.get(usize::from(i)))
                    .filter(|d| !d.current)
                    .map(|d| Step::Remove {
                        id: d.id.clone(),
                        name: d.label.clone(),
                        detail: device_detail(d),
                    });
                if let Some(step) = step {
                    self.encryption_step(step)
                }
            }
        }
    }

    /// Draws a `Target::Slot` of the encryption pane; false leaves it to the
    /// sheet's own painting.
    pub(super) fn paint_encryption_item(&self, s: &mut Surface, item: &Item, hot: bool) -> bool {
        let Target::Slot(_, id) = item.target else {
            return false;
        };
        let focus = self.appearance.focus == Some(item.target);
        match id {
            INPUT => self.paint_field(s, item.rect, focus),
            CODE => self.paint_code(s, item.rect),
            SAVED => self.paint_saved(s, item, hot, focus),
            _ => self.paint_button(s, item, hot, focus),
        }
        true
    }

    /// A key or typed text while the sheet is open; true when it was used.
    pub(super) fn encryption_key(&mut self, e: &Event) -> bool {
        if self.appearance.page != Page::Encryption {
            return false;
        }
        // A status asked for while the slot was taken goes out now.
        if self.appearance.encryption.wanted && self.action.is_none() {
            self.encryption_status();
        }
        let st = &self.appearance.encryption;
        // Escape leaves a step first, as it closes the web's dialog first.
        // It also stops waiting, so an answer that never comes cannot hold
        // the sheet.
        if matches!(e, Event::Key(Key::Escape)) && !matches!(st.step, Step::Status) {
            self.appearance.encryption.waiting = false;
            self.encryption_step(Step::Status);
            return true;
        }
        if !st.typing() || st.waiting || self.appearance.focus != Some(slot(INPUT)) {
            return false;
        }
        let d = &mut self.appearance.encryption.field;
        match e {
            Event::Text(text) => {
                let clean = Secret::new(text.chars().filter(|c| !c.is_control()).collect());
                d.insert_limited(clean.reveal(), LIMIT);
            }
            // Nothing typed here is composed on screen or copied out.
            Event::Preedit(_) | Event::Key(Key::Copy | Key::Cut) => {}
            Event::Key(Key::SelectAll) => {
                d.anchor = Some(0);
                d.caret = d.body.len();
            }
            Event::Key(Key::Enter | Key::Submit) => self.encryption_action(SUBMIT),
            Event::Key(k) | Event::Extend(k)
                if matches!(
                    k,
                    Key::Home | Key::End | Key::Left | Key::Right | Key::Delete | Key::Backspace
                ) =>
            {
                d.move_key(*k, matches!(e, Event::Extend(_)))
            }
            _ => return false,
        }
        true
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
        e.notice = None;
        self.encryption_status();
    }

    /// The sheet closed or moved to another page; nothing secret stays.
    pub(super) fn encryption_left(&mut self) {
        self.appearance.encryption.back();
    }

    /// A worker answer for the pane. A late status only refreshes the rows;
    /// other answers the pane did not wait for are dropped. A new code shows
    /// only on the open pane and never on a shared screen.
    pub(crate) fn encryption_report(&mut self, report: Report) {
        let shown = self.appearance.open && self.appearance.page == Page::Encryption;
        let sharing = self.sharing_screen();
        let e = &mut self.appearance.encryption;
        let waiting = std::mem::take(&mut e.waiting);
        match report {
            Report::Status(status) => {
                if waiting {
                    e.back();
                    e.notice = status.notice;
                }
                e.status = Some(*status);
            }
            _ if !waiting => {}
            Report::Error(error) => {
                e.error = Some(error);
                drop(e.take());
            }
            Report::Code { .. } if !shown => {}
            Report::Code { .. } if sharing => {
                e.error = Some(tr!(
                    "Zakończ udostępnianie ekranu, żeby zobaczyć nowy kod.",
                    "Stop sharing your screen to see the new code.",
                    "Bildschirmfreigabe beenden, um den neuen Code zu sehen."
                ))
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

    fn encryption_step(&mut self, step: Step) {
        let unlock = matches!(step, Step::Unlock { .. });
        let e = &mut self.appearance.encryption;
        e.back();
        e.step = step;
        self.appearance.scroll = 0;
        self.appearance.focus = unlock.then_some(slot(INPUT));
    }

    fn encryption_status(&mut self) {
        let e = &mut self.appearance.encryption;
        e.wanted = false;
        if self.live.is_none() || e.waiting {
            return;
        }
        if self.action.is_some() {
            e.wanted = true;
            return;
        }
        e.waiting = true;
        self.action = Some(Action::Social(Social::Encryption(Task::Status)));
    }

    /// Sends a task unless it would change keys during a call.
    fn encryption_task(&mut self, task: Task) {
        if changes_keys(&task) && self.in_call() {
            self.appearance.encryption.error = Some(call_first());
            return;
        }
        if self.live.is_none() {
            return;
        }
        let e = &mut self.appearance.encryption;
        e.waiting = true;
        e.wanted = false;
        self.action = Some(Action::Social(Social::Encryption(task)));
    }

    /// Whether the step's main button can be pressed, as the web enables it.
    fn encryption_ready(&self) -> bool {
        let e = &self.appearance.encryption;
        match &e.step {
            Step::Code {
                saved,
                ticket,
                password,
                ..
            } => *saved && (ticket.is_none() || !*password || e.typed()),
            _ => true,
        }
    }

    fn encryption_submit(&mut self) {
        if !self.encryption_ready() {
            return;
        }
        let in_call = self.in_call();
        let e = &mut self.appearance.encryption;
        let plan = match &e.step {
            Step::Unlock { pin } => Plan::Unlock(*pin),
            Step::Code {
                code, ticket: None, ..
            } => Plan::Setup(code.clone()),
            Step::Code {
                ticket: Some(ticket),
                reset,
                ..
            } => Plan::Confirm(ticket.clone(), *reset),
            _ => return,
        };
        // A change refused during a call keeps what was typed for after it.
        if in_call && !matches!(plan, Plan::Unlock(false)) {
            e.error = Some(call_first());
            return;
        }
        let task = match plan {
            Plan::Unlock(_) if !e.typed() => {
                e.error = Some("Wpisz kod odzyskiwania.");
                return;
            }
            Plan::Unlock(true) => Task::Change(e.take()),
            Plan::Unlock(false) => Task::Unlock(e.take()),
            Plan::Setup(code) => Task::Setup(code),
            Plan::Confirm(ticket, true) => Task::Reset(ticket, e.take()),
            Plan::Confirm(ticket, false) => Task::Replace(ticket, e.take()),
        };
        self.encryption_task(task)
    }

    fn paint_button(&self, s: &mut Surface, item: &Item, hot: bool, focus: bool) {
        let Target::Slot(_, id) = item.target else {
            return;
        };
        let e = &self.appearance.encryption;
        let r = item.rect;
        let enabled = !e.waiting && (id != SUBMIT || self.encryption_ready());
        let hot = hot && enabled;
        let reset = matches!(e.step, Step::Code { reset: true, .. });
        let danger = id == RESET || id == REMOVE || id >= DEVICE || (id == SUBMIT && reset);
        let ink = if !enabled {
            DIM
        } else if danger {
            RED
        } else if id == SUBMIT {
            ON_BRAND
        } else if id == FORGOT {
            BODY
        } else {
            INK
        };
        if danger {
            let soft = Color::rgba(250, 60, 67, if hot { 56 } else { 28 });
            s.rounded(r, 8, soft);
            s.border(r, 8, 1, if enabled { RED } else { LINE });
        } else if id == SUBMIT {
            s.rounded(r, 8, if enabled { BRAND } else { FIELD });
        } else if id == FORGOT {
            if hot {
                s.rounded(r, 8, self.tint(13));
            }
        } else {
            s.rounded(r, 8, if hot { OVER } else { FIELD });
            s.border(r, 8, 1, LINE);
        }
        let face = button_face(&e.step, id);
        let w = face.width(item.label);
        s.with_clip(r, |s| {
            face.draw(
                s,
                r.x + (r.width.saturating_sub(w) / 2) as i32,
                r.y + centred(face.size(), r.height),
                item.label,
                ink,
            )
        });
        if focus {
            s.border(r, 8, 2, INK);
        }
    }

    fn paint_saved(&self, s: &mut Surface, item: &Item, hot: bool, focus: bool) {
        let saved = matches!(
            self.appearance.encryption.step,
            Step::Code { saved: true, .. }
        );
        let r = item.rect;
        let mark = Rect::new(r.x, r.y + 3, 18, 18);
        if saved {
            s.rounded(mark, 5, BRAND);
            stellarr_ui::icons::draw(s, "tick", mark.x + 2, mark.y + 2, 14, ON_BRAND);
        } else {
            s.border(mark, 5, 2, if hot { INK } else { LINE });
        }
        let y = r.y + centred(15, r.height);
        s.with_clip(r, |s| draw(s, r.x + 28, y, item.label, 15, INK));
        if focus {
            s.border(mark, 5, 2, INK);
        }
    }

    /// The typed code or password as dots, with the caret.
    fn paint_field(&self, s: &mut Surface, r: Rect, focus: bool) {
        let d = &self.appearance.encryption.field;
        s.rounded(r, 8, FIELD);
        let dots = "•".repeat(d.body.chars().count());
        let at = d.body[..d.caret].chars().count() * '•'.len_utf8();
        let caret = caret_x(&dots, 14, at) as i32;
        let inner = Rect::new(r.x + 12, r.y, r.width.saturating_sub(24), r.height);
        let x = inner.x - (caret + 2 - inner.width as i32).max(0);
        let y = r.y + in_input(14, r.height);
        s.with_clip(inner, |s| {
            draw(s, x, y, &dots, 14, INK);
            if focus {
                s.fill(Rect::new(x + caret, y, 2, 18), LILAC);
            }
        });
        s.border(
            r,
            8,
            if focus { 2 } else { 1 },
            if focus { LILAC } else { LINE },
        );
    }

    /// The code to draw: none outside its step or while the screen is shared.
    fn visible_code(&self) -> Option<&Secret> {
        match &self.appearance.encryption.step {
            Step::Code { code, .. } if !self.sharing_screen() => Some(code),
            _ => None,
        }
    }

    /// The new code, drawn from the secret; hidden while the screen is shared.
    fn paint_code(&self, s: &mut Surface, r: Rect) {
        s.rounded(r, 8, FIELD);
        s.border(r, 8, 1, LINE);
        let code = self.visible_code();
        s.with_clip(r, |s| {
            let Some(code) = code else {
                let hidden = tr!(
                    "Ukryto podczas udostępniania ekranu.",
                    "Hidden while sharing your screen.",
                    "Während der Bildschirmfreigabe verborgen."
                );
                let y = r.y + 10 + centred(13, LINE_HEIGHT);
                draw(s, r.x + 16, y, hidden, 13, DIM);
                return;
            };
            let per = per_line(r.width.saturating_sub(32));
            for (i, line) in code_lines(code.reveal(), per).into_iter().enumerate() {
                let y = r.y + 12 + (LINE_HEIGHT * i as u32) as i32;
                mono::draw(s, r.x + 16, y, line, 15, INK);
            }
        });
    }
}

/// The recovery row: its sentence, then the controls at its end, or under
/// the sentence where the column is narrow.
fn recovery_row(p: &mut Pane, detail: &'static str, list: &[(u16, &'static str)]) {
    let widths: Vec<u32> = list
        .iter()
        .map(|b| button_width(b.1, button_face(&Step::Status, b.0)))
        .collect();
    let total = widths.iter().sum::<u32>() + 8 * list.len().saturating_sub(1) as u32;
    let side = p.width >= total + 340;
    let row = p.described_face(
        Face::new(14, 600),
        web!("e2ee.settings.pin"),
        detail.into(),
        None,
        if side { total + 16 } else { 0 },
    );
    if side {
        let mut x = row.x + row.width as i32 - 20 - total as i32;
        let y = row.y + (row.height as i32 - BUTTON as i32) / 2;
        for (&(id, label), &w) in list.iter().zip(&widths) {
            p.item(Rect::new(x, y, w, BUTTON), slot(id), label);
            x += w as i32 + 8;
        }
        return;
    }
    p.y -= 4;
    controls(p, list, false, &Step::Status);
    p.y += 18;
}

fn device_row(p: &mut Pane, i: usize, d: &Device) {
    let label = web!("e2ee.settings.remove");
    let w = button_width(label, button_face(&Step::Status, DEVICE));
    let end = p.end() - 20;
    let side = p.width >= w + 340;
    let text = if side && !d.current {
        end - w as i32 - 12
    } else {
        end
    };
    p.decor.push(Decor::Text(
        p.x + 20,
        p.y + 13,
        text,
        d.label.clone().into(),
        Face::new(14, 600),
        INK,
    ));
    p.decor.push(Decor::Text(
        p.x + 20,
        p.y + 33,
        text,
        device_detail(d).into(),
        Face::regular(13),
        DIM,
    ));
    let id = slot(DEVICE + i as u16);
    if d.current {
        p.y += 60;
    } else if side {
        p.item(Rect::new(end - w as i32, p.y + 14, w, BUTTON), id, label);
        p.y += 60;
    } else {
        p.item(Rect::new(p.x + 20, p.y + 58, w, BUTTON), id, label);
        p.y += 104;
    }
}

/// The only line of an empty or failed list.
fn empty(p: &mut Pane, text: &'static str, color: Color) {
    let w = p.width.saturating_sub(40);
    let lines = wrap(text, 13, w).count().max(1) as u32;
    p.decor.push(Decor::Wrap(
        Rect::new(p.x + 20, p.y + 16, w, lines * 19),
        text.into(),
        Face::regular(13),
        19,
        color,
    ));
    p.y += 32 + (lines * 19) as i32;
}

fn unlock_pane(p: &mut Pane, pin: bool, e: &Encryption) {
    p.heading(web!("e2ee.unlock.title"));
    p.open();
    p.y += 16;
    paragraph(
        p,
        if pin {
            web!("e2ee.migrate.unlock")
        } else {
            web!("e2ee.unlock.detail")
        },
        14,
        DIM,
    );
    p.y += 16;
    let label = if pin {
        web!("e2ee.pin.label")
    } else {
        web!("e2ee.recovery.label")
    };
    caption(p, label);
    field(p, label);
    failure(p, e);
    let submit = if e.waiting {
        web!("e2ee.unlock.working")
    } else {
        web!("e2ee.unlock.submit")
    };
    controls(
        p,
        &[(CANCEL, web!("common.cancel")), (SUBMIT, submit)],
        true,
        &e.step,
    );
    p.y += 12;
    controls(p, &[(FORGOT, web!("e2ee.unlock.forgot"))], false, &e.step);
    p.y += 20;
    p.close();
}

#[cfg(test)]
mod tests;
