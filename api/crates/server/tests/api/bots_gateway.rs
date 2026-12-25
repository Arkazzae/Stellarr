//! The bot gateway, `/hubs/bots`: a worker opens it with a bearer credential
//! and the subprotocol `stellarr.bot.v1`, is told `ready`, is kept alive by
//! frames, and is closed with the codes of the contract's section 5. The
//! timings the contract fixes in seconds are shortened through the Testing
//! settings where a test would otherwise wait for them.
//!
//! Installations cannot be made through a route yet, so where a test needs one
//! it writes the row through its own connection to the database.

use std::time::{Duration, Instant};

use http::Method;
use rusqlite::params;
use serde_json::{Value, json};
use stellarr_api::integrations::{self, Kind};
use stellarr_api::values::{Id, Timestamp};

use crate::support::{BotClient, HubClient, Person, Request, Response, Server, upgrade_bot};

const COOKIE: &str = "stellarr-dev-session";
const OPERATOR_URL: &str = "https://dice.example";

/// Dice at `version`; with `sides` it has one more optional option on its
/// second command, which an installation has to accept before it is sent.
fn dice(version: &str, sides: bool) -> String {
    let mut value = json!({
        "protocol": 1, "id": "dice", "version": version, "name": "Dice",
        "description": "Roll dice in a selected channel.",
        "author": { "name": "Dice Club", "url": OPERATOR_URL },
        "permissions": ["commands.respond"],
        "commands": [
            { "name": "rzut", "description": "Roll dice, for example 2d6.", "options": [
                { "name": "dice", "description": "Dice expression", "type": "string", "required": true } ] },
            { "name": "status", "description": "Say how the dice are.", "options": [] }
        ]
    });
    if sides {
        value["commands"][1]["options"] = json!([{ "name": "x", "description": "X", "type": "integer", "required": false }]);
    }
    value.to_string()
}

fn cookie(person: &Person) -> String {
    format!("{COOKIE}={}", person.client.cookie(COOKIE).expect("signed in"))
}

/// An instance with its owner and somebody who owns two servers of their own.
struct Scene {
    server: Server,
    owner: Person,
    maya: Person,
    orbit: String,
    crew: String,
}

impl Scene {
    async fn new() -> Scene {
        Scene::with(&[]).await
    }

    /// With more variables in the server's environment: the timings.
    async fn with(extra: &[(&str, &str)]) -> Scene {
        let server = Server::start_with(extra).await;
        let owner = server.found("owner").await;
        let maya = server.register("maya").await;
        let mut ids = Vec::new();
        for name in ["Orbit", "Crew"] {
            let made = maya.client.post_json("/api/servers", &json!({ "name": name })).await;
            assert_eq!(made.status, 201, "{}", made.text());
            ids.push(made.json::<Value>()["id"].as_str().unwrap().to_string());
        }
        let crew = ids.pop().unwrap();
        let orbit = ids.pop().unwrap();
        Scene { server, owner, maya, orbit, crew }
    }

    fn address(&self) -> std::net::SocketAddr {
        self.server.address()
    }

    async fn owner_call(&self, method: Method, path: &str, body: Option<Value>) -> Response {
        let mut request = Request::new(method, path);
        if let Some(body) = body {
            request = request.json(&body);
        }
        self.owner.client.send(request).await
    }

    /// Admits `text` through Cockpit and returns the bot's id and its token.
    async fn admitted(&self, text: &str) -> (String, String) {
        let operator = json!({ "name": "Dice Club", "url": OPERATOR_URL });
        let response = self
            .owner_call(Method::POST, "/api/cockpit/bots", Some(json!({ "manifest": text, "operator": operator })))
            .await;
        assert_eq!(response.status, 201, "{}", response.text());
        let answer = response.json::<Value>();
        (answer["bot"]["id"].as_str().unwrap().to_string(), answer["token"].as_str().unwrap().to_string())
    }

    async fn update(&self, id: &str, text: &str) {
        let response = self
            .owner_call(Method::POST, &format!("/api/cockpit/bots/{id}/revisions"), Some(json!({ "manifest": text })))
            .await;
        assert_eq!(response.status, 200, "{}", response.text());
    }

    async fn rotate(&self, id: &str) -> String {
        let response = self.owner_call(Method::POST, &format!("/api/cockpit/bots/{id}/credential"), None).await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json::<Value>()["token"].as_str().unwrap().to_string()
    }

    async fn enable(&self, id: &str, enabled: bool) {
        let response = self
            .owner_call(Method::PATCH, &format!("/api/cockpit/bots/{id}"), Some(json!({ "enabled": enabled })))
            .await;
        assert_eq!(response.status, 200, "{}", response.text());
    }

    /// The bot as Cockpit lists it.
    async fn listed(&self, id: &str) -> Value {
        let response = self.owner_call(Method::GET, "/api/cockpit/bots", None).await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json::<Value>()["bots"]
            .as_array()
            .unwrap()
            .iter()
            .find(|bot| bot["id"] == id)
            .cloned()
            .expect("the bot is listed")
    }

    /// An installation of the bot on `server`, pinned to `version`, as the
    /// installation routes will make one.
    fn install(&self, app: &str, server: &str, version: &str) -> Id {
        let db = self.server.database();
        let installation = Id::random();
        let server = Id::parse(server).unwrap();
        let author = integrations::create_author(&db, Kind::Bot, server, installation, "Dice").unwrap();
        db.execute(
            "INSERT INTO \"BotInstallations\" (\"Id\", \"ServerId\", \"AppId\", \"AuthorId\", \"Version\", \"OperatorName\", \"OperatorUrl\", \"ActorKey\", \"InstalledById\", \"CreatedAt\")
             VALUES (?1, ?2, ?3, ?4, ?5, 'Dice Club', ?6, ?7, ?8, ?9)",
            params![installation, server, Id::parse(app).unwrap(), author, version, OPERATOR_URL, vec![7u8; 32], Id::parse(&self.maya.id).unwrap(), Timestamp::now()],
        )
        .unwrap();
        installation
    }

    fn paired_at(&self, id: &str) -> Option<String> {
        self.server
            .database()
            .query_row("SELECT \"PairedAt\" FROM \"BotApps\" WHERE \"Id\" = ?1", [Id::parse(id).unwrap()], |row| row.get(0))
            .unwrap()
    }

    /// A connection of maya's that follows `server`, quiet.
    async fn hub(&self, server: &str) -> HubClient {
        let mut hub = HubClient::connect_to(self.address(), &format!("?serverId={server}"), &cookie(&self.maya)).await;
        hub.quiet_for(Duration::from_millis(400)).await;
        hub
    }
}

/// The servers a connection was told the commands of changed in, within `wait`.
async fn told(hub: &mut HubClient, wait: u64) -> Vec<String> {
    hub.quiet_for(Duration::from_millis(wait))
        .await
        .into_iter()
        .filter(|record| record["name"] == "ChannelCommandsChanged")
        .map(|record| record["data"]["serverId"].as_str().unwrap().to_string())
        .collect()
}

/// A worker that hung up, once the instance has let go of it (Cockpit says it
/// is offline).
async fn gone(scene: &Scene, id: &str, bot: BotClient) {
    bot.hang_up().await;
    for _ in 0..100 {
        if !scene.listed(id).await["online"].as_bool().unwrap() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the instance still has the worker");
}

#[tokio::test]
async fn start_a_second_worker_with_the_same_credential_it_becomes_the_active_connection_the_first_is_closed_with_4001_a_third_started_within_5_seconds_is_closed_with_1013() {
    // The contract's five seconds, as one and a half.
    let scene = Scene::with(&[("Testing__BotSupersedeGuardMs", "1500")]).await;
    let (_, token) = scene.admitted(&dice("1.0.0", false)).await;

    let mut first = BotClient::connect(scene.address(), &token).await;
    tokio::time::sleep(Duration::from_millis(1600)).await;
    let mut second = BotClient::connect(scene.address(), &token).await;
    assert_eq!(first.close().await, (4001, "superseded".to_string()));

    // The second is the active one, and a third that comes at once is not let in.
    assert_eq!(BotClient::closed_at_once(scene.address(), &token).await.0, 1013);
    second.pong().await;
    assert!(second.frames_for(Duration::from_millis(300)).await.is_empty(), "the second is still connected");

    // Once the second has stood for the guard, a third supersedes it.
    tokio::time::sleep(Duration::from_millis(1600)).await;
    let _third = BotClient::connect(scene.address(), &token).await;
    assert_eq!(second.close().await.0, 4001);
}

#[tokio::test]
async fn open_the_gateway_without_a_credential_with_a_members_session_cookie_with_a_revoked_token_and_with_a_valid_one() {
    let scene = Scene::with(&[("Testing__BotPingMs", "300"), ("Testing__BotSilenceMs", "1500")]).await;
    let (id, old) = scene.admitted(&dice("1.0.0", false)).await;
    let token = scene.rotate(&id).await;

    // No credential: 401, and not an upgrade.
    let bare = BotClient::refused(scene.address(), None).await;
    assert_eq!(bare.status, 401, "{}", bare.head);
    assert_eq!(bare.header("www-authenticate"), Some("Bearer"));

    // A member's session gets nothing here, `Origin` or not.
    let origin = format!("http://{}", scene.address());
    let (with_cookie, _stream) = upgrade_bot(
        scene.address(),
        &[("Sec-WebSocket-Protocol", "stellarr.bot.v1"), ("Cookie", &cookie(&scene.maya)), ("Origin", &origin)],
    )
    .await;
    assert_eq!(with_cookie.status, 401, "{}", with_cookie.head);

    // A token that was revoked by the rotation: let through, closed before any ready.
    assert_eq!(BotClient::closed_at_once(scene.address(), &old).await, (4401, "unauthorized".to_string()));

    // A valid one: a working connection that outlives its silence limit on pings and pongs.
    let mut bot = BotClient::connect(scene.address(), &token).await;
    assert_eq!(bot.ready()["appId"], id);
    assert!(bot.frames_for(Duration::from_millis(3000)).await.is_empty());
    assert!(bot.pings() >= 6, "{} pings in three seconds", bot.pings());
    bot.pong().await;
    assert!(bot.frames_for(Duration::from_millis(300)).await.is_empty());
}

#[tokio::test]
async fn fail_the_authentication_31_times_in_a_minute_from_one_address() {
    let scene = Scene::new().await;
    let (_, token) = scene.admitted(&dice("1.0.0", false)).await;

    for n in 0..15 {
        let closed = BotClient::closed_at_once(scene.address(), &format!("unknown-token-{n}")).await;
        assert_eq!(closed.0, 4401);
        let refused = BotClient::refused(scene.address(), Some(&format!("Basic attempt-{n}"))).await;
        assert_eq!(refused.status, 401);
    }
    // That was thirty failures. The thirty-first, whatever it says, is
    // refused before any upgrade, with how long to wait.
    let limited = BotClient::refused(scene.address(), Some("Bearer unknown-token-last")).await;
    assert_eq!(limited.status, 429, "{}", limited.head);
    let wait: u64 = limited.header("retry-after").expect("Retry-After").parse().unwrap();
    assert!((1..=60).contains(&wait), "{wait}");
    // A good credential from the same address is turned away as well.
    assert_eq!(BotClient::refused(scene.address(), Some(&format!("Bearer {token}"))).await.status, 429);
}

#[tokio::test]
async fn a_request_that_is_sent_twice_is_one_failed_authentication() {
    // Node 24 sends a refused upgrade twice, so an honest client would lose
    // two of its thirty to every refusal.
    let scene = Scene::new().await;
    let (_, token) = scene.admitted(&dice("1.0.0", false)).await;

    for n in 0..20 {
        for _ in 0..2 {
            let refused = BotClient::refused(scene.address(), Some(&format!("Basic attempt-{n}"))).await;
            assert_eq!(refused.status, 401, "attempt {n}");
        }
    }
    for n in 20..30 {
        let refused = BotClient::refused(scene.address(), Some(&format!("Basic attempt-{n}"))).await;
        assert_eq!(refused.status, 401, "attempt {n}");
    }
    assert_eq!(BotClient::refused(scene.address(), Some(&format!("Bearer {token}"))).await.status, 429);
}

#[tokio::test]
async fn stop_answering_pings_while_the_socket_stays_open_the_instance_closes_with_1001() {
    let scene = Scene::with(&[("Testing__BotPingMs", "200"), ("Testing__BotSilenceMs", "700")]).await;
    let (_, token) = scene.admitted(&dice("1.0.0", false)).await;
    let mut bot = BotClient::connect(scene.address(), &token).await;
    bot.answer_pings(false);

    let started = Instant::now();
    let closed = bot.close().await;

    assert_eq!(closed.0, 1001, "{closed:?}");
    assert!(bot.pings() >= 2, "the instance pinged: {}", bot.pings());
    assert!(started.elapsed() >= Duration::from_millis(600), "closed after {:?}", started.elapsed());
}

#[tokio::test]
async fn restart_the_instance_with_a_worker_connected_the_workers_socket_closes_with_1012() {
    let Scene { server, owner, .. } = Scene::new().await;
    let operator = json!({ "name": "Dice Club", "url": OPERATOR_URL });
    let admitted = owner
        .client
        .send(Request::new(Method::POST, "/api/cockpit/bots").json(&json!({ "manifest": dice("1.0.0", false), "operator": operator })))
        .await;
    let token = admitted.json::<Value>()["token"].as_str().unwrap().to_string();
    let mut bot = BotClient::connect(server.address(), &token).await;

    let stopping = tokio::spawn(server.stop());

    assert_eq!(bot.close().await.0, 1012);
    assert!(stopping.await.unwrap(), "the instance left cleanly");
}

#[tokio::test]
async fn send_a_frame_of_an_unknown_type_then_one_over_the_limit_1002_then_1009() {
    let scene = Scene::new().await;
    let (_, token) = scene.admitted(&dice("1.0.0", false)).await;

    let mut bot = BotClient::connect(scene.address(), &token).await;
    bot.send(&json!({ "type": "command.invoke", "interactionId": "q9" })).await;
    assert_eq!(bot.close().await.0, 1002);

    let mut bot = BotClient::connect(scene.address(), &token).await;
    // Exactly the limit is fine.
    let frame = |size: usize| {
        let head = r#"{"type":"pong","padding":""#;
        let tail = r#""}"#;
        format!("{head}{}{tail}", "x".repeat(size - head.len() - tail.len()))
    };
    bot.send_text(&frame(640 * 1024)).await;
    assert!(bot.frames_for(Duration::from_millis(300)).await.is_empty(), "640 KiB is let through");
    bot.send_text(&frame(640 * 1024 + 1)).await;
    assert_eq!(bot.close().await.0, 1009);
}

#[tokio::test]
async fn a_message_that_is_not_an_envelope_or_is_binary_closes_with_1002() {
    let scene = Scene::new().await;
    let (_, token) = scene.admitted(&dice("1.0.0", false)).await;

    for text in ["", "ping", "[]", "{}", r#"{"type":7}"#, r#""pong""#] {
        let mut bot = BotClient::connect(scene.address(), &token).await;
        bot.send_text(text).await;
        assert_eq!(bot.close().await.0, 1002, "{text:?}");
    }
    let mut bot = BotClient::connect(scene.address(), &token).await;
    bot.send_binary(br#"{"type":"pong"}"#).await;
    assert_eq!(bot.close().await.0, 1002, "binary");
}

#[tokio::test]
async fn a_wrong_or_missing_subprotocol_is_refused_with_400() {
    let scene = Scene::new().await;
    let (_, token) = scene.admitted(&dice("1.0.0", false)).await;
    let bearer = format!("Bearer {token}");

    let (missing, _) = upgrade_bot(scene.address(), &[("Authorization", &bearer)]).await;
    assert_eq!(missing.status, 400, "{}", missing.head);
    let (wrong, _) = upgrade_bot(scene.address(), &[("Authorization", &bearer), ("Sec-WebSocket-Protocol", "stellarr.v1")]).await;
    assert_eq!(wrong.status, 400, "{}", wrong.head);
    // Among others, it is found.
    let (among, stream) = upgrade_bot(
        scene.address(),
        &[("Authorization", &bearer), ("Sec-WebSocket-Protocol", "chat, stellarr.bot.v1")],
    )
    .await;
    let bot = BotClient::from_upgrade(among, stream).await;
    assert_eq!(bot.ready()["type"], "ready");
}

#[tokio::test]
async fn ready_carries_the_instance_the_limits_and_the_revisions_in_use() {
    let scene = Scene::new().await;
    let (id, token) = scene.admitted(&dice("1.0.0", false)).await;
    scene.update(&id, &dice("1.1.0", true)).await;
    scene.install(&id, &scene.orbit, "1.0.0");
    scene.install(&id, &scene.crew, "1.1.0");

    let bot = BotClient::connect(scene.address(), &token).await;

    let ready = bot.ready();
    let instance = scene.server.anonymous().get("/.well-known/stellarr/client").await.json::<Value>()["instanceId"].clone();
    assert!(instance.is_string(), "the discovery document names the instance");
    assert_eq!(ready["instanceId"], instance);
    assert_eq!(ready["appId"], id);
    assert!(ready["serverTime"].as_str().unwrap().ends_with('Z'));
    assert_eq!(ready["pingIntervalMs"], 20000);
    assert_eq!(ready["maxFrameBytes"], 655_360);
    assert_eq!(ready["revisionGraceDays"], 30);
    assert_eq!(ready["revisions"], json!({ "current": "1.1.0", "pinned": ["1.0.0", "1.1.0"] }));
    assert_eq!(ready["features"], json!(["messages.send", "conversations", "voice.play"]));
    assert!(bot.destinations().is_empty(), "a bot that only answers commands may post nowhere");
    let mut members: Vec<&str> = ready.as_object().unwrap().keys().map(String::as_str).collect();
    members.sort_unstable();
    assert_eq!(
        members,
        ["appId", "features", "instanceId", "maxFrameBytes", "pingIntervalMs", "revisionGraceDays", "revisions", "serverTime", "type"]
    );
    bot.hang_up().await;

    // The days are the instance owner's setting.
    let settings = json!({
        "instanceName": "Orbit", "timeZone": "UTC", "mailingEnabled": false, "mailFromAddress": "",
        "inviteMailEnabled": true, "recoveryMailEnabled": true, "alertMailEnabled": false,
        "backupRetentionDays": 14, "logRetentionDays": 30, "orphanObjectRetentionDays": 1, "automaticCleanupEnabled": true,
        "botRevisionGraceDays": 7
    });
    let saved = scene.owner_call(Method::PUT, "/api/cockpit/settings", Some(settings)).await;
    assert_eq!(saved.status, 200, "{}", saved.text());
    tokio::time::sleep(Duration::from_millis(100)).await;
    let again = BotClient::connect(scene.address(), &token).await;
    assert_eq!(again.ready()["revisionGraceDays"], 7);
}

#[tokio::test]
async fn the_first_authenticated_connection_pairs_the_bot_and_cockpit_says_paired_and_online() {
    let scene = Scene::new().await;
    let (id, token) = scene.admitted(&dice("1.0.0", false)).await;
    let before = scene.listed(&id).await;
    assert_eq!((before["paired"].as_bool(), before["online"].as_bool()), (Some(false), Some(false)));
    assert_eq!(scene.paired_at(&id), None);

    // A refused connection pairs nothing.
    assert_eq!(BotClient::closed_at_once(scene.address(), "not-the-token").await.0, 4401);
    assert_eq!(scene.paired_at(&id), None);

    let bot = BotClient::connect(scene.address(), &token).await;
    let during = scene.listed(&id).await;
    assert_eq!((during["paired"].as_bool(), during["online"].as_bool()), (Some(true), Some(true)));
    let paired = scene.paired_at(&id).expect("paired");

    gone(&scene, &id, bot).await;
    let after = scene.listed(&id).await;
    assert_eq!((after["paired"].as_bool(), after["online"].as_bool()), (Some(true), Some(false)));

    // A later connection leaves the first moment alone.
    let again = BotClient::connect(scene.address(), &token).await;
    assert_eq!(scene.paired_at(&id), Some(paired));
    again.hang_up().await;

    // Nothing the instance logged about any of it has a credential.
    let log = scene.server.log().join("
");
    assert!(log.contains("/hubs/bots"), "the requests are logged");
    assert!(!log.contains(&token) && !log.contains("not-the-token"));
}

#[tokio::test]
async fn rotating_the_credential_in_cockpit_closes_the_connection_with_4401_and_the_old_token_is_refused() {
    let scene = Scene::new().await;
    let (id, old) = scene.admitted(&dice("1.0.0", false)).await;
    let mut bot = BotClient::connect(scene.address(), &old).await;

    let fresh = scene.rotate(&id).await;

    assert_eq!(bot.close().await, (4401, "unauthorized".to_string()));
    assert_eq!(BotClient::closed_at_once(scene.address(), &old).await.0, 4401);
    let again = BotClient::connect(scene.address(), &fresh).await;
    assert_eq!(again.ready()["appId"], id);
}

#[tokio::test]
async fn disabling_closes_with_4403_a_reconnect_while_disabled_gets_4403_again_and_after_enabling_the_same_token_connects() {
    let scene = Scene::new().await;
    let (id, token) = scene.admitted(&dice("1.0.0", false)).await;
    let mut bot = BotClient::connect(scene.address(), &token).await;

    scene.enable(&id, false).await;

    assert_eq!(bot.close().await, (4403, "disabled".to_string()));
    assert_eq!(BotClient::closed_at_once(scene.address(), &token).await, (4403, "disabled".to_string()));
    assert!(!scene.listed(&id).await["online"].as_bool().unwrap());

    scene.enable(&id, true).await;
    let again = BotClient::connect(scene.address(), &token).await;
    assert_eq!(again.ready()["appId"], id);
}

#[tokio::test]
async fn an_approved_update_sends_revisions_changed() {
    let scene = Scene::new().await;
    let (id, token) = scene.admitted(&dice("1.0.0", false)).await;
    scene.install(&id, &scene.orbit, "1.0.0");
    let mut bot = BotClient::connect(scene.address(), &token).await;
    assert_eq!(bot.ready()["revisions"], json!({ "current": "1.0.0", "pinned": ["1.0.0"] }));

    // An added option is not accepted by the installation yet: it stays at 1.0.0.
    scene.update(&id, &dice("1.1.0", true)).await;

    let changed = bot.frame_of("revisions.changed").await;
    assert_eq!(changed, json!({ "type": "revisions.changed", "current": "1.1.0", "pinned": ["1.0.0"] }));
    assert!(bot.frames_for(Duration::from_millis(300)).await.is_empty(), "once");
}

#[tokio::test]
async fn channel_commands_changed_reaches_a_member_after_the_offline_grace_and_again_on_return_and_not_when_the_worker_comes_back_inside_the_grace() {
    // The contract's thirty seconds, as two.
    let scene = Scene::with(&[("Testing__BotOfflineGraceMs", "2000")]).await;
    let (id, token) = scene.admitted(&dice("1.0.0", false)).await;
    scene.install(&id, &scene.orbit, "1.0.0");
    let mut hub = scene.hub(&scene.orbit).await;

    // Nobody has heard of the worker since the instance started: it is back.
    let bot = BotClient::connect(scene.address(), &token).await;
    assert_eq!(told(&mut hub, 500).await, [scene.orbit.as_str()]);

    // It restarts inside the grace: nothing is sent, not now and not later.
    gone(&scene, &id, bot).await;
    let bot = BotClient::connect(scene.address(), &token).await;
    assert!(told(&mut hub, 3000).await.is_empty());

    // It goes, and the grace runs out: once.
    gone(&scene, &id, bot).await;
    assert_eq!(told(&mut hub, 3500).await, [scene.orbit.as_str()]);

    // It comes back after the grace.
    let bot = BotClient::connect(scene.address(), &token).await;
    assert_eq!(told(&mut hub, 500).await, [scene.orbit.as_str()]);
    // And a server with no installation hears nothing.
    let mut crew = scene.hub(&scene.crew).await;
    gone(&scene, &id, bot).await;
    assert!(told(&mut crew, 3000).await.is_empty());
}

#[tokio::test]
async fn an_interaction_reply_for_an_unknown_id_gets_interaction_error_unknown_interaction_and_does_not_close_the_socket() {
    let scene = Scene::new().await;
    let (_, token) = scene.admitted(&dice("1.0.0", false)).await;
    let mut bot = BotClient::connect(scene.address(), &token).await;

    bot.send(&json!({ "type": "interaction.reply", "interactionId": "q9", "text": "2d6 → 8" })).await;
    assert_eq!(bot.frame().await, json!({ "type": "interaction.error", "interactionId": "q9", "code": "unknown_interaction" }));
    bot.send(&json!({ "type": "interaction.decline", "interactionId": "q10", "reason": "No." })).await;
    assert_eq!(bot.frame().await, json!({ "type": "interaction.error", "interactionId": "q10", "code": "unknown_interaction" }));

    // A reply with no id is an invalid reply, and the socket is still open.
    bot.send(&json!({ "type": "interaction.reply", "text": "hi" })).await;
    assert_eq!(bot.frame().await, json!({ "type": "interaction.error", "interactionId": null, "code": "invalid_reply" }));
    bot.pong().await;
    assert!(bot.frames_for(Duration::from_millis(300)).await.is_empty());
}
