//! The author row of a webhook or a bot is nobody: every route that finds a
//! person or acts on one answers it as an account that is not there, and only
//! the routes that show what it wrote show it, marked as what it is. The card
//! of the integration is for the members of its server.
//!
//! The walk is the Discord placeholders' (`discord_placeholders.rs`), for the
//! two origins that came after. It fails when a route that names a person is
//! not walked, the same inventory that test keeps.

use std::collections::BTreeSet;

use http::Method;
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use stellarr_api::integrations::{Kind, Operator, create_author, describe_author};
use stellarr_api::messages::post::{Marker, post_integration};
use stellarr_api::values::{Id, Timestamp};
use stellarr_messages::{Language, Messages};

use crate::discord_placeholders::{ROUTES_NAMING_A_PERSON, routes_naming_a_person, send};
use crate::support::{Client, PASSWORD, Person, Request, Response, Server};

struct World {
    server: Server,
    ada: Person,
    nils: Person,
    ilya: Person,
    instance: Id,
    general: String,
    voice: String,
    /// The author row of a webhook and of a bot, each with a message in `general`.
    webhook: Author,
    bot: Author,
}

struct Author {
    id: Id,
    username: String,
    message: Id,
}

fn db(server: &Server) -> Connection {
    server.database()
}

fn post_as(db: &Connection, instance: Id, channel: &str, author: Id, marker: &Marker, text: &str) -> Id {
    let channel = Id::parse(channel).unwrap();
    post_integration(db, &Messages::new(Language::English), instance, author, channel, text, marker)
        .unwrap_or_else(|stop| panic!("the message was not posted: {stop:?}"))
        .message
        .id
}

async fn world() -> World {
    let server = Server::start().await;
    let ada = server.found("ada").await;
    let nils = server.register("nils").await;
    let ilya = server.register("ilya").await;
    let connection = db(&server);
    let instance: Id = connection.query_row("SELECT \"Id\" FROM \"Servers\"", [], |row| row.get(0)).unwrap();
    let general: String = connection
        .query_row("SELECT \"Id\" FROM \"Channels\" WHERE \"Kind\" = 0 ORDER BY \"Position\" LIMIT 1", [], |row| row.get(0))
        .unwrap();
    let general = general.to_lowercase();
    let voice: Option<String> = connection
        .query_row("SELECT \"Id\" FROM \"Channels\" WHERE \"Kind\" = 1 LIMIT 1", [], |row| row.get(0))
        .ok();
    let voice = voice.map(|id| id.to_lowercase()).unwrap_or_else(|| {
        let id = Id::random();
        connection
            .execute(
                "INSERT INTO \"Channels\" (\"Id\", \"ServerId\", \"Name\", \"Kind\", \"Position\", \"Topic\", \"SlowModeSeconds\", \"HideAfterInactivityHours\", \"UserLimit\", \"SectionId\")
                 VALUES (?1, ?2, 'rooms', 1, 30, '', 0, 0, 0, NULL)",
                params![id, instance],
            )
            .unwrap();
        id.to_string()
    });

    let webhook_owner = Id::random();
    let webhook_id = create_author(&connection, Kind::Webhook, instance, webhook_owner, "Deploy notices").unwrap();
    // A webhook names it, so the card says it is active.
    connection
        .execute(
            "INSERT INTO \"Webhooks\" (\"Id\", \"ServerId\", \"ChannelId\", \"AuthorId\", \"Name\", \"SecretHash\", \"CreatedById\", \"CreatedAt\")
             VALUES (?1, ?2, ?3, ?4, 'Deploy notices', 'x', ?5, ?6)",
            params![webhook_owner, instance, Id::parse(&general).unwrap(), webhook_id, Id::parse(&ada.id).unwrap(), Timestamp::now()],
        )
        .unwrap();
    let webhook_message = post_as(&connection, instance, &general, webhook_id, &Marker::webhook(), "Build 42 failed @everyone");

    let installation = Id::random();
    let bot_id = create_author(&connection, Kind::Bot, instance, installation, "Dice").unwrap();
    describe_author(
        &connection,
        bot_id,
        "dice",
        &Operator {
            name: "Dice Club".to_string(),
            url: "https://dice.example".to_string(),
        },
    )
    .unwrap();
    let bot_message = post_as(
        &connection,
        instance,
        &general,
        bot_id,
        &Marker::bot(Id::parse(&ilya.id).unwrap(), "rzut"),
        "2d6 = 7 @wszyscy",
    );

    // Give both a password and an address, so that refusing them proves more
    // than a missing hash or a missing address: the password is everybody's.
    for (author, email) in [(webhook_id, "hook@example.com"), (bot_id, "dice@example.com")] {
        connection
            .execute(
                "UPDATE \"Users\" SET \"PasswordHash\" = (SELECT \"PasswordHash\" FROM \"Users\" WHERE \"Id\" = ?2),
                        \"Email\" = ?3, \"NormalizedEmail\" = ?4 WHERE \"Id\" = ?1",
                params![author, Id::parse(&ada.id).unwrap(), email, email.to_uppercase()],
            )
            .unwrap();
    }
    let username = |id: Id| -> String { connection.query_row("SELECT \"Username\" FROM \"Users\" WHERE \"Id\" = ?1", [id], |row| row.get(0)).unwrap() };
    let webhook = Author { id: webhook_id, username: username(webhook_id), message: webhook_message };
    let bot = Author { id: bot_id, username: username(bot_id), message: bot_message };
    drop(connection);
    World { server, ada, nils, ilya, instance, general, voice, webhook, bot }
}

async fn register(client: &Client, w: &World, username: &str, email: &str) -> Response {
    client
        .post_json(
            "/api/auth/register",
            &json!({
                "username": username,
                "displayName": "Taker",
                "email": email,
                "password": "Taker!2026-long-enough",
                "inviteCode": w.server.invite(),
            }),
        )
        .await
}

#[tokio::test]
async fn webhook_and_bot_author_rows_are_absent_or_refused_everywhere_a_person_is_found_or_acted_on() {
    let w = world().await;
    let mut walked: BTreeSet<&str> = BTreeSet::new();
    let anonymous = w.server.client();
    let authors = [&w.webhook, &w.bot];

    // The controls, once: the same requests reach a person.
    assert_eq!(send(&w.nils.client, Method::POST, "/api/social/conversations", Some(json!({ "userId": w.ilya.id }))).await, 200);
    let response = w.nils.client.post_json("/api/social/requests", &json!({ "username": "ilya" })).await;
    assert_eq!(response.json::<Value>()["result"], "sent");
    assert_eq!(send(&w.nils.client, Method::POST, &format!("/api/social/blocks/{}", w.ilya.id), None).await, 204);
    assert_eq!(send(&w.nils.client, Method::DELETE, &format!("/api/social/blocks/{}", w.ilya.id), None).await, 204);
    let invite = w.ada.client.post_json("/api/admin/invites", &json!({ "channelId": null })).await;
    assert!(invite.status.is_success(), "{}", invite.text());
    let invite_id = invite.json::<Value>()["id"].as_str().unwrap().to_string();
    assert_eq!(
        // ilya is a member already, which only a person can be told.
        send(&w.ada.client, Method::POST, &format!("/api/admin/invites/{invite_id}/members/{}", w.ilya.id), None).await,
        409
    );

    let base_role: String = db(&w.server)
        .query_row("SELECT \"Id\" FROM \"ServerRoles\" WHERE \"IsSystem\" = 1 AND \"IsOwner\" = 0 LIMIT 1", [], |row| row.get(0))
        .unwrap();
    let nil = "00000000-0000-0000-0000-000000000000";

    for author in authors {
        let id = author.id.to_string();
        let name = author.username.clone();
        assert!(name.contains(':'), "{name}");

        // Signing in, with the account's right password, however it is written.
        for username in [name.clone(), name.to_uppercase()] {
            let response = anonymous.post_json("/api/auth/login", &json!({ "username": username, "password": PASSWORD })).await;
            assert_eq!(response.status, 401, "{username}: {}", response.text());
        }
        // Nobody signs up with the name, and recovery treats it as unknown.
        let taken = register(&anonymous, &w, &name, "taker@example.com").await;
        assert_eq!(taken.status, 400, "{name}: {}", taken.text());
        let recovery = anonymous
            .post_json("/api/auth/recovery/redeem", &json!({ "username": name, "code": "AAAA-BBBB-CCCC", "newPassword": "Another!2026-long" }))
            .await;
        assert_eq!(recovery.status, 400, "{name}: {}", recovery.text());

        // Direct messages, friends and blocks: as an account that does not exist.
        assert_eq!(send(&w.nils.client, Method::POST, "/api/social/conversations", Some(json!({ "userId": id }))).await, 404, "{name}");
        let response = w.nils.client.post_json("/api/social/requests", &json!({ "username": name })).await;
        assert_eq!(response.json::<Value>()["result"], "unknown-user", "{name}");
        walked.insert("/api/social/blocks/{userId}");
        walked.insert("/api/social/friends/{userId}");
        assert_eq!(send(&w.nils.client, Method::POST, &format!("/api/social/blocks/{id}"), None).await, 404, "{name}");
        assert_eq!(send(&w.nils.client, Method::DELETE, &format!("/api/social/blocks/{id}"), None).await, 404, "{name}");
        assert_eq!(send(&w.nils.client, Method::DELETE, &format!("/api/social/friends/{id}"), None).await, 404, "{name}");
        let social = w.nils.client.get("/api/social").await.text();
        assert!(!social.contains(&id), "{social}");

        // An invite sent to it, the moderation of a member, and the successor.
        walked.insert("/api/admin/invites/{invite_id}/members/{user_id}");
        assert_eq!(send(&w.ada.client, Method::POST, &format!("/api/admin/invites/{invite_id}/members/{id}"), None).await, 404, "{name}");
        for (method, route, path, body) in [
            (Method::PATCH, "/api/admin/members/{userId}/role", format!("/api/admin/members/{id}/role"), Some(json!({ "roleId": base_role.to_lowercase() }))),
            (Method::POST, "/api/admin/members/{userId}/ban", format!("/api/admin/members/{id}/ban"), Some(json!({ "reason": "integration" }))),
            (Method::DELETE, "/api/admin/members/{userId}", format!("/api/admin/members/{id}"), None),
            (Method::DELETE, "/api/admin/bans/{userId}", format!("/api/admin/bans/{id}"), None),
            (Method::PUT, "/api/admin/channels/{channelId}/bots/{userId}/mute", format!("/api/admin/channels/{}/bots/{id}/mute", w.voice), None),
            (Method::DELETE, "/api/admin/channels/{channelId}/bots/{userId}/mute", format!("/api/admin/channels/{}/bots/{id}/mute", w.voice), None),
            (Method::DELETE, "/api/admin/channels/{channelId}/members/{userId}", format!("/api/admin/channels/{}/members/{id}", w.voice), None),
            (Method::PATCH, "/api/admin/channels/{channelId}/members/{userId}", format!("/api/admin/channels/{}/members/{id}", w.voice), Some(json!({ "targetChannelId": w.voice }))),
        ] {
            walked.insert(route);
            assert_eq!(send(&w.ada.client, method.clone(), &path, body).await, 404, "{name}: {method} {path}");
        }
        // The operator's panel manages the members of the instance server, and
        // an author row belongs to no server as a member.
        for (method, route, path, body) in [
            (Method::GET, "/api/cockpit/users/{userId}/security", format!("/api/cockpit/users/{id}/security"), None),
            (Method::PATCH, "/api/cockpit/users/{userId}/role", format!("/api/cockpit/users/{id}/role"), Some(json!({ "roleId": base_role.to_lowercase() }))),
            (Method::PATCH, "/api/cockpit/users/{userId}/status", format!("/api/cockpit/users/{id}/status"), Some(json!({ "disabled": false }))),
            (Method::POST, "/api/cockpit/users/{userId}/security/recover", format!("/api/cockpit/users/{id}/security/recover"), Some(json!({ "reason": "integration" }))),
            (Method::POST, "/api/cockpit/users/{userId}/identities/{identityId}/remove", format!("/api/cockpit/users/{id}/identities/{nil}/remove"), None),
        ] {
            walked.insert(route);
            assert_eq!(send(&w.ada.client, method.clone(), &path, body).await, 404, "{name}: {method} {path}");
        }
        // The successor must be a member: refused as an invalid choice.
        assert_eq!(send(&w.ada.client, Method::POST, "/api/admin/server/transfer", Some(json!({ "userId": id }))).await, 400, "{name}");

        // Member lists: it is no member of anything. (The bootstrap is left
        // out: it carries the recent messages, whose author it rightly is.)
        for path in ["/api/admin/members", "/api/admin/bans", "/api/servers"] {
            let listed = w.ada.client.get(path).await;
            assert!(listed.status.is_success(), "{path}: {}", listed.text());
            assert!(!listed.text().contains(&id), "{path}");
        }
        let members: i64 = db(&w.server)
            .query_row("SELECT COUNT(*) FROM \"ServerMembers\" WHERE \"UserId\" = ?1", [author.id], |row| row.get(0))
            .unwrap();
        assert_eq!(members, 0);

        // Mentions: neither its username nor its name reaches it.
        let sent = w
            .ada
            .client
            .post_json(&format!("/api/channels/{}/messages", w.general), &json!({ "content": format!("@{name} and @Dice and @Deploy, hello") }))
            .await;
        assert!(sent.status.is_success(), "{}", sent.text());
        let reached: i64 = db(&w.server)
            .query_row("SELECT COUNT(*) FROM \"UserNotifications\" WHERE \"UserId\" = ?1", [author.id], |row| row.get(0))
            .unwrap();
        assert_eq!(reached, 0, "{name}");
    }

    // What they wrote is shown, and says whose it is: marked, with the kind.
    let (hook, bot) = (&w.webhook, &w.bot);
    type Select<'a> = &'a dyn Fn(&Value) -> Vec<Value>;
    let views: [(String, Select); 4] = [
        (format!("/api/channels/{}/messages", w.general), &|v| v["messages"].as_array().cloned().unwrap_or_default()),
        (format!("/api/channels/{}/messages/sync?after=0", w.general), &|v| {
            v["changes"].as_array().unwrap().iter().filter(|c| c["message"].is_object()).map(|c| c["message"].clone()).collect()
        }),
        (format!("/api/channels/{}/messages/search?query=failed", w.general), &|v| v.as_array().cloned().unwrap_or_default()),
        (format!("/api/channels/{}/messages/index?query=failed", w.general), &|v| v["messages"].as_array().cloned().unwrap_or_default()),
    ];
    for (path, select) in views {
        let response = w.ada.client.get(&path).await;
        assert_eq!(response.status, 200, "{path}: {}", response.text());
        let shown = select(&response.json());
        let found = shown.iter().find(|m| m["id"] == hook.message.to_string()).unwrap_or_else(|| panic!("{path}: {shown:?}"));
        assert_eq!(found["author"]["origin"], "webhook", "{path}");
        assert_eq!(found["author"]["id"], hook.id.to_string(), "{path}");
        assert_eq!(found["integration"], json!({ "kind": "webhook", "invoker": null, "command": null }), "{path}");
        assert_eq!(found["mentionsEveryone"], false, "{path}");
    }
    let history: Value = w.ada.client.get(&format!("/api/channels/{}/messages", w.general)).await.json();
    let reply = history["messages"].as_array().unwrap().iter().find(|m| m["id"] == bot.message.to_string()).unwrap();
    assert_eq!(reply["author"]["origin"], "bot");
    assert_eq!(
        reply["integration"],
        json!({ "kind": "bot", "invoker": { "id": w.ilya.id, "displayName": "Ilya" }, "command": "rzut" })
    );
    assert_eq!(reply["mentionsEveryone"], false);
    let ordinary = history["messages"].as_array().unwrap().iter().find(|m| m["author"]["origin"].is_null()).unwrap();
    assert!(ordinary["integration"].is_null(), "{ordinary}");

    // Nobody rewrites a marked message; a moderator still removes it.
    let edit = w
        .ada
        .client
        .send(Request::new(Method::PATCH, &format!("/api/messages/{}", hook.message)).json(&json!({ "content": "rewritten" })))
        .await;
    assert_eq!(edit.status, 404, "{}", edit.text());
    let removed = w.ada.client.send(Request::new(Method::DELETE, &format!("/api/messages/{}", hook.message))).await;
    assert_eq!(removed.status, 204, "{}", removed.text());

    // A person reads as a person.
    let me: Value = w.ada.client.get("/api/session").await.json();
    assert!(me["user"]["origin"].is_null(), "{me}");

    // Every route that names a person in its path was walked.
    let routes = routes_naming_a_person();
    let expected: BTreeSet<String> = ROUTES_NAMING_A_PERSON.iter().map(|r| (*r).to_string()).collect();
    assert_eq!(routes, expected, "a route that names a person is not walked here");
    for route in ROUTES_NAMING_A_PERSON {
        assert!(walked.contains(route), "{route} was not walked");
    }
    let _ = w.instance;
}

#[tokio::test]
async fn register_an_account_named_webhook_id_is_refused_because_a_colon_is_not_a_name_character() {
    let w = world().await;
    let anonymous = w.server.client();
    let webhook_owner: Id = db(&w.server)
        .query_row("SELECT \"Id\" FROM \"Webhooks\" LIMIT 1", [], |row| row.get(0))
        .unwrap();

    // The very name of the row, and the shape for a bot and for a webhook
    // that does not exist: nobody can hold such a name.
    for name in [w.webhook.username.clone(), w.bot.username.clone(), format!("webhook:{webhook_owner}"), format!("bot:{}", Id::random())] {
        let refused = register(&anonymous, &w, &name, "taker@example.com").await;
        assert_eq!(refused.status, 400, "{name}: {}", refused.text());
        assert!(refused.json::<Value>()["errors"].get("username").is_some(), "{name}: {}", refused.text());
    }
    // The same request with an ordinary name gets past the name.
    let ordinary = register(&anonymous, &w, "taker42", "taker42@example.com").await;
    assert_eq!(ordinary.status, 201, "{}", ordinary.text());
}

#[tokio::test]
async fn the_card_of_an_integration_is_for_the_members_of_its_server() {
    let w = world().await;
    async fn get(client: &Client, id: Id) -> Response {
        client.get(&format!("/api/integrations/{id}")).await
    }

    // A member sees a webhook's card, with no slug and no operator.
    let hook = get(&w.nils.client, w.webhook.id).await;
    assert_eq!(hook.status, 200, "{}", hook.text());
    assert_eq!(
        hook.json::<Value>(),
        json!({
            "id": w.webhook.id.to_string(), "kind": "webhook", "name": "Deploy notices", "slug": null,
            "operator": null, "active": true, "mentions": false, "readsHistory": false, "direct": false
        })
    );
    // And a bot's, with who runs it. Nothing names the installation yet in
    // this package, so it is not active.
    let bot = get(&w.ilya.client, w.bot.id).await;
    assert_eq!(bot.status, 200, "{}", bot.text());
    assert_eq!(
        bot.json::<Value>(),
        json!({
            "id": w.bot.id.to_string(), "kind": "bot", "name": "Dice", "slug": "dice",
            "operator": { "name": "Dice Club", "url": "https://dice.example" }, "active": false,
            "mentions": false, "readsHistory": false, "direct": false
        })
    );

    // A row of a server the caller is no member of, a person, an id that is
    // nothing, and somebody who is not signed in.
    let connection = db(&w.server);
    let other = Id::random();
    connection
        .execute(
            "INSERT INTO \"Servers\" (\"Id\", \"Name\", \"CreatedAt\", \"SoundboardEveryoneCanPlay\", \"SoundboardRateLimited\") VALUES (?1, 'Elsewhere', ?2, 1, 0)",
            params![other, Timestamp::now()],
        )
        .unwrap();
    let foreign = create_author(&connection, Kind::Webhook, other, Id::random(), "Elsewhere hook").unwrap();
    for id in [foreign, Id::parse(&w.ilya.id).unwrap(), Id::random()] {
        let answer = get(&w.ada.client, id).await;
        assert_eq!(answer.status, 404, "{id}: {}", answer.text());
    }
    let anonymous = get(&w.server.anonymous(), w.webhook.id).await;
    assert_eq!(anonymous.status, 401, "{}", anonymous.text());

    // The card outlives the webhook for the messages it left.
    connection.execute("DELETE FROM \"Webhooks\"", []).unwrap();
    let after = get(&w.nils.client, w.webhook.id).await;
    assert_eq!(after.json::<Value>()["active"], false);
}
