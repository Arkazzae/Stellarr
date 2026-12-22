use super::*;

/// What another person on the server sees of the owner.
async fn seen(guest: &Http, origin: &str) -> (String, String) {
    let shown: Value = guest
        .get(format!("{origin}/api/bootstrap"))
        // A kept connection would not outlive the API's restart.
        .header(header::CONNECTION, "close")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let members = shown["members"].as_array().unwrap();
    let owner = members
        .iter()
        .find(|m| m["displayName"] == "Owner")
        .unwrap();
    let text = |key: &str| owner[key].as_str().unwrap_or_default().to_owned();
    (text("presence"), text("customStatus"))
}
async fn sees(guest: &Http, origin: &str, presence: &str, status: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let (now, words) = seen(guest, origin).await;
        if now == presence && words == status {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{now} {words:?}, not {presence} {status:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires a local STELLARR_API_BIN and loopback sockets"]
async fn availability_and_status() {
    let (mut server, code) = server();
    let origin = server.origin.clone();
    let password = format!("Qa7!{}", new_message_id());
    let register = async |data: Value| {
        let response = http(&origin, None)
            .post(format!("{origin}/api/auth/register"))
            .json(&data)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        http(&origin, Some(empty::cookie(&response)))
    };
    let owner = register(json!({"username":"owner","displayName":"Owner","email":"owner@example.test","setupCode":code,"password":password})).await;
    let post = async |path: &str, data: Value| -> Value {
        owner
            .post(format!("{origin}{path}"))
            .json(&data)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap()
    };
    let invite = post("/api/admin/invites", json!({})).await;
    let invite = invite["url"].as_str().unwrap().rsplit('/').next().unwrap();
    let guest = register(json!({"username":"guest","displayName":"Guest","email":"guest@example.test","inviteCode":invite,"password":password})).await;
    let other = post("/api/servers", json!({"name":"Other"})).await;
    let other = other["id"].as_str().unwrap();

    let mut reader = Reader::start(&server, &password).await;
    sees(&guest, &origin, "online", "").await;
    for value in ["idle", "offline", "online", "dnd"] {
        assert!(reader.client.command(Command::Presence(value.into())));
        reader
            .wait(|e, _| matches!(e, Event::Presence(_, now) if now == value))
            .await;
        sees(&guest, &origin, value, "").await;
    }
    for text in ["🎧 Focus", ""] {
        assert!(reader.client.command(Command::CustomStatus(text.into())));
        reader
            .wait(|e, _| matches!(e, Event::CustomStatus(now) if now == text))
            .await;
        sees(&guest, &origin, "dnd", text).await;
    }

    // The API forgets the choice with every restart. The connection says it
    // again, and so does the first one to another server.
    let listen = origin.strip_prefix("http://").unwrap();
    let stop = |server: &mut Server| {
        let mut child = server.child.take().unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
    };
    stop(&mut server);
    launch(&mut server, &[], listen, false);
    sees(&guest, &origin, "dnd", "").await;
    // The availability goes out first and the history is read after it. An API
    // stopped in between would be a lost connection the client reports.
    for status in ["Reconnecting", "Live"] {
        reader
            .wait(|e, _| matches!(e, Event::Status(now) if *now == status))
            .await;
    }
    stop(&mut server);
    // Long enough for the attempts to reconnect to grow apart.
    tokio::time::sleep(Duration::from_millis(3500)).await;
    launch(&mut server, &[], listen, false);
    assert_eq!(seen(&guest, &origin).await.0, "offline");
    assert!(reader.client.command(Command::Server(other.into())));
    reader
        .wait(|e, _| matches!(e, Event::Bootstrap { server, .. } if server.id == other))
        .await;
    sees(&guest, &origin, "dnd", "").await;
}
