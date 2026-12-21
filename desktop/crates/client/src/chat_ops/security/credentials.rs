use super::*;
use reqwest::header::HeaderValue;
use serde::Serialize;

const FRESH: &str = "Potwierdź tożsamość przez MFA lub zaloguj się ponownie.";
#[derive(Deserialize)]
struct Answer {
    result: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Password<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    current_password: Option<&'a str>,
    new_password: &'a str,
}
#[derive(Serialize)]
struct Proof<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    email: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    password: Option<&'a str>,
}
pub(crate) async fn change_password(
    api: &Api,
    current: Secret,
    new: Secret,
) -> ResultWire<HeaderValue> {
    let reply = checked(
        api.session(api.client.post(format!("{}/api/me/password", api.origin)))
            .json(&Password {
                current_password: Some(current.reveal()),
                new_password: new.reveal(),
            }),
    )
    .await?;
    let cookie = crate::auth::cookie(&reply, &api.origin, "session");
    let answer: Answer = crate::http::decode(reply).await?;
    match answer.result.as_str() {
        "changed" => cookie.ok_or(crate::SESSION),
        "too-short" => Err("Nowe hasło jest za krótkie."),
        "same-as-current" => Err("Podaj inne hasło."),
        "wrong-current" => Err("Sprawdź aktualne hasło."),
        "second-step-required" => Err(FRESH),
        _ => Err(INVALID),
    }
}
fn confirmation(origin: &str, link: &str) -> ResultWire<Secret> {
    let bad = "Wklej pełny link potwierdzający z tej instancji.";
    let url = reqwest::Url::parse(link.trim()).map_err(|_| bad)?;
    if url.origin().ascii_serialization() != origin
        || url.path() != "/confirm-email"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(bad);
    }
    let mut pairs = url.query_pairs();
    let (key, value) = pairs.next().ok_or(bad)?;
    if key != "token" || pairs.next().is_some() || value.is_empty() || value.len() > 256 {
        return Err(bad);
    }
    Ok(Secret::new(value.into_owned()))
}
pub(crate) async fn apply(api: &Api, op: Op) -> ResultWire<&'static str> {
    let post =
        |suffix: &str| api.session(api.client.post(format!("{}/api/me/{suffix}", api.origin)));
    let result = match op {
        Op::FirstPassword(new) => {
            checked(post("security/password").json(&Password {
                current_password: None,
                new_password: new.reveal(),
            }))
            .await
            .map_err(refusal)?;
            return Ok("Ustawiono hasło.");
        }
        Op::Email(email, password) => {
            read::<Answer>(post("email").json(&Proof {
                email: Some(email.reveal().trim()),
                password: password.as_ref().map(Secret::reveal),
            }))
            .await?
        }
        Op::ConfirmEmail(link) => {
            #[derive(Serialize)]
            struct Body<'a> {
                token: &'a str,
            }
            let token = confirmation(&api.origin, link.reveal())?;
            read(
                api.client
                    .post(format!("{}/api/auth/email/confirm", api.origin))
                    .json(&Body {
                        token: token.reveal(),
                    }),
            )
            .await?
        }
        Op::Unlink(id, password) if valid_id(&id) => {
            let account: Account =
                read(api.session(api.client.get(format!("{}/api/me/security", api.origin))))
                    .await?;
            if !account.identities.iter().any(|i| i.id == id) {
                // Unlinked meanwhile: the page shows it gone.
                return Ok(super::say::UNLINKED);
            }
            let reply = post(&format!("security/identities/{id}/remove"))
                .json(&Proof {
                    email: None,
                    password: password.as_ref().map(Secret::reveal),
                })
                .send()
                .await
                .map_err(|_| NETWORK)?;
            match reply.status().as_u16() {
                409 => return Err(super::say::LAST_PROVIDER),
                // Unlinked meanwhile: the page shows it gone.
                404 => return Ok(super::say::UNLINKED),
                code => crate::http::status(code).map_err(refusal)?,
            }
            return Ok(super::say::UNLINKED);
        }
        _ => return Err(INVALID),
    };
    match result.result.as_str() {
        "changed" => Ok("Potwierdzono adres e-mail."),
        "sent" => Ok("Sprawdź pocztę i potwierdź zmianę."),
        "invalid" => Err("Link jest nieprawidłowy lub wygasł."),
        "same" => Err("To już jest Twój adres."),
        "taken" => Err("Ten adres jest zajęty."),
        "wrong-password" => Err("Sprawdź aktualne hasło."),
        "mail-unavailable" => Err("Wysyłka poczty jest niedostępna."),
        "second-step-required" => Err(FRESH),
        _ => Err(INVALID),
    }
}
fn refusal(err: &'static str) -> &'static str {
    if err == crate::ACCESS { FRESH } else { err }
}
#[test]
fn confirmation_scope() {
    let origin = "https://chat.test";
    assert!(confirmation(origin, "https://chat.test/confirm-email?token=sample").is_ok());
    for bad in [
        "https://other.test/confirm-email?token=a",
        "https://chat.test/reset-password?token=a",
        "https://chat.test/confirm-email?token=a&token=b",
        "raw",
    ] {
        assert!(confirmation(origin, bad).is_err())
    }
    let request = Op::Password(
        Secret::new("hidden-sample".into()),
        Secret::new("hidden-sample".into()),
    );
    assert!(!format!("{request:?}").contains("hidden-sample"))
}
