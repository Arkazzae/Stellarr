use super::*;
use crate::social::Secret;
mod credentials;
pub(crate) use credentials::{apply as credential, change_password};
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Overview,
    Activity,
    Reverify,
    Password(Secret, Secret),
    FirstPassword(Secret),
    Email(Secret, Option<Secret>),
    ConfirmEmail(Secret),
    Unlink(String, Option<Secret>),
    /// Link the provider with this id, through the system browser.
    Link(String),
    Enroll,
    RemoveMethod(String),
    Regenerate,
    Revoke(String),
    RevokeOthers,
    Untrust(String),
}
/// Messages the account security pages compare against. Each one has a
/// translation row in the desktop's worker message table.
pub mod say {
    pub const FRESH: &str = "Potwierdź tożsamość przez MFA lub zaloguj się ponownie.";
    pub const WRONG_PASSWORD: &str = "To hasło nie pasuje.";
    /// A step failed for no reason that has a sentence. This one is the
    /// sign-in's; the settings have their own for it, as on the web.
    pub const FAILED: &str = "Nie udało się potwierdzić. Spróbuj ponownie.";
    /// Refusals of a new password or address, each with the web's own
    /// sentence on the page.
    pub const WRONG_CURRENT: &str = "Sprawdź aktualne hasło.";
    pub const SHORT: &str = "Nowe hasło jest za krótkie.";
    pub const SAME_PASSWORD: &str = "Podaj inne hasło.";
    pub const SAME_EMAIL: &str = "To już jest Twój adres.";
    pub const TAKEN: &str = "Ten adres jest zajęty.";
    pub const NO_MAIL: &str = "Wysyłka poczty jest niedostępna.";
    pub const LAST_PASSKEY: &str = "Ten klucz dostępu to jedyny sposób logowania na Twoje konto. Najpierw ustaw hasło albo połącz konto z dostawcą, a potem go usuń.";
    pub const LAST_REQUIRED: &str =
        "To ostatnia metoda, a serwer wymaga drugiego kroku. Najpierw dodaj inną.";
    pub const LAST_PROVIDER: &str = "Ten dostawca to jedyny sposób logowania na Twoje konto. Najpierw ustaw hasło albo dodaj klucz dostępu, a potem go odłącz.";
    /// web linkAccount.linked
    pub const LINKED: &str = "Możesz już logować się przez tego dostawcę.";
    /// The browser approved without linking, most often because it was
    /// already signed in and skipped the page that links.
    pub const NOT_LINKED: &str = "Nie połączono konta. Jeśli przeglądarka była już zalogowana, wyloguj się w niej i spróbuj jeszcze raz.";
    /// The browser approved a session of another account.
    pub const OTHER_ACCOUNT: &str = "Przeglądarka potwierdziła inne konto. Nic nie zmieniono.";
    pub const PROVIDER_GONE: &str = "Tego dostawcy nie ma już na tej instancji.";
    /// Linking in the browser ends in a password sign-in.
    pub const LINK_IN_WEB: &str = "Konto bez hasła połączysz z kolejnym dostawcą w kliencie web.";
    pub const EXPIRED: &str = "Minął czas na potwierdzenie. Zacznij jeszcze raz.";
    pub const CANCELLED: &str = "Anulowano.";
    pub const PASSWORD_CHANGED: &str = "Hasło zostało zmienione.";
    pub const PASSWORD_SET: &str = "Ustawiono hasło.";
    pub const EMAIL_SENT: &str = "Sprawdź pocztę i potwierdź zmianę.";
    pub const UNLINKED: &str = "Odłączono konto.";
    pub const METHOD_ADDED: &str = "Dodano metodę logowania.";
    pub const METHOD_REMOVED: &str = "Usunięto metodę logowania.";
    pub const CODES_REPLACED: &str = "Zapisano nowe kody zapasowe.";
    pub const CONFIRMED: &str = "Potwierdzono tożsamość.";
    pub const SIGNED_OUT: &str = "Wylogowano sesję.";
    pub const SIGNED_OUT_OTHERS: &str = "Wylogowano pozostałe sesje.";
    pub const UNTRUSTED: &str = "Cofnięto zaufanie urządzenia.";
}
impl Op {
    /// Changes that may need a second step or a password before the server
    /// accepts them. They run on the worker with the command channel, and the
    /// scene is rebuilt when the session cookie changes.
    pub fn restarts_session(&self) -> bool {
        matches!(
            self,
            Self::Enroll
                | Self::RemoveMethod(_)
                | Self::Regenerate
                | Self::Reverify
                | Self::Password(..)
                | Self::FirstPassword(_)
                | Self::Email(..)
                | Self::Unlink(..)
                | Self::Link(_)
        )
    }
    /// The password typed with the change itself, if any.
    pub(crate) fn password(&self) -> Option<&Secret> {
        match self {
            Self::Email(_, p) | Self::Unlink(_, p) => p.as_ref(),
            _ => None,
        }
    }
    pub(crate) fn done(&self) -> &'static str {
        match self {
            Self::Enroll => say::METHOD_ADDED,
            Self::RemoveMethod(_) => say::METHOD_REMOVED,
            Self::Regenerate => say::CODES_REPLACED,
            Self::Password(..) => say::PASSWORD_CHANGED,
            Self::FirstPassword(_) => say::PASSWORD_SET,
            Self::Email(..) => say::EMAIL_SENT,
            Self::Unlink(..) => say::UNLINKED,
            Self::Link(_) => say::LINKED,
            Self::Revoke(_) => say::SIGNED_OUT,
            Self::RevokeOthers => say::SIGNED_OUT_OTHERS,
            Self::Untrust(_) => say::UNTRUSTED,
            _ => say::CONFIRMED,
        }
    }
}
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Session {
    pub id: String,
    pub device: String,
    pub current: bool,
    pub created_at: String,
    pub last_seen_at: String,
    pub expires_at: String,
    pub ip_address: String,
}
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Method {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub pending: bool,
    pub created_at: String,
    pub last_used_at: Option<String>,
    pub email_address: Option<String>,
}
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Trusted {
    pub id: String,
    pub name: String,
    pub device: String,
    pub created_at: String,
    pub expires_at: String,
    pub last_used_at: Option<String>,
}
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub has_password: bool,
    pub identities: Vec<Identity>,
    pub identity_providers: Vec<Provider>,
    pub methods: Vec<Method>,
    pub remaining_recovery_codes: u32,
    pub trusted_devices: Vec<Trusted>,
    #[serde(default)]
    pub requirement: String,
    #[serde(default)]
    pub mfa_required: bool,
    #[serde(default)]
    pub recent_events: Vec<Entry>,
    #[serde(default)]
    pub trusted_device_days: u32,
    #[serde(default)]
    pub email_code_available: bool,
    #[serde(default)]
    pub passkey_available: bool,
}
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Identity {
    pub id: String,
    pub provider_id: Option<String>,
    pub name: String,
    pub created_at: String,
}
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Provider {
    pub id: String,
    pub display_name: String,
}
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Entry {
    pub id: String,
    pub kind: String,
    pub detail: String,
    pub created_at: String,
    pub device: String,
    pub ip_address: String,
}
/// Who is signed in: the security page itself carries no address.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Me {
    pub username: String,
    pub email: Option<String>,
}
#[derive(Debug, Clone, Default)]
pub struct View {
    pub activity: Option<Vec<Entry>>,
    pub message: Option<&'static str>,
    pub account: Account,
    pub sessions: Vec<Session>,
    pub me: Me,
}
/// The page after a change, with what to say about it.
pub(crate) async fn page(api: &Api, message: &'static str) -> ResultView {
    match execute(api, Op::Overview).await {
        Ok(mut view) => {
            view.message = Some(message);
            ResultView::Security(Box::new(view))
        }
        Err(error) => ResultView::Error(error),
    }
}
pub(super) async fn execute(api: &Api, op: Op) -> ResultWire<View> {
    let url = format!("{}/api/me/security", api.origin);
    let list = || read::<Vec<Session>>(api.session(api.client.get(format!("{url}/sessions"))));
    let mut activity = None;
    let mut message = None;
    let req = match op {
        Op::Activity => {
            activity = Some(read(api.session(api.client.get(format!("{url}/events")))).await?);
            None
        }
        Op::ConfirmEmail(_) => {
            message = Some(credentials::apply(api, op).await?);
            None
        }
        Op::Overview => None,
        Op::Revoke(id) if valid_id(&id) => {
            // A session that ended meanwhile is already gone: show the list.
            if list().await?.iter().any(|s| s.id == id && !s.current) {
                message = Some(say::SIGNED_OUT);
                Some(api.client.delete(format!("{url}/sessions/{id}")))
            } else {
                None
            }
        }
        Op::RevokeOthers => {
            message = Some(say::SIGNED_OUT_OTHERS);
            Some(api.client.post(format!("{url}/sessions/revoke-others")))
        }
        Op::Untrust(id) if valid_id(&id) => {
            message = Some(say::UNTRUSTED);
            Some(api.client.delete(format!("{url}/trusted/{id}")))
        }
        _ => return Err(INVALID),
    };
    if let Some(req) = req {
        checked(api.session(req)).await?;
    }
    Ok(View {
        activity,
        message,
        account: read(api.session(api.client.get(&url))).await?,
        sessions: list().await?,
        me: read(api.session(api.client.get(format!("{}/api/me", api.origin)))).await?,
    })
}
