//! The account's end-to-end encryption settings: the recovery code, the key
//! kept on this device and every device holding keys, as the web settings
//! pane shows them. Conversations unlock in the direct message view.
use crate::social::Secret;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Task {
    /// The account, this device and, with an account key, all devices.
    Status,
    /// Opens the backup and keeps the account key on this device.
    Unlock(Secret),
    /// A recovery code for an account without keys.
    Prepare,
    /// Creates the account key once the code from `Prepare` is saved.
    Setup(Secret),
    /// A replacement code. An empty current code uses the kept key.
    Change(Secret),
    /// Saves the replacement from `Change` after the account password.
    Replace(String, Secret),
    /// New account keys and a code when the old keys are lost.
    PrepareReset,
    /// Replaces the account keys after the account password.
    Reset(String, Secret),
    /// Removes another device's keys and signs it out.
    RemoveDevice(String),
}

#[derive(Debug)]
pub enum Report {
    Status(Box<Status>),
    /// A new recovery code to save. Without a ticket it sets up the account.
    Code {
        code: Secret,
        ticket: Option<String>,
        legacy: bool,
        reset: bool,
        /// The account has a password, which confirms the ticket.
        password: bool,
    },
    /// The code or PIN was wrong. After so many more the server deletes the
    /// backup.
    WrongCode(u32),
    /// The task failed, already worded.
    Error(&'static str),
    /// The server wants a fresh proof before it takes new keys. Its steps
    /// follow like those of a change of the account's security, until the
    /// same comes with `false` and then the task's own report.
    Proof(bool),
}

/// The account's key backup, as the unlock dialogs need it before a code
/// is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backup {
    /// The backup is the old six-digit PIN kind (`recoveryVersion` 1).
    pub legacy: bool,
    /// Unlock attempts left before the server deletes the backup; none
    /// without a backup.
    pub remaining: Option<u32>,
}

/// An unlock refused because the code or PIN was wrong. The attempts left
/// come with `Op::BackupState` afterwards.
pub const WRONG_CODE: &str = "Błędny kod odzyskiwania.";
/// An empty code asked for the account key kept on this device, and this
/// device keeps none. Nothing was tried against the backup, so no attempt
/// was spent; the recovery code is needed.
pub const NO_KEPT_KEY: &str = "Wpisz kod odzyskiwania.";
/// The last wrong attempt deleted the backup; only new keys help.
pub const BACKUP_DELETED: &str = "Po dziesięciu błędnych próbach kopia klucza została usunięta. Na odblokowanym urządzeniu możesz utworzyć nową kopię.";

/// There is no backup to open.
pub const BACKUP_MISSING: &str = "Kopia klucza jest niedostępna. Sprawdź odblokowane urządzenie.";
/// The backup opened, or was sealed, for another account key.
pub const BACKUP_UNUSABLE: &str =
    "Ta kopia nie pasuje do klucza konta. Sprawdź inne odblokowane urządzenie.";
/// What was typed is neither a recovery code nor a PIN; no attempt was spent.
pub const NOT_A_CODE: &str = "Sprawdź format wpisanych danych.";
/// The server takes no more attempts for now; none was spent.
pub const TOO_MANY: &str = "Za dużo prób. Spróbuj ponownie za kilka minut.";
/// The backup could not be read for any other reason.
pub const UNREADABLE: &str = "Nie udało się odczytać kopii kluczy. Spróbuj ponownie.";
/// The account password given with a new code was wrong.
pub const WRONG_PASSWORD: &str = "To nie jest Twoje obecne hasło.";
/// New keys need a second step, or for an account without a password a sign-in
/// at its provider, passed in the last few minutes.
pub const SECOND_STEP: &str = "Potwierdź drugi krok logowania, żeby wymienić kopię klucza.";
/// The proof for new keys starts a new session, which would end the transfer.
pub const TRANSFER_FIRST: &str = "Najpierw zakończ transfer.";
/// The account key was replaced elsewhere while the new code was on screen.
pub const KEY_CHANGED: &str =
    "Klucz konta zmienił się na innym urządzeniu. Użyj tutaj jego kodu odzyskiwania.";
/// The new backup was not saved for any other reason.
pub const NOT_REPLACED: &str =
    "Nie udało się wymienić kopii. Sprawdź połączenie i spróbuj ponownie.";

/// A send, encrypted call or unlock refused because the safety code changed
/// or was said to differ. Compare the code and confirm it again first.
pub const CODE_CHANGED: &str = "Zmiana kodu bezpieczeństwa. Sprawdź tożsamość rozmówcy.";

/// An unlock, send or encrypted call gave up after four rounds in which
/// someone else's key or conversation key kept arriving first, as the web
/// gives up. Nothing is wrong with the code; trying again usually works.
pub const GAVE_UP: &str = "Klucze rozmowy wciąż się zmieniają. Spróbuj ponownie.";

/// A message refused because encryption was switched off meanwhile, in the
/// web's words for a failed send. The next send reads the keys again, finds
/// encryption off and says the conversation changed.
pub const SEND_FAILED: &str = "Nie udało się wysłać wiadomości. Spróbuj ponownie.";

/// What this device keeps about a person's safety code, as the web keeps
/// its verifications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verification {
    /// Never compared on this device.
    Unverified,
    /// Compared and confirmed: the code as five-digit groups joined by
    /// spaces, and when, as an RFC 3339 time. A different code shown now
    /// means the keys changed since.
    Confirmed { code: String, at: String },
    /// The codes were said to differ. Sends, a new conversation key and new
    /// encrypted calls are refused with [`CODE_CHANGED`] until the code is
    /// confirmed again. `Op::Unlock` then answers `View::History`: messages
    /// under codes confirmed before still open, as on the web.
    Differs,
}

/// Where this device keeps the account key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keeping {
    /// Sealed under a key in the system keystore.
    Device,
    /// In memory until sign-out or exit: keys are not kept on this device.
    Session,
    /// The system has no keystore service.
    Missing,
    /// The keystore is locked.
    Locked,
    /// The person did not let the app read its key in the keystore.
    Refused,
    /// The keystore failed or did not answer.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub label: String,
    pub created_at: String,
    pub last_seen_at: String,
    pub current: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub has_key: bool,
    /// The account key is open on this device.
    pub unlocked: bool,
    pub backup: bool,
    /// A legacy PIN backup that needs a recovery code.
    pub migration: bool,
    pub keeping: Keeping,
    /// None when the list could not be loaded.
    pub devices: Option<Vec<Device>>,
    /// The outcome of the task, already worded.
    pub notice: Option<&'static str>,
}
