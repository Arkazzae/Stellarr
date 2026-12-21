use super::*;
use std::cell::OnceCell;
use stellarr_client::{
    Access, Enroll, Recovery,
    chat_ops::{
        Op, ResultView,
        security::{Op as Task, say},
    },
    social::Secret,
};

/// What the instance offers before sign-in, as the sign-in page reads it.
async fn probe(origin: &str) -> stellarr_client::entry::Facts {
    let wake = Arc::new(Notify::new());
    let signal = wake.clone();
    let client = Client::connect(
        Credentials {
            origin: origin.into(),
            username: String::new(),
            password: String::new(),
            server_id: None,
            cache_dir: None,
        },
        Access::Probe,
        move || signal.notify_one(),
    )
    .unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            while let Some(event) = client.try_recv() {
                match event {
                    Event::Recovery(Recovery::Instance(facts)) => return facts,
                    Event::Ended(e) => panic!("{e}"),
                    _ => {}
                }
            }
            wake.notified().await;
        }
    })
    .await
    .expect("probe timed out")
}

/// The approval a browser signed in as `browser` gives, as a person would:
/// it opens the page the provider's sign-in comes back to and confirms.
/// Nothing reaches the provider; the browser is signed in already.
async fn approve(browser: &Http, origin: &str, opened: &str, login: &str) {
    let url = reqwest::Url::parse(opened).unwrap();
    assert_eq!(url.origin().ascii_serialization(), origin);
    assert_eq!(url.path(), login);
    let mut query = url.query_pairs();
    let (key, path) = query.next().unwrap();
    assert_eq!(key, "returnUrl");
    assert!(query.next().is_none());
    assert!(path.starts_with("/api/auth/desktop/browser/verify/"));
    let page = format!("{origin}{path}");
    let html = browser
        .get(&page)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .await
        .unwrap();
    let token = html
        .split_once("name=\"token\" value=\"")
        .expect("approval form")
        .1
        .split('"')
        .next()
        .unwrap()
        .to_owned();
    tokio::time::sleep(Duration::from_millis(2200)).await;
    browser
        .post(page)
        .form(&[("token", token.as_str())])
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
}

/// The address the worker asks the app to open, once the change gets there.
/// A confirmation first offers the providers the account is linked to.
async fn opened(reader: &mut Reader, proof: Option<&str>) -> String {
    let mut url = None;
    reader
        .wait(|event, r| match event {
            Event::ProviderProof(names) => {
                assert_eq!(names, &[proof.expect("no proof expected").to_owned()]);
                assert!(r.client.command(Command::Enroll(Enroll::Provider(0))));
                false
            }
            Event::Browser(address) => {
                url = Some(address.clone());
                true
            }
            Event::Chat(_, ResultView::Error(e)) => panic!("{e}"),
            _ => false,
        })
        .await;
    url.unwrap()
}

/// The app's own session and every session still signed in.
async fn sessions(reader: &mut Reader) -> (String, Vec<String>) {
    let seen = OnceCell::new();
    reader
        .operation(Op::Security(Task::Overview), |r| {
            let ResultView::Security(v) = r else {
                return false;
            };
            let current = v.sessions.iter().find(|s| s.current).unwrap().id.clone();
            let all = v.sessions.iter().map(|s| s.id.clone()).collect();
            seen.set((current, all)).unwrap();
            true
        })
        .await;
    seen.into_inner().unwrap()
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API and sqlite3 to make the account passwordless, linked and its sign-in old"]
async fn provider_sign_in_proof_and_link() {
    let (server, code) = server_with(&[
        ("Oidc__Enabled", "true"),
        ("Oidc__Authority", "https://identity.test"),
        ("Oidc__ClientId", "desktop-tests"),
        ("Oidc__ClientSecret", "test-only"),
        ("Oidc__DisplayName", "Firma"),
        ("Oidc__Providers__work__Authority", "https://work.test"),
        ("Oidc__Providers__work__ClientId", "w"),
        ("Oidc__Providers__work__ClientSecret", "ws"),
        ("Oidc__Providers__work__DisplayName", "Praca"),
    ]);
    let origin = server.origin.clone();
    // The sign-in page's buttons: every provider, in the server's order,
    // each with its own sign-in route.
    let facts = probe(&origin).await;
    let offered: Vec<_> = facts
        .providers
        .iter()
        .map(|p| (p.id.as_str(), p.name.as_str(), p.login.as_str()))
        .collect();
    assert_eq!(
        offered,
        [
            ("default", "Firma", "/api/auth/oidc/login"),
            ("work", "Praca", "/api/auth/oidc/work/login"),
        ]
    );

    let password = format!("Qa7!{}", new_message_id());
    http(&origin, None)
        .post(format!("{origin}/api/auth/register"))
        .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let mut reader = Reader::start(&server, &password).await;
    let (first, _) = sessions(&mut reader).await;
    let db = server.dir.join("db/stellarr.db");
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
    // Every sign-in so far is an hour old. The browser then signs in afresh.
    seed(r#"UPDATE "UserSessions" SET "AuthenticatedAt"=datetime('now','-1 hour'), "CreatedAt"=datetime('now','-1 hour');"#.into());
    let signed_in = http(&origin, None)
        .post(format!("{origin}/api/auth/login"))
        .json(&json!({"username":"owner","password":password,"keepSignedIn":false}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let mut cookie: header::HeaderValue = signed_in
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with("stellarr-dev-session="))
        .unwrap()
        .parse()
        .unwrap();
    cookie.set_sensitive(true);
    let browser = http(&origin, Some(cookie));
    // The account now signs in only through the work provider.
    seed(format!(
        r#"UPDATE "Users" SET "PasswordHash"=NULL WHERE "Username"='owner';
        INSERT INTO "ExternalIdentities" ("Id","UserId","Issuer","Subject","ProviderId","CreatedAt")
        SELECT '{}',"Id",'https://work.test','subject-work','work',datetime('now','-1 day') FROM "Users" WHERE "Username"='owner';"#,
        new_message_id().to_uppercase()
    ));

    // A first password needs a fresh sign-in: through the provider the
    // account is linked to, and only that one.
    let next = format!("Qa7!{}", new_message_id());
    assert!(reader.client.command(Command::Chat(
        reader.channel.clone(),
        Op::Security(Task::FirstPassword(Secret::new(next.clone())))
    )));
    let url = opened(&mut reader, Some("Praca")).await;
    approve(&browser, &origin, &url, "/api/auth/oidc/work/login").await;
    reader
        .wait(|event, _| match event {
            Event::Chat(_, ResultView::Security(v)) => {
                assert_eq!(v.message, Some(say::PASSWORD_SET));
                assert!(v.account.has_password);
                true
            }
            Event::Chat(_, ResultView::Error(e)) => panic!("{e}"),
            _ => false,
        })
        .await;
    reader
        .wait(|event, _| matches!(event, Event::Status("Live")))
        .await;
    // The app's earlier session is signed out; it holds the one it was given.
    let (second, all) = sessions(&mut reader).await;
    assert_ne!(second, first);
    assert!(!all.contains(&first));

    // Linking the other provider. A browser that is signed in already skips
    // the page that links, so the app says nothing was linked.
    assert!(reader.client.command(Command::Chat(
        reader.channel.clone(),
        Op::Security(Task::Link("default".into()))
    )));
    let url = opened(&mut reader, None).await;
    approve(&browser, &origin, &url, "/api/auth/oidc/login").await;
    reader
        .wait(|event, _| match event {
            Event::Chat(_, ResultView::Error(e)) => {
                assert_eq!(*e, say::NOT_LINKED);
                true
            }
            Event::Chat(_, ResultView::Posting) => false,
            Event::Chat(_, view) => panic!("{view:?}"),
            _ => false,
        })
        .await;
    reader
        .wait(|event, _| matches!(event, Event::Status("Live")))
        .await;
    let (third, all) = sessions(&mut reader).await;
    assert!(third != second && !all.contains(&second));
    // Linked in the browser before it approves: the app says so.
    assert!(reader.client.command(Command::Chat(
        reader.channel.clone(),
        Op::Security(Task::Link("default".into()))
    )));
    let url = opened(&mut reader, None).await;
    seed(format!(
        r#"INSERT INTO "ExternalIdentities" ("Id","UserId","Issuer","Subject","ProviderId","CreatedAt")
        SELECT '{}',"Id",'https://identity.test','subject-default','default',datetime('now') FROM "Users" WHERE "Username"='owner';"#,
        new_message_id().to_uppercase()
    ));
    approve(&browser, &origin, &url, "/api/auth/oidc/login").await;
    reader
        .wait(|event, _| match event {
            Event::Chat(_, ResultView::Security(v)) => {
                assert_eq!(v.message, Some(say::LINKED));
                let linked: Vec<_> = v
                    .account
                    .identities
                    .iter()
                    .map(|i| i.provider_id.as_deref().unwrap_or_default())
                    .collect();
                assert_eq!(linked, ["work", "default"]);
                true
            }
            Event::Chat(_, ResultView::Error(e)) => panic!("{e}"),
            _ => false,
        })
        .await;
    reader
        .wait(|event, _| matches!(event, Event::Status("Live")))
        .await;
    // Each sign-in in the browser left the app one session.
    let (fourth, all) = sessions(&mut reader).await;
    assert!(fourth != third && !all.contains(&third));
}
