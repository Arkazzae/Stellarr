//! No cookie jar. A pre-authentication cookie is confined to the challenge
//! endpoints, and only the final session is handed to the chat worker.
use crate::{Command, Event, INVALID, NETWORK, Output, ResultWire, http};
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
struct Method {
    id: String,
    name: String,
    r#type: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Challenge {
    status: String,
    challenge_id: String,
    methods: Vec<Method>,
}

pub(super) async fn challenge(
    client: &Client,
    origin: &str,
    cookie: HeaderValue,
    response: Response,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<Response> {
    let challenge: Challenge = http::decode(response).await?;
    if challenge.status == "mfa_enrollment_required" {
        return Err("Najpierw skonfiguruj weryfikację dwuetapową w przeglądarce.");
    }
    if challenge.status != "mfa_required" {
        return Err(INVALID);
    }
    let methods: Vec<_> = challenge
        .methods
        .into_iter()
        .filter(|m| matches!(m.r#type.as_str(), "totp" | "email"))
        .collect();
    let mut choices: Vec<_> = methods
        .iter()
        .map(|m| {
            let email = m.r#type == "email";
            let kind = if email { "E-mail" } else { "Aplikacja" };
            (format!("{kind} · {}", m.name), email)
        })
        .collect();
    choices.push(("Kod zapasowy".into(), false));
    out.emit(Event::Challenge(choices)).await;
    loop {
        let command = timeout(Duration::from_secs(300), rx.recv())
            .await
            .map_err(|_| crate::SESSION)?;
        let (index, code) = match command {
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
            200..=299 if endpoint == "verify" => return Ok(response),
            200..=299 => "Wysłano kod. Sprawdź pocztę.",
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
}
