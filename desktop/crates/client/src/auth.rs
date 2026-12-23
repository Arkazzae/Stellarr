//! No cookie jar. A pre-authentication cookie is confined to the challenge
//! endpoints, and only the final session is handed to the chat worker.
#[cfg(test)]
mod handoff_tests;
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
}

/// Whether `path` is a provider's sign-in route on this instance, as
/// `/api/auth/oidc` names them: the first provider's or a named one's.
pub(crate) fn login_route(path: &str) -> bool {
    path == "/api/auth/oidc/login"
        || path
            .strip_prefix("/api/auth/oidc/")
            .and_then(|s| s.strip_suffix("/login"))
            .is_some_and(|id| {
                (1..=64).contains(&id.len())
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            })
}

impl Started {
    /// The address the browser opens: the chosen provider's sign-in, which
    /// comes back to this request's approval page. It is built here from the
    /// request id alone, never taken from the server, and the secret stays
    /// in the app.
    fn address(&self, origin: &str, login: &str) -> ResultWire<String> {
        let id = uuid::Uuid::parse_str(&self.request_id).map_err(|_| INVALID)?;
        if !login_route(login) || !(16..=512).contains(&self.secret.len()) {
            return Err(INVALID);
        }
        Ok(format!(
            "{origin}{login}?returnUrl=%2Fapi%2Fauth%2Fdesktop%2Fbrowser%2Fverify%2F{}",
            id.hyphenated()
        ))
    }
}

/// How often the app asks whether the browser approved, and how long it
/// waits: the server keeps a request for two minutes.
const POLL: Duration = if cfg!(test) {
    Duration::from_millis(20)
} else {
    Duration::from_secs(2)
};
const HANDOFF: Duration = Duration::from_secs(120);

/// Signs in through one of the instance's providers in the system browser,
/// with the API's desktop handoff. The app asks for a request and keeps its
/// secret, opens the provider's sign-in at `login`, which comes back to the
/// request's approval page, and trades the approved request for a session of
/// its own. The browser never learns the secret, and the app never sees the
/// browser's cookie. The provider round trip itself, with its state, nonce
/// and PKCE, is between the API and the provider.
///
/// `keep` is "keep me signed in": without it the instance makes the
/// short-lived session of a password sign-in without it.
///
/// `Enroll::Cancel`, or the app dropping the worker, stops the wait.
pub(super) async fn browser(
    client: &Client,
    origin: &str,
    login: &str,
    keep: bool,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<Response> {
    const EXPIRED: &str = "Link wygasł. Rozpocznij logowanie ponownie.";
    if !login_route(login) {
        return Err(INVALID);
    }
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
    let address = started.address(origin, login)?;
    let body = json!({
        "requestId": started.request_id,
        "secret": Secret::new(started.secret).reveal(),
        "keepSignedIn": keep,
    });
    out.emit(Event::Browser(address)).await;
    let exchange = async {
        loop {
            sleep(POLL).await;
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
    };
    let cancel = async {
        loop {
            match rx.recv().await {
                None | Some(Command::Enroll(Enroll::Cancel)) => {
                    return Err(crate::chat_ops::security::say::CANCELLED);
                }
                Some(_) => {}
            }
        }
    };
    timeout(HANDOFF, async {
        tokio::select! {
            result = exchange => result,
            result = cancel => result,
        }
    })
    .await
    .map_err(|_| EXPIRED)?
}

/// A fresh sign-in through the provider `provider` for a change in the
/// security settings: the same handoff as signing in. The new session must
/// be this account's; one of another account is signed out again and
/// refused. The session it replaces is signed out, since nothing holds it
/// any more.
async fn again(
    api: &http::Api,
    provider: &str,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<HeaderValue> {
    use crate::chat_ops::security::say;
    #[derive(Deserialize)]
    struct Who {
        id: String,
    }
    let offered: serde_json::Value =
        http::read(api.client.get(format!("{}/api/auth/oidc", api.origin))).await?;
    let login = crate::entry::providers(&offered)
        .into_iter()
        .find(|p| p.id == provider)
        .ok_or(say::PROVIDER_GONE)?
        .login;
    // The fresh session replaces the one in use. It is long-lived, as every
    // provider sign-in's was: the change does not know whether that one was
    // kept.
    let reply = browser(&api.client, &api.origin, &login, true, rx, out).await?;
    let mut fresh = api.clone();
    fresh.cookie = cookie(&reply, &api.origin, "session").ok_or(INVALID)?;
    let who = |api: &http::Api| {
        http::read::<Who>(api.session(api.client.get(format!("{}/api/me", api.origin))))
    };
    let (was, now) = tokio::join!(who(api), who(&fresh));
    let same = matches!((&was, &now), (Ok(a), Ok(b)) if a.id == b.id);
    if !same {
        let _ = fresh.logout().await;
        was?;
        now?;
        return Err(say::OTHER_ACCOUNT);
    }
    let _ = api.logout().await;
    Ok(fresh.cookie)
}

/// Which provider the person chose to confirm with, by its index among `n`.
async fn provider_within(
    rx: &mut mpsc::Receiver<Command>,
    n: usize,
    wait: Duration,
) -> ResultWire<usize> {
    use crate::chat_ops::security::say;
    loop {
        match timeout(wait, rx.recv()).await.map_err(|_| say::EXPIRED)? {
            Some(Command::Enroll(Enroll::Provider(i))) if i < n => return Ok(i),
            None | Some(Command::Enroll(Enroll::Cancel)) => return Err(say::CANCELLED),
            _ => continue,
        }
    }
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

/// What went wrong with a step that can be tried again, in the web's words
/// (containers/challengeErrors.ts).
mod step {
    pub use crate::chat_ops::security::say::FAILED;
    pub const WRONG: &str = "Ten kod nie pasuje albo już wygasł.";
    pub const TOO_MANY: &str = "Za dużo prób. Spróbuj ponownie za kilka minut.";
    pub const NO_MAIL: &str = "Teraz nie da się wysłać kodu mailem. Użyj innego sposobu.";
    pub const NOT_SENT: &str =
        "Serwer nie wysłał maila. Spróbuj ponownie albo użyj innego sposobu.";
}
/// A sign-in left at its step for longer than the server keeps it.
pub(crate) const TOOK_TOO_LONG: &str = "Logowanie trwało zbyt długo. Zaloguj się ponownie.";

/// Who a second step is for, as the web's chip above it says.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Someone {
    pub username: String,
    pub display_name: String,
    /// The CSS colour the server gave the account, see
    /// [`crate::chat_ops::appearance::color::css`].
    pub avatar_color: String,
}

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
    account: Someone,
    /// The device carries a mark the account remembered.
    #[serde(default)]
    trusted_device_available: bool,
    /// How long a device asked to be remembered is.
    #[serde(default)]
    trusted_device_days: u32,
}
impl Challenge {
    /// A sign-in's second step may remember the device, as the web's does;
    /// the proof a change in the settings asks for never does.
    fn offers_trust(&self) -> bool {
        self.purpose != "reverify"
    }
}

/// The pre-authentication cookie with the mark of a remembered device, as a
/// browser sends both.
fn with_mark(cookie: &HeaderValue, mark: Option<&HeaderValue>) -> HeaderValue {
    let joined = mark.and_then(|mark| {
        let text = format!("{}; {}", cookie.to_str().ok()?, mark.to_str().ok()?);
        HeaderValue::from_str(&text).ok()
    });
    let mut value = joined.unwrap_or_else(|| cookie.clone());
    value.set_sensitive(true);
    value
}

/// Keeps the mark a sign-in's answer set, when the person asked for one.
async fn keep_mark(response: &Response, origin: &str) {
    if let Some(mark) = cookie(response, origin, "trust") {
        crate::kept::trust(origin, &mark).await;
    }
}
/// The second step of a sign-in, or the proof a change in the settings asks
/// for. `mark` is the remembered device's, which the sign-in sent too.
pub(super) async fn challenge(
    client: &Client,
    origin: &str,
    cookie: HeaderValue,
    mark: Option<HeaderValue>,
    response: Response,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<HeaderValue> {
    let challenge: Challenge = http::decode(response).await?;
    let cookie = with_mark(&cookie, mark.as_ref());
    if challenge.status == "mfa_enrollment_required" {
        return enroll(client, origin, cookie, challenge, rx, out)
            .await?
            .ok_or(INVALID);
    }
    if challenge.status != "mfa_required" {
        return Err(INVALID);
    }
    let offer = challenge.offers_trust();
    // The instance found the mark the sign-in sent, as the web's button.
    let known = offer && challenge.trusted_device_available && mark.is_some();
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
    if offer {
        let days = challenge.trusted_device_days;
        out.emit(Event::TrustedDevice { days, known }).await;
        out.emit(Event::Asked(challenge.account)).await;
    }
    let mut remember = false;
    enum Ask {
        Code(usize, String),
        Send(usize),
        Device,
    }
    let waiting = Waiting {
        client,
        origin,
        cookie: &cookie,
    };
    loop {
        let command = timeout(WAIT, rx.recv())
            .await
            .map_err(|_| crate::chat_ops::security::say::EXPIRED)?;
        let ask = match command {
            Some(Command::Enroll(Enroll::Remember(on))) => {
                remember = on && offer;
                continue;
            }
            Some(Command::Enroll(Enroll::Passkey)) if key => {
                let made = passkey::perform(
                    client,
                    origin,
                    passkey::Kind::Second { remember },
                    Some((&challenge.challenge_id, &cookie)),
                    None,
                    rx,
                    out,
                )
                .await;
                match made {
                    Ok(reply) => {
                        keep_mark(&reply, origin).await;
                        return self::cookie(&reply, origin, "session").ok_or(INVALID);
                    }
                    // The step stays, where there are other ways.
                    Err(error) => {
                        let said = passkey::said(error);
                        out.emit(Event::ChallengeMessage(said)).await;
                        continue;
                    }
                }
            }
            Some(Command::Enroll(Enroll::Trusted)) if known => Ask::Device,
            Some(Command::Enroll(Enroll::Trusted)) => {
                out.emit(Event::ChallengeMessage(step::FAILED)).await;
                continue;
            }
            Some(Command::Verify(index, code)) if index <= methods.len() => Ask::Code(index, code),
            Some(Command::SendEmail(index))
                if methods.get(index).is_some_and(|m| m.r#type == "email") =>
            {
                Ask::Send(index)
            }
            None | Some(Command::Enroll(Enroll::Cancel)) => {
                return Err(crate::chat_ops::security::say::CANCELLED);
            }
            _ => return Err(INVALID),
        };
        let mut body = json!({"challengeId":challenge.challenge_id});
        let endpoint = match &ask {
            Ask::Code(index, code) => {
                if let Some(method) = methods.get(*index) {
                    body["methodId"] = json!(method.id);
                }
                body["code"] = json!(code);
                if offer {
                    body["rememberDevice"] = json!(remember);
                }
                "verify"
            }
            Ask::Send(index) => {
                body["methodId"] = json!(methods[*index].id);
                "email/send"
            }
            // A remembered device is not remembered again by being used.
            Ask::Device => {
                body["useTrustedDevice"] = json!(true);
                "verify"
            }
        };
        let sent = waiting.post(endpoint).json(&body).send().await;
        let said = match sent {
            Ok(reply) if reply.status().is_success() && endpoint == "verify" => {
                keep_mark(&reply, origin).await;
                return self::cookie(&reply, origin, "session").ok_or(INVALID);
            }
            Ok(reply) if reply.status().is_success() => mailed(reply).await,
            Ok(reply) => {
                let wrong = match ask {
                    Ask::Code(..) => step::WRONG,
                    Ask::Send(_) | Ask::Device => step::FAILED,
                };
                waiting.trouble(reply, wrong).await?
            }
            Err(_) => Event::ChallengeMessage(step::FAILED),
        };
        out.emit(said).await;
    }
}

/// How long until another code may be mailed, as an answer says it.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Wait {
    retry_after_seconds: Option<u32>,
}
/// A code is on its way to the account's address.
async fn mailed(reply: Response) -> Event {
    let wait: Wait = http::decode(reply).await.unwrap_or_default();
    Event::MailCode {
        sent: true,
        wait: wait.retry_after_seconds.unwrap_or_default(),
    }
}
/// A sign-in the server keeps until its second step is done.
struct Waiting<'a> {
    client: &'a Client,
    origin: &'a str,
    cookie: &'a HeaderValue,
}
impl Waiting<'_> {
    fn post(&self, step: &str) -> reqwest::RequestBuilder {
        self.client
            .post(format!("{}/api/auth/mfa/{step}", self.origin))
            .header(COOKIE, self.cookie.clone())
    }
    async fn lasts(&self) -> bool {
        let pending = self
            .client
            .get(format!("{}/api/auth/mfa/pending", self.origin))
            .header(COOKIE, self.cookie.clone());
        pending.send().await.is_ok_and(|r| r.status().is_success())
    }
    /// Why a step was refused, for the person to try again; an error when
    /// there is nothing left to try. A 401 means either a wrong code, which
    /// `wrong` says, or that the sign-in ran out, and the server knows which.
    async fn trouble(&self, reply: Response, wrong: &'static str) -> ResultWire<Event> {
        Ok(Event::ChallengeMessage(match reply.status().as_u16() {
            401 if self.lasts().await => wrong,
            401 => return Err(crate::chat_ops::security::say::EXPIRED),
            429 => {
                let wait: Wait = http::decode(reply).await.unwrap_or_default();
                if let Some(wait @ ..600) = wait.retry_after_seconds {
                    return Ok(Event::MailCode { sent: false, wait });
                }
                step::TOO_MANY
            }
            409 => step::NO_MAIL,
            502 => step::NOT_SENT,
            _ => step::FAILED,
        }))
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
    /// The key was not used, for a reason the person can mend: the page stays
    /// for another try, with the PIN typed anew.
    Again(&'static str),
    /// A new key for an authenticator app, and its QR code.
    Enter(Secret, Option<Qr>),
    Save(Vec<Secret>),
}
pub enum Enroll {
    Start {
        email: bool,
    },
    Passkey,
    UseKey(Secret),
    Acknowledge,
    Cancel,
    Password(Secret),
    /// The name the new method shows in the list, sent before its code or key.
    Name(String),
    /// Confirm with a fresh sign-in at the provider at this index of
    /// `Event::ProviderProof`.
    Provider(usize),
    /// Remember this device with the second step's answer, as the web's box.
    Remember(bool),
    /// Answer the second step with the device remembered before.
    Trusted,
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

/// How long a step of a ceremony may wait for the person. Running out ends
/// only the ceremony, never the session.
const WAIT: Duration = Duration::from_secs(300);

/// What a change of the account's security came to. A new session cookie
/// means the scene must be rebuilt on it, whatever the change came to.
pub(crate) struct Outcome {
    pub cookie: Option<HeaderValue>,
    pub result: ResultWire<&'static str>,
}

/// Run one change, proving it is the account holder first when the server
/// asks, in the web client's order: a second step when the account has one,
/// else its password, else a fresh sign-in through one of its providers.
pub(crate) async fn change_security(
    action: crate::chat_ops::security::Op,
    api: &http::Api,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> Outcome {
    use crate::chat_ops::security::{Account, Op, say};
    let mut api = api.clone();
    let mut cookie = None;
    let mut proof: Option<Secret> = None;
    let mut reverified = false;
    let mut signed_in_again = false;
    // The web's dialog closes on the proof, before the change goes through.
    // A change with steps of its own goes on in the same dialog here.
    let closes = !matches!(action, Op::Enroll | Op::Regenerate);
    loop {
        let result = match attempt(&action, proof.as_ref(), &api, rx, out).await {
            Ok(Some(session)) => {
                let result = match &action {
                    Op::Link(provider) => {
                        let mut linked = api.clone();
                        linked.cookie = session.clone();
                        linked_now(&linked, provider).await
                    }
                    _ => Ok(action.done()),
                };
                return Outcome {
                    cookie: Some(session),
                    result,
                };
            }
            Ok(None) => Ok(action.done()),
            Err(error) => Err(error),
        };
        if result != Err(say::FRESH) {
            return Outcome { cookie, result };
        }
        let url = format!("{}/api/me/security", api.origin);
        let page: Account = match http::read(api.session(api.client.get(url))).await {
            Ok(page) => page,
            Err(error) => {
                return Outcome {
                    cookie,
                    result: Err(error),
                };
            }
        };
        if page.methods.iter().any(|m| !m.pending) {
            if reverified {
                return Outcome { cookie, result };
            }
            reverified = true;
            match reverify(&api, rx, out).await {
                Ok(session) => {
                    api.cookie = session.clone();
                    cookie = Some(session);
                }
                Err(error) => {
                    return Outcome {
                        cookie,
                        result: Err(error),
                    };
                }
            }
            if closes {
                out.emit(Event::EnrollmentCancelled).await;
            }
        } else if page.has_password {
            let wrong = proof.is_some() || action.password().is_some();
            out.emit(Event::PasswordProof(wrong.then_some(say::WRONG_PASSWORD)))
                .await;
            match password(rx).await {
                Ok(given) => proof = Some(given),
                Err(error) => {
                    return Outcome {
                        cookie,
                        result: Err(error),
                    };
                }
            }
        } else if !signed_in_again {
            signed_in_again = true;
            match at_a_provider(&page, &api, rx, out).await {
                Ok(session) => {
                    api.cookie = session.clone();
                    cookie = Some(session);
                }
                Err(error) => {
                    return Outcome {
                        cookie,
                        result: Err(error),
                    };
                }
            }
            if closes {
                out.emit(Event::EnrollmentCancelled).await;
            }
        } else {
            return Outcome { cookie, result };
        }
    }
}

/// A fresh sign-in at a provider, web providerProof: one of the configured
/// providers the account is linked to, the ones the server accepts it from.
async fn at_a_provider(
    page: &crate::chat_ops::security::Account,
    api: &http::Api,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<HeaderValue> {
    use crate::chat_ops::security::say;
    let mut failed = None;
    let linked: Vec<_> = page
        .identity_providers
        .iter()
        .filter(|p| {
            page.identities
                .iter()
                .any(|i| i.provider_id.as_deref() == Some(p.id.as_str()))
        })
        .collect();
    let names: Vec<_> = linked.iter().map(|p| p.display_name.clone()).collect();
    loop {
        out.emit(Event::ProviderProof(names.clone())).await;
        // Said by the step that asks once more, as the web's does.
        if let Some(error) = failed.take() {
            out.emit(Event::ChallengeMessage(error)).await;
        }
        let i = provider_within(rx, linked.len(), WAIT).await?;
        match again(api, &linked[i].id, rx, out).await {
            Err(error) if !matches!(error, say::CANCELLED | crate::SESSION) => failed = Some(error),
            done => return done,
        }
    }
}

/// The proof of a request made outside the security settings, as the web's
/// confirmSecondStep asks for it. Gives the session that passed it.
pub(crate) async fn second_step(
    api: &http::Api,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<HeaderValue> {
    let url = format!("{}/api/me/security", api.origin);
    let page: crate::chat_ops::security::Account =
        http::read(api.session(api.client.get(url))).await?;
    if page.has_password || page.methods.iter().any(|m| !m.pending) {
        reverify(api, rx, out).await
    } else {
        at_a_provider(&page, api, rx, out).await
    }
}

/// Whether the account now signs in through `provider`, read on the session
/// a link came back with.
async fn linked_now(api: &http::Api, provider: &str) -> ResultWire<&'static str> {
    use crate::chat_ops::security::{Account, say};
    let url = format!("{}/api/me/security", api.origin);
    let page: Account = http::read(api.session(api.client.get(url))).await?;
    if page
        .identities
        .iter()
        .any(|i| i.provider_id.as_deref() == Some(provider))
    {
        Ok(say::LINKED)
    } else {
        Err(say::NOT_LINKED)
    }
}

async fn password(rx: &mut mpsc::Receiver<Command>) -> ResultWire<Secret> {
    password_within(rx, WAIT).await
}
async fn password_within(rx: &mut mpsc::Receiver<Command>, wait: Duration) -> ResultWire<Secret> {
    use crate::chat_ops::security::say;
    loop {
        match timeout(wait, rx.recv()).await.map_err(|_| say::EXPIRED)? {
            Some(Command::Enroll(Enroll::Password(given))) => return Ok(given),
            None | Some(Command::Enroll(Enroll::Cancel)) => return Err(say::CANCELLED),
            _ => continue,
        }
    }
}

async fn reverify(
    api: &http::Api,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<HeaderValue> {
    let url = format!("{}/api/me/security/mfa/reverify/start", api.origin);
    let response = api
        .session(api.client.post(url))
        .json(&json!({}))
        .send()
        .await
        .map_err(|_| NETWORK)?;
    http::status(response.status().as_u16())?;
    let both = preauth(api, &response)?;
    challenge(&api.client, &api.origin, both, None, response, rx, out).await
}

/// The session and the ceremony's pre-authentication cookie together.
fn preauth(api: &http::Api, response: &Response) -> ResultWire<HeaderValue> {
    let preauth = cookie(response, &api.origin, "preauth").ok_or(INVALID)?;
    let mut both = HeaderValue::from_str(&format!(
        "{}; {}",
        api.cookie.to_str().map_err(|_| INVALID)?,
        preauth.to_str().map_err(|_| INVALID)?
    ))
    .map_err(|_| INVALID)?;
    both.set_sensitive(true);
    Ok(both)
}

/// One try at the change. `Some` is the new session cookie.
async fn attempt(
    action: &crate::chat_ops::security::Op,
    proof: Option<&Secret>,
    api: &http::Api,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<Option<HeaderValue>> {
    use crate::chat_ops::security::{Op, credential, say};
    let base = format!("{}/api/me/security", api.origin);
    let url = match action {
        Op::Password(current, new) => {
            return crate::chat_ops::security::change_password(api, current.clone(), new.clone())
                .await
                .map(Some);
        }
        Op::FirstPassword(_) => return credential(api, action.clone()).await.map(|_| None),
        Op::Email(email, own) => {
            let given = proof.or(own.as_ref()).cloned();
            return credential(api, Op::Email(email.clone(), given))
                .await
                .map(|_| None);
        }
        Op::Unlink(id, own) => {
            let given = proof.or(own.as_ref()).cloned();
            return credential(api, Op::Unlink(id.clone(), given))
                .await
                .map(|_| None);
        }
        Op::Reverify => return reverify(api, rx, out).await.map(Some),
        // Linking in the system browser: the sign-in at the provider finds
        // no account linked to the identity, and the web's page for that
        // links it to the account that signs in there with its password.
        // The app then holds the session that browser approved.
        Op::Link(provider) => return again(api, provider, rx, out).await.map(Some),
        Op::Enroll => format!("{base}/mfa/enroll/start"),
        Op::RemoveMethod(id) if http::valid_id(id) => format!("{base}/mfa/{id}/remove"),
        Op::Regenerate => format!("{base}/recovery/regenerate"),
        _ => return Err(INVALID),
    };
    let mut body = json!({});
    if let Some(given) = proof {
        body["password"] = json!(given.reveal());
    }
    let response = api
        .session(api.client.post(url))
        .json(&body)
        .send()
        .await
        .map_err(|_| NETWORK)?;
    match response.status().as_u16() {
        403 => return Err(say::FRESH),
        409 if matches!(action, Op::RemoveMethod(_)) => {
            let answer: serde_json::Value = http::decode(response).await.unwrap_or_default();
            return Err(if answer["code"] == "last-way-in" {
                say::LAST_PASSKEY
            } else {
                say::LAST_REQUIRED
            });
        }
        409 => return Err("Polityka konta nie pozwala na tę zmianę MFA."),
        code => http::status(code)?,
    }
    if let Op::RemoveMethod(_) = action {
        return cookie(&response, &api.origin, "session")
            .map(Some)
            .ok_or(crate::SESSION);
    }
    if *action == Op::Regenerate {
        let answer: Answer = http::decode(response).await?;
        save_codes(answer.recovery_codes.ok_or(INVALID)?, rx, out).await?;
        // Regeneration leaves the current session as it was.
        return Ok(None);
    }
    let both = preauth(api, &response)?;
    let challenge: Challenge = http::decode(response).await?;
    if challenge.status != "mfa_enrollment_required" {
        return Err(INVALID);
    }
    enroll(&api.client, &api.origin, both, challenge, rx, out)
        .await?
        .map(Some)
        .ok_or(say::CANCELLED)
}

/// Sets a second step up. The ways can be changed until one of them is
/// confirmed; each start of the app's makes a new key.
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
    let waiting = Waiting {
        client,
        origin,
        cookie: &credentials,
    };
    out.emit(Event::Enrollment(Enrollment::Choose {
        email: challenge.email_code_available,
        passkey: challenge.passkey_available,
        recovery: challenge.purpose == "recovery",
        account: challenge.account.username.clone(),
    }))
    .await;
    // Setting a step up may remember the device, at sign-in and in the
    // settings, as the web's form offers.
    let days = challenge.trusted_device_days;
    out.emit(Event::TrustedDevice { days, known: false }).await;
    let mut remember = false;
    let mut name = None;
    // The app's method that waits for its first code, and whether a mailed
    // code may be typed.
    let mut app = None;
    let mut by_mail = false;
    enum Asked {
        App,
        Mail,
        Confirm,
    }
    loop {
        let command = timeout(WAIT, rx.recv())
            .await
            .map_err(|_| crate::chat_ops::security::say::EXPIRED)?;
        let mut body = json!({"challengeId":challenge.challenge_id});
        let (asked, sent, wrong) = match command {
            Some(Command::Enroll(Enroll::Name(given))) => {
                name = named(given);
                continue;
            }
            Some(Command::Enroll(Enroll::Remember(on))) => {
                remember = on;
                continue;
            }
            Some(Command::Enroll(Enroll::Passkey)) if challenge.passkey_available => {
                let made = passkey::perform(
                    client,
                    origin,
                    passkey::Kind::Create { remember },
                    Some((&challenge.challenge_id, &credentials)),
                    name.as_deref(),
                    rx,
                    out,
                )
                .await;
                match made {
                    Ok(reply) => return finish(reply, origin, rx, out).await,
                    Err(error) => {
                        let said = passkey::said(error);
                        out.emit(Event::ChallengeMessage(said)).await;
                        continue;
                    }
                }
            }
            Some(Command::Enroll(Enroll::Start { email: false })) => {
                let sent = waiting.post("enroll/totp/start").json(&body).send().await;
                (Asked::App, sent, step::FAILED)
            }
            Some(Command::Enroll(Enroll::Start { email: true }))
                if challenge.email_code_available =>
            {
                let sent = waiting.post("enroll/email/start").json(&body).send().await;
                (Asked::Mail, sent, step::FAILED)
            }
            // The second place is the mailed code's where the app's has one.
            Some(Command::Verify(place, code)) if app.is_some() || by_mail => {
                let code = Secret::new(code);
                body["code"] = json!(code.reveal());
                if let Some(name) = &name {
                    body["name"] = json!(name);
                }
                body["rememberDevice"] = json!(remember);
                let path = match &app {
                    Some(method) if place == 0 => {
                        body["methodId"] = json!(method);
                        "enroll/totp/confirm"
                    }
                    _ => "enroll/email/confirm",
                };
                let sent = waiting.post(path).json(&body).send().await;
                (Asked::Confirm, sent, step::WRONG)
            }
            None | Some(Command::Enroll(Enroll::Cancel)) => return Ok(None),
            _ => continue,
        };
        let reply = match sent {
            Ok(reply) if reply.status().is_success() => reply,
            Ok(reply) => {
                out.emit(waiting.trouble(reply, wrong).await?).await;
                continue;
            }
            Err(_) => {
                out.emit(Event::ChallengeMessage(step::FAILED)).await;
                continue;
            }
        };
        let said = match asked {
            Asked::Confirm => return finish(reply, origin, rx, out).await,
            Asked::Mail => {
                by_mail = true;
                mailed(reply).await
            }
            Asked::App => {
                let started: StartedMethod = http::decode(reply).await?;
                let address = Secret::new(started.otp_auth_uri);
                let secret = Secret::new(started.secret);
                if secret.reveal().len() != 32
                    || data_encoding::BASE32_NOPAD
                        .decode(secret.reveal().as_bytes())
                        .is_err()
                {
                    return Err(INVALID);
                }
                app = Some(started.method_id);
                // Without a usable address the key is still typed in by hand.
                let qr = Qr::otpauth(address.reveal(), secret.reveal());
                Event::Enrollment(Enrollment::Enter(secret, qr))
            }
        };
        out.emit(said).await;
    }
}
/// A method's name as the web client limits it: trimmed, at most 64 characters.
fn named(given: String) -> Option<String> {
    let name: String = given.trim().chars().take(64).collect();
    (!name.is_empty()).then_some(name)
}
async fn finish(
    reply: Response,
    origin: &str,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<Option<HeaderValue>> {
    let session = cookie(&reply, origin, "session").ok_or(INVALID)?;
    keep_mark(&reply, origin).await;
    let answer: Answer = http::decode(reply).await?;
    if let Some(codes) = answer.recovery_codes.filter(|v| !v.is_empty()) {
        save_codes(codes, rx, out).await?;
    }
    Ok(Some(session))
}

pub enum Access {
    Passkey,
    Password,
    /// With the session this device kept for the instance. When none is
    /// kept, or the server no longer takes it, asks what the instance offers
    /// instead, as `Probe`.
    Restore,
    /// Through the identity provider whose sign-in route is `login`, in the
    /// system browser, then joining the server of an invite when there is one.
    Provider {
        login: String,
        join: Option<String>,
    },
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
    #[tokio::test]
    async fn a_step_left_waiting_expires_without_ending_the_session() {
        use crate::chat_ops::security::say;
        let (tx, mut rx) = mpsc::channel(4);
        let wait = Duration::from_millis(20);
        // Nothing answers: the change ends, but not as an ended session.
        assert_eq!(
            password_within(&mut rx, wait).await.err(),
            Some(say::EXPIRED)
        );
        assert_ne!(say::EXPIRED, crate::SESSION);
        tx.send(Command::Enroll(Enroll::Password(Secret::new(
            "sample".into(),
        ))))
        .await
        .unwrap();
        assert_eq!(
            password_within(&mut rx, wait)
                .await
                .map(|s| s.reveal().to_owned()),
            Ok("sample".into())
        );
        tx.send(Command::Enroll(Enroll::Cancel)).await.unwrap();
        assert_eq!(
            password_within(&mut rx, wait).await.err(),
            Some(say::CANCELLED)
        );
    }
    #[test]
    fn method_names_are_trimmed_and_limited_like_the_web() {
        assert_eq!(named("  Laptop ".into()).as_deref(), Some("Laptop"));
        assert_eq!(named("   ".into()), None);
        assert_eq!(named("ż".repeat(80)).map(|n| n.chars().count()), Some(64));
    }
    #[test]
    fn the_approval_address_is_built_from_the_request_id_alone() {
        let id = crate::new_message_id();
        let start = |request_id: &str, secret: &str| Started {
            request_id: request_id.into(),
            secret: secret.into(),
        };
        let secret = "exchange-secret-0123456789";
        let origin = "https://chat.example";
        let suffix = format!("?returnUrl=%2Fapi%2Fauth%2Fdesktop%2Fbrowser%2Fverify%2F{id}");
        for login in ["/api/auth/oidc/login", "/api/auth/oidc/work/login"] {
            let url = start(&id, secret).address(origin, login).unwrap();
            assert_eq!(url, format!("{origin}{login}{suffix}"));
            assert!(!url.contains(secret));
        }
        // The same request id written another way still opens one form.
        let braced = format!("{{{}}}", id.to_uppercase());
        assert_eq!(
            start(&braced, secret)
                .address(origin, "/api/auth/oidc/login")
                .unwrap(),
            format!("{origin}/api/auth/oidc/login{suffix}")
        );
        for bad in ["", "../x", "0f8bcc00-f25f-4084-9a08-62e11f1fab2"] {
            assert!(
                start(bad, secret)
                    .address(origin, "/api/auth/oidc/login")
                    .is_err()
            );
        }
        for short_or_long in ["short".to_owned(), "x".repeat(513)] {
            assert!(
                start(&id, &short_or_long)
                    .address(origin, "/api/auth/oidc/login")
                    .is_err()
            );
        }
        assert!(!login_route(&format!(
            "/api/auth/oidc/{}/login",
            "a".repeat(65)
        )));
        assert!(login_route("/api/auth/oidc/a-1_b/login"));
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
