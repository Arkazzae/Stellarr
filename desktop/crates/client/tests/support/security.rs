use super::*;
use stellarr_client::{
    Enroll, Enrollment,
    chat_ops::{
        Op, ResultView,
        security::{Op as Task, say},
    },
};

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API"]
async fn enrollment_and_sessions() {
    exercise(false).await
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API and sqlite3 to set the local MFA policy"]
async fn required_enrollment() {
    exercise(true).await
}

async fn exercise(required: bool) {
    let (server, code) = server();
    let password = format!("Qa7!{}", new_message_id());
    http(&server.origin,None).post(format!("{}/api/auth/register",server.origin))
        .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
        .send().await.unwrap().error_for_status().unwrap();
    let mut reader = if required {
        // Change only the disposable server's policy before a fresh login.
        let database = server.dir.join("db/stellarr.db");
        assert!(database.is_file());
        assert!(std::process::Command::new("sqlite3").arg(database).arg(r#"
        INSERT OR IGNORE INTO "OperationsSettings" ("ServerId","PublicUrl","TimeZone","MailingEnabled","MailFromAddress","InviteMailEnabled","RecoveryMailEnabled","AlertMailEnabled","BackupRetentionDays","LogRetentionDays","OrphanObjectRetentionDays","AutomaticCleanupEnabled","UpdatedAt","MfaRequirement")
        SELECT "Id",'','UTC',0,'',0,0,0,7,7,7,0,datetime('now'),'everyone' FROM "Servers" LIMIT 1;
        UPDATE "OperationsSettings" SET "MfaRequirement"='everyone';
        "#).status().unwrap().success());
        let wake = Arc::new(Notify::new());
        let signal = wake.clone();
        let client = Client::start(
            Credentials {
                origin: server.origin.clone(),
                username: "owner".into(),
                password,
                server_id: None,
                cache_dir: None,
            },
            move || signal.notify_one(),
        )
        .unwrap();
        Reader {
            client,
            wake,
            rows: vec![],
            channel: String::new(),
            older: false,
        }
    } else {
        let mut reader = Reader::start(&server, &password).await;
        reader
            .operation(
                Op::Security(Task::Overview),
                |r| matches!(r,ResultView::Security(v) if v.sessions.len()>=2),
            )
            .await;
        reader
        .operation(
            Op::Security(Task::RevokeOthers),
            |r| matches!(r,ResultView::Security(v) if v.sessions.len()==1 && v.sessions[0].current),
        )
        .await;
        assert!(reader.client.command(Command::Chat(
            reader.channel.clone(),
            Op::Security(Task::Enroll)
        )));
        reader
    };
    let first = std::cell::OnceCell::new();
    reader
        .wait(|event, r| match event {
            // Setting a step up may remember this device, as the web's form.
            Event::TrustedDevice { days, known } => {
                assert_eq!((*days, *known), (14, false));
                assert!(r.client.command(Command::Enroll(Enroll::Remember(true))));
                false
            }
            Event::Enrollment(Enrollment::Choose { .. }) => {
                assert!(
                    r.client
                        .command(Command::Enroll(Enroll::Start { email: false }))
                );
                false
            }
            Event::Enrollment(Enrollment::Enter(secret, _)) => {
                assert!(!format!("{event:?}").contains(secret.reveal()));
                assert!(
                    r.client
                        .command(Command::Verify(0, authenticator(secret.reveal(), 0)))
                );
                false
            }
            Event::Enrollment(Enrollment::Save(codes)) => {
                first.set(codes[0].clone()).unwrap();
                assert_eq!(codes.len(), 10);
                assert!(!format!("{event:?}").contains(codes[0].reveal()));
                assert!(r.client.command(Command::Enroll(Enroll::Acknowledge)));
                true
            }
            Event::ChallengeMessage(error) | Event::Chat(_, ResultView::Error(error)) => {
                panic!("{error}")
            }
            _ => false,
        })
        .await;
    reader
        .wait(|event, _| matches!(event, Event::Status("Live")))
        .await;
    let method = std::cell::OnceCell::new();
    reader
        .operation(Op::Security(Task::Overview), |r| {
            let ResultView::Security(v) = r else {
                return false;
            };
            assert_eq!(v.account.methods.len(), 1);
            assert_eq!(v.account.methods[0].kind, "totp");
            assert_eq!(v.account.trusted_devices.len(), 1);
            method.set(v.account.methods[0].id.clone()).unwrap();
            v.account.remaining_recovery_codes == 10
        })
        .await;
    if !required {
        assert!(reader.client.command(Command::Chat(
            reader.channel.clone(),
            Op::Security(Task::Reverify)
        )));
        reader
            .wait(|event, r| match event {
                Event::Challenge(methods) | Event::ChallengeWithKey(methods) => {
                    let backup = methods.len() - 1;
                    assert!(r.client.command(Command::Verify(
                        backup,
                        first.get().unwrap().reveal().into()
                    )));
                    false
                }
                Event::ChallengeMessage(error) | Event::Chat(_, ResultView::Error(error)) => {
                    panic!("{error}")
                }
                Event::Status("Live") => true,
                _ => false,
            })
            .await;
    }
    assert!(reader.client.command(Command::Chat(
        reader.channel.clone(),
        Op::Security(Task::Regenerate)
    )));
    reader
        .wait(|event, r| match event {
            Event::Enrollment(Enrollment::Save(codes)) => {
                assert_eq!(codes.len(), 10);
                assert!(!codes.contains(first.get().unwrap()));
                assert!(!format!("{event:?}").contains(codes[0].reveal()));
                assert!(r.client.command(Command::Enroll(Enroll::Acknowledge)));
                false
            }
            // New codes keep the session: the page refreshes without a reload.
            Event::Chat(_, ResultView::Security(v)) => {
                assert_eq!(v.message, Some(say::CODES_REPLACED));
                assert_eq!(v.account.remaining_recovery_codes, 10);
                true
            }
            Event::Bootstrap { .. } => panic!("regenerating codes reloaded chat"),
            Event::Chat(_, ResultView::Error(error)) => panic!("{error}"),
            _ => false,
        })
        .await;
    assert!(reader.client.command(Command::Chat(
        reader.channel.clone(),
        Op::Security(Task::RemoveMethod(method.into_inner().unwrap()))
    )));
    reader
        .wait(|event, _| match event {
            Event::Status("Live") => {
                assert!(!required);
                true
            }
            Event::Chat(_, ResultView::Error(error)) => {
                assert!(required && *error == say::LAST_REQUIRED, "{error}");
                true
            }
            _ => false,
        })
        .await;
    reader.operation(Op::Security(Task::Overview),|r|matches!(r,ResultView::Security(v) if v.account.methods.len()==usize::from(required) && v.account.remaining_recovery_codes==if required {10}else{0})).await;
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API and sqlite3 to seed a private test reset token"]
async fn register_and_reset() {
    use stellarr_client::{Access, Recovery, social::Secret};
    let (server, code) = server();
    let password = format!("Qa7!{}", new_message_id());
    let email = "owner@example.test";
    let next = format!("Qa7!{}", new_message_id());
    let submit = |access, password: String| {
        let origin = server.origin.clone();
        async move {
            let wake = Arc::new(Notify::new());
            let signal = wake.clone();
            let client = Client::connect(
                Credentials {
                    origin,
                    username: "owner".into(),
                    password,
                    server_id: None,
                    cache_dir: None,
                },
                access,
                move || signal.notify_one(),
            )
            .unwrap();
            tokio::time::timeout(Duration::from_secs(30), async {
                loop {
                    while let Some(event) = client.try_recv() {
                        match event {
                            Event::Bootstrap { .. } | Event::Recovery(_) => return event,
                            Event::Ended(e) => panic!("{e}"),
                            _ => {}
                        }
                    }
                    wake.notified().await;
                }
            })
            .await
            .unwrap()
        }
    };
    let register = Access::Register {
        email: email.into(),
        display_name: "Owner".into(),
        code: Secret::new(code),
        founder: true,
    };
    assert!(matches!(
        submit(register, password).await,
        Event::Bootstrap { .. }
    ));
    // This instance has no SMTP configuration. A request to an unknown account
    // must return the same response and may never reveal membership.
    assert!(matches!(
        submit(
            Access::Forgot {
                email: "nonexistent@example.test".into()
            },
            String::new()
        )
        .await,
        Event::Recovery(Recovery::Requested)
    ));
    let token = new_message_id();
    let hash = data_encoding::HEXUPPER
        .encode(ring::digest::digest(&ring::digest::SHA256, token.as_bytes()).as_ref());
    let database = server.dir.join("db/stellarr.db");
    assert!(database.is_file());
    assert!(
        std::process::Command::new("sqlite3")
            .arg(database)
            .arg(format!(
                r#"
    INSERT INTO "PasswordResetTokens" ("Id","UserId","TokenHash","CreatedAt","ExpiresAt")
    SELECT '{}',"Id",'{hash}',datetime('now'),datetime('now','+15 minutes') FROM "Users" LIMIT 1;
    "#,
                new_message_id()
            ))
            .status()
            .unwrap()
            .success()
    );
    let reset = Access::Reset {
        token: Secret::new(format!("{}/reset-password?token={token}", server.origin)),
    };
    assert!(matches!(
        submit(reset, next.clone()).await,
        Event::Recovery(Recovery::Reset)
    ));
    assert!(matches!(
        submit(Access::Password, next).await,
        Event::Bootstrap { .. }
    ));
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable Testing API and sqlite3 to simulate a mail link and a passwordless account"]
async fn account_credentials() {
    use stellarr_client::social::Secret;
    let (server, code) = server();
    let password = format!("Qa7!{}", new_message_id());
    http(&server.origin,None).post(format!("{}/api/auth/register",server.origin))
        .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
        .send().await.unwrap().error_for_status().unwrap();
    let mut reader = Reader::start(&server, &password).await;
    reader.operation(Op::Security(Task::Activity),|r|matches!(r,ResultView::Security(v) if v.account.has_password && v.activity.as_ref().is_some_and(|events| !events.is_empty()))).await;

    let next = format!("Qa7!{}", new_message_id());
    assert!(reader.client.command(Command::Chat(
        reader.channel.clone(),
        Op::Security(Task::Password(
            Secret::new(password),
            Secret::new(next.clone())
        ))
    )));
    reader
        .wait(|event, _| match event {
            Event::Status("Live") => true,
            Event::Chat(_, ResultView::Error(e)) => panic!("{e}"),
            _ => false,
        })
        .await;
    reader.operation(Op::Security(Task::Overview),|r|matches!(r,ResultView::Security(v) if v.sessions.iter().filter(|s|s.current).count()==1)).await;
    assert!(reader.client.command(Command::Chat(
        reader.channel.clone(),
        Op::Security(Task::Email(
            Secret::new("new@example.test".into()),
            Some(Secret::new(next))
        ))
    )));
    reader.wait(|event,_|matches!(event,Event::Chat(_,ResultView::Error(error)) if error.contains("poczty"))).await;
    let db = server.dir.join("db/stellarr.db");
    assert!(db.is_file());
    let seed = |sql: String| {
        assert!(
            std::process::Command::new("sqlite3")
                .arg(&db)
                .arg(sql)
                .status()
                .unwrap()
                .success()
        )
    };
    let token = new_message_id();
    let hash = data_encoding::HEXUPPER
        .encode(ring::digest::digest(&ring::digest::SHA256, token.as_bytes()).as_ref());
    seed(format!(
        r#"
    INSERT INTO "EmailChangeRequests" ("Id","UserId","SessionId","SecurityVersion","NewEmail","NormalizedNewEmail","TokenHash","CreatedAt","ExpiresAt")
    SELECT '{}',"UserId","Id","SecurityVersion",'new@example.test','NEW@EXAMPLE.TEST','{hash}',datetime('now'),datetime('now','+15 minutes')
    FROM "UserSessions" WHERE "RevokedAt" IS NULL ORDER BY "CreatedAt" DESC LIMIT 1;
    "#,
        new_message_id()
    ));
    let link = Secret::new(format!("{}/confirm-email?token={token}", server.origin));
    reader.operation(Op::Security(Task::ConfirmEmail(link)),|r|matches!(r,ResultView::Security(v) if v.message.is_some_and(|m|m.contains("Potwierdzono")))).await;
    seed(r#"UPDATE "Users" SET "PasswordHash"=NULL WHERE "Username"='owner';"#.into());
    reader
        .operation(
            Op::Security(Task::Overview),
            |r| matches!(r,ResultView::Security(v) if !v.account.has_password),
        )
        .await;
    // A provider account that is the only way in stays linked.
    let identity = new_message_id();
    seed(format!(
        r#"INSERT INTO "ExternalIdentities" ("Id","UserId","Issuer","Subject","ProviderId","CreatedAt")
        SELECT '{}',"Id",'https://id.example.test','subject-1',NULL,datetime('now') FROM "Users" WHERE "Username"='owner';"#,
        identity.to_uppercase()
    ));
    assert!(reader.client.command(Command::Chat(
        reader.channel.clone(),
        Op::Security(Task::Unlink(identity.clone(), None))
    )));
    reader
        .wait(|event, _| match event {
            Event::Chat(_, ResultView::Error(error)) => {
                assert_eq!(*error, say::LAST_PROVIDER);
                true
            }
            Event::Chat(_, view) => panic!("{view:?}"),
            _ => false,
        })
        .await;
    let password = format!("Qa7!{}", new_message_id());
    reader
        .operation(
            Op::Security(Task::FirstPassword(Secret::new(password.clone()))),
            |r| matches!(r,ResultView::Security(v) if v.account.has_password && v.message == Some(say::PASSWORD_SET)),
        )
        .await;
    reader
        .operation(
            Op::Security(Task::Unlink(identity.clone(), None)),
            |r| matches!(r,ResultView::Security(v) if v.account.identities.is_empty() && v.message == Some(say::UNLINKED)),
        )
        .await;
    // Unlinked already, from here or elsewhere: the page just shows it gone.
    reader
        .operation(
            Op::Security(Task::Unlink(identity, None)),
            |r| matches!(r,ResultView::Security(v) if v.account.identities.is_empty() && v.message == Some(say::UNLINKED)),
        )
        .await;
    drop(reader);
    let _reader = Reader::start(&server, &password).await;
}

async fn register(server: &Server, code: &str) -> String {
    let password = format!("Qa7!{}", new_message_id());
    http(&server.origin, None)
        .post(format!("{}/api/auth/register", server.origin))
        .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    password
}

/// A second desktop signed in to the same account, with no disk cache.
async fn elsewhere(server: &Server, password: &str) -> Reader {
    let wake = Arc::new(Notify::new());
    let signal = wake.clone();
    let client = Client::start(
        Credentials {
            origin: server.origin.clone(),
            username: "owner".into(),
            password: password.into(),
            server_id: None,
            cache_dir: None,
        },
        move || signal.notify_one(),
    )
    .unwrap();
    let mut reader = Reader {
        client,
        wake,
        rows: vec![],
        channel: String::new(),
        older: false,
    };
    reader
        .wait(|event, _| matches!(event, Event::Status("Live")))
        .await;
    reader
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API"]
async fn sessions_ended_elsewhere() {
    let (server, code) = server();
    let password = register(&server, &code).await;
    let mut first = Reader::start(&server, &password).await;
    let mut second = elsewhere(&server, &password).await;
    let other = std::cell::OnceCell::new();
    second
        .operation(Op::Security(Task::Overview), |r| {
            let ResultView::Security(v) = r else {
                return false;
            };
            let mine = v.sessions.iter().find(|s| s.current).unwrap();
            assert!(
                mine.device.starts_with("Stellarr-Desktop/"),
                "{}",
                mine.device
            );
            // Registering opened a session of its own; the other desktop is the one to end.
            let desktop = v
                .sessions
                .iter()
                .find(|s| !s.current && s.device.starts_with("Stellarr-Desktop/"))
                .unwrap();
            other.set(desktop.id.clone()).unwrap();
            v.sessions.len() == 3
        })
        .await;
    let other = other.into_inner().unwrap();
    second
        .operation(Op::Security(Task::Revoke(other.clone())), |r| {
            matches!(r,ResultView::Security(v) if v.sessions.len()==2 && v.message==Some(say::SIGNED_OUT))
        })
        .await;
    // A session that already ended is not an error: the list just shows it gone.
    second
        .operation(
            Op::Security(Task::Revoke(other)),
            |r| matches!(r,ResultView::Security(v) if v.sessions.len()==2 && v.message.is_none()),
        )
        .await;
    // The desktop whose session ended signs out instead of failing later.
    first
        .wait(|event, _| matches!(event, Event::Ended(e) if e.starts_with("Sesja wygasła")))
        .await;
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API and sqlite3 to age the session"]
async fn password_proof_and_a_wrong_code() {
    let (server, code) = server();
    let password = register(&server, &code).await;
    let mut reader = Reader::start(&server, &password).await;
    // Older than five minutes: a change now needs the password again.
    let database = server.dir.join("db/stellarr.db");
    assert!(
        std::process::Command::new("sqlite3")
            .arg(&database)
            .arg(r#"UPDATE "UserSessions" SET "AuthenticatedAt"=datetime('now','-1 hour'), "CreatedAt"=datetime('now','-1 hour');"#)
            .status()
            .unwrap()
            .success()
    );
    assert!(reader.client.command(Command::Chat(
        reader.channel.clone(),
        Op::Security(Task::Enroll)
    )));
    let asked = std::cell::Cell::new(0);
    let wrong = std::cell::Cell::new(false);
    let key = std::cell::RefCell::new(None::<String>);
    reader
        .wait(|event, r| match event {
            Event::PasswordProof(problem) => {
                let n = asked.get();
                asked.set(n + 1);
                let given = if n == 0 {
                    assert_eq!(*problem, None);
                    "not-the-password".to_owned()
                } else {
                    assert_eq!(*problem, Some(say::WRONG_PASSWORD));
                    password.clone()
                };
                assert!(r.client.command(Command::Enroll(Enroll::Password(
                    stellarr_client::social::Secret::new(given)
                ))));
                false
            }
            Event::Enrollment(Enrollment::Choose { .. }) => {
                assert!(
                    r.client
                        .command(Command::Enroll(Enroll::Start { email: false }))
                );
                false
            }
            Event::Enrollment(Enrollment::Enter(secret, _)) => {
                let good = authenticator(secret.reveal(), 0);
                let bad: String = good
                    .chars()
                    .map(|c| {
                        if c == '9' {
                            '0'
                        } else {
                            char::from(c as u8 + 1)
                        }
                    })
                    .collect();
                key.replace(Some(secret.reveal().to_owned()));
                assert!(
                    r.client
                        .command(Command::Enroll(Enroll::Name("Laptop".into())))
                );
                assert!(r.client.command(Command::Verify(0, bad)));
                false
            }
            Event::ChallengeMessage(_) => {
                // The wrong code keeps the step open for another try.
                assert!(!wrong.replace(true));
                let secret = key.borrow().clone().unwrap();
                assert!(
                    r.client
                        .command(Command::Verify(0, authenticator(&secret, 0)))
                );
                false
            }
            Event::Enrollment(Enrollment::Save(codes)) => {
                assert_eq!(codes.len(), 10);
                assert!(r.client.command(Command::Enroll(Enroll::Acknowledge)));
                true
            }
            Event::Chat(_, ResultView::Error(error)) => panic!("{error}"),
            _ => false,
        })
        .await;
    assert_eq!(asked.get(), 2);
    assert!(wrong.get());
    reader
        .wait(|event, _| matches!(event, Event::Status("Live")))
        .await;
    reader
        .operation(Op::Security(Task::Overview), |r| {
            matches!(r,ResultView::Security(v) if v.account.methods.len()==1 && v.account.methods[0].name=="Laptop")
        })
        .await;
}

/// Runs the SQL on the server's own database.
fn sql(server: &Server, text: &str) {
    let database = server.dir.join("db/stellarr.db");
    let mut sqlite = std::process::Command::new("sqlite3");
    assert!(sqlite.arg(&database).arg(text).status().unwrap().success());
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API and sqlite3 to age the session"]
async fn new_encryption_keys_ask_for_a_fresh_second_step() {
    use stellarr_client::encryption::{Report, SECOND_STEP, Task as Keys};
    use stellarr_client::social::{Op as Social, Secret, View};
    let (server, code) = server();
    let password = register(&server, &code).await;
    let mut reader = Reader::start(&server, &password).await;
    let send = |r: &Reader, task| {
        assert!(r.client.command(Command::Social(Social::Encryption(task))));
    };
    send(&reader, Keys::Prepare);
    reader
        .wait(|event, r| match event {
            Event::Social(View::Encryption(Report::Code { code, .. })) => {
                send(r, Keys::Setup(code.clone()));
                false
            }
            Event::Social(View::Encryption(Report::Status(s))) => s.has_key,
            Event::Social(View::Encryption(Report::Error(e))) => panic!("{e}"),
            _ => false,
        })
        .await;
    // A second step, which is fresh as it is set up.
    assert!(reader.client.command(Command::Chat(
        reader.channel.clone(),
        Op::Security(Task::Enroll)
    )));
    let key = std::cell::RefCell::new(String::new());
    reader
        .wait(|event, r| match event {
            Event::Enrollment(Enrollment::Choose { .. }) => {
                let start = Enroll::Start { email: false };
                assert!(r.client.command(Command::Enroll(start)));
                false
            }
            Event::Enrollment(Enrollment::Enter(secret, _)) => {
                key.replace(secret.reveal().to_owned());
                let code = authenticator(secret.reveal(), 0);
                assert!(r.client.command(Command::Verify(0, code)));
                false
            }
            Event::Enrollment(Enrollment::Save(_)) => {
                assert!(r.client.command(Command::Enroll(Enroll::Acknowledge)));
                true
            }
            Event::ChallengeMessage(error) | Event::Chat(_, ResultView::Error(error)) => {
                panic!("{error}")
            }
            _ => false,
        })
        .await;
    reader
        .wait(|event, _| matches!(event, Event::Status("Live")))
        .await;
    let old = r#"UPDATE "UserSessions" SET "MfaCompletedAt"=datetime('now','-1 hour');"#;

    // Not given: the refusal stands, and the session with it.
    let ticket = std::cell::RefCell::new(String::new());
    let replace = |r: &Reader| {
        let password = Secret::new(password.clone());
        send(r, Keys::Replace(ticket.borrow().clone(), password));
    };
    sql(&server, old);
    send(&reader, Keys::Change(Secret::new(String::new())));
    let asked = std::cell::Cell::new(false);
    reader
        .wait(|event, r| match event {
            Event::Social(View::Encryption(Report::Code { ticket: t, .. })) => {
                ticket.replace(t.clone().unwrap());
                replace(r);
                false
            }
            Event::Challenge(_) | Event::ChallengeWithKey(_) => {
                asked.set(true);
                assert!(r.client.command(Command::Enroll(Enroll::Cancel)));
                false
            }
            Event::Social(View::Encryption(Report::Error(e))) => {
                assert_eq!(*e, SECOND_STEP);
                true
            }
            Event::Bootstrap { .. } => panic!("the app was read again for nothing"),
            _ => false,
        })
        .await;
    assert!(asked.get());

    // Given: the same code goes out again and is taken, and the app goes on
    // with the session that passed the step.
    let proof = std::cell::RefCell::new(Vec::new());
    let saved = std::cell::Cell::new(false);
    replace(&reader);
    reader
        .wait(|event, r| match event {
            Event::Social(View::Encryption(Report::Proof(on))) => {
                proof.borrow_mut().push(*on);
                false
            }
            Event::Challenge(_) | Event::ChallengeWithKey(_) => {
                // The code that set the step up was used; the next one is
                // good already.
                let code = authenticator(&key.borrow(), 1);
                assert!(r.client.command(Command::Verify(0, code)));
                false
            }
            Event::Social(View::Encryption(Report::Status(s))) => {
                assert!(s.unlocked && s.backup);
                saved.set(true);
                false
            }
            Event::ChallengeMessage(e) | Event::Social(View::Encryption(Report::Error(e))) => {
                panic!("{e}")
            }
            Event::Status("Live") => saved.get(),
            _ => false,
        })
        .await;
    assert_eq!(*proof.borrow(), [true, false]);
    reader
        .operation(
            Op::Security(Task::Overview),
            |r| matches!(r, ResultView::Security(v) if v.account.methods.len() == 1),
        )
        .await;
}
