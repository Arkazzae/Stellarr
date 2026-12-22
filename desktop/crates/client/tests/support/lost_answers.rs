//! A server that goes away, or stands behind a proxy that answers for it,
//! while the client asks what the viewer sees.
use super::{front::*, *};

/// A server with two text channels behind a front, and its owner.
struct World {
    api: Server,
    /// The API's own address, for its next start.
    listen: String,
    front: Front,
    host: Http,
    password: String,
}
impl World {
    async fn new() -> Self {
        let (mut api, code) = server();
        let listen = api.origin.strip_prefix("http://").unwrap().to_owned();
        let front = Front::new(&listen);
        api.origin.clone_from(&front.origin);
        let password = format!("Qa7!{}", new_message_id());
        let host = join(
            &front.origin,
            json!({"username":"host","displayName":"Host","email":"host@example.test","setupCode":code,"password":password}),
        )
        .await;
        let world = Self {
            api,
            listen,
            front,
            host,
            password,
        };
        world
            .post(
                "/api/admin/channels",
                json!({"name":"reports","kind":"text"}),
            )
            .await;
        world
    }
    async fn post(&self, path: &str, data: Value) -> Value {
        let request = self.host.post(format!("{}{path}", self.front.origin));
        let response = request.json(&data).send().await.unwrap();
        response.error_for_status().unwrap().json().await.unwrap()
    }
    /// The client of a member who is not staff, live, and that member.
    async fn member(&self) -> (Reader, Http) {
        let invite = self.post("/api/admin/invites", json!({})).await;
        let invite = invite["url"].as_str().unwrap().rsplit('/').next().unwrap();
        let member = join(
            &self.front.origin,
            json!({"username":"owner","displayName":"Owner","email":"owner@example.test","inviteCode":invite,"password":self.password}),
        )
        .await;
        let reader = Reader::connect(&self.api, &self.password).await;
        self.front.forget();
        (reader, member)
    }
    fn stop(&mut self) {
        let mut child = self.api.child.take().unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
    }
    fn start(&mut self) {
        launch(&mut self.api, &[], &self.listen, false);
        self.api.origin.clone_from(&self.front.origin);
    }
}
async fn join(origin: &str, data: Value) -> Http {
    let request = http(origin, None).post(format!("{origin}/api/auth/register"));
    let response = request.json(&data).send().await.unwrap();
    let response = response.error_for_status().unwrap();
    http(origin, Some(empty::cookie(&response)))
}
/// Waits for this status; the session may not start over meanwhile.
async fn status(reader: &mut Reader, status: &str) {
    reader
        .wait(|event, _| {
            assert!(!matches!(event, Event::Bootstrap { .. }), "started over");
            matches!(event, Event::Status(now) if *now == status)
        })
        .await;
}
/// Sends this and waits until the server has it and it stands in the room once.
async fn sends(reader: &mut Reader, text: &str) {
    let id = new_message_id();
    assert!(reader.client.command(Command::Send {
        channel_id: reader.channel.clone(),
        content: text.into(),
        client_message_id: id.clone(),
    }));
    let mut sent = false;
    reader
        .wait(|event, reader| {
            sent |= matches!(event, Event::Sent(sent) if *sent == id);
            sent && reader.count(text) == 1
        })
        .await;
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires a local STELLARR_API_BIN and loopback sockets"]
async fn a_server_that_stops_while_it_is_asked_costs_no_session() {
    let mut world = World::new().await;
    let (mut reader, _) = world.member().await;
    sends(&mut reader, "przed").await;
    world.stop();
    status(&mut reader, "Reconnecting").await;
    // The server is back, and gone again while the client asks it.
    world.front.next(&[Act::Slow(Duration::from_millis(400))]);
    world.start();
    world.front.asked();
    world.stop();
    status(&mut reader, "Reconnecting").await;
    world.start();
    status(&mut reader, "Live").await;
    sends(&mut reader, "po").await;
    assert_eq!(reader.count("przed"), 1);
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires a local STELLARR_API_BIN and loopback sockets"]
async fn a_proxy_that_answers_for_a_starting_server_costs_no_session() {
    let mut world = World::new().await;
    let (mut reader, _) = world.member().await;
    sends(&mut reader, "przed").await;
    world.stop();
    status(&mut reader, "Reconnecting").await;
    world
        .front
        .next(&[Act::Status("502 Bad Gateway"), Act::Status("404 Not Found")]);
    world.start();
    for _ in 0..3 {
        world.front.asked();
    }
    status(&mut reader, "Live").await;
    sends(&mut reader, "po").await;
    assert_eq!(reader.count("przed"), 1);
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires a local STELLARR_API_BIN and loopback sockets"]
async fn a_change_the_client_cannot_look_at_hides_the_rooms_until_it_can() {
    let world = World::new().await;
    let (mut reader, member) = world.member().await;
    let seen: Value = member
        .get(format!("{}/api/bootstrap", world.front.origin))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = seen["user"]["id"].as_str().unwrap();
    let mut rooms = seen["channels"].as_array().unwrap().iter();
    let taken = rooms.find(|r| r["name"] == "reports").unwrap()["id"]
        .as_str()
        .unwrap();
    assert_ne!(taken, reader.channel);
    sends(&mut reader, "zostaje").await;
    world.front.next(&[Act::Lose]);
    let rule = format!(
        "{}/api/admin/channels/{taken}/permissions/members/{id}",
        world.front.origin
    );
    let hide = world.host.put(rule);
    let hidden = hide
        .json(&json!({"allow":[],"deny":["viewChannel"]}))
        .send();
    hidden.await.unwrap().error_for_status().unwrap();
    reader
        .wait(|event, _| {
            assert!(
                !matches!(event, Event::ChannelLayout { .. }),
                "not asked yet"
            );
            matches!(event, Event::Withheld(layout) if layout.rooms.is_empty())
        })
        .await;
    reader
        .wait(|event, reader| {
            let Event::ChannelLayout { layout, .. } = event else {
                return false;
            };
            assert!(layout.rooms.iter().any(|r| r.id == reader.channel));
            assert!(layout.rooms.iter().all(|r| r.id != taken));
            true
        })
        .await;
    status(&mut reader, "Live").await;
    assert_eq!(reader.count("zostaje"), 1);
    sends(&mut reader, "dalej").await;
}
