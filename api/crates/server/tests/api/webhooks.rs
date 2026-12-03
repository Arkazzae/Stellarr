//! The management of incoming webhooks: the owner of a server lists, makes,
//! renames, rotates and deletes them, and nobody else does. The secret is
//! answered by making and rotating alone. Posting through a webhook is not
//! here.

use std::time::Duration;

use http::Method;
use rusqlite::params;
use serde_json::{Value, json};
use stellarr_api::auth::tokens;
use stellarr_api::messages::post::{Marker, post_integration};
use stellarr_api::values::{Id, Timestamp};
use stellarr_messages::{Language, Messages};

use crate::support::{Client, Person, Request, Response, Server};

const SERVER_HEADER: &str = "X-Stellarr-Server";
const MANAGE_SERVER: i64 = 1;

struct World {
    server: Server,
    /// Owns the server `id`.
    maya: Person,
    /// A member of it, with the rights of the base role.
    ada: Person,
    /// Owns `elsewhere`, a server of her own that maya is not on.
    nils: Person,
    id: String,
    elsewhere: String,
    general: String,
    announcements: String,
}

async fn call(client: &Client, method: Method, path: &str, server: &str, body: Option<Value>) -> Response {
    let mut request = Request::new(method, path).header(SERVER_HEADER, server);
    if let Some(body) = body {
        request = request.json(&body);
    }
    client.send(request).await
}

fn channel_of(server: &Server, server_id: &str, name: &str) -> String {
    let id: String = server
        .database()
        .query_row(
            "SELECT \"Id\" FROM \"Channels\" WHERE \"ServerId\" = ?1 AND \"Name\" = ?2",
            params![server_id.to_uppercase(), name],
            |row| row.get(0),
        )
        .unwrap();
    id.to_lowercase()
}

fn add_channel(server: &Server, server_id: &str, name: &str, kind: i64) -> String {
    let id = Id::random();
    server
        .database()
        .execute(
            "INSERT INTO \"Channels\" (\"Id\", \"ServerId\", \"Name\", \"Kind\", \"Position\", \"Topic\", \"SlowModeSeconds\", \"HideAfterInactivityHours\", \"UserLimit\", \"SectionId\")
             VALUES (?1, ?2, ?3, ?4, 40, '', 0, 0, 0, NULL)",
            params![id, server_id.to_uppercase(), name, kind],
        )
        .unwrap();
    id.to_string()
}

/// The instance's switch for incoming webhooks, written as Cockpit will: in
/// the operations row of the instance server, made when it is not there yet.
fn switch(server: &Server, on: bool) {
    server
        .database()
        .execute(
            "INSERT INTO \"OperationsSettings\"
                (\"ServerId\", \"PublicUrl\", \"TimeZone\", \"MailingEnabled\", \"MailFromAddress\", \"MailSmtpHost\",
                 \"MailSmtpPort\", \"MailSmtpUsername\", \"MailSmtpSecurity\", \"MailResendEnabled\", \"InviteMailEnabled\",
                 \"RecoveryMailEnabled\", \"AlertMailEnabled\", \"BackupRetentionDays\", \"LogRetentionDays\",
                 \"OrphanObjectRetentionDays\", \"AutomaticCleanupEnabled\", \"UpdatedAt\", \"IncomingWebhooksEnabled\")
             SELECT \"Id\", '', 'UTC', 0, '', '', 0, '', 'none', 0, 0, 0, 0, 14, 30, 1, 1, ?1, ?2 FROM \"Servers\" ORDER BY \"CreatedAt\", \"Id\" LIMIT 1
             ON CONFLICT (\"ServerId\") DO UPDATE SET \"IncomingWebhooksEnabled\" = ?2",
            params![Timestamp::now(), on],
        )
        .unwrap();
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

async fn world() -> World {
    let server = Server::start().await;
    server.found("root").await;
    let maya = server.register("maya").await;
    let ada = server.register("ada").await;
    let nils = server.register("nils").await;

    let made = maya.client.post_json("/api/servers", &json!({ "name": "Crew" })).await;
    assert_eq!(made.status, 201, "{}", made.text());
    let id = made.json::<Value>()["id"].as_str().unwrap().to_string();
    let invite = call(&maya.client, Method::POST, "/api/admin/invites", &id, Some(json!({}))).await;
    assert_eq!(invite.status, 201, "{}", invite.text());
    let code = invite.json::<Value>()["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
    let joined = ada.client.post_json(&format!("/api/invites/{code}/join"), &json!({})).await;
    assert_eq!(joined.status, 200, "{}", joined.text());

    let made = nils.client.post_json("/api/servers", &json!({ "name": "Elsewhere" })).await;
    assert_eq!(made.status, 201, "{}", made.text());
    let elsewhere = made.json::<Value>()["id"].as_str().unwrap().to_string();

    let general = channel_of(&server, &id, "general");
    let announcements = add_channel(&server, &id, "announcements", 0);
    switch(&server, true);
    World { server, maya, ada, nils, id, elsewhere, general, announcements }
}

impl World {
    async fn list(&self, who: &Person) -> Response {
        call(&who.client, Method::GET, "/api/admin/webhooks", &self.id, None).await
    }

    async fn create_as(&self, who: &Person, name: &str, channel: &str) -> Response {
        call(&who.client, Method::POST, "/api/admin/webhooks", &self.id, Some(json!({ "name": name, "channelId": channel }))).await
    }

    async fn create(&self, name: &str, channel: &str) -> Response {
        self.create_as(&self.maya, name, channel).await
    }

    /// Makes a webhook as the owner and returns its id and its secret.
    async fn made(&self, name: &str) -> (String, String) {
        let response = self.create(name, &self.general).await;
        assert_eq!(response.status, 201, "{}", response.text());
        parts(&response.json::<Value>())
    }

    async fn rename(&self, who: &Person, id: &str, name: &str) -> Response {
        call(&who.client, Method::PATCH, &format!("/api/admin/webhooks/{id}"), &self.id, Some(json!({ "name": name }))).await
    }

    async fn rotate(&self, who: &Person, id: &str) -> Response {
        call(&who.client, Method::POST, &format!("/api/admin/webhooks/{id}/rotate"), &self.id, None).await
    }

    async fn remove(&self, who: &Person, id: &str) -> Response {
        call(&who.client, Method::DELETE, &format!("/api/admin/webhooks/{id}"), &self.id, None).await
    }

    /// The webhooks the owner's list shows.
    async fn listed(&self) -> Vec<Value> {
        let response = self.list(&self.maya).await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json::<Value>()["webhooks"].as_array().unwrap().clone()
    }

    fn rows(&self) -> i64 {
        self.server.database().query_row("SELECT count(*) FROM \"Webhooks\"", [], |row| row.get(0)).unwrap()
    }

    /// The audit lines of the webhooks on the server, oldest first: action,
    /// summary, target type, target id, target name, changes.
    fn audit(&self) -> Vec<(String, String, String, String, String, Option<String>)> {
        let db = self.server.database();
        let mut statement = db
            .prepare(
                "SELECT \"Action\", \"Summary\", \"TargetType\", \"TargetId\", \"TargetName\", \"ChangesJson\" FROM \"ServerAuditEntries\"
                 WHERE \"ServerId\" = ?1 AND \"Action\" LIKE 'webhook.%' ORDER BY \"CreatedAt\", rowid",
            )
            .unwrap();
        statement
            .query_map([self.id.to_uppercase()], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }
}

/// The id and the secret of the URL an answer carries.
fn parts(answer: &Value) -> (String, String) {
    let url = answer["url"].as_str().unwrap_or_else(|| panic!("no url in {answer}"));
    let id = answer["webhook"]["id"].as_str().unwrap().to_string();
    let prefix = format!("/api/webhooks/{id}/");
    let (origin, secret) = url.split_once(&prefix).unwrap_or_else(|| panic!("{url} is not a webhook URL of {id}"));
    assert!(origin.starts_with("http"), "{url}");
    assert!(!secret.is_empty() && !secret.contains('/') && !secret.contains('?'), "{url}");
    (id, secret.to_string())
}

fn stored_hash(server: &Server, id: &str) -> String {
    server
        .database()
        .query_row("SELECT \"SecretHash\" FROM \"Webhooks\" WHERE \"Id\" = ?1", [id.to_uppercase()], |row| row.get(0))
        .unwrap()
}

fn names(webhooks: &[Value]) -> Vec<&str> {
    webhooks.iter().map(|hook| hook["name"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn create_a_twenty_first_webhook_on_a_server_refused_the_twenty_existing_ones_keep_working() {
    let w = world().await;
    let mut ids = Vec::new();
    for number in 1..=20 {
        let made = w.create(&format!("Hook {number}"), &w.general).await;
        assert_eq!(made.status, 201, "{number}: {}", made.text());
        ids.push(made.json::<Value>()["webhook"]["id"].as_str().unwrap().to_string());
    }

    let twenty_first = w.create("Hook 21", &w.general).await;

    assert_eq!(twenty_first.status, 409, "{}", twenty_first.text());
    let body = twenty_first.json::<Value>();
    assert_eq!(body["code"], "webhook-limit");
    assert!(body["title"].as_str().unwrap().contains("20"), "{body}");
    assert_eq!(w.rows(), 20);
    let list = w.list(&w.maya).await.json::<Value>();
    assert_eq!((list["webhooks"].as_array().unwrap().len(), list["limit"].clone()), (20, json!(20)));
    // The twenty are still there to be managed, and a place frees up.
    assert_eq!(w.rename(&w.maya, &ids[0], "Renamed").await.status, 200);
    let rotated = w.rotate(&w.maya, &ids[1]).await;
    assert_eq!(rotated.status, 200, "{}", rotated.text());
    assert_eq!(w.remove(&w.maya, &ids[2]).await.status, 204);
    assert_eq!(w.listed().await.len(), 19);
    assert_eq!(w.create("Hook 21", &w.general).await.status, 201);
    assert_eq!(w.create("Hook 22", &w.general).await.status, 409);
    // The limit is the server's: another server has its own twenty.
    let other = call(
        &w.nils.client,
        Method::POST,
        "/api/admin/webhooks",
        &w.elsewhere,
        Some(json!({ "name": "Hook", "channelId": channel_of(&w.server, &w.elsewhere, "general") })),
    )
    .await;
    assert_eq!(other.status, 201, "{}", other.text());
}

#[tokio::test]
async fn create_a_webhook_with_a_name_of_65_bytes_refused_naming_the_bound() {
    let w = world().await;
    let sixty_five = "a".repeat(65);

    let refused = w.create(&sixty_five, &w.general).await;

    assert_eq!(refused.status, 400, "{}", refused.text());
    let body = refused.json::<Value>();
    let about_name = body["errors"]["name"][0].as_str().unwrap_or_else(|| panic!("{body}"));
    assert!(about_name.contains("64"), "the bound is named: {about_name}");
    assert_eq!(w.rows(), 0);
    assert_eq!(
        count_authors(&w),
        0,
        "a refused name leaves no author row behind"
    );

    // 64 bytes pass, with a character of two bytes at the boundary.
    let exact = format!("{}é", "a".repeat(62));
    assert_eq!(exact.len(), 64);
    let accepted = w.create(&exact, &w.general).await;
    assert_eq!(accepted.status, 201, "{}", accepted.text());
    assert_eq!(accepted.json::<Value>()["webhook"]["name"], exact.as_str());
    // 64 characters are too many when one takes two bytes.
    let over = format!("{}é", "a".repeat(63));
    assert_eq!(over.chars().count(), 64);
    assert_eq!(w.create(&over, &w.general).await.status, 400);
    assert_eq!(w.create(&"ą".repeat(33), &w.general).await.status, 400);
    assert_eq!(w.create(&"ą".repeat(32), &w.general).await.status, 201);
    // The same rule on a rename.
    let (id, _) = w.made("Plain").await;
    let renamed = w.rename(&w.maya, &id, &sixty_five).await;
    assert_eq!(renamed.status, 400);
    assert!(renamed.json::<Value>()["errors"]["name"][0].as_str().unwrap().contains("64"));
    assert_eq!(w.rename(&w.maya, &id, &exact).await.status, 200);
}

#[tokio::test]
async fn a_name_with_a_control_character_is_refused_on_create_and_rename_and_a_directional_one_is_not() {
    let w = world().await;
    let (id, _) = w.made("Plain").await;
    let before = w.rows();

    for bad in ["a\u{7}b", "a\u{1f}b", "a\u{7f}b", "a\u{85}b"] {
        let refused = w.create(bad, &w.general).await;
        assert_eq!(refused.status, 400, "{bad:?}: {}", refused.text());
        assert!(refused.json::<Value>()["errors"]["name"].is_array(), "{bad:?}");
        let renamed = w.rename(&w.maya, &id, bad).await;
        assert_eq!(renamed.status, 400, "{bad:?}: {}", renamed.text());
        assert!(renamed.json::<Value>()["errors"]["name"].is_array(), "{bad:?}");
    }
    assert_eq!(w.rows(), before, "a refused name makes no webhook");

    let directional = "a\u{202e}b";
    let made = w.create(directional, &w.general).await;
    assert_eq!(made.status, 201, "{}", made.text());
    assert_eq!(made.json::<Value>()["webhook"]["name"], directional);
    assert_eq!(w.rename(&w.maya, &id, directional).await.status, 200);
}

fn count_authors(w: &World) -> i64 {
    w.server.database().query_row("SELECT count(*) FROM \"Users\" WHERE \"Origin\" = 'webhook'", [], |row| row.get(0)).unwrap()
}

#[tokio::test]
async fn a_blank_or_missing_name_is_refused_and_a_name_is_trimmed() {
    let w = world().await;
    for blank in ["", "   ", "\t\n", "\u{3000}"] {
        let refused = w.create(blank, &w.general).await;
        assert_eq!(refused.status, 400, "{blank:?}: {}", refused.text());
        assert!(refused.json::<Value>()["errors"]["name"].is_array(), "{blank:?}");
    }
    let without = call(&w.maya.client, Method::POST, "/api/admin/webhooks", &w.id, Some(json!({ "channelId": w.general }))).await;
    assert_eq!(without.status, 400);
    assert!(without.json::<Value>()["errors"]["name"].is_array());
    let not_text = call(&w.maya.client, Method::POST, "/api/admin/webhooks", &w.id, Some(json!({ "name": 7, "channelId": w.general }))).await;
    assert_eq!(not_text.status, 400);
    assert!(not_text.json::<Value>()["errors"]["name"].is_array());
    assert_eq!(w.rows(), 0);

    let padded = w.create("  Deploys \u{3000}", &w.general).await;
    assert_eq!(padded.status, 201, "{}", padded.text());
    assert_eq!(padded.json::<Value>()["webhook"]["name"], "Deploys");
    let (id, _) = parts(&padded.json::<Value>());
    let blank_rename = w.rename(&w.maya, &id, "  ").await;
    assert_eq!(blank_rename.status, 400);
    assert_eq!(names(&w.listed().await), ["Deploys"]);
    let missing = call(&w.maya.client, Method::PATCH, &format!("/api/admin/webhooks/{id}"), &w.id, Some(json!({}))).await;
    assert_eq!(missing.status, 400);
}

#[tokio::test]
async fn a_member_who_is_not_the_owner_including_one_holding_manage_server_is_refused_on_every_route() {
    let w = world().await;
    let (id, secret) = w.made("Deploys").await;
    let before = stored_hash(&w.server, &id);
    let audit_before = w.audit().len();

    refuse_everything(&w, &w.ada, &id).await;
    grant(&w.server, &w.id, &w.ada, MANAGE_SERVER);
    // The permission is really held: a route that asks for it lets her in.
    let invites = call(&w.ada.client, Method::GET, "/api/admin/invites", &w.id, None).await;
    assert_eq!(invites.status, 200, "{}", invites.text());
    refuse_everything(&w, &w.ada, &id).await;

    // Nothing changed.
    assert_eq!(names(&w.listed().await), ["Deploys"]);
    assert_eq!(stored_hash(&w.server, &id), before);
    assert_eq!(tokens::hash(&secret), before);
    assert_eq!(w.rows(), 1);
    assert_eq!(w.audit().len(), audit_before);
    // The owner is not refused.
    assert_eq!(w.list(&w.maya).await.status, 200);
}

async fn refuse_everything(w: &World, who: &Person, id: &str) {
    assert_eq!(w.list(who).await.status, 403);
    assert_eq!(w.create_as(who, "Mine", &w.general).await.status, 403);
    assert_eq!(w.rename(who, id, "Mine").await.status, 403);
    assert_eq!(w.rotate(who, id).await.status, 403);
    assert_eq!(w.remove(who, id).await.status, 403);
}

#[tokio::test]
async fn create_and_rotate_without_a_fresh_second_step_answer_fresh_mfa_required() {
    let w = world().await;
    let (id, secret) = w.made("Deploys").await;
    let before = stored_hash(&w.server, &id);
    second_step(&w.server, &w.maya, Some(3600));

    let create = w.create("Another", &w.general).await;
    let rotate = w.rotate(&w.maya, &id).await;

    for refused in [&create, &rotate] {
        assert_eq!(refused.status, 403, "{}", refused.text());
        assert_eq!(refused.json::<Value>()["code"], "fresh-mfa-required");
    }
    assert_eq!(w.rows(), 1, "nothing was made");
    assert_eq!(stored_hash(&w.server, &id), before, "the secret was not changed");
    assert_eq!(tokens::hash(&secret), before);
    // The other three do not ask.
    assert_eq!(w.list(&w.maya).await.status, 200);
    assert_eq!(w.rename(&w.maya, &id, "Renamed").await.status, 200);
    // Never passed is as stale as long ago.
    second_step(&w.server, &w.maya, None);
    assert_eq!(w.create("Another", &w.general).await.json::<Value>()["code"], "fresh-mfa-required");

    second_step(&w.server, &w.maya, Some(10));
    assert_eq!(w.create("Another", &w.general).await.status, 201);
    assert_eq!(w.rotate(&w.maya, &id).await.status, 200);
    assert_eq!(w.remove(&w.maya, &id).await.status, 204);
}

#[tokio::test]
async fn create_while_the_switch_is_off_answers_webhooks_disabled_and_the_list_says_so() {
    let w = world().await;
    let (id, _) = w.made("Deploys").await;

    switch(&w.server, false);
    let refused = w.create("Another", &w.general).await;
    let list = w.list(&w.maya).await.json::<Value>();

    assert_eq!(refused.status, 409, "{}", refused.text());
    assert_eq!(refused.json::<Value>()["code"], "webhooks-disabled");
    assert_eq!(list["enabled"], false);
    assert_eq!(w.rows(), 1);
    // The rest keeps working, so that an owner can still clean up.
    assert_eq!(list["webhooks"].as_array().unwrap().len(), 1);
    assert_eq!(w.rename(&w.maya, &id, "Renamed").await.status, 200);
    assert_eq!(w.rotate(&w.maya, &id).await.status, 200);

    switch(&w.server, true);
    assert_eq!(w.list(&w.maya).await.json::<Value>()["enabled"], true);
    assert_eq!(w.create("Another", &w.general).await.status, 201);

    switch(&w.server, false);
    assert_eq!(w.remove(&w.maya, &id).await.status, 204);
    assert_eq!(w.create("Third", &w.general).await.json::<Value>()["code"], "webhooks-disabled");
}

#[tokio::test]
async fn a_switch_that_was_never_set_is_off() {
    let server = Server::start().await;
    server.found("root").await;
    let maya = server.register("maya").await;
    let made = maya.client.post_json("/api/servers", &json!({ "name": "Crew" })).await;
    let id = made.json::<Value>()["id"].as_str().unwrap().to_string();
    let general = channel_of(&server, &id, "general");
    let create = || call(&maya.client, Method::POST, "/api/admin/webhooks", &id, Some(json!({ "name": "Deploys", "channelId": general })));

    // No operations row at all, then a row whose column is NULL.
    let nothing = create().await;
    assert_eq!(nothing.json::<Value>()["code"], "webhooks-disabled", "{}", nothing.text());
    assert_eq!(call(&maya.client, Method::GET, "/api/admin/webhooks", &id, None).await.json::<Value>()["enabled"], false);
    switch(&server, true);
    server.database().execute("UPDATE \"OperationsSettings\" SET \"IncomingWebhooksEnabled\" = NULL", []).unwrap();
    assert_eq!(create().await.json::<Value>()["code"], "webhooks-disabled");
    assert_eq!(call(&maya.client, Method::GET, "/api/admin/webhooks", &id, None).await.json::<Value>()["enabled"], false);
}

#[tokio::test]
async fn the_url_is_answered_by_create_and_rotate_only_and_rotate_changes_it() {
    let w = world().await;

    let made = w.create("Deploys", &w.general).await;

    assert_eq!(made.status, 201, "{}", made.text());
    let created = made.json::<Value>();
    let (id, secret) = parts(&created);
    assert_eq!(id, id.to_lowercase());
    assert_eq!(id, created["webhook"]["id"].as_str().unwrap());
    assert_eq!(created["webhook"]["name"], "Deploys");
    assert_eq!(created["webhook"]["channelId"], w.general.as_str());
    assert_eq!(created["webhook"]["rotatedAt"], Value::Null);
    assert!(created["webhook"]["createdAt"].as_str().unwrap().ends_with('Z'));
    assert!(secret.len() >= 43, "32 random bytes: {secret}");
    assert_eq!(made.header("cache-control"), Some("no-store"));
    // Only the hash is stored.
    let hash = stored_hash(&w.server, &id);
    assert_eq!(hash, tokens::hash(&secret));
    assert!(!hash.contains(&secret));

    let rotated = w.rotate(&w.maya, &id).await;
    assert_eq!(rotated.status, 200, "{}", rotated.text());
    let again = rotated.json::<Value>();
    let (same_id, new_secret) = parts(&again);
    assert_eq!(same_id, id);
    assert_ne!(new_secret, secret);
    assert_eq!(again["webhook"]["id"], id.as_str());
    assert!(again["webhook"]["rotatedAt"].as_str().unwrap().ends_with('Z'));
    assert_eq!(rotated.header("cache-control"), Some("no-store"));
    assert_eq!(stored_hash(&w.server, &id), tokens::hash(&new_secret), "the old secret stops working at once");
    assert_ne!(stored_hash(&w.server, &id), hash);

    // The list, the rename and the delete carry neither.
    let list = w.list(&w.maya).await;
    let renamed = w.rename(&w.maya, &id, "Releases").await;
    for answer in [&list, &renamed] {
        let text = answer.text();
        assert!(!text.contains(&secret) && !text.contains(&new_secret), "{text}");
        assert!(!text.contains("/api/webhooks/") && !text.contains("\"url\"") && !text.contains("secret"), "{text}");
    }
    let listed = &list.json::<Value>()["webhooks"][0];
    let mut keys: Vec<_> = listed.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["channelId", "createdAt", "id", "name", "rotatedAt"]);
    assert!(listed["rotatedAt"].is_string());
    let renamed = renamed.json::<Value>();
    assert_eq!((renamed["id"].as_str(), renamed["name"].as_str()), (Some(id.as_str()), Some("Releases")));
    let removed = w.remove(&w.maya, &id).await;
    assert_eq!((removed.status.as_u16(), removed.body.len()), (204, 0));
}

#[tokio::test]
async fn the_url_starts_with_the_public_address_of_the_instance() {
    let server = Server::start_with(&[("Operations__PublicUrl", "https://chat.test/")]).await;
    server.found("root").await;
    let maya = server.register("maya").await;
    let made = maya.client.post_json("/api/servers", &json!({ "name": "Crew" })).await;
    let id = made.json::<Value>()["id"].as_str().unwrap().to_string();
    let general = channel_of(&server, &id, "general");
    switch(&server, true);

    let response = call(&maya.client, Method::POST, "/api/admin/webhooks", &id, Some(json!({ "name": "Deploys", "channelId": general }))).await;

    assert_eq!(response.status, 201, "{}", response.text());
    let answer = response.json::<Value>();
    let hook = answer["webhook"]["id"].as_str().unwrap();
    assert!(answer["url"].as_str().unwrap().starts_with(&format!("https://chat.test/api/webhooks/{hook}/")), "{answer}");
}

#[tokio::test]
async fn rename_changes_the_list_and_the_author_rows_display_name() {
    let w = world().await;
    let (id, _) = w.made("Deploys").await;
    let author = |w: &World| -> (String, String, String, bool) {
        w.server
            .database()
            .query_row(
                "SELECT u.\"Username\", u.\"DisplayName\", u.\"Origin\", u.\"IsDisabled\" FROM \"Webhooks\" h JOIN \"Users\" u ON u.\"Id\" = h.\"AuthorId\" WHERE h.\"Id\" = ?1",
                [id.to_uppercase()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap()
    };
    assert_eq!(author(&w), (format!("webhook:{id}"), "Deploys".into(), "webhook".into(), true));

    let renamed = w.rename(&w.maya, &id, "  Releases  ").await;

    assert_eq!(renamed.status, 200, "{}", renamed.text());
    assert_eq!(renamed.json::<Value>()["name"], "Releases");
    assert_eq!(names(&w.listed().await), ["Releases"]);
    assert_eq!(author(&w).1, "Releases");
    assert_eq!(w.audit().iter().filter(|line| line.0 == "webhook.update").count(), 1);
    // The same name again changes nothing and writes no line.
    assert_eq!(w.rename(&w.maya, &id, "Releases").await.status, 200);
    assert_eq!(w.audit().iter().filter(|line| line.0 == "webhook.update").count(), 1);
}

#[tokio::test]
async fn delete_removes_the_webhook_and_since_it_posted_nothing_its_author_row() {
    let w = world().await;
    let (id, _) = w.made("Deploys").await;
    let (kept, _) = w.made("Kept").await;
    let author_of = |id: &str| -> Id {
        w.server.database().query_row("SELECT \"AuthorId\" FROM \"Webhooks\" WHERE \"Id\" = ?1", [id.to_uppercase()], |row| row.get(0)).unwrap()
    };
    let (gone_author, kept_author) = (author_of(&id), author_of(&kept));
    let users = |author: Id| -> i64 {
        w.server.database().query_row("SELECT count(*) FROM \"Users\" WHERE \"Id\" = ?1", [author], |row| row.get(0)).unwrap()
    };
    let described = |author: Id| -> i64 {
        w.server.database().query_row("SELECT count(*) FROM \"IntegrationAuthors\" WHERE \"UserId\" = ?1", [author], |row| row.get(0)).unwrap()
    };

    let removed = w.remove(&w.maya, &id).await;

    assert_eq!((removed.status.as_u16(), removed.body.len()), (204, 0));
    assert_eq!(names(&w.listed().await), ["Kept"]);
    assert_eq!((users(gone_author), described(gone_author)), (0, 0));
    assert_eq!((users(kept_author), described(kept_author)), (1, 1));
    assert_eq!(w.remove(&w.maya, &id).await.status, 404, "it is gone");
    assert_eq!(w.rename(&w.maya, &id, "Back").await.status, 404);
    assert_eq!(w.rotate(&w.maya, &id).await.status, 404);
}

#[tokio::test]
async fn delete_keeps_the_author_row_of_a_webhook_that_posted() {
    let w = world().await;
    let (id, _) = w.made("Deploys").await;
    let db = w.server.database();
    let (author, server): (Id, Id) = db
        .query_row("SELECT \"AuthorId\", \"ServerId\" FROM \"Webhooks\" WHERE \"Id\" = ?1", [id.to_uppercase()], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap();
    let message = post_integration(
        &db,
        &Messages::new(Language::English),
        server,
        author,
        Id::parse(&w.general).unwrap(),
        "Build 42 passed",
        &Marker::webhook(),
    )
    .unwrap_or_else(|stop| panic!("not posted: {stop:?}"))
    .message
    .id;

    assert_eq!(w.remove(&w.maya, &id).await.status, 204);

    assert_eq!(w.rows(), 0);
    let name: String = db.query_row("SELECT \"DisplayName\" FROM \"Users\" WHERE \"Id\" = ?1", [author], |row| row.get(0)).unwrap();
    assert_eq!(name, "Deploys", "the row stays for its message");
    let posted: i64 = db.query_row("SELECT count(*) FROM \"Messages\" WHERE \"Id\" = ?1 AND \"AuthorId\" = ?2", params![message, author], |row| row.get(0)).unwrap();
    assert_eq!(posted, 1);
}

#[tokio::test]
async fn a_channel_that_is_not_a_text_channel_a_channel_of_another_server_and_a_webhook_of_another_server_are_refused() {
    let w = world().await;
    let voice = add_channel(&w.server, &w.id, "rooms", 1);
    let foreign = channel_of(&w.server, &w.elsewhere, "general");
    let (id, secret) = w.made("Deploys").await;
    let before = stored_hash(&w.server, &id);

    for (what, channel) in [
        ("a voice channel", json!(voice)),
        ("a channel of another server", json!(foreign)),
        ("a channel that is not there", json!(Id::random().to_string())),
        ("an id that is no id", json!("general")),
        ("no channel", Value::Null),
        ("a number", json!(5)),
    ] {
        let refused = call(&w.maya.client, Method::POST, "/api/admin/webhooks", &w.id, Some(json!({ "name": "Other", "channelId": channel }))).await;
        assert_eq!(refused.status, 400, "{what}: {}", refused.text());
        assert!(refused.json::<Value>()["errors"]["channelId"].is_array(), "{what}: {}", refused.text());
    }
    let absent = call(&w.maya.client, Method::POST, "/api/admin/webhooks", &w.id, Some(json!({ "name": "Other" }))).await;
    assert_eq!(absent.status, 400);
    assert!(absent.json::<Value>()["errors"]["channelId"].is_array());
    assert_eq!(w.rows(), 1);
    assert_eq!(count_authors(&w), 1, "a refused channel leaves no author row behind");

    // The webhook is this server's alone: its owner is a stranger to it
    // through another server's header, and is told it is not there.
    let path = format!("/api/admin/webhooks/{id}");
    let hidden = [
        call(&w.nils.client, Method::PATCH, &path, &w.elsewhere, Some(json!({ "name": "Mine" }))).await,
        call(&w.nils.client, Method::POST, &format!("{path}/rotate"), &w.elsewhere, None).await,
        call(&w.nils.client, Method::DELETE, &path, &w.elsewhere, None).await,
    ];
    for answer in hidden {
        assert_eq!(answer.status, 404, "{}", answer.text());
    }
    let elsewhere_list = call(&w.nils.client, Method::GET, "/api/admin/webhooks", &w.elsewhere, None).await.json::<Value>();
    assert_eq!(elsewhere_list["webhooks"], json!([]));
    // And an id that is no id at all is not a route.
    assert_eq!(call(&w.maya.client, Method::DELETE, "/api/admin/webhooks/nope", &w.id, None).await.status, 404);
    assert_eq!(call(&w.maya.client, Method::DELETE, &format!("/api/admin/webhooks/{}", Id::random()), &w.id, None).await.status, 404);
    assert_eq!(names(&w.listed().await), ["Deploys"]);
    assert_eq!(stored_hash(&w.server, &id), before);
    assert_eq!(tokens::hash(&secret), before);
}

#[tokio::test]
async fn a_webhook_may_post_to_any_text_channel_of_its_server() {
    let w = world().await;

    let made = w.create("Notices", &w.announcements).await;

    assert_eq!(made.status, 201, "{}", made.text());
    assert_eq!(made.json::<Value>()["webhook"]["channelId"], w.announcements.as_str());
    assert_eq!(w.listed().await[0]["channelId"], w.announcements.as_str());
}

#[tokio::test]
async fn after_an_ownership_transfer_the_new_owner_manages_the_existing_webhooks_and_the_old_one_does_not() {
    let w = world().await;
    let (id, secret) = w.made("Deploys").await;
    let before = stored_hash(&w.server, &id);

    let handed = call(&w.maya.client, Method::POST, "/api/admin/server/transfer", &w.id, Some(json!({ "userId": w.ada.id }))).await;
    assert_eq!(handed.status, 204, "{}", handed.text());

    assert_eq!(stored_hash(&w.server, &id), before, "the URL keeps working");
    assert_eq!(tokens::hash(&secret), before);
    refuse_everything(&w, &w.maya, &id).await;
    let list = w.list(&w.ada).await;
    assert_eq!(list.status, 200, "{}", list.text());
    assert_eq!(names(list.json::<Value>()["webhooks"].as_array().unwrap()), ["Deploys"]);
    assert_eq!(w.rename(&w.ada, &id, "Releases").await.status, 200);
    let rotated = w.rotate(&w.ada, &id).await;
    assert_eq!(rotated.status, 200, "{}", rotated.text());
    assert_ne!(parts(&rotated.json::<Value>()).1, secret);
    let second = w.create_as(&w.ada, "Second", &w.general).await;
    assert_eq!(second.status, 201, "{}", second.text());
    assert_eq!(w.remove(&w.ada, &id).await.status, 204);
    assert_eq!(names(&w.listed_by(&w.ada).await), ["Second"]);
}

impl World {
    async fn listed_by(&self, who: &Person) -> Vec<Value> {
        self.list(who).await.json::<Value>()["webhooks"].as_array().unwrap().clone()
    }
}

#[tokio::test]
async fn deleting_the_channel_removes_its_webhook_from_the_list() {
    let w = world().await;
    let doomed = w.create("Doomed", &w.announcements).await;
    assert_eq!(doomed.status, 201, "{}", doomed.text());
    let (stays, _) = w.made("Stays").await;
    assert_eq!(w.listed().await.len(), 2);

    let deleted = call(&w.maya.client, Method::DELETE, &format!("/api/admin/channels/{}", w.announcements), &w.id, None).await;

    assert_eq!(deleted.status, 204, "{}", deleted.text());
    let listed = w.listed().await;
    assert_eq!(names(&listed), ["Stays"]);
    assert_eq!(listed[0]["id"], stays.as_str());
    assert_eq!(w.rows(), 1);
    // The webhook that went with the channel is not there to manage.
    let gone = doomed.json::<Value>()["webhook"]["id"].as_str().unwrap().to_string();
    assert_eq!(w.rename(&w.maya, &gone, "Back").await.status, 404);
}

#[tokio::test]
async fn every_change_leaves_one_audit_entry_with_the_right_action_and_none_holds_the_secret() {
    let w = world().await;
    let made = w.create("Deploys", &w.general).await;
    let (id, first) = parts(&made.json::<Value>());
    assert_eq!(w.rename(&w.maya, &id, "Releases").await.status, 200);
    let rotated = w.rotate(&w.maya, &id).await;
    let (_, second) = parts(&rotated.json::<Value>());
    assert_eq!(w.remove(&w.maya, &id).await.status, 204);
    // Refused changes leave nothing.
    assert_eq!(w.create_as(&w.ada, "Mine", &w.general).await.status, 403);
    assert_eq!(w.create(&"a".repeat(65), &w.general).await.status, 400);

    let audit = w.audit();

    let actions: Vec<_> = audit.iter().map(|line| line.0.as_str()).collect();
    assert_eq!(actions, ["webhook.create", "webhook.update", "webhook.rotate", "webhook.delete"]);
    let sentences: Vec<_> = audit.iter().map(|line| line.1.as_str()).collect();
    assert_eq!(
        sentences,
        [
            "Maya created the webhook Deploys",
            "Maya renamed the webhook to Releases",
            "Maya rotated the secret of the webhook Releases",
            "Maya deleted the webhook Releases",
        ]
    );
    for line in &audit {
        assert_eq!((line.2.as_str(), line.3.as_str()), ("webhook", id.to_uppercase().as_str()), "{line:?}");
        let changes = line.5.as_deref().unwrap_or_else(|| panic!("no changes in {line:?}"));
        assert!(changes.contains("{\"field\":\"channel\",\"to\":\"general\"}"), "{changes}");
    }
    assert_eq!(audit[0].4, "Deploys");
    assert!(audit[1].5.as_deref().unwrap().contains("{\"field\":\"name\",\"from\":\"Deploys\",\"to\":\"Releases\"}"));
    assert_eq!(audit[3].4, "Releases");

    // Neither secret is in any entry, in any column, or in any line of the log.
    let db = w.server.database();
    let mut statement = db.prepare("SELECT * FROM \"ServerAuditEntries\"").unwrap();
    let columns = statement.column_count();
    let mut rows = statement.query([]).unwrap();
    while let Some(row) = rows.next().unwrap() {
        for column in 0..columns {
            let text = match row.get_ref(column).unwrap() {
                rusqlite::types::ValueRef::Text(bytes) => String::from_utf8_lossy(bytes).into_owned(),
                _ => continue,
            };
            assert!(!text.contains(&first) && !text.contains(&second), "{text}");
        }
    }
    for line in w.server.log() {
        assert!(!line.contains(&first) && !line.contains(&second), "{line}");
    }
}
