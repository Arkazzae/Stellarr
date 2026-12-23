use super::*;
use ctap::memory::{Key, Memory};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

/// The test server's key. It is in memory only, and so are its passkeys.
static KEY: Mutex<Option<Memory>> = Mutex::new(None);
const PIN: &str = "2580";
pub(super) fn answer(options: Options, pin: Secret) -> ResultWire<Value> {
    let key = KEY
        .lock()
        .unwrap()
        .get_or_insert_with(|| Memory::new(Key::new()))
        .clone();
    let watch = ctap::Watch {
        stop: Arc::default(),
        until: Instant::now() + Duration::from_millis(options.timeout.into()),
    };
    ctap::run(vec![Box::new(key)], &options, &pin, None, &watch).map_err(ctap::Fail::say)
}

#[test]
fn a_key_that_failed_says_so_in_the_webs_words() {
    for plain in [NETWORK, INVALID, crate::ACCESS, crate::REFUSED] {
        assert_eq!(said(plain), step::FAILED);
    }
    assert_eq!(said(crate::LIMITED), step::TOO_MANY);
    for own in [REJECTED, CLOSED, UNAVAILABLE, ORIGIN] {
        assert_eq!(said(own), own);
    }
}

#[test]
fn rejects_wrong_origin_scope_and_missing_verification() {
    let v = json!({"timeout":120000,"challenge":B64.encode(&[7;32]),"allowCredentials":[],"rpId":"chat.example","userVerification":"required"});
    let origin = "https://chat.example:8443";
    for bad in [
        "https://sub.chat.example",
        "https://chat.example.evil",
        "http://chat.example",
        "https://127.0.0.1",
        "https://chat.example/path",
        "https://evil@chat.example",
    ] {
        assert!(Options::parse(bad, Kind::Login { keep: false }, v.clone()).is_err());
    }
    assert!(Options::parse(origin, Kind::Second { remember: false }, v.clone()).is_err());
    let mut weak = v.clone();
    weak["userVerification"] = json!("preferred");
    assert!(Options::parse(origin, Kind::Login { keep: false }, weak).is_err());
    let options = Options::parse(origin, Kind::Login { keep: false }, v).unwrap();
    let client: Value = serde_json::from_slice(&options.client).unwrap();
    assert_eq!(client["origin"], origin);
    let mut auth = digest(&SHA256, b"chat.example").as_ref().to_vec();
    auth.extend_from_slice(&[1, 0, 0, 0, 0]);
    assert!(options.response(&[2], &auth, &[4], &[7]).is_err());
    auth[32] = 5;
    assert!(options.response(&[2], &auth, &[4], &[]).is_err());
    auth[0] ^= 1;
    assert!(options.response(&[2], &auth, &[4], &[7]).is_err());
}

#[allow(dead_code)]
mod fixture {
    use crate::new_message_id;
    use std::{
        fs,
        io::{BufRead, BufReader},
        net::SocketAddr,
        path::PathBuf,
        process::{Child, Stdio},
        sync::mpsc,
        time::Duration,
    };
    include!("../../../tests/support/server.rs");
    pub(super) fn localhost() -> (impl Drop, String, String) {
        let addr = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let origin = format!("http://localhost:{}", addr.port());
        let (server, code) = server_at(&[("Operations__PublicUrl", &origin)], &addr.to_string());
        (server, origin, code)
    }
}

#[tokio::test]
#[ignore = "uses a disposable Testing API and an in-memory key"]
async fn passkey_loopback() {
    use crate::{
        Access, Credentials,
        chat_ops::{Op, ResultView, security::Op as Task},
    };
    let (_server, origin, code) = fixture::localhost();
    let password = format!("Qa7!{}", crate::new_message_id());
    let run = |access, first: bool, second: bool| {
        let origin = origin.clone();
        let credentials = Credentials {
            origin: origin.clone(),
            username: if first || second {
                "owner".into()
            } else {
                String::new()
            },
            password: if first || second {
                password.clone()
            } else {
                String::new()
            },
            server_id: None,
            cache_dir: None,
        };
        async move {
            let wake = std::sync::Arc::new(tokio::sync::Notify::new());
            let signal = wake.clone();
            let client =
                crate::Client::connect(credentials, access, move || signal.notify_one()).unwrap();
            let mut used = false;
            let mut saved = false;
            let mut removed = false;
            let mut channel = String::new();
            let task = |channel: &String, op| {
                assert!(client.command(Command::Chat(channel.clone(), Op::Security(op))))
            };
            timeout(Duration::from_secs(30), async {
                loop {
                    wake.notified().await;
                    while let Some(event) = client.try_recv() {
                        match event {
                            Event::Bootstrap { channels, .. } => channel = channels[0].id.clone(),
                            Event::Status("Live") if first && !used => task(&channel, Task::Enroll),
                            Event::Status("Live") if first || second => {
                                assert!(used && first == saved);
                                return;
                            }
                            Event::Status("Live") => {
                                assert!(used);
                                task(&channel, Task::Overview)
                            }
                            Event::ChallengeWithKey(_) if second => {
                                assert!(client.command(Command::Enroll(Enroll::Passkey)))
                            }
                            Event::Enrollment(Enrollment::Choose { passkey: false, .. }) => {
                                panic!("passkeys unavailable")
                            }
                            Event::Enrollment(Enrollment::Choose { passkey: true, .. })
                                if first =>
                            {
                                assert!(client.command(Command::Enroll(Enroll::Passkey)))
                            }
                            Event::Enrollment(Enrollment::Key(site)) => {
                                assert_eq!(site, origin);
                                assert!(!used);
                                used = true;
                                assert!(client.command(Command::Enroll(Enroll::UseKey(
                                    Secret::new(PIN.into())
                                ))));
                            }
                            Event::Enrollment(Enrollment::Save(codes)) => {
                                assert_eq!(codes.len(), 10);
                                saved = true;
                                assert!(client.command(Command::Enroll(Enroll::Acknowledge)));
                            }
                            // Enrolment shows the refreshed page before the session restarts.
                            Event::Chat(_, ResultView::Security(_)) if first || second => {}
                            Event::Chat(_, ResultView::Security(view)) if removed => {
                                assert!(view.account.methods.is_empty());
                                return;
                            }
                            Event::Chat(_, ResultView::Security(view)) => {
                                let method = &view.account.methods[0];
                                assert_eq!(method.kind, "passkey");
                                task(&channel, Task::RemoveMethod(method.id.clone()));
                                removed = true;
                            }
                            Event::Ended(e)
                            | Event::Chat(_, ResultView::Error(e))
                            | Event::ChallengeMessage(e) => panic!("{e}"),
                            _ => {}
                        }
                    }
                }
            })
            .await
            .unwrap()
        }
    };
    run(
        Access::Register {
            email: "owner@example.test".into(),
            display_name: "Owner".into(),
            founder: true,
            code: Secret::new(code),
        },
        true,
        false,
    )
    .await;
    run(Access::Password, false, true).await;
    run(Access::Passkey, false, false).await;
}
