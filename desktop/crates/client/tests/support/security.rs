use super::*;
use stellarr_client::{
    Enroll, Enrollment,
    chat_ops::{Op, ResultView, security::Op as Task},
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
            Event::Enrollment(Enrollment::Choose { .. }) => {
                assert!(
                    r.client
                        .command(Command::Enroll(Enroll::Start { email: false }))
                );
                false
            }
            Event::Enrollment(Enrollment::Enter(Some(secret))) => {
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
            method.set(v.account.methods[0].id.clone()).unwrap();
            v.account.remaining_recovery_codes == 10
        })
        .await;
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
                true
            }
            Event::Chat(_, ResultView::Error(error)) => panic!("{error}"),
            _ => false,
        })
        .await;
    reader
        .wait(|event, _| matches!(event, Event::Status("Live")))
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
                assert!(required && error.contains("Polityka"), "{error}");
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
