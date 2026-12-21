//! The account's end-to-end encryption, as the web settings pane shows it:
//! the recovery code, encrypted conversations and the devices holding keys.
//! Entry: `entry()`. Results: `show()`. Rows: `choose()`.
use super::*;
use stellarr_client::encryption::{Device, Keeping, Report, Status, Task};
use stellarr_client::social::Secret;

#[derive(Clone)]
pub(super) enum Ask {
    Unlock,
    /// The current code, or nothing when the key is kept on this device.
    Change {
        kept: bool,
        legacy: bool,
    },
    /// The account password for a replacement or a reset.
    Password {
        ticket: String,
        reset: bool,
    },
}

#[derive(Clone)]
pub(super) enum Step {
    /// Sends a task to the worker.
    Run(Task),
    Ask(Ask),
    Submit(Ask),
    Forgot,
    Remove(String, String),
    /// Half of a recovery code, drawn from the secret and never a label.
    Code(Secret, bool),
    /// The code is saved: set up the account or confirm with the password.
    Saved(Secret, Option<String>, bool),
}

impl Step {
    /// The text of a code row. It stays in the secret, which is zeroized.
    pub(super) fn code(&self) -> Option<&str> {
        let Step::Code(code, second) = self else {
            return None;
        };
        let code = code.reveal();
        let middle = code.len() / 2;
        // Split at the group separator nearest the middle.
        let split = code[..middle].rfind('-').map_or(middle, |i| i + 1);
        Some(if *second {
            &code[split..]
        } else {
            &code[..split]
        })
    }
}

/// Drops a shown recovery code from the text layout cache.
pub(super) fn forget_code(t: &Tools) {
    if t.choices
        .iter()
        .any(|(_, p)| matches!(p, Pick::Encryption(b) if b.code().is_some()))
    {
        stellarr_ui::text::clear_cache();
    }
}

/// Tasks that show a new code or replace keys, which ends encrypted calls.
pub(super) fn changes_keys(task: &Task) -> bool {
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

/// The entry from the security settings.
pub(super) fn entry() -> Choice {
    pick(web!("e2ee.settings.section"), Step::Run(Task::Status))
}

fn back() -> Choice {
    pick(web!("friends.cancel"), Step::Run(Task::Status))
}

fn pick(label: impl Into<String>, step: Step) -> Choice {
    (label.into(), Pick::Encryption(Box::new(step)))
}

fn day(stamp: &str) -> String {
    stamp.get(..16).unwrap_or(stamp).replace('T', " ")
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

fn recovery(rows: &mut Vec<Choice>, status: &Status, w: u32) {
    // The same order of checks as the web pane.
    let detail = if !status.has_key {
        web!("e2ee.settings.pinNone")
    } else if status.migration {
        web!("e2ee.migrate.unlock")
    } else if !status.unlocked {
        if status.backup {
            web!("e2ee.settings.pinLocked")
        } else {
            web!("e2ee.unlock.missing")
        }
    } else if !status.backup {
        web!("e2ee.settings.pinNoBackup")
    } else {
        web!("e2ee.settings.pinDetail")
    };
    admin::bots::info(
        rows,
        &format!("{} · {detail}", web!("e2ee.settings.pin")),
        w,
    );
    if !status.has_key {
        rows.push(pick(web!("e2ee.settings.set"), Step::Run(Task::Prepare)));
        return;
    }
    if status.migration {
        rows.push(pick(
            web!("e2ee.settings.change"),
            Step::Ask(Ask::Change {
                kept: false,
                legacy: true,
            }),
        ));
    } else if status.unlocked {
        rows.push(pick(
            web!("e2ee.settings.change"),
            Step::Ask(Ask::Change {
                kept: true,
                legacy: false,
            }),
        ));
    } else if status.backup {
        rows.push(pick(web!("e2ee.settings.unlock"), Step::Ask(Ask::Unlock)));
    }
    if !status.unlocked {
        rows.push(pick(web!("e2ee.settings.forgot"), Step::Forgot));
    }
    admin::bots::info(rows, keeping(status.keeping), w);
}

fn device(rows: &mut Vec<Choice>, d: Device) {
    if d.current {
        rows.push((
            tr_fmt!(
                "{} · To urządzenie. Klucze od {}.",
                "{} · This device. Keys since {}.",
                "{} · Dieses Gerät. Schlüssel seit {}.",
                d.label,
                day(&d.created_at)
            ),
            Pick::Info,
        ));
        return;
    }
    let seen = tr_fmt!(
        "Ostatnio {}.",
        "Last seen {}.",
        "Zuletzt gesehen {}.",
        day(&d.last_seen_at)
    );
    rows.push(pick(
        format!("{} · {} · {seen}", web!("e2ee.settings.remove"), d.label),
        Step::Remove(d.id, format!("{} · {seen}", d.label)),
    ));
}

/// The pane for a worker report. `names` are the people whose conversations
/// with this account are encrypted.
pub(super) fn show(t: &mut Tools, report: Report, w: u32, names: Vec<String>) {
    let status = match report {
        Report::Status(status) => *status,
        Report::Error(_) => return,
        Report::Code {
            code,
            ticket,
            legacy,
            reset,
        } => return show_code(t, code, ticket, legacy, reset, w),
    };
    forget_code(t);
    let mut rows = vec![];
    recovery(&mut rows, &status, w);
    let conversations = if names.is_empty() {
        web!("e2ee.settings.conversationsNone").to_owned()
    } else {
        tr_fmt!(
            "{}. Szyfrowanie włączasz w profilu osoby w rozmowie; obie strony muszą je potwierdzić.",
            "{}. You turn encryption on in the person's profile beside the conversation; both of you have to confirm it.",
            "{}. Sie schalten die Verschlüsselung im Profil der Person neben der Konversation ein; beide müssen sie bestätigen.",
            names.join(", ")
        )
    };
    admin::bots::info(
        &mut rows,
        &format!("{} · {conversations}", web!("e2ee.settings.conversations")),
        w,
    );
    if status.has_key {
        rows.push((web!("e2ee.settings.devices").into(), Pick::Info));
        match status.devices {
            None => rows.push((web!("e2ee.settings.loadFailed").into(), Pick::Info)),
            Some(list) if list.is_empty() => {
                rows.push((web!("e2ee.settings.devicesEmpty").into(), Pick::Info))
            }
            Some(list) => {
                for d in list {
                    device(&mut rows, d)
                }
            }
        }
    }
    t.show(web!("e2ee.settings.section"), "", rows);
    if let Some(notice) = status.notice {
        t.error = language::worker_message(notice).into();
    }
}

fn show_code(
    t: &mut Tools,
    code: Secret,
    ticket: Option<String>,
    legacy: bool,
    reset: bool,
    w: u32,
) {
    stellarr_ui::text::clear_cache();
    let mut rows = vec![back()];
    admin::bots::info(&mut rows, web!("e2ee.setup.detail"), w);
    if legacy {
        admin::bots::info(&mut rows, web!("e2ee.migrate.detail"), w);
    }
    if reset {
        admin::bots::info(&mut rows, web!("e2ee.forgot.note"), w);
    }
    rows.push(pick("", Step::Code(code.clone(), false)));
    rows.push(pick("", Step::Code(code.clone(), true)));
    admin::bots::info(&mut rows, web!("e2ee.setup.note"), w);
    rows.push(pick(
        web!("e2ee.recovery.saved"),
        Step::Saved(code, ticket, reset),
    ));
    let title = if reset {
        web!("e2ee.reset.title")
    } else {
        web!("e2ee.setup.title")
    };
    t.show(title, "", rows);
}

fn form(t: &mut Tools, ask: Ask, w: u32) {
    let (title, field, detail, button) = match &ask {
        Ask::Unlock => (
            web!("e2ee.settings.unlock"),
            web!("e2ee.recovery.label"),
            web!("e2ee.settings.pinDetail"),
            web!("e2ee.settings.unlock"),
        ),
        Ask::Change { kept, legacy } => (
            web!("e2ee.settings.change"),
            if *legacy {
                tr!("Sześciocyfrowy PIN", "Six-digit PIN", "Sechsstellige PIN")
            } else {
                web!("e2ee.recovery.label")
            },
            if *legacy {
                web!("e2ee.migrate.unlock")
            } else if *kept {
                tr!(
                    "Zostaw puste, żeby użyć klucza z tego urządzenia, albo wpisz obecny kod.",
                    "Leave blank to use the key on this device, or enter the current code.",
                    "Leer lassen, um den Schlüssel auf diesem Gerät zu nutzen, oder den aktuellen Code eingeben."
                )
            } else {
                tr!(
                    "Wpisz obecny kod odzyskiwania.",
                    "Enter the current recovery code.",
                    "Aktuellen Wiederherstellungscode eingeben."
                )
            },
            web!("e2ee.settings.change"),
        ),
        Ask::Password { reset, .. } => (
            web!("account.password"),
            web!("account.password"),
            tr!(
                "Hasło konta (puste dla kont bez hasła)",
                "Account password (blank if none)",
                "Kontopasswort (leer, falls keines)"
            ),
            if *reset {
                web!("e2ee.forgot.submit")
            } else {
                web!("e2ee.setup.done")
            },
        ),
    };
    let mut rows = vec![back(), (field.into(), Pick::Field(0))];
    admin::bots::info(&mut rows, detail, w);
    rows.push(pick(button, Step::Submit(ask)));
    t.show(title, "", rows);
    t.form.private = true;
    t.form.fields = vec![Draft::default()];
    t.selected = 1;
}

/// A row of the pane. Some rows start a worker task.
pub(super) fn choose(t: &mut Tools, step: Step, w: u32) -> Option<Task> {
    match step {
        Step::Run(task) => return Some(task),
        Step::Ask(ask) => form(t, ask, w),
        Step::Submit(ask) => {
            let value = Secret::new(
                t.form
                    .fields
                    .first_mut()
                    .map(|f| std::mem::take(f).body)
                    .unwrap_or_default(),
            );
            let blank = value.reveal().trim().is_empty();
            let task = match ask {
                Ask::Password { ticket, reset } if reset => Task::Reset(ticket, value),
                Ask::Password { ticket, .. } => Task::Replace(ticket, value),
                Ask::Change { kept: true, .. } if blank => Task::Change(Secret::new(String::new())),
                _ if blank => {
                    t.error = language::worker_message("Wpisz kod odzyskiwania.").into();
                    return None;
                }
                Ask::Change { .. } => Task::Change(value),
                Ask::Unlock => Task::Unlock(value),
            };
            return Some(task);
        }
        Step::Forgot => {
            let mut rows = vec![back()];
            admin::bots::info(&mut rows, web!("e2ee.forgot.detail"), w);
            admin::bots::info(&mut rows, web!("e2ee.forgot.note"), w);
            rows.push(pick(
                web!("e2ee.forgot.submit"),
                Step::Run(Task::PrepareReset),
            ));
            t.show(web!("e2ee.forgot.title"), "", rows);
        }
        Step::Remove(id, label) => {
            let mut rows = vec![back(), (label, Pick::Info)];
            admin::bots::info(
                &mut rows,
                tr!(
                    "To urządzenie zostanie wylogowane i nie odczyta już nowych zaszyfrowanych wiadomości.",
                    "That device is signed out and can no longer read new encrypted messages.",
                    "Dieses Gerät wird abgemeldet und kann keine neuen verschlüsselten Nachrichten mehr lesen."
                ),
                w,
            );
            rows.push(pick(
                web!("e2ee.settings.remove"),
                Step::Run(Task::RemoveDevice(id)),
            ));
            t.show(web!("e2ee.settings.removeTitle"), "", rows);
        }
        Step::Code(..) => {}
        Step::Saved(code, None, _) => {
            stellarr_ui::text::clear_cache();
            return Some(Task::Setup(code));
        }
        Step::Saved(_, Some(ticket), reset) => {
            stellarr_ui::text::clear_cache();
            form(t, Ask::Password { ticket, reset }, w);
        }
    }
    None
}

impl ChatScene {
    /// Sends a task unless it would change keys during a call.
    pub(super) fn encryption_task(&mut self, task: Task) {
        if changes_keys(&task)
            && self
                .voice
                .as_ref()
                .is_some_and(|v| v.current.is_some() || v.source().is_some())
        {
            self.tools.error = tr!(
                "Zakończ połączenie przed zmianą kodu.",
                "End the call before changing the code.",
                "Vor dem Codewechsel auflegen."
            )
            .into();
            return;
        }
        self.tools.busy = true;
        self.tools.error.clear();
        self.action = Some(Action::Social(stellarr_client::social::Op::Encryption(
            task,
        )));
    }

    /// A worker answer for the page, if it is still open and waiting.
    pub(crate) fn encryption_report(&mut self, report: Report) {
        let open = self
            .tools
            .choices
            .iter()
            .any(|(_, p)| matches!(p, Pick::Encryption(_)));
        if !open || !self.tools.busy {
            return;
        }
        self.tools.busy = false;
        // A new recovery code is never shown on a shared screen.
        let sharing = self
            .voice
            .as_ref()
            .is_some_and(|v| v.source() == Some(stellarr_client::voice::Source::Screen));
        match report {
            Report::Error(error) => self.tools.error = language::worker_message(error).into(),
            Report::Code { .. } if sharing => self.tools.show(
                tr!(
                    "Zakończ udostępnianie ekranu",
                    "Stop screen sharing",
                    "Bildschirmfreigabe beenden"
                ),
                "",
                vec![entry()],
            ),
            report => {
                let names = self
                    .social
                    .list
                    .conversations
                    .iter()
                    .filter(|c| c.encryption.as_ref().is_some_and(|e| e.state == "on"))
                    .map(|c| c.peer.display_name.clone())
                    .collect();
                show(&mut self.tools, report, self.geometry.w, names)
            }
        }
    }
}

#[cfg(test)]
mod tests;
