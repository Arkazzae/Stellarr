//! What a worker answers an invocation with: `interaction.reply` and
//! `interaction.decline`, and what each does to the channel, the slow-mode
//! time, the invoker's connections and the row (`sdk/BOT-CONTRACT.md`,
//! section 4 points 4, 5 and 7, *Revocation*, and section 5).
//!
//! The expiry of a window and of a receipt is made by writing the row's own
//! times into the past: the window is 15 seconds and the receipt five
//! minutes, and no setting shortens them. What ends an interaction without an
//! answer (the timer, the watcher, the grant changes) is another package's.

use std::time::Duration;

use aws_lc_rs::digest::{SHA256, digest};
use http::Method;
use rusqlite::params;
use serde_json::{Value, json};
use stellarr_api::values::{Id, Timestamp};

use crate::support::{BotClient, Client, HubClient, Person, Request, Response, Server, TempDir};

const COOKIE: &str = "stellarr-dev-session";
const SERVER_HEADER: &str = "X-Stellarr-Server";
const OPERATOR_URL: &str = "https://dice.example";
const MANAGE_MESSAGES: i64 = 1 << 4;
const SEND_MESSAGES: i64 = 1 << 9;
const VIEW_CHANNEL: i64 = 1 << 14;
const MENTION_EVERYONE: i64 = 1 << 17;
/// More invocations in ten seconds than the contract lets one member make.
const MANY: (&str, &str) = ("Testing__BotInvocationRate", "1000");
const LINK_PREVIEWS: (&str, &str) = ("Testing__Workers", "link-previews");

/// Dice, with `rzut` (a required `dice`) and `status` (none).
fn dice(slug: &str) -> String {
    json!({
        "protocol": 1, "id": slug, "version": "1.0.0", "name": "Dice",
        "description": "Roll dice in a selected channel.",
        "author": { "name": "Dice Club", "url": OPERATOR_URL },
        "permissions": ["commands.respond"],
        "commands": [
            { "name": "rzut", "description": "Roll dice, for example 2d6.", "options": [
                { "name": "dice", "description": "Dice expression", "type": "string", "required": true } ] },
            { "name": "status", "description": "Say how the dice are.", "options": [] }
        ]
    })
    .to_string()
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

/// An instance with its owner; `maya`, who owns Orbit; `ada`, `ben` and `cleo`,
/// members of it, `cleo` with `manageMessages`.
struct Scene {
    server: Server,
    owner: Person,
    maya: Person,
    ada: Person,
    ben: Person,
    cleo: Person,
    orbit: String,
    /// Channels of Orbit: `games`, which the installation selects; `lounge`,
    /// which it does not; `quiet`, selected and in slow mode (30 seconds); and
    /// `secret`, selected, which only `ada` and the owner may see.
    games: String,
    lounge: String,
    quiet: String,
    secret: String,
}

/// A bot admitted, paired by its worker's connection and installed on Orbit in
/// `games`, `quiet` and `secret`.
struct Play {
    app: String,
    token: String,
    installation: String,
    bot: BotClient,
}

/// A row of `BotInteractions`.
#[derive(Debug)]
struct Row {
    state: i64,
    message: Option<String>,
    reply_digest: Option<String>,
    arguments_digest: String,
    reason: Option<String>,
    ended: bool,
}

fn add_channel(server: &Server, server_id: &str, name: &str, slow_mode: i64) -> String {
    let made = Id::random();
    server
        .database()
        .execute(
            "INSERT INTO \"Channels\" (\"Id\", \"ServerId\", \"Name\", \"Kind\", \"Position\", \"Topic\", \"SlowModeSeconds\", \"HideAfterInactivityHours\", \"UserLimit\", \"SectionId\")
             VALUES (?1, ?2, ?3, 0, 40, '', ?4, 0, 0, NULL)",
            params![made, id(server_id), name, slow_mode],
        )
        .unwrap();
    made.to_string()
}

/// A role of the server with the permissions given, and nobody in it.
fn make_role(server: &Server, server_id: &str, permissions: i64) -> Id {
    let connection = server.database();
    let role = Id::random();
    connection
        .execute(
            "UPDATE \"ServerRoles\" SET \"Position\" = \"Position\" + 1 WHERE \"ServerId\" = ?1 AND \"IsSystem\" = 1 AND \"IsOwner\" = 0",
            [id(server_id)],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO \"ServerRoles\" (\"Id\", \"ServerId\", \"Name\", \"Color\", \"Permissions\", \"Position\", \"IsSystem\", \"IsOwner\")
             VALUES (?1, ?2, ?4, '#62ad78', ?3, 1, 0, 0)",
            params![role, id(server_id), permissions, format!("Role {role}")],
        )
        .unwrap();
    role
}

/// The person holds the role.
fn assign(server: &Server, server_id: &str, person: &Person, role: Id) {
    let connection = server.database();
    connection
        .execute(
            "INSERT INTO \"ServerMemberRoles\" (\"ServerId\", \"UserId\", \"RoleId\") VALUES (?1, ?2, ?3)",
            params![id(server_id), id(&person.id), role],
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
        let made = maya.client.post_json("/api/servers", &json!({ "name": "Orbit" })).await;
        assert_eq!(made.status, 201, "{}", made.text());
        let orbit = made.json::<Value>()["id"].as_str().unwrap().to_string();
        let invite = call(&maya.client, Method::POST, "/api/admin/invites", &orbit, Some(json!({}))).await;
        assert_eq!(invite.status, 201, "{}", invite.text());
        let code = invite.json::<Value>()["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
        for member in [&ada, &ben, &cleo] {
            let joined = member.client.post_json(&format!("/api/invites/{code}/join"), &json!({})).await;
            assert_eq!(joined.status, 200, "{}", joined.text());
        }
        let moderators = make_role(&server, &orbit, MANAGE_MESSAGES);
        assign(&server, &orbit, &cleo, moderators);
        let games = add_channel(&server, &orbit, "games", 0);
        let lounge = add_channel(&server, &orbit, "lounge", 0);
        let quiet = add_channel(&server, &orbit, "quiet", 30);
        let secret = add_channel(&server, &orbit, "secret", 0);
        // `secret` is hidden from the base role; `ada` is let in by an override of
        // her own, and no role or override names the bot.
        let base: Id = server
            .database()
            .query_row(
                "SELECT \"Id\" FROM \"ServerRoles\" WHERE \"ServerId\" = ?1 AND \"IsSystem\" = 1 AND \"IsOwner\" = 0",
                [id(&orbit)],
                |row| row.get(0),
            )
            .unwrap();
        server
            .database()
            .execute(
                "INSERT INTO \"PermissionOverrides\" (\"Id\", \"ServerId\", \"TargetType\", \"TargetId\", \"RoleId\", \"AllowMask\", \"DenyMask\")
                 VALUES (?1, ?2, 0, ?3, ?4, 0, ?5)",
                params![Id::random(), id(&orbit), id(&secret), base, VIEW_CHANNEL],
            )
            .unwrap();
        override_for(&server, &orbit, &secret, &ada, VIEW_CHANNEL | SEND_MESSAGES, 0);
        Scene { server, owner, maya, ada, ben, cleo, orbit, games, lounge, quiet, secret }
    }

    fn address(&self) -> std::net::SocketAddr {
        self.server.address()
    }

    async fn cockpit(&self, method: Method, path: &str, body: Option<Value>) -> Response {
        let mut request = Request::new(method, path);
        if let Some(body) = body {
            request = request.json(&body);
        }
        self.owner.client.send(request).await
    }

    /// Admits `text` in Cockpit and connects its worker, which pairs it.
    async fn admit(&self, text: &str) -> (String, String, BotClient) {
        let response = self
            .cockpit(
                Method::POST,
                "/api/cockpit/bots",
                Some(json!({ "manifest": text, "operator": { "name": "Dice Club", "url": OPERATOR_URL } })),
            )
            .await;
        assert_eq!(response.status, 201, "{}", response.text());
        let answer = response.json::<Value>();
        let (app, token) = (answer["bot"]["id"].as_str().unwrap().to_string(), answer["token"].as_str().unwrap().to_string());
        let bot = BotClient::connect(self.address(), &token).await;
        (app, token, bot)
    }

    /// Dice, installed in `games`, `quiet` and `secret`.
    async fn play(&self) -> Play {
        let (app, token, bot) = self.admit(&dice("dice")).await;
        let installation = self.install(&app, &[&self.games, &self.quiet, &self.secret]).await;
        Play { app, token, installation, bot }
    }

    async fn install(&self, app: &str, channels: &[&str]) -> String {
        let response = call(
            &self.maya.client,
            Method::POST,
            &format!("/api/admin/bots/{app}/install"),
            &self.orbit,
            Some(json!({ "channelIds": channels })),
        )
        .await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json::<Value>()["installation"]["id"].as_str().unwrap().to_string()
    }

    /// An invocation of `rzut`, which must be accepted: the interaction's id.
    async fn roll(&self, play: &Play, who: &Person, channel: &str, request: &str) -> String {
        let response = self.invoke(play, who, channel, "rzut", json!({ "dice": "2d6" }), request).await;
        assert_eq!(response.status, 202, "{}", response.text());
        response.json::<Value>()["interactionId"].as_str().unwrap().to_string()
    }

    async fn invoke(&self, play: &Play, who: &Person, channel: &str, name: &str, args: Value, request: &str) -> Response {
        call(
            &who.client,
            Method::POST,
            &format!("/api/channels/{channel}/commands"),
            &self.orbit,
            Some(json!({ "installationId": play.installation, "name": name, "args": args, "requestId": request })),
        )
        .await
    }

    /// The history of a channel as `who` reads it.
    async fn history(&self, who: &Person, channel: &str) -> Vec<Value> {
        let response = call(&who.client, Method::GET, &format!("/api/channels/{channel}/messages"), &self.orbit, None).await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json::<Value>()["messages"].as_array().unwrap().clone()
    }

    async fn delete(&self, who: &Person, message: &str) -> Response {
        call(&who.client, Method::DELETE, &format!("/api/messages/{message}"), &self.orbit, None).await
    }

    // ---- the database

    fn count(&self, sql: &str, parameter: impl rusqlite::ToSql) -> i64 {
        self.server.database().query_row(sql, [parameter], |row| row.get(0)).unwrap()
    }

    fn total(&self, sql: &str) -> i64 {
        self.server.database().query_row(sql, [], |row| row.get(0)).unwrap()
    }

    /// The messages a bot posted in the channel.
    fn bot_messages(&self, channel: &str) -> i64 {
        self.count(
            "SELECT COUNT(*) FROM \"Messages\" WHERE \"ChannelId\" = ?1 AND \"IntegrationKind\" = 2",
            id(channel),
        )
    }

    fn row(&self, interaction: &str) -> Row {
        self.server
            .database()
            .query_row(
                "SELECT \"State\", \"MessageId\", \"ReplyDigest\", \"ArgumentsDigest\", \"DeclineReason\", \"EndedAt\" IS NOT NULL
                 FROM \"BotInteractions\" WHERE \"Id\" = ?1",
                [id(interaction)],
                |row| {
                    Ok(Row {
                        state: row.get(0)?,
                        message: row.get::<_, Option<Id>>(1)?.map(|message| message.to_string()),
                        reply_digest: row.get(2)?,
                        arguments_digest: row.get(3)?,
                        reason: row.get(4)?,
                        ended: row.get(5)?,
                    })
                },
            )
            .unwrap()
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

    /// Moves the end of the window of a pending interaction into the past.
    fn let_the_window_run_out(&self, interaction: &str) {
        self.server
            .database()
            .execute(
                "UPDATE \"BotInteractions\" SET \"ExpiresAt\" = ?2 WHERE \"Id\" = ?1",
                params![id(interaction), Timestamp::now().minus(Duration::from_secs(1))],
            )
            .unwrap();
    }

    /// Moves the end of an interaction back by `by`, as if it ended earlier.
    fn age_the_end(&self, interaction: &str, by: Duration) {
        self.server
            .database()
            .execute(
                "UPDATE \"BotInteractions\" SET \"EndedAt\" = ?2 WHERE \"Id\" = ?1",
                params![id(interaction), Timestamp::now().minus(by)],
            )
            .unwrap();
    }

    /// A connection of `who` that follows Orbit, quiet.
    async fn hub(&self, who: &Person) -> HubClient {
        let mut hub = HubClient::connect_to(self.address(), &format!("?serverId={}", self.orbit), &cookie(who)).await;
        hub.quiet_for(Duration::from_millis(400)).await;
        hub
    }

    /// Every way of being told that a member has, so that a message that tells
    /// nobody is a result and not an accident of settings.
    fn tell_everything_to(&self, person: &Person) {
        let db = self.server.database();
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

    fn forget_every_notification(&self) {
        self.server.database().execute("DELETE FROM \"UserNotifications\"", []).unwrap();
        self.server.database().execute("DELETE FROM \"NotificationDeliveries\"", []).unwrap();
    }

    fn events_named(&self, name: &str) -> Vec<Value> {
        self.server.events().into_iter().filter(|event| event["name"] == name).collect()
    }

    async fn wait_for_embeds_event(&self, message: &str) {
        for _ in 0..150 {
            if self.events_named("MessageEmbedsUpdated").iter().any(|event| event["payload"]["messageId"] == message) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("a member's message was not unfurled, so the worker does not run");
    }
}

/// What the instance answers a frame of the worker with: the next frame about
/// an interaction.
async fn say(bot: &mut BotClient, frame: Value) -> Value {
    bot.send(&frame).await;
    loop {
        let answer = bot.frame().await;
        if answer["type"].as_str().is_some_and(|kind| kind.starts_with("interaction.")) {
            return answer;
        }
    }
}

async fn reply(bot: &mut BotClient, interaction: &str, text: &str) -> Value {
    say(bot, json!({ "type": "interaction.reply", "interactionId": interaction, "text": text })).await
}

async fn decline(bot: &mut BotClient, interaction: &str, reason: Option<&str>) -> Value {
    let mut frame = json!({ "type": "interaction.decline", "interactionId": interaction });
    if let Some(reason) = reason {
        frame["reason"] = json!(reason);
    }
    say(bot, frame).await
}

fn error_of(answer: &Value) -> String {
    assert_eq!(answer["type"], "interaction.error", "{answer}");
    answer["code"].as_str().unwrap().to_string()
}

fn message_of(answer: &Value) -> String {
    assert_eq!(answer["type"], "interaction.result", "{answer}");
    answer["messageId"].as_str().unwrap_or_else(|| panic!("no messageId: {answer}")).to_string()
}

/// What the instance says of a command's end, without the fields that are the
/// same of each: that it was a command, of which installation and bot.
fn of_a_command(mut body: Value) -> Value {
    let fields = body.as_object_mut().expect("an object");
    assert_eq!(fields.remove("kind"), Some(json!("command")));
    assert_eq!(fields.remove("sourceMessageId"), Some(Value::Null));
    assert_eq!(fields.remove("conversationId"), Some(Value::Null));
    assert!(fields.remove("installationId").is_some_and(|installation| installation.is_string()));
    // Null once the installation is gone.
    let bot = fields.remove("bot").expect("the bot is named");
    assert!(bot.is_null() || bot["slug"].is_string() && bot["name"].is_string() && bot["authorId"].is_string(), "{bot}");
    body
}

/// The `CommandFinished` events among what a connection is told within `wait`.
async fn finished(hub: &mut HubClient, wait: u64) -> Vec<Value> {
    hub.quiet_for(Duration::from_millis(wait))
        .await
        .into_iter()
        .filter(|record| record["name"] == "CommandFinished")
        .map(|record| of_a_command(record["data"].clone()))
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

fn sha256(text: &str) -> String {
    hex(digest(&SHA256, text.as_bytes()).as_ref())
}

// ---------------------------------------------------------------------------
// The acceptance rows

#[tokio::test]
async fn admit_dice_install_on_server_a_in_games_invoke_rzut_2d6_one_invocation_reaches_the_worker_and_one_attributed_reply_appears_in_games_headed_by_who_used_rzut() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let mut hub = s.hub(&s.ada).await;

    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;

    // One invocation reaches the worker, with only the fields of section 5.
    let invoke = p.bot.frame_of("command.invoke").await;
    assert_eq!(invoke["interactionId"], interaction);
    let mut keys: Vec<&str> = invoke.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!(
        keys,
        ["actorId", "args", "channelId", "expiresAt", "installationId", "interactionId", "manifestVersion", "name", "serverId", "ttlMs", "type"]
    );
    assert_eq!(invoke["args"], json!({ "dice": "2d6" }));

    let answer = reply(&mut p.bot, &interaction, "2d6 → 8").await;
    let message = message_of(&answer);
    assert_eq!(answer["interactionId"], interaction);

    // One attributed reply, headed by who used the command.
    let author: String = s
        .server
        .database()
        .query_row("SELECT \"AuthorId\" FROM \"BotInstallations\" WHERE \"Id\" = ?1", [id(&p.installation)], |row| row.get(0))
        .unwrap();
    for reader in [&s.ada, &s.ben] {
        let history = s.history(reader, &s.games).await;
        let replies: Vec<&Value> = history.iter().filter(|stored| stored["integration"]["kind"] == "bot").collect();
        assert_eq!(replies.len(), 1, "{history:?}");
        let stored = replies[0];
        assert_eq!(stored["id"], message);
        assert_eq!(stored["content"], "2d6 → 8");
        assert_eq!(stored["author"]["id"], author.to_lowercase());
        assert_eq!(stored["author"]["displayName"], "Dice");
        assert_eq!(stored["integration"]["command"], "rzut");
        assert_eq!(stored["integration"]["invoker"]["id"], s.ada.id);
    }
    assert_eq!(s.bot_messages(&s.games), 1);

    // The row is answered with the message and a digest of the text.
    let row = s.row(&interaction);
    assert_eq!((row.state, row.message.as_deref()), (1, Some(message.as_str())));
    assert!(row.reply_digest.is_some() && row.ended);
    let told = finished(&mut hub, 500).await;
    assert_eq!(told, [json!({ "interactionId": interaction, "channelId": s.games, "outcome": "answered", "messageId": message, "reason": null })]);
}

#[tokio::test]
async fn try_a_non_owner_install_a_command_in_an_unselected_channel_or_a_forged_destination_management_and_dispatch_are_denied_as_applicable_the_forged_reply_produces_no_message() {
    let s = Scene::new().await;
    let (app, token, bot) = s.admit(&dice("dice")).await;

    // A member who is not the owner installs nothing.
    let refused = call(
        &s.ada.client,
        Method::POST,
        &format!("/api/admin/bots/{app}/install"),
        &s.orbit,
        Some(json!({ "channelIds": [s.games] })),
    )
    .await;
    assert_eq!(refused.status, 403, "{}", refused.text());
    assert_eq!(s.total("SELECT COUNT(*) FROM \"BotInstallations\""), 0);

    let installation = s.install(&app, &[&s.games]).await;
    let mut p = Play { app, token, installation, bot };
    // An unselected channel is not dispatched to.
    let unselected = s.invoke(&p, &s.ada, &s.lounge, "rzut", json!({ "dice": "2d6" }), "r0").await;
    assert_eq!(unselected.status, 404, "{}", unselected.text());
    assert_eq!(s.total("SELECT COUNT(*) FROM \"BotInteractions\""), 0);

    // A forged destination or author is an invalid frame, and stores nothing.
    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    for extra in [("channelId", json!(s.lounge)), ("authorId", json!(s.ada.id)), ("serverId", json!(s.orbit)), ("replyTo", json!(null))] {
        let mut frame = json!({ "type": "interaction.reply", "interactionId": interaction, "text": "forged" });
        frame[extra.0] = extra.1.clone();
        let answer = say(&mut p.bot, frame).await;
        assert_eq!(error_of(&answer), "invalid_reply", "{extra:?}");
    }
    assert_eq!(s.total("SELECT COUNT(*) FROM \"Messages\" WHERE \"IntegrationKind\" IS NOT NULL"), 0);
    assert_eq!(s.row(&interaction).state, 0, "the interaction is still waiting for a proper answer");
}

#[tokio::test]
async fn invoke_in_a_private_channel_the_owner_selected_the_reply_commits_no_role_or_override_names_the_bot() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    // The control: the channel is private.
    assert_eq!(
        call(&s.ben.client, Method::GET, &format!("/api/channels/{}/messages", s.secret), &s.orbit, None).await.status,
        404
    );

    let interaction = s.roll(&p, &s.ada, &s.secret, "r1").await;
    let message = message_of(&reply(&mut p.bot, &interaction, "2d6 → 11").await);

    let history = s.history(&s.ada, &s.secret).await;
    assert_eq!(history.last().unwrap()["id"], message);
    assert_eq!(history.last().unwrap()["integration"]["kind"], "bot");
    assert_eq!(
        call(&s.ben.client, Method::GET, &format!("/api/channels/{}/messages", s.secret), &s.orbit, None).await.status,
        404,
        "the reply opened nothing to those who could not see the channel"
    );
    let author: String = s
        .server
        .database()
        .query_row("SELECT \"AuthorId\" FROM \"BotInstallations\" WHERE \"Id\" = ?1", [id(&p.installation)], |row| row.get(0))
        .unwrap();
    let named = |table: &str, column: &str| s.count(&format!("SELECT COUNT(*) FROM \"{table}\" WHERE \"{column}\" = ?1"), author.clone());
    assert_eq!(named("MemberPermissionOverrides", "UserId") + named("MemberPermissionOverrides", "TargetId"), 0);
    assert_eq!(named("ServerMemberRoles", "UserId") + named("ServerMembers", "UserId"), 0);
    assert_eq!(named("PermissionOverrides", "TargetId") + named("PermissionOverrides", "RoleId"), 0);
}

#[tokio::test]
async fn reply_with_ada_and_a_link_ada_gets_no_inbox_entry_email_or_push_and_no_preview_card_is_stored() {
    let s = Scene::with(&[LINK_PREVIEWS]).await;
    let mut p = s.play().await;
    s.tell_everything_to(&s.ada);
    // The control: a member's post that names Ada does tell her, and is unfurled.
    let spoken = s
        .ben
        .client
        .send(
            Request::new(Method::POST, &format!("/api/channels/{}/messages", s.games))
                .header(SERVER_HEADER, &s.orbit)
                .json(&json!({ "content": "@ada https://example.com hello" })),
        )
        .await;
    assert_eq!(spoken.status, 201, "{}", spoken.text());
    assert!(s.total("SELECT COUNT(*) FROM \"UserNotifications\"") > 0, "the control tells Ada");
    assert!(s.total("SELECT COUNT(*) FROM \"NotificationDeliveries\"") > 0, "the control queues mail or push");
    s.wait_for_embeds_event(spoken.json::<Value>()["id"].as_str().unwrap()).await;
    s.forget_every_notification();
    let before = s.events_named("MessageEmbedsUpdated").len();

    let interaction = s.roll(&p, &s.ben, &s.games, "r1").await;
    let message = message_of(&reply(&mut p.bot, &interaction, "@ada https://example.com").await);

    let history = s.history(&s.ada, &s.games).await;
    let stored = history.last().unwrap();
    assert_eq!(stored["id"], message);
    assert_eq!(stored["content"], "@ada https://example.com");
    assert_eq!(s.total("SELECT COUNT(*) FROM \"UserNotifications\""), 0, "no inbox entry");
    assert_eq!(s.total("SELECT COUNT(*) FROM \"NotificationDeliveries\""), 0, "no mail and no push queued");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(s.events_named("MessageEmbedsUpdated").len(), before, "no preview was built");
    assert_eq!(s.count("SELECT COUNT(*) FROM \"MessageEmbeds\" WHERE \"MessageId\" = ?1", id(&message)), 0);
}

#[tokio::test]
async fn invoke_rzut_with_an_expression_the_bot_cannot_read_the_worker_declines_the_caller_alone_sees_the_reason_at_once_the_channel_gets_no_message() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let mut caller = s.hub(&s.ada).await;
    let mut other = s.hub(&s.ben).await;
    let accepted = s.invoke(&p, &s.ada, &s.games, "rzut", json!({ "dice": "two dice" }), "r1").await;
    assert_eq!(accepted.status, 202, "{}", accepted.text());
    let interaction = accepted.json::<Value>()["interactionId"].as_str().unwrap().to_string();
    let invoke = p.bot.frame_of("command.invoke").await;
    assert_eq!(invoke["args"], json!({ "dice": "two dice" }));

    let answer = decline(&mut p.bot, &interaction, Some("Use a form like 2d6.")).await;

    assert_eq!(answer, json!({ "type": "interaction.result", "interactionId": interaction, "declined": true }));
    // The caller alone sees the reason, at once.
    assert_eq!(
        finished(&mut caller, 500).await,
        [json!({ "interactionId": interaction, "channelId": s.games, "outcome": "declined", "messageId": null, "reason": "Use a form like 2d6." })]
    );
    let heard = other.quiet_for(Duration::from_millis(500)).await;
    assert!(heard.is_empty(), "another member's connection is told nothing: {heard:?}");
    // The channel gets no message, and the reason is kept on the row and nowhere else.
    assert_eq!(s.bot_messages(&s.games), 0);
    assert!(s.history(&s.ben, &s.games).await.is_empty());
    let row = s.row(&interaction);
    assert_eq!((row.state, row.reason.as_deref(), row.ended), (2, Some("Use a form like 2d6."), true));
}

#[tokio::test]
async fn in_a_slow_mode_channel_invoke_with_an_expression_the_bot_declines_then_invoke_again_the_second_invocation_is_accepted_an_ordinary_message_sent_while_the_first_was_pending_is_refused_with_the_wait() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    assert_eq!(s.post_time(&s.quiet, &s.ada), None);
    let first = s.roll(&p, &s.ada, &s.quiet, "r1").await;
    assert!(s.post_time(&s.quiet, &s.ada).is_some(), "the acceptance counts as her post");

    // While it is pending, an ordinary message is refused with the wait.
    let said = call(&s.ada.client, Method::POST, &format!("/api/channels/{}/messages", s.quiet), &s.orbit, Some(json!({ "content": "hello" }))).await;
    assert_eq!(said.status, 429, "{}", said.text());
    assert!(said.header("retry-after").is_some());

    // The bot declines: the time comes back, and the next invocation is accepted.
    assert_eq!(decline(&mut p.bot, &first, None).await["declined"], true);
    assert_eq!(s.post_time(&s.quiet, &s.ada), None, "the time the acceptance took is given back");
    let second = s.roll(&p, &s.ada, &s.quiet, "r2").await;
    assert_ne!(first, second);
    let refused = call(&s.ada.client, Method::POST, &format!("/api/channels/{}/messages", s.quiet), &s.orbit, Some(json!({ "content": "hello" }))).await;
    assert_eq!(refused.status, 429, "the second one is pending: {}", refused.text());
    assert_eq!(s.bot_messages(&s.quiet), 0);
}

#[tokio::test]
async fn drop_the_socket_after_a_reply_commits_but_before_the_receipt_arrives_retrying_the_same_computed_text_yields_the_first_message_id_the_channel_history_contains_one_roll() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    p.bot.send(&json!({ "type": "interaction.reply", "interactionId": interaction, "text": "2d6 → 7" })).await;
    drop(p.bot);
    // The reply commits whether or not anybody is there to hear the receipt.
    let mut committed = false;
    for _ in 0..100 {
        if s.row(&interaction).state == 1 {
            committed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(committed, "the reply did not commit");
    let first = s.row(&interaction).message.expect("the first message");

    let mut bot = BotClient::connect(s.address(), &p.token).await;
    let again = reply(&mut bot, &interaction, "2d6 → 7").await;

    assert_eq!(message_of(&again), first);
    let rolls: Vec<Value> = s.history(&s.ada, &s.games).await.into_iter().filter(|stored| stored["integration"]["kind"] == "bot").collect();
    assert_eq!(rolls.len(), 1, "one roll in the history: {rolls:?}");
    assert_eq!(s.bot_messages(&s.games), 1);
}

#[tokio::test]
async fn delete_the_reply_as_a_moderator_then_retry_the_same_reply_the_retry_yields_the_first_message_id_nothing_is_posted_again() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    let first = message_of(&reply(&mut p.bot, &interaction, "2d6 → 5").await);

    let deleted = s.delete(&s.cleo, &first).await;
    assert_eq!(deleted.status, 204, "{}", deleted.text());
    assert_eq!(s.bot_messages(&s.games), 0);

    let again = reply(&mut p.bot, &interaction, "2d6 → 5").await;
    assert_eq!(message_of(&again), first, "the receipt does not depend on the message");
    assert_eq!(s.bot_messages(&s.games), 0, "nothing was posted again");
    assert!(s.history(&s.ada, &s.games).await.is_empty());
}

#[tokio::test]
async fn reply_with_another_text_after_the_reply_commits_and_reply_after_a_decline_conflict_both_times_one_message_or_none() {
    let s = Scene::with(&[MANY]).await;
    let mut p = s.play().await;

    let answered = s.roll(&p, &s.ada, &s.games, "r1").await;
    let first = message_of(&reply(&mut p.bot, &answered, "2d6 → 5").await);
    assert_eq!(error_of(&reply(&mut p.bot, &answered, "2d6 → 6").await), "conflict");
    assert_eq!(s.bot_messages(&s.games), 1, "one message");
    assert_eq!(s.row(&answered).message.as_deref(), Some(first.as_str()));
    // A decline of an answered interaction is a conflict too.
    assert_eq!(error_of(&decline(&mut p.bot, &answered, None).await), "conflict");

    let declined = s.roll(&p, &s.ada, &s.games, "r2").await;
    assert_eq!(decline(&mut p.bot, &declined, Some("no")).await["declined"], true);
    assert_eq!(error_of(&reply(&mut p.bot, &declined, "2d6 → 5").await), "conflict");
    assert_eq!(s.bot_messages(&s.games), 1, "none for the declined one");
    assert_eq!(s.row(&declined).state, 2);
    // A repeat of the decline answers the same result.
    let repeat = decline(&mut p.bot, &declined, Some("no")).await;
    assert_eq!(repeat, json!({ "type": "interaction.result", "interactionId": declined, "declined": true }));
}

#[tokio::test]
async fn reply_wszyscy_to_a_command_invoked_by_a_member_who_holds_mentioneveryone_nobody_gets_an_inbox_entry_email_or_push_and_the_word_is_plain_text() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let calling = make_role(&s.server, &s.orbit, MENTION_EVERYONE);
    assign(&s.server, &s.orbit, &s.ada, calling);
    s.tell_everything_to(&s.ben);
    // The control: Ada, who holds the right, does call on everybody.
    let said = call(&s.ada.client, Method::POST, &format!("/api/channels/{}/messages", s.games), &s.orbit, Some(json!({ "content": "@wszyscy" }))).await;
    assert_eq!(said.status, 201, "{}", said.text());
    assert_eq!(said.json::<Value>()["mentionsEveryone"], true);
    assert!(s.total("SELECT COUNT(*) FROM \"UserNotifications\"") > 0, "the control gives Ben an inbox entry");
    s.forget_every_notification();

    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    let message = message_of(&reply(&mut p.bot, &interaction, "@wszyscy @everyone @here @obecni").await);

    let history = s.history(&s.ben, &s.games).await;
    let stored = history.iter().find(|stored| stored["id"] == message).unwrap();
    assert_eq!(stored["content"], "@wszyscy @everyone @here @obecni");
    assert_eq!(stored["mentionsEveryone"], false);
    assert_eq!(stored["mentionsHere"], false);
    assert_eq!(s.total("SELECT COUNT(*) FROM \"UserNotifications\""), 0, "nobody has an inbox entry");
    assert_eq!(s.total("SELECT COUNT(*) FROM \"NotificationDeliveries\""), 0, "no mail and no push");
}

#[tokio::test]
async fn reply_with_nothing_but_a_giphy_page_link_stored_as_text_no_embed_and_no_preview_queued() {
    let s = Scene::with(&[LINK_PREVIEWS]).await;
    let mut p = s.play().await;
    // The control: a member's message is unfurled, which says the worker runs.
    let said = call(&s.ben.client, Method::POST, &format!("/api/channels/{}/messages", s.games), &s.orbit, Some(json!({ "content": "hello https://example.com" }))).await;
    assert_eq!(said.status, 201, "{}", said.text());
    s.wait_for_embeds_event(said.json::<Value>()["id"].as_str().unwrap()).await;
    let before = s.events_named("MessageEmbedsUpdated").len();
    let link = "https://giphy.com/gifs/cat-funny-3o7TKSjRrfIPjeiVyM";

    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    let message = message_of(&reply(&mut p.bot, &interaction, link).await);

    let history = s.history(&s.ada, &s.games).await;
    let stored = history.iter().find(|stored| stored["id"] == message).unwrap();
    assert_eq!(stored["content"], link);
    assert_eq!(stored["embeds"], json!([]));
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(s.events_named("MessageEmbedsUpdated").len(), before, "nothing was queued for it");
    assert_eq!(s.count("SELECT COUNT(*) FROM \"MessageEmbeds\" WHERE \"MessageId\" = ?1", id(&message)), 0);
}

#[tokio::test]
async fn delete_the_reply_as_its_invoker_then_try_as_another_member_without_managemessages_deleted_refused() {
    let s = Scene::with(&[MANY]).await;
    let mut p = s.play().await;
    let one = s.roll(&p, &s.ada, &s.games, "r1").await;
    let first = message_of(&reply(&mut p.bot, &one, "2d6 → 3").await);
    let two = s.roll(&p, &s.ada, &s.games, "r2").await;
    let second = message_of(&reply(&mut p.bot, &two, "2d6 → 4").await);

    // Nobody edits it: not the invoker, not a moderator, not the owner.
    for who in [&s.ada, &s.cleo, &s.maya] {
        let edited = call(&who.client, Method::PATCH, &format!("/api/messages/{first}"), &s.orbit, Some(json!({ "content": "2d6 → 12" }))).await;
        assert_eq!(edited.status, 404, "{}", edited.text());
    }
    // Another member, who is not its invoker and holds no `manageMessages`.
    let refused = s.delete(&s.ben, &first).await;
    assert_eq!(refused.status, 404, "{}", refused.text());
    assert_eq!(s.bot_messages(&s.games), 2);

    // The invoker deletes it, as the author of a message may.
    let deleted = s.delete(&s.ada, &first).await;
    assert_eq!(deleted.status, 204, "{}", deleted.text());
    assert_eq!(s.bot_messages(&s.games), 1);
    // The invoker of the one reply is nothing to another: Ben invoked nothing.
    let history = s.history(&s.ben, &s.games).await;
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["id"], second);
    assert_eq!(history[0]["content"], "2d6 → 4");
    assert_eq!(s.delete(&s.ben, &second).await.status, 404);
}

// ---------------------------------------------------------------------------
// The codes of `interaction.error`, and the rest of what a reply does

#[tokio::test]
async fn a_frame_that_is_not_a_reply_is_invalid_reply_at_the_boundaries_of_the_text_and_leaves_the_interaction_pending() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;

    let refused = [
        json!({ "type": "interaction.reply", "interactionId": interaction, "text": "x", "extra": 1 }),
        json!({ "type": "interaction.reply", "interactionId": interaction, "text": "x", "installationId": p.installation }),
        json!({ "type": "interaction.reply", "interactionId": interaction }),
        json!({ "type": "interaction.reply", "interactionId": interaction, "text": 7 }),
        json!({ "type": "interaction.reply", "interactionId": interaction, "text": "" }),
        json!({ "type": "interaction.reply", "interactionId": interaction, "text": " \n\t\u{a0}" }),
        json!({ "type": "interaction.reply", "interactionId": interaction, "text": "a".repeat(2001) }),
        // One character outside the BMP is two units: 1,999 and it is 2,001.
        json!({ "type": "interaction.reply", "interactionId": interaction, "text": format!("{}😀", "a".repeat(1999)) }),
    ];
    for frame in refused {
        let answer = say(&mut p.bot, frame.clone()).await;
        assert_eq!(error_of(&answer), "invalid_reply", "{frame}");
        assert_eq!(answer["interactionId"], interaction);
    }
    // A frame with no interaction id at all has nothing to be an answer to.
    let nameless = say(&mut p.bot, json!({ "type": "interaction.reply", "text": "x" })).await;
    assert_eq!((error_of(&nameless), &nameless["interactionId"]), ("invalid_reply".to_string(), &Value::Null));
    assert_eq!(s.row(&interaction).state, 0);
    assert_eq!(s.bot_messages(&s.games), 0);

    // The boundary itself is accepted: 1,998 and one character of two units.
    let text = format!("{}😀", "a".repeat(1998));
    let stored = message_of(&reply(&mut p.bot, &interaction, &text).await);
    let history = s.history(&s.ada, &s.games).await;
    assert_eq!(history.iter().find(|m| m["id"] == stored).unwrap()["content"], text);
}

#[tokio::test]
async fn a_decline_reason_is_at_most_200_units_without_a_control_character_and_the_frame_holds_nothing_else() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;

    let refused = [
        json!({ "type": "interaction.decline", "interactionId": interaction, "reason": "a".repeat(201) }),
        json!({ "type": "interaction.decline", "interactionId": interaction, "reason": format!("{}😀", "a".repeat(199)) }),
        json!({ "type": "interaction.decline", "interactionId": interaction, "reason": "two\nlines" }),
        json!({ "type": "interaction.decline", "interactionId": interaction, "reason": "bell\u{7}" }),
        json!({ "type": "interaction.decline", "interactionId": interaction, "reason": 5 }),
        json!({ "type": "interaction.decline", "interactionId": interaction, "text": "x" }),
        json!({ "type": "interaction.decline", "interactionId": interaction, "channelId": s.lounge }),
    ];
    for frame in refused {
        assert_eq!(error_of(&say(&mut p.bot, frame.clone()).await), "invalid_reply", "{frame}");
    }
    assert_eq!(s.row(&interaction).state, 0, "still pending");

    // 199 units and one outside the BMP is 201; 198 and one is 200.
    let reason = format!("{}😀", "a".repeat(198));
    assert_eq!(decline(&mut p.bot, &interaction, Some(&reason)).await["declined"], true);
    assert_eq!(s.row(&interaction).reason.as_deref(), Some(reason.as_str()));
}

#[tokio::test]
async fn an_unknown_id_or_another_applications_id_is_unknown_interaction() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let (_, _, mut coin) = s.admit(&dice("coin")).await;
    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;

    // Coin's worker holds an id that is Dice's.
    assert_eq!(error_of(&reply(&mut coin, &interaction, "stolen").await), "unknown_interaction");
    assert_eq!(error_of(&decline(&mut coin, &interaction, None).await), "unknown_interaction");
    assert_eq!(s.row(&interaction).state, 0);
    assert_eq!(s.bot_messages(&s.games), 0);
    // An id that is none, and text that is not one.
    for unknown in [Id::random().to_string(), "q9".to_string(), String::new()] {
        let answer = reply(&mut p.bot, &unknown, "x").await;
        assert_eq!(error_of(&answer), "unknown_interaction", "{unknown:?}");
        assert_eq!(answer["interactionId"], unknown);
        assert_eq!(error_of(&decline(&mut p.bot, &unknown, None).await), "unknown_interaction");
    }
    // The owner of the interaction can still answer it.
    message_of(&reply(&mut p.bot, &interaction, "mine").await);
}

#[tokio::test]
async fn a_first_reply_after_the_window_is_expired_marks_the_row_timeout_and_gives_the_slow_mode_time_back() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let mut hub = s.hub(&s.ada).await;
    let interaction = s.roll(&p, &s.ada, &s.quiet, "r1").await;
    assert!(s.post_time(&s.quiet, &s.ada).is_some());
    s.let_the_window_run_out(&interaction);

    let answer = reply(&mut p.bot, &interaction, "2d6 → 8").await;

    assert_eq!(error_of(&answer), "expired");
    let row = s.row(&interaction);
    assert_eq!((row.state, row.ended), (3, true));
    assert_eq!(s.bot_messages(&s.quiet), 0);
    assert_eq!(s.post_time(&s.quiet, &s.ada), None, "the time is given back");
    assert_eq!(
        finished(&mut hub, 500).await,
        [json!({ "interactionId": interaction, "channelId": s.quiet, "outcome": "timeout", "messageId": null, "reason": null })]
    );
    // It stays expired, for a reply and for a decline.
    assert_eq!(error_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await), "expired");
    assert_eq!(error_of(&decline(&mut p.bot, &interaction, None).await), "expired");
    assert_eq!(s.row(&interaction).state, 3);
}

#[tokio::test]
async fn a_late_reply_to_an_interaction_whose_access_changed_is_invalid_and_not_a_timeout() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let interaction = s.roll(&p, &s.ada, &s.quiet, "r1").await;
    s.let_the_window_run_out(&interaction);
    // A role of the server changed after the acceptance.
    make_role(&s.server, &s.orbit, 0);

    let answer = reply(&mut p.bot, &interaction, "2d6 → 8").await;

    assert_eq!(error_of(&answer), "access_revoked");
    assert_eq!(s.row(&interaction).state, 4);
    assert_eq!(s.post_time(&s.quiet, &s.ada), None);
}

#[tokio::test]
async fn a_receipt_lasts_five_minutes_from_the_end_and_then_the_id_produces_nothing() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    let first = message_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await);

    // Inside the five minutes: the same text answers the first message.
    s.age_the_end(&interaction, Duration::from_secs(4 * 60 + 50));
    assert_eq!(message_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await), first);
    // After them: expired, for the same text and for another.
    s.age_the_end(&interaction, Duration::from_secs(5 * 60 + 1));
    assert_eq!(error_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await), "expired");
    assert_eq!(error_of(&reply(&mut p.bot, &interaction, "2d6 → 9").await), "expired");
    assert_eq!(s.bot_messages(&s.games), 1);
}

#[tokio::test]
async fn a_reply_after_the_invoker_lost_send_messages_or_the_channel_was_deselected_is_access_revoked_and_stores_nothing() {
    let s = Scene::with(&[MANY]).await;
    let mut p = s.play().await;

    // The invoker lost `sendMessages` in the channel after the acceptance.
    let lost = s.roll(&p, &s.ada, &s.quiet, "r1").await;
    override_for(&s.server, &s.orbit, &s.quiet, &s.ada, 0, SEND_MESSAGES);
    let answer = reply(&mut p.bot, &lost, "2d6 → 8").await;
    assert_eq!(error_of(&answer), "access_revoked");
    assert_eq!(s.row(&lost).state, 4);
    assert_eq!(s.post_time(&s.quiet, &s.ada), None, "an end without a message gives the time back");
    // It stays invalid: no later answer revives it, whatever the access is now.
    s.server.database().execute("DELETE FROM \"MemberPermissionOverrides\"", []).unwrap();
    assert_eq!(error_of(&reply(&mut p.bot, &lost, "2d6 → 8").await), "access_revoked");
    assert_eq!(error_of(&decline(&mut p.bot, &lost, None).await), "access_revoked");

    // The owner deselected the channel after the acceptance.
    let deselected = s.roll(&p, &s.ben, &s.games, "r2").await;
    let put = call(
        &s.maya.client,
        Method::PUT,
        &format!("/api/admin/bots/{}/channels", p.app),
        &s.orbit,
        Some(json!({ "channelIds": [s.quiet, s.secret] })),
    )
    .await;
    assert_eq!(put.status, 200, "{}", put.text());
    assert_eq!(error_of(&reply(&mut p.bot, &deselected, "2d6 → 8").await), "access_revoked");
    assert_eq!(s.row(&deselected).state, 4);
    assert_eq!(s.bot_messages(&s.games), 0);
    assert_eq!(s.bot_messages(&s.quiet), 0);
}

#[tokio::test]
async fn a_role_given_to_another_member_between_acceptance_and_reply_does_not_invalidate_and_a_change_to_a_role_the_invoker_holds_does() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let held = make_role(&s.server, &s.orbit, SEND_MESSAGES);
    let other = make_role(&s.server, &s.orbit, 0);
    assign(&s.server, &s.orbit, &s.ada, held);

    let interaction = s.roll(&p, &s.ada, &s.quiet, "r1").await;
    // Somebody else gets a role: the interaction stays pending, and answers.
    assign(&s.server, &s.orbit, &s.ben, other);
    let first = s.roll(&p, &s.ada, &s.games, "r2").await;
    assign(&s.server, &s.orbit, &s.cleo, other);
    message_of(&reply(&mut p.bot, &first, "2d6 → 8").await);

    // A role the invoker holds changes: it is invalid, and she is told so.
    let mut hub = s.hub(&s.ada).await;
    s.server
        .database()
        .execute("UPDATE \"ServerRoles\" SET \"Permissions\" = ?2 WHERE \"Id\" = ?1", params![held, SEND_MESSAGES | MANAGE_MESSAGES])
        .unwrap();
    assert_eq!(s.row(&interaction).state, 0, "nothing has looked yet");
    assert_eq!(error_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await), "access_revoked");
    assert_eq!(s.row(&interaction).state, 4);
    assert_eq!(
        finished(&mut hub, 500).await,
        [json!({ "interactionId": interaction, "channelId": s.quiet, "outcome": "invalid", "messageId": null, "reason": null })]
    );
    assert_eq!(s.bot_messages(&s.quiet), 0);
}

#[tokio::test]
async fn commandfinished_for_an_answer_reaches_only_the_invokers_connections() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let mut invoker_phone = s.hub(&s.ada).await;
    let mut invoker_desktop = s.hub(&s.ada).await;
    let mut other = s.hub(&s.ben).await;
    let mut moderator = s.hub(&s.cleo).await;

    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    let message = message_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await);

    let body = json!({ "interactionId": interaction, "channelId": s.games, "outcome": "answered", "messageId": message, "reason": null });
    assert_eq!(finished(&mut invoker_phone, 500).await, std::slice::from_ref(&body));
    assert_eq!(finished(&mut invoker_desktop, 300).await, std::slice::from_ref(&body));
    // The others see the reply as the message it is, and nothing of the interaction.
    for hub in [&mut other, &mut moderator] {
        let heard = hub.quiet_for(Duration::from_millis(300)).await;
        assert!(heard.iter().all(|record| record["name"] != "CommandFinished"), "{heard:?}");
    }
}

#[tokio::test]
async fn the_repeated_request_id_answers_answered_with_the_message_id_once_the_row_is_answered() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    let pending = s.invoke(&p, &s.ada, &s.games, "rzut", json!({ "dice": "2d6" }), "r1").await;
    assert_eq!(pending.status, 202);
    assert_eq!(pending.json::<Value>()["state"], "pending");
    let message = message_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await);

    let again = s.invoke(&p, &s.ada, &s.games, "rzut", json!({ "dice": "2d6" }), "r1").await;

    assert_eq!(again.status, 200, "{}", again.text());
    let body = again.json::<Value>();
    assert_eq!((body["interactionId"].as_str(), body["state"].as_str(), body["messageId"].as_str()), (Some(interaction.as_str()), Some("answered"), Some(message.as_str())));
    assert!(p.bot.frames_for(Duration::from_millis(300)).await.iter().all(|frame| frame["type"] != "command.invoke"));
    assert_eq!(s.bot_messages(&s.games), 1);
}

#[tokio::test]
async fn the_digests_in_the_database_are_keyed_not_the_plain_sha_256_of_the_text() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    reply(&mut p.bot, &interaction, "2d6 → 8").await;

    let row = s.row(&interaction);
    let reply_digest = row.reply_digest.expect("a digest of the reply");
    assert_eq!(reply_digest.len(), 64);
    assert_ne!(reply_digest, sha256("2d6 → 8"));
    assert_eq!(row.arguments_digest.len(), 64);
    // The arguments, written as the instance writes them to be digested.
    assert_ne!(row.arguments_digest, sha256(r#"[["dice","2d6"]]"#));
    assert_ne!(row.arguments_digest, sha256(r#"{"dice":"2d6"}"#));
    // Neither digest says what the other does of a text that is the same.
    let other = s.roll(&p, &s.ada, &s.games, "r2").await;
    reply(&mut p.bot, &other, "2d6 → 8").await;
    assert_eq!(s.row(&other).reply_digest.as_deref(), Some(reply_digest.as_str()), "the digest is a function of the text and the key");
}

#[tokio::test]
async fn a_retried_reply_after_the_instance_restarted_yields_the_first_message_id() {
    let folder = TempDir::new();
    let s = Scene::on(Server::start_in(folder.path(), &[]).await).await;
    let mut p = s.play().await;
    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    let first = message_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await);
    let token = p.token.clone();

    let Scene { server, ada, orbit, games, .. } = s;
    drop(p);
    assert!(server.stop().await);
    let second = Server::start_in(folder.path(), &[]).await;
    let mut bot = BotClient::connect(second.address(), &token).await;

    // The digest is keyed by the master key, which the restart read again.
    assert_eq!(message_of(&reply(&mut bot, &interaction, "2d6 → 8").await), first);
    assert_eq!(error_of(&reply(&mut bot, &interaction, "2d6 → 9").await), "conflict");
    let client = second.sign_in(&ada).await;
    let history = call(&client, Method::GET, &format!("/api/channels/{games}/messages"), &orbit, None).await.json::<Value>();
    assert_eq!(history["messages"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_retry_of_an_answered_reply_after_the_invoker_lost_sendmessages_or_viewchannel_is_access_revoked_and_posts_nothing() {
    let s = Scene::with(&[MANY]).await;
    let mut p = s.play().await;
    let sent = s.roll(&p, &s.ada, &s.games, "r1").await;
    let seen = s.roll(&p, &s.ben, &s.games, "r2").await;
    message_of(&reply(&mut p.bot, &sent, "2d6 → 8").await);
    message_of(&reply(&mut p.bot, &seen, "2d6 → 9").await);
    assert_eq!(s.bot_messages(&s.games), 2);

    override_for(&s.server, &s.orbit, &s.games, &s.ada, 0, SEND_MESSAGES);
    assert_eq!(error_of(&reply(&mut p.bot, &sent, "2d6 → 8").await), "access_revoked");
    override_for(&s.server, &s.orbit, &s.games, &s.ben, 0, VIEW_CHANNEL);
    assert_eq!(error_of(&reply(&mut p.bot, &seen, "2d6 → 9").await), "access_revoked");

    assert_eq!(s.bot_messages(&s.games), 2, "no second message");
    assert_eq!((s.row(&sent).state, s.row(&seen).state), (1, 1), "the rows stay answered");
}

#[tokio::test]
async fn a_retry_of_an_answered_reply_after_the_invokers_account_was_disabled_is_access_revoked_and_posts_nothing() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    message_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await);

    s.server.database().execute("UPDATE \"Users\" SET \"IsDisabled\" = 1 WHERE \"Id\" = ?1", [id(&s.ada.id)]).unwrap();

    assert_eq!(error_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await), "access_revoked");
    assert_eq!(s.bot_messages(&s.games), 1, "no second message");
    assert_eq!(s.row(&interaction).state, 1);
}

#[tokio::test]
async fn a_retry_of_an_answered_reply_after_the_invoker_left_the_server_is_access_revoked_and_posts_nothing() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    message_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await);

    s.server.database().execute("DELETE FROM \"ServerMembers\" WHERE \"UserId\" = ?1", [id(&s.ada.id)]).unwrap();

    assert_eq!(error_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await), "access_revoked");
    assert_eq!(s.bot_messages(&s.games), 1, "no second message");
    assert_eq!(s.row(&interaction).state, 1);
}

#[tokio::test]
async fn a_retry_of_an_answered_reply_after_an_unrelated_members_role_changed_still_yields_the_first_message_id() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    let first = message_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await);

    let other = make_role(&s.server, &s.orbit, 0);
    assign(&s.server, &s.orbit, &s.ben, other);
    s.server
        .database()
        .execute("UPDATE \"ServerRoles\" SET \"Permissions\" = ?2 WHERE \"Id\" = ?1", params![other, SEND_MESSAGES | MANAGE_MESSAGES])
        .unwrap();

    assert_eq!(message_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await), first);
    assert_eq!(s.bot_messages(&s.games), 1);
}

#[tokio::test]
async fn a_decline_after_a_change_that_concerns_the_interaction_ends_it_invalid_not_declined() {
    let s = Scene::new().await;
    let mut p = s.play().await;
    let interaction = s.roll(&p, &s.ada, &s.quiet, "r1").await;
    make_role(&s.server, &s.orbit, 0);

    let answer = decline(&mut p.bot, &interaction, Some("no")).await;

    assert_eq!(error_of(&answer), "access_revoked");
    let row = s.row(&interaction);
    assert_eq!((row.state, row.reason), (4, None));
    assert_eq!(s.post_time(&s.quiet, &s.ada), None, "the time is given back");
}
