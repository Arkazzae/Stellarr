//! How an interaction ends without an answer, and what the instance does about
//! a worker that answers nothing (`sdk/BOT-CONTRACT.md`, section 4 *Revocation*
//! and *Mechanism*, section 5 *How an interaction ends* and *A bot that stops
//! answering*, section 3 *Restoring a backup*, Appendix C.3).
//!
//! The windows and pauses are shortened through the Testing settings
//! (`Testing__BotWindowMs`, `Testing__BotBreakerPauseMs`, ...), and the worker
//! that ends what nobody answered, `bot-interactions`, is named in
//! `Testing__Workers` wherever a test waits for an expiry. The watcher is
//! `realtime-sessions`, named only by the test that proves it ends an
//! interaction by itself. A few tests wait for wall-clock time (an expiry, a
//! pause); their margins are a few hundred milliseconds.

use std::time::{Duration, Instant};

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
/// More invocations in ten seconds than the contract lets one member make.
const MANY: (&str, &str) = ("Testing__BotInvocationRate", "1000");
/// The worker that ends the interactions nobody answered.
const EXPIRY: (&str, &str) = ("Testing__Workers", "bot-interactions");
/// A window of a second and a half instead of fifteen.
const WINDOW: (&str, &str) = ("Testing__BotWindowMs", "1500");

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

/// An instance with its owner; `maya`, who owns Orbit and Crew; `ada`, `ben`
/// and `cleo`, members of Orbit (`ada` and `ben` of Crew too).
struct Scene {
    server: Server,
    owner: Person,
    maya: Person,
    ada: Person,
    ben: Person,
    cleo: Person,
    orbit: String,
    crew: String,
    /// Channels of Orbit: `games`; `quiet`, in slow mode (30 seconds); and
    /// `secret`, which only `ada` and the owner may see. The bot is selected in
    /// those three (`play`). `crew_games` is Crew's.
    games: String,
    quiet: String,
    secret: String,
    crew_games: String,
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
    server
        .database()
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
        let games = add_channel(&server, &orbit, "games", 0);
        let quiet = add_channel(&server, &orbit, "quiet", 30);
        let secret = add_channel(&server, &orbit, "secret", 0);
        let crew_games = add_channel(&server, &crew, "games", 0);
        // `secret` is hidden from the base role; `ada` is let in by an override
        // of her own, and no role or override names the bot.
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
        Scene { server, owner, maya, ada, ben, cleo, orbit, crew, games, quiet, secret, crew_games }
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

    /// Dice, installed on Orbit in `games`, `quiet` and `secret`.
    async fn play(&self) -> Play {
        let (app, token, bot) = self.admit(&dice("dice")).await;
        let installation = self.install(&self.orbit, &app, &[&self.games, &self.quiet, &self.secret]).await;
        Play { app, token, installation, bot }
    }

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

    async fn uninstall(&self, app: &str) {
        let removed = call(&self.maya.client, Method::DELETE, &format!("/api/admin/bots/{app}"), &self.orbit, None).await;
        assert_eq!(removed.status, 204, "{}", removed.text());
    }

    /// An invocation of `rzut`, which must be accepted: the interaction's id.
    async fn roll(&self, play: &Play, who: &Person, channel: &str, request: &str) -> String {
        let response = self.invoke(play, who, channel, "rzut", json!({ "dice": "2d6" }), request).await;
        assert_eq!(response.status, 202, "{}", response.text());
        response.json::<Value>()["interactionId"].as_str().unwrap().to_string()
    }

    async fn invoke(&self, play: &Play, who: &Person, channel: &str, name: &str, args: Value, request: &str) -> Response {
        self.invoke_at(&self.orbit, &play.installation, who, channel, name, args, request).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn invoke_at(
        &self,
        server: &str,
        installation: &str,
        who: &Person,
        channel: &str,
        name: &str,
        args: Value,
        request: &str,
    ) -> Response {
        call(
            &who.client,
            Method::POST,
            &format!("/api/channels/{channel}/commands"),
            server,
            Some(json!({ "installationId": installation, "name": name, "args": args, "requestId": request })),
        )
        .await
    }

    /// The commands of a channel as `who` reads them: `bot/name`.
    async fn listed(&self, who: &Person, server: &str, channel: &str) -> Vec<String> {
        let response = call(&who.client, Method::GET, &format!("/api/channels/{channel}/commands"), server, None).await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json::<Value>()["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|command| format!("{}/{}", command["bot"]["slug"].as_str().unwrap(), command["name"].as_str().unwrap()))
            .collect()
    }

    /// What `GET /api/interactions/{id}` answers `who`.
    async fn outcome(&self, who: &Person, interaction: &str) -> Response {
        who.client.get(&format!("/api/interactions/{interaction}")).await
    }

    async fn history(&self, who: &Person, channel: &str) -> Vec<Value> {
        let response = call(&who.client, Method::GET, &format!("/api/channels/{channel}/messages"), &self.orbit, None).await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json::<Value>()["messages"].as_array().unwrap().clone()
    }

    /// Cockpit's `answering` of the bot.
    async fn answering(&self, app: &str) -> bool {
        let listing = self.cockpit(Method::GET, "/api/cockpit/bots", None).await.json::<Value>();
        listing["bots"]
            .as_array()
            .unwrap()
            .iter()
            .find(|bot| bot["id"] == app)
            .expect("the bot is in the catalog")["answering"]
            .as_bool()
            .unwrap()
    }

    // ---- the database

    fn total(&self, sql: &str) -> i64 {
        self.server.database().query_row(sql, [], |row| row.get(0)).unwrap()
    }

    fn bot_messages(&self, channel: &str) -> i64 {
        self.server
            .database()
            .query_row(
                "SELECT COUNT(*) FROM \"Messages\" WHERE \"ChannelId\" = ?1 AND \"IntegrationKind\" = 2",
                [id(channel)],
                |row| row.get(0),
            )
            .unwrap()
    }

    fn row(&self, interaction: &str) -> Row {
        self.server
            .database()
            .query_row("SELECT \"State\" FROM \"BotInteractions\" WHERE \"Id\" = ?1", [id(interaction)], |row| {
                Ok(Row { state: row.get(0)? })
            })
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

    /// Waits until the interaction has left `pending`, and answers its state.
    async fn ended(&self, interaction: &str) -> i64 {
        let ceiling = Instant::now() + Duration::from_secs(12);
        while Instant::now() < ceiling {
            let state = self.row(interaction).state;
            if state != 0 {
                return state;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        panic!("interaction {interaction} was still pending after twelve seconds");
    }

    /// A connection of `who` that follows Orbit, quiet.
    async fn hub(&self, who: &Person) -> HubClient {
        let mut hub = HubClient::connect_to(self.address(), &format!("?serverId={}", self.orbit), &cookie(who)).await;
        hub.quiet_for(Duration::from_millis(400)).await;
        hub
    }

    /// `n` invocations by `ada` in `games` that nobody answers, each ended by
    /// the worker at its expiry. Answers their ids.
    async fn time_out(&self, play: &mut Play, n: usize, tag: &str) -> Vec<String> {
        let mut made = Vec::new();
        for at in 0..n {
            made.push(self.roll(play, &self.ada, &self.games, &format!("{tag}{at}")).await);
        }
        for interaction in &made {
            assert_eq!(self.ended(interaction).await, 3, "{interaction}");
        }
        // The breaker is told after the commit.
        tokio::time::sleep(Duration::from_millis(150)).await;
        invokes(&mut play.bot, 50).await;
        made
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

/// What `GET /api/interactions/{id}` says once it is no longer `pending`.
async fn settled_outcome(client: &Client, interaction: &str) -> Value {
    let ceiling = Instant::now() + Duration::from_secs(10);
    loop {
        let response = client.get(&format!("/api/interactions/{interaction}")).await;
        assert_eq!(response.status, 200, "{}", response.text());
        let body = response.json::<Value>();
        if body["outcome"] != "pending" || Instant::now() > ceiling {
            return of_a_command(body);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// The `command.invoke` frames among what the worker is sent within `wait`.
async fn invokes(bot: &mut BotClient, wait: u64) -> Vec<Value> {
    bot.frames_for(Duration::from_millis(wait)).await.into_iter().filter(|frame| frame["type"] == "command.invoke").collect()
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

fn told(interaction: &str, channel: &str, outcome: &str) -> Value {
    json!({ "interactionId": interaction, "channelId": channel, "outcome": outcome, "messageId": null, "reason": null })
}

fn code_of(response: &Response) -> String {
    response.json::<Value>()["code"].as_str().unwrap_or_default().to_string()
}

// ---------------------------------------------------------------------------
// The acceptance rows

#[tokio::test]
async fn remove_the_grant_delete_the_channel_or_revoke_the_users_channel_access_while_the_handler_is_running_the_late_reply_cannot_commit_restoring_the_grant_or_the_access_leaves_the_old_interaction_invalid() {
    let s = Scene::with(&[MANY]).await;
    let mut p = s.play().await;
    let mut hub = s.hub(&s.ada).await;

    // The grant is removed: the channel is deselected, then selected again.
    let deselected = s.roll(&p, &s.ada, &s.games, "r1").await;
    s.select(&p.app, &[&s.quiet, &s.secret]).await;
    assert_eq!(finished(&mut hub, 500).await, [told(&deselected, &s.games, "invalid")]);
    assert_eq!(error_of(&reply(&mut p.bot, &deselected, "2d6 → 8").await), "access_revoked");
    s.select(&p.app, &[&s.games, &s.quiet, &s.secret]).await;
    assert_eq!(error_of(&reply(&mut p.bot, &deselected, "2d6 → 8").await), "access_revoked", "the grant is back, the interaction stays invalid");
    assert_eq!(s.row(&deselected).state, 4);

    // The installation is removed, and put back as a new one.
    let uninstalled = s.roll(&p, &s.ada, &s.games, "r2").await;
    s.uninstall(&p.app).await;
    assert_eq!(finished(&mut hub, 500).await, [told(&uninstalled, &s.games, "invalid")]);
    assert_eq!(error_of(&reply(&mut p.bot, &uninstalled, "2d6 → 8").await), "access_revoked");
    let installation = s.install(&s.orbit, &p.app, &[&s.games]).await;
    let mut p = Play { installation, ..p };
    assert_eq!(error_of(&reply(&mut p.bot, &uninstalled, "2d6 → 8").await), "access_revoked");
    assert_eq!(s.row(&uninstalled).state, 4);

    // The user's access to the channel is revoked and given back.
    let revoked = s.roll(&p, &s.ada, &s.games, "r3").await;
    override_for(&s.server, &s.orbit, &s.games, &s.ada, 0, VIEW_CHANNEL);
    assert_eq!(error_of(&reply(&mut p.bot, &revoked, "2d6 → 8").await), "access_revoked");
    s.server.database().execute("DELETE FROM \"MemberPermissionOverrides\" WHERE \"TargetId\" = ?1", [id(&s.games)]).unwrap();
    assert_eq!(error_of(&reply(&mut p.bot, &revoked, "2d6 → 8").await), "access_revoked", "the access is back, the interaction stays invalid");
    assert_eq!(s.row(&revoked).state, 4);
    assert_eq!(s.post_time(&s.games, &s.ada), None, "each end without a message gave the time back");

    // The channel is deleted: the late reply cannot commit either.
    let doomed = add_channel(&s.server, &s.orbit, "doomed", 0);
    s.select(&p.app, &[&s.games, &doomed]).await;
    let deleted_in = s.roll(&p, &s.ada, &doomed, "r5").await;
    let deleted = call(&s.maya.client, Method::DELETE, &format!("/api/admin/channels/{doomed}"), &s.orbit, None).await;
    assert_eq!(deleted.status, 204, "{}", deleted.text());
    assert_eq!(error_of(&reply(&mut p.bot, &deleted_in, "2d6 → 8").await), "access_revoked");
    assert_eq!(s.row(&deleted_in).state, 4);

    // A new invocation works again, and so does its reply.
    let fresh = s.roll(&p, &s.ada, &s.games, "r4").await;
    message_of(&reply(&mut p.bot, &fresh, "2d6 → 8").await);
    assert_eq!(s.bot_messages(&s.games), 1, "only the fresh one posted");
}

#[tokio::test]
async fn deleting_a_channel_ends_what_is_pending_there_invalid_and_its_late_reply_cannot_commit() {
    // The worker is running, so that an interaction nobody touched shows what
    // the journal makes of a deleted channel at its expiry.
    let s = Scene::with(&[MANY, EXPIRY, WINDOW]).await;
    let mut p = s.play().await;
    let doomed = add_channel(&s.server, &s.orbit, "doomed", 0);
    s.select(&p.app, &[&s.games, &s.quiet, &s.secret, &doomed]).await;
    let mut hub = s.hub(&s.ada).await;

    let at_reply = s.roll(&p, &s.ada, &doomed, "r1").await;
    let at_expiry = s.roll(&p, &s.ada, &doomed, "r2").await;
    let deleted = call(&s.maya.client, Method::DELETE, &format!("/api/admin/channels/{doomed}"), &s.orbit, None).await;
    assert_eq!(deleted.status, 204, "{}", deleted.text());

    // A late reply to the first finds the channel gone.
    assert_eq!(error_of(&reply(&mut p.bot, &at_reply, "2d6 → 8").await), "access_revoked");
    assert_eq!(s.row(&at_reply).state, 4);
    // The second is ended by the worker at its expiry: invalid, not a timeout.
    assert_eq!(s.ended(&at_expiry).await, 4);
    let heard = finished(&mut hub, 400).await;
    assert!(heard.iter().all(|body| body["outcome"] == "invalid"), "{heard:?}");
    assert_eq!(heard.len(), 2, "{heard:?}");
    assert_eq!(s.bot_messages(&s.games), 0);
}

#[tokio::test]
async fn give_another_member_a_role_while_a_command_is_pending_then_change_a_role_the_invoker_holds_the_first_leaves_the_interaction_pending_the_second_makes_it_invalid_and_the_caller_is_not_told_of_a_timeout() {
    // With a hub connection open the watcher ends it, by itself: the worker is
    // not running here, and the window is long, so nothing else could.
    let s = Scene::with(&[MANY, ("Testing__Workers", "realtime-sessions"), ("Testing__BotWindowMs", "8000")]).await;
    let mut p = s.play().await;
    let held = make_role(&s.server, &s.orbit, SEND_MESSAGES);
    let other = make_role(&s.server, &s.orbit, 0);
    assign(&s.server, &s.orbit, &s.ada, held);
    let mut hub = s.hub(&s.ada).await;

    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    // Somebody else gets a role: the interaction stays pending.
    let given = call(
        &s.maya.client,
        Method::PATCH,
        &format!("/api/admin/members/{}/role", s.ben.id),
        &s.orbit,
        Some(json!({ "roleId": other.to_string() })),
    )
    .await;
    assert_eq!(given.status, 204, "{}", given.text());
    assert!(finished(&mut hub, 700).await.is_empty(), "nobody was told anything");
    assert_eq!(s.row(&interaction).state, 0);

    // A role the invoker holds changes: the watcher ends it at once.
    let started = Instant::now();
    let changed = call(
        &s.maya.client,
        Method::PATCH,
        &format!("/api/admin/roles/{held}"),
        &s.orbit,
        Some(json!({ "permissions": ["sendMessages", "manageMessages"] })),
    )
    .await;
    assert_eq!(changed.status, 200, "{}", changed.text());
    assert_eq!(finished(&mut hub, 1500).await, [told(&interaction, &s.games, "invalid")]);
    assert!(started.elapsed() < Duration::from_secs(6), "long before the window ran out");
    assert_eq!(s.row(&interaction).state, 4);
    assert_eq!(s.outcome(&s.ada, &interaction).await.json::<Value>()["outcome"], "invalid");
    assert_eq!(error_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await), "access_revoked");
    assert_eq!(s.bot_messages(&s.games), 0);
}

#[tokio::test]
async fn a_role_the_invoker_holds_changes_with_no_hub_connection_the_worker_at_expiry_ends_it_invalid_and_not_a_timeout() {
    let s = Scene::with(&[MANY, EXPIRY, WINDOW]).await;
    let p = s.play().await;
    let held = make_role(&s.server, &s.orbit, SEND_MESSAGES);
    let other = make_role(&s.server, &s.orbit, 0);
    assign(&s.server, &s.orbit, &s.ada, held);

    let unchanged = s.roll(&p, &s.ada, &s.games, "r1").await;
    assign(&s.server, &s.orbit, &s.ben, other);
    let changed = s.roll(&p, &s.ada, &s.quiet, "r2").await;
    s.server
        .database()
        .execute("UPDATE \"ServerRoles\" SET \"Permissions\" = ?2 WHERE \"Id\" = ?1", params![held, SEND_MESSAGES | MANAGE_MESSAGES])
        .unwrap();

    // The first was accepted before the change of the other member's role and
    // before the change of her own, which concerns both: both are invalid.
    assert_eq!(s.ended(&unchanged).await, 4);
    assert_eq!(s.ended(&changed).await, 4);
    for interaction in [&unchanged, &changed] {
        assert_eq!(s.outcome(&s.ada, interaction).await.json::<Value>()["outcome"], "invalid");
    }
    assert_eq!(s.post_time(&s.quiet, &s.ada), None, "the time was given back");
}

#[tokio::test]
async fn change_the_recorded_operator_in_cockpit_while_a_handler_is_running_with_dice_on_servers_a_and_b_the_connection_closes_with_4401_and_reconnecting_with_the_old_token_is_closed_with_4401_again_both_installations_expose_no_command_and_the_late_reply_cannot_commit_a_worker_that_connects_with_the_new_credential_receives_nothing_yet_a_owner_accepts_the_new_operator_and_gets_the_commands_back_b_stays_suspended_and_the_worker_receives_nothing_from_it() {
    let s = Scene::with(&[MANY]).await;
    let mut p = s.play().await;
    let on_b = s.install(&s.crew, &p.app, &[&s.crew_games]).await;
    let mut hub = s.hub(&s.ada).await;
    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    p.bot.frame_of("command.invoke").await;

    let edited = s
        .cockpit(
            Method::PATCH,
            &format!("/api/cockpit/bots/{}", p.app),
            Some(json!({ "operator": { "name": "Dice Club Two", "url": "https://dice.example/two" } })),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.text());
    let fresh = edited.json::<Value>()["token"].as_str().unwrap().to_string();

    // The connection closes with 4401, and the old token is closed again.
    assert_eq!(p.bot.close().await.0, 4401);
    assert_eq!(BotClient::closed_at_once(s.address(), &p.token).await.0, 4401);
    assert_eq!(finished(&mut hub, 500).await, [told(&interaction, &s.games, "invalid")]);

    // Both installations expose no command.
    assert!(s.listed(&s.ada, &s.orbit, &s.games).await.is_empty());
    assert!(s.listed(&s.ada, &s.crew, &s.crew_games).await.is_empty());

    // A worker with the new credential is sent nothing, and its late reply
    // cannot commit.
    let mut bot = BotClient::connect(s.address(), &fresh).await;
    assert_eq!(s.invoke(&p, &s.ada, &s.games, "rzut", json!({ "dice": "2d6" }), "r2").await.status, 404);
    assert_eq!(s.invoke_at(&s.crew, &on_b, &s.ada, &s.crew_games, "rzut", json!({ "dice": "2d6" }), "b1").await.status, 404);
    assert!(invokes(&mut bot, 400).await.is_empty());
    assert_eq!(error_of(&reply(&mut bot, &interaction, "2d6 → 8").await), "access_revoked");
    assert_eq!(s.row(&interaction).state, 4);
    assert_eq!(s.bot_messages(&s.games), 0);

    // A's owner accepts the new operator and gets the commands back; B stays
    // suspended.
    let accepted = call(
        &s.maya.client,
        Method::POST,
        &format!("/api/admin/bots/{}/accept", p.app),
        &s.orbit,
        Some(json!({ "operator": { "name": "Dice Club Two", "url": "https://dice.example/two" } })),
    )
    .await;
    assert_eq!(accepted.status, 200, "{}", accepted.text());
    assert_eq!(s.listed(&s.ada, &s.orbit, &s.games).await, ["dice/rzut", "dice/status"]);
    assert!(s.listed(&s.ada, &s.crew, &s.crew_games).await.is_empty());
    let again = s.invoke(&p, &s.ada, &s.games, "rzut", json!({ "dice": "2d6" }), "r3").await;
    assert_eq!(again.status, 202, "{}", again.text());
    assert_eq!(invokes(&mut bot, 500).await.len(), 1);
    assert_eq!(s.invoke_at(&s.crew, &on_b, &s.ada, &s.crew_games, "rzut", json!({ "dice": "2d6" }), "b2").await.status, 404);
    assert!(invokes(&mut bot, 400).await.is_empty(), "nothing from B");
}

#[tokio::test]
async fn disable_dice_in_cockpit_while_a_handler_is_running_the_connection_closes_with_4403_and_the_late_reply_cannot_commit_the_worker_connects_by_itself_after_re_enabling_the_old_interaction_stays_invalid() {
    let s = Scene::with(&[MANY]).await;
    let mut p = s.play().await;
    let mut hub = s.hub(&s.ada).await;
    let interaction = s.roll(&p, &s.ada, &s.quiet, "r1").await;
    p.bot.frame_of("command.invoke").await;

    let disabled = s.cockpit(Method::PATCH, &format!("/api/cockpit/bots/{}", p.app), Some(json!({ "enabled": false }))).await;
    assert_eq!(disabled.status, 200, "{}", disabled.text());
    assert_eq!(p.bot.close().await.0, 4403);
    assert_eq!(finished(&mut hub, 500).await, [told(&interaction, &s.quiet, "invalid")]);
    assert_eq!(s.post_time(&s.quiet, &s.ada), None, "the time came back");
    // A worker that connects while it is disabled is closed again.
    assert_eq!(BotClient::closed_at_once(s.address(), &p.token).await.0, 4403);
    assert!(s.listed(&s.ada, &s.orbit, &s.games).await.is_empty());

    // Re-enabled, the worker connects (its SDK tries once a minute) and the old
    // interaction stays invalid, while a new one works.
    let enabled = s.cockpit(Method::PATCH, &format!("/api/cockpit/bots/{}", p.app), Some(json!({ "enabled": true }))).await;
    assert_eq!(enabled.status, 200, "{}", enabled.text());
    let mut bot = BotClient::connect(s.address(), &p.token).await;
    assert_eq!(error_of(&reply(&mut bot, &interaction, "2d6 → 8").await), "access_revoked");
    assert_eq!(s.row(&interaction).state, 4);
    assert_eq!(s.bot_messages(&s.quiet), 0);
    let fresh = s.roll(&p, &s.ada, &s.games, "r2").await;
    message_of(&reply(&mut bot, &fresh, "2d6 → 8").await);
}

#[tokio::test]
async fn let_five_invocations_in_a_row_time_out_with_the_worker_connected_the_sixth_answers_503_at_once_and_the_worker_receives_nothing_after_the_pause_one_invocation_is_dispatched_its_reply_resumes_dispatch() {
    let s = Scene::with(&[MANY, EXPIRY, ("Testing__BotWindowMs", "2000"), ("Testing__BotBreakerPauseMs", "2500")]).await;
    let mut p = s.play().await;
    let mut hub = s.hub(&s.ada).await;
    assert!(s.answering(&p.app).await);

    s.time_out(&mut p, 5, "t").await;
    let timeouts = finished(&mut hub, 100).await;
    assert_eq!(timeouts.len(), 5);
    assert!(timeouts.iter().all(|body| body["outcome"] == "timeout"));

    // The sixth is refused at once, nothing is stored and the worker hears
    // nothing; the commands stay listed and Cockpit says it answers nothing.
    let refused = s.invoke(&p, &s.ada, &s.quiet, "rzut", json!({ "dice": "2d6" }), "sixth").await;
    assert_eq!(refused.status, 503, "{}", refused.text());
    assert_eq!(code_of(&refused), "bot_unavailable");
    assert_eq!(s.total("SELECT COUNT(*) FROM \"BotInteractions\""), 5);
    assert_eq!(s.post_time(&s.quiet, &s.ada), None, "no slow-mode time was taken");
    assert!(invokes(&mut p.bot, 300).await.is_empty());
    assert_eq!(s.listed(&s.ada, &s.orbit, &s.quiet).await, ["dice/rzut", "dice/status"]);
    assert!(!s.answering(&p.app).await);

    // After the pause one invocation is dispatched, as a trial: another at the
    // same time is refused.
    tokio::time::sleep(Duration::from_millis(2700)).await;
    let trial = s.roll(&p, &s.ada, &s.games, "trial").await;
    let second = s.invoke(&p, &s.ben, &s.games, "rzut", json!({ "dice": "2d6" }), "second").await;
    assert_eq!(second.status, 503, "{}", second.text());
    let sent = p.bot.frame_of("command.invoke").await;
    assert_eq!(sent["interactionId"], trial);
    assert!(!s.answering(&p.app).await, "still not known to answer");

    // Its reply resumes dispatch.
    message_of(&reply(&mut p.bot, &trial, "2d6 → 8").await);
    assert!(s.answering(&p.app).await);
    let after = s.roll(&p, &s.ben, &s.games, "after").await;
    assert_eq!(p.bot.frame_of("command.invoke").await["interactionId"], after);
}

#[tokio::test]
async fn restart_the_instance_with_an_interaction_pending_and_do_not_reply_after_the_expiry_the_callers_get_interactions_id_says_timeout_a_reply_sent_then_gets_expired() {
    let folder = TempDir::new();
    let extra = [MANY, EXPIRY, ("Testing__BotWindowMs", "3000")];
    let s = Scene::on(Server::start_in(folder.path(), &extra).await).await;
    let p = s.play().await;
    // One whose window runs out while the instance is down, and one that is
    // still running when it comes back: the sweep at start ends the first, and
    // the worker's sleep ends the second.
    let past = s.roll(&p, &s.ada, &s.games, "r1").await;
    let later = s.roll(&p, &s.ben, &s.games, "r2").await;
    let token = p.token.clone();
    let Scene { server, ada, ben, orbit, games, .. } = s;
    drop(p);
    assert!(server.stop().await);
    rusqlite::Connection::open(folder.path().join("db/stellarr.db"))
        .unwrap()
        .execute(
            "UPDATE \"BotInteractions\" SET \"ExpiresAt\" = ?2 WHERE \"Id\" = ?1",
            params![id(&past), Timestamp::now().minus(Duration::from_secs(60))],
        )
        .unwrap();

    let second = Server::start_in(folder.path(), &extra).await;
    let client = second.sign_in(&ada).await;
    let reader = second.sign_in(&ben).await;
    // The one past its expiry is a timeout as soon as the worker has started;
    // the other is pending until its own expiry, and then a timeout.
    assert_eq!(settled_outcome(&client, &past).await, told(&past, &games, "timeout"));
    assert_eq!(settled_outcome(&reader, &later).await, told(&later, &games, "timeout"));

    // A reply sent then gets `expired`.
    let mut bot = BotClient::connect(second.address(), &token).await;
    assert_eq!(error_of(&reply(&mut bot, &past, "2d6 → 8").await), "expired");
    assert_eq!(error_of(&reply(&mut bot, &later, "2d6 → 8").await), "expired");
    let history = call(&client, Method::GET, &format!("/api/channels/{games}/messages"), &orbit, None).await.json::<Value>();
    assert!(history["messages"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn disable_the_invokers_account_while_the_handler_is_running_the_late_reply_cannot_commit() {
    let s = Scene::with(&[MANY]).await;
    let mut p = s.play().await;
    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    let other = s.roll(&p, &s.ben, &s.games, "r2").await;

    s.server.database().execute("UPDATE \"Users\" SET \"IsDisabled\" = 1 WHERE \"Id\" = ?1", [id(&s.ada.id)]).unwrap();

    assert_eq!(error_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await), "access_revoked");
    assert_eq!(s.row(&interaction).state, 4);
    assert_eq!(s.bot_messages(&s.games), 0);
    // Somebody else's account is nothing to the other interaction.
    message_of(&reply(&mut p.bot, &other, "2d6 → 8").await);
}

#[tokio::test]
async fn restore_a_backup_taken_before_the_credential_was_rotated_the_token_of_the_backup_and_the_newer_one_are_both_closed_with_4401_a_credential_generated_after_the_restore_connects_no_interaction_row_is_left() {
    let folder = TempDir::new();
    std::fs::create_dir_all(folder.path().join("db")).unwrap();
    let s = Scene::on(Server::start_in(folder.path(), &[MANY]).await).await;
    let p = s.play().await;
    // A row the backup holds.
    let pending = s.roll(&p, &s.ada, &s.games, "r1").await;
    assert_eq!(s.row(&pending).state, 0);

    let started = s
        .owner
        .client
        .post_json("/api/cockpit/backups", &json!({"database": true, "objects": true, "keys": true, "instance": true}))
        .await;
    assert_eq!(started.status, 202, "{}", started.text());
    let list = crate::backups::settled(&s.owner.client).await;
    let archive = folder.path().join("backups").join(list["backups"][0]["id"].as_str().unwrap());

    // The credential is rotated after the backup.
    let rotated = s.cockpit(Method::POST, &format!("/api/cockpit/bots/{}/credential", p.app), None).await;
    assert_eq!(rotated.status, 200, "{}", rotated.text());
    let newer = rotated.json::<Value>()["token"].as_str().unwrap().to_string();
    let (older, app) = (p.token.clone(), p.app.clone());
    let Scene { server, owner, .. } = s;
    drop(p);
    assert!(server.stop().await);

    let applied = stellarr_api::backups::restore::apply(&archive, folder.path(), Timestamp::now());
    assert!(applied.is_ok(), "{applied:?}");

    let second = Server::start_in(folder.path(), &[MANY]).await;
    // Both tokens are closed, whichever the copy holds.
    assert_eq!(BotClient::closed_at_once(second.address(), &older).await.0, 4401);
    assert_eq!(BotClient::closed_at_once(second.address(), &newer).await.0, 4401);
    // No interaction row is left; the catalog stands as the copy has it.
    let database = rusqlite::Connection::open(folder.path().join("db/stellarr.db")).unwrap();
    let rows: i64 = database.query_row("SELECT COUNT(*) FROM \"BotInteractions\"", [], |row| row.get(0)).unwrap();
    assert_eq!(rows, 0);
    let installations: i64 = database.query_row("SELECT COUNT(*) FROM \"BotInstallations\"", [], |row| row.get(0)).unwrap();
    assert_eq!(installations, 1);
    drop(database);

    // The owner generates a credential after the restore, and it connects.
    let client = second.sign_in(&owner).await;
    let issued = client.send(Request::new(Method::POST, &format!("/api/cockpit/bots/{app}/credential"))).await;
    assert_eq!(issued.status, 200, "{}", issued.text());
    let token = issued.json::<Value>()["token"].as_str().unwrap().to_string();
    let bot = BotClient::connect(second.address(), &token).await;
    assert_eq!(bot.ready()["type"], "ready");
    assert!(second.stop().await);
}

// ---------------------------------------------------------------------------
// What the rows rely on

#[tokio::test]
async fn a_timeout_gives_the_slow_mode_time_back_and_tells_only_the_invoker() {
    let s = Scene::with(&[MANY, EXPIRY, WINDOW]).await;
    let mut p = s.play().await;
    let mut phone = s.hub(&s.ada).await;
    let mut desktop = s.hub(&s.ada).await;
    let mut other = s.hub(&s.ben).await;
    let mut moderator = s.hub(&s.cleo).await;

    let interaction = s.roll(&p, &s.ada, &s.quiet, "r1").await;
    assert!(s.post_time(&s.quiet, &s.ada).is_some());
    // While it is pending, slow mode holds her back, as after any post.
    assert_eq!(s.invoke(&p, &s.ada, &s.quiet, "rzut", json!({ "dice": "2d6" }), "r2").await.status, 429);
    p.bot.frame_of("command.invoke").await;

    assert_eq!(s.ended(&interaction).await, 3);
    let body = told(&interaction, &s.quiet, "timeout");
    assert_eq!(finished(&mut phone, 300).await, std::slice::from_ref(&body));
    assert_eq!(finished(&mut desktop, 100).await, std::slice::from_ref(&body));
    for hub in [&mut other, &mut moderator] {
        let heard = hub.quiet_for(Duration::from_millis(300)).await;
        assert!(heard.iter().all(|record| record["name"] != "CommandFinished"), "{heard:?}");
    }
    assert_eq!(s.post_time(&s.quiet, &s.ada), None, "the time is given back");
    assert_eq!(s.invoke(&p, &s.ada, &s.quiet, "rzut", json!({ "dice": "2d6" }), "r3").await.status, 202);
    // A late reply is `expired`.
    assert_eq!(error_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await), "expired");
}

#[tokio::test]
async fn the_route_answers_pending_each_outcome_and_404_to_another_member() {
    let s = Scene::with(&[MANY, EXPIRY, WINDOW]).await;
    let mut p = s.play().await;

    let pending = s.roll(&p, &s.ada, &s.games, "r1").await;
    let seen = s.outcome(&s.ada, &pending).await;
    assert_eq!(seen.status, 200, "{}", seen.text());
    assert_eq!(of_a_command(seen.json()), told(&pending, &s.games, "pending"));
    // Nobody else reads it, and an id that names nothing is the same 404.
    assert_eq!(s.outcome(&s.ben, &pending).await.status, 404);
    assert_eq!(s.outcome(&s.maya, &pending).await.status, 404);
    assert_eq!(s.outcome(&s.ada, "00000000-0000-4000-8000-000000000000").await.status, 404);
    assert_eq!(s.server.anonymous().get(&format!("/api/interactions/{pending}")).await.status, 401);

    let message = message_of(&reply(&mut p.bot, &pending, "2d6 → 8").await);
    assert_eq!(
        of_a_command(s.outcome(&s.ada, &pending).await.json()),
        json!({ "interactionId": pending, "channelId": s.games, "outcome": "answered", "messageId": message, "reason": null })
    );

    let declined = s.roll(&p, &s.ada, &s.games, "r2").await;
    decline(&mut p.bot, &declined, Some("Use 2d6.")).await;
    assert_eq!(
        of_a_command(s.outcome(&s.ada, &declined).await.json()),
        json!({ "interactionId": declined, "channelId": s.games, "outcome": "declined", "messageId": null, "reason": "Use 2d6." })
    );

    let timed_out = s.roll(&p, &s.ada, &s.games, "r3").await;
    assert_eq!(s.ended(&timed_out).await, 3);
    assert_eq!(of_a_command(s.outcome(&s.ada, &timed_out).await.json()), told(&timed_out, &s.games, "timeout"));

    let invalid = s.roll(&p, &s.ada, &s.games, "r4").await;
    make_role(&s.server, &s.orbit, 0);
    assert_eq!(s.ended(&invalid).await, 4);
    assert_eq!(of_a_command(s.outcome(&s.ada, &invalid).await.json()), told(&invalid, &s.games, "invalid"));
}

#[tokio::test]
async fn a_trial_that_times_out_doubles_the_pause() {
    let s = Scene::with(&[
        MANY,
        EXPIRY,
        ("Testing__BotWindowMs", "400"),
        ("Testing__BotBreakerPauseMs", "1000"),
        ("Testing__BotBreakerLongestMs", "4000"),
    ])
    .await;
    let mut p = s.play().await;
    s.time_out(&mut p, 5, "t").await;
    assert_eq!(s.invoke(&p, &s.ada, &s.games, "rzut", json!({ "dice": "2d6" }), "x").await.status, 503);

    // The pause is a second: a trial goes out, and nobody answers it.
    tokio::time::sleep(Duration::from_millis(1150)).await;
    let trial = s.roll(&p, &s.ada, &s.games, "trial1").await;
    assert_eq!(s.ended(&trial).await, 3);
    let timed_out = Instant::now();
    tokio::time::sleep(Duration::from_millis(50)).await;

    // The next pause is two seconds, not one.
    assert_eq!(s.invoke(&p, &s.ada, &s.games, "rzut", json!({ "dice": "2d6" }), "y").await.status, 503);
    tokio::time::sleep(Duration::from_millis(1150).saturating_sub(timed_out.elapsed())).await;
    assert_eq!(s.invoke(&p, &s.ada, &s.games, "rzut", json!({ "dice": "2d6" }), "z").await.status, 503, "a pause of one second would be over");
    tokio::time::sleep(Duration::from_millis(2350).saturating_sub(timed_out.elapsed())).await;
    let second = s.invoke(&p, &s.ada, &s.games, "rzut", json!({ "dice": "2d6" }), "trial2").await;
    assert_eq!(second.status, 202, "{}", second.text());
    assert!(!s.answering(&p.app).await);
}

#[tokio::test]
async fn a_reply_resets_the_count_of_timeouts() {
    let s = Scene::with(&[MANY, EXPIRY, ("Testing__BotWindowMs", "2000"), ("Testing__BotBreakerPauseMs", "5000")]).await;
    let mut p = s.play().await;
    s.time_out(&mut p, 4, "a").await;
    // An answer starts the count again.
    let answered = s.roll(&p, &s.ada, &s.games, "answered").await;
    message_of(&reply(&mut p.bot, &answered, "2d6 → 8").await);
    s.time_out(&mut p, 4, "b").await;
    assert!(s.answering(&p.app).await, "four in a row since the reply");
    let fifth = s.roll(&p, &s.ada, &s.games, "fifth").await;
    assert_eq!(s.ended(&fifth).await, 3);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(!s.answering(&p.app).await, "five in a row since the reply");
    assert_eq!(s.invoke(&p, &s.ada, &s.games, "rzut", json!({ "dice": "2d6" }), "sixth").await.status, 503);
}

#[tokio::test]
async fn a_decline_resets_the_count_of_timeouts() {
    let s = Scene::with(&[MANY, EXPIRY, ("Testing__BotWindowMs", "2000"), ("Testing__BotBreakerPauseMs", "5000")]).await;
    let mut p = s.play().await;
    s.time_out(&mut p, 4, "a").await;
    let declined = s.roll(&p, &s.ada, &s.games, "declined").await;
    assert_eq!(decline(&mut p.bot, &declined, None).await["declined"], true);
    s.time_out(&mut p, 4, "b").await;
    assert!(s.answering(&p.app).await, "four in a row since the decline");
    let accepted = s.invoke(&p, &s.ada, &s.games, "rzut", json!({ "dice": "2d6" }), "next").await;
    assert_eq!(accepted.status, 202, "{}", accepted.text());
}

#[tokio::test]
async fn a_timeout_after_the_workers_connection_was_superseded_or_dropped_is_not_counted() {
    let s = Scene::with(&[
        MANY,
        EXPIRY,
        ("Testing__BotWindowMs", "1500"),
        ("Testing__BotSupersedeGuardMs", "50"),
    ])
    .await;
    let mut p = s.play().await;

    // Five invocations are left pending by a connection that a newer one
    // supersedes before their expiry.
    let mut left = Vec::new();
    for at in 0..5 {
        left.push(s.roll(&p, &s.ada, &s.games, &format!("s{at}")).await);
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut second = BotClient::connect(s.address(), &p.token).await;
    assert_eq!(p.bot.close().await.0, 4001);
    for interaction in &left {
        assert_eq!(s.ended(interaction).await, 3);
    }
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(s.answering(&p.app).await, "none of the five counted");
    let sixth = s.roll(&p, &s.ada, &s.games, "sixth").await;
    assert_eq!(second.frame_of("command.invoke").await["interactionId"], sixth, "dispatch goes on");

    // Five more are left pending by a connection that is dropped, and another
    // takes its place after their expiry.
    let mut left = Vec::new();
    for at in 0..5 {
        left.push(s.roll(&p, &s.ben, &s.games, &format!("d{at}")).await);
    }
    second.hang_up().await;
    for interaction in &left {
        assert_eq!(s.ended(interaction).await, 3);
    }
    tokio::time::sleep(Duration::from_millis(150)).await;
    let mut third = BotClient::connect(s.address(), &p.token).await;
    assert!(s.answering(&p.app).await, "none of those counted either");
    let seventh = s.roll(&p, &s.ben, &s.games, "seventh").await;
    assert_eq!(third.frame_of("command.invoke").await["interactionId"], seventh);
}

#[tokio::test]
async fn hooks_invalidate_pending_for_a_channel_an_installation_and_an_application_tells_the_invoker_invalid() {
    let s = Scene::with(&[MANY]).await;
    let p = s.play().await;
    let mut hub = s.hub(&s.ada).await;
    let mut other = s.hub(&s.ben).await;

    // A channel of an installation: only what is pending there ends.
    let in_games = s.roll(&p, &s.ada, &s.games, "r1").await;
    let in_quiet = s.roll(&p, &s.ada, &s.quiet, "r2").await;
    let in_secret = s.roll(&p, &s.ada, &s.secret, "r3").await;
    s.select(&p.app, &[&s.quiet, &s.secret]).await;
    assert_eq!(finished(&mut hub, 500).await, [told(&in_games, &s.games, "invalid")]);
    assert_eq!((s.row(&in_games).state, s.row(&in_quiet).state, s.row(&in_secret).state), (4, 0, 0));

    // The installation: the rest ends.
    s.uninstall(&p.app).await;
    let mut heard = finished(&mut hub, 500).await;
    heard.sort_by_key(|body| body["interactionId"].to_string());
    let mut expected = vec![told(&in_quiet, &s.quiet, "invalid"), told(&in_secret, &s.secret, "invalid")];
    expected.sort_by_key(|body| body["interactionId"].to_string());
    assert_eq!(heard, expected);
    assert_eq!(s.post_time(&s.quiet, &s.ada), None, "the time came back");

    // The application: a rotation ends what a reinstall has pending.
    let installation = s.install(&s.orbit, &p.app, &[&s.games]).await;
    let p = Play { installation, ..p };
    let one = s.roll(&p, &s.ada, &s.games, "r4").await;
    let two = s.roll(&p, &s.ben, &s.games, "r5").await;
    let rotated = s.cockpit(Method::POST, &format!("/api/cockpit/bots/{}/credential", p.app), None).await;
    assert_eq!(rotated.status, 200, "{}", rotated.text());
    assert_eq!(finished(&mut hub, 500).await, [told(&one, &s.games, "invalid")]);
    assert_eq!(finished(&mut other, 100).await, [told(&two, &s.games, "invalid")], "each invoker is told of their own");
    assert_eq!((s.row(&one).state, s.row(&two).state), (4, 4));
}

#[tokio::test]
async fn the_housekeeping_removes_an_ended_interaction_after_its_window_and_never_a_pending_one() {
    let folder = TempDir::new();
    let s = Scene::on(Server::start_in(folder.path(), &[MANY]).await).await;
    let mut p = s.play().await;
    let old = s.roll(&p, &s.ada, &s.games, "old").await;
    let recent = s.roll(&p, &s.ben, &s.games, "recent").await;
    let pending = s.roll(&p, &s.cleo, &s.games, "pending").await;
    message_of(&reply(&mut p.bot, &old, "2d6 → 8").await);
    message_of(&reply(&mut p.bot, &recent, "2d6 → 8").await);
    // The first ended, and its window with it, six minutes ago; the pending
    // one is as old, and its window long gone, but it has not ended.
    let long_ago = Timestamp::now().minus(Duration::from_secs(6 * 60));
    let database = s.server.database();
    database
        .execute(
            "UPDATE \"BotInteractions\" SET \"CreatedAt\" = ?2, \"EndedAt\" = ?2 WHERE \"Id\" = ?1",
            params![id(&old), long_ago],
        )
        .unwrap();
    database
        .execute(
            "UPDATE \"BotInteractions\" SET \"CreatedAt\" = ?2, \"ExpiresAt\" = ?2 WHERE \"Id\" = ?1",
            params![id(&pending), long_ago],
        )
        .unwrap();
    drop(database);
    let Scene { server, .. } = s;
    drop(p);
    assert!(server.stop().await);

    // The housekeeping runs at the start of the instance once the worker is
    // named; the worker that ends interactions is not, so nothing ends the
    // pending one.
    let second = Server::start_in(
        folder.path(),
        &[("Testing__Workers", "housekeeping"), ("Maintenance__InitialDelayMinutes", "0")],
    )
    .await;
    for _ in 0..200 {
        if second.log().iter().any(|line| line.contains("Maintenance removed")) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let mut kept: Vec<String> = second
        .database()
        .prepare("SELECT \"Id\" FROM \"BotInteractions\"")
        .unwrap()
        .query_map([], |row| row.get::<_, Id>(0))
        .unwrap()
        .map(|found| found.unwrap().to_string())
        .collect();
    kept.sort();
    let mut expected = vec![recent, pending];
    expected.sort();
    assert_eq!(kept, expected);
}

#[tokio::test]
async fn cockpits_answering_is_false_while_the_breaker_is_open_and_the_commands_stay_listed() {
    let s = Scene::with(&[MANY, EXPIRY, ("Testing__BotWindowMs", "300"), ("Testing__BotBreakerPauseMs", "5000")]).await;
    let mut p = s.play().await;
    assert!(s.answering(&p.app).await);
    s.time_out(&mut p, 5, "t").await;
    assert!(!s.answering(&p.app).await);
    assert_eq!(s.listed(&s.ada, &s.orbit, &s.games).await, ["dice/rzut", "dice/status"]);
}

#[tokio::test]
async fn a_reply_is_measured_after_trimming_and_the_trimmed_text_is_stored_and_digested() {
    let s = Scene::with(&[MANY]).await;
    let mut p = s.play().await;

    // Blank after trimming, and over 2,000 units after trimming.
    let first = s.roll(&p, &s.ada, &s.games, "r1").await;
    assert_eq!(error_of(&reply(&mut p.bot, &first, " \n\u{a0}\t\u{2003}").await), "invalid_reply");
    assert_eq!(error_of(&reply(&mut p.bot, &first, &format!("  {}  ", "a".repeat(2001))).await), "invalid_reply");
    assert_eq!(s.row(&first).state, 0);

    // 2,000 units of text with white space around them is a reply, stored
    // trimmed.
    let long = format!(" \n{}\u{2003}", "a".repeat(2000));
    let stored = message_of(&reply(&mut p.bot, &first, &long).await);
    let history = s.history(&s.ada, &s.games).await;
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["content"], "a".repeat(2000));
    // A retry that differs only in the white space around the text is the
    // same reply; another text is not.
    assert_eq!(message_of(&reply(&mut p.bot, &first, &"a".repeat(2000)).await), stored);
    assert_eq!(message_of(&reply(&mut p.bot, &first, &format!("\t{}", "a".repeat(2000))).await), stored);
    assert_eq!(error_of(&reply(&mut p.bot, &first, "b").await), "conflict");
    assert_eq!(s.bot_messages(&s.games), 1);
}

#[tokio::test]
async fn a_retry_of_an_answered_reply_gets_the_first_message_only_while_the_installation_still_exists_with_the_channel_selected_and_its_application_is_enabled() {
    let s = Scene::with(&[MANY]).await;
    let mut p = s.play().await;
    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    let first = message_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await);
    assert_eq!(message_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await), first);

    // The application is disabled: the retry is refused (the worker's
    // connection is closed with 4403, so it connects again once enabled).
    let off = s.cockpit(Method::PATCH, &format!("/api/cockpit/bots/{}", p.app), Some(json!({ "enabled": false }))).await;
    assert_eq!(off.status, 200, "{}", off.text());
    assert_eq!(p.bot.close().await.0, 4403);
    let on = s.cockpit(Method::PATCH, &format!("/api/cockpit/bots/{}", p.app), Some(json!({ "enabled": true }))).await;
    assert_eq!(on.status, 200, "{}", on.text());
    let mut bot = BotClient::connect(s.address(), &p.token).await;
    assert_eq!(message_of(&reply(&mut bot, &interaction, "2d6 → 8").await), first, "enabled again");
    // The disabled window itself, with the row read directly: the app is off.
    s.server.database().execute("UPDATE \"BotApps\" SET \"IsEnabled\" = 0", []).unwrap();
    assert_eq!(error_of(&reply(&mut bot, &interaction, "2d6 → 8").await), "access_revoked");
    s.server.database().execute("UPDATE \"BotApps\" SET \"IsEnabled\" = 1", []).unwrap();

    // The channel is deselected.
    s.select(&p.app, &[&s.quiet, &s.secret]).await;
    assert_eq!(error_of(&reply(&mut bot, &interaction, "2d6 → 8").await), "access_revoked");
    s.select(&p.app, &[&s.games, &s.quiet, &s.secret]).await;
    assert_eq!(message_of(&reply(&mut bot, &interaction, "2d6 → 8").await), first);

    // A different text is a conflict whatever the grant is, and the
    // installation going makes the identical retry a refusal.
    assert_eq!(error_of(&reply(&mut bot, &interaction, "2d6 → 9").await), "conflict");
    s.uninstall(&p.app).await;
    assert_eq!(error_of(&reply(&mut bot, &interaction, "2d6 → 8").await), "access_revoked");
    assert_eq!(s.bot_messages(&s.games), 1);
}

#[tokio::test]
async fn the_worker_leaves_a_pending_row_inside_its_window_alone() {
    // A window of 15 seconds, the contract's own: the worker is running and
    // sleeping to the expiry, and an acceptance rings it.
    let s = Scene::with(&[MANY, EXPIRY]).await;
    let mut p = s.play().await;
    let interaction = s.roll(&p, &s.ada, &s.games, "r1").await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(s.row(&interaction).state, 0);
    message_of(&reply(&mut p.bot, &interaction, "2d6 → 8").await);
    assert_eq!(s.row(&interaction).state, 1);
}
