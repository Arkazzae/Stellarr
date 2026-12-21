//! No cookie jar. A pre-authentication cookie is confined to the challenge
//! endpoints, and only the final session is handed to the chat worker.
pub(super) mod passkey;
mod qr;
use crate::{Command, Event, INVALID, NETWORK, Output, ResultWire, http, social::Secret};
pub use qr::Qr;
use reqwest::{
    Client, Response,
    header::{COOKIE, HeaderValue, SET_COOKIE},
};
use serde::Deserialize;
use serde_json::json;
use tokio::{
    sync::mpsc,
    time::{Duration, sleep, timeout},
};

pub(super) fn cookie(response: &Response, origin: &str, kind: &str) -> Option<HeaderValue> {
    let name = if origin.starts_with("https://") {
        format!("__Host-stellarr-{kind}")
    } else {
        format!("stellarr-dev-{kind}")
    };
    let pair = response
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| {
            pair.split_once('=')
                .is_some_and(|(key, value)| key == name && !value.is_empty())
        })?;
    let mut value: HeaderValue = pair.parse().ok()?;
    value.set_sensitive(true);
    Some(value)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Started {
    request_id: String,
    secret: String,
    verification_url: String,
}

impl Started {
    // Match the exact relative approval route built by desktop_login/start.rs.
    // Never pass a server-provided absolute URL or arbitrary query to the OS.
    fn address(&self, origin: &str) -> ResultWire<String> {
        let id = uuid::Uuid::parse_str(&self.request_id).map_err(|_| INVALID)?;
        let suffix = format!("?returnUrl=%2Fapi%2Fauth%2Fdesktop%2Fbrowser%2Fverify%2F{id}");
        let path = self.verification_url.strip_suffix(&suffix).ok_or(INVALID)?;
        let provider = path
            .strip_prefix("/api/auth/oidc/")
            .and_then(|s| s.strip_suffix("/login"));
        if self.secret.is_empty()
            || self.secret.len() > 512
            || !(matches!(path, "/login" | "/api/auth/oidc/login")
                || provider.is_some_and(|s| {
                    !s.is_empty()
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                }))
        {
            return Err(INVALID);
        }
        Ok(format!("{origin}{}", self.verification_url))
    }
}

pub(super) async fn browser(client: &Client, origin: &str, out: &Output) -> ResultWire<Response> {
    const EXPIRED: &str = "Link wygasł. Rozpocznij logowanie ponownie.";
    let base = format!("{origin}/api/auth/desktop/browser");
    let response = client
        .post(format!("{base}/start"))
        .send()
        .await
        .map_err(|_| NETWORK)?;
    if response.status() == 404 {
        return Err("Logowanie SSO jest niedostępne na tej instancji.");
    }
    http::status(response.status().as_u16())?;
    let started: Started = http::decode(response).await?;
    out.emit(Event::Browser(started.address(origin)?)).await;
    let body = json!({"requestId": started.request_id,"secret":started.secret});
    timeout(Duration::from_secs(120), async {
        loop {
            sleep(Duration::from_secs(2)).await;
            let response = client
                .post(format!("{base}/exchange"))
                .json(&body)
                .send()
                .await
                .map_err(|_| NETWORK)?;
            match response.status().as_u16() {
                202 => continue,
                200 => return Ok(response),
                400 => return Err(EXPIRED),
                403 => return Err("Odmowa dostępu. Sprawdź konto w przeglądarce."),
                code => {
                    http::status(code)?;
                    return Err(INVALID);
                }
            }
        }
    })
    .await
    .map_err(|_| EXPIRED)?
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Method {
    id: String,
    name: String,
    r#type: String,
    #[serde(default)]
    email_address: Option<String>,
}

/// Sent after a code went out by email; the UI shows it as a notice.
pub const CODE_SENT: &str = "Wysłano kod. Sprawdź pocztę.";

/// One way through the second step. Verify and SendEmail count in this
/// order; the recovery code is always last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Way {
    pub kind: WayKind,
    /// The name the person gave the method, such as "Phone".
    pub name: String,
    /// The masked address an email code goes to.
    pub address: Option<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WayKind {
    App,
    Email,
    Recovery,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Challenge {
    status: String,
    challenge_id: String,
    methods: Vec<Method>,
    #[serde(default)]
    email_code_available: bool,
    #[serde(default)]
    passkey_available: bool,
    /// "recovery" after an operator reset the account's security.
    #[serde(default)]
    purpose: String,
    #[serde(default)]
    account: ChallengeAccount,
}
#[derive(Deserialize, Default)]
struct ChallengeAccount {
    #[serde(default)]
    username: String,
}

pub(super) async fn challenge(
    client: &Client,
    origin: &str,
    cookie: HeaderValue,
    response: Response,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<HeaderValue> {
    let challenge: Challenge = http::decode(response).await?;
    if challenge.status == "mfa_enrollment_required" {
        return enroll(client, origin, cookie, challenge, rx, out)
            .await?
            .ok_or(INVALID);
    }
    if challenge.status != "mfa_required" {
        return Err(INVALID);
    }
    let key = challenge.methods.iter().any(|m| m.r#type == "passkey");
    let methods: Vec<_> = challenge
        .methods
        .into_iter()
        .filter(|m| matches!(m.r#type.as_str(), "totp" | "email"))
        .collect();
    let mut choices: Vec<_> = methods
        .iter()
        .map(|m| Way {
            kind: if m.r#type == "email" {
                WayKind::Email
            } else {
                WayKind::App
            },
            name: m.name.clone(),
            address: m.email_address.clone(),
        })
        .collect();
    choices.push(Way {
        kind: WayKind::Recovery,
        name: String::new(),
        address: None,
    });
    out.emit(if key {
        Event::ChallengeWithKey(choices)
    } else {
        Event::Challenge(choices)
    })
    .await;
    loop {
        let command = timeout(Duration::from_secs(300), rx.recv())
            .await
            .map_err(|_| crate::SESSION)?;
        let (index, code) = match command {
            Some(Command::Enroll(Enroll::Passkey)) if key => {
                let reply = passkey::perform(
                    client,
                    origin,
                    passkey::Kind::Second,
                    Some((&challenge.challenge_id, &cookie)),
                    rx,
                    out,
                )
                .await?;
                return self::cookie(&reply, origin, "session").ok_or(INVALID);
            }
            Some(Command::Verify(index, code)) if index <= methods.len() => (index, Some(code)),
            Some(Command::SendEmail(index))
                if methods.get(index).is_some_and(|m| m.r#type == "email") =>
            {
                (index, None)
            }
            _ => return Err(INVALID),
        };
        let mut body = json!({"challengeId":challenge.challenge_id});
        if let Some(method) = methods.get(index) {
            body["methodId"] = json!(method.id);
        }
        let endpoint = if let Some(code) = code {
            body["code"] = json!(code);
            "verify"
        } else {
            "email/send"
        };
        let response = client
            .post(format!("{origin}/api/auth/mfa/{endpoint}"))
            .header(COOKIE, cookie.clone())
            .json(&body)
            .send()
            .await
            .map_err(|_| NETWORK)?;
        let message = match response.status().as_u16() {
            200..=299 if endpoint == "verify" => {
                return self::cookie(&response, origin, "session").ok_or(INVALID);
            }
            200..=299 => CODE_SENT,
            400 | 401 => "Sprawdź kod lub rozpocznij logowanie ponownie.",
            429 => "Zbyt wiele prób. Poczekaj chwilę.",
            code => {
                http::status(code)?;
                return Err(INVALID);
            }
        };
        out.emit(Event::ChallengeMessage(message)).await;
    }
}

#[derive(Debug)]
pub enum Enrollment {
    /// `recovery` after an operator reset; `account` is the username the
    /// recovery codes are saved under.
    Choose {
        email: bool,
        passkey: bool,
        recovery: bool,
        account: String,
    },
    Key(String),
    /// The authenticator key and its QR code; neither for an emailed code.
    Enter(Option<Secret>, Option<Qr>),
    Save(Vec<Secret>),
}
pub enum Enroll {
    Start { email: bool },
    Passkey,
    UseKey(Secret),
    Acknowledge,
    Cancel,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    recovery_codes: Option<Vec<String>>,
}

async fn save_codes(
    codes: Vec<String>,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<()> {
    let codes: Vec<_> = codes.into_iter().map(Secret::new).collect();
    if codes.is_empty()
        || codes.len() > 10
        || codes.iter().any(|c| {
            let c = c.reveal();
            c.is_empty() || !c.is_ascii() || c.len() > 32
        })
    {
        return Err(INVALID);
    }
    out.emit(Event::Enrollment(Enrollment::Save(codes))).await;
    while let Some(command) = rx.recv().await {
        if matches!(command, Command::Enroll(Enroll::Acknowledge)) {
            return Ok(());
        }
    }
    Err(crate::SESSION)
}

pub(crate) async fn change_mfa(
    action: crate::chat_ops::security::Op,
    api: &http::Api,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<Option<HeaderValue>> {
    use crate::chat_ops::security::Op;
    let base = format!("{}/api/me/security", api.origin);
    if let Op::Password(current, new) = action {
        return crate::chat_ops::security::change_password(api, current, new)
            .await
            .map(Some);
    }
    let url = match &action {
        Op::Reverify => format!("{base}/mfa/reverify/start"),
        Op::Enroll => format!("{base}/mfa/enroll/start"),
        Op::RemoveMethod(id) if http::valid_id(id) => format!("{base}/mfa/{id}/remove"),
        Op::Regenerate => format!("{base}/recovery/regenerate"),
        _ => return Err(INVALID),
    };
    let response = api
        .session(api.client.post(url))
        .json(&json!({}))
        .send()
        .await
        .map_err(|_| NETWORK)?;
    if response.status().as_u16() == 403 {
        return Err("Zaloguj się ponownie, aby potwierdzić tożsamość.");
    }
    if response.status().as_u16() == 409 {
        return Err("Polityka konta nie pozwala na tę zmianę MFA.");
    }
    http::status(response.status().as_u16())?;
    if let Op::RemoveMethod(_) = action {
        return cookie(&response, &api.origin, "session")
            .map(Some)
            .ok_or(crate::SESSION);
    }
    if action == Op::Regenerate {
        let answer: Answer = http::decode(response).await?;
        save_codes(answer.recovery_codes.ok_or(INVALID)?, rx, out).await?;
        // Regeneration leaves the current session unchanged.
        return Ok(Some(api.cookie.clone()));
    }
    let preauth = cookie(&response, &api.origin, "preauth").ok_or(INVALID)?;
    let mut both = HeaderValue::from_str(&format!(
        "{}; {}",
        api.cookie.to_str().map_err(|_| INVALID)?,
        preauth.to_str().map_err(|_| INVALID)?
    ))
    .map_err(|_| INVALID)?;
    both.set_sensitive(true);
    if action == Op::Reverify {
        return challenge(&api.client, &api.origin, both, response, rx, out)
            .await
            .map(Some);
    }
    let challenge: Challenge = http::decode(response).await?;
    if challenge.status != "mfa_enrollment_required" {
        return Err(INVALID);
    }
    enroll(&api.client, &api.origin, both, challenge, rx, out).await
}

async fn enroll(
    client: &Client,
    origin: &str,
    credentials: HeaderValue,
    challenge: Challenge,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<Option<HeaderValue>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct StartedMethod {
        method_id: String,
        secret: String,
        #[serde(default)]
        otp_auth_uri: String,
    }
    let post = |kind: &str, step: &str| {
        client
            .post(format!("{origin}/api/auth/mfa/enroll/{kind}/{step}"))
            .header(COOKIE, credentials.clone())
    };
    out.emit(Event::Enrollment(Enrollment::Choose {
        email: challenge.email_code_available,
        passkey: challenge.passkey_available,
        recovery: challenge.purpose == "recovery",
        account: challenge.account.username.clone(),
    }))
    .await;
    let email = loop {
        match timeout(Duration::from_secs(300), rx.recv())
            .await
            .map_err(|_| crate::SESSION)?
        {
            Some(Command::Enroll(Enroll::Passkey)) if challenge.passkey_available => {
                let reply = passkey::perform(
                    client,
                    origin,
                    passkey::Kind::Create,
                    Some((&challenge.challenge_id, &credentials)),
                    rx,
                    out,
                )
                .await?;
                return finish(reply, origin, rx, out).await;
            }
            Some(Command::Enroll(Enroll::Start { email }))
                if !email || challenge.email_code_available =>
            {
                break email;
            }
            None | Some(Command::Enroll(Enroll::Cancel)) => return Ok(None),
            _ => continue,
        }
    };
    let kind = if email { "email" } else { "totp" };
    let mut body = json!({"challengeId":challenge.challenge_id});
    let start = http::checked(post(kind, "start").json(&body)).await?;
    let (secret, qr) = if email {
        (None, None)
    } else {
        let started: StartedMethod = http::decode(start).await?;
        let address = Secret::new(started.otp_auth_uri);
        let secret = Secret::new(started.secret);
        if secret.reveal().len() != 32
            || data_encoding::BASE32_NOPAD
                .decode(secret.reveal().as_bytes())
                .is_err()
        {
            return Err(INVALID);
        }
        body["methodId"] = json!(started.method_id);
        // Without a usable address the key is still typed in by hand.
        let qr = Qr::otpauth(address.reveal(), secret.reveal());
        (Some(secret), qr)
    };
    out.emit(Event::Enrollment(Enrollment::Enter(secret, qr)))
        .await;
    loop {
        let code = match timeout(Duration::from_secs(300), rx.recv())
            .await
            .map_err(|_| crate::SESSION)?
        {
            Some(Command::Verify(0, code)) => Secret::new(code),
            None | Some(Command::Enroll(Enroll::Cancel)) => return Ok(None),
            _ => continue,
        };
        body["code"] = json!(code.reveal());
        let reply = post(kind, "confirm")
            .json(&body)
            .send()
            .await
            .map_err(|_| NETWORK)?;
        if matches!(reply.status().as_u16(), 400 | 401) {
            out.emit(Event::ChallengeMessage(
                "Sprawdź kod lub rozpocznij ponownie.",
            ))
            .await;
            continue;
        }
        http::status(reply.status().as_u16())?;
        return finish(reply, origin, rx, out).await;
    }
}
async fn finish(
    reply: Response,
    origin: &str,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<Option<HeaderValue>> {
    let session = cookie(&reply, origin, "session").ok_or(INVALID)?;
    let answer: Answer = http::decode(reply).await?;
    if let Some(codes) = answer.recovery_codes.filter(|v| !v.is_empty()) {
        save_codes(codes, rx, out).await?;
    }
    Ok(Some(session))
}

pub enum Access {
    Passkey,
    Password,
    Browser,
    Register {
        email: String,
        display_name: String,
        code: Secret,
        founder: bool,
    },
    Forgot {
        email: String,
    },
    Reset {
        token: Secret,
    },
    /// What the instance offers before sign-in. Answers Recovery::Instance.
    Probe,
    /// Where an invite leads. Answers Recovery::Invite.
    Invite {
        code: String,
    },
    /// The owner's account with the instance's first server, then its first
    /// invite through Event::Founded.
    Found {
        email: String,
        display_name: String,
        code: Secret,
        server: Box<crate::entry::Plan>,
    },
    /// Password sign-in, then joining the server of an invite.
    Join {
        code: String,
    },
    /// The credential an operator printed after resetting an account's security.
    Redeem {
        credential: Secret,
    },
}
#[derive(Debug)]
pub enum Recovery {
    Requested,
    Reset,
    Instance(crate::entry::Facts),
    Invite(Option<crate::entry::Preview>),
    /// Sign-in needs the operator's recovery credential first.
    Redeem,
}

/// Accept a pasted token or an exact same-origin mail link. No URL is fetched.
pub(super) fn token(origin: &str, input: &str) -> ResultWire<Secret> {
    let input = input.trim();
    let error = "Wklej prawidłowy link z tej instancji lub sam token.";
    if input.is_empty() {
        return Err(error);
    }
    if !input.contains(['/', ':', '?']) {
        return Ok(Secret::new(input.into()));
    }
    let url = reqwest::Url::parse(input).map_err(|_| error)?;
    if url.origin().ascii_serialization() != origin
        || url.path() != "/reset-password"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(error);
    }
    let mut tokens = url.query_pairs().filter(|(k, _)| k == "token");
    let (_, value) = tokens.next().ok_or(error)?;
    if tokens.next().is_some() || value.is_empty() {
        return Err(error);
    }
    Ok(Secret::new(value.into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_matching_local_approval_is_opened() {
        let id = crate::new_message_id();
        let start = |url: String| Started {
            request_id: id.clone(),
            secret: "exchange-secret".into(),
            verification_url: url,
        };
        let suffix = format!("?returnUrl=%2Fapi%2Fauth%2Fdesktop%2Fbrowser%2Fverify%2F{id}");
        let origin = "https://chat.example";
        for path in [
            "/login",
            "/api/auth/oidc/login",
            "/api/auth/oidc/work/login",
        ] {
            let url = start(format!("{path}{suffix}")).address(origin).unwrap();
            assert_eq!(url, format!("{origin}{path}{suffix}"));
        }
        for path in [
            "https://evil.example/login",
            "//evil.example/login",
            "/api/auth/oidc/../login",
            "/api/auth/oidc/%2F/login",
            "/login?secret=exchange-secret",
            "/api/auth/oidc/a/b/login",
        ] {
            assert!(start(format!("{path}{suffix}")).address(origin).is_err());
        }
        assert!(start(format!("/login{suffix}x")).address(origin).is_err());
    }
    #[test]
    fn reset_links_belong_to_the_chosen_instance() {
        let origin = "https://example.test";
        assert_eq!(
            token(origin, "https://example.test/reset-password?token=a%2Bb")
                .unwrap()
                .reveal(),
            "a+b"
        );
        for url in [
            "https://other.test/reset-password?token=x",
            "https://example.test/reset-password?token=x&token=y",
            "https://example.test/other?token=x",
        ] {
            assert!(token(origin, url).is_err());
        }
    }
}
