use super::*;
use crate::social::Secret;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Seen = Arc<Mutex<Vec<(String, String, Value)>>>;

// A local stand-in for the account endpoints. `route` answers a method,
// path and JSON body with a status and a JSON reply.
fn serve(route: impl Fn(&str, &str, &Value) -> (u16, Value) + Send + 'static) -> (Api, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let seen: Seen = Arc::default();
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let mut stream = BufReader::new(stream);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                if stream.read_line(&mut headers).unwrap_or(0) == 0 {
                    break;
                }
            }
            let length = headers
                .to_lowercase()
                .lines()
                .find_map(|l| l.strip_prefix("content-length: ")?.trim().parse().ok())
                .unwrap_or(0);
            let mut body = vec![0; length];
            let _ = stream.read_exact(&mut body);
            let mut words = headers.split_whitespace();
            let method = words.next().unwrap_or("").to_owned();
            let path = words.next().unwrap_or("").to_owned();
            let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let (status, reply) = route(&method, &path, &body);
            log.lock().unwrap().push((method, path, body));
            let reply = if status == 204 {
                String::new()
            } else {
                reply.to_string()
            };
            let _ = write!(
                stream.into_inner(),
                "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
        }
    });
    let api = Api {
        origin,
        cookie: "mock=only".parse().unwrap(),
        server: "srv".into(),
        client: reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap(),
    };
    (api, seen)
}

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../tests/support/web-epoch.json")).unwrap()
}

fn account(own: &Value) -> Value {
    json!({
        "accountKey": own,
        "backup": {"version":2,"iterations":600000,"failedAttempts":0},
        "device": null,
        "recoveryVersion": 2
    })
}

fn devices() -> Value {
    json!({"devices":[
        {"id":"this-device","algorithm":"x25519","publicKey":"k","label":"Stellarr Desktop",
         "createdAt":"2026-12-01T10:00:00Z","lastSeenAt":null,"current":true},
        {"id":"old-laptop","algorithm":"x25519","publicKey":"k","label":"Fire\u{7}fox",
         "createdAt":"2026-11-01T10:00:00Z","lastSeenAt":"2026-12-20T09:30:00Z","current":false},
        {"id":"../bad","label":"x","current":false}
    ]})
}

async fn kept(store: &Arc<locker::Memory>, dir: &std::path::Path) -> Vault {
    Vault::new(
        Locker::with(
            store.clone(),
            dir.to_owned(),
            "https://chat.example.test",
            "me",
        )
        .await,
    )
}

fn status(report: Report) -> Status {
    match report {
        Report::Status(status) => *status,
        other => panic!("expected a status: {other:?}"),
    }
}

struct Dir(std::path::PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn dir() -> Dir {
    Dir(std::env::temp_dir().join(format!("stellarr-settings-{}", crate::new_message_id())))
}

#[tokio::test]
async fn status_lists_clean_devices_and_whether_the_key_is_kept() {
    let f = fixture();
    let own = f["keys"]["self"]["accountKey"].clone();
    let state = account(&own);
    let (api, seen) = serve(move |_, path, _| match path {
        "/api/me/encryption" => (200, state.clone()),
        "/api/me/encryption/devices" => (200, devices()),
        _ => (404, json!({})),
    });
    let dir = dir();
    let store = Arc::new(locker::Memory::default());
    let mut vault = kept(&store, &dir.0).await;
    let first = status(vault.settings(&api, Task::Status).await.unwrap());
    assert!(first.has_key && first.backup && !first.unlocked && !first.migration);
    assert_eq!(first.keeping, Keeping::Device);
    let list = first.devices.unwrap();
    assert_eq!(list.len(), 2);
    assert!(list[0].current && list[0].last_seen_at.is_empty());
    assert_eq!(list[1].label, "Firefox");

    let (_, enc) = backup_keys(f["code"].as_str().unwrap(), &f["params"]).unwrap();
    let payload = account_key(&enc, &f["answer"], &own).unwrap().payload;
    vault.locker.keep(&own, &payload).await;
    let second = status(vault.settings(&api, Task::Status).await.unwrap());
    assert!(second.unlocked);
    // Reading the status never touches the backup.
    assert!(
        !seen
            .lock()
            .unwrap()
            .iter()
            .any(|(_, p, _)| p.contains("/backup"))
    );
}

#[tokio::test]
async fn a_device_list_that_fails_is_reported_but_a_session_end_stops() {
    let f = fixture();
    let state = account(&f["keys"]["self"]["accountKey"]);
    for (code, ends) in [(500, false), (401, true)] {
        let state = state.clone();
        let (api, _) = serve(move |_, path, _| match path {
            "/api/me/encryption" => (200, state.clone()),
            _ => (code, json!({})),
        });
        let result = Vault::default().settings(&api, Task::Status).await;
        if ends {
            assert!(matches!(result, Err(crate::SESSION)));
        } else {
            let status = status(result.unwrap());
            assert!(status.devices.is_none());
            assert_eq!(status.keeping, Keeping::Session);
        }
    }
}

#[tokio::test]
async fn unlocking_in_settings_keeps_the_key_for_conversations() {
    let f = fixture();
    let own = f["keys"]["self"]["accountKey"].clone();
    let state = account(&own);
    let mut params = f["params"].clone();
    params["remainingAttempts"] = 10.into();
    let answer = f["answer"].clone();
    let (api, seen) = serve(move |method, path, _| match (method, path) {
        ("GET", "/api/me/encryption") => (200, state.clone()),
        ("GET", "/api/me/encryption/devices") => (200, devices()),
        ("GET", "/api/me/encryption/backup") => (200, params.clone()),
        ("POST", "/api/me/encryption/backup/unlock") => (200, answer.clone()),
        _ => (404, json!({})),
    });
    let dir = dir();
    let store = Arc::new(locker::Memory::default());
    let mut vault = kept(&store, &dir.0).await;
    assert_eq!(
        vault
            .settings(&api, Task::Unlock(Secret::new(String::new())))
            .await
            .unwrap_err(),
        CODE
    );
    let code = Secret::new(f["code"].as_str().unwrap().into());
    let done = status(vault.settings(&api, Task::Unlock(code)).await.unwrap());
    assert!(done.unlocked);
    assert_eq!(
        done.notice,
        Some("Odblokowano klucz konta na tym urządzeniu.")
    );
    // A restart opens the same key without the code.
    let mut restarted = kept(&store, &dir.0).await;
    assert!(restarted.locker.account(&own).await.unwrap().is_some());
    assert_eq!(
        seen.lock()
            .unwrap()
            .iter()
            .filter(|(_, p, _)| p == "/api/me/encryption/backup/unlock")
            .count(),
        1
    );
}

#[tokio::test]
async fn removing_a_device_deletes_only_that_device() {
    let f = fixture();
    let state = account(&f["keys"]["self"]["accountKey"]);
    let (api, seen) = serve(move |method, path, _| match (method, path) {
        ("GET", "/api/me/encryption") => (200, state.clone()),
        ("GET", "/api/me/encryption/devices") => (200, devices()),
        ("DELETE", "/api/me/encryption/devices/old-laptop") => (204, Value::Null),
        _ => (404, json!({})),
    });
    let mut vault = Vault::default();
    assert_eq!(
        vault
            .settings(&api, Task::RemoveDevice("../x".into()))
            .await
            .unwrap_err(),
        INVALID
    );
    let done = status(
        vault
            .settings(&api, Task::RemoveDevice("old-laptop".into()))
            .await
            .unwrap(),
    );
    assert_eq!(done.notice, Some("Usunięto klucze z urządzenia."));
    let deletes: Vec<_> = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|(m, ..)| m == "DELETE")
        .map(|(_, p, _)| p.clone())
        .collect();
    assert_eq!(deletes, vec!["/api/me/encryption/devices/old-laptop"]);
}

#[tokio::test]
async fn a_reset_replaces_lost_keys_without_the_old_private_key() {
    let f = fixture();
    let old = f["keys"]["self"]["accountKey"].clone();
    let state = Arc::new(Mutex::new(account(&old)));
    let shared = state.clone();
    let (api, seen) = serve(move |method, path, body| match (method, path) {
        ("GET", "/api/me/encryption") => (200, shared.lock().unwrap().clone()),
        ("GET", "/api/me/encryption/devices") => (200, devices()),
        ("POST", "/api/me/encryption/account-key/reset") => {
            let key =
                json!({"keyId":"new-key-1","algorithm":"x25519","publicKey":body["publicKey"]});
            *shared.lock().unwrap() = account(&key);
            let backup =
                json!({"version":2,"iterations":body["backup"]["iterations"],"failedAttempts":0});
            (
                200,
                json!({"accountKey":key,"backup":backup,"revokedDevices":1}),
            )
        }
        _ => (404, json!({})),
    });
    let dir = dir();
    let store = Arc::new(locker::Memory::default());
    let mut vault = kept(&store, &dir.0).await;
    let Report::Code {
        code,
        ticket: Some(_),
        legacy: false,
        reset: true,
        // A security answer that cannot be read keeps the password field.
        password: true,
    } = vault.settings(&api, Task::PrepareReset).await.unwrap()
    else {
        panic!("expected a reset code")
    };
    assert_eq!(code.reveal().len(), 71);
    assert_eq!(
        vault
            .settings(&api, Task::Reset("other".into(), Secret::new("pw".into())))
            .await
            .unwrap_err(),
        "Zmiana kodu wygasła."
    );
    let Report::Code { ticket, .. } = vault.settings(&api, Task::PrepareReset).await.unwrap()
    else {
        panic!("expected a reset code")
    };
    let ticket = ticket.unwrap();
    let done = status(
        vault
            .settings(&api, Task::Reset(ticket, Secret::new("pw".into())))
            .await
            .unwrap(),
    );
    assert!(done.unlocked);
    let requests = seen.lock().unwrap();
    let (_, _, body) = requests
        .iter()
        .find(|(_, p, _)| p == "/api/me/encryption/account-key/reset")
        .unwrap();
    assert_eq!(body["expectedAccountKeyId"], old["keyId"]);
    assert_eq!(body["currentPassword"], "pw");
    assert_eq!(body["algorithm"], "x25519");
    assert!(body.get("migrateFromKeyId").is_none());
    assert_ne!(body["publicKey"], old["publicKey"]);
    assert_eq!(body["backup"]["iterations"], 600000);
    // Nothing secret leaves in the clear.
    assert!(!body.to_string().contains(code.reveal()));
    assert!(!body.to_string().contains("privateKey"));
}

#[tokio::test]
async fn a_new_code_says_whether_the_password_confirms_it() {
    let f = fixture();
    let own = f["keys"]["self"]["accountKey"].clone();
    for (security, password) in [
        ((200, json!({"hasPassword": false})), Some(false)),
        ((200, json!({"hasPassword": true})), Some(true)),
        ((401, json!({})), None),
    ] {
        let state = account(&own);
        let (api, _) = serve(move |method, path, _| match (method, path) {
            ("GET", "/api/me/encryption") => (200, state.clone()),
            ("GET", "/api/me/security") => security.clone(),
            _ => (404, json!({})),
        });
        let dir = dir();
        let store = Arc::new(locker::Memory::default());
        let mut vault = kept(&store, &dir.0).await;
        let result = vault.settings(&api, Task::PrepareReset).await;
        match password {
            Some(password) => {
                let Ok(Report::Code { password: has, .. }) = result else {
                    panic!("expected a reset code")
                };
                assert_eq!(has, password);
            }
            // A session that ended stops here.
            None => assert!(matches!(result, Err(crate::SESSION))),
        }
    }
}

#[tokio::test]
async fn a_refused_unlock_says_why() {
    use crate::encryption::{
        BACKUP_DELETED, BACKUP_MISSING, Backup, NOT_A_CODE, TOO_MANY, UNREADABLE,
    };
    let f = fixture();
    let own = f["keys"]["self"]["accountKey"].clone();
    let mut params = f["params"].clone();
    params["remainingAttempts"] = 9.into();
    let good = f["code"].as_str().unwrap();
    for (typed, refused, reply, told) in [
        (
            good,
            403,
            json!({"code":"pin-incorrect","remainingAttempts":8}),
            Ok(8),
        ),
        (
            good,
            410,
            json!({"code":"backup-deleted","remainingAttempts":0}),
            Err(BACKUP_DELETED),
        ),
        (
            good,
            404,
            json!({"code":"backup-missing"}),
            Err(BACKUP_MISSING),
        ),
        (good, 429, json!({}), Err(TOO_MANY)),
        (good, 500, json!({}), Err(UNREADABLE)),
        (good, 401, json!({}), Err(crate::SESSION)),
        // Never sent, so no attempt is spent.
        ("12AB", 200, json!({}), Err(NOT_A_CODE)),
    ] {
        let mut state = account(&own);
        state["backup"]["remainingAttempts"] = 8.into();
        let params = params.clone();
        let (api, seen) = serve(move |method, path, _| match (method, path) {
            ("GET", "/api/me/encryption") => (200, state.clone()),
            ("GET", "/api/me/encryption/backup") => (200, params.clone()),
            ("POST", "/api/me/encryption/backup/unlock") => (refused, reply.clone()),
            _ => (404, json!({})),
        });
        let dir = dir();
        let store = Arc::new(locker::Memory::default());
        let mut vault = kept(&store, &dir.0).await;
        let code = Secret::new(typed.into());
        let result = vault.settings(&api, Task::Unlock(code)).await;
        match told {
            Ok(left) => assert!(matches!(result, Ok(Report::WrongCode(n)) if n == left)),
            Err(why) => assert_eq!(result.unwrap_err(), why),
        }
        let sent = seen.lock().unwrap().iter().any(|(m, ..)| m == "POST");
        assert_eq!(sent, typed == good);
        // The attempts left are read before the next try.
        assert_eq!(
            Vault::backup_state(&api).await.unwrap(),
            Backup {
                legacy: false,
                remaining: Some(8)
            }
        );
    }
    // A backup of another account key opens, but its key is of no use.
    let mut state = account(&own);
    state["accountKey"]["publicKey"] = f["keys"]["peer"]["accountKey"]["publicKey"].clone();
    let answer = f["answer"].clone();
    let (api, _) = serve(move |method, path, _| match (method, path) {
        ("GET", "/api/me/encryption") => (200, state.clone()),
        ("GET", "/api/me/encryption/backup") => (200, params.clone()),
        ("POST", "/api/me/encryption/backup/unlock") => (200, answer.clone()),
        _ => (404, json!({})),
    });
    let dir = dir();
    let mut vault = kept(&Arc::new(locker::Memory::default()), &dir.0).await;
    assert_eq!(
        vault
            .settings(&api, Task::Unlock(Secret::new(good.into())))
            .await
            .unwrap_err(),
        crate::encryption::BACKUP_UNUSABLE
    );
    // A PIN backup says so before anything is typed.
    let (api, _) = serve(|_, path, _| match path {
        "/api/me/encryption" => (
            200,
            json!({"accountKey":null,"backup":null,"device":null,"recoveryVersion":1}),
        ),
        _ => (404, json!({})),
    });
    assert_eq!(
        Vault::backup_state(&api).await.unwrap(),
        Backup {
            legacy: true,
            remaining: None
        }
    );
}

#[tokio::test]
async fn a_refused_password_leaves_the_code_on_screen_usable() {
    use crate::encryption::{KEY_CHANGED, NOT_REPLACED, SECOND_STEP, TOO_MANY, WRONG_PASSWORD};
    let f = fixture();
    let old = f["keys"]["self"]["accountKey"].clone();
    let state = Arc::new(Mutex::new(account(&old)));
    let shared = state.clone();
    // What each try gets, last first.
    let refusals = Arc::new(Mutex::new(vec![
        (503, json!({})),
        (429, json!({})),
        (409, json!({"code":"account-key-changed"})),
        (403, json!({"code":"fresh-mfa-required"})),
        (403, json!({"code":"password-incorrect"})),
    ]));
    let (api, seen) = serve(move |method, path, body| match (method, path) {
        ("GET", "/api/me/encryption") => (200, shared.lock().unwrap().clone()),
        ("GET", "/api/me/encryption/devices") => (200, devices()),
        ("GET", "/api/me/security") => (200, json!({"hasPassword": true})),
        ("POST", "/api/me/encryption/account-key/reset") => {
            if let Some(refusal) = refusals.lock().unwrap().pop() {
                return refusal;
            }
            let key =
                json!({"keyId":"new-key-1","algorithm":"x25519","publicKey":body["publicKey"]});
            *shared.lock().unwrap() = account(&key);
            let backup =
                json!({"version":2,"iterations":body["backup"]["iterations"],"failedAttempts":0});
            (
                200,
                json!({"accountKey":key,"backup":backup,"revokedDevices":1}),
            )
        }
        _ => (404, json!({})),
    });
    let dir = dir();
    let mut vault = kept(&Arc::new(locker::Memory::default()), &dir.0).await;
    let Report::Code {
        ticket: Some(ticket),
        ..
    } = vault.settings(&api, Task::PrepareReset).await.unwrap()
    else {
        panic!("expected a reset code")
    };
    for why in [
        WRONG_PASSWORD,
        SECOND_STEP,
        KEY_CHANGED,
        TOO_MANY,
        NOT_REPLACED,
    ] {
        let task = Task::Reset(ticket.clone(), Secret::new("typo".into()));
        assert_eq!(vault.settings(&api, task).await.unwrap_err(), why);
    }
    let task = Task::Reset(ticket.clone(), Secret::new("pw".into()));
    assert!(status(vault.settings(&api, task).await.unwrap()).unlocked);
    // Every try sent the same new key, the one the code on screen opens.
    let sent: Vec<_> = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, path, _)| path.ends_with("/account-key/reset"))
        .map(|(.., body)| body["publicKey"].clone())
        .collect();
    assert_eq!(sent.len(), 6);
    assert!(sent.iter().all(|key| *key == sent[0]));
    // Once it is taken there is nothing left to send.
    let task = Task::Reset(ticket, Secret::new("pw".into()));
    assert_eq!(
        vault.settings(&api, task).await.unwrap_err(),
        "Zmiana kodu wygasła."
    );
}
