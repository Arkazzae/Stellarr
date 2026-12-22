//! The provider sign-in through the system browser, against a stand-in API
//! on a loopback port: which address the browser is given, what the app
//! trades for its session, how a wait ends, and the fresh sign-in a change
//! asks of an account with neither a password nor a second step.
use super::*;
use crate::chat_ops::security::{Op, say};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// One request the stand-in saw.
#[derive(Clone, Debug, Default)]
struct Seen {
    method: String,
    path: String,
    cookie: String,
    body: String,
}
type Reply = (u16, Option<String>, String);

/// A stand-in API: one request per connection, each answered by `answer`
/// with a status, an optional `Set-Cookie` line and a JSON body.
fn stand_in(
    mut answer: impl FnMut(&Seen) -> Reply + Send + 'static,
) -> (String, Arc<Mutex<Vec<Seen>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let mut reader = BufReader::new(stream);
            let mut head = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                head.push_str(&line);
            }
            let header = |name: &str| {
                head.lines().find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case(name).then(|| v.trim().to_owned())
                })
            };
            let length = header("content-length")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let mut body = vec![0; length];
            if reader.read_exact(&mut body).is_err() {
                continue;
            }
            let mut first = head.lines().next().unwrap_or_default().split(' ');
            let request = Seen {
                method: first.next().unwrap_or_default().into(),
                path: first.next().unwrap_or_default().into(),
                cookie: header("cookie").unwrap_or_default(),
                body: String::from_utf8_lossy(&body).into(),
            };
            let (status, set, text) = answer(&request);
            log.lock().unwrap().push(request);
            let mut out = format!(
                "HTTP/1.1 {status} Stand-in\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                text.len()
            );
            if let Some(line) = set {
                out.push_str(&format!("Set-Cookie: {line}\r\n"));
            }
            out.push_str("\r\n");
            out.push_str(&text);
            let _ = reader.get_mut().write_all(out.as_bytes());
        }
    });
    (origin, seen)
}

fn output() -> (Output, mpsc::Receiver<Event>) {
    let (events, rx) = mpsc::channel(16);
    (
        Output {
            events,
            wake: Box::new(|| {}),
        },
        rx,
    )
}

fn client() -> Client {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
}

const SECRET: &str = "stand-in-exchange-secret-0123456789abcdef";
const WORK: &str = "/api/auth/oidc/work/login";

fn started(id: &str) -> Reply {
    let body = json!({
        "requestId": id,
        "secret": SECRET,
        "verificationUrl": format!("/login?returnUrl=%2Fapi%2Fauth%2Fdesktop%2Fbrowser%2Fverify%2F{id}"),
        "expiresAt": "2026-12-21T12:00:00Z",
    });
    (200, None, body.to_string())
}
fn pending() -> Reply {
    (202, None, r#"{"status":"pending"}"#.into())
}
fn signed_in(value: &str) -> Reply {
    (
        200,
        Some(format!("stellarr-dev-session={value}; Path=/; HttpOnly")),
        "{}".into(),
    )
}
fn verify(origin: &str, login: &str, id: &str) -> String {
    format!("{origin}{login}?returnUrl=%2Fapi%2Fauth%2Fdesktop%2Fbrowser%2Fverify%2F{id}")
}

#[tokio::test]
async fn the_browser_gets_the_chosen_provider_and_never_the_secret() {
    let id = crate::new_message_id();
    let mut polls = 0;
    let start_id = id.clone();
    let (origin, seen) = stand_in(move |r| match r.path.as_str() {
        "/api/auth/desktop/browser/start" => started(&start_id),
        "/api/auth/desktop/browser/exchange" => {
            polls += 1;
            if polls < 3 {
                pending()
            } else {
                signed_in("fresh")
            }
        }
        _ => (404, None, String::new()),
    });
    let (out, mut events) = output();
    let (_tx, mut rx) = mpsc::channel(4);
    let reply = browser(&client(), &origin, WORK, false, &mut rx, &out)
        .await
        .unwrap();
    assert_eq!(
        cookie(&reply, &origin, "session").unwrap(),
        "stellarr-dev-session=fresh"
    );
    let Ok(Event::Browser(url)) = events.try_recv() else {
        panic!("no address for the browser")
    };
    // The provider the person chose, back to this request's approval page,
    // and not the server's address, which names the generic sign-in page.
    assert_eq!(url, verify(&origin, WORK, &id));
    assert!(!url.contains(SECRET));
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 4);
    assert_eq!(
        (seen[0].method.as_str(), seen[0].path.as_str()),
        ("POST", "/api/auth/desktop/browser/start")
    );
    // Every poll trades the very request and secret the start gave, and
    // asks for the session "keep me signed in" chose.
    for exchange in &seen[1..] {
        let body: Value = serde_json::from_str(&exchange.body).unwrap();
        assert_eq!(
            body,
            json!({"requestId": id, "secret": SECRET, "keepSignedIn": false})
        );
        assert!(exchange.cookie.is_empty());
    }
}

#[tokio::test]
async fn a_kept_sign_in_asks_for_the_long_lived_session() {
    let id = crate::new_message_id();
    let (origin, seen) = stand_in(move |r| match r.path.as_str() {
        "/api/auth/desktop/browser/start" => started(&id),
        _ => signed_in("kept"),
    });
    let (out, _events) = output();
    let (_tx, mut rx) = mpsc::channel(4);
    browser(&client(), &origin, WORK, true, &mut rx, &out)
        .await
        .unwrap();
    let seen = seen.lock().unwrap();
    let body: Value = serde_json::from_str(&seen[1].body).unwrap();
    assert_eq!(body["keepSignedIn"], true);
}

#[tokio::test]
async fn only_the_instances_own_routes_and_requests_are_followed() {
    let (origin, seen) = stand_in(|r| match r.path.as_str() {
        "/api/auth/desktop/browser/start" => started("../../evil"),
        _ => signed_in("never"),
    });
    let (out, mut events) = output();
    let (_tx, mut rx) = mpsc::channel(4);
    for login in [
        "https://evil.example/login",
        "//evil.example/api/auth/oidc/login",
        "/api/auth/oidc/../login",
        "/api/auth/oidc/%2F/login",
        "/api/auth/oidc/a/b/login",
        "/api/auth/oidc/work/login?next=x",
        "/login",
    ] {
        assert_eq!(
            browser(&client(), &origin, login, true, &mut rx, &out)
                .await
                .err(),
            Some(INVALID),
            "{login}"
        );
    }
    assert!(seen.lock().unwrap().is_empty());
    // A request id that is not one is never put in an address.
    assert_eq!(
        browser(&client(), &origin, WORK, true, &mut rx, &out)
            .await
            .err(),
        Some(INVALID)
    );
    assert!(events.try_recv().is_err());
    let paths: Vec<_> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|r| r.path.clone())
        .collect();
    assert_eq!(paths, ["/api/auth/desktop/browser/start"]);
}

#[tokio::test]
async fn a_refused_or_run_out_request_ends_the_wait() {
    for (status, said) in [
        (400, "Link wygasł. Rozpocznij logowanie ponownie."),
        (403, "Odmowa dostępu. Sprawdź konto w przeglądarce."),
    ] {
        let id = crate::new_message_id();
        let (origin, _) = stand_in(move |r| match r.path.as_str() {
            "/api/auth/desktop/browser/start" => started(&id),
            _ => (status, None, "{}".into()),
        });
        let (out, _events) = output();
        let (_tx, mut rx) = mpsc::channel(4);
        assert_eq!(
            browser(&client(), &origin, WORK, true, &mut rx, &out)
                .await
                .err(),
            Some(said)
        );
    }
    let (origin, _) = stand_in(|_| (404, None, "{}".into()));
    let (out, _events) = output();
    let (_tx, mut rx) = mpsc::channel(4);
    assert_eq!(
        browser(&client(), &origin, WORK, true, &mut rx, &out)
            .await
            .err(),
        Some("Logowanie SSO jest niedostępne na tej instancji.")
    );
}

#[tokio::test]
async fn a_closed_browser_is_left_by_cancelling() {
    let id = crate::new_message_id();
    // Nobody approves: the browser was closed.
    let (origin, seen) = stand_in(move |r| match r.path.as_str() {
        "/api/auth/desktop/browser/start" => started(&id),
        _ => pending(),
    });
    let (out, mut events) = output();
    let (tx, mut rx) = mpsc::channel(4);
    let driver = async {
        assert!(matches!(events.recv().await, Some(Event::Browser(_))));
        // Other commands do not end the wait: it asks on after one, by the
        // second question surely having read it.
        let asked = seen.lock().unwrap().len();
        tx.send(Command::Enroll(Enroll::Acknowledge)).await.unwrap();
        let asks = async {
            while seen.lock().unwrap().len() < asked + 2 {
                tokio::time::sleep(POLL).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(10), asks)
            .await
            .expect("it stopped asking");
        tx.send(Command::Enroll(Enroll::Cancel)).await.unwrap();
    };
    let http = client();
    let (result, ()) = tokio::join!(browser(&http, &origin, WORK, true, &mut rx, &out), driver);
    assert_eq!(result.err(), Some(say::CANCELLED));
    // An app that drops the worker ends it the same way.
    drop(tx);
    assert_eq!(
        browser(&client(), &origin, WORK, true, &mut rx, &out)
            .await
            .err(),
        Some(say::CANCELLED)
    );
}

/// What the stand-in account looks like and did.
#[derive(Default)]
struct Account {
    /// The id `/api/me` names for the fresh session.
    fresh_user: &'static str,
    /// Whether the fresh session's page lists the `default` provider linked.
    linked_default: bool,
    signed_out: Vec<String>,
}

fn account_page(linked_default: bool) -> String {
    let mut identities = vec![
        json!({"id": "i1", "providerId": "work", "name": "Praca", "createdAt": "2026-12-01T10:00:00Z"}),
    ];
    if linked_default {
        identities.push(json!({"id": "i2", "providerId": "default", "name": "Firma", "createdAt": "2026-12-21T10:00:00Z"}));
    }
    json!({
        "hasPassword": false,
        "identities": identities,
        "identityProviders": [
            {"id": "default", "displayName": "Firma"},
            {"id": "work", "displayName": "Praca"},
            {"id": "lab", "displayName": "Lab"},
        ],
        "methods": [],
        "remainingRecoveryCodes": 0,
        "trustedDevices": [],
    })
    .to_string()
}

/// A passwordless account linked to `work`, whose old session is not fresh.
fn passwordless(state: Arc<Mutex<Account>>) -> (http::Api, Arc<Mutex<Vec<Seen>>>) {
    let id = crate::new_message_id();
    let (origin, seen) = stand_in(move |r| {
        let fresh = r.cookie == "stellarr-dev-session=fresh";
        let mut account = state.lock().unwrap();
        match (r.method.as_str(), r.path.as_str()) {
            ("POST", "/api/me/security/password") if fresh => (204, None, String::new()),
            ("POST", "/api/me/security/password") => (403, None, "{}".into()),
            ("GET", "/api/me/security") => {
                (200, None, account_page(fresh && account.linked_default))
            }
            ("GET", "/api/auth/oidc") => (
                200,
                None,
                json!({"enabled": true, "providers": [
                    {"id": "default", "displayName": "Firma", "loginUrl": "/api/auth/oidc/login", "signUp": false},
                    {"id": "work", "displayName": "Praca", "loginUrl": WORK, "signUp": true},
                ]})
                .to_string(),
            ),
            ("POST", "/api/auth/desktop/browser/start") => started(&id),
            ("POST", "/api/auth/desktop/browser/exchange") => signed_in("fresh"),
            ("GET", "/api/me") => {
                let user = if fresh { account.fresh_user } else { "u1" };
                (200, None, json!({"id": user}).to_string())
            }
            ("POST", "/api/auth/logout") => {
                account.signed_out.push(r.cookie.clone());
                (204, None, String::new())
            }
            _ => (404, None, String::new()),
        }
    });
    let api = http::Api {
        origin,
        cookie: HeaderValue::from_static("stellarr-dev-session=old"),
        server: String::new(),
        client: client(),
    };
    (api, seen)
}

/// Runs a change and answers its steps: the provider at `choice` when the
/// change asks for one, or a cancel when there is none or it asks once more.
async fn run(api: &http::Api, op: Op, mut choice: Option<usize>) -> (Outcome, Vec<Event>) {
    let (out, mut events) = output();
    let (tx, mut rx) = mpsc::channel(4);
    let mut seen = Vec::new();
    let driver = async {
        while let Some(event) = events.recv().await {
            if let Event::ProviderProof(_) = &event {
                let answer = choice.take().map_or(Enroll::Cancel, Enroll::Provider);
                tx.send(Command::Enroll(answer)).await.unwrap();
            }
            seen.push(event);
        }
    };
    let change = async {
        let outcome = change_security(op, api, &mut rx, &out).await;
        drop(out);
        outcome
    };
    let (outcome, ()) = tokio::join!(change, driver);
    (outcome, seen)
}

#[tokio::test]
async fn a_passwordless_change_is_confirmed_by_signing_in_at_its_provider_again() {
    let state = Arc::new(Mutex::new(Account {
        fresh_user: "u1",
        ..Default::default()
    }));
    let (api, seen) = passwordless(state.clone());
    let (outcome, events) = run(
        &api,
        Op::FirstPassword(Secret::new("Qa7!fresh-password".into())),
        Some(0),
    )
    .await;
    assert_eq!(outcome.result, Ok(say::PASSWORD_SET));
    assert_eq!(
        outcome.cookie.unwrap(),
        HeaderValue::from_static("stellarr-dev-session=fresh")
    );
    // web providerProof: only the configured providers the account is
    // linked to, so Firma and Lab are not offered.
    let offered: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::ProviderProof(names) => Some(names.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(offered, [vec!["Praca".to_owned()]]);
    let opened: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::Browser(url) => Some(url.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(opened.len(), 1);
    assert!(opened[0].starts_with(&format!("{}{WORK}?returnUrl=", api.origin)));
    // Nothing more is asked, so the steps are off the screen.
    assert!(matches!(events.last(), Some(Event::EnrollmentCancelled)));
    // The session it replaced is signed out; the change went through on the
    // fresh one.
    assert_eq!(
        state.lock().unwrap().signed_out,
        ["stellarr-dev-session=old"]
    );
    let seen = seen.lock().unwrap();
    let last = seen.iter().rfind(|r| r.path == "/api/me/security/password");
    assert_eq!(last.unwrap().cookie, "stellarr-dev-session=fresh");
    // The fresh session is long-lived, as the provider sign-in's was.
    let traded = seen
        .iter()
        .find(|r| r.path == "/api/auth/desktop/browser/exchange")
        .unwrap();
    let body: Value = serde_json::from_str(&traded.body).unwrap();
    assert_eq!(body["keepSignedIn"], true);
}

#[tokio::test]
async fn a_sign_in_of_another_account_is_undone_and_refused() {
    let state = Arc::new(Mutex::new(Account {
        fresh_user: "u2",
        ..Default::default()
    }));
    let (api, seen) = passwordless(state.clone());
    let (outcome, events) = run(
        &api,
        Op::FirstPassword(Secret::new("Qa7!fresh-password".into())),
        Some(0),
    )
    .await;
    // The step says it and asks once more, until it is given up.
    let after = |e: &Event| matches!(e, Event::ChallengeMessage(m) if *m == say::OTHER_ACCOUNT);
    let said = events.iter().position(after).unwrap();
    assert!(matches!(&events[said - 1], Event::ProviderProof(_)));
    assert_eq!(said, events.len() - 1);
    assert_eq!(outcome.result, Err(say::CANCELLED));
    assert!(outcome.cookie.is_none());
    // The other account's session ends; this one stays.
    assert_eq!(
        state.lock().unwrap().signed_out,
        ["stellarr-dev-session=fresh"]
    );
    let seen = seen.lock().unwrap();
    let tries = seen
        .iter()
        .filter(|r| r.path == "/api/me/security/password")
        .count();
    assert_eq!(tries, 1);
}

#[tokio::test]
async fn a_cancelled_choice_asks_no_browser() {
    let state = Arc::new(Mutex::new(Account::default()));
    let (api, seen) = passwordless(state.clone());
    let (outcome, events) = run(
        &api,
        Op::FirstPassword(Secret::new("Qa7!fresh-password".into())),
        None,
    )
    .await;
    assert_eq!(outcome.result, Err(say::CANCELLED));
    assert!(outcome.cookie.is_none());
    assert!(!events.iter().any(|e| matches!(e, Event::Browser(_))));
    assert!(
        !seen
            .lock()
            .unwrap()
            .iter()
            .any(|r| r.path.starts_with("/api/auth/desktop"))
    );
    assert!(state.lock().unwrap().signed_out.is_empty());
}

#[tokio::test]
async fn a_link_says_whether_the_provider_was_linked() {
    for linked in [true, false] {
        let state = Arc::new(Mutex::new(Account {
            fresh_user: "u1",
            linked_default: linked,
            ..Default::default()
        }));
        let (api, _) = passwordless(state.clone());
        let (outcome, events) = run(&api, Op::Link("default".into()), None).await;
        assert_eq!(
            outcome.result,
            if linked {
                Ok(say::LINKED)
            } else {
                Err(say::NOT_LINKED)
            }
        );
        // Either way the app now holds the session the browser approved.
        assert_eq!(
            outcome.cookie.unwrap(),
            HeaderValue::from_static("stellarr-dev-session=fresh")
        );
        let opened = events.iter().find_map(|e| match e {
            Event::Browser(url) => Some(url.clone()),
            _ => None,
        });
        assert!(
            opened
                .unwrap()
                .starts_with(&format!("{}/api/auth/oidc/login?returnUrl=", api.origin))
        );
    }
    let state = Arc::new(Mutex::new(Account::default()));
    let (api, seen) = passwordless(state);
    let (outcome, _) = run(&api, Op::Link("gone".into()), None).await;
    assert_eq!(outcome.result, Err(say::PROVIDER_GONE));
    assert!(
        !seen
            .lock()
            .unwrap()
            .iter()
            .any(|r| r.path.starts_with("/api/auth/desktop"))
    );
}
