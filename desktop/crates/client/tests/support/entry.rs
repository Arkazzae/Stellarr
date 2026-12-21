//! The account screens before a session against a disposable API: what an
//! instance offers, the owner's two-step setup with its first invite, an
//! invite's preview, registration refusals by field, joining by invite at
//! sign-in and an operator's recovery credential.
use super::*;
use stellarr_client::{
    Access, Enroll, Enrollment, Recovery,
    entry::{self, Plan},
    social::Secret,
};

/// One account request on its own client, as the sign-in page starts it.
fn start(origin: &str, username: &str, password: &str, access: Access) -> (Client, Arc<Notify>) {
    let wake = Arc::new(Notify::new());
    let signal = wake.clone();
    let client = Client::connect(
        Credentials {
            origin: origin.into(),
            username: username.into(),
            password: password.into(),
            server_id: None,
            cache_dir: None,
        },
        access,
        move || signal.notify_one(),
    )
    .unwrap();
    (client, wake)
}

/// The next event the sign-in page acts on.
async fn next(client: &Client, wake: &Notify) -> Event {
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            while let Some(event) = client.try_recv() {
                if matches!(
                    event,
                    Event::Bootstrap { .. }
                        | Event::Recovery(_)
                        | Event::Founded(_)
                        | Event::Enrollment(_)
                        | Event::ChallengeMessage(_)
                        | Event::Ended(_)
                ) {
                    return event;
                }
            }
            wake.notified().await;
        }
    })
    .await
    .unwrap()
}

async fn ask(origin: &str, username: &str, password: &str, access: Access) -> Event {
    let (client, wake) = start(origin, username, password, access);
    next(&client, &wake).await
}

fn refused(event: Event, message: &str) {
    assert!(
        matches!(&event, Event::Ended(e) if *e == message),
        "{event:?}"
    );
}

fn cookie(response: &reqwest::Response) -> header::HeaderValue {
    let mut cookie: header::HeaderValue = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with("stellarr-dev-session="))
        .expect("session cookie")
        .parse()
        .unwrap();
    cookie.set_sensitive(true);
    cookie
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API and sqlite3 to seed an operator recovery credential"]
async fn account_screens_before_a_session() {
    let (server, setup) = server();
    let origin = server.origin.as_str();
    let owner = format!("Qa7!{}", new_message_id());

    let event = ask(origin, "", "", Access::Probe).await;
    let Event::Recovery(Recovery::Instance(fresh)) = event else {
        panic!("{event:?}")
    };
    assert!(fresh.setup && !fresh.name.is_empty());

    let found = |code: &str| Access::Found {
        email: "owner@example.test".into(),
        display_name: "Owner".into(),
        code: Secret::new(code.into()),
        server: Box::new(Plan {
            name: "Nocna ekipa".into(),
            description: "Gramy w piątki.".into(),
            text: "ogólny".into(),
            voice: None,
        }),
    };
    refused(
        ask(origin, "owner", &owner, found("WRONG-SETUP-CODE")).await,
        entry::SETUP_REFUSED,
    );
    let (client, wake) = start(origin, "owner", &owner, found(&setup));
    let event = next(&client, &wake).await;
    let Event::Founded(Some(link)) = event else {
        panic!("{event:?}")
    };
    let code = link.rsplit_once("/invite/").unwrap().1.to_owned();
    assert!(client.command(Command::Enroll(Enroll::Acknowledge)));
    let event = next(&client, &wake).await;
    let Event::Bootstrap {
        server: first,
        channels,
        ..
    } = event
    else {
        panic!("{event:?}")
    };
    assert_eq!(first.name, "Nocna ekipa");
    assert!(channels.iter().any(|c| c.name == "ogólny"));
    drop(client);

    let event = ask(origin, "", "", Access::Probe).await;
    let Event::Recovery(Recovery::Instance(known)) = event else {
        panic!("{event:?}")
    };
    assert!(!known.setup);
    assert_eq!(known.name, "Nocna ekipa");

    let event = ask(origin, "", "", Access::Invite { code: code.clone() }).await;
    let Event::Recovery(Recovery::Invite(Some(preview))) = event else {
        panic!("{event:?}")
    };
    assert_eq!(
        (
            preview.server.as_str(),
            preview.description.as_str(),
            preview.inviter.as_str()
        ),
        ("Nocna ekipa", "Gramy w piątki.", "Owner")
    );
    let event = ask(
        origin,
        "",
        "",
        Access::Invite {
            code: "nope-nope".into(),
        },
    )
    .await;
    assert!(
        matches!(event, Event::Recovery(Recovery::Invite(None))),
        "{event:?}"
    );

    let maya = format!("Qa7!{}", new_message_id());
    let register = |email: &str| Access::Register {
        email: email.into(),
        display_name: "Maya".into(),
        code: Secret::new(code.clone()),
        founder: false,
    };
    refused(
        ask(origin, "owner", &maya, register("other@example.test")).await,
        entry::USERNAME_TAKEN,
    );
    let event = ask(origin, "maya", &maya, register("maya@example.test")).await;
    assert!(matches!(event, Event::Bootstrap { .. }), "{event:?}");

    // A second, private server joined by its invite while signing in.
    let login = http(origin, None)
        .post(format!("{origin}/api/auth/login"))
        .json(&json!({"username":"owner","password":owner,"keepSignedIn":false}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let writer = http(origin, Some(cookie(&login)));
    let second: Value = writer
        .post(format!("{origin}/api/servers"))
        .json(&json!({"name":"Druga","isPublic":false}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let second = second["id"].as_str().unwrap().to_owned();
    let invite: Value = writer
        .post(format!("{origin}/api/admin/invites"))
        .header("x-stellarr-server", &second)
        .json(&json!({}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let joined = invite["url"].as_str().unwrap().rsplit('/').next().unwrap();
    let event = ask(
        origin,
        "maya",
        &maya,
        Access::Join {
            code: joined.into(),
        },
    )
    .await;
    let Event::Bootstrap { server: at, .. } = event else {
        panic!("{event:?}")
    };
    assert!(at.id.eq_ignore_ascii_case(&second));

    // An operator recovered Maya's account and handed over a credential.
    let credential = format!("recovery-{}", new_message_id());
    let hash = data_encoding::HEXUPPER
        .encode(ring::digest::digest(&ring::digest::SHA256, credential.as_bytes()).as_ref());
    assert!(
        std::process::Command::new("sqlite3")
            .arg(server.dir.join("db/stellarr.db"))
            .arg(format!(
                r#"
    UPDATE "Users" SET "SecurityRecoveryRequired"=1 WHERE "Username"='maya';
    INSERT INTO "CliRecoveryCredentials" ("Id","UserId","TokenHash","Reason","SecurityVersion","CreatedAt","ExpiresAt")
    SELECT '{}',"Id",'{hash}','test',"SessionVersion",'2026-01-01T00:00:00Z','2999-01-01T00:00:00Z' FROM "Users" WHERE "Username"='maya';
    "#,
                // The API spells ids in capitals and claims the row by its id.
                new_message_id().to_uppercase()
            ))
            .status()
            .unwrap()
            .success()
    );
    let event = ask(origin, "maya", &maya, Access::Password).await;
    assert!(
        matches!(event, Event::Recovery(Recovery::Redeem)),
        "{event:?}"
    );
    let redeem = |credential: &str| Access::Redeem {
        credential: Secret::new(credential.into()),
    };
    refused(
        ask(origin, "", "", redeem("not-the-credential-at-all")).await,
        entry::REDEEM_REFUSED,
    );
    let (client, wake) = start(origin, "", "", redeem(&format!("  {credential} ")));
    loop {
        let event = next(&client, &wake).await;
        assert!(!format!("{event:?}").contains(&credential));
        match event {
            Event::Enrollment(Enrollment::Choose {
                recovery, account, ..
            }) => {
                // The page says an operator reset the account, and the codes
                // file is named after it.
                assert!(recovery);
                assert_eq!(account, "maya");
                assert!(client.command(Command::Enroll(Enroll::Start { email: false })))
            }
            Event::Enrollment(Enrollment::Enter(Some(secret), qr)) => {
                assert!(qr.is_some_and(|qr| qr.size() >= 41));
                assert!(client.command(Command::Verify(0, authenticator(secret.reveal(), 0))))
            }
            Event::Enrollment(Enrollment::Save(codes)) => {
                assert_eq!(codes.len(), 10);
                assert!(client.command(Command::Enroll(Enroll::Acknowledge)))
            }
            Event::Bootstrap { .. } => break,
            other => panic!("{other:?}"),
        }
    }
    // The credential is spent.
    refused(
        ask(origin, "", "", redeem(&credential)).await,
        entry::REDEEM_REFUSED,
    );
}
