//! Bots that people talk to (`sdk/BOT-CONTRACT.md`, section 5,
//! *Conversations*): a message that names a bot or replies to it calls it, the
//! bot reads what the caller could show it while it answers, and its answer
//! replies to the message.
//!
//! The windows and the limits are shortened through the Testing settings
//! (`Testing__BotCallWindowMs`, `Testing__BotReadRate`, `Testing__BotReadBytes`),
//! and the worker that says a bot is writing, `bot-typing`, is named in
//! `Testing__Workers` by the one test that listens for it.

use std::time::{Duration, Instant};

use http::Method;
use rusqlite::params;
use serde_json::{Value, json};
use stellarr_api::values::{Id, Timestamp};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::object_stores::fake_s3::{ACCESS_KEY, FakeS3, SECRET_KEY};
use crate::support::{BotClient, Client, HubClient, Person, Request, Response, Server};
use crate::uploads::{Form, JPEG, MP4, PNG};

const COOKIE: &str = "stellarr-dev-session";
const SERVER_HEADER: &str = "X-Stellarr-Server";
pub const OPERATOR_URL: &str = "https://helium.example";
const SEND_MESSAGES: i64 = 1 << 9;
const VIEW_CHANNEL: i64 = 1 << 14;
/// How long a test listens before it says that nothing came.
pub const QUIET: Duration = Duration::from_millis(500);
/// More calls in ten seconds than the contract lets one member make.
pub const MANY: (&str, &str) = ("Testing__BotInvocationRate", "1000");
/// Uploads whatever the disk of the machine that runs the tests has left.
pub const DISK: (&str, &str) = ("Uploads__MinimumFreeDataRootBytes", "0");

/// A bot that answers people and reads the channel to do it.
pub const TALKS: &[&str] = &["mentions.respond", "history.read"];

fn title(slug: &str) -> String {
    let (first, rest) = slug.split_at(1);
    first.to_uppercase() + rest
}

/// A bot with the permissions given, and the command `status` when it may
/// answer one.
pub fn manifest(slug: &str, version: &str, permissions: &[&str]) -> String {
    let commands = if permissions.contains(&"commands.respond") {
        json!([{ "name": "status", "description": "Say how it is.", "options": [] }])
    } else {
        json!([])
    };
    json!({
        "protocol": 1, "id": slug, "version": version, "name": title(slug),
        "description": "Answers questions in a channel.",
        "author": { "name": "Helium Club", "url": OPERATOR_URL },
        "permissions": permissions, "commands": commands
    })
    .to_string()
}

pub fn id(text: &str) -> Id {
    Id::parse(text).unwrap_or_else(|| panic!("not an id: {text}"))
}

pub async fn call(client: &Client, method: Method, path: &str, server: &str, body: Option<Value>) -> Response {
    let mut request = Request::new(method, path).header(SERVER_HEADER, server);
    if let Some(body) = body {
        request = request.json(&body);
    }
    client.send(request).await
}

/// An instance with its owner; `maya`, who owns Orbit; `ada` and `ben`, members
/// of it.
pub struct Scene {
    pub server: Server,
    pub owner: Person,
    pub maya: Person,
    pub ada: Person,
    pub ben: Person,
    pub orbit: String,
    /// Channels of Orbit: `lobby` and `quiet`, in slow mode, where the bots of
    /// the tests may be called; `secret`, where they may too and which only
    /// `ada` and the owner see; and `other`, where they may not.
    pub lobby: String,
    pub quiet: String,
    pub secret: String,
    pub other: String,
}

/// A bot admitted, with its worker connected and installed on Orbit.
pub struct Talker {
    pub app: String,
    pub token: String,
    pub installation: String,
    pub author: String,
    pub bot: BotClient,
}

impl Scene {
    pub async fn new() -> Scene {
        Scene::with(&[MANY, DISK]).await
    }

    pub async fn with(extra: &[(&str, &str)]) -> Scene {
        let server = Server::start_with(extra).await;
        let owner = server.found("owner").await;
        let maya = server.register("maya").await;
        let ada = server.register("ada").await;
        let ben = server.register("ben").await;
        let made = maya.client.post_json("/api/servers", &json!({ "name": "Orbit" })).await;
        assert_eq!(made.status, 201, "{}", made.text());
        let orbit = made.json::<Value>()["id"].as_str().unwrap().to_string();
        let mut scene = Scene {
            server,
            owner,
            maya,
            ada,
            ben,
            orbit,
            lobby: String::new(),
            quiet: String::new(),
            secret: String::new(),
            other: String::new(),
        };
        for member in [&scene.ada, &scene.ben] {
            scene.join(member).await;
        }
        scene.lobby = scene.add_channel("lobby", 0);
        scene.quiet = scene.add_channel("quiet", 30);
        scene.secret = scene.add_channel("secret", 0);
        scene.other = scene.add_channel("other", 0);
        let base: Id = scene
            .server
            .database()
            .query_row(
                "SELECT \"Id\" FROM \"ServerRoles\" WHERE \"ServerId\" = ?1 AND \"IsSystem\" = 1 AND \"IsOwner\" = 0",
                [id(&scene.orbit)],
                |row| row.get(0),
            )
            .unwrap();
        scene
            .server
            .database()
            .execute(
                "INSERT INTO \"PermissionOverrides\" (\"Id\", \"ServerId\", \"TargetType\", \"TargetId\", \"RoleId\", \"AllowMask\", \"DenyMask\")
                 VALUES (?1, ?2, 0, ?3, ?4, 0, ?5)",
                params![Id::random(), id(&scene.orbit), id(&scene.secret), base, VIEW_CHANNEL],
            )
            .unwrap();
        scene.override_for(&scene.secret, &scene.ada, VIEW_CHANNEL | SEND_MESSAGES, 0);
        scene
    }

    /// Makes the person a member of Orbit.
    pub async fn join(&self, person: &Person) {
        let invite = call(&self.maya.client, Method::POST, "/api/admin/invites", &self.orbit, Some(json!({}))).await;
        assert_eq!(invite.status, 201, "{}", invite.text());
        let code = invite.json::<Value>()["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
        let joined = person.client.post_json(&format!("/api/invites/{code}/join"), &json!({})).await;
        assert_eq!(joined.status, 200, "{}", joined.text());
    }

    fn add_channel(&self, name: &str, slow_mode: i64) -> String {
        let made = Id::random();
        self.server
            .database()
            .execute(
                "INSERT INTO \"Channels\" (\"Id\", \"ServerId\", \"Name\", \"Kind\", \"Position\", \"Topic\", \"SlowModeSeconds\", \"HideAfterInactivityHours\", \"UserLimit\", \"SectionId\")
                 VALUES (?1, ?2, ?3, 0, 40, '', ?4, 0, 0, NULL)",
                params![made, id(&self.orbit), name, slow_mode],
            )
            .unwrap();
        made.to_string()
    }

    /// An override of the person's access to the channel, in place of the one
    /// they had.
    fn override_for(&self, channel: &str, person: &Person, allow: i64, deny: i64) {
        let db = self.server.database();
        db.execute(
            "DELETE FROM \"MemberPermissionOverrides\" WHERE \"TargetId\" = ?1 AND \"UserId\" = ?2",
            params![id(channel), id(&person.id)],
        )
        .unwrap();
        db.execute(
            "INSERT INTO \"MemberPermissionOverrides\" (\"Id\", \"ServerId\", \"TargetType\", \"TargetId\", \"UserId\", \"AllowMask\", \"DenyMask\")
             VALUES (?1, ?2, 0, ?3, ?4, ?5, ?6)",
            params![Id::random(), id(&self.orbit), id(channel), id(&person.id), allow, deny],
        )
        .unwrap();
    }

    // ---- the bot

    pub async fn cockpit(&self, method: Method, path: &str, body: Option<Value>) -> Response {
        let mut request = Request::new(method, path);
        if let Some(body) = body {
            request = request.json(&body);
        }
        self.owner.client.send(request).await
    }

    /// Admits a bot of this name and installs it on Orbit in `channels`.
    pub async fn talker_in(&self, slug: &str, permissions: &[&str], channels: &[&str]) -> Talker {
        let admitted = self
            .cockpit(
                Method::POST,
                "/api/cockpit/bots",
                Some(json!({
                    "manifest": manifest(slug, "1.0.0", permissions),
                    "operator": { "name": "Helium Club", "url": OPERATOR_URL }
                })),
            )
            .await;
        assert_eq!(admitted.status, 201, "{}", admitted.text());
        let answer = admitted.json::<Value>();
        let app = answer["bot"]["id"].as_str().unwrap().to_string();
        let token = answer["token"].as_str().unwrap().to_string();
        let bot = BotClient::connect(self.server.address(), &token).await;
        let installed = call(
            &self.maya.client,
            Method::POST,
            &format!("/api/admin/bots/{app}/install"),
            &self.orbit,
            Some(json!({ "channelIds": channels })),
        )
        .await;
        assert_eq!(installed.status, 200, "{}", installed.text());
        let installation = installed.json::<Value>()["installation"]["id"].as_str().unwrap().to_string();
        let author: Id = self
            .server
            .database()
            .query_row(
                "SELECT \"AuthorId\" FROM \"BotInstallations\" WHERE \"Id\" = ?1",
                [id(&installation)],
                |row| row.get(0),
            )
            .unwrap();
        Talker { app, token, installation, author: author.to_string(), bot }
    }

    /// A bot of this name in `lobby`, `quiet` and `secret`.
    pub async fn talker(&self, slug: &str, permissions: &[&str]) -> Talker {
        self.talker_in(slug, permissions, &[&self.lobby, &self.quiet, &self.secret]).await
    }

    async fn select(&self, app: &str, channels: &[&str]) {
        let put = call(
            &self.maya.client,
            Method::PUT,
            &format!("/api/admin/bots/{app}/channels"),
            &self.orbit,
            Some(json!({ "channelIds": channels })),
        )
        .await;
        assert_eq!(put.status, 200, "{}", put.text());
    }

    /// A read of the bot's: `rest` is what follows the interaction in the path.
    pub async fn read(&self, token: &str, interaction: &str, rest: &str) -> Response {
        self.server
            .anonymous()
            .send(
                Request::new(Method::GET, &format!("/api/bot/interactions/{interaction}/{rest}"))
                    .header("Authorization", &format!("Bearer {token}")),
            )
            .await
    }

    /// The page of messages that `query` asks for.
    pub async fn page(&self, talker: &Talker, interaction: &str, query: &str) -> Value {
        let page = self.read(&talker.token, interaction, &format!("messages{query}")).await;
        assert_eq!(page.status, 200, "{}", page.text());
        assert_eq!(page.header("cache-control"), Some("no-store"));
        page.json()
    }

    // ---- members

    async fn post(&self, who: &Person, channel: &str, body: Value) -> Response {
        call(&who.client, Method::POST, &format!("/api/channels/{channel}/messages"), &self.orbit, Some(body)).await
    }

    /// Posts and answers the message's id.
    pub async fn send(&self, who: &Person, channel: &str, body: Value) -> String {
        let response = self.post(who, channel, body).await;
        assert_eq!(response.status, 201, "{}", response.text());
        response.json::<Value>()["id"].as_str().unwrap().to_string()
    }

    async fn say(&self, who: &Person, channel: &str, text: &str) -> String {
        self.send(who, channel, json!({ "content": text })).await
    }

    /// Says `text` in `lobby` as `ada`, which calls the bot: the interaction.
    async fn ask(&self, talker: &mut Talker, text: &str) -> String {
        self.say(&self.ada, &self.lobby, text).await;
        interaction(&talker.bot.frame_of("message.invoke").await)
    }

    pub async fn upload(&self, who: &Person, form: Form) -> String {
        let response = who.client.send(form.post("/api/uploads/images")).await;
        assert_eq!(response.status, 201, "{}", response.text());
        response.json::<Value>()["id"].as_str().unwrap().to_string()
    }

    async fn history(&self, who: &Person, channel: &str) -> Vec<Value> {
        let response = call(&who.client, Method::GET, &format!("/api/channels/{channel}/messages"), &self.orbit, None).await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json::<Value>()["messages"].as_array().unwrap().clone()
    }

    async fn message(&self, who: &Person, channel: &str, message: &str) -> Value {
        let history = self.history(who, channel).await;
        history.into_iter().find(|stored| stored["id"] == message).expect("the message is in the channel")
    }

    async fn delete(&self, who: &Person, message: &str) -> Response {
        call(&who.client, Method::DELETE, &format!("/api/messages/{message}"), &self.orbit, None).await
    }

    /// A connection of `who` that follows Orbit, quiet.
    pub async fn hub(&self, who: &Person) -> HubClient {
        let cookie = format!("{COOKIE}={}", who.client.cookie(COOKIE).expect("signed in"));
        let mut hub = HubClient::connect_to(self.server.address(), &format!("?serverId={}", self.orbit), &cookie).await;
        hub.quiet_for(Duration::from_millis(400)).await;
        hub
    }

    pub fn total(&self, sql: &str) -> i64 {
        self.server.database().query_row(sql, [], |row| row.get(0)).unwrap()
    }
}

pub fn interaction(frame: &Value) -> String {
    frame["interactionId"].as_str().unwrap_or_else(|| panic!("no interaction: {frame}")).to_string()
}

/// What the instance answers a frame of the worker with: the next frame about
/// an interaction.
async fn answered(bot: &mut BotClient, frame: Value) -> Value {
    bot.send(&frame).await;
    bot.frame_where(|frame| frame["type"].as_str().is_some_and(|kind| kind.starts_with("interaction."))).await
}

pub async fn reply(bot: &mut BotClient, interaction: &str, text: &str) -> Value {
    answered(bot, json!({ "type": "interaction.reply", "interactionId": interaction, "text": text })).await
}

pub async fn decline(bot: &mut BotClient, interaction: &str) {
    let answer = answered(bot, json!({ "type": "interaction.decline", "interactionId": interaction })).await;
    assert_eq!(answer["type"], "interaction.result", "{answer}");
}

pub fn message_of(answer: &Value) -> String {
    assert_eq!(answer["type"], "interaction.result", "{answer}");
    answer["messageId"].as_str().unwrap_or_else(|| panic!("no messageId: {answer}")).to_string()
}

/// The calls among what the worker is sent while the test listens.
pub async fn calls(bot: &mut BotClient) -> Vec<Value> {
    bot.frames_for(QUIET).await.into_iter().filter(|frame| frame["type"] == "message.invoke").collect()
}

/// The bodies of the events of this name among what a connection is told
/// within `wait`.
pub async fn told(hub: &mut HubClient, name: &str, wait: Duration) -> Vec<Value> {
    hub.quiet_for(wait)
        .await
        .into_iter()
        .filter(|record| record["name"] == name)
        .map(|record| record["data"].clone())
        .collect()
}

pub fn code_of(response: &Response) -> String {
    response.json::<Value>()["code"].as_str().unwrap_or_default().to_string()
}

/// The texts of a page, in its order.
pub fn texts(page: &Value) -> Vec<&str> {
    page["messages"].as_array().unwrap().iter().map(|message| message["text"].as_str().unwrap()).collect()
}

pub fn keys(value: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = value.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    keys
}

// ---------------------------------------------------------------------------
// Being called, and answering

#[tokio::test]
async fn a_member_names_the_bot_and_it_reads_the_channel_and_answers_under_the_message() {
    let s = Scene::new().await;
    let mut helium = s.talker("helium", TALKS).await;
    let mut hub = s.hub(&s.ada).await;
    let mut other = s.hub(&s.ben).await;
    let before = s.say(&s.ben, &s.lobby, "Is anybody here?").await;

    let source = s.send(&s.ada, &s.lobby, json!({ "content": "Hey @Helium, what did Ben ask?", "replyToMessageId": before })).await;

    // The frame has the fields of section 5, and nothing the message says.
    let frame = helium.bot.frame_of("message.invoke").await;
    assert_eq!(
        keys(&frame),
        ["actorId", "channelId", "expiresAt", "installationId", "interactionId", "manifestVersion", "messageId", "serverId", "trigger", "ttlMs", "type"]
    );
    assert_eq!(
        (&frame["installationId"], &frame["serverId"], &frame["channelId"], &frame["messageId"]),
        (&json!(helium.installation), &json!(s.orbit), &json!(s.lobby), &json!(source))
    );
    assert_eq!((&frame["trigger"], &frame["manifestVersion"]), (&json!("mention"), &json!("1.0.0")));
    let left = frame["ttlMs"].as_u64().unwrap();
    assert!((290_000..=300_000).contains(&left), "five minutes, not {left} ms");
    let actor = frame["actorId"].as_str().unwrap();
    assert_ne!(actor, s.ada.id, "the account's id is not sent");
    let interaction = interaction(&frame);

    // What it reads, newest first, with who said what and when.
    let page = s.page(&helium, &interaction, "?limit=1").await;
    let asked = s.message(&s.ada, &s.lobby, &source).await;
    let earlier = s.message(&s.ada, &s.lobby, &before).await;
    let ben = page["repliedTo"]["author"]["id"].clone();
    assert!(ben.is_string() && ben != actor && ben != s.ben.id, "{ben}");
    assert_eq!(
        page,
        json!({
            "messages": [{
                "id": source,
                "author": { "id": actor, "kind": "member", "name": "Ada", "handle": "ada" },
                "text": "Hey @Helium, what did Ben ask?",
                "createdAt": asked["createdAt"], "editedAt": null, "replyTo": before, "attachments": []
            }],
            "more": true,
            "repliedTo": {
                "id": before,
                "author": { "id": ben, "kind": "member", "name": "Ben", "handle": "ben" },
                "text": "Is anybody here?",
                "createdAt": earlier["createdAt"], "editedAt": null, "replyTo": null, "attachments": []
            },
            "channel": { "name": "lobby" },
            "server": { "name": "Orbit" }
        })
    );

    // Its answer is a reply to the message, headed by who asked and no command.
    let answer = message_of(&reply(&mut helium.bot, &interaction, "He asked **whether** anybody is here.").await);
    let stored = s.message(&s.ben, &s.lobby, &answer).await;
    assert_eq!(stored["content"], "He asked **whether** anybody is here.");
    assert_eq!(stored["replyTo"]["id"], source);
    assert_eq!(stored["author"]["id"], helium.author);
    assert_eq!(stored["integration"], json!({ "kind": "bot", "invoker": { "id": s.ada.id, "displayName": "Ada" }, "command": null }));

    // The caller alone is told how it ended, and can ask again.
    let end = json!({
        "interactionId": interaction, "channelId": s.lobby, "conversationId": null, "outcome": "answered", "messageId": answer, "reason": null,
        "kind": "mention", "sourceMessageId": source, "installationId": helium.installation,
        "bot": { "name": "Helium", "slug": "helium", "authorId": helium.author }
    });
    assert_eq!(told(&mut hub, "CommandFinished", QUIET).await, std::slice::from_ref(&end));
    assert!(told(&mut other, "CommandFinished", QUIET).await.is_empty());
    let asked = s.ada.client.get(&format!("/api/interactions/{interaction}")).await;
    assert_eq!(asked.json::<Value>(), end);
    assert_eq!(s.ben.client.get(&format!("/api/interactions/{interaction}")).await.status, 404);

    // The caller may delete the answer; another member may not.
    assert!([403, 404].contains(&s.delete(&s.ben, &answer).await.status.as_u16()));
    assert_eq!(s.delete(&s.ada, &answer).await.status, 204);
}

#[tokio::test]
async fn a_reply_to_a_message_of_the_bot_calls_it_and_a_mention_wins_when_the_message_is_both() {
    let s = Scene::new().await;
    let mut helium = s.talker("helium", &["mentions.respond"]).await;
    let first = s.ask(&mut helium, "@helium hello").await;
    let said = message_of(&reply(&mut helium.bot, &first, "Hello.").await);

    let source = s.send(&s.ben, &s.lobby, json!({ "content": "And how are you?", "replyToMessageId": said })).await;
    let frame = helium.bot.frame_of("message.invoke").await;
    assert_eq!((&frame["trigger"], &frame["messageId"]), (&json!("reply"), &json!(source)));
    let mut hub = s.hub(&s.ben).await;
    decline(&mut helium.bot, &interaction(&frame)).await;
    let ends = told(&mut hub, "CommandFinished", QUIET).await;
    assert_eq!((&ends[0]["kind"], &ends[0]["outcome"], &ends[0]["messageId"]), (&json!("reply"), &json!("declined"), &Value::Null));

    s.send(&s.ben, &s.lobby, json!({ "content": "@helium really?", "replyToMessageId": said })).await;
    assert_eq!(helium.bot.frame_of("message.invoke").await["trigger"], "mention");
    assert!(calls(&mut helium.bot).await.is_empty(), "one message calls a bot once");
}

#[tokio::test]
async fn nothing_but_a_new_message_of_a_member_in_a_chosen_channel_calls_a_bot() {
    let s = Scene::with(&[MANY, DISK, ("Testing__Workers", "scheduled-messages")]).await;
    let mut helium = s.talker("helium", TALKS).await;
    // A bot without the permission, which may post what it likes.
    let mut reporter = s.talker("reporter", &["commands.respond", "messages.send"]).await;
    let posting = call(
        &s.maya.client,
        Method::PUT,
        &format!("/api/admin/bots/{}/channels", reporter.app),
        &s.orbit,
        Some(json!({ "channelIds": [s.lobby], "messageChannelIds": [s.lobby] })),
    )
    .await;
    assert_eq!(posting.status, 200, "{}", posting.text());

    // Words that name nobody.
    for text in [
        "helium, are you there?",
        "the name is `@helium`",
        "```\n@helium\n```",
        "write to me@helium or to https://chat.example/@helium",
        "@heliums and @helium-2",
        "@everyone @here",
    ] {
        s.say(&s.ada, &s.lobby, text).await;
    }
    // Another bot, by name, by a command's bot and by a reply to a person.
    s.say(&s.ada, &s.lobby, "@reporter hello").await;
    let mine = s.say(&s.ada, &s.lobby, "nobody in particular").await;
    s.send(&s.ben, &s.lobby, json!({ "content": "what do you mean?", "replyToMessageId": mine })).await;
    // An edit that adds the name.
    let edited = call(&s.ada.client, Method::PATCH, &format!("/api/messages/{mine}"), &s.orbit, Some(json!({ "content": "@helium in particular" }))).await;
    assert_eq!(edited.status, 200, "{}", edited.text());
    // A channel its server's owner did not choose, and a private conversation.
    s.say(&s.ada, &s.other, "@helium hello").await;
    let opened = s.ada.client.post_json("/api/social/conversations", &json!({ "userId": s.ben.id })).await.json::<Value>();
    let conversation = opened["id"].as_str().unwrap();
    let written = s.ada.client.post_json(&format!("/api/social/conversations/{conversation}/messages"), &json!({ "content": "@helium hello" })).await;
    assert_eq!(written.status, 201, "{}", written.text());
    // A poll.
    let poll = json!({ "content": "", "poll": { "question": "@helium or not?", "answers": [{ "text": "Yes" }, { "text": "No" }], "multiple": false } });
    s.send(&s.ada, &s.lobby, poll).await;
    // A message sent later.
    let later = call(
        &s.ada.client,
        Method::POST,
        &format!("/api/channels/{}/scheduled", s.lobby),
        &s.orbit,
        Some(json!({ "content": "@helium later", "sendAt": Timestamp::now().plus(Duration::from_secs(3600)).to_wire_text() })),
    )
    .await;
    assert_eq!(later.status, 201, "{}", later.text());
    let later = later.json::<Value>()["id"].as_str().unwrap().to_string();
    let sent = call(&s.ada.client, Method::POST, &format!("/api/scheduled/{later}/send"), &s.orbit, None).await;
    assert!(sent.status.is_success(), "{}", sent.text());
    // A message of another bot.
    reporter
        .bot
        .send(&json!({ "type": "message.send", "installationId": reporter.installation, "channelId": s.lobby, "key": "one", "text": "@helium hello" }))
        .await;
    assert_eq!(reporter.bot.frame_of("message.result").await["key"], "one");
    // A message whose client sends it twice calls once, which the end shows.
    let twice = json!({ "content": "@helium at last", "clientMessageId": Id::random().to_string() });
    let source = s.send(&s.ada, &s.lobby, twice.clone()).await;
    let again = s.post(&s.ada, &s.lobby, twice).await;
    assert!(again.status.is_success(), "{}", again.text());
    assert_eq!(again.json::<Value>()["id"], source);

    let called = calls(&mut helium.bot).await;
    assert_eq!(called.iter().map(|frame| frame["messageId"].clone()).collect::<Vec<_>>(), [json!(source)]);
    assert!(calls(&mut reporter.bot).await.is_empty());
    assert_eq!(s.total("SELECT COUNT(*) FROM \"BotInteractions\""), 1);
}

#[tokio::test]
async fn a_message_of_a_webhook_calls_nobody() {
    let s = Scene::new().await;
    let mut helium = s.talker("helium", TALKS).await;
    let db = s.server.database();
    db.execute(
        "INSERT INTO \"OperationsSettings\"
            (\"ServerId\", \"PublicUrl\", \"TimeZone\", \"MailingEnabled\", \"MailFromAddress\", \"MailSmtpHost\",
             \"MailSmtpPort\", \"MailSmtpUsername\", \"MailSmtpSecurity\", \"MailResendEnabled\", \"InviteMailEnabled\",
             \"RecoveryMailEnabled\", \"AlertMailEnabled\", \"BackupRetentionDays\", \"LogRetentionDays\",
             \"OrphanObjectRetentionDays\", \"AutomaticCleanupEnabled\", \"UpdatedAt\", \"IncomingWebhooksEnabled\")
         SELECT \"Id\", '', 'UTC', 0, '', '', 0, '', 'none', 0, 0, 0, 0, 14, 30, 1, 1, ?1, 1 FROM \"Servers\" ORDER BY \"CreatedAt\", \"Id\" LIMIT 1
         ON CONFLICT (\"ServerId\") DO UPDATE SET \"IncomingWebhooksEnabled\" = 1",
        params![Timestamp::now()],
    )
    .unwrap();
    let made = call(&s.maya.client, Method::POST, "/api/admin/webhooks", &s.orbit, Some(json!({ "name": "News", "channelId": s.lobby }))).await;
    assert_eq!(made.status, 201, "{}", made.text());
    let url = made.json::<Value>()["url"].as_str().unwrap().to_string();
    let path = &url[url.find("/api/webhooks/").unwrap()..];

    let posted = s.server.anonymous().post_json(path, &json!({ "content": "@helium hello" })).await;
    assert!(posted.status.is_success(), "{}", posted.text());
    assert!(calls(&mut helium.bot).await.is_empty());

    // It is read as what it is, and it is not somebody to call.
    let interaction = s.ask(&mut helium, "@helium what is the news?").await;
    let page = s.page(&helium, &interaction, "").await;
    let author = &page["messages"][1]["author"];
    assert_eq!((&author["kind"], &author["name"], &author["handle"]), (&json!("webhook"), &json!("News"), &Value::Null));
}

#[tokio::test]
async fn a_name_that_is_a_members_is_that_member_and_the_bot_is_still_called_by_a_reply() {
    let s = Scene::new().await;
    let mut neon = s.talker("neon", TALKS).await;
    let stranger = s.server.register("neon").await;
    // An account of the instance that is not a member of the server is nobody here.
    let first = s.ask(&mut neon, "@neon. Are you there?").await;
    let said = message_of(&reply(&mut neon.bot, &first, "I am.").await);

    s.join(&stranger).await;
    for text in ["@neon hello", "Hello, @Neon.", "(@NEON)"] {
        s.say(&s.ada, &s.lobby, text).await;
    }
    assert!(calls(&mut neon.bot).await.is_empty(), "the member is meant");
    s.send(&s.ada, &s.lobby, json!({ "content": "@neon and you?", "replyToMessageId": said })).await;
    assert_eq!(neon.bot.frame_of("message.invoke").await["trigger"], "reply");
}

#[tokio::test]
async fn at_most_three_bots_answer_one_message_and_the_one_it_replies_to_is_among_them() {
    let s = Scene::new().await;
    let mut bots = Vec::new();
    for slug in ["argon", "krypton", "neon", "xenon"] {
        bots.push(s.talker(slug, &["mentions.respond"]).await);
    }
    s.say(&s.ada, &s.lobby, "@xenon @neon @krypton @argon hello").await;
    let mut heard = Vec::new();
    for talker in &mut bots {
        let called = calls(&mut talker.bot).await;
        heard.push(called.len());
        for frame in called {
            decline(&mut talker.bot, &interaction(&frame)).await;
        }
    }
    assert_eq!(heard, [1, 1, 1, 0], "in the order of their names");

    let alone = s.ask(&mut bots[3], "@xenon hello").await;
    let said = message_of(&reply(&mut bots[3].bot, &alone, "Hello.").await);
    s.send(&s.ada, &s.lobby, json!({ "content": "@argon @krypton @neon and you?", "replyToMessageId": said })).await;
    let mut heard = Vec::new();
    for talker in &mut bots {
        heard.push(calls(&mut talker.bot).await.len());
    }
    assert_eq!(heard, [1, 1, 0, 1]);
}

#[tokio::test]
async fn a_bot_that_cannot_be_called_now_costs_the_message_nothing_and_the_caller_alone_is_told() {
    let s = Scene::with(&[("Testing__BotOfflineGraceMs", "100")]).await;
    let mut helium = s.talker("helium", TALKS).await;
    let mut hub = s.hub(&s.ada).await;
    let mut other = s.hub(&s.ben).await;

    // Five calls in ten seconds are a member's, over commands and mentions.
    let mut sources = Vec::new();
    for at in 0..6 {
        sources.push(s.say(&s.ada, &s.lobby, &format!("@helium {at}")).await);
    }
    assert_eq!(calls(&mut helium.bot).await.len(), 5);
    let ends = told(&mut hub, "CommandFinished", QUIET).await;
    let [end] = ends.as_slice() else { panic!("one is refused: {ends:?}") };
    let refused = interaction(end);
    assert_eq!(
        *end,
        json!({
            "interactionId": refused, "channelId": s.lobby, "conversationId": null, "outcome": "unavailable", "messageId": null, "reason": null,
            "kind": "mention", "sourceMessageId": sources[5], "installationId": helium.installation,
            "bot": { "name": "Helium", "slug": "helium", "authorId": helium.author }
        })
    );
    // Nothing is stored for it, so there is nothing to ask for or to read.
    assert_eq!(s.ada.client.get(&format!("/api/interactions/{refused}")).await.status, 404);
    assert_eq!(s.read(&helium.token, &refused, "messages").await.status, 404);
    assert_eq!(s.total("SELECT COUNT(*) FROM \"BotInteractions\""), 5);

    // A worker that is not there.
    helium.bot.hang_up().await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let source = s.say(&s.ben, &s.lobby, "@helium are you there?").await;
    let ends = told(&mut other, "CommandFinished", QUIET).await;
    assert_eq!(ends.len(), 1, "{ends:?}");
    assert_eq!((&ends[0]["outcome"], &ends[0]["sourceMessageId"]), (&json!("unavailable"), &json!(source)));
    assert!(told(&mut hub, "CommandFinished", QUIET).await.is_empty(), "Ada is not told of Ben's");
    assert_eq!(s.history(&s.ada, &s.lobby).await.len(), 7, "every message was posted");
}

#[tokio::test]
async fn a_fault_in_the_part_that_calls_bots_loses_no_message() {
    let s = Scene::new().await;
    let mut helium = s.talker("helium", TALKS).await;
    s.server
        .database()
        .execute_batch("ALTER TABLE \"BotInstallationChannels\" RENAME TO \"Elsewhere\"")
        .unwrap();

    let source = s.say(&s.ada, &s.lobby, "@helium marmalade").await;

    assert_eq!(s.message(&s.ben, &s.lobby, &source).await["content"], "@helium marmalade");
    assert!(calls(&mut helium.bot).await.is_empty());
    let log = s.server.log().join("\n");
    assert!(log.contains(&format!("message {source}")), "the fault is in the log");
    assert!(!log.contains("marmalade"), "and what the message says is not");
}

#[tokio::test]
async fn a_call_takes_no_slow_mode_time_and_gives_none_back() {
    let s = Scene::new().await;
    let mut helium = s.talker("helium", TALKS).await;
    let post_time = || -> Timestamp {
        s.server
            .database()
            .query_row(
                "SELECT \"LastPostedAt\" FROM \"ChannelPostTimes\" WHERE \"ChannelId\" = ?1 AND \"UserId\" = ?2",
                params![id(&s.quiet), id(&s.ada.id)],
                |row| row.get(0),
            )
            .unwrap()
    };
    s.say(&s.ada, &s.quiet, "@helium hello").await;
    let taken = post_time();
    let frame = helium.bot.frame_of("message.invoke").await;
    assert_eq!(post_time(), taken);

    decline(&mut helium.bot, &interaction(&frame)).await;

    assert_eq!(post_time(), taken, "the message was posted, so its time stands");
    assert_eq!(s.post(&s.ada, &s.quiet, json!({ "content": "@helium again" })).await.status, 429);
    assert!(calls(&mut helium.bot).await.is_empty());
}

#[tokio::test]
async fn an_answer_is_as_long_as_a_members_message_and_a_commands_reply_is_not() {
    let s = Scene::new().await;
    let mut helium = s.talker("helium", &["commands.respond", "mentions.respond"]).await;
    let refused = |answer: Value| {
        assert_eq!((&answer["type"], &answer["code"]), (&json!("interaction.error"), &json!("invalid_reply")), "{}", answer["type"]);
    };
    let asked = s.ask(&mut helium, "@helium tell me everything").await;
    refused(reply(&mut helium.bot, &asked, &"a".repeat(20_001)).await);
    let answer = message_of(&reply(&mut helium.bot, &asked, &format!("  {}\n", "ą".repeat(20_000))).await);
    assert_eq!(s.message(&s.ada, &s.lobby, &answer).await["content"], "ą".repeat(20_000));

    let asked = s.ask(&mut helium, "@helium show me the code").await;
    let code = format!("Here:\n```js\n{}\n```", "x\n".repeat(45_000));
    let answer = message_of(&reply(&mut helium.bot, &asked, &code).await);
    assert_eq!(s.message(&s.ada, &s.lobby, &answer).await["content"], code);

    let accepted = call(
        &s.ada.client,
        Method::POST,
        &format!("/api/channels/{}/commands", s.lobby),
        &s.orbit,
        Some(json!({ "installationId": helium.installation, "name": "status", "args": {}, "requestId": "r1" })),
    )
    .await;
    assert_eq!(accepted.status, 202, "{}", accepted.text());
    let command = accepted.json::<Value>()["interactionId"].as_str().unwrap().to_string();
    refused(reply(&mut helium.bot, &command, &"a".repeat(2_001)).await);
    message_of(&reply(&mut helium.bot, &command, &"a".repeat(2_000)).await);
}

#[tokio::test]
async fn the_answer_tells_the_one_who_asked_and_nobody_it_names() {
    let s = Scene::new().await;
    let mut helium = s.talker("helium", TALKS).await;
    for person in [&s.ada, &s.ben] {
        let db = s.server.database();
        db.execute(
            "INSERT OR REPLACE INTO \"UserPreferences\" (\"UserId\", \"DesktopNotifications\", \"MentionPopups\", \"CallRingtone\",
                 \"EmailNotifications\", \"PushNotifications\", \"MentionsOnly\", \"MessageSound\", \"JoinLeaveSound\",
                 \"AllowDirectMessages\", \"AllowFriendRequests\", \"ShowPresence\", \"DeveloperMode\", \"ReducedMotion\",
                 \"MutedChannelIdsJson\", \"VadSensitivity\")
             VALUES (?1, 1, 1, 1, 1, 1, 0, 1, 1, 1, 1, 1, 0, 0, '[]', 60)",
            [id(&person.id)],
        )
        .unwrap();
        db.execute(
            "UPDATE \"Users\" SET \"Email\" = ?2, \"NormalizedEmail\" = ?3, \"ProviderVerifiedEmail\" = ?3 WHERE \"Id\" = ?1",
            params![id(&person.id), format!("{}@example.test", person.username), format!("{}@EXAMPLE.TEST", person.username.to_uppercase())],
        )
        .unwrap();
    }
    let asked = s.ask(&mut helium, "@helium who is it?").await;

    message_of(&reply(&mut helium.bot, &asked, "It is @ben.\n@everyone knows.").await);

    let inbox = call(&s.ada.client, Method::GET, "/api/notifications", &s.orbit, None).await.json::<Value>();
    let entries = inbox["items"].as_array().unwrap_or_else(|| panic!("{inbox}"));
    assert_eq!(entries.len(), 1, "{inbox}");
    let entry = &entries[0];
    assert_eq!(entry["title"], "Helium answered you");
    assert_eq!(entry["body"], "It is @ben. @everyone knows.");
    assert_eq!(entry["target"]["channelId"], s.lobby);
    assert_eq!(s.total("SELECT COUNT(*) FROM \"UserNotifications\""), 1, "Ben is told nothing");
    assert_eq!(s.total("SELECT COUNT(*) FROM \"NotificationDeliveries\" WHERE \"Channel\" = 'email'"), 0, "and nobody gets a letter");
    assert_eq!(
        s.total(&format!("SELECT COUNT(*) FROM \"NotificationDeliveries\" WHERE \"RecipientId\" <> '{}'", s.ada.id.to_uppercase())),
        0
    );
}

#[tokio::test]
async fn the_channel_sees_that_the_bot_is_writing_until_it_has_answered() {
    let s = Scene::with(&[MANY, ("Testing__Workers", "bot-typing")]).await;
    let mut helium = s.talker("helium", TALKS).await;
    let mut ben = s.hub(&s.ben).await;

    // Those who do not see the channel are not told.
    s.say(&s.ada, &s.secret, "@helium hello").await;
    let hidden = interaction(&helium.bot.frame_of("message.invoke").await);
    assert!(told(&mut ben, "TypingChanged", Duration::from_millis(1500)).await.is_empty());
    decline(&mut helium.bot, &hidden).await;

    let asked = s.ask(&mut helium, "@helium hello").await;
    let seen = told(&mut ben, "TypingChanged", Duration::from_millis(5500)).await;
    assert!(seen.len() >= 2, "it is said again while it lasts: {seen:?}");
    for notice in &seen {
        assert_eq!(keys(notice), ["channelId", "displayName", "expiresAt", "userId"]);
        assert_eq!((&notice["channelId"], &notice["userId"], &notice["displayName"]), (&json!(s.lobby), &json!(helium.author), &json!("Helium")));
    }
    message_of(&reply(&mut helium.bot, &asked, "Hello.").await);
    assert!(told(&mut ben, "TypingChanged", Duration::from_millis(5500)).await.is_empty(), "it has answered");
}

// ---------------------------------------------------------------------------
// What the bot reads

#[tokio::test]
async fn the_bot_reads_back_from_the_message_that_called_it_and_never_what_comes_after() {
    let s = Scene::new().await;
    let mut helium = s.talker("helium", TALKS).await;
    let mut krypton = s.talker("krypton", TALKS).await;
    s.say(&s.ben, &s.lobby, "one").await;
    let gone = s.say(&s.ben, &s.lobby, "two, taken back").await;
    assert_eq!(s.delete(&s.ben, &gone).await.status, 204);
    let changed = s.say(&s.ada, &s.lobby, "thee").await;
    let edited = call(&s.ada.client, Method::PATCH, &format!("/api/messages/{changed}"), &s.orbit, Some(json!({ "content": "three" }))).await;
    assert_eq!(edited.status, 200, "{}", edited.text());
    s.server
        .database()
        .execute(
            "INSERT INTO \"Messages\" (\"Id\", \"ChannelId\", \"AuthorId\", \"IsSystem\", \"Content\", \"CreatedAt\") VALUES (?1, ?2, ?3, 1, 'somebody came', ?4)",
            params![Id::random(), id(&s.lobby), id(&s.ben.id), Timestamp::now()],
        )
        .unwrap();
    let first = s.ask(&mut helium, "@helium four").await;
    message_of(&reply(&mut helium.bot, &first, "five").await);
    let second = s.ask(&mut krypton, "@krypton six").await;
    message_of(&reply(&mut krypton.bot, &second, "seven").await);

    let source = s.say(&s.ada, &s.lobby, "@helium eight").await;
    let asked = interaction(&helium.bot.frame_of("message.invoke").await);
    s.say(&s.ben, &s.lobby, "nine, said later").await;

    let page = s.page(&helium, &asked, "").await;
    assert_eq!(texts(&page), ["@helium eight", "seven", "@krypton six", "five", "@helium four", "three", "one"]);
    assert_eq!((&page["more"], &page["repliedTo"]), (&json!(false), &Value::Null));
    assert_eq!(page["messages"][0]["id"], source);
    let messages = page["messages"].as_array().unwrap();
    let authors: Vec<(&str, &str, &str)> = messages
        .iter()
        .map(|message| {
            let author = &message["author"];
            (author["kind"].as_str().unwrap(), author["name"].as_str().unwrap(), author["handle"].as_str().unwrap())
        })
        .collect();
    assert_eq!(
        authors,
        [
            ("member", "Ada", "ada"), ("bot", "Krypton", "krypton"), ("member", "Ada", "ada"), ("self", "Helium", "helium"),
            ("member", "Ada", "ada"), ("member", "Ada", "ada"), ("member", "Ben", "ben")
        ]
    );
    assert_eq!(messages[0]["author"]["id"], messages[2]["author"]["id"], "one member has one id");
    assert!(messages[5]["editedAt"].is_string() && messages[6]["editedAt"].is_null());
    assert_eq!(messages[3]["replyTo"], messages[4]["id"]);
    let whole = page.to_string();
    for account in [&s.ada.id, &s.ben.id, &helium.author, &krypton.author] {
        assert!(!whole.contains(account.as_str()), "no account's id is shown");
    }

    // The same, page by page.
    let mut seen = Vec::new();
    let mut before = String::new();
    loop {
        let page = s.page(&helium, &asked, &format!("?limit=3{before}")).await;
        seen.extend(texts(&page).into_iter().map(str::to_string));
        let last = page["messages"].as_array().unwrap().last().unwrap()["id"].as_str().unwrap().to_string();
        before = format!("&before={last}");
        if page["more"] == false {
            break;
        }
    }
    assert_eq!(seen, texts(&page));

    // A message read and then deleted is still a place to go on from.
    let five = messages[3]["id"].as_str().unwrap();
    assert_eq!(s.delete(&s.ada, five).await.status, 204);
    assert_eq!(texts(&s.page(&helium, &asked, &format!("?limit=1&before={five}")).await), ["@helium four"]);

    for bad in ["?limit=0", "?limit=101", "?limit=x", "?before=x"] {
        assert_eq!(s.read(&helium.token, &asked, &format!("messages{bad}")).await.status, 400, "{bad}");
    }
}

#[tokio::test]
async fn one_answer_is_shown_two_hundred_messages_and_no_more() {
    let s = Scene::new().await;
    let mut helium = s.talker("helium", TALKS).await;
    let mut db = s.server.database();
    let rows = db.transaction().unwrap();
    for at in 0..230u64 {
        rows.execute(
            "INSERT INTO \"Messages\" (\"Id\", \"ChannelId\", \"AuthorId\", \"IsSystem\", \"Content\", \"CreatedAt\") VALUES (?1, ?2, ?3, 0, ?4, ?5)",
            params![Id::random(), id(&s.lobby), id(&s.ben.id), format!("m{at}"), Timestamp::now().minus(Duration::from_secs(1000 - at))],
        )
        .unwrap();
    }
    rows.commit().unwrap();
    let asked = s.ask(&mut helium, "@helium sum it up").await;

    let first = s.page(&helium, &asked, "?limit=100").await;
    assert_eq!((texts(&first).len(), &first["more"]), (100, &json!(true)));
    let last = first["messages"][99]["id"].as_str().unwrap().to_string();
    let second = s.page(&helium, &asked, &format!("?limit=100&before={last}")).await;
    assert_eq!((texts(&second).len(), &second["more"]), (100, &json!(false)), "two hundred have been shown");
    assert_eq!(texts(&second)[99], "m31");
    let last = second["messages"][99]["id"].as_str().unwrap();
    let third = s.page(&helium, &asked, &format!("?before={last}")).await;
    assert_eq!((texts(&third).len(), &third["more"]), (0, &json!(false)));
    // What was shown may be asked for again.
    assert_eq!(s.page(&helium, &asked, "?limit=100").await, first);
}

#[tokio::test]
async fn without_history_read_the_bot_is_shown_the_calling_message_and_the_one_it_replies_to() {
    let s = Scene::new().await;
    let mut helium = s.talker("helium", &["mentions.respond"]).await;
    let file = s.upload(&s.ben, Form::new().file("file", "a.png", "image/png", PNG)).await;
    s.send(&s.ben, &s.lobby, json!({ "content": "one", "attachmentIds": [file] })).await;
    let picture = s.upload(&s.ben, Form::new().file("file", "b.png", "image/png", PNG)).await;
    let parent = s.send(&s.ben, &s.lobby, json!({ "content": "two", "attachmentIds": [picture] })).await;
    s.say(&s.ben, &s.lobby, "three").await;

    let source = s.send(&s.ada, &s.lobby, json!({ "content": "@helium what is it?", "replyToMessageId": parent })).await;
    let asked = interaction(&helium.bot.frame_of("message.invoke").await);

    let page = s.page(&helium, &asked, "").await;
    assert_eq!(texts(&page), ["@helium what is it?", "two"]);
    assert_eq!((&page["more"], &page["repliedTo"]["id"]), (&json!(false), &json!(parent)));
    let first = s.page(&helium, &asked, "?limit=1").await;
    assert_eq!((texts(&first), &first["more"]), (vec!["@helium what is it?"], &json!(true)));
    assert_eq!(texts(&s.page(&helium, &asked, &format!("?before={source}")).await), ["two"]);
    assert_eq!(texts(&s.page(&helium, &asked, &format!("?before={parent}")).await), Vec::<&str>::new());
    assert_eq!(s.read(&helium.token, &asked, &format!("attachments/{picture}")).await.status, 200);
    assert_eq!(s.read(&helium.token, &asked, &format!("attachments/{file}")).await.status, 404);
}

#[tokio::test]
async fn a_command_of_a_bot_that_reads_has_five_minutes_and_reads_what_was_there_when_it_was_accepted() {
    let s = Scene::new().await;
    let invoke = async |talker: &mut Talker, request: &str| -> Value {
        let accepted = call(
            &s.ada.client,
            Method::POST,
            &format!("/api/channels/{}/commands", s.lobby),
            &s.orbit,
            Some(json!({ "installationId": talker.installation, "name": "status", "args": {}, "requestId": request })),
        )
        .await;
        assert_eq!(accepted.status, 202, "{}", accepted.text());
        talker.bot.frame_of("command.invoke").await
    };
    let mut helium = s.talker("helium", &["commands.respond", "history.read"]).await;
    let mut krypton = s.talker("krypton", &["commands.respond", "mentions.respond"]).await;
    s.say(&s.ben, &s.lobby, "before").await;

    let frame = invoke(&mut helium, "r1").await;
    assert!(frame["ttlMs"].as_u64().unwrap() > 290_000, "{frame}");
    s.say(&s.ben, &s.lobby, "after").await;
    let page = s.page(&helium, &interaction(&frame), "").await;
    assert_eq!((texts(&page), &page["repliedTo"]), (vec!["before"], &Value::Null));

    let frame = invoke(&mut krypton, "r2").await;
    assert!(frame["ttlMs"].as_u64().unwrap() <= 15_000, "{frame}");
    let refused = s.read(&krypton.token, &interaction(&frame), "messages").await;
    assert_eq!((refused.status.as_u16(), code_of(&refused)), (403, "not_permitted".to_string()));
}

#[tokio::test]
async fn nothing_of_another_channel_of_a_private_conversation_or_of_nobodys_is_reached_by_its_id() {
    let s = Scene::new().await;
    let mut helium = s.talker("helium", TALKS).await;
    let mut krypton = s.talker("krypton", TALKS).await;
    let picture = |name: &str| Form::new().file("file", name, "image/png", PNG);
    // Ada wrote all of these, and Ada calls the bot.
    let in_secret = s.upload(&s.ada, picture("secret.png")).await;
    let secret = s.send(&s.ada, &s.secret, json!({ "content": "secret", "attachmentIds": [in_secret] })).await;
    let in_other = s.upload(&s.ada, picture("other.png")).await;
    let other = s.send(&s.ada, &s.other, json!({ "content": "other", "attachmentIds": [in_other] })).await;
    let in_private = s.upload(&s.ada, picture("private.png")).await;
    let opened = s.ada.client.post_json("/api/social/conversations", &json!({ "userId": s.ben.id })).await.json::<Value>();
    let conversation = opened["id"].as_str().unwrap();
    let private = s
        .ada
        .client
        .post_json(&format!("/api/social/conversations/{conversation}/messages"), &json!({ "content": "private", "attachmentIds": [in_private] }))
        .await;
    assert_eq!(private.status, 201, "{}", private.text());
    let private = private.json::<Value>()["id"].as_str().unwrap().to_string();
    let unposted = s.upload(&s.ada, picture("unposted.png")).await;
    let here = s.upload(&s.ada, picture("here.png")).await;
    s.send(&s.ada, &s.lobby, json!({ "content": "here", "attachmentIds": [here] })).await;

    let asked = s.ask(&mut helium, "@helium hello").await;
    for before in [&secret, &other, &private, &Id::random().to_string()] {
        assert_eq!(s.read(&helium.token, &asked, &format!("messages?before={before}")).await.status, 400);
    }
    let files = [&in_secret, &in_other, &in_private, &unposted, &secret, &Id::random().to_string()];
    for file in files {
        let refused = s.read(&helium.token, &asked, &format!("attachments/{file}")).await;
        assert_eq!(refused.status, 404, "{}", refused.text());
    }
    // A file of the channel is in reach once its message was read.
    assert_eq!(s.read(&helium.token, &asked, &format!("attachments/{here}")).await.status, 404);
    assert_eq!(texts(&s.page(&helium, &asked, "").await), ["@helium hello", "here"]);
    assert_eq!(s.read(&helium.token, &asked, &format!("attachments/{here}")).await.status, 200);
    for file in files {
        assert_eq!(s.read(&helium.token, &asked, &format!("attachments/{file}")).await.status, 404);
    }

    // What another interaction may read, this one may not.
    s.say(&s.ada, &s.secret, "@helium and here?").await;
    let elsewhere = interaction(&helium.bot.frame_of("message.invoke").await);
    assert_eq!(texts(&s.page(&helium, &elsewhere, "").await), ["@helium and here?", "secret"]);
    assert_eq!(s.read(&helium.token, &elsewhere, &format!("attachments/{in_secret}")).await.status, 200);
    assert_eq!(s.read(&helium.token, &asked, &format!("attachments/{in_secret}")).await.status, 404);
    assert_eq!(s.read(&helium.token, &elsewhere, &format!("attachments/{here}")).await.status, 404);

    // Another bot has nothing to do with it, and neither has a member.
    for path in ["messages".to_string(), format!("attachments/{here}")] {
        assert_eq!(s.read(&krypton.token, &asked, &path).await.status, 404);
        assert_eq!(s.ada.client.get(&format!("/api/bot/interactions/{asked}/{path}")).await.status, 401);
        assert_eq!(s.read("nonsense", &asked, &path).await.status, 401);
        assert_eq!(s.read(&helium.token, "nonsense", &path).await.status, 404);
        assert_eq!(s.read(&helium.token, &Id::random().to_string(), &path).await.status, 404);
    }
    assert!(calls(&mut krypton.bot).await.is_empty());
}

#[tokio::test]
async fn nothing_is_readable_once_the_answer_can_no_longer_be_given() {
    let s = Scene::new().await;
    let mut helium = s.talker("helium", TALKS).await;
    let file = s.upload(&s.ada, Form::new().file("file", "a.png", "image/png", PNG)).await;
    s.send(&s.ada, &s.lobby, json!({ "content": "a picture", "attachmentIds": [file] })).await;
    // Both routes work, and then both say `status` and `code`.
    let open = async |helium: &Talker, asked: &str| {
        assert!(texts(&s.page(helium, asked, "").await).contains(&"a picture"));
        assert_eq!(s.read(&helium.token, asked, &format!("attachments/{file}")).await.status, 200);
    };
    let shut = async |helium: &Talker, asked: &str, status: u16, code: &str| {
        for path in ["messages".to_string(), format!("attachments/{file}")] {
            let refused = s.read(&helium.token, asked, &path).await;
            assert_eq!((refused.status.as_u16(), code_of(&refused)), (status, code.to_string()), "{path}: {}", refused.text());
            assert_eq!(refused.header("cache-control"), Some("no-store"));
        }
    };

    let asked = s.ask(&mut helium, "@helium one").await;
    open(&helium, &asked).await;
    message_of(&reply(&mut helium.bot, &asked, "One.").await);
    shut(&helium, &asked, 410, "interaction_ended").await;

    let asked = s.ask(&mut helium, "@helium two").await;
    open(&helium, &asked).await;
    decline(&mut helium.bot, &asked).await;
    shut(&helium, &asked, 410, "interaction_ended").await;

    // The message that called it is deleted.
    let mut hub = s.hub(&s.ada).await;
    let source = s.say(&s.ada, &s.lobby, "@helium three").await;
    let asked = interaction(&helium.bot.frame_of("message.invoke").await);
    open(&helium, &asked).await;
    assert_eq!(s.delete(&s.ada, &source).await.status, 204);
    shut(&helium, &asked, 410, "interaction_ended").await;
    let ends = told(&mut hub, "CommandFinished", QUIET).await;
    assert_eq!((ends.len(), &ends[0]["outcome"]), (1, &json!("invalid")), "{ends:?}");
    assert_eq!(reply(&mut helium.bot, &asked, "Three.").await["code"], "access_revoked");

    // The channel is no longer one it may be called in.
    let asked = s.ask(&mut helium, "@helium four").await;
    open(&helium, &asked).await;
    s.select(&helium.app, &[&s.secret]).await;
    shut(&helium, &asked, 410, "interaction_ended").await;
    s.select(&helium.app, &[&s.lobby, &s.secret]).await;
    shut(&helium, &asked, 410, "interaction_ended").await;

    // The one who asked no longer sees the channel, or may not write in it.
    for deny in [VIEW_CHANNEL, SEND_MESSAGES] {
        let asked = s.ask(&mut helium, "@helium five").await;
        open(&helium, &asked).await;
        s.override_for(&s.lobby, &s.ada, 0, deny);
        shut(&helium, &asked, 410, "interaction_ended").await;
        s.override_for(&s.lobby, &s.ada, 0, 0);
        shut(&helium, &asked, 410, "interaction_ended").await;
    }

    // A new credential: the old one opens nothing, the new one no old call.
    let asked = s.ask(&mut helium, "@helium six").await;
    open(&helium, &asked).await;
    let rotated = s.cockpit(Method::POST, &format!("/api/cockpit/bots/{}/credential", helium.app), None).await;
    assert_eq!(rotated.status, 200, "{}", rotated.text());
    let refused = s.read(&helium.token, &asked, "messages").await;
    assert_eq!((refused.status.as_u16(), refused.header("www-authenticate").is_some()), (401, true));
    helium.token = rotated.json::<Value>()["token"].as_str().unwrap().to_string();
    shut(&helium, &asked, 410, "interaction_ended").await;
    helium.bot = BotClient::connect(s.server.address(), &helium.token).await;

    // The bot is disabled, and enabled again.
    let asked = s.ask(&mut helium, "@helium seven").await;
    open(&helium, &asked).await;
    for enabled in [false, true] {
        let path = format!("/api/cockpit/bots/{}", helium.app);
        assert_eq!(s.cockpit(Method::PATCH, &path, Some(json!({ "enabled": enabled }))).await.status, 200);
        if enabled {
            shut(&helium, &asked, 410, "interaction_ended").await;
        } else {
            shut(&helium, &asked, 403, "bot_disabled").await;
        }
    }
    helium.bot = BotClient::connect(s.server.address(), &helium.token).await;

    // The server is rid of it.
    let asked = s.ask(&mut helium, "@helium eight").await;
    open(&helium, &asked).await;
    let removed = call(&s.maya.client, Method::DELETE, &format!("/api/admin/bots/{}", helium.app), &s.orbit, None).await;
    assert_eq!(removed.status, 204, "{}", removed.text());
    shut(&helium, &asked, 410, "interaction_ended").await;
}

#[tokio::test]
async fn nothing_is_readable_after_the_window_whoever_has_noticed_that_it_is_over() {
    let s = Scene::with(&[MANY, ("Testing__BotCallWindowMs", "1200")]).await;
    let mut helium = s.talker("helium", TALKS).await;
    let asked = s.ask(&mut helium, "@helium hello").await;
    assert_eq!(texts(&s.page(&helium, &asked, "").await), ["@helium hello"]);
    tokio::time::sleep(Duration::from_millis(1300)).await;
    let refused = s.read(&helium.token, &asked, "messages").await;
    assert_eq!((refused.status.as_u16(), code_of(&refused)), (410, "interaction_ended".to_string()));
    let state = s.total("SELECT \"State\" FROM \"BotInteractions\"");
    assert_eq!(state, 0, "the row is still pending: no worker runs in this test");
}

#[tokio::test]
async fn a_revision_the_owner_has_not_accepted_gives_nothing_and_one_that_asks_for_less_takes_at_once() {
    let s = Scene::new().await;
    let Talker { app, token, mut bot, .. } = s.talker("helium", &["mentions.respond"]).await;
    let revise = async |version: &str, permissions: &[&str]| {
        let path = format!("/api/cockpit/bots/{app}/revisions");
        let approved = s.cockpit(Method::POST, &path, Some(json!({ "manifest": manifest("helium", version, permissions) }))).await;
        assert_eq!(approved.status, 200, "{}", approved.text());
    };
    s.say(&s.ben, &s.lobby, "one").await;
    s.say(&s.ben, &s.lobby, "two").await;

    revise("1.1.0", TALKS).await;
    s.say(&s.ada, &s.lobby, "@helium hello").await;
    let frame = bot.frame_of("message.invoke").await;
    assert_eq!(frame["manifestVersion"], "1.0.0", "the one the owner accepted");
    let page = s.read(&token, &interaction(&frame), "messages").await.json::<Value>();
    assert_eq!(texts(&page), ["@helium hello"]);

    revise("1.2.0", &["commands.respond"]).await;
    s.say(&s.ada, &s.lobby, "@helium hello again").await;
    assert!(calls(&mut bot).await.is_empty(), "the current revision does not answer people");
}
// ---------------------------------------------------------------------------
// Files

#[tokio::test]
async fn a_file_is_sent_as_it_is_and_a_smaller_picture_of_it_when_that_is_asked_for() {
    let s = Scene::with(&[MANY, DISK, ("Testing__BotReadBytes", "60")]).await;
    let mut helium = s.talker("helium", TALKS).await;
    let film = s.upload(&s.ada, Form::new().file("file", "film.mp4", "video/mp4", MP4).file("poster", "p.jpg", "image/jpeg", JPEG)).await;
    let source = s.send(&s.ada, &s.lobby, json!({ "content": "@helium look", "attachmentIds": [film] })).await;
    let asked = interaction(&helium.bot.frame_of("message.invoke").await);

    let page = s.page(&helium, &asked, "").await;
    assert_eq!(page["messages"][0]["id"], source);
    assert_eq!(
        page["messages"][0]["attachments"],
        json!([{ "id": film, "name": "film.mp4", "type": "video/mp4", "size": MP4.len(), "width": null, "height": null }])
    );
    let path = format!("attachments/{film}");
    let whole = s.read(&helium.token, &asked, &path).await;
    assert_eq!((whole.status.as_u16(), &whole.body[..]), (200, MP4));
    assert_eq!(whole.header("content-type"), Some("video/mp4"));
    assert_eq!(whole.header("content-length"), Some(MP4.len().to_string().as_str()));
    assert_eq!((whole.header("cache-control"), whole.header("x-content-type-options")), (Some("no-store"), Some("nosniff")));
    let still = s.read(&helium.token, &asked, &format!("{path}?preview=1")).await;
    assert_eq!((still.header("content-type"), &still.body[..]), (Some("image/jpeg"), JPEG));
    assert_eq!(s.read(&helium.token, &asked, &format!("{path}?preview=x")).await.status, 400);

    // Sixty bytes are what this instance sends for one answer.
    let mut sent = MP4.len() + JPEG.len();
    while sent + MP4.len() <= 60 {
        assert_eq!(s.read(&helium.token, &asked, &path).await.status, 200);
        sent += MP4.len();
    }
    let refused = s.read(&helium.token, &asked, &path).await;
    assert_eq!((refused.status.as_u16(), code_of(&refused)), (413, "attachment_limit".to_string()));
    let next = s.send(&s.ada, &s.lobby, json!({ "content": "@helium and now?" })).await;
    let frame = helium.bot.frame_of("message.invoke").await;
    assert_eq!(frame["messageId"], next);
    s.page(&helium, &interaction(&frame), "").await;
    assert_eq!(s.read(&helium.token, &interaction(&frame), &path).await.status, 200, "another answer has its own");

    // Nothing that was read is in the log.
    let log = s.server.log().join("\n");
    assert!(log.contains(&asked), "the request is");
    for secret in ["film.mp4", "@helium look", &helium.token] {
        assert!(!log.contains(secret), "{secret}");
    }
}

#[tokio::test]
async fn a_file_in_a_bucket_is_sent_by_the_instance_without_a_word_of_the_bucket() {
    let fake = FakeS3::start().await;
    let s = Scene::with(&[
        MANY,
        DISK,
        ("Storage__Provider", "S3"),
        ("Storage__Endpoint", fake.endpoint.as_str()),
        ("Storage__AccessKey", ACCESS_KEY),
        ("Storage__SecretKey", SECRET_KEY),
        ("Storage__Bucket", "uploads"),
    ])
    .await;
    let mut helium = s.talker("helium", TALKS).await;
    let picture = s.upload(&s.ada, Form::new().file("file", "a.png", "image/png", PNG)).await;
    s.send(&s.ada, &s.lobby, json!({ "content": "@helium look", "attachmentIds": [picture] })).await;
    let asked = interaction(&helium.bot.frame_of("message.invoke").await);

    let sent = s.read(&helium.token, &asked, &format!("attachments/{picture}")).await;

    assert_eq!((sent.status.as_u16(), &sent.body[..]), (200, PNG));
    let port = fake.endpoint.rsplit(':').next().unwrap();
    for (name, value) in &sent.headers {
        assert!(name != "location" && !value.to_str().unwrap_or_default().contains(port), "{name}");
    }
}

#[tokio::test]
async fn a_file_that_is_still_being_sent_is_cut_off_when_the_answer_is_given() {
    let s = Scene::new().await;
    let mut helium = s.talker("helium", TALKS).await;
    let picture = s.upload(&s.ada, Form::new().file("file", "a.png", "image/png", PNG)).await;
    // More than the sockets between the two can hold.
    const SIZE: u64 = 96 * 1024 * 1024;
    let key: String = s
        .server
        .database()
        .query_row("SELECT \"ObjectKey\" FROM \"ImageAttachments\" WHERE \"Id\" = ?1", [id(&picture)], |row| row.get(0))
        .unwrap();
    let stored = std::fs::OpenOptions::new().write(true).open(s.server.folder().join("files").join(key)).unwrap();
    stored.set_len(SIZE).unwrap();
    s.send(&s.ada, &s.lobby, json!({ "content": "@helium look", "attachmentIds": [picture] })).await;
    let asked = interaction(&helium.bot.frame_of("message.invoke").await);

    let mut socket = TcpStream::connect(s.server.address()).await.unwrap();
    let request = format!(
        "GET /api/bot/interactions/{asked}/attachments/{picture} HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\nConnection: close\r\n\r\n",
        helium.token
    );
    socket.write_all(request.as_bytes()).await.unwrap();
    let mut chunk = vec![0; 64 * 1024];
    let read = socket.read(&mut chunk).await.unwrap();
    assert!(chunk[..read].starts_with(b"HTTP/1.1 200"), "{}", String::from_utf8_lossy(&chunk[..read.min(200)]));
    let mut sent = read as u64;
    message_of(&reply(&mut helium.bot, &asked, "Nice.").await);

    let started = Instant::now();
    loop {
        match tokio::time::timeout(Duration::from_secs(10), socket.read(&mut chunk)).await.expect("the transfer ends") {
            Ok(0) | Err(_) => break,
            Ok(read) => sent += read as u64,
        }
    }
    assert!(sent < SIZE, "{sent} bytes came, in {:?} after the answer", started.elapsed());
}

// ---------------------------------------------------------------------------
// Limits, and what the clients are shown

#[tokio::test]
async fn reads_have_a_rate_of_their_own_and_wrong_credentials_are_counted_with_the_gateways() {
    let s = Scene::with(&[MANY, ("Testing__BotReadRate", "3")]).await;
    let mut helium = s.talker("helium", TALKS).await;
    let mut krypton = s.talker("krypton", TALKS).await;
    let asked = s.ask(&mut helium, "@helium hello").await;
    for _ in 0..3 {
        s.page(&helium, &asked, "").await;
    }
    let refused = s.read(&helium.token, &asked, "messages").await;
    assert_eq!((refused.status.as_u16(), code_of(&refused)), (429, "rate_limited".to_string()));
    let wait: u64 = refused.header("retry-after").unwrap().parse().unwrap();
    assert!((1..=60).contains(&wait), "{wait}");
    // The other bot has its own, and the answer is not held up.
    let other = s.ask(&mut krypton, "@krypton hello").await;
    s.page(&krypton, &other, "").await;
    message_of(&reply(&mut helium.bot, &asked, "Hello.").await);

    // Thirty failures close the gateway to the address, and the reads with it.
    for n in 0..30 {
        assert_eq!(s.read(&format!("unknown-token-{n}"), &other, "messages").await.status, 401);
    }
    assert_eq!(s.read(&krypton.token, &other, "messages").await.status, 429);
    assert_eq!(BotClient::refused(s.server.address(), Some(&format!("Bearer {}", krypton.token))).await.status, 429);
}

#[tokio::test]
async fn the_channel_lists_the_bots_that_can_be_called_and_the_card_says_what_they_read() {
    let s = Scene::with(&[MANY, ("Testing__BotOfflineGraceMs", "100")]).await;
    let helium = s.talker("helium", TALKS).await;
    let krypton = s.talker_in("krypton", &["commands.respond", "mentions.respond"], &[&s.lobby]).await;
    let xenon = s.talker_in("xenon", &["commands.respond"], &[&s.lobby]).await;
    let listed = async |who: &Person, channel: &str| -> Value {
        let response = call(&who.client, Method::GET, &format!("/api/channels/{channel}/commands"), &s.orbit, None).await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json()
    };
    let entry = |talker: &Talker, name: &str, mentions: bool, reads: bool, online: bool| {
        json!({
            "installationId": talker.installation, "name": name, "slug": name.to_lowercase(), "authorId": talker.author,
            "mentions": mentions, "readsHistory": reads, "online": online
        })
    };

    let listing = listed(&s.ada, &s.lobby).await;
    assert_eq!(
        listing["bots"],
        json!([entry(&helium, "Helium", true, true, true), entry(&krypton, "Krypton", true, false, true), entry(&xenon, "Xenon", false, false, true)])
    );
    assert_eq!(listing["commands"].as_array().unwrap().len(), 2);
    assert_eq!(listed(&s.ada, &s.quiet).await["bots"], json!([entry(&helium, "Helium", true, true, true)]));
    assert_eq!(listed(&s.ada, &s.other).await, json!({ "commands": [], "bots": [] }));

    // One whose worker has gone is listed as such, without its commands.
    krypton.bot.hang_up().await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    let listing = listed(&s.ada, &s.lobby).await;
    assert_eq!((&listing["bots"][1]["slug"], &listing["bots"][1]["online"]), (&json!("krypton"), &json!(false)));
    assert_eq!(listing["commands"].as_array().unwrap().len(), 1);

    // Somebody who may not write there can call nobody.
    s.override_for(&s.lobby, &s.ben, 0, SEND_MESSAGES);
    assert_eq!(listed(&s.ben, &s.lobby).await, json!({ "commands": [], "bots": [] }));

    for (talker, mentions, reads) in [(&helium.author, true, true), (&xenon.author, false, false)] {
        let card = s.ada.client.get(&format!("/api/integrations/{talker}")).await.json::<Value>();
        assert_eq!((&card["mentions"], &card["readsHistory"]), (&json!(mentions), &json!(reads)), "{card}");
    }
    let removed = call(&s.maya.client, Method::DELETE, &format!("/api/admin/bots/{}", helium.app), &s.orbit, None).await;
    assert_eq!(removed.status, 204, "{}", removed.text());
}
