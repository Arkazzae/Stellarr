//! Listing and invoking a bot's commands: `GET` and `POST
//! /api/channels/{channelId}/commands` and the `command.invoke` frame the
//! worker is sent (`sdk/BOT-CONTRACT.md`, sections 4 and 5, Appendix C.1 and
//! C.2). What ends an interaction is not built here: a row stays `pending`.
//!
//! The contract's timings and limits are shortened through the Testing
//! settings where a test would otherwise wait for them: the 30 seconds after a
//! worker's connection closed, the invocation rate, the 256 pending
//! interactions of an application.

use std::time::Duration;

use http::Method;
use rusqlite::params;
use serde_json::{Value, json};
use stellarr_api::values::{Id, Timestamp};

use crate::support::{BotClient, Client, HubClient, Person, Request, Response, Server, TempDir};

const COOKIE: &str = "stellarr-dev-session";
const SERVER_HEADER: &str = "X-Stellarr-Server";
const OPERATOR_URL: &str = "https://dice.example";
const MANAGE_CHANNELS: i64 = 2;
const SEND_MESSAGES: i64 = 1 << 9;
const VIEW_CHANNEL: i64 = 1 << 14;
const DAY: u64 = 86_400;
/// More invocations in ten seconds than the contract lets one member make.
const MANY: (&str, &str) = ("Testing__BotInvocationRate", "1000");

/// Dice at `version`, with `rzut` (a required `dice`) and `status` (none).
fn dice(version: &str, patch: impl FnOnce(&mut Value)) -> String {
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
    patch(&mut value);
    value.to_string()
}

fn with_option(value: &mut Value, name: &str, kind: &str, required: bool) {
    value["commands"][0]["options"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "name": name, "description": "An option", "type": kind, "required": required }));
}

/// An update that needs consent: the optional `sides` is added.
fn adding_sides(version: &str) -> String {
    dice(version, |value| with_option(value, "sides", "integer", false))
}

fn operator() -> Value {
    json!({ "name": "Dice Club", "url": OPERATOR_URL })
}

fn id(text: &str) -> Id {
    Id::parse(text).unwrap_or_else(|| panic!("not an id: {text}"))
}

fn cookie(person: &Person) -> String {
    format!("{COOKIE}={}", person.client.cookie(COOKIE).expect("signed in"))
}

async fn call(client: &Client, method: Method, path: &str, server: &str, body: Option<Value>) -> Response {
    let mut request = Request::new(method, path).header(SERVER_HEADER, server);
    if let Some(body) = body {
        request = request.json(&body);
    }
    client.send(request).await
}

/// The `command.invoke` frames among what the worker is sent within `wait`.
async fn invokes(bot: &mut BotClient, wait: u64) -> Vec<Value> {
    bot.frames_for(Duration::from_millis(wait))
        .await
        .into_iter()
        .filter(|frame| frame["type"] == "command.invoke")
        .collect()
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

/// An instance with its owner; `maya`, who owns two servers of her own (A is
/// Orbit and B is Crew); `ada` and `ben`, plain members of both; and `cleo`,
/// who holds `manageChannels` on Orbit.
struct Scene {
    server: Server,
    owner: Person,
    maya: Person,
    ada: Person,
    ben: Person,
    cleo: Person,
    orbit: String,
    crew: String,
    /// Channels of Orbit: `general`, one that no installation selects, and one
    /// in slow mode (30 seconds).
    general: String,
    lounge: String,
    quiet: String,
    crew_general: String,
}

fn channel_of(server: &Server, server_id: &str, name: &str) -> String {
    let found: String = server
        .database()
        .query_row(
            "SELECT \"Id\" FROM \"Channels\" WHERE \"ServerId\" = ?1 AND \"Name\" = ?2",
            params![server_id.to_uppercase(), name],
            |row| row.get(0),
        )
        .unwrap();
    found.to_lowercase()
}

fn add_channel(server: &Server, server_id: &str, name: &str, slow_mode: i64) -> String {
    let made = Id::random();
    server
        .database()
        .execute(
            "INSERT INTO \"Channels\" (\"Id\", \"ServerId\", \"Name\", \"Kind\", \"Position\", \"Topic\", \"SlowModeSeconds\", \"HideAfterInactivityHours\", \"UserLimit\", \"SectionId\")
             VALUES (?1, ?2, ?3, 0, 40, '', ?4, 0, 0, NULL)",
            params![made, server_id.to_uppercase(), name, slow_mode],
        )
        .unwrap();
    made.to_string()
}

/// A role of the server with the permissions given, held by the person.
fn grant(server: &Server, server_id: &str, person: &Person, permissions: i64) {
    let connection = server.database();
    let role = Id::random().to_db_text();
    connection
        .execute(
            "UPDATE \"ServerRoles\" SET \"Position\" = \"Position\" + 1 WHERE \"ServerId\" = ?1 AND \"IsSystem\" = 1 AND \"IsOwner\" = 0",
            [server_id.to_uppercase()],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO \"ServerRoles\" (\"Id\", \"ServerId\", \"Name\", \"Color\", \"Permissions\", \"Position\", \"IsSystem\", \"IsOwner\")
             VALUES (?1, ?2, 'Manager', '#62ad78', ?3, 1, 0, 0)",
            params![role, server_id.to_uppercase(), permissions],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO \"ServerMemberRoles\" (\"ServerId\", \"UserId\", \"RoleId\") VALUES (?1, ?2, ?3)",
            params![server_id.to_uppercase(), person.id.to_uppercase(), role],
        )
        .unwrap();
    connection
        .execute(
            "UPDATE \"ServerMembers\" SET \"RoleId\" = ?1 WHERE \"ServerId\" = ?2 AND \"UserId\" = ?3 AND \"OwnerSlot\" IS NULL",
            params![role, server_id.to_uppercase(), person.id.to_uppercase()],
        )
        .unwrap();
}

/// An override of the person's access to the channel.
fn override_for(server: &Server, server_id: &str, channel: &str, person: &Person, allow: i64, deny: i64) {
    server
        .database()
        .execute(
            "INSERT INTO \"MemberPermissionOverrides\" (\"Id\", \"ServerId\", \"TargetType\", \"TargetId\", \"UserId\", \"AllowMask\", \"DenyMask\")
             VALUES (?1, ?2, 0, ?3, ?4, ?5, ?6)",
            params![Id::random(), id(server_id), id(channel), id(&person.id), allow, deny],
        )
        .unwrap();
}

impl Scene {
    async fn new() -> Scene {
        Scene::with(&[]).await
    }

    async fn with(extra: &[(&str, &str)]) -> Scene {
        Scene::on(Server::start_with(extra).await).await
    }

    async fn on(server: Server) -> Scene {
        let owner = server.found("owner").await;
        let maya = server.register("maya").await;
        let ada = server.register("ada").await;
        let ben = server.register("ben").await;
        let cleo = server.register("cleo").await;
        let mut made = Vec::new();
        for name in ["Orbit", "Crew"] {
            let response = maya.client.post_json("/api/servers", &json!({ "name": name })).await;
            assert_eq!(response.status, 201, "{}", response.text());
            made.push(response.json::<Value>()["id"].as_str().unwrap().to_string());
        }
        let crew = made.pop().unwrap();
        let orbit = made.pop().unwrap();
        for place in [&orbit, &crew] {
            let invite = call(&maya.client, Method::POST, "/api/admin/invites", place, Some(json!({}))).await;
            assert_eq!(invite.status, 201, "{}", invite.text());
            let code = invite.json::<Value>()["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
            let who: Vec<&Person> = if *place == orbit { vec![&ada, &ben, &cleo] } else { vec![&ada, &ben] };
            for member in who {
                let joined = member.client.post_json(&format!("/api/invites/{code}/join"), &json!({})).await;
                assert_eq!(joined.status, 200, "{}", joined.text());
            }
        }
        grant(&server, &orbit, &cleo, MANAGE_CHANNELS);
        let general = channel_of(&server, &orbit, "general");
        let lounge = add_channel(&server, &orbit, "lounge", 0);
        let quiet = add_channel(&server, &orbit, "quiet", 30);
        let crew_general = channel_of(&server, &crew, "general");
        Scene { server, owner, maya, ada, ben, cleo, orbit, crew, general, lounge, quiet, crew_general }
    }

    fn address(&self) -> std::net::SocketAddr {
        self.server.address()
    }

    // ---- the catalog and the installations

    async fn cockpit(&self, method: Method, path: &str, body: Option<Value>) -> Response {
        let mut request = Request::new(method, path);
        if let Some(body) = body {
            request = request.json(&body);
        }
        self.owner.client.send(request).await
    }

    /// Admits `text` in Cockpit: the bot's id and its token.
    async fn admit(&self, text: &str) -> (String, String) {
        let response = self
            .cockpit(Method::POST, "/api/cockpit/bots", Some(json!({ "manifest": text, "operator": operator() })))
            .await;
        assert_eq!(response.status, 201, "{}", response.text());
        let answer = response.json::<Value>();
        (answer["bot"]["id"].as_str().unwrap().to_string(), answer["token"].as_str().unwrap().to_string())
    }

    /// Admitted, and its worker connected, which pairs it.
    async fn dice(&self, text: &str) -> (String, String, BotClient) {
        let (app, token) = self.admit(text).await;
        let bot = BotClient::connect(self.address(), &token).await;
        (app, token, bot)
    }

    async fn approve(&self, app: &str, text: &str) {
        let response = self
            .cockpit(Method::POST, &format!("/api/cockpit/bots/{app}/revisions"), Some(json!({ "manifest": text })))
            .await;
        assert_eq!(response.status, 200, "{}", response.text());
    }

    /// Installs the bot on `server` for `channels`, as maya, and returns the
    /// installation's id.
    async fn install(&self, server: &str, app: &str, channels: &[&str]) -> String {
        let response = call(
            &self.maya.client,
            Method::POST,
            &format!("/api/admin/bots/{app}/install"),
            server,
            Some(json!({ "channelIds": channels })),
        )
        .await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json::<Value>()["installation"]["id"].as_str().unwrap().to_string()
    }

    async fn accept(&self, server: &str, app: &str, version: &str) {
        let response = call(
            &self.maya.client,
            Method::POST,
            &format!("/api/admin/bots/{app}/accept"),
            server,
            Some(json!({ "version": version })),
        )
        .await;
        assert_eq!(response.status, 200, "{}", response.text());
    }

    async fn uninstall(&self, server: &str, app: &str) {
        let response = call(&self.maya.client, Method::DELETE, &format!("/api/admin/bots/{app}"), server, None).await;
        assert_eq!(response.status, 204, "{}", response.text());
    }

    // ---- what a member does

    async fn commands(&self, who: &Person, server: &str, channel: &str) -> Response {
        call(&who.client, Method::GET, &format!("/api/channels/{channel}/commands"), server, None).await
    }

    /// The commands listed, as `bot/name` strings.
    async fn listed(&self, who: &Person, server: &str, channel: &str) -> Vec<String> {
        let response = self.commands(who, server, channel).await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json::<Value>()["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|command| format!("{}/{}", command["bot"]["slug"].as_str().unwrap(), command["name"].as_str().unwrap()))
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    async fn invoke(
        &self,
        who: &Person,
        server: &str,
        channel: &str,
        installation: &str,
        name: &str,
        args: Value,
        request: &str,
    ) -> Response {
        invoke_with(&who.client, server, channel, installation, name, args, request).await
    }

    /// The simplest invocation: `rzut` with `2d6`.
    async fn roll(&self, who: &Person, server: &str, channel: &str, installation: &str, request: &str) -> Response {
        self.invoke(who, server, channel, installation, "rzut", json!({ "dice": "2d6" }), request).await
    }

    // ---- the database

    fn count(&self, sql: &str) -> i64 {
        self.server.database().query_row(sql, [], |row| row.get(0)).unwrap()
    }

    fn interactions(&self) -> i64 {
        self.count("SELECT COUNT(*) FROM \"BotInteractions\"")
    }

    fn post_time(&self, channel: &str, who: &Person) -> Option<Timestamp> {
        self.server
            .database()
            .query_row(
                "SELECT \"LastPostedAt\" FROM \"ChannelPostTimes\" WHERE \"ChannelId\" = ?1 AND \"UserId\" = ?2",
                params![id(channel), id(&who.id)],
                |row| row.get(0),
            )
            .ok()
    }

    /// A connection of `who` that follows `server`, quiet.
    async fn hub(&self, who: &Person, server: &str) -> HubClient {
        let mut hub = HubClient::connect_to(self.address(), &format!("?serverId={server}"), &cookie(who)).await;
        hub.quiet_for(Duration::from_millis(400)).await;
        hub
    }

    /// A worker that hung up, once the instance has let go of it.
    async fn gone(&self, app: &str, bot: BotClient) {
        bot.hang_up().await;
        for _ in 0..100 {
            let response = self.cockpit(Method::GET, "/api/cockpit/bots", None).await;
            let bots = response.json::<Value>();
            let listed = bots["bots"].as_array().unwrap().iter().find(|bot| bot["id"] == app).cloned();
            if listed.is_some_and(|bot| !bot["online"].as_bool().unwrap()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the instance still has the worker");
    }
}

async fn invoke_with(
    client: &Client,
    server: &str,
    channel: &str,
    installation: &str,
    name: &str,
    args: Value,
    request: &str,
) -> Response {
    call(
        client,
        Method::POST,
        &format!("/api/channels/{channel}/commands"),
        server,
        Some(json!({ "installationId": installation, "name": name, "args": args, "requestId": request })),
    )
    .await
}

fn retry_after(response: &Response) -> u64 {
    response.header("retry-after").expect("Retry-After").parse().expect("whole seconds")
}

fn code(response: &Response) -> String {
    response.json::<Value>()["code"].as_str().unwrap_or("").to_string()
}

// ---------------------------------------------------------------------------
// The acceptance rows

#[tokio::test]
async fn install_dice_on_server_b_as_well_the_same_connection_serves_two_distinct_installation_ids_removing_a_leaves_b_operational() {
    let s = Scene::new().await;
    let (app, _, mut bot) = s.dice(&dice("1.0.0", |_| {})).await;
    let on_a = s.install(&s.orbit, &app, &[&s.general]).await;
    let on_b = s.install(&s.crew, &app, &[&s.crew_general]).await;
    assert_ne!(on_a, on_b);

    assert_eq!(s.roll(&s.ada, &s.orbit, &s.general, &on_a, "a1").await.status, 202);
    assert_eq!(s.roll(&s.ada, &s.crew, &s.crew_general, &on_b, "b1").await.status, 202);

    // One connection got both, each for its own installation and server.
    let frames = invokes(&mut bot, 500).await;
    assert_eq!(frames.len(), 2, "{frames:?}");
    let first = frames.iter().find(|frame| frame["installationId"] == on_a).expect("A's frame");
    let second = frames.iter().find(|frame| frame["installationId"] == on_b).expect("B's frame");
    assert_eq!((first["serverId"].as_str(), first["channelId"].as_str()), (Some(s.orbit.as_str()), Some(s.general.as_str())));
    assert_eq!((second["serverId"].as_str(), second["channelId"].as_str()), (Some(s.crew.as_str()), Some(s.crew_general.as_str())));

    // Removing A takes A's commands and nothing of B's.
    s.uninstall(&s.orbit, &app).await;
    assert_eq!(s.roll(&s.ada, &s.orbit, &s.general, &on_a, "a2").await.status, 404);
    assert!(s.listed(&s.ada, &s.orbit, &s.general).await.is_empty());
    assert_eq!(s.listed(&s.ada, &s.crew, &s.crew_general).await, ["dice/rzut", "dice/status"]);
    let again = s.roll(&s.ada, &s.crew, &s.crew_general, &on_b, "b2").await;
    assert_eq!(again.status, 202, "{}", again.text());
    let frames = invokes(&mut bot, 500).await;
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0]["installationId"], on_b);
}

#[tokio::test]
async fn invoke_twice_in_a_slow_mode_channel_the_second_invocation_is_refused_with_the_wait_as_a_second_message_would_be() {
    let s = Scene::new().await;
    let (app, _, mut bot) = s.dice(&dice("1.0.0", |_| {})).await;
    let installation = s.install(&s.orbit, &app, &[&s.quiet]).await;

    let first = s.roll(&s.ada, &s.orbit, &s.quiet, &installation, "r1").await;
    assert_eq!(first.status, 202, "{}", first.text());
    let second = s.roll(&s.ada, &s.orbit, &s.quiet, &installation, "r2").await;
    assert_eq!(second.status, 429, "{}", second.text());

    // As a message is refused while she waits: the same status, header and
    // words. The invocation's answer adds a code.
    let message = call(&s.ada.client, Method::POST, &format!("/api/channels/{}/messages", s.quiet), &s.orbit, Some(json!({ "content": "hello" }))).await;
    assert_eq!(message.status, 429);
    let (refused, plain) = (second.json::<Value>(), message.json::<Value>());
    assert_eq!(refused["title"], plain["title"]);
    assert_eq!(refused["detail"], plain["detail"]);
    assert_eq!(refused["code"], "slow_mode");
    assert!((1..=30).contains(&retry_after(&second)), "{}", retry_after(&second));
    assert!(retry_after(&second).abs_diff(retry_after(&message)) <= 1);

    // Only the first reached the worker, and only one row was stored.
    assert_eq!(invokes(&mut bot, 500).await.len(), 1);
    assert_eq!(s.interactions(), 1);
}

#[tokio::test]
async fn repeat_an_invocation_with_the_same_request_id_restarting_the_instance_in_between_the_original_status_is_returned_the_worker_sees_one_command_invoke() {
    let folder = TempDir::new();
    let s = Scene::on(Server::start_in(folder.path(), &[]).await).await;
    let (app, token, mut bot) = s.dice(&dice("1.0.0", |_| {})).await;
    // A slow-mode channel, where the first acceptance took the member's time.
    let installation = s.install(&s.orbit, &app, &[&s.quiet]).await;
    let first = s.roll(&s.ada, &s.orbit, &s.quiet, &installation, "r1").await;
    assert_eq!(first.status, 202, "{}", first.text());
    let original = first.json::<Value>();
    assert_eq!(invokes(&mut bot, 500).await.len(), 1);

    let Scene { server, ada, orbit, quiet, .. } = s;
    drop(bot);
    assert!(server.stop().await);
    let second = Server::start_in(folder.path(), &[]).await;
    let client = second.sign_in(&ada).await;

    // The worker is not back yet and the member is in slow mode: the repeat
    // is answered with the original, not with a 503 or a wait.
    let again = invoke_with(&client, &orbit, &quiet, &installation, "rzut", json!({ "dice": "2d6" }), "r1").await;
    assert_eq!(again.status, 202, "{}", again.text());
    assert_eq!(again.json::<Value>(), original);

    // The worker comes back and is sent nothing.
    let mut bot = BotClient::connect(second.address(), &token).await;
    let repeat = invoke_with(&client, &orbit, &quiet, &installation, "rzut", json!({ "dice": "2d6" }), "r1").await;
    assert_eq!(repeat.json::<Value>(), original);
    assert!(invokes(&mut bot, 700).await.is_empty(), "nothing is dispatched for a repeat");
    let stored: i64 = second.database().query_row("SELECT COUNT(*) FROM \"BotInteractions\"", [], |row| row.get(0)).unwrap();
    assert_eq!(stored, 1);
}

#[tokio::test]
async fn approve_an_update_that_adds_an_argument_server_a_which_has_not_accepted_it_keeps_working_with_manifestversion_1_0_0_server_b_accepts_and_gets_1_1_0_both_are_served_over_one_connection() {
    let s = Scene::with(&[MANY]).await;
    let (app, _, mut bot) = s.dice(&dice("1.0.0", |_| {})).await;
    let on_a = s.install(&s.orbit, &app, &[&s.general]).await;
    let on_b = s.install(&s.crew, &app, &[&s.crew_general]).await;
    s.approve(&app, &adding_sides("1.1.0")).await;
    s.accept(&s.crew, &app, "1.1.0").await;

    // A is still on 1.0.0: it works in that shape, and `sides` is nobody's there.
    let a = s.roll(&s.ada, &s.orbit, &s.general, &on_a, "a1").await;
    assert_eq!(a.status, 202, "{}", a.text());
    let refused = s.invoke(&s.ada, &s.orbit, &s.general, &on_a, "rzut", json!({ "dice": "2d6", "sides": 6 }), "a2").await;
    assert_eq!(refused.status, 400);
    assert!(refused.json::<Value>()["errors"]["args.sides"].is_array(), "{}", refused.text());
    let listed = s.commands(&s.ada, &s.orbit, &s.general).await.json::<Value>();
    assert_eq!(listed["commands"][0]["options"].as_array().unwrap().len(), 1);

    // B accepted: 1.1.0, with `sides`.
    let b = s.invoke(&s.ada, &s.crew, &s.crew_general, &on_b, "rzut", json!({ "dice": "2d6", "sides": 6 }), "b1").await;
    assert_eq!(b.status, 202, "{}", b.text());
    let listed = s.commands(&s.ada, &s.crew, &s.crew_general).await.json::<Value>();
    assert_eq!(listed["commands"][0]["options"].as_array().unwrap().len(), 2);

    let frames = invokes(&mut bot, 500).await;
    assert_eq!(frames.len(), 2, "{frames:?}");
    let for_a = frames.iter().find(|frame| frame["installationId"] == on_a).unwrap();
    let for_b = frames.iter().find(|frame| frame["installationId"] == on_b).unwrap();
    assert_eq!(for_a["manifestVersion"], "1.0.0");
    assert_eq!(for_a["args"], json!({ "dice": "2d6" }));
    assert_eq!(for_b["manifestVersion"], "1.1.0");
    assert_eq!(for_b["args"], json!({ "dice": "2d6", "sides": 6 }));
}

#[tokio::test]
async fn stop_the_worker_and_open_the_command_list_for_30_seconds_shortened_the_commands_are_listed_and_an_invocation_answers_503_to_the_caller_alone_after_that_they_are_absent_they_return_when_the_worker_reconnects() {
    // The contract's thirty seconds, as two.
    let s = Scene::with(&[("Testing__BotOfflineGraceMs", "2000")]).await;
    let (app, token, bot) = s.dice(&dice("1.0.0", |_| {})).await;
    let installation = s.install(&s.orbit, &app, &[&s.general]).await;
    assert_eq!(s.listed(&s.ada, &s.orbit, &s.general).await, ["dice/rzut", "dice/status"]);
    let mut others = s.hub(&s.ben, &s.orbit).await;

    s.gone(&app, bot).await;

    // Inside the grace: still listed, and an invocation is refused with a
    // 503 that nobody else hears of.
    assert_eq!(s.listed(&s.ada, &s.orbit, &s.general).await, ["dice/rzut", "dice/status"]);
    let refused = s.roll(&s.ada, &s.orbit, &s.general, &installation, "r1").await;
    assert_eq!(refused.status, 503, "{}", refused.text());
    assert_eq!(code(&refused), "bot_unavailable");
    assert!(others.quiet_for(Duration::from_millis(300)).await.is_empty(), "nobody else is told");
    assert_eq!(s.interactions(), 0);

    // After it: absent, and still 503 for whoever asks anyway.
    tokio::time::sleep(Duration::from_millis(2300)).await;
    assert!(s.listed(&s.ada, &s.orbit, &s.general).await.is_empty());
    assert_eq!(s.roll(&s.ada, &s.orbit, &s.general, &installation, "r2").await.status, 503);

    // The worker returns, and so do the commands.
    let mut bot = BotClient::connect(s.address(), &token).await;
    assert_eq!(s.listed(&s.ada, &s.orbit, &s.general).await, ["dice/rzut", "dice/status"]);
    let accepted = s.roll(&s.ada, &s.orbit, &s.general, &installation, "r3").await;
    assert_eq!(accepted.status, 202, "{}", accepted.text());
    assert_eq!(invokes(&mut bot, 500).await.len(), 1);
}

#[tokio::test]
async fn restart_the_worker_inside_30_seconds_no_client_receives_channelcommandschanged_and_the_commands_are_listed_throughout() {
    let s = Scene::with(&[("Testing__BotOfflineGraceMs", "3000")]).await;
    let (app, token, bot) = s.dice(&dice("1.0.0", |_| {})).await;
    s.install(&s.orbit, &app, &[&s.general]).await;
    let mut hub = s.hub(&s.ada, &s.orbit).await;
    assert!(told(&mut hub, 300).await.is_empty());

    s.gone(&app, bot).await;
    assert_eq!(s.listed(&s.ada, &s.orbit, &s.general).await, ["dice/rzut", "dice/status"]);
    let bot = BotClient::connect(s.address(), &token).await;
    assert_eq!(s.listed(&s.ada, &s.orbit, &s.general).await, ["dice/rzut", "dice/status"]);

    // Past where the grace would have run out, nothing came.
    assert!(told(&mut hub, 3500).await.is_empty());
    assert_eq!(s.listed(&s.ada, &s.orbit, &s.general).await, ["dice/rzut", "dice/status"]);
    drop(bot);
}

#[tokio::test]
async fn exceed_the_invocation_rate_the_caller_gets_a_retry_delay_the_worker_receives_nothing_for_the_refused_invocations() {
    let s = Scene::new().await;
    let (app, _, mut bot) = s.dice(&dice("1.0.0", |_| {})).await;
    let installation = s.install(&s.orbit, &app, &[&s.general]).await;

    for n in 0..5 {
        let accepted = s.roll(&s.ada, &s.orbit, &s.general, &installation, &format!("r{n}")).await;
        assert_eq!(accepted.status, 202, "invocation {n}: {}", accepted.text());
    }
    for n in 5..8 {
        let refused = s.roll(&s.ada, &s.orbit, &s.general, &installation, &format!("r{n}")).await;
        assert_eq!(refused.status, 429, "{}", refused.text());
        assert_eq!(code(&refused), "rate_limited");
        assert!((1..=10).contains(&retry_after(&refused)));
    }
    // The limit is the member's: somebody else is not held by it.
    assert_eq!(s.roll(&s.ben, &s.orbit, &s.general, &installation, "b0").await.status, 202);

    assert_eq!(invokes(&mut bot, 600).await.len(), 6);
    assert_eq!(s.interactions(), 6);
}

#[tokio::test]
async fn hold_64_pending_interactions_on_one_installation_and_invoke_again_429_with_retry_after_the_worker_receives_nothing_for_it() {
    let s = Scene::with(&[MANY]).await;
    let (app, _, mut bot) = s.dice(&dice("1.0.0", |_| {})).await;
    let installation = s.install(&s.orbit, &app, &[&s.general]).await;

    for n in 0..64 {
        let accepted = s.roll(&s.ada, &s.orbit, &s.general, &installation, &format!("r{n}")).await;
        assert_eq!(accepted.status, 202, "invocation {n}: {}", accepted.text());
    }
    // Another member is held by the installation's limit too.
    for (who, request) in [(&s.ada, "over"), (&s.ben, "other")] {
        let refused = s.roll(who, &s.orbit, &s.general, &installation, request).await;
        assert_eq!(refused.status, 429, "{}", refused.text());
        assert_eq!(code(&refused), "pending_limit");
        assert!((1..=15).contains(&retry_after(&refused)), "{}", retry_after(&refused));
    }

    assert_eq!(invokes(&mut bot, 1500).await.len(), 64);
    assert_eq!(s.interactions(), 64);
}

#[tokio::test]
async fn repeat_a_request_id_with_other_arguments_409_the_worker_sees_one_command_invoke() {
    let s = Scene::new().await;
    let (app, _, mut bot) = s.dice(&dice("1.0.0", |_| {})).await;
    let installation = s.install(&s.orbit, &app, &[&s.general]).await;

    let first = s.roll(&s.ada, &s.orbit, &s.general, &installation, "r1").await;
    assert_eq!(first.status, 202, "{}", first.text());
    let original = first.json::<Value>();

    // Other arguments, another command: a conflict that dispatches nothing.
    let other_args = s.invoke(&s.ada, &s.orbit, &s.general, &installation, "rzut", json!({ "dice": "3d6" }), "r1").await;
    assert_eq!(other_args.status, 409, "{}", other_args.text());
    assert_eq!(code(&other_args), "request_reused");
    let other_command = s.invoke(&s.ada, &s.orbit, &s.general, &installation, "status", json!({}), "r1").await;
    assert_eq!(other_command.status, 409);

    // The same arguments, written another way, are the same.
    let again = s.invoke(&s.ada, &s.orbit, &s.general, &installation, "rzut", json!({ "dice": "  2d6\t" }), "r1").await;
    assert_eq!(again.status, 202, "{}", again.text());
    assert_eq!(again.json::<Value>(), original);
    // The id is the member's own: ben's use of it is a new invocation.
    assert_eq!(s.roll(&s.ben, &s.orbit, &s.general, &installation, "r1").await.status, 202);

    let frames = invokes(&mut bot, 600).await;
    assert_eq!(frames.len(), 2, "{frames:?}");
    assert_eq!(frames[0]["interactionId"], original["interactionId"]);
    assert_eq!(s.interactions(), 2);
}

#[tokio::test]
async fn read_actorid_for_one_member_on_servers_a_and_b_and_again_after_reinstalling_on_a_three_different_values_none_of_them_the_account_id() {
    let s = Scene::with(&[MANY]).await;
    let (app, _, mut bot) = s.dice(&dice("1.0.0", |_| {})).await;
    let on_a = s.install(&s.orbit, &app, &[&s.general]).await;
    let on_b = s.install(&s.crew, &app, &[&s.crew_general]).await;
    assert_eq!(s.roll(&s.ada, &s.orbit, &s.general, &on_a, "a1").await.status, 202);
    assert_eq!(s.roll(&s.ada, &s.orbit, &s.general, &on_a, "a2").await.status, 202);
    assert_eq!(s.roll(&s.ada, &s.crew, &s.crew_general, &on_b, "b1").await.status, 202);
    assert_eq!(s.roll(&s.ben, &s.orbit, &s.general, &on_a, "n1").await.status, 202);

    s.uninstall(&s.orbit, &app).await;
    let again = s.install(&s.orbit, &app, &[&s.general]).await;
    assert_ne!(again, on_a, "a reinstall is a new installation");
    assert_eq!(s.roll(&s.ada, &s.orbit, &s.general, &again, "a3").await.status, 202);

    let frames = invokes(&mut bot, 700).await;
    assert_eq!(frames.len(), 5, "{frames:?}");
    let actor = |installation: &str, nth: usize| -> String {
        frames
            .iter()
            .filter(|frame| frame["installationId"] == installation)
            .nth(nth)
            .and_then(|frame| frame["actorId"].as_str())
            .unwrap_or_else(|| panic!("no frame {nth} for {installation}"))
            .to_string()
    };
    let (ada_a, ada_b, ada_again) = (actor(&on_a, 0), actor(&on_b, 0), actor(&again, 0));
    // Stable within an installation, and not across them.
    assert_eq!(ada_a, actor(&on_a, 1));
    assert_ne!(ada_a, actor(&on_a, 2), "ben is another member");
    assert!(ada_a != ada_b && ada_a != ada_again && ada_b != ada_again, "{ada_a} {ada_b} {ada_again}");
    for value in [&ada_a, &ada_b, &ada_again] {
        assert_eq!(value.len(), 22, "128 bits in base64url without padding: {value}");
        assert!(value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        assert!(!value.contains(&s.ada.id) && !value.contains(&s.ada.id.replace('-', "")));
    }
}

#[tokio::test]
async fn approve_an_update_that_removes_an_option_with_server_a_not_accepting_a_still_sends_the_option_under_manifestversion_1_0_0() {
    let s = Scene::new().await;
    let with_style = dice("1.0.0", |value| with_option(value, "style", "string", false));
    let (app, _, mut bot) = s.dice(&with_style).await;
    let installation = s.install(&s.orbit, &app, &[&s.general]).await;
    s.approve(&app, &dice("1.1.0", |_| {})).await;

    let listed = s.commands(&s.ada, &s.orbit, &s.general).await.json::<Value>();
    let options: Vec<&str> = listed["commands"][0]["options"].as_array().unwrap().iter().map(|o| o["name"].as_str().unwrap()).collect();
    assert_eq!(options, ["dice", "style"], "the pinned revision's shape");
    let accepted = s.invoke(&s.ada, &s.orbit, &s.general, &installation, "rzut", json!({ "dice": "2d6", "style": "loud" }), "r1").await;
    assert_eq!(accepted.status, 202, "{}", accepted.text());

    let frames = invokes(&mut bot, 500).await;
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0]["manifestVersion"], "1.0.0");
    assert_eq!(frames[0]["args"], json!({ "dice": "2d6", "style": "loud" }));
}

#[tokio::test]
async fn transfer_server_a_then_delete_it_the_new_owner_manages_the_installation_deleting_the_server_removes_its_installation_channel_grants_and_interactions_the_worker_receives_nothing_from_it() {
    let s = Scene::new().await;
    let (app, _, mut bot) = s.dice(&dice("1.0.0", |_| {})).await;
    let on_a = s.install(&s.orbit, &app, &[&s.general, &s.lounge]).await;
    let on_b = s.install(&s.crew, &app, &[&s.crew_general]).await;
    assert_eq!(s.roll(&s.ada, &s.orbit, &s.general, &on_a, "a1").await.status, 202);
    assert_eq!(s.roll(&s.ada, &s.crew, &s.crew_general, &on_b, "b1").await.status, 202);
    assert_eq!(invokes(&mut bot, 500).await.len(), 2);

    let handed = call(&s.maya.client, Method::POST, "/api/admin/server/transfer", &s.orbit, Some(json!({ "userId": s.ada.id }))).await;
    assert_eq!(handed.status, 204, "{}", handed.text());
    // The new owner manages it: she sees it, and changes its channels.
    let entry = call(&s.ada.client, Method::GET, "/api/admin/bots", &s.orbit, None).await;
    assert_eq!(entry.status, 200, "{}", entry.text());
    assert_eq!(entry.json::<Value>()["bots"][0]["installation"]["id"], on_a);
    let channels = call(&s.ada.client, Method::PUT, &format!("/api/admin/bots/{app}/channels"), &s.orbit, Some(json!({ "channelIds": [s.general] }))).await;
    assert_eq!(channels.status, 200, "{}", channels.text());
    // And what the instance dispatches goes on.
    assert_eq!(s.roll(&s.ben, &s.orbit, &s.general, &on_a, "n1").await.status, 202);
    assert_eq!(invokes(&mut bot, 500).await.len(), 1);

    let gone = call(&s.ada.client, Method::DELETE, "/api/admin/server", &s.orbit, None).await;
    assert_eq!(gone.status, 204, "{}", gone.text());

    assert_eq!(s.count(&format!("SELECT COUNT(*) FROM \"BotInstallations\" WHERE \"ServerId\" = '{}'", s.orbit.to_uppercase())), 0);
    assert_eq!(s.count(&format!("SELECT COUNT(*) FROM \"BotInstallationChannels\" WHERE \"InstallationId\" = '{}'", on_a.to_uppercase())), 0);
    assert_eq!(s.count(&format!("SELECT COUNT(*) FROM \"BotInteractions\" WHERE \"ServerId\" = '{}'", s.orbit.to_uppercase())), 0);
    // B's installation and interaction stay, and still work.
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotInstallations\""), 1);
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotInteractions\""), 1);
    assert!(invokes(&mut bot, 500).await.is_empty(), "nothing came from the deleted server");
    assert_eq!(s.roll(&s.ada, &s.crew, &s.crew_general, &on_b, "b2").await.status, 202);
    assert_eq!(invokes(&mut bot, 500).await.len(), 1);
}

// ---------------------------------------------------------------------------
// What is listed and dispatched

#[tokio::test]
async fn the_worker_receives_exactly_the_fields_of_section_5_and_no_others() {
    let s = Scene::new().await;
    let (app, _, mut bot) = s.dice(&dice("1.0.0", |value| with_option(value, "note", "string", false))).await;
    let installation = s.install(&s.orbit, &app, &[&s.general]).await;

    let accepted = s.invoke(&s.ada, &s.orbit, &s.general, &installation, "rzut", json!({ "dice": " 2d6 ", "note": "  " }), "r1").await;
    assert_eq!(accepted.status, 202, "{}", accepted.text());
    let body = accepted.json::<Value>();

    let frame = bot.frame_of("command.invoke").await;
    let mut keys: Vec<&str> = frame.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["actorId", "args", "channelId", "expiresAt", "installationId", "interactionId", "manifestVersion", "name", "serverId", "ttlMs", "type"]
    );
    assert_eq!(frame["interactionId"], body["interactionId"]);
    assert_eq!(frame["expiresAt"], body["expiresAt"]);
    assert_eq!(frame["installationId"], installation);
    assert_eq!(frame["serverId"], s.orbit);
    assert_eq!(frame["channelId"], s.general);
    assert_eq!(frame["manifestVersion"], "1.0.0");
    assert_eq!(frame["name"], "rzut");
    assert_eq!(frame["args"], json!({ "dice": "2d6" }), "trimmed, and the empty optional value absent");
    let ttl = frame["ttlMs"].as_u64().unwrap();
    assert!((12_000..=15_000).contains(&ttl), "{ttl}");
}

#[tokio::test]
async fn the_202_body_and_the_stored_row() {
    let s = Scene::new().await;
    let (app, _, _bot) = s.dice(&dice("1.0.0", |_| {})).await;
    let installation = s.install(&s.orbit, &app, &[&s.general]).await;

    // Ada has posted in the channel: that time is what an invocation replaces.
    let message = call(&s.ada.client, Method::POST, &format!("/api/channels/{}/messages", s.general), &s.orbit, Some(json!({ "content": "hello" }))).await;
    assert_eq!(message.status, 201, "{}", message.text());
    let posted = s.post_time(&s.general, &s.ada).expect("a post time");
    let before: i64 = s.count("SELECT COALESCE(MAX(Seq), 0) FROM RealtimeChanges");
    let started = Timestamp::now();

    let accepted = s.roll(&s.ada, &s.orbit, &s.general, &installation, "r1").await;
    assert_eq!(accepted.status, 202, "{}", accepted.text());
    let body = accepted.json::<Value>();
    assert_eq!(body["state"], "pending");
    assert_eq!(body["messageId"], Value::Null);
    let keys: Vec<&str> = body.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys.len(), 4, "{body}");
    let expires = Timestamp::parse(body["expiresAt"].as_str().unwrap()).expect("a time");
    let lifetime = started.until(expires);
    assert!(lifetime > Duration::from_secs(14) && lifetime <= Duration::from_secs(16), "{lifetime:?}");

    let after: i64 = s.count("SELECT COALESCE(MAX(Seq), 0) FROM RealtimeChanges");
    #[allow(clippy::type_complexity)]
    let row: (String, i64, i64, Timestamp, Timestamp, Option<Timestamp>, Option<Timestamp>, String, String, String) = s
        .server
        .database()
        .query_row(
            "SELECT \"Id\", \"State\", \"JournalSeq\", \"ExpiresAt\", \"CreatedAt\", \"WrotePostTime\", \"ReplacedPostTime\", \"InvokerId\", \"Command\", \"RequestId\"
             FROM \"BotInteractions\"",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?, row.get(7)?, row.get(8)?, row.get(9)?)),
        )
        .unwrap();
    assert_eq!(row.0.to_lowercase(), body["interactionId"].as_str().unwrap());
    assert_eq!(row.1, 0, "pending");
    assert!(before <= row.2 && row.2 <= after, "journal {before} <= {} <= {after}", row.2);
    assert_eq!(row.3, expires);
    assert_eq!(row.3, row.4.plus(Duration::from_secs(15)), "expires 15 seconds after acceptance");
    assert_eq!(row.5, Some(row.4), "it wrote the acceptance's time as the post time");
    assert_eq!(row.6, Some(posted), "and kept the one it replaced");
    assert_eq!((row.7, row.8, row.9), (s.ada.id.to_uppercase(), "rzut".to_string(), "r1".to_string()));
    assert_eq!(s.post_time(&s.general, &s.ada), row.5, "the channel's post time is the one written");

    // A member with no earlier post time replaces nothing.
    let fresh = s.roll(&s.ben, &s.orbit, &s.general, &installation, "r1").await;
    assert_eq!(fresh.status, 202);
    let replaced: Option<Timestamp> = s
        .server
        .database()
        .query_row("SELECT \"ReplacedPostTime\" FROM \"BotInteractions\" WHERE \"InvokerId\" = ?1", [id(&s.ben.id)], |row| row.get(0))
        .unwrap();
    assert_eq!(replaced, None);
    assert!(s.post_time(&s.general, &s.ben).is_some());
}

#[tokio::test]
async fn a_command_in_an_unselected_channel_by_a_member_without_sendmessages_or_viewchannel_by_a_disabled_account_and_by_an_account_held_for_security_recovery_is_neither_listed_nor_dispatched() {
    let s = Scene::new().await;
    let (app, _, mut bot) = s.dice(&dice("1.0.0", |_| {})).await;
    let installation = s.install(&s.orbit, &app, &[&s.general, &s.quiet]).await;
    assert_eq!(s.listed(&s.ada, &s.orbit, &s.general).await, ["dice/rzut", "dice/status"]);

    // A channel the installation was not given.
    assert!(s.listed(&s.ada, &s.orbit, &s.lounge).await.is_empty());
    assert_eq!(s.roll(&s.ada, &s.orbit, &s.lounge, &installation, "r1").await.status, 404);
    // An id of no installation, and a command it has not got.
    assert_eq!(s.roll(&s.ada, &s.orbit, &s.general, &Id::random().to_string(), "r1").await.status, 404);
    assert_eq!(s.invoke(&s.ada, &s.orbit, &s.general, &installation, "missing", json!({}), "r1").await.status, 404);
    // A channel of another server, named with this one's.
    assert_eq!(s.commands(&s.ada, &s.orbit, &s.crew_general).await.status, 404);

    // No `sendMessages` there: nothing is offered, and nothing is accepted.
    override_for(&s.server, &s.orbit, &s.general, &s.ben, 0, SEND_MESSAGES);
    assert!(s.listed(&s.ben, &s.orbit, &s.general).await.is_empty());
    assert_eq!(s.roll(&s.ben, &s.orbit, &s.general, &installation, "r1").await.status, 404);
    // No `viewChannel` in a channel the installation has: the channel is not
    // there, to the list and to an invocation.
    assert_eq!(s.listed(&s.ada, &s.orbit, &s.quiet).await, ["dice/rzut", "dice/status"]);
    override_for(&s.server, &s.orbit, &s.quiet, &s.ada, 0, VIEW_CHANNEL);
    assert_eq!(s.commands(&s.ada, &s.orbit, &s.quiet).await.status, 404);
    assert_eq!(s.roll(&s.ada, &s.orbit, &s.quiet, &installation, "r1").await.status, 404);

    // A disabled account, and one held for security recovery.
    let hold = |column: &str, who: &Person| {
        s.server
            .database()
            .execute(&format!("UPDATE \"Users\" SET \"{column}\" = 1 WHERE \"Id\" = ?1"), [id(&who.id)])
            .unwrap();
    };
    hold("SecurityRecoveryRequired", &s.cleo);
    assert!(s.listed(&s.cleo, &s.orbit, &s.general).await.is_empty(), "held for security recovery");
    assert_eq!(s.roll(&s.cleo, &s.orbit, &s.general, &installation, "r1").await.status, 404);
    hold("IsDisabled", &s.maya);
    for response in [s.commands(&s.maya, &s.orbit, &s.general).await, s.roll(&s.maya, &s.orbit, &s.general, &installation, "r1").await] {
        assert!(!response.status.is_success(), "a disabled account: {}", response.status);
    }

    assert!(invokes(&mut bot, 500).await.is_empty());
    assert_eq!(s.interactions(), 0);
}

#[tokio::test]
async fn an_installation_waiting_for_an_operator_or_past_its_limit_lists_nothing_and_dispatches_nothing() {
    let s = Scene::new().await;
    let (app, _, mut bot) = s.dice(&dice("1.0.0", |_| {})).await;
    let installation = s.install(&s.orbit, &app, &[&s.general]).await;
    assert_eq!(s.roll(&s.ada, &s.orbit, &s.general, &installation, "r0").await.status, 202);

    // Past its limit: an update the owner has not accepted, approved 31 days ago.
    s.approve(&app, &adding_sides("1.1.0")).await;
    assert_eq!(s.listed(&s.ada, &s.orbit, &s.general).await, ["dice/rzut", "dice/status"], "inside the limit");
    s.server
        .database()
        .execute(
            "UPDATE \"BotRevisions\" SET \"ApprovedAt\" = ?2 WHERE \"AppId\" = ?1 AND \"Version\" = '1.1.0'",
            params![id(&app), Timestamp::now().minus(Duration::from_secs(31 * DAY))],
        )
        .unwrap();
    assert!(s.listed(&s.ada, &s.orbit, &s.general).await.is_empty());
    assert_eq!(s.roll(&s.ada, &s.orbit, &s.general, &installation, "r1").await.status, 404);
    // Accepting brings the commands back.
    s.accept(&s.orbit, &app, "1.1.0").await;
    assert_eq!(s.listed(&s.ada, &s.orbit, &s.general).await, ["dice/rzut", "dice/status"]);
    assert_eq!(s.roll(&s.ada, &s.orbit, &s.general, &installation, "r2").await.status, 202);
    assert_eq!(invokes(&mut bot, 500).await.len(), 2, "the two before");

    // Waiting for an operator: the recorded operator was edited.
    let edited = s
        .cockpit(
            Method::PATCH,
            &format!("/api/cockpit/bots/{app}"),
            Some(json!({ "operator": { "name": "Dice Inc", "url": "https://dice.example/inc" } })),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.text());
    assert!(s.listed(&s.ada, &s.orbit, &s.general).await.is_empty());
    assert_eq!(s.roll(&s.ada, &s.orbit, &s.general, &installation, "r3").await.status, 404);
    // The edit rotated the credential, which closed the worker's connection.
    assert_eq!(bot.close().await.0, 4401);
    assert_eq!(s.interactions(), 2, "nothing was accepted after the first two");
}

#[tokio::test]
async fn a_command_the_current_revision_removed_is_not_listed_and_not_callable_on_a_pinned_installation() {
    let s = Scene::new().await;
    let (app, _, mut bot) = s.dice(&dice("1.0.0", |_| {})).await;
    let installation = s.install(&s.orbit, &app, &[&s.general]).await;
    // `status` goes, and `sides` is added: the installation stays on 1.0.0,
    // whose `status` the current revision no longer names.
    let update = dice("1.1.0", |value| {
        with_option(value, "sides", "integer", false);
        value["commands"].as_array_mut().unwrap().pop();
    });
    s.approve(&app, &update).await;

    assert_eq!(s.listed(&s.ada, &s.orbit, &s.general).await, ["dice/rzut"]);
    assert_eq!(s.invoke(&s.ada, &s.orbit, &s.general, &installation, "status", json!({}), "r1").await.status, 404);
    assert_eq!(s.roll(&s.ada, &s.orbit, &s.general, &installation, "r2").await.status, 202);
    let frames = invokes(&mut bot, 500).await;
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0]["manifestVersion"], "1.0.0");
}

#[tokio::test]
async fn each_argument_refusal_names_its_option_and_an_empty_string_is_refused_for_a_required_option_and_absent_for_an_optional_one() {
    let s = Scene::with(&[MANY]).await;
    let text = dice("1.0.0", |value| {
        with_option(value, "sides", "integer", false);
        with_option(value, "loud", "boolean", false);
        with_option(value, "note", "string", false);
    });
    let (app, _, mut bot) = s.dice(&text).await;
    let installation = s.install(&s.orbit, &app, &[&s.general]).await;

    let long = "x".repeat(513);
    let cases: Vec<(Value, &str)> = vec![
        (json!({}), "args.dice"),
        (json!({ "dice": "" }), "args.dice"),
        (json!({ "dice": " \t\n " }), "args.dice"),
        (json!({ "dice": 6 }), "args.dice"),
        (json!({ "dice": long }), "args.dice"),
        (json!({ "dice": "a\u{7}b" }), "args.dice"),
        (json!({ "dice": "2d6", "extra": 1 }), "args.extra"),
        (json!({ "dice": "2d6", "sides": "6" }), "args.sides"),
        (json!({ "dice": "2d6", "sides": 2.5 }), "args.sides"),
        (json!({ "dice": "2d6", "sides": 9_007_199_254_740_992_i64 }), "args.sides"),
        (json!({ "dice": "2d6", "loud": "yes" }), "args.loud"),
        (json!({ "dice": "2d6", "note": false }), "args.note"),
    ];
    for (n, (args, option)) in cases.into_iter().enumerate() {
        let refused = s.invoke(&s.ada, &s.orbit, &s.general, &installation, "rzut", args.clone(), &format!("bad{n}")).await;
        assert_eq!(refused.status, 400, "{args}: {}", refused.text());
        let errors = refused.json::<Value>()["errors"].clone();
        assert!(errors[option].is_array(), "{args} should name {option}: {errors}");
    }
    // A body whose arguments are not an object.
    let shapeless = call(
        &s.ada.client,
        Method::POST,
        &format!("/api/channels/{}/commands", s.general),
        &s.orbit,
        Some(json!({ "installationId": installation, "name": "rzut", "args": "2d6", "requestId": "shape" })),
    )
    .await;
    assert_eq!(shapeless.status, 400);
    assert!(shapeless.json::<Value>()["errors"]["args"].is_array());
    // And a request id that is none.
    let long_id = "x".repeat(65);
    for request in ["", "has space", long_id.as_str()] {
        let refused = s.roll(&s.ada, &s.orbit, &s.general, &installation, request).await;
        assert_eq!(refused.status, 400, "{request:?}");
        assert!(refused.json::<Value>()["errors"]["requestId"].is_array());
    }
    assert_eq!(s.interactions(), 0, "a refusal stores nothing");
    assert!(invokes(&mut bot, 300).await.is_empty());
    assert!(s.post_time(&s.general, &s.ada).is_none(), "and takes no slow-mode time");

    // An empty optional string is absent; the edges are accepted.
    let accepted = s
        .invoke(
            &s.ada,
            &s.orbit,
            &s.general,
            &installation,
            "rzut",
            json!({ "dice": "x".repeat(512), "sides": -9_007_199_254_740_991_i64, "loud": false, "note": "   " }),
            "good",
        )
        .await;
    assert_eq!(accepted.status, 202, "{}", accepted.text());
    let frame = bot.frame_of("command.invoke").await;
    assert_eq!(frame["args"], json!({ "dice": "x".repeat(512), "sides": -9_007_199_254_740_991_i64, "loud": false }));
}

#[tokio::test]
async fn the_256_per_application_limit_answers_bot_saturated() {
    // The contract's 256, as three: two on A and one on B fill it.
    let s = Scene::with(&[MANY, ("Testing__BotPendingPerApplication", "3")]).await;
    let (app, _, mut bot) = s.dice(&dice("1.0.0", |_| {})).await;
    let on_a = s.install(&s.orbit, &app, &[&s.general]).await;
    let on_b = s.install(&s.crew, &app, &[&s.crew_general]).await;

    assert_eq!(s.roll(&s.ada, &s.orbit, &s.general, &on_a, "r1").await.status, 202);
    assert_eq!(s.roll(&s.ben, &s.orbit, &s.general, &on_a, "r2").await.status, 202);
    assert_eq!(s.roll(&s.ada, &s.crew, &s.crew_general, &on_b, "r3").await.status, 202);
    for (who, server, channel, installation) in [(&s.ada, &s.orbit, &s.general, &on_a), (&s.ben, &s.crew, &s.crew_general, &on_b)] {
        let refused = s.roll(who, server, channel, installation, "r4").await;
        assert_eq!(refused.status, 429, "{}", refused.text());
        assert_eq!(code(&refused), "bot_saturated");
        assert!((1..=15).contains(&retry_after(&refused)));
    }
    assert_eq!(invokes(&mut bot, 600).await.len(), 3);
    assert_eq!(s.interactions(), 3);
}

#[tokio::test]
async fn a_managechannels_holder_is_not_held_by_slow_mode() {
    let s = Scene::new().await;
    let (app, _, mut bot) = s.dice(&dice("1.0.0", |_| {})).await;
    let installation = s.install(&s.orbit, &app, &[&s.quiet]).await;

    for who in [&s.cleo, &s.maya] {
        for n in 0..2 {
            let accepted = s.roll(who, &s.orbit, &s.quiet, &installation, &format!("r{n}")).await;
            assert_eq!(accepted.status, 202, "{}: {}", who.username, accepted.text());
        }
    }
    assert_eq!(invokes(&mut bot, 600).await.len(), 4);
}

#[tokio::test]
async fn a_503_takes_no_slow_mode_time_and_stores_no_row() {
    let s = Scene::with(&[("Testing__BotOfflineGraceMs", "60000")]).await;
    let (app, token, bot) = s.dice(&dice("1.0.0", |_| {})).await;
    let installation = s.install(&s.orbit, &app, &[&s.quiet]).await;
    s.gone(&app, bot).await;

    let refused = s.roll(&s.ada, &s.orbit, &s.quiet, &installation, "r1").await;
    assert_eq!(refused.status, 503, "{}", refused.text());
    assert_eq!(code(&refused), "bot_unavailable");
    assert_eq!(s.interactions(), 0);
    assert!(s.post_time(&s.quiet, &s.ada).is_none());

    // Back, she is not made to wait for an invocation that was never taken.
    let mut bot = BotClient::connect(s.address(), &token).await;
    let accepted = s.roll(&s.ada, &s.orbit, &s.quiet, &installation, "r2").await;
    assert_eq!(accepted.status, 202, "{}", accepted.text());
    assert_eq!(invokes(&mut bot, 500).await.len(), 1);
}
