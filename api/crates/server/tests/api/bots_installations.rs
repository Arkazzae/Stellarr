//! What a server owner does with bots, `/api/admin/bots`: browse what the
//! instance offers, install a bot for some text channels, change the channels,
//! accept a revision or an operator the owner was shown, and uninstall. Only
//! an owner or administrator does any of it. The instance owner's side, the catalog in
//! Cockpit, is `bots_cockpit.rs`; the gateway does not exist yet, so a bot is
//! marked paired by writing `PairedAt` through the test's own connection, and
//! an approval is aged the same way to pass a limit.

use std::time::Duration;

use http::Method;
use rusqlite::params;
use serde_json::{Value, json};
use stellarr_api::messages::post::{Marker, post_integration};
use stellarr_api::values::{Id, Timestamp};
use stellarr_messages::{Language, Messages};

use crate::support::{Client, HubClient, Person, Request, Response, Server, TempDir};

const COOKIE: &str = "stellarr-dev-session";
const SERVER_HEADER: &str = "X-Stellarr-Server";
const OPERATOR_URL: &str = "https://dice.example";
const MANAGE_SERVER: i64 = 1;
const UNKNOWN: &str = "00000000-0000-4000-8000-000000000000";
const DAY: u64 = 86_400;

/// Dice, with two commands. `patch` changes the manifest before it is written
/// out.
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

/// An update that needs the owner's consent: the option `sides` is added.
fn consent(version: &str) -> String {
    consent_to(version, "sides")
}

/// The same, adding the option `option`, for an update that follows another.
fn consent_to(version: &str, option: &str) -> String {
    dice(version, |value| {
        value["commands"][0]["options"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "name": option, "description": "Sides of a die", "type": "integer", "required": false }));
    })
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

/// What a test needs of the instance: its owner, `maya` who owns two servers,
/// `ada` and `ben` who are members of the first (`ben` holds `manageServer`),
/// and `nils`, who is on neither.
struct Scene {
    server: Server,
    owner: Person,
    maya: Person,
    ada: Person,
    ben: Person,
    nils: Person,
    orbit: String,
    crew: String,
    /// The channels of `orbit`: two text channels and a voice one.
    general: String,
    lounge: String,
    voice: String,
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

fn add_channel(server: &Server, server_id: &str, name: &str, kind: i64) -> String {
    let made = Id::random();
    server
        .database()
        .execute(
            "INSERT INTO \"Channels\" (\"Id\", \"ServerId\", \"Name\", \"Kind\", \"Position\", \"Topic\", \"SlowModeSeconds\", \"HideAfterInactivityHours\", \"UserLimit\", \"SectionId\")
             VALUES (?1, ?2, ?3, ?4, 40, '', 0, 0, 0, NULL)",
            params![made, server_id.to_uppercase(), name, kind],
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

/// Gives the person a second step, passed `passed_ago` seconds ago, or never.
fn second_step(server: &Server, person: &Person, passed_ago: Option<u64>) {
    let db = server.database();
    let user = person.id.to_uppercase();
    let present: bool = db
        .query_row("SELECT EXISTS (SELECT 1 FROM \"MfaMethods\" WHERE \"UserId\" = ?1)", [&user], |row| row.get(0))
        .unwrap();
    if !present {
        db.execute(
            "INSERT INTO \"MfaMethods\" (\"Id\", \"UserId\", \"Type\", \"Name\", \"CreatedAt\", \"ConfirmedAt\") VALUES (?1, ?2, 'totp', 'Phone', ?3, ?3)",
            params![Id::random().to_db_text(), user, Timestamp::now()],
        )
        .unwrap();
    }
    let completed = passed_ago.map(|seconds| Timestamp::now().minus(Duration::from_secs(seconds)));
    db.execute("UPDATE \"UserSessions\" SET \"MfaCompletedAt\" = ?2 WHERE \"UserId\" = ?1", params![user, completed]).unwrap();
}

async fn call(client: &Client, method: Method, path: &str, server: &str, body: Option<Value>) -> Response {
    let mut request = Request::new(method, path).header(SERVER_HEADER, server);
    if let Some(body) = body {
        request = request.json(&body);
    }
    client.send(request).await
}

impl Scene {
    async fn new() -> Scene {
        Scene::on(Server::start().await).await
    }

    async fn with(extra: &[(&str, &str)]) -> Scene {
        Scene::on(Server::start_with(extra).await).await
    }

    async fn on(server: Server) -> Scene {
        let owner = server.found("owner").await;
        let maya = server.register("maya").await;
        let ada = server.register("ada").await;
        let ben = server.register("ben").await;
        let nils = server.register("nils").await;
        let mut made = Vec::new();
        for name in ["Orbit", "Crew"] {
            let response = maya.client.post_json("/api/servers", &json!({ "name": name })).await;
            assert_eq!(response.status, 201, "{}", response.text());
            made.push(response.json::<Value>()["id"].as_str().unwrap().to_string());
        }
        let crew = made.pop().unwrap();
        let orbit = made.pop().unwrap();
        let invite = call(&maya.client, Method::POST, "/api/admin/invites", &orbit, Some(json!({}))).await;
        assert_eq!(invite.status, 201, "{}", invite.text());
        let code = invite.json::<Value>()["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
        for member in [&ada, &ben] {
            let joined = member.client.post_json(&format!("/api/invites/{code}/join"), &json!({})).await;
            assert_eq!(joined.status, 200, "{}", joined.text());
        }
        grant(&server, &orbit, &ben, MANAGE_SERVER);
        let general = channel_of(&server, &orbit, "general");
        let lounge = add_channel(&server, &orbit, "lounge", 0);
        let voice = add_channel(&server, &orbit, "table", 1);
        let crew_general = channel_of(&server, &crew, "general");
        Scene { server, owner, maya, ada, ben, nils, orbit, crew, general, lounge, voice, crew_general }
    }

    // ---- Cockpit, as the instance owner

    async fn cockpit(&self, method: Method, path: &str, body: Option<Value>) -> Response {
        let mut request = Request::new(method, path);
        if let Some(body) = body {
            request = request.json(&body);
        }
        self.owner.client.send(request).await
    }

    /// Admits `text` and returns the bot's id.
    async fn admitted(&self, text: &str) -> String {
        let response = self.cockpit(Method::POST, "/api/cockpit/bots", Some(json!({ "manifest": text, "operator": operator() }))).await;
        assert_eq!(response.status, 201, "{}", response.text());
        response.json::<Value>()["bot"]["id"].as_str().unwrap().to_string()
    }

    /// What the gateway does when the worker first connects.
    fn pair(&self, app: &str) {
        self.server
            .database()
            .execute("UPDATE \"BotApps\" SET \"PairedAt\" = ?2 WHERE \"Id\" = ?1", params![id(app), Timestamp::now()])
            .unwrap();
    }

    /// Admitted and paired: what a server owner is offered.
    async fn ready(&self, text: &str) -> String {
        let app = self.admitted(text).await;
        self.pair(&app);
        app
    }

    async fn approve(&self, app: &str, text: &str) -> Response {
        self.cockpit(Method::POST, &format!("/api/cockpit/bots/{app}/revisions"), Some(json!({ "manifest": text }))).await
    }

    async fn edit(&self, app: &str, body: Value) -> Response {
        self.cockpit(Method::PATCH, &format!("/api/cockpit/bots/{app}"), Some(body)).await
    }

    async fn set_grace(&self, days: i64) -> Response {
        let body = json!({
            "instanceName": "Orbit", "timeZone": "UTC", "mailingEnabled": false, "mailFromAddress": "",
            "inviteMailEnabled": true, "recoveryMailEnabled": true, "alertMailEnabled": false,
            "backupRetentionDays": 14, "logRetentionDays": 30, "orphanObjectRetentionDays": 1,
            "automaticCleanupEnabled": true, "botRevisionGraceDays": days
        });
        let response = self.cockpit(Method::PUT, "/api/cockpit/settings", Some(body)).await;
        assert_eq!(response.status, 200, "{}", response.text());
        response
    }

    /// Makes the approval of `version` `days` old.
    fn age(&self, app: &str, version: &str, days: u64) {
        let at = Timestamp::now().minus(Duration::from_secs(days * DAY));
        let changed = self
            .server
            .database()
            .execute("UPDATE \"BotRevisions\" SET \"ApprovedAt\" = ?3 WHERE \"AppId\" = ?1 AND \"Version\" = ?2", params![id(app), version, at])
            .unwrap();
        assert_eq!(changed, 1);
    }

    fn approved_at(&self, app: &str, version: &str) -> Timestamp {
        self.server
            .database()
            .query_row("SELECT \"ApprovedAt\" FROM \"BotRevisions\" WHERE \"AppId\" = ?1 AND \"Version\" = ?2", params![id(app), version], |row| row.get(0))
            .unwrap()
    }

    // ---- the server owner's routes, as `who` on `server`

    async fn list_as(&self, who: &Person, server: &str) -> Response {
        call(&who.client, Method::GET, "/api/admin/bots", server, None).await
    }

    async fn install_as(&self, who: &Person, server: &str, app: &str, channels: &[&str]) -> Response {
        call(&who.client, Method::POST, &format!("/api/admin/bots/{app}/install"), server, Some(json!({ "channelIds": channels }))).await
    }

    async fn channels_as(&self, who: &Person, server: &str, app: &str, channels: &[&str]) -> Response {
        call(&who.client, Method::PUT, &format!("/api/admin/bots/{app}/channels"), server, Some(json!({ "channelIds": channels }))).await
    }

    async fn accept_as(&self, who: &Person, server: &str, app: &str, body: Value) -> Response {
        call(&who.client, Method::POST, &format!("/api/admin/bots/{app}/accept"), server, Some(body)).await
    }

    async fn uninstall_as(&self, who: &Person, server: &str, app: &str) -> Response {
        call(&who.client, Method::DELETE, &format!("/api/admin/bots/{app}"), server, None).await
    }

    /// Maya on Orbit, where most tests happen.
    async fn install(&self, app: &str, channels: &[&str]) -> Response {
        self.install_as(&self.maya, &self.orbit, app, channels).await
    }

    async fn set_channels(&self, app: &str, channels: &[&str]) -> Response {
        self.channels_as(&self.maya, &self.orbit, app, channels).await
    }

    async fn accept(&self, app: &str, body: Value) -> Response {
        self.accept_as(&self.maya, &self.orbit, app, body).await
    }

    async fn uninstall(&self, app: &str) -> Response {
        self.uninstall_as(&self.maya, &self.orbit, app).await
    }

    async fn listed(&self, server: &str) -> Vec<Value> {
        let response = self.list_as(&self.maya, server).await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json::<Value>()["bots"].as_array().unwrap().clone()
    }

    /// The entry of the bot in Orbit's list.
    async fn entry(&self, app: &str) -> Value {
        self.entry_on(&self.orbit, app).await
    }

    async fn entry_on(&self, server: &str, app: &str) -> Value {
        self.listed(server)
            .await
            .into_iter()
            .find(|entry| entry["app"]["id"] == app)
            .unwrap_or_else(|| panic!("{app} is not listed on {server}"))
    }

    async fn state_of(&self, app: &str) -> String {
        self.entry(app).await["installation"]["state"].as_str().unwrap_or("none").to_string()
    }

    // ---- the database

    fn count(&self, sql: &str) -> i64 {
        self.server.database().query_row(sql, [], |row| row.get(0)).unwrap()
    }

    /// Every cell of the query as text, a row at a time.
    fn rows(&self, sql: &str) -> Vec<Vec<String>> {
        let db = self.server.database();
        let mut statement = db.prepare(sql).expect("a statement");
        let columns = statement.column_count();
        statement
            .query_map([], |row| {
                (0..columns)
                    .map(|c| {
                        Ok(match row.get::<_, rusqlite::types::Value>(c)? {
                            rusqlite::types::Value::Null => String::new(),
                            rusqlite::types::Value::Integer(number) => number.to_string(),
                            rusqlite::types::Value::Real(number) => number.to_string(),
                            rusqlite::types::Value::Text(text) => text,
                            rusqlite::types::Value::Blob(bytes) => format!("(bytes {})", bytes.len()),
                        })
                    })
                    .collect()
            })
            .expect("rows")
            .collect::<Result<_, _>>()
            .expect("rows")
    }

    /// The author row of the installation of the bot on Orbit.
    fn author_of(&self, app: &str) -> Id {
        self.server
            .database()
            .query_row(
                "SELECT \"AuthorId\" FROM \"BotInstallations\" WHERE \"AppId\" = ?1 AND \"ServerId\" = ?2",
                params![id(app), id(&self.orbit)],
                |row| row.get(0),
            )
            .unwrap()
    }

    fn author_name(&self, author: Id) -> Option<String> {
        self.server
            .database()
            .query_row("SELECT \"DisplayName\" FROM \"Users\" WHERE \"Id\" = ?1", [author], |row| row.get(0))
            .ok()
    }

    /// A message by the bot's author row, in Orbit's general.
    fn speak_as(&self, author: Id) {
        post_integration(
            &self.server.database(),
            &Messages::new(Language::English),
            id(&self.orbit),
            author,
            id(&self.general),
            "2d6 = 8",
            &Marker::bot(id(&self.maya.id), "rzut"),
        )
        .unwrap_or_else(|stop| panic!("not posted: {stop:?}"));
    }

    /// Every line of the server's audit about bots: action, summary, actor,
    /// target type, target id, target name, changes.
    fn audit(&self, server: &str) -> Vec<Vec<String>> {
        self.rows(&format!(
            "SELECT \"Action\", \"Summary\", \"ActorId\", \"TargetType\", \"TargetId\", \"TargetName\", \"ChangesJson\"
             FROM \"ServerAuditEntries\" WHERE \"ServerId\" = '{}' AND (\"Action\" LIKE 'bot.%' OR \"Summary\" LIKE '%the bot %')
             ORDER BY \"CreatedAt\", rowid",
            server.to_uppercase()
        ))
    }

    /// A connection of `who` that follows `server`, quiet.
    async fn hub(&self, who: &Person, server: &str) -> HubClient {
        let mut hub = HubClient::connect_to(self.server.address(), &format!("?serverId={server}"), &cookie(who)).await;
        hub.quiet_for(Duration::from_millis(400)).await;
        hub
    }
}

/// The servers a connection was told the commands changed in, within `wait`.
async fn told(hub: &mut HubClient, wait: u64) -> Vec<String> {
    hub.quiet_for(Duration::from_millis(wait))
        .await
        .into_iter()
        .filter(|record| record["name"] == "ChannelCommandsChanged")
        .map(|record| record["data"]["serverId"].as_str().unwrap().to_string())
        .collect()
}

fn code(response: &Response) -> String {
    response.json::<Value>()["code"].as_str().unwrap_or("").to_string()
}

fn seconds(text: &Value) -> i64 {
    Timestamp::parse(text.as_str().unwrap_or_else(|| panic!("not a time: {text}")))
        .unwrap_or_else(|| panic!("not a time: {text}"))
        .unix_seconds()
}

// ---------------------------------------------------------------------------
// The acceptance rows

#[tokio::test]
async fn leave_an_approved_update_unaccepted_past_the_limit_set_in_cockpit_the_installation_is_flagged_for_its_owner_and_accepting_restores_it() {
    let s = Scene::new().await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    assert_eq!(s.set_grace(7).await.status, 200);
    let installed = s.install(&app, &[&s.general]).await;
    assert_eq!(installed.status, 200, "{}", installed.text());
    assert_eq!(s.approve(&app, &consent("1.1.0")).await.status, 200);

    // The update waits for its owner, and the installation works meanwhile.
    let waiting = s.entry(&app).await;
    assert_eq!(waiting["installation"]["state"], "active");
    assert_eq!(waiting["installation"]["version"], "1.0.0");
    assert_eq!(waiting["installation"]["pending"]["version"], "1.1.0");
    s.age(&app, "1.1.0", 6);
    assert_eq!(s.state_of(&app).await, "active", "six of the seven days have passed");

    // The seven days are over: the installation is flagged for its owner, who
    // is still shown what waits.
    s.age(&app, "1.1.0", 8);
    let flagged = s.entry(&app).await;
    assert_eq!(flagged["installation"]["state"], "awaiting-revision");
    assert_eq!(flagged["installation"]["version"], "1.0.0");
    assert_eq!(flagged["installation"]["pending"]["version"], "1.1.0");
    assert_eq!(flagged["installation"]["channelIds"], json!([s.general]), "its channels are kept");
    // The same read for everybody else is a refusal, not a state.
    assert_eq!(s.list_as(&s.ada, &s.orbit).await.status, 403);

    // The limit is the instance owner's to move, and applies at once.
    assert_eq!(s.set_grace(30).await.status, 200);
    assert_eq!(s.state_of(&app).await, "active");
    assert_eq!(s.set_grace(7).await.status, 200);
    assert_eq!(s.state_of(&app).await, "awaiting-revision");

    // Accepting the revision restores it.
    let accepted = s.accept(&app, json!({ "version": "1.1.0" })).await;
    assert_eq!(accepted.status, 200, "{}", accepted.text());
    let entry = accepted.json::<Value>();
    assert_eq!(entry["installation"]["state"], "active");
    assert_eq!(entry["installation"]["version"], "1.1.0");
    assert_eq!(entry["installation"]["pending"], Value::Null);
    assert_eq!(s.state_of(&app).await, "active");
}

#[tokio::test]
async fn approve_an_update_that_only_changes_a_description_every_installation_shows_it_at_once_and_stays_installed() {
    let s = Scene::new().await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    assert_eq!(s.install(&app, &[&s.general]).await.status, 200);
    assert_eq!(s.install_as(&s.maya, &s.crew, &app, &[&s.crew_general]).await.status, 200);
    let before = s.entry(&app).await["app"]["description"].clone();
    assert_eq!(before, "Roll dice in a selected channel.");

    let approved = s.approve(&app, &dice("1.0.1", |v| v["description"] = "Roll dice, nothing else.".into())).await;

    assert_eq!(approved.status, 200, "{}", approved.text());
    assert_eq!(approved.json::<Value>()["moved"], 2);
    for (server, channel) in [(&s.orbit, &s.general), (&s.crew, &s.crew_general)] {
        let entry = s.entry_on(server, &app).await;
        assert_eq!(entry["app"]["description"], "Roll dice, nothing else.", "{server}");
        assert_eq!(entry["app"]["version"], "1.0.1");
        let installation = &entry["installation"];
        assert_eq!(installation["state"], "active", "{server}");
        assert_eq!(installation["version"], "1.0.1");
        assert_eq!(installation["pending"], Value::Null);
        assert_eq!(installation["channelIds"], json!([channel]));
    }
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotInstallations\""), 2);
}

#[tokio::test]
async fn delete_the_last_selected_channel_the_installation_remains_and_is_flagged_for_the_owner() {
    let s = Scene::new().await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    assert_eq!(s.install(&app, &[&s.lounge]).await.status, 200);
    let author = s.author_of(&app);
    let installation: String = s.rows("SELECT \"Id\" FROM \"BotInstallations\"")[0][0].clone();

    let deleted = call(&s.maya.client, Method::DELETE, &format!("/api/admin/channels/{}", s.lounge), &s.orbit, None).await;
    assert_eq!(deleted.status, 204, "{}", deleted.text());

    let entry = s.entry(&app).await;
    assert_eq!(entry["installation"]["state"], "needs-channel");
    assert_eq!(entry["installation"]["channelIds"], json!([]));
    assert_eq!(entry["installation"]["id"].as_str().unwrap().to_uppercase(), installation);
    assert_eq!(entry["installation"]["version"], "1.0.0", "its accepted revision survives");
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotInstallations\""), 1);
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotInstallationChannels\""), 0);
    assert_eq!(s.author_name(author).as_deref(), Some("Dice"), "its author row survives");

    // Choosing a channel again restores it, and so does the same state reached
    // by deselecting the last one.
    assert_eq!(s.set_channels(&app, &[&s.general]).await.json::<Value>()["installation"]["state"], "active");
    let emptied = s.set_channels(&app, &[]).await;
    assert_eq!(emptied.status, 200, "{}", emptied.text());
    assert_eq!(emptied.json::<Value>()["installation"]["state"], "needs-channel");
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotInstallations\""), 1, "an empty selection is not an uninstall");
    // Another channel of the server is not the one that was lost.
    assert_eq!(s.set_channels(&app, &[&s.general]).await.status, 200);
    assert_eq!(s.state_of(&app).await, "active");
}

#[tokio::test]
async fn install_or_accept_a_revision_without_a_fresh_second_step_under_a_policy_that_asks_for_one_refused_with_fresh_mfa_required() {
    let s = Scene::new().await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    let other = {
        let text = dice("1.0.0", |v| v["id"] = "coin".into());
        s.ready(&text).await
    };
    assert_eq!(s.install(&app, &[&s.general]).await.status, 200);
    assert_eq!(s.approve(&app, &consent("1.1.0")).await.status, 200);
    let audit_before = s.audit(&s.orbit).len();
    second_step(&s.server, &s.maya, Some(3600));

    let install = s.install(&other, &[&s.general]).await;
    let accept = s.accept(&app, json!({ "version": "1.1.0" })).await;

    for refused in [&install, &accept] {
        assert_eq!(refused.status, 403, "{}", refused.text());
        assert_eq!(code(refused), "fresh-mfa-required");
    }
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotInstallations\""), 1, "nothing was installed");
    assert_eq!(s.entry(&app).await["installation"]["version"], "1.0.0", "nothing was accepted");
    assert_eq!(s.audit(&s.orbit).len(), audit_before);
    // The others do not ask.
    assert_eq!(s.list_as(&s.maya, &s.orbit).await.status, 200);
    assert_eq!(s.set_channels(&app, &[&s.general, &s.lounge]).await.status, 200);
    // Never passed is as stale as long ago.
    second_step(&s.server, &s.maya, None);
    assert_eq!(code(&s.accept(&app, json!({ "version": "1.1.0" })).await), "fresh-mfa-required");
    // A fresh one is let through.
    second_step(&s.server, &s.maya, Some(5));
    assert_eq!(s.accept(&app, json!({ "version": "1.1.0" })).await.status, 200);
    assert_eq!(s.install(&other, &[&s.general]).await.status, 200);
    assert_eq!(s.uninstall(&other).await.status, 204);
}

#[tokio::test]
async fn admit_install_accept_a_revision_and_uninstall_then_read_the_audits_the_cockpit_action_is_an_operator_line_and_none_holds_an_argument_or_a_credential() {
    let s = Scene::new().await;
    let admitted = s
        .cockpit(Method::POST, "/api/cockpit/bots", Some(json!({ "manifest": dice("1.0.0", |_| {}), "operator": operator() })))
        .await;
    assert_eq!(admitted.status, 201, "{}", admitted.text());
    let admitted = admitted.json::<Value>();
    let (app, token) = (admitted["bot"]["id"].as_str().unwrap().to_string(), admitted["token"].as_str().unwrap().to_string());
    s.pair(&app);
    assert_eq!(s.install(&app, &[&s.general]).await.status, 200);
    assert_eq!(s.set_channels(&app, &[&s.general, &s.lounge]).await.status, 200);
    assert_eq!(s.approve(&app, &consent("1.1.0")).await.status, 200);
    let moved = s.edit(&app, json!({ "operator": { "name": "Dice Inc", "url": "https://dice.example/inc" } })).await;
    assert_eq!(moved.status, 200, "{}", moved.text());
    let fresh_token = moved.json::<Value>()["token"].as_str().unwrap().to_string();
    assert_eq!(s.accept(&app, json!({ "version": "1.1.0", "operator": { "name": "Dice Inc", "url": "https://dice.example/inc" } })).await.status, 200);
    let installation = s.rows("SELECT \"Id\" FROM \"BotInstallations\"")[0][0].clone();
    assert_eq!(s.uninstall(&app).await.status, 204);

    // Cockpit's changes are lines of the instance's own server with the action
    // `operator`, and none of them is an installation's.
    let own: Vec<_> = s
        .rows("SELECT \"Action\", \"Summary\" FROM \"ServerAuditEntries\" WHERE \"Summary\" LIKE '%the bot %' ORDER BY \"CreatedAt\", rowid")
        .into_iter()
        .filter(|row| !row[0].starts_with("bot."))
        .collect();
    assert_eq!(own.len(), 3, "{own:?}");
    assert!(own.iter().all(|row| row[0] == "operator"), "{own:?}");
    let instance: String = s.rows("SELECT \"Id\" FROM \"Servers\" ORDER BY \"CreatedAt\", \"Id\" LIMIT 1")[0][0].clone();
    assert_eq!(s.audit(&instance).iter().filter(|row| row[0] == "operator").count(), 3);
    assert!(s.audit(&instance).iter().all(|row| row[0] == "operator"), "no installation line on the instance's server");

    // The server's changes are lines of that server with the acting member.
    let lines = s.audit(&s.orbit);
    let actions: Vec<_> = lines.iter().map(|row| row[0].as_str()).collect();
    assert_eq!(actions, ["bot.install", "bot.channels", "bot.accept", "bot.operator", "bot.uninstall"]);
    let sentences: Vec<_> = lines.iter().map(|row| row[1].as_str()).collect();
    assert_eq!(
        sentences,
        [
            "Maya installed the bot Dice, version 1.0.0",
            "Maya changed the channels of the bot Dice",
            "Maya accepted version 1.1.0 of the bot Dice",
            "Maya accepted Dice Inc as the operator of the bot Dice",
            "Maya uninstalled the bot Dice",
        ]
    );
    for line in &lines {
        assert_eq!(line[2], s.maya.id.to_uppercase(), "the acting member: {line:?}");
        assert_eq!((line[3].as_str(), line[4].as_str(), line[5].as_str()), ("bot", installation.as_str(), "Dice"), "{line:?}");
    }
    assert!(lines[0][6].contains("\"added\":[\"general\"]"), "{}", lines[0][6]);
    assert!(lines[1][6].contains("\"added\":[\"lounge\"]"), "{}", lines[1][6]);
    assert!(lines[2][6].contains("\"from\":\"1.0.0\"") && lines[2][6].contains("\"to\":\"1.1.0\""), "{}", lines[2][6]);

    // No credential and no key is in any entry, in any column.
    let everything = s.rows("SELECT * FROM \"ServerAuditEntries\"").into_iter().flatten().collect::<Vec<_>>().join("\n");
    for secret in [&token, &fresh_token] {
        assert!(!everything.contains(secret.as_str()) && !everything.contains(&secret[..12]));
    }
    for line in s.server.log() {
        assert!(!line.contains(&token) && !line.contains(&fresh_token), "{line}");
    }
}

// ---------------------------------------------------------------------------
// Who may do what

#[tokio::test]
async fn administrators_can_manage_bots_but_members_only_see_the_installed_identities() {
    let s = Scene::new().await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    s.server.database().execute(
        "UPDATE \"ServerRoles\" SET \"Permissions\" = ?1 WHERE \"ServerId\" = ?2 AND \"Name\" = 'Manager'",
        params![1 << 8, s.orbit.to_uppercase()],
    ).unwrap();
    assert_eq!(s.list_as(&s.ben, &s.orbit).await.status, 200);
    assert_eq!(s.install_as(&s.ben, &s.orbit, &app, &[&s.general]).await.status, 200);
    let list = call(&s.ada.client, Method::GET, "/api/bots/roster", &s.orbit, None).await;
    assert_eq!(list.status, 200);
    let list = list.json::<Value>();
    let author = list[0]["authorId"].as_str().unwrap();
    assert_eq!(list, json!([{"authorId":author,"name":"Dice","slug":"dice","online":false}]));
    assert_eq!(call(&s.nils.client, Method::GET, "/api/bots/roster", &s.orbit, None).await.status, 403);
    assert_eq!(call(&s.maya.client, Method::GET, "/api/bots/roster", &s.crew, None).await.json::<Value>(), json!([]));
    assert_eq!(s.channels_as(&s.ben, &s.orbit, &app, &[&s.lounge]).await.status, 200);
    assert_eq!(s.entry(&app).await["installation"]["channelIds"], json!([s.lounge]));
    assert_eq!(s.approve(&app, &consent("1.1.0")).await.status, 200);
    assert_eq!(s.accept_as(&s.ben, &s.orbit, &app, json!({"version":"1.1.0"})).await.status, 200);
    assert_eq!(s.uninstall_as(&s.ben, &s.orbit, &app).await.status, 204);
    assert_eq!(call(&s.ada.client, Method::GET, "/api/bots/roster", &s.orbit, None).await.json::<Value>(), json!([]));
}

#[tokio::test]
async fn ordinary_members_even_those_holding_manage_server_are_refused_on_every_route() {
    let s = Scene::new().await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    let other = s.ready(&dice("1.0.0", |v| v["id"] = "coin".into())).await;
    assert_eq!(s.install(&app, &[&s.general]).await.status, 200);
    assert_eq!(s.approve(&app, &consent("1.1.0")).await.status, 200);
    let audit_before = s.audit(&s.orbit).len();

    // A member, a member who holds `manageServer`, a stranger to the server and
    // the instance's owner, who owns no part of Orbit.
    for (who, name) in [(&s.ada, "ada"), (&s.ben, "ben"), (&s.nils, "nils"), (&s.owner, "owner")] {
        let answers = [
            s.list_as(who, &s.orbit).await,
            s.install_as(who, &s.orbit, &other, &[&s.general]).await,
            s.channels_as(who, &s.orbit, &app, &[&s.lounge]).await,
            s.accept_as(who, &s.orbit, &app, json!({ "version": "1.1.0" })).await,
            s.uninstall_as(who, &s.orbit, &app).await,
        ];
        for (number, answer) in answers.iter().enumerate() {
            assert_eq!(answer.status, 403, "{name}, route {number}: {}", answer.text());
        }
    }

    // Nothing changed.
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotInstallations\""), 1);
    let entry = s.entry(&app).await;
    assert_eq!(entry["installation"]["version"], "1.0.0");
    assert_eq!(entry["installation"]["channelIds"], json!([s.general]));
    assert_eq!(s.audit(&s.orbit).len(), audit_before);
    // And nobody signed in is not let near any of it.
    let anonymous = s.server.anonymous();
    assert_eq!(anonymous.get("/api/admin/bots").await.status, 401);
}

#[tokio::test]
async fn an_unpaired_or_disabled_bot_is_not_offered_and_cannot_be_installed_while_an_installed_one_stays_listed() {
    let s = Scene::new().await;
    let app = s.admitted(&dice("1.0.0", |_| {})).await;

    // Admitted and not paired: offered to nobody.
    assert!(s.listed(&s.orbit).await.is_empty());
    let refused = s.install(&app, &[&s.general]).await;
    assert_eq!(refused.status, 409, "{}", refused.text());
    assert_eq!(code(&refused), "bot-not-ready");
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotInstallations\""), 0);
    assert_eq!(s.count("SELECT COUNT(*) FROM \"Users\" WHERE \"Origin\" = 'bot'"), 0, "a refusal leaves no author row");

    // Paired: offered, with what the install screen shows.
    s.pair(&app);
    let listed = s.listed(&s.orbit).await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["installation"], Value::Null);
    let shown = &listed[0]["app"];
    assert_eq!((shown["slug"].as_str(), shown["name"].as_str(), shown["version"].as_str()), (Some("dice"), Some("Dice"), Some("1.0.0")));
    assert_eq!(shown["author"], operator());
    assert_eq!(shown["operator"], operator());
    assert_eq!(shown["online"], false);
    assert_eq!(shown["enabled"], true);
    assert_eq!(shown["commands"][0]["name"], "rzut");
    assert_eq!(shown["commands"][0]["options"][0]["type"], "string");
    assert_eq!(listed[0]["app"]["id"], app.as_str());

    // Installed on Orbit, then disabled: Crew is offered nothing new, Orbit
    // keeps what it installed, in whatever state.
    assert_eq!(s.install(&app, &[&s.general]).await.status, 200);
    assert_eq!(s.edit(&app, json!({ "enabled": false })).await.status, 200);
    assert!(s.listed(&s.crew).await.is_empty());
    let kept = s.entry(&app).await;
    assert_eq!(kept["installation"]["state"], "active");
    assert_eq!(kept["app"]["enabled"], false, "a disabled bot that is installed says so");
    let on_crew = s.install_as(&s.maya, &s.crew, &app, &[&s.crew_general]).await;
    assert_eq!((on_crew.status.as_u16(), code(&on_crew)), (409, "bot-not-ready".to_string()));
    // The installed one can still be managed and removed.
    assert_eq!(s.set_channels(&app, &[&s.general, &s.lounge]).await.status, 200);
    // Enabled again, it is offered again.
    assert_eq!(s.edit(&app, json!({ "enabled": true })).await.status, 200);
    assert_eq!(s.entry(&app).await["app"]["enabled"], true);
    assert_eq!(s.listed(&s.crew).await.len(), 1);
    assert_eq!(s.install_as(&s.maya, &s.crew, &app, &[&s.crew_general]).await.status, 200);
    // Nothing that is not in the catalog can be installed.
    assert_eq!(s.install(UNKNOWN, &[&s.general]).await.status, 404);
    assert_eq!(s.install("nope", &[&s.general]).await.status, 404);
    // Not installed: nothing to edit, accept or remove.
    let coin = s.ready(&dice("1.0.0", |v| v["id"] = "coin".into())).await;
    assert_eq!(s.set_channels(&coin, &[&s.general]).await.status, 404);
    assert_eq!(s.accept(&coin, json!({ "version": "1.0.0" })).await.status, 404);
    assert_eq!(s.uninstall(&coin).await.status, 404);
}

#[tokio::test]
async fn install_is_idempotent_for_the_same_channels_and_other_channels_answer_409() {
    let s = Scene::new().await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;

    let first = s.install(&app, &[&s.general, &s.lounge]).await;
    assert_eq!(first.status, 200, "{}", first.text());
    let installed = first.json::<Value>();
    let installation = &installed["installation"];
    assert_eq!(installation["version"], "1.0.0", "pinned to the current version");
    assert_eq!(installation["operator"], operator(), "with the operator the catalog has");
    assert_eq!(installation["state"], "active");
    assert_eq!(installation["pending"], Value::Null);
    assert_eq!(installation["channelIds"].as_array().unwrap().len(), 2);
    // What was made: a key of 32 bytes, and an author row that says what it is.
    let rows = s.rows("SELECT \"Id\", \"ServerId\", \"AppId\", \"AuthorId\", \"Version\", \"InstalledById\", length(\"ActorKey\") FROM \"BotInstallations\"");
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0][1].as_str(), rows[0][2].as_str(), rows[0][4].as_str()), (s.orbit.to_uppercase().as_str(), app.to_uppercase().as_str(), "1.0.0"));
    assert_eq!((rows[0][5].as_str(), rows[0][6].as_str()), (s.maya.id.to_uppercase().as_str(), "32"));
    let author = s.rows("SELECT u.\"Username\", u.\"DisplayName\", u.\"Origin\", u.\"IsDisabled\", a.\"Kind\", a.\"Slug\", a.\"OperatorName\", a.\"OperatorUrl\", a.\"ServerId\"
                         FROM \"Users\" u JOIN \"IntegrationAuthors\" a ON a.\"UserId\" = u.\"Id\" WHERE u.\"Origin\" = 'bot'");
    assert_eq!(author.len(), 1);
    assert_eq!(author[0][0], format!("bot:{}", rows[0][0].to_lowercase()));
    assert_eq!(&author[0][1..], ["Dice", "bot", "1", "2", "dice", "Dice Club", OPERATOR_URL, s.orbit.to_uppercase().as_str()]);
    assert_eq!(rows[0][3], s.author_of(&app).to_string().to_uppercase());

    // The same channels, in any order, answer the installation that is there.
    let again = s.install(&app, &[&s.lounge, &s.general, &s.lounge]).await;
    assert_eq!(again.status, 200, "{}", again.text());
    assert_eq!(again.json::<Value>()["installation"]["id"], installation["id"]);
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotInstallations\""), 1);
    assert_eq!(s.count("SELECT COUNT(*) FROM \"Users\" WHERE \"Origin\" = 'bot'"), 1);
    assert_eq!(s.audit(&s.orbit).len(), 1, "a repeat writes no audit line");

    // Other channels are a conflict, fewer, more or different.
    for channels in [vec![&s.general], vec![&s.general, &s.lounge, &s.lounge, &s.voice], vec![&s.general, &s.crew_general]] {
        let refused = s.install(&app, &channels.iter().map(|c| c.as_str()).collect::<Vec<_>>()).await;
        assert!(matches!(refused.status.as_u16(), 400 | 409), "{}", refused.text());
    }
    let other = s.install(&app, &[&s.general]).await;
    assert_eq!(other.status, 409, "{}", other.text());
    assert_eq!(code(&other), "bot-installed");
    assert_eq!(s.entry(&app).await["installation"]["channelIds"].as_array().unwrap().len(), 2, "nothing changed");
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotInstallations\""), 1);

    // The same bot on another server is an installation of its own, with an
    // author row and a key of its own.
    assert_eq!(s.install_as(&s.maya, &s.crew, &app, &[&s.crew_general]).await.status, 200);
    assert_eq!(s.count("SELECT COUNT(DISTINCT \"ActorKey\") FROM \"BotInstallations\""), 2);
    assert_eq!(s.count("SELECT COUNT(*) FROM \"Users\" WHERE \"Origin\" = 'bot'"), 2);
}

#[tokio::test]
async fn a_channel_of_another_server_or_a_non_text_channel_is_refused() {
    let s = Scene::new().await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    let missing = Id::random().to_string();

    let bad: Vec<(Value, &str)> = vec![
        (json!({ "channelIds": [s.crew_general] }), "another server's channel"),
        (json!({ "channelIds": [s.voice] }), "a voice channel"),
        (json!({ "channelIds": [s.general, s.voice] }), "one good and one voice"),
        (json!({ "channelIds": [missing] }), "a channel that is not there"),
        (json!({ "channelIds": ["nope"] }), "no id"),
        (json!({ "channelIds": [1] }), "not text"),
        (json!({ "channelIds": [] }), "none at all"),
        (json!({ "channelIds": "general" }), "not a list"),
        (json!({}), "no field"),
    ];
    for (body, why) in bad {
        let refused = call(&s.maya.client, Method::POST, &format!("/api/admin/bots/{app}/install"), &s.orbit, Some(body)).await;
        assert_eq!(refused.status, 400, "{why}: {}", refused.text());
        assert!(refused.json::<Value>()["errors"]["channelIds"].is_array(), "{why}: {}", refused.text());
    }
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotInstallations\""), 0);
    assert_eq!(s.count("SELECT COUNT(*) FROM \"Users\" WHERE \"Origin\" = 'bot'"), 0, "no refusal leaves an author row");
    assert_eq!(s.audit(&s.orbit).len(), 0);

    // The same rules on an edit, which may still be empty.
    assert_eq!(s.install(&app, &[&s.general]).await.status, 200);
    for body in [json!({ "channelIds": [s.crew_general] }), json!({ "channelIds": [s.voice] }), json!({ "channelIds": [s.general, "nope"] }), json!({})] {
        let refused = call(&s.maya.client, Method::PUT, &format!("/api/admin/bots/{app}/channels"), &s.orbit, Some(body.clone())).await;
        assert_eq!(refused.status, 400, "{body}: {}", refused.text());
        assert!(refused.json::<Value>()["errors"]["channelIds"].is_array());
    }
    assert_eq!(s.entry(&app).await["installation"]["channelIds"], json!([s.general]));
    // Only the owner of a server installs there.
    let on_crew = s.install_as(&s.nils, &s.crew, &app, &[&s.crew_general]).await;
    assert_eq!(on_crew.status, 403, "only that server's owner");
}

#[tokio::test]
async fn pending_shows_the_difference_to_the_current_revision_and_when_the_pinned_one_runs_out() {
    let s = Scene::new().await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    assert_eq!(s.install(&app, &[&s.general]).await.status, 200);
    assert_eq!(s.entry(&app).await["installation"]["pending"], Value::Null, "nothing waits on the current revision");

    // 1.1.0 adds an option: it waits, with the difference, and the limit is
    // the approval plus the 30 days a new instance gives.
    assert_eq!(s.approve(&app, &consent("1.1.0")).await.status, 200);
    let first = s.approved_at(&app, "1.1.0");
    let entry = s.entry(&app).await;
    let pending = &entry["installation"]["pending"];
    assert_eq!(pending["version"], "1.1.0");
    assert_eq!(pending["difference"]["kind"], "consent");
    assert_eq!(pending["difference"]["changes"], json!([{ "what": "option.added", "command": "rzut", "option": "sides" }]));
    assert_eq!(seconds(&pending["expiresAt"]), first.unix_seconds() + 30 * DAY as i64);
    assert_eq!(entry["installation"]["state"], "active", "before the limit it works");
    assert_eq!(entry["app"]["version"], "1.1.0");
    assert_eq!(entry["installation"]["version"], "1.0.0");

    // The setting moves the limit of a count that is running, and only the
    // setting does.
    assert_eq!(s.set_grace(10).await.status, 200);
    assert_eq!(seconds(&s.entry(&app).await["installation"]["pending"]["expiresAt"]), first.unix_seconds() + 10 * DAY as i64);

    // A second revision: the installation is asked once for everything that
    // changed since 1.0.0, and its limit counts from the first newer approval.
    let with_status = dice("1.2.0", |v| {
        v["commands"][1]["description"] = "Say how the dice are today.".into();
        v["commands"][0]["options"].as_array_mut().unwrap().push(json!({ "name": "sides", "description": "Sides of a die", "type": "integer", "required": false }));
        v["permissions"] = json!(["commands.respond"]);
    });
    assert_eq!(s.approve(&app, &with_status).await.status, 200);
    s.age(&app, "1.1.0", 3);
    let entry = s.entry(&app).await;
    let pending = &entry["installation"]["pending"];
    assert_eq!(pending["version"], "1.2.0");
    let changes = pending["difference"]["changes"].as_array().unwrap();
    assert!(changes.contains(&json!({ "what": "option.added", "command": "rzut", "option": "sides" })), "{changes:?}");
    assert!(changes.contains(&json!({ "what": "description", "command": "status", "option": null })), "{changes:?}");
    assert_eq!(seconds(&pending["expiresAt"]), s.approved_at(&app, "1.1.0").unix_seconds() + 10 * DAY as i64, "1.1.0's approval starts the count");
    assert_eq!(entry["installation"]["state"], "active");
}

#[tokio::test]
async fn an_operator_change_in_cockpit_puts_every_installation_in_awaiting_operator_accepting_restores_it_and_an_edit_back_restores_it_without_an_acceptance() {
    let s = Scene::new().await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    assert_eq!(s.install(&app, &[&s.general]).await.status, 200);
    assert_eq!(s.install_as(&s.maya, &s.crew, &app, &[&s.crew_general]).await.status, 200);
    let new = json!({ "name": "Dice Inc", "url": "https://dice.example/inc" });

    let moved = s.edit(&app, json!({ "operator": new })).await;
    assert_eq!(moved.status, 200, "{}", moved.text());

    for server in [&s.orbit, &s.crew] {
        let entry = s.entry_on(server, &app).await;
        assert_eq!(entry["installation"]["state"], "awaiting-operator", "{server}");
        assert_eq!(entry["installation"]["operator"], operator(), "it still records the one it accepted");
        assert_eq!(entry["app"]["operator"], new, "and is shown the one that is recorded now");
    }

    // Accepting what was shown restores Orbit and nobody else.
    let stale = s.accept(&app, json!({ "operator": operator() })).await;
    assert_eq!((stale.status.as_u16(), code(&stale)), (409, "bot-operator-changed".to_string()));
    let named_url_only = s.accept(&app, json!({ "operator": { "name": "Dice Inc", "url": OPERATOR_URL } })).await;
    assert_eq!(named_url_only.status, 409);
    assert_eq!(s.state_of(&app).await, "awaiting-operator");
    let accepted = s.accept(&app, json!({ "operator": new })).await;
    assert_eq!(accepted.status, 200, "{}", accepted.text());
    let entry = accepted.json::<Value>();
    assert_eq!(entry["installation"]["state"], "active");
    assert_eq!(entry["installation"]["operator"], new);
    assert_eq!(s.entry_on(&s.crew, &app).await["installation"]["state"], "awaiting-operator");
    // The card the bot's author row opens shows the operator accepted.
    let author = s.author_of(&app);
    let card = s.maya.client.get(&format!("/api/integrations/{author}")).await;
    assert_eq!(card.status, 200, "{}", card.text());
    assert_eq!(card.json::<Value>()["operator"], new);

    // An edit back to the operator Crew accepted restores Crew with no
    // acceptance, and puts Orbit, which accepted the other, to wait.
    assert_eq!(s.edit(&app, json!({ "operator": operator() })).await.status, 200);
    assert_eq!(s.entry_on(&s.crew, &app).await["installation"]["state"], "active");
    assert_eq!(s.state_of(&app).await, "awaiting-operator");
    assert_eq!(s.accept_as(&s.maya, &s.crew, &app, json!({ "operator": operator() })).await.status, 200, "an acceptance that changes nothing is fine");
    assert_eq!(s.audit(&s.crew).iter().filter(|row| row[0] == "bot.operator").count(), 0, "and records nothing");
}

#[tokio::test]
async fn an_accept_with_a_stale_version_or_operator_answers_409_and_changes_nothing() {
    let s = Scene::new().await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    assert_eq!(s.install(&app, &[&s.general]).await.status, 200);
    assert_eq!(s.approve(&app, &consent("1.1.0")).await.status, 200);
    assert_eq!(s.approve(&app, &consent("1.2.0")).await.status, 200);
    let audit_before = s.audit(&s.orbit).len();

    // The owner was shown 1.1.0, and 1.2.0 is current now.
    for shown in ["1.1.0", "1.0.0", "2.0.0"] {
        let refused = s.accept(&app, json!({ "version": shown })).await;
        assert_eq!(refused.status, 409, "{shown}: {}", refused.text());
        assert_eq!(code(&refused), "bot-version-changed");
    }
    // A good version beside a stale operator accepts neither.
    let both = s.accept(&app, json!({ "version": "1.2.0", "operator": { "name": "Somebody", "url": OPERATOR_URL } })).await;
    assert_eq!(both.status, 409, "{}", both.text());
    assert_eq!(code(&both), "bot-operator-changed");
    assert_eq!(s.entry(&app).await["installation"]["version"], "1.0.0");
    assert_eq!(s.audit(&s.orbit).len(), audit_before);

    // Nothing named is no request.
    for body in [json!({}), json!({ "version": null })] {
        assert_eq!(s.accept(&app, body.clone()).await.status, 400, "{body}");
    }
    assert_eq!(s.accept(&app, json!({ "version": 3 })).await.status, 400);

    // What is current is accepted, once and again.
    let accepted = s.accept(&app, json!({ "version": "1.2.0" })).await;
    assert_eq!(accepted.status, 200, "{}", accepted.text());
    assert_eq!(accepted.json::<Value>()["installation"]["version"], "1.2.0");
    assert_eq!(s.accept(&app, json!({ "version": "1.2.0" })).await.status, 200);
    assert_eq!(s.audit(&s.orbit).len(), audit_before + 1, "the second changed nothing");
}

#[tokio::test]
async fn uninstall_retires_the_author_row_and_a_reinstall_has_a_new_installation_id_and_author_row() {
    let s = Scene::new().await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    let first = s.install(&app, &[&s.general, &s.lounge]).await.json::<Value>();
    let author = s.author_of(&app);
    s.speak_as(author);

    let removed = s.uninstall(&app).await;

    assert_eq!(removed.status, 204, "{}", removed.text());
    assert!(removed.body.is_empty());
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotInstallations\""), 0);
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotInstallationChannels\""), 0, "the channel rows go with it");
    // It spoke, so its row stays for its messages; it is the card's inactive one.
    assert_eq!(s.author_name(author).as_deref(), Some("Dice"));
    let card = s.maya.client.get(&format!("/api/integrations/{author}")).await.json::<Value>();
    assert_eq!((card["kind"].as_str(), card["active"].as_bool()), (Some("bot"), Some(false)));
    assert_eq!(card["slug"], "dice");
    // And the bot is offered again, not installed.
    assert_eq!(s.entry(&app).await["installation"], Value::Null);

    // A reinstall is a new installation with a new author row, and the old
    // messages keep the old one.
    let second = s.install(&app, &[&s.general]).await.json::<Value>();
    assert_ne!(second["installation"]["id"], first["installation"]["id"]);
    let renewed = s.author_of(&app);
    assert_ne!(renewed, author);
    assert_eq!(s.count("SELECT COUNT(*) FROM \"Users\" WHERE \"Origin\" = 'bot'"), 2);
    let old_card = s.maya.client.get(&format!("/api/integrations/{author}")).await.json::<Value>();
    assert_eq!(old_card["active"], false);
    let new_card = s.maya.client.get(&format!("/api/integrations/{renewed}")).await.json::<Value>();
    assert_eq!(new_card["active"], true);

    // One that wrote nothing is deleted with the installation.
    assert_eq!(s.uninstall(&app).await.status, 204);
    assert_eq!(s.author_name(renewed), None);
    assert_eq!(s.count(&format!("SELECT COUNT(*) FROM \"IntegrationAuthors\" WHERE \"UserId\" = '{}'", renewed.to_string().to_uppercase())), 0);
    // Twice is not found.
    assert_eq!(s.uninstall(&app).await.status, 404);
}

#[tokio::test]
async fn the_card_for_a_bot_author_row_answers_the_slug_the_accepted_operator_and_whether_it_is_installed() {
    let s = Scene::new().await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    assert_eq!(s.install(&app, &[&s.general]).await.status, 200);
    let author = s.author_of(&app);

    let card = s.ada.client.get(&format!("/api/integrations/{author}")).await;

    assert_eq!(card.status, 200, "{}", card.text());
    assert_eq!(
        card.json::<Value>(),
        json!({ "id": author.to_string(), "kind": "bot", "name": "Dice", "slug": "dice", "operator": operator(), "active": true,
                "mentions": false, "readsHistory": false, "direct": false })
    );
    // Only the members of the server it belongs to are shown it.
    assert_eq!(s.nils.client.get(&format!("/api/integrations/{author}")).await.status, 404);
    // A new name and a new operator, both accepted, are on the card.
    assert_eq!(s.approve(&app, &dice("1.0.1", |v| v["name"] = "Dice Pro".into())).await.status, 200);
    let new = json!({ "name": "Dice Inc", "url": "https://dice.example/inc" });
    assert_eq!(s.edit(&app, json!({ "operator": new })).await.status, 200);
    assert_eq!(s.accept(&app, json!({ "operator": new })).await.status, 200);
    let card = s.ada.client.get(&format!("/api/integrations/{author}")).await.json::<Value>();
    assert_eq!((card["name"].as_str(), card["operator"].clone(), card["active"].as_bool()), (Some("Dice Pro"), new, Some(true)));
}

#[tokio::test]
async fn a_bot_renamed_by_an_update_renames_its_author_rows() {
    let s = Scene::new().await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    assert_eq!(s.install(&app, &[&s.general]).await.status, 200);
    assert_eq!(s.install_as(&s.maya, &s.crew, &app, &[&s.crew_general]).await.status, 200);
    let on_orbit = s.author_of(&app);
    let on_crew: Id = s
        .server
        .database()
        .query_row("SELECT \"AuthorId\" FROM \"BotInstallations\" WHERE \"ServerId\" = ?1", [id(&s.crew)], |row| row.get(0))
        .unwrap();
    s.speak_as(on_orbit);

    // A change of name is a change of display: it moves both, and what the bot
    // posted already shows the new name.
    let approved = s.approve(&app, &dice("1.0.1", |v| v["name"] = "Dice Pro".into())).await;
    assert_eq!(approved.status, 200, "{}", approved.text());
    assert_eq!(approved.json::<Value>()["moved"], 2);
    assert_eq!(s.author_name(on_orbit).as_deref(), Some("Dice Pro"));
    assert_eq!(s.author_name(on_crew).as_deref(), Some("Dice Pro"));
    assert_eq!(s.entry(&app).await["app"]["name"], "Dice Pro");

    // A rename that comes with a change that needs consent leaves the
    // installation where it is, and its author row with it; accepting moves
    // both.
    let both = dice("1.1.0", |v| {
        v["name"] = "Dice Deluxe".into();
        v["commands"][0]["options"].as_array_mut().unwrap().push(json!({ "name": "sides", "description": "Sides", "type": "integer", "required": false }));
    });
    let approved = s.approve(&app, &both).await;
    assert_eq!((approved.json::<Value>()["moved"].clone(), approved.json::<Value>()["pinned"].clone()), (json!(0), json!(2)));
    assert_eq!(s.author_name(on_orbit).as_deref(), Some("Dice Pro"));
    assert_eq!(s.accept(&app, json!({ "version": "1.1.0" })).await.status, 200);
    assert_eq!(s.author_name(on_orbit).as_deref(), Some("Dice Deluxe"));
    assert_eq!(s.author_name(on_crew).as_deref(), Some("Dice Pro"), "Crew has not accepted");
    let card = s.maya.client.get(&format!("/api/integrations/{on_orbit}")).await.json::<Value>();
    assert_eq!(card["name"], "Dice Deluxe");
}

// ---------------------------------------------------------------------------
// The server's own life

#[tokio::test]
async fn ownership_transfer_hands_the_installations_to_the_new_owner() {
    let s = Scene::new().await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    assert_eq!(s.install(&app, &[&s.general]).await.status, 200);
    assert_eq!(s.approve(&app, &consent("1.1.0")).await.status, 200);
    let author = s.author_of(&app);

    let handed = call(&s.maya.client, Method::POST, "/api/admin/server/transfer", &s.orbit, Some(json!({ "userId": s.ada.id }))).await;
    assert_eq!(handed.status, 204, "{}", handed.text());

    // The old owner is a member like any other, and manages nothing.
    assert_eq!(s.list_as(&s.maya, &s.orbit).await.status, 403);
    assert_eq!(s.channels_as(&s.maya, &s.orbit, &app, &[&s.lounge]).await.status, 403);
    assert_eq!(s.accept_as(&s.maya, &s.orbit, &app, json!({ "version": "1.1.0" })).await.status, 403);
    assert_eq!(s.uninstall_as(&s.maya, &s.orbit, &app).await.status, 403);
    // The new one finds the installation as it was, and does everything.
    let listed = s.list_as(&s.ada, &s.orbit).await;
    assert_eq!(listed.status, 200, "{}", listed.text());
    let entry = listed.json::<Value>()["bots"][0].clone();
    assert_eq!(entry["installation"]["version"], "1.0.0");
    assert_eq!(entry["installation"]["channelIds"], json!([s.general]));
    assert_eq!(entry["installation"]["pending"]["version"], "1.1.0");
    assert_eq!(s.channels_as(&s.ada, &s.orbit, &app, &[&s.general, &s.lounge]).await.status, 200);
    assert_eq!(s.accept_as(&s.ada, &s.orbit, &app, json!({ "version": "1.1.0" })).await.status, 200);
    assert_eq!(s.author_of(&app), author, "the installation is the same one");
    assert_eq!(s.uninstall_as(&s.ada, &s.orbit, &app).await.status, 204);
    let installed = s.install_as(&s.ada, &s.orbit, &app, &[&s.general]).await;
    assert_eq!(installed.status, 200, "{}", installed.text());
    // The audit names who acted.
    let lines = s.audit(&s.orbit);
    assert_eq!(lines.first().map(|line| line[2].clone()), Some(s.maya.id.to_uppercase()));
    assert_eq!(lines.last().map(|line| line[2].clone()), Some(s.ada.id.to_uppercase()));
}

#[tokio::test]
async fn deleting_the_server_removes_its_installations_channel_rows_and_interactions() {
    let s = Scene::new().await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    assert_eq!(s.install(&app, &[&s.general, &s.lounge]).await.status, 200);
    assert_eq!(s.install_as(&s.maya, &s.crew, &app, &[&s.crew_general]).await.status, 200);
    let installation: Id = s.server.database().query_row("SELECT \"Id\" FROM \"BotInstallations\" WHERE \"ServerId\" = ?1", [id(&s.orbit)], |row| row.get(0)).unwrap();
    for (server, channel) in [(&s.orbit, &s.general), (&s.crew, &s.crew_general)] {
        let owner_of: Id = s.server.database().query_row("SELECT \"Id\" FROM \"BotInstallations\" WHERE \"ServerId\" = ?1", [id(server)], |row| row.get(0)).unwrap();
        s.server
            .database()
            .execute(
                "INSERT INTO \"BotInteractions\" (\"Id\", \"ServerId\", \"InstallationId\", \"AppId\", \"ChannelId\", \"InvokerId\", \"RequestId\", \"Command\", \"ArgumentsDigest\",
                    \"State\", \"ExpiresAt\", \"CreatedAt\", \"JournalSeq\")
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'r1', 'rzut', 'd', 0, ?7, ?7, 0)",
                params![Id::random(), id(server), owner_of, id(&app), id(channel), id(&s.maya.id), Timestamp::now()],
            )
            .unwrap();
    }
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotInteractions\""), 2);

    let gone = call(&s.maya.client, Method::DELETE, "/api/admin/server", &s.orbit, None).await;

    assert_eq!(gone.status, 204, "{}", gone.text());
    let left = s.rows("SELECT \"ServerId\", \"Id\" FROM \"BotInstallations\"");
    assert_eq!(left.len(), 1, "only Crew's remains");
    assert_eq!(left[0][0], s.crew.to_uppercase());
    assert_eq!(s.count(&format!("SELECT COUNT(*) FROM \"BotInstallationChannels\" WHERE \"InstallationId\" = '{}'", installation.to_string().to_uppercase())), 0);
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotInstallationChannels\""), 1, "Crew's channel row stays");
    let interactions = s.rows("SELECT \"ServerId\" FROM \"BotInteractions\"");
    assert_eq!(interactions, vec![vec![s.crew.to_uppercase()]]);
    // The bot itself is the instance's, and stays in the catalog.
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotApps\""), 1);
    assert_eq!(s.entry_on(&s.crew, &app).await["installation"]["state"], "active");
}

// ---------------------------------------------------------------------------
// What the rest of the instance is told

#[tokio::test]
async fn channel_commands_changed_reaches_a_member_after_an_install_a_channel_edit_an_accepted_revision_and_an_uninstall() {
    let s = Scene::new().await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    let mut ada = s.hub(&s.ada, &s.orbit).await;
    let mut elsewhere = s.hub(&s.maya, &s.crew).await;

    assert_eq!(s.install(&app, &[&s.general]).await.status, 200);
    assert_eq!(told(&mut ada, 800).await, [s.orbit.as_str()], "after an install");

    assert_eq!(s.set_channels(&app, &[&s.general, &s.lounge]).await.status, 200);
    assert_eq!(told(&mut ada, 800).await, [s.orbit.as_str()], "after a channel edit");
    // Saying what is already so changes nothing and says nothing.
    assert_eq!(s.set_channels(&app, &[&s.lounge, &s.general]).await.status, 200);
    assert!(told(&mut ada, 400).await.is_empty(), "an edit that changes nothing");
    assert_eq!(s.install(&app, &[&s.general, &s.lounge]).await.status, 200);
    assert!(told(&mut ada, 400).await.is_empty(), "a repeated install");

    assert_eq!(s.approve(&app, &consent("1.1.0")).await.status, 200);
    let _ = told(&mut ada, 500).await;
    assert_eq!(s.accept(&app, json!({ "version": "1.1.0" })).await.status, 200);
    assert_eq!(told(&mut ada, 800).await, [s.orbit.as_str()], "after an accepted revision");

    assert_eq!(s.edit(&app, json!({ "operator": { "name": "Dice Inc", "url": OPERATOR_URL } })).await.status, 200);
    let _ = told(&mut ada, 500).await;
    assert_eq!(s.accept(&app, json!({ "operator": { "name": "Dice Inc", "url": OPERATOR_URL } })).await.status, 200);
    assert_eq!(told(&mut ada, 800).await, [s.orbit.as_str()], "after an accepted operator");

    assert_eq!(s.uninstall(&app).await.status, 204);
    assert_eq!(told(&mut ada, 800).await, [s.orbit.as_str()], "after an uninstall");
    assert!(told(&mut elsewhere, 200).await.is_empty(), "nothing was installed on the other server");
    // A refusal says nothing.
    assert_eq!(s.uninstall_as(&s.ada, &s.orbit, &app).await.status, 403);
    assert!(told(&mut ada, 300).await.is_empty());
}

#[tokio::test]
async fn channel_commands_changed_reaches_a_member_when_a_grace_limit_runs_out() {
    let s = Scene::with(&[("Testing__Workers", "bot-revisions")]).await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    assert_eq!(s.set_grace(7).await.status, 200);
    assert_eq!(s.install(&app, &[&s.general]).await.status, 200);
    assert_eq!(s.approve(&app, &consent("1.1.0")).await.status, 200);
    let mut ada = s.hub(&s.ada, &s.orbit).await;
    let mut elsewhere = s.hub(&s.maya, &s.crew).await;
    assert!(told(&mut ada, 600).await.is_empty(), "the limit has not run out");

    // The limit runs out while the instance runs. The instance owner's saving
    // the setting is what rings the worker; the write alone rings nothing.
    s.age(&app, "1.1.0", 8);
    assert!(told(&mut ada, 500).await.is_empty(), "a write to the database rings nothing");
    assert_eq!(s.set_grace(7).await.status, 200);
    assert_eq!(told(&mut ada, 2000).await, [s.orbit.as_str()], "the worker noticed");
    assert_eq!(s.state_of(&app).await, "awaiting-revision");
    assert_eq!(s.count("SELECT COUNT(*) FROM \"BotInstallations\""), 1, "and changed no row");
    assert_eq!(s.rows("SELECT \"Version\" FROM \"BotInstallations\""), [["1.0.0"]]);
    // It says it once.
    assert_eq!(s.set_grace(7).await.status, 200);
    assert!(told(&mut ada, 800).await.is_empty(), "nothing new ran out");

    // Accepting is the route's news, and the worker adds none.
    assert_eq!(s.accept(&app, json!({ "version": "1.1.0" })).await.status, 200);
    assert_eq!(told(&mut ada, 1000).await.len(), 1);

    // A longer limit that had not run out, and then a shorter setting that
    // brings it forward, and a longer one that puts it back.
    assert_eq!(s.approve(&app, &dice("1.2.0", |v| {
        v["commands"][0]["options"].as_array_mut().unwrap().push(json!({ "name": "sides", "description": "Sides of a die", "type": "integer", "required": false }));
        v["commands"][0]["options"].as_array_mut().unwrap().push(json!({ "name": "count", "description": "How many", "type": "integer", "required": false }));
    })).await.status, 200);
    assert_eq!(s.set_grace(30).await.status, 200);
    s.age(&app, "1.2.0", 10);
    let _ = told(&mut ada, 600).await;
    assert_eq!(s.set_grace(30).await.status, 200);
    assert!(told(&mut ada, 800).await.is_empty(), "ten of thirty days");
    assert_eq!(s.set_grace(7).await.status, 200);
    assert_eq!(told(&mut ada, 2000).await, [s.orbit.as_str()], "a shorter setting brings the limit forward");
    assert_eq!(s.state_of(&app).await, "awaiting-revision");
    assert_eq!(s.set_grace(30).await.status, 200);
    assert_eq!(told(&mut ada, 2000).await, [s.orbit.as_str()], "a longer one puts it back");
    assert_eq!(s.state_of(&app).await, "active");
    assert!(told(&mut elsewhere, 200).await.is_empty(), "nothing is installed on the other server");
}

#[tokio::test]
async fn the_sweep_removes_an_orphaned_bot_author_row_and_keeps_one_that_something_names() {
    let folder = TempDir::new();
    let s = Scene::on(Server::start_in(folder.path(), &[]).await).await;
    let app = s.ready(&dice("1.0.0", |_| {})).await;
    assert_eq!(s.install(&app, &[&s.general]).await.status, 200);
    assert_eq!(s.install_as(&s.maya, &s.crew, &app, &[&s.crew_general]).await.status, 200);
    let orbit_author = s.author_of(&app);
    let crew_author: Id = s
        .server
        .database()
        .query_row("SELECT \"AuthorId\" FROM \"BotInstallations\" WHERE \"ServerId\" = ?1", [id(&s.crew)], |row| row.get(0))
        .unwrap();
    // Orbit's installation goes after it spoke; its message then goes too.
    s.speak_as(orbit_author);
    assert_eq!(s.uninstall(&app).await.status, 204);
    assert_eq!(s.author_name(orbit_author).as_deref(), Some("Dice"), "retired, and kept for its message");
    s.server.database().execute("DELETE FROM \"Messages\" WHERE \"AuthorId\" = ?1", [orbit_author]).unwrap();
    // A bot row that no installation ever named.
    let stray = stellarr_api::integrations::create_author(&s.server.database(), stellarr_api::integrations::Kind::Bot, id(&s.orbit), Id::random(), "Stray").unwrap();
    let probe = s.server.database_path();
    assert!(s.server.stop().await);

    // The housekeeping runs once as the server starts.
    let server = Server::start_in(folder.path(), &[("Testing__Workers", "housekeeping"), ("Maintenance__InitialDelayMinutes", "0")]).await;
    let db = rusqlite::Connection::open(&probe).unwrap();
    let present = |user: Id| -> bool { db.query_row("SELECT COUNT(*) FROM \"Users\" WHERE \"Id\" = ?1", [user], |row| row.get::<_, i64>(0)).unwrap() == 1 };
    let mut waited = 0;
    while (present(orbit_author) || present(stray)) && waited < 200 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        waited += 1;
    }
    assert!(!present(orbit_author), "an author row no installation names and no message has goes");
    assert!(!present(stray), "so does one that was never named");
    assert!(present(crew_author), "one an installation names stays");
    server.stop().await;
}
