//! What a bot posts on its own (`sdk/BOT-CONTRACT.md`, section 5, *Messages of
//! its own*): the frame `message.send` and its answers, `destinations.changed`,
//! and what the two owners decide: the permission `messages.send`, which the
//! instance's owner approves with the manifest and the server's owner accepts,
//! and the channels the server's owner chooses for it.

use std::time::Duration;

use http::Method;
use rusqlite::params;
use serde_json::{Value, json};
use stellarr_api::values::{Id, Timestamp};

use crate::support::{BotClient, Client, HubClient, Person, Request, Response, Server, TempDir};

const COOKIE: &str = "stellarr-dev-session";
const SERVER_HEADER: &str = "X-Stellarr-Server";
const OPERATOR_URL: &str = "https://reporter.example";
const DAY: u64 = 86_400;
/// How long a test listens before it says that nothing came.
const QUIET: Duration = Duration::from_millis(400);

/// A bot that only posts, and so declares no command.
fn reporter(version: &str) -> String {
    manifest("reporter", version, &["messages.send"])
}

/// A bot with the permissions given, and the command `status` when it may
/// answer one.
fn manifest(slug: &str, version: &str, permissions: &[&str]) -> String {
    let commands = if permissions.contains(&"commands.respond") {
        json!([{ "name": "status", "description": "Say how the builds are.", "options": [] }])
    } else {
        json!([])
    };
    json!({
        "protocol": 1, "id": slug, "version": version, "name": "Reporter",
        "description": "Posts what happened in a repository.",
        "author": { "name": "Example Club", "url": OPERATOR_URL },
        "permissions": permissions, "commands": commands
    })
    .to_string()
}

const BOTH: [&str; 2] = ["commands.respond", "messages.send"];

fn id(text: &str) -> Id {
    Id::parse(text).unwrap_or_else(|| panic!("not an id: {text}"))
}

async fn call(client: &Client, method: Method, path: &str, server: &str, body: Option<Value>) -> Response {
    let mut request = Request::new(method, path).header(SERVER_HEADER, server);
    if let Some(body) = body {
        request = request.json(&body);
    }
    client.send(request).await
}

/// An instance with its owner, and `maya`, who owns Orbit, with `ada` as a
/// member of it.
struct Scene {
    server: Server,
    owner: Person,
    maya: Person,
    ada: Person,
    orbit: String,
    news: String,
    lounge: String,
    voice: String,
}

/// A bot admitted, with its worker connected and installed on Orbit.
struct Posting {
    app: String,
    token: String,
    installation: String,
    bot: BotClient,
}

fn add_channel(server: &Server, server_id: &str, name: &str, kind: i64, slow_mode: i64) -> String {
    let made = Id::random();
    server
        .database()
        .execute(
            "INSERT INTO \"Channels\" (\"Id\", \"ServerId\", \"Name\", \"Kind\", \"Position\", \"Topic\", \"SlowModeSeconds\", \"HideAfterInactivityHours\", \"UserLimit\", \"SectionId\")
             VALUES (?1, ?2, ?3, ?4, 40, '', ?5, 0, 0, NULL)",
            params![made, id(server_id), name, kind, slow_mode],
        )
        .unwrap();
    made.to_string()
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
        let made = maya.client.post_json("/api/servers", &json!({ "name": "Orbit" })).await;
        assert_eq!(made.status, 201, "{}", made.text());
        let orbit = made.json::<Value>()["id"].as_str().unwrap().to_string();
        let invite = call(&maya.client, Method::POST, "/api/admin/invites", &orbit, Some(json!({}))).await;
        assert_eq!(invite.status, 201, "{}", invite.text());
        let code = invite.json::<Value>()["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
        let joined = ada.client.post_json(&format!("/api/invites/{code}/join"), &json!({})).await;
        assert_eq!(joined.status, 200, "{}", joined.text());
        // Slow mode is a member's: a bot's message neither waits for it nor starts it.
        let news = add_channel(&server, &orbit, "news", 0, 30);
        let lounge = add_channel(&server, &orbit, "lounge", 0, 0);
        let voice = add_channel(&server, &orbit, "hangar", 1, 0);
        Scene { server, owner, maya, ada, orbit, news, lounge, voice }
    }

    async fn cockpit(&self, method: Method, path: &str, body: Option<Value>) -> Response {
        let mut request = Request::new(method, path);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = self.owner.client.send(request).await;
        assert!(response.status.is_success(), "{path}: {}", response.text());
        response
    }

    /// Admits `text` in Cockpit and connects its worker, which pairs it.
    async fn admit(&self, text: &str) -> (String, String, BotClient) {
        let body = json!({ "manifest": text, "operator": { "name": "Example Club", "url": OPERATOR_URL } });
        let answer = self.cockpit(Method::POST, "/api/cockpit/bots", Some(body)).await.json::<Value>();
        let (app, token) = (answer["bot"]["id"].as_str().unwrap().to_string(), answer["token"].as_str().unwrap().to_string());
        let bot = BotClient::connect(self.server.address(), &token).await;
        (app, token, bot)
    }

    async fn approve(&self, app: &str, text: &str) {
        self.cockpit(Method::POST, &format!("/api/cockpit/bots/{app}/revisions"), Some(json!({ "manifest": text }))).await;
    }

    async fn install(&self, app: &str, body: Value) -> Response {
        call(&self.maya.client, Method::POST, &format!("/api/admin/bots/{app}/install"), &self.orbit, Some(body)).await
    }

    async fn channels(&self, app: &str, body: Value) -> Response {
        call(&self.maya.client, Method::PUT, &format!("/api/admin/bots/{app}/channels"), &self.orbit, Some(body)).await
    }

    async fn accept(&self, app: &str, body: Value) -> Value {
        let response = call(&self.maya.client, Method::POST, &format!("/api/admin/bots/{app}/accept"), &self.orbit, Some(body)).await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json()
    }

    /// The reporter, which may post in `news`, once its worker knows.
    async fn posting(&self) -> Posting {
        self.posting_as(&reporter("1.0.0"), json!({ "messageChannelIds": [self.news] })).await
    }

    async fn posting_as(&self, text: &str, body: Value) -> Posting {
        let (app, token, mut bot) = self.admit(text).await;
        let installed = self.install(&app, body).await;
        assert_eq!(installed.status, 200, "{}", installed.text());
        let installation = installed.json::<Value>()["installation"]["id"].as_str().unwrap().to_string();
        let told = bot.frame_of("destinations.changed").await;
        assert_eq!(told, destinations(&[(&installation, &[&self.news])]));
        // The revision came into use, which a worker is told as before.
        assert_eq!(bot.frame_of("revisions.changed").await["pinned"], json!(["1.0.0"]));
        Posting { app, token, installation, bot }
    }

    async fn history(&self, channel: &str) -> Vec<Value> {
        let response = call(&self.ada.client, Method::GET, &format!("/api/channels/{channel}/messages"), &self.orbit, None).await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json::<Value>()["messages"].as_array().unwrap().clone()
    }

    fn total(&self, sql: &str) -> i64 {
        self.server.database().query_row(sql, [], |row| row.get(0)).unwrap()
    }

    fn posted(&self) -> i64 {
        self.total("SELECT COUNT(*) FROM \"Messages\" WHERE \"IntegrationKind\" = 2")
    }

    /// The bot lines of Orbit's audit: the action and the changes.
    fn audit(&self) -> Vec<(String, Value)> {
        self.server
            .database()
            .prepare("SELECT \"Action\", \"ChangesJson\" FROM \"ServerAuditEntries\" WHERE \"ServerId\" = ?1 AND \"Action\" LIKE 'bot.%' ORDER BY \"CreatedAt\", rowid")
            .unwrap()
            .query_map([id(&self.orbit)], |row| Ok((row.get(0)?, row.get::<_, Option<String>>(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .map(|(action, changes)| (action, changes.map_or(Value::Null, |text| serde_json::from_str(&text).unwrap())))
            .collect()
    }

    async fn hub(&self, who: &Person) -> HubClient {
        let cookie = format!("{COOKIE}={}", who.client.cookie(COOKIE).expect("signed in"));
        let mut hub = HubClient::connect_to(self.server.address(), &format!("?serverId={}", self.orbit), &cookie).await;
        hub.quiet_for(QUIET).await;
        hub
    }
}

/// The one frame that says all of `list`.
fn destinations(list: &[(&str, &[&str])]) -> Value {
    let entries: Vec<Value> = list
        .iter()
        .map(|(installation, channels)| json!({ "installationId": installation, "channelIds": channels }))
        .collect();
    json!({ "type": "destinations.changed", "installations": entries, "more": false })
}

fn message(installation: &str, channel: &str, key: &str, text: &str) -> Value {
    json!({ "type": "message.send", "installationId": installation, "channelId": channel, "key": key, "text": text })
}

/// Sends the frame and answers the instance's next frame about a message.
/// Whatever else comes first is kept.
async fn say(bot: &mut BotClient, frame: &Value) -> Value {
    bot.send(frame).await;
    let answers = |frame: &Value| frame["type"].as_str().is_some_and(|kind| kind.starts_with("message."));
    bot.frame_where(answers).await
}

impl Posting {
    async fn send(&mut self, channel: &str, key: &str, text: &str) -> Value {
        let frame = message(&self.installation, channel, key, text);
        say(&mut self.bot, &frame).await
    }

    /// Sends what is expected to be refused, and answers the code.
    async fn refused(&mut self, channel: &str, key: &str) -> String {
        error_of(&self.send(channel, key, "refused").await)
    }
}

fn error_of(answer: &Value) -> String {
    assert_eq!(answer["type"], "message.error", "{answer}");
    assert!(answer.get("messageId").is_none(), "{answer}");
    answer["code"].as_str().unwrap().to_string()
}

fn message_of(answer: &Value) -> String {
    assert_eq!(answer["type"], "message.result", "{answer}");
    answer["messageId"].as_str().unwrap_or_else(|| panic!("no messageId: {answer}")).to_string()
}

#[tokio::test]
async fn a_bot_posts_where_the_owner_let_it_and_the_message_is_marked_as_a_bot_s_calls_on_nobody_and_has_no_preview() {
    let s = Scene::with(&[("Testing__Workers", "link-previews")]).await;
    let mut p = s.posting().await;
    let mut hub = s.hub(&s.ada).await;
    let text = "**build 12** passed, @ada @everyone https://example.com/builds/12";

    let answer = p.send(&s.news, "build-12", &format!("  {text}\n")).await;

    let stored = message_of(&answer);
    assert_eq!(
        answer,
        json!({ "type": "message.result", "installationId": p.installation, "channelId": s.news, "key": "build-12", "messageId": stored })
    );
    let history = s.history(&s.news).await;
    assert_eq!(history.len(), 1, "{history:?}");
    assert_eq!((&history[0]["id"], &history[0]["content"]), (&json!(stored), &json!(text)));
    assert_eq!(history[0]["author"]["displayName"], "Reporter");
    assert_eq!(history[0]["integration"], json!({ "kind": "bot", "invoker": null, "command": null }));
    // Everybody in the channel sees it arrive.
    let told = hub.quiet_for(QUIET).await;
    assert!(told.iter().any(|record| record.to_string().contains(&stored)), "{told:?}");
    // It calls on nobody, has no card, and does not start slow mode.
    assert_eq!(s.total("SELECT COUNT(*) FROM \"UserNotifications\""), 0);
    assert_eq!(s.total("SELECT COUNT(*) FROM \"NotificationDeliveries\""), 0);
    assert_eq!(s.total("SELECT COUNT(*) FROM \"MessageEmbeds\""), 0);
    assert_eq!(s.total("SELECT COUNT(*) FROM \"ChannelPostTimes\""), 0);
    message_of(&p.send(&s.news, "build-13", "**build 13** passed").await);
    assert_eq!(s.posted(), 2);
    // What it sent is in neither the audit nor the log nor beside its key.
    assert_eq!(s.audit().len(), 1, "only the installation");
    assert!(!s.server.log().join("\n").contains("build 12"));
    assert_eq!(s.total("SELECT COUNT(*) FROM \"BotMessageKeys\" WHERE \"TextDigest\" LIKE '%build%'"), 0);
}

#[tokio::test]
async fn nothing_is_allowed_until_the_owner_chooses_a_channel_and_a_channel_for_commands_is_not_one() {
    let s = Scene::with(&[("Testing__BotSupersedeGuardMs", "50")]).await;
    let (app, token, mut bot) = s.admit(&manifest("reporter", "1.0.0", &BOTH)).await;
    assert!(bot.destinations().is_empty());
    // As a client from before bots could post installs it.
    let installed = s.install(&app, json!({ "channelIds": [s.lounge] })).await;
    assert_eq!(installed.status, 200, "{}", installed.text());
    let installed = installed.json::<Value>()["installation"].clone();
    let installation = installed["id"].as_str().unwrap().to_string();
    assert_eq!(installed["messageChannelIds"], json!([]));
    assert_eq!((&installed["permissions"], &installed["state"]), (&json!(BOTH), &json!("active")));

    let answer = say(&mut bot, &message(&installation, &s.lounge, "k1", "hello")).await;
    assert_eq!(error_of(&answer), "channel_not_allowed");
    let rest = bot.frames_for(QUIET).await;
    assert!(rest.iter().all(|frame| frame["type"] != "destinations.changed"), "{rest:?}");

    // The owner lets it post in the news; commands stay where they were.
    let edited = s.channels(&app, json!({ "messageChannelIds": [s.news] })).await;
    assert_eq!(edited.status, 200, "{}", edited.text());
    let edited = edited.json::<Value>()["installation"].clone();
    assert_eq!((&edited["channelIds"], &edited["messageChannelIds"]), (&json!([s.lounge]), &json!([s.news])));
    assert_eq!(bot.frame_of("destinations.changed").await, destinations(&[(&installation, &[&s.news])]));
    message_of(&say(&mut bot, &message(&installation, &s.news, "k1", "hello")).await);
    for (channel, commands) in [(&s.lounge, 1), (&s.news, 0)] {
        let listed = call(&s.ada.client, Method::GET, &format!("/api/channels/{channel}/commands"), &s.orbit, None).await;
        assert_eq!(listed.json::<Value>()["commands"].as_array().unwrap().len(), commands);
    }

    // The older client changes the channels it knows of and leaves the others.
    let edited = s.channels(&app, json!({ "channelIds": [] })).await.json::<Value>()["installation"].clone();
    assert_eq!((&edited["channelIds"], &edited["messageChannelIds"]), (&json!([]), &json!([s.news])));
    assert_eq!(edited["state"], "active", "it still has a channel for one of the two");
    // A worker that connects is told at once.
    let bot = BotClient::connect(s.server.address(), &token).await;
    assert_eq!(bot.ready()["features"], json!(["messages.send", "conversations", "voice.play"]));
    assert_eq!(bot.destinations(), [json!({ "installationId": installation, "channelIds": [s.news] })]);
}

#[tokio::test]
async fn a_message_that_breaks_a_rule_or_names_what_the_bot_was_not_given_is_refused_with_its_code_and_stores_nothing() {
    let s = Scene::new().await;
    let mut p = s.posting().await;
    let (_, _, mut other) = s.admit(&manifest("other", "1.0.0", &["messages.send"])).await;
    let good = message(&p.installation, &s.news, "k1", "hello");

    let mut bad = Vec::new();
    for (name, value) in [("text", json!(" \n ")), ("text", json!("a".repeat(2001))), ("key", json!("")), ("key", json!("two words")), ("channelId", json!(null)), ("authorId", json!(s.ada.id))] {
        let mut frame = good.clone();
        frame[name] = value;
        bad.push(frame);
    }
    for frame in bad {
        assert_eq!(error_of(&say(&mut p.bot, &frame).await), "invalid_message", "{frame}");
    }
    // An answer names the message as the worker did, or null where it named none.
    let nameless = say(&mut p.bot, &json!({ "type": "message.send", "key": 5 })).await;
    assert_eq!(nameless, json!({ "type": "message.error", "installationId": null, "channelId": null, "key": null, "code": "invalid_message" }));

    for installation in [Id::random().to_string(), "nowhere".to_string()] {
        let answer = say(&mut p.bot, &message(&installation, &s.news, "k1", "hello")).await;
        assert_eq!(error_of(&answer), "unknown_installation");
    }
    assert_eq!(error_of(&say(&mut other, &good).await), "unknown_installation", "another bot's");
    // A channel that is there and one that is not are one answer.
    let elsewhere = s.total("SELECT COUNT(*) FROM \"Channels\"");
    assert!(elsewhere > 3, "there are channels of other servers");
    let foreign: String = s
        .server
        .database()
        .query_row("SELECT \"Id\" FROM \"Channels\" WHERE \"ServerId\" <> ?1 AND \"Kind\" = 0 LIMIT 1", [id(&s.orbit)], |row| row.get(0))
        .unwrap();
    for channel in [s.lounge.clone(), s.voice.clone(), foreign, Id::random().to_string(), "news".to_string()] {
        assert_eq!(p.refused(&channel, "k1").await, "channel_not_allowed", "{channel}");
    }
    assert_eq!((s.posted(), s.total("SELECT COUNT(*) FROM \"BotMessageKeys\"")), (0, 0));
    message_of(&say(&mut p.bot, &good).await);
}

#[tokio::test]
async fn a_repeat_of_a_key_posts_once_also_over_a_new_connection_and_a_restart_and_another_text_under_it_conflicts() {
    let folder = TempDir::new();
    std::fs::create_dir_all(folder.path().join("db")).unwrap();
    let mut s = Scene::on(Server::start_in(folder.path(), &[]).await).await;
    let mut p = s.posting().await;
    let first = message_of(&p.send(&s.news, "push-7", "3 commits").await);

    assert_eq!(message_of(&p.send(&s.news, "push-7", " 3 commits\n").await), first, "white space around it is no difference");
    assert_eq!(p.refused(&s.news, "push-7").await, "conflict");
    // The answer was lost with the connection, and the instance restarted.
    p.bot.send(&message(&p.installation, &s.news, "push-8", "4 commits")).await;
    for _ in 0..100 {
        if s.posted() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    drop(p.bot);
    assert!(s.server.stop().await);
    s.server = Server::start_in(folder.path(), &[]).await;
    p.bot = BotClient::connect(s.server.address(), &p.token).await;
    let second = message_of(&p.send(&s.news, "push-8", "4 commits").await);
    assert_ne!(second, first);
    assert_eq!(s.posted(), 2);

    // The same key in another channel is another message.
    let more = json!({ "messageChannelIds": [s.news, s.lounge] });
    s.maya.client = s.server.sign_in(&s.maya).await;
    assert_eq!(s.channels(&p.app, more).await.status, 200);
    assert_ne!(message_of(&p.send(&s.lounge, "push-7", "3 commits").await), first);
    // The receipt does not depend on the message being there still.
    s.server.database().execute("DELETE FROM \"Messages\" WHERE \"Id\" = ?1", [id(&first)]).unwrap();
    assert_eq!(message_of(&p.send(&s.news, "push-7", "3 commits").await), first);
    assert_eq!(s.posted(), 2, "nothing was posted again");
    // After a day the key is free.
    let old = Timestamp::now().minus(Duration::from_secs(DAY + 1));
    s.server.database().execute("UPDATE \"BotMessageKeys\" SET \"CreatedAt\" = ?1", [old]).unwrap();
    assert_ne!(message_of(&p.send(&s.news, "push-7", "3 commits").await), first);
}

#[tokio::test]
async fn an_installation_past_its_rate_is_told_how_long_to_wait_and_a_repeat_does_not_count() {
    let s = Scene::with(&[("Testing__BotMessageRate", "2"), ("Testing__BotMessageWindowMs", "2000")]).await;
    let mut p = s.posting().await;
    let first = message_of(&p.send(&s.news, "a", "one").await);
    for _ in 0..3 {
        assert_eq!(message_of(&p.send(&s.news, "a", "one").await), first);
    }
    assert_eq!(p.refused(&s.lounge, "b").await, "channel_not_allowed");
    message_of(&p.send(&s.news, "b", "two").await);

    let limited = p.send(&s.news, "c", "three").await;

    assert_eq!(error_of(&limited), "rate_limited");
    let wait = limited["retryAfterMs"].as_u64().expect("how long");
    assert!((1..=2001).contains(&wait), "{limited}");
    assert_eq!(message_of(&p.send(&s.news, "a", "one").await), first, "a receipt is not held back");
    tokio::time::sleep(Duration::from_millis(wait)).await;
    message_of(&p.send(&s.news, "c", "three").await);
    assert_eq!(s.posted(), 3);
}

#[tokio::test]
async fn a_channel_taken_away_or_deleted_an_uninstall_and_a_deleted_server_stop_the_bot_at_once_and_its_worker_is_told() {
    let s = Scene::new().await;
    let mut p = s.posting_as(&reporter("1.0.0"), json!({ "messageChannelIds": [s.news] })).await;
    let more = json!({ "messageChannelIds": [s.news, s.lounge] });
    assert_eq!(s.channels(&p.app, more).await.status, 200);
    assert_eq!(p.bot.frame_of("destinations.changed").await["installations"][0]["channelIds"].as_array().unwrap().len(), 2);

    // Taken away.
    assert_eq!(s.channels(&p.app, json!({ "messageChannelIds": [s.lounge] })).await.status, 200);
    assert_eq!(p.refused(&s.news, "k1").await, "channel_not_allowed");
    assert_eq!(p.bot.frame_of("destinations.changed").await, destinations(&[(&p.installation, &[&s.lounge])]));
    let audited = s.audit().pop().unwrap();
    assert_eq!(audited.0, "bot.channels");
    assert_eq!((&audited.1[0]["field"], &audited.1[0]["removed"]), (&json!("messageChannels"), &json!(["news"])));

    // Deleted.
    let deleted = call(&s.maya.client, Method::DELETE, &format!("/api/admin/channels/{}", s.lounge), &s.orbit, None).await;
    assert_eq!(deleted.status, 204, "{}", deleted.text());
    assert_eq!(p.refused(&s.lounge, "k1").await, "channel_not_allowed");
    assert_eq!(p.bot.frame_of("destinations.changed").await, destinations(&[(&p.installation, &[])]));
    let left = call(&s.maya.client, Method::GET, "/api/admin/bots", &s.orbit, None).await.json::<Value>();
    assert_eq!(left["bots"][0]["installation"]["state"], "needs-channel");

    // Uninstalled, and installed again: another installation, with keys of its own.
    let gone = call(&s.maya.client, Method::DELETE, &format!("/api/admin/bots/{}", p.app), &s.orbit, None).await;
    assert_eq!(gone.status, 204, "{}", gone.text());
    assert_eq!(p.refused(&s.news, "k1").await, "unknown_installation");
    let again = s.install(&p.app, json!({ "messageChannelIds": [s.news] })).await.json::<Value>();
    p.installation = again["installation"]["id"].as_str().unwrap().to_string();
    assert_eq!(p.bot.frame_of("destinations.changed").await, destinations(&[(&p.installation, &[&s.news])]));
    message_of(&p.send(&s.news, "k1", "back").await);

    // The server goes, and the installation with it.
    let gone = call(&s.maya.client, Method::DELETE, "/api/admin/server", &s.orbit, None).await;
    assert_eq!(gone.status, 204, "{}", gone.text());
    assert_eq!(p.bot.frame_of("destinations.changed").await, destinations(&[(&p.installation, &[])]));
    assert_eq!(p.refused(&s.news, "k2").await, "unknown_installation");
}

#[tokio::test]
async fn an_update_that_asks_to_post_waits_for_the_owner_and_one_that_gives_it_up_ends_it_at_once() {
    let s = Scene::new().await;
    let (app, _, bot) = s.admit(&manifest("reporter", "1.0.0", &["commands.respond"])).await;
    let installed = s.install(&app, json!({ "channelIds": [s.lounge] })).await.json::<Value>();
    let installation = installed["installation"]["id"].as_str().unwrap().to_string();
    let mut p = Posting { app: app.clone(), token: String::new(), installation, bot };
    assert_eq!(p.refused(&s.lounge, "k").await, "not_permitted");

    // 1.1.0 asks for it: the owner is told by name what is asked, and until
    // they accept, neither the bot nor they can use it.
    s.approve(&app, &manifest("reporter", "1.1.0", &BOTH)).await;
    let listed = call(&s.maya.client, Method::GET, "/api/admin/bots", &s.orbit, None).await.json::<Value>()["bots"][0].clone();
    assert_eq!(
        listed["installation"]["pending"]["difference"],
        json!({ "kind": "consent", "changes": [{ "what": "permission.added", "command": null, "option": null, "permission": "messages.send" }] })
    );
    assert_eq!((&listed["app"]["permissions"], &listed["installation"]["permissions"]), (&json!(BOTH), &json!(["commands.respond"])));
    let early = s.channels(&app, json!({ "messageChannelIds": [s.news] })).await;
    assert_eq!(early.status, 400, "{}", early.text());
    assert!(early.json::<Value>()["errors"]["messageChannelIds"].is_array(), "{}", early.text());
    assert_eq!(p.refused(&s.news, "k").await, "not_permitted");
    let accepted = s.accept(&app, json!({ "version": "1.1.0" })).await;
    assert_eq!(accepted["installation"]["messageChannelIds"], json!([]), "an acceptance chooses no channel");
    assert_eq!(p.refused(&s.news, "k").await, "channel_not_allowed");
    assert_eq!(s.channels(&app, json!({ "messageChannelIds": [s.news] })).await.status, 200);
    assert_eq!(p.bot.frame_of("destinations.changed").await, destinations(&[(&p.installation, &[&s.news])]));
    message_of(&p.send(&s.news, "k", "hello").await);

    // 1.2.0 gives it up: the installation stays on 1.1.0, but may not post.
    s.approve(&app, &manifest("reporter", "1.2.0", &["commands.respond"])).await;
    assert_eq!(p.refused(&s.news, "k").await, "not_permitted", "not even the receipt");
    assert_eq!(p.bot.frame_of("destinations.changed").await, destinations(&[(&p.installation, &[])]));
    // Accepting takes the channels along, so that a later 1.3.0 starts with none.
    let accepted = s.accept(&app, json!({ "version": "1.2.0" })).await;
    assert_eq!(accepted["installation"]["messageChannelIds"], json!([]));
    let audited = s.audit().pop().unwrap();
    assert_eq!(audited.0, "bot.accept");
    assert!(audited.1.as_array().unwrap().iter().any(|change| change["field"] == "messageChannels" && change["removed"] == json!(["news"])), "{audited:?}");
    s.approve(&app, &manifest("reporter", "1.3.0", &BOTH)).await;
    s.accept(&app, json!({ "version": "1.3.0" })).await;
    assert_eq!(p.refused(&s.news, "k").await, "channel_not_allowed");
}

#[tokio::test]
async fn an_installation_that_waits_for_its_owner_may_not_post_and_may_again_once_they_accept() {
    let s = Scene::new().await;
    let mut p = s.posting().await;

    // A revision that needs consent, past its limit.
    s.approve(&p.app, &manifest("reporter", "1.1.0", &BOTH)).await;
    message_of(&p.send(&s.news, "k1", "inside the limit").await);
    s.server
        .database()
        .execute("UPDATE \"BotRevisions\" SET \"ApprovedAt\" = ?1 WHERE \"Version\" = '1.1.0'", [Timestamp::now().minus(Duration::from_secs(31 * DAY))])
        .unwrap();
    assert_eq!(p.refused(&s.news, "k2").await, "not_permitted");
    s.accept(&p.app, json!({ "version": "1.1.0" })).await;
    message_of(&p.send(&s.news, "k2", "accepted").await);

    // Another operator: the old worker is out, and the new one waits.
    let operator = json!({ "name": "Other Club", "url": "https://other.example" });
    let edited = s.cockpit(Method::PATCH, &format!("/api/cockpit/bots/{}", p.app), Some(json!({ "operator": operator }))).await.json::<Value>();
    assert_eq!(p.bot.close().await.0, 4401);
    p.bot = BotClient::connect(s.server.address(), edited["token"].as_str().expect("a new token")).await;
    assert!(p.bot.destinations().is_empty());
    assert_eq!(p.refused(&s.news, "k3").await, "not_permitted");
    s.accept(&p.app, json!({ "operator": operator })).await;
    assert_eq!(p.bot.frame_of("destinations.changed").await, destinations(&[(&p.installation, &[&s.news])]));
    message_of(&p.send(&s.news, "k3", "accepted").await);

    // Disabled in Cockpit: the connection ends, and the choice stands for later.
    let path = format!("/api/cockpit/bots/{}", p.app);
    s.cockpit(Method::PATCH, &path, Some(json!({ "enabled": false }))).await;
    assert_eq!(p.bot.close().await.0, 4403);
    s.cockpit(Method::PATCH, &path, Some(json!({ "enabled": true }))).await;
    p.bot = BotClient::connect(s.server.address(), edited["token"].as_str().unwrap()).await;
    assert_eq!(p.bot.destinations().len(), 1);
    message_of(&p.send(&s.news, "k4", "enabled again").await);
}

#[tokio::test]
async fn an_installation_takes_channels_only_for_what_the_bot_asks_for_and_at_least_one() {
    let s = Scene::new().await;
    let (app, _, _bot) = s.admit(&reporter("1.0.0")).await;
    let many: Vec<String> = (0..101).map(|n| add_channel(&s.server, &s.orbit, &format!("c{n}"), 0, 0)).collect();
    for (body, field) in [
        (json!({ "channelIds": [s.lounge] }), "channelIds"),
        (json!({ "channelIds": [s.lounge], "messageChannelIds": [s.news] }), "channelIds"),
        (json!({ "messageChannelIds": [] }), "messageChannelIds"),
        (json!({ "channelIds": [], "messageChannelIds": [] }), "messageChannelIds"),
        (json!({ "messageChannelIds": [s.voice] }), "messageChannelIds"),
        (json!({ "messageChannelIds": "news" }), "messageChannelIds"),
        (json!({ "messageChannelIds": many }), "messageChannelIds"),
        (json!({}), "channelIds"),
    ] {
        let refused = s.install(&app, body.clone()).await;
        assert_eq!(refused.status, 400, "{body}: {}", refused.text());
        assert!(refused.json::<Value>()["errors"][field].is_array(), "{body}: {}", refused.text());
    }
    assert_eq!(s.total("SELECT COUNT(*) FROM \"BotInstallations\""), 0);

    let body = json!({ "channelIds": [], "messageChannelIds": &many[..100] });
    let first = s.install(&app, body.clone()).await;
    assert_eq!(first.status, 200, "{}", first.text());
    assert_eq!(first.json::<Value>()["installation"]["messageChannelIds"].as_array().unwrap().len(), 100);
    assert_eq!(s.install(&app, body).await.status, 200, "the same again is the same installation");
    assert_eq!(s.install(&app, json!({ "messageChannelIds": [s.news] })).await.status, 409);
    let audit = s.audit();
    assert_eq!(audit.len(), 1);
    assert_eq!((&audit[0].1[0]["field"], audit[0].1.as_array().unwrap().len()), (&json!("messageChannels"), 1));
    // Only the server's owner chooses.
    let path = format!("/api/admin/bots/{app}/channels");
    let refused = call(&s.ada.client, Method::PUT, &path, &s.orbit, Some(json!({ "messageChannelIds": [] }))).await;
    assert_eq!(refused.status, 403);
}
