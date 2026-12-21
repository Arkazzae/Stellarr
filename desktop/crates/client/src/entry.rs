//! Requests of the account screens that need no session: what an instance
//! offers, where an invite leads, and the field a registration was refused
//! for. Each answers once through [crate::Recovery] or a refusal constant.
use crate::{Command, Enroll, Event, INVALID, NETWORK, Output, ResultWire, http};
use reqwest::{Client, header::COOKIE, header::HeaderValue};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

/// Registration refusals by field, in the order the web form reports them.
pub const SETUP_REFUSED: &str = "Kod konfiguracji się nie zgadza.";
pub const NAME_REFUSED: &str = "Podaj wyświetlaną nazwę do 64 znaków.";
pub const USERNAME_TAKEN: &str = "Ta nazwa użytkownika jest zajęta.";
pub const EMAIL_REFUSED: &str = "Tego adresu e-mail nie można użyć.";
pub const PASSWORD_REFUSED: &str = "Hasło musi mieć od 8 do 256 znaków.";
pub const INVITE_REFUSED: &str = "To zaproszenie już nie działa.";
pub const SERVER_REFUSED: &str = "Sprawdź nazwę i opis serwera.";
pub const CHANNEL_REFUSED: &str = "Sprawdź nazwy kanałów.";
pub const TOO_MANY: &str = "Zbyt wiele prób. Spróbuj za kilka minut.";
/// The operator's recovery credential was not accepted.
pub const REDEEM_REFUSED: &str = "Ten kod odzyskiwania nie działa.";

/// What the sign-in page shows about an instance before anyone signs in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    /// The instance server's name, "Stellarr" before it has one.
    pub name: String,
    /// No account exists yet: the owner sets the instance up.
    pub setup: bool,
    /// Provider names in the server's order. Desktop sign-in goes through the
    /// browser, which offers the choice when there is more than one.
    pub providers: Vec<String>,
    pub passkey: bool,
}

/// Where an invite leads, as web InvitePage shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Preview {
    pub server: String,
    pub description: String,
    pub channel: Option<String>,
    pub inviter: String,
    pub expires: Option<String>,
}

/// The first server of a new instance, as the setup steps describe it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub name: String,
    pub description: String,
    pub text: String,
    pub voice: Option<String>,
}

async fn json(client: &Client, url: String) -> ResultWire<Value> {
    http::read(client.get(url)).await
}

pub(crate) async fn facts(client: &Client, origin: &str) -> ResultWire<Facts> {
    let (about, registration, oidc, passkey) = tokio::join!(
        json(client, format!("{origin}/.well-known/stellarr/client")),
        json(client, format!("{origin}/api/auth/registration")),
        json(client, format!("{origin}/api/auth/oidc")),
        json(client, format!("{origin}/api/auth/passkey")),
    );
    let (about, registration) = (about?, registration?);
    if about["product"] != "stellarr" {
        return Err(INVALID);
    }
    let text = |v: &Value| v.as_str().map(str::to_owned);
    Ok(Facts {
        name: text(&about["instanceName"]).ok_or(INVALID)?,
        setup: registration["setupRequired"].as_bool().ok_or(INVALID)?,
        providers: oidc
            .ok()
            .filter(|o| o["enabled"] == true)
            .and_then(|o| o["providers"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|p| text(&p["displayName"]))
            .collect(),
        passkey: passkey.is_ok_and(|p| p["available"] == true),
    })
}

/// Valid invites preview; every unusable one answers 404 alike.
pub(crate) async fn invite(
    client: &Client,
    origin: &str,
    code: &str,
) -> ResultWire<Option<Preview>> {
    if code.is_empty()
        || code.len() > 128
        || !code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Ok(None);
    }
    let response = client
        .get(format!("{origin}/api/invites/{code}"))
        .send()
        .await
        .map_err(|_| NETWORK)?;
    if response.status().as_u16() == 404 {
        return Ok(None);
    }
    http::status(response.status().as_u16())?;
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Named {
        #[serde(default)]
        name: String,
        #[serde(default)]
        description: String,
        #[serde(default)]
        display_name: String,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Shown {
        server: Named,
        channel: Option<Named>,
        inviter: Named,
        expires_at: Option<String>,
    }
    let shown: Shown = http::decode(response).await?;
    Ok(Some(Preview {
        server: shown.server.name,
        description: shown.server.description,
        channel: shown.channel.map(|c| c.name),
        inviter: shown.inviter.display_name,
        expires: shown.expires_at,
    }))
}

/// The owner's first invite, shown on the last setup step. The worker opens
/// the instance only after the owner moves on.
pub(crate) async fn founded(
    client: &Client,
    origin: &str,
    cookie: &HeaderValue,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<()> {
    let request = client
        .post(format!("{origin}/api/admin/invites"))
        .header(COOKIE, cookie.clone())
        .json(&json!({}));
    let link = http::read::<Value>(request)
        .await
        .ok()
        .and_then(|invite| invite["url"].as_str().map(str::to_owned));
    out.emit(Event::Founded(link)).await;
    while let Some(command) = rx.recv().await {
        if matches!(command, Command::Enroll(Enroll::Acknowledge)) {
            return Ok(());
        }
    }
    Err(crate::SESSION)
}

/// Joins the server of an invite after sign-in and returns its id.
pub(crate) async fn join(
    client: &Client,
    origin: &str,
    cookie: &HeaderValue,
    code: &str,
) -> ResultWire<String> {
    if code.is_empty()
        || !code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(INVALID);
    }
    let request = client
        .post(format!("{origin}/api/invites/{code}/join"))
        .header(COOKIE, cookie.clone());
    let joined: Value = http::read(request).await?;
    joined["id"]
        .as_str()
        .filter(|id| http::valid_id(id))
        .map(str::to_owned)
        .ok_or(INVALID)
}

/// The first refused field of a 400 answer to registration, in web order.
pub(crate) fn refusal(problem: &Value) -> &'static str {
    let fields = problem["errors"].as_object();
    let has = |name: &str| fields.is_some_and(|f| f.contains_key(name));
    [
        ("setupCode", SETUP_REFUSED),
        ("displayName", NAME_REFUSED),
        ("username", USERNAME_TAKEN),
        ("email", EMAIL_REFUSED),
        ("password", PASSWORD_REFUSED),
        ("inviteCode", INVITE_REFUSED),
        ("server", SERVER_REFUSED),
        ("channels", CHANNEL_REFUSED),
    ]
    .into_iter()
    .find(|(name, _)| has(name))
    .map_or("Sprawdź dane, hasło i kod rejestracji.", |(_, m)| m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn refusals_follow_the_web_field_order() {
        let problem = json!({"errors": {"username": ["Taken"], "setupCode": ["No"]}});
        assert_eq!(refusal(&problem), SETUP_REFUSED);
        assert_eq!(refusal(&json!({"errors": {"email": ["x"]}})), EMAIL_REFUSED);
        assert_eq!(
            refusal(&json!({"errors": {"channels": ["x"]}})),
            CHANNEL_REFUSED
        );
        assert_eq!(
            refusal(&json!({"title": "Conflict"})),
            "Sprawdź dane, hasło i kod rejestracji."
        );
    }
}
