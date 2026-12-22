use super::*;
use ring::{
    rand::SystemRandom,
    signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair},
};
use std::sync::Mutex;

// No credential or private key is persisted. Used only in this test binary.
struct Mock {
    key: EcdsaKeyPair,
    handle: Vec<u8>,
    count: u32,
}
static KEY: Mutex<Option<Mock>> = Mutex::new(None);
pub(super) fn answer(options: Options) -> ResultWire<Value> {
    let id = [3u8; 32];
    let mut auth = digest(&SHA256, options.rp.as_bytes()).as_ref().to_vec();
    let mut key = KEY.lock().unwrap();
    let rng = SystemRandom::new();
    if let Some(user) = &options.user {
        assert!(!user.name.is_empty() && !user.display.is_empty());
        let pk = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
        let kp =
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pk.as_ref(), &rng).unwrap();
        let point = kp.public_key().as_ref();
        auth.extend_from_slice(&[0x45, 0, 0, 0, 0]);
        auth.extend_from_slice(&[5; 16]);
        auth.extend_from_slice(&[0, 32]);
        auth.extend_from_slice(&id);
        auth.extend_from_slice(&[0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21, 0x58, 0x20]);
        auth.extend_from_slice(&point[1..33]);
        auth.extend_from_slice(&[0x22, 0x58, 0x20]);
        auth.extend_from_slice(&point[33..]);
        *key = Some(Mock {
            key: kp,
            handle: user.id.clone(),
            count: 0,
        });
        options.response(&id, &auth, &[], &[])
    } else {
        let mock = key.as_mut().ok_or(REJECTED)?;
        mock.count += 1;
        auth.push(5);
        auth.extend_from_slice(&mock.count.to_be_bytes());
        let mut signed = auth.clone();
        signed.extend_from_slice(digest(&SHA256, &options.client).as_ref());
        let signature = mock.key.sign(&rng, &signed).unwrap();
        options.response(&id, &auth, signature.as_ref(), &mock.handle)
    }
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
#[ignore = "uses a disposable Testing API and in-memory ES256 test authenticator"]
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
                                    Secret::new(String::new())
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
