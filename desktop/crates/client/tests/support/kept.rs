//! The web's "keep me signed in" against a disposable API: a kept session
//! signs the next run in, one not kept asks again, and signing out or the
//! server ending the session deletes what this device kept.
use super::*;
use stellarr_client::{Access, Recovery};

/// One run of the app: a sign-in, or the start that restores a kept session.
fn run(origin: &str, password: &str, access: Access, keep: bool) -> (Client, Arc<Notify>) {
    let wake = Arc::new(Notify::new());
    let signal = wake.clone();
    let client = Client::connect_kept(
        Credentials {
            origin: origin.into(),
            username: "owner".into(),
            password: password.into(),
            server_id: None,
            cache_dir: None,
        },
        access,
        keep,
        move || signal.notify_one(),
    )
    .unwrap();
    (client, wake)
}

/// The next event that decides what the app shows.
async fn next(client: &Client, wake: &Notify, live: bool) -> Event {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            while let Some(event) = client.try_recv() {
                match event {
                    Event::Bootstrap { .. } if !live => return event,
                    Event::Status("Live") if live => return event,
                    Event::Recovery(_) | Event::Ended(_) => return event,
                    _ => {}
                }
            }
            wake.notified().await;
        }
    })
    .await
    .expect("timed out waiting for the run")
}

/// How the run ended: the live socket may come back meanwhile.
async fn ended(client: &Client, wake: &Notify) -> &'static str {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            while let Some(event) = client.try_recv() {
                if let Event::Ended(e) = event {
                    return e;
                }
            }
            wake.notified().await;
        }
    })
    .await
    .expect("timed out waiting for the end")
}

/// Starts the app as it opens at a remembered instance: signed in, or asking.
async fn restart(origin: &str) -> bool {
    let (client, wake) = run(origin, "", Access::Restore, false);
    match next(&client, &wake, true).await {
        Event::Status("Live") => true,
        Event::Recovery(Recovery::Instance(facts)) => {
            assert!(!facts.setup);
            false
        }
        event => panic!("{event:?}"),
    }
}

async fn sign_in(origin: &str, password: &str, keep: bool) -> (Client, Arc<Notify>) {
    let (client, wake) = run(origin, password, Access::Password, keep);
    let event = next(&client, &wake, true).await;
    assert!(matches!(event, Event::Status("Live")), "{event:?}");
    (client, wake)
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires a local STELLARR_API_BIN and loopback sockets"]
async fn a_kept_session_signs_the_next_run_in_until_it_ends() {
    let (server, code) = server();
    let origin = server.origin.as_str();
    let password = format!("Qa7!{}", new_message_id());
    http(origin, None)
        .post(format!("{origin}/api/auth/register"))
        .json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    // Without the choice the next run asks again.
    drop(sign_in(origin, &password, false).await);
    assert!(!restart(origin).await);

    // With it the next run is signed in, and the restored session works:
    // the bootstrap, the live socket and a message sent on it.
    drop(sign_in(origin, &password, true).await);
    let (client, wake) = run(origin, "", Access::Restore, false);
    let Event::Bootstrap { me, channels, .. } = next(&client, &wake, false).await else {
        panic!("not restored")
    };
    assert_eq!(me, "Owner");
    let channel = channels.first().unwrap().id.clone();
    assert!(matches!(
        next(&client, &wake, true).await,
        Event::Status("Live")
    ));
    let sent = new_message_id();
    assert!(client.command(Command::Send {
        channel_id: channel,
        content: "kept".into(),
        client_message_id: sent.clone(),
    }));
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            while let Some(event) = client.try_recv() {
                match event {
                    Event::Sent(key) if key == sent => return,
                    Event::SendFailed(_, e) | Event::Ended(e) => panic!("{e}"),
                    _ => {}
                }
            }
            wake.notified().await;
        }
    })
    .await
    .expect("the restored session sends");
    // A second start still finds it: restoring keeps it kept.
    drop(client);
    assert!(restart(origin).await);

    // Signing out deletes it.
    let (client, wake) = run(origin, "", Access::Restore, false);
    assert!(matches!(
        next(&client, &wake, true).await,
        Event::Status("Live")
    ));
    assert!(client.command(Command::Logout));
    assert_eq!(ended(&client, &wake).await, "Wylogowano.");
    drop(client);
    assert!(!restart(origin).await);

    // The server ending the session while the app runs deletes it.
    let (client, wake) = sign_in(origin, &password, true).await;
    let other = http(origin, None)
        .post(format!("{origin}/api/auth/login"))
        .json(&json!({"username":"owner","password":password,"keepSignedIn":false}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let mut session: header::HeaderValue = other
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with("stellarr-dev-session="))
        .expect("session cookie")
        .parse()
        .unwrap();
    session.set_sensitive(true);
    let elsewhere = http(origin, Some(session));
    let revoke = || async {
        elsewhere
            .post(format!("{origin}/api/me/security/sessions/revoke-others"))
            .json(&json!({}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    };
    revoke().await;
    assert_eq!(
        ended(&client, &wake).await,
        "Sesja wygasła. Zaloguj się ponownie."
    );
    drop(client);
    assert!(!restart(origin).await);

    // Ended while the app was closed: the next run asks again, and forgets it.
    drop(sign_in(origin, &password, true).await);
    revoke().await;
    assert!(!restart(origin).await);
    assert!(!restart(origin).await);
}
