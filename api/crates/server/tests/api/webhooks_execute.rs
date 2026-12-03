//! Posting through a webhook: the sender's side. A sender holds a URL and
//! nothing else, so every request here comes from a client that says nothing
//! of what it is and has no cookie, except where the test is about a member
//! who has one.

use std::time::Duration;

use http::Method;
use rusqlite::params;
use serde_json::{Value, json};
use stellarr_api::values::{Id, Timestamp};

use crate::support::{Client, Person, Request, Response, Server, TempDir};

/// Whatever `Retry-After` the answers of these tests may carry at most: the
/// window is a minute.
const WINDOW_SECONDS: u64 = 60;

struct World {
    server: Server,
    /// Owns the instance's server, and so makes the webhooks.
    owner: Person,
    /// A member, who may be mentioned.
    ada: Person,
    /// Posts as nobody: no session, no client header.
    sender: Client,
    general: String,
}

/// A webhook as its URL says it.
#[derive(Clone)]
struct Hook {
    id: String,
    secret: String,
}

impl Hook {
    fn path(&self) -> String {
        format!("/api/webhooks/{}/{}", self.id, self.secret)
    }

    fn bare(&self) -> String {
        format!("/api/webhooks/{}", self.id)
    }

    fn from_answer(answer: &Value) -> Hook {
        let id = answer["webhook"]["id"].as_str().unwrap().to_string();
        let url = answer["url"].as_str().unwrap();
        let secret = url.rsplit('/').next().unwrap().to_string();
        assert!(url.ends_with(&format!("/api/webhooks/{id}/{secret}")), "{url}");
        Hook { id, secret }
    }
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

/// Every way of being told that a member has, so that a message that tells
/// nobody is a result and not an accident of settings.
fn give_ada_every_way_of_being_told(server: &Server, ada: &Person) {
    let db = server.database();
    db.execute(
        "INSERT OR REPLACE INTO \"UserPreferences\" (\"UserId\", \"DesktopNotifications\", \"MentionPopups\", \"CallRingtone\",
             \"EmailNotifications\", \"PushNotifications\", \"MentionsOnly\", \"MessageSound\", \"JoinLeaveSound\",
             \"AllowDirectMessages\", \"AllowFriendRequests\", \"ShowPresence\", \"DeveloperMode\", \"ReducedMotion\",
             \"MutedChannelIdsJson\", \"VadSensitivity\")
         VALUES (?1, 1, 1, 1, 1, 1, 0, 1, 1, 1, 1, 1, 0, 0, '[]', 60)",
        [ada.id.to_uppercase()],
    )
    .unwrap();
    db.execute(
        "UPDATE \"Users\" SET \"Email\" = 'ada@example.test', \"NormalizedEmail\" = 'ADA@EXAMPLE.TEST',
                \"ProviderVerifiedEmail\" = 'ADA@EXAMPLE.TEST' WHERE \"Id\" = ?1",
        [ada.id.to_uppercase()],
    )
    .unwrap();
}

async fn world_on(server: Server) -> World {
    let owner = server.found("root").await;
    let ada = server.register("ada").await;
    let general: String = server
        .database()
        .query_row(
            "SELECT \"Id\" FROM \"Channels\" WHERE \"Kind\" = 0 ORDER BY \"Position\" LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    switch(&server, true);
    let sender = server.anonymous();
    World { server, owner, ada, sender, general: general.to_lowercase() }
}

async fn world() -> World {
    world_on(Server::start().await).await
}

impl World {
    /// Makes a webhook for #general, as the owner does.
    async fn hook(&self, name: &str) -> Hook {
        let made = self
            .owner
            .client
            .post_json("/api/admin/webhooks", &json!({ "name": name, "channelId": self.general }))
            .await;
        assert_eq!(made.status, 201, "{}", made.text());
        Hook::from_answer(&made.json::<Value>())
    }

    async fn say(&self, hook: &Hook, content: &str) -> Response {
        self.sender.post_json(&hook.path(), &json!({ "content": content })).await
    }

    async fn send(&self, path: &str, body: &str) -> Response {
        self.sender.send(Request::new(Method::POST, path).body("application/json", body)).await
    }

    /// Every message of #general.
    fn messages(&self) -> i64 {
        self.count("SELECT COUNT(*) FROM \"Messages\" WHERE \"ChannelId\" = ?1", self.general.to_uppercase())
    }

    fn count(&self, sql: &str, parameter: impl rusqlite::ToSql) -> i64 {
        self.server.database().query_row(sql, [parameter], |row| row.get(0)).unwrap()
    }

    fn total(&self, sql: &str) -> i64 {
        self.server.database().query_row(sql, [], |row| row.get(0)).unwrap()
    }

    /// The history of #general as a member reads it.
    async fn history(&self) -> Vec<Value> {
        let response = self.ada.client.get(&format!("/api/channels/{}/messages", self.general)).await;
        assert_eq!(response.status, 200, "{}", response.text());
        response.json::<Value>()["messages"].as_array().unwrap().clone()
    }

    async fn last_message(&self) -> Value {
        self.history().await.pop().expect("a message")
    }

    async fn stop(self) -> bool {
        self.server.stop().await
    }

    fn events_named(&self, name: &str) -> Vec<Value> {
        self.server.events().into_iter().filter(|event| event["name"] == name).collect()
    }
}

fn empty(response: &Response) -> bool {
    response.body.is_empty()
}

// ---- The acceptance rows of the contract

#[tokio::test]
async fn post_to_a_channel_rotate_the_url_retry_the_old_url_exactly_one_message_and_the_retry_answers_404() {
    let w = world().await;
    let hook = w.hook("Releases").await;
    let before = w.messages();

    let first = w.say(&hook, "Version 1.4 deployed").await;
    assert_eq!(first.status, 204, "{}", first.text());
    assert!(empty(&first));
    let rotated = w.owner.client.send(Request::new(Method::POST, &format!("/api/admin/webhooks/{}/rotate", hook.id))).await;
    assert_eq!(rotated.status, 200, "{}", rotated.text());
    let new = Hook::from_answer(&rotated.json::<Value>());
    assert_eq!(new.id, hook.id);
    assert_ne!(new.secret, hook.secret);

    let retry = w.say(&hook, "Version 1.4 deployed").await;

    assert_eq!(retry.status, 404);
    assert!(empty(&retry));
    assert_eq!(w.messages(), before + 1, "exactly one message");
    // The new URL is the one that works now.
    assert_eq!(w.say(&new, "Version 1.5 deployed").await.status, 204);
    assert_eq!(w.messages(), before + 2);
}

#[tokio::test]
async fn post_ada_a_link_and_a_labelled_link_one_labelled_message_nobody_told_no_preview_card() {
    let w = world_on(Server::start_with(&[("Testing__Workers", "link-previews")]).await).await;
    give_ada_every_way_of_being_told(&w.server, &w.ada);
    let hook = w.hook("Alarm").await;
    let text = "@ada https://example.com [x](https://evil.example)";
    // The control: a member's post that names Ada does tell her, and is sent to
    // be unfurled, so that the silence below is a result.
    let spoken = w.owner.client.post_json(&format!("/api/channels/{}/messages", w.general), &json!({ "content": "@ada hello" })).await;
    assert_eq!(spoken.status, 201, "{}", spoken.text());
    assert!(w.total("SELECT COUNT(*) FROM \"UserNotifications\"") > 0, "the control tells Ada");
    assert!(w.total("SELECT COUNT(*) FROM \"NotificationDeliveries\"") > 0, "the control queues mail or push");
    let spoken_id = spoken.json::<Value>()["id"].as_str().unwrap().to_string();
    wait_for_embeds_event(&w, &spoken_id).await;
    w.server.database().execute("DELETE FROM \"UserNotifications\"", []).unwrap();
    w.server.database().execute("DELETE FROM \"NotificationDeliveries\"", []).unwrap();
    let before = w.messages();
    let events_before = w.events_named("MessageEmbedsUpdated").len();

    let answer = w.say(&hook, text).await;

    assert_eq!(answer.status, 204, "{}", answer.text());
    assert_eq!(w.messages(), before + 1, "one message");
    let stored = w.last_message().await;
    assert_eq!(stored["integration"]["kind"], "webhook");
    assert_eq!(stored["content"], text, "the words are kept as they were sent");
    assert_eq!(w.total("SELECT COUNT(*) FROM \"UserNotifications\""), 0, "no inbox entry");
    assert_eq!(w.total("SELECT COUNT(*) FROM \"NotificationDeliveries\""), 0, "no mail and no push queued");
    // Not queued for unfurling: no worker run, no event, and no card.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(w.events_named("MessageEmbedsUpdated").len(), events_before, "no preview was built");
    assert_eq!(w.count("SELECT COUNT(*) FROM \"MessageEmbeds\" WHERE \"MessageId\" = ?1", stored["id"].as_str().unwrap().to_uppercase()), 0);
}

async fn wait_for_embeds_event(w: &World, message: &str) {
    for _ in 0..150 {
        if w.events_named("MessageEmbedsUpdated").iter().any(|event| event["payload"]["messageId"] == message) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("a member's message was not unfurled, so the worker does not run");
}

#[tokio::test]
async fn post_with_username_and_avatar_url_204_and_the_message_shows_the_webhooks_configured_name() {
    let w = world().await;
    let hook = w.hook("Deploys").await;

    let answer = w
        .sender
        .post_json(
            &hook.path(),
            &json!({ "content": "shipped", "username": "Somebody Else", "avatar_url": "https://example.com/a.png" }),
        )
        .await;

    assert_eq!(answer.status, 204, "{}", answer.text());
    assert!(empty(&answer));
    let stored = w.last_message().await;
    assert_eq!(stored["author"]["displayName"], "Deploys");
    assert_eq!(stored["author"]["origin"], "webhook");
    assert_eq!(stored["author"]["avatarUrl"], Value::Null);
    assert_eq!(stored["integration"]["kind"], "webhook");
}

#[tokio::test]
async fn post_with_embeds_400_naming_embeds_and_no_message() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();

    let refused = w.send(&hook.path(), r#"{"embeds":[{"title":"x"}]}"#).await;

    assert_eq!(refused.status, 400, "{}", refused.text());
    assert!(refused.json::<Value>()["errors"]["embeds"][0].as_str().unwrap().contains("embeds"));
    assert_eq!(w.messages(), before);
}

#[tokio::test]
async fn post_with_content_and_embeds_together_400_naming_embeds_and_no_message() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();

    let refused = w.send(&hook.path(), r#"{"content":"shipped","embeds":[{"title":"x"}]}"#).await;

    assert_eq!(refused.status, 400, "{}", refused.text());
    let body = refused.json::<Value>();
    assert!(body["errors"]["embeds"][0].as_str().unwrap().contains("embeds"), "{body}");
    assert!(body["errors"].get("content").is_none(), "{body}");
    assert_eq!(w.messages(), before);
}

#[tokio::test]
async fn post_with_wait_true_200_with_id_channel_id_and_content_and_one_message() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();

    let answer = w.send(&format!("{}?wait=true", hook.path()), r#"{"content":"  shipped  "}"#).await;

    assert_eq!(answer.status, 200, "{}", answer.text());
    assert_eq!(answer.header("content-type"), Some("application/json; charset=utf-8"));
    let body = answer.json::<Value>();
    // Discord's own names, in snake_case, and nothing else.
    let mut keys: Vec<&String> = body.as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(keys, ["channel_id", "content", "id"]);
    assert_eq!(body["channel_id"], w.general.as_str());
    assert_eq!(body["content"], "shipped");
    assert_eq!(w.messages(), before + 1);
    let stored = w.last_message().await;
    assert_eq!(stored["id"], body["id"]);
}

async fn call(client: &Client, hook: &Hook) -> Response {
    client
        .send(
            Request::new(Method::POST, &hook.path())
                .header("Idempotency-Key", "deploy-1.4")
                .json(&json!({ "content": "Version 1.4 deployed" })),
        )
        .await
}

#[tokio::test]
async fn post_twice_with_the_same_idempotency_key_and_content_restarting_the_instance_in_between_one_message_two_204_answers() {
    let folder = TempDir::new();
    let first = Server::start_in(folder.path(), &[]).await;
    let w = world_on(first).await;
    let hook = w.hook("Deploys").await;
    let one = call(&w.sender, &hook).await;
    assert_eq!(one.status, 204, "{}", one.text());
    assert!(w.stop().await);

    let second = Server::start_in(folder.path(), &[]).await;
    let again = call(&second.anonymous(), &hook).await;

    assert_eq!(again.status, 204, "{}", again.text());
    assert!(empty(&again));
    let stored: i64 = second
        .database()
        .query_row("SELECT COUNT(*) FROM \"Messages\" WHERE \"IntegrationKind\" = 1", [], |row| row.get(0))
        .unwrap();
    assert_eq!(stored, 1, "one message");
    // After the restart under wait=true the repeat is answered as the first was.
    let waited = second
        .anonymous()
        .send(
            Request::new(Method::POST, &format!("{}?wait=true", hook.path()))
                .header("Idempotency-Key", "deploy-1.4")
                .json(&json!({ "content": "Version 1.4 deployed" })),
        )
        .await;
    assert_eq!(waited.status, 200, "{}", waited.text());
    let message: String = second
        .database()
        .query_row("SELECT \"Id\" FROM \"Messages\" WHERE \"IntegrationKind\" = 1", [], |row| row.get(0))
        .unwrap();
    assert_eq!(waited.json::<Value>()["id"], message.to_lowercase());
}

#[tokio::test]
async fn exceed_the_per_webhook_rate_429_with_retry_after_and_no_message() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();
    for number in 1..=30 {
        let accepted = w.say(&hook, &format!("post {number}")).await;
        assert_eq!(accepted.status, 204, "{number}: {}", accepted.text());
    }

    let refused = w.say(&hook, "post 31").await;

    assert_eq!(refused.status, 429, "{}", refused.text());
    let wait: u64 = refused.header("retry-after").expect("Retry-After").parse().expect("whole seconds");
    assert!((1..=WINDOW_SECONDS).contains(&wait), "{wait}");
    assert!(refused.json::<Value>()["title"].as_str().unwrap().contains(&wait.to_string()));
    assert_eq!(w.messages(), before + 30, "the refused post stored nothing");
    // The allowance is the webhook's: another one still posts.
    let other = w.hook("Other").await;
    assert_eq!(w.say(&other, "hello").await.status, 204);
}

#[tokio::test]
async fn post_as_a_signed_in_member_to_the_same_route_without_the_secret_404() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();

    // Ada and the owner each have a session cookie; the cookie is no secret.
    for who in [&w.ada, &w.owner] {
        for path in [hook.bare(), format!("{}/wrong", hook.bare())] {
            let answer = who.client.post_json(&path, &json!({ "content": "let me in" })).await;
            assert_eq!(answer.status, 404, "{path}: {}", answer.text());
            assert!(empty(&answer), "{path}");
        }
    }

    assert_eq!(w.messages(), before);
}

#[tokio::test]
async fn read_the_request_log_after_a_post_the_secret_segment_is_masked() {
    const TYPED: &str = "typed-in-place-of-the-secret";
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let content = "a sentence nobody may find in a log";

    assert_eq!(w.say(&hook, content).await.status, 204);
    assert_eq!(w.sender.post_json(&format!("{}/{TYPED}", hook.bare()), &json!({ "content": content })).await.status, 404);

    let wanted = format!("POST /api/webhooks/{}/*** 204 in ", hook.id);
    let mut lines = Vec::new();
    for _ in 0..100 {
        lines = w.server.log();
        if lines.iter().any(|line| line.contains(&wanted)) && lines.iter().any(|line| line.contains("404 in ")) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(lines.iter().any(|line| line.contains(&wanted)), "{lines:#?}");
    assert!(lines.iter().any(|line| line.contains(&format!("POST /api/webhooks/{}/*** 404 in ", hook.id))));
    let log = lines.join("\n");
    assert!(!log.contains(&hook.secret), "the secret is in the log");
    assert!(!log.contains(TYPED), "what was typed in the secret's place is in the log");
    assert!(!log.contains(content), "the content is in the log");
    // The panel's own buffer of the log and the audit hold neither.
    let audit: String = w
        .server
        .database()
        .query_row("SELECT COALESCE(group_concat(\"Summary\" || \"ChangesJson\"), '') FROM \"ServerAuditEntries\"", [], |row| row.get(0))
        .unwrap();
    assert!(!audit.contains(&hook.secret) && !audit.contains(content));
}

#[tokio::test]
async fn delete_the_webhook_after_it_posted_the_message_stays_and_no_mention_names_its_author_row() {
    let w = world().await;
    give_ada_every_way_of_being_told(&w.server, &w.ada);
    let hook = w.hook("Deploys").await;
    assert_eq!(w.say(&hook, "Version 1.4 deployed").await.status, 204);
    let author: String = w
        .server
        .database()
        .query_row("SELECT \"AuthorId\" FROM \"Webhooks\" WHERE \"Id\" = ?1", [hook.id.to_uppercase()], |row| row.get(0))
        .unwrap();

    let deleted = w.owner.client.send(Request::new(Method::DELETE, &format!("/api/admin/webhooks/{}", hook.id))).await;

    assert_eq!(deleted.status, 204, "{}", deleted.text());
    assert_eq!(w.say(&hook, "after").await.status, 404);
    let stored = w.last_message().await;
    assert_eq!(stored["content"], "Version 1.4 deployed");
    assert_eq!(stored["author"]["displayName"], "Deploys");
    assert_eq!(stored["author"]["id"], author.to_lowercase());
    assert_eq!(stored["integration"]["kind"], "webhook");
    assert_eq!(w.total("SELECT COUNT(*) FROM \"Webhooks\""), 0);
    // The row stays for the message, and no way of typing a mention reaches it.
    assert_eq!(w.count("SELECT COUNT(*) FROM \"Users\" WHERE \"Id\" = ?1 AND \"Origin\" = 'webhook'", author.clone()), 1);
    let typed = format!("@webhook:{} @webhook @Deploys @{}", hook.id, author.to_lowercase());
    let said = w.owner.client.post_json(&format!("/api/channels/{}/messages", w.general), &json!({ "content": typed })).await;
    assert_eq!(said.status, 201, "{}", said.text());
    assert_eq!(w.count("SELECT COUNT(*) FROM \"UserNotifications\" WHERE \"UserId\" = ?1", author.clone()), 0);
    assert_eq!(w.total("SELECT COUNT(*) FROM \"UserNotifications\""), 0, "nobody was mentioned");
    assert_eq!(w.total("SELECT COUNT(*) FROM \"NotificationDeliveries\""), 0);
}

#[tokio::test]
async fn post_everyone_and_wszyscy_one_message_both_words_plain_and_nobody_told() {
    let w = world().await;
    give_ada_every_way_of_being_told(&w.server, &w.ada);
    let hook = w.hook("Alarm").await;
    // The control: the owner, who holds the right, does call on everybody.
    let said = w.owner.client.post_json(&format!("/api/channels/{}/messages", w.general), &json!({ "content": "@everyone @wszyscy" })).await;
    assert_eq!(said.status, 201, "{}", said.text());
    assert_eq!(said.json::<Value>()["mentionsEveryone"], true);
    assert!(w.total("SELECT COUNT(*) FROM \"UserNotifications\"") > 0, "the control gives Ada an inbox entry");
    w.server.database().execute("DELETE FROM \"UserNotifications\"", []).unwrap();
    w.server.database().execute("DELETE FROM \"NotificationDeliveries\"", []).unwrap();
    let before = w.messages();

    let answer = w.say(&hook, "@everyone @wszyscy @here @obecni").await;

    assert_eq!(answer.status, 204, "{}", answer.text());
    assert_eq!(w.messages(), before + 1, "one message");
    let stored = w.last_message().await;
    assert_eq!(stored["content"], "@everyone @wszyscy @here @obecni");
    assert_eq!(stored["mentionsEveryone"], false);
    assert_eq!(stored["mentionsHere"], false);
    assert_eq!(stored["integration"]["kind"], "webhook");
    assert_eq!(w.total("SELECT COUNT(*) FROM \"UserNotifications\""), 0, "nobody has an inbox entry");
    assert_eq!(w.total("SELECT COUNT(*) FROM \"NotificationDeliveries\""), 0, "no mail and no push");
}

#[tokio::test]
async fn post_nothing_but_a_giphy_page_link_stored_as_text_with_no_embed_and_no_preview_queued() {
    let w = world_on(Server::start_with(&[("Testing__Workers", "link-previews")]).await).await;
    let hook = w.hook("Deploys").await;
    // The control: a member's message is unfurled, which says the worker runs.
    let said = w.owner.client.post_json(&format!("/api/channels/{}/messages", w.general), &json!({ "content": "hello" })).await;
    wait_for_embeds_event(&w, said.json::<Value>()["id"].as_str().unwrap()).await;
    let events_before = w.events_named("MessageEmbedsUpdated").len();
    let link = "https://giphy.com/gifs/cat-funny-3o7TKSjRrfIPjeiVyM";

    let answer = w.say(&hook, link).await;

    assert_eq!(answer.status, 204, "{}", answer.text());
    let stored = w.last_message().await;
    assert_eq!(stored["content"], link);
    assert_eq!(stored["embeds"], json!([]));
    assert_eq!(stored["integration"]["kind"], "webhook");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(w.events_named("MessageEmbedsUpdated").len(), events_before, "nothing was queued for it");
    assert_eq!(w.total("SELECT COUNT(*) FROM \"MessageEmbeds\""), 0);
}

// ---- The Discord table, row by row

#[tokio::test]
async fn the_fields_discord_senders_add_are_accepted_and_ignored_whatever_their_value() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();
    let bodies = [
        r#"{"content":"a","username":"x"}"#,
        r#"{"content":"b","avatar_url":"not even a URL"}"#,
        r#"{"content":"c","tts":true}"#,
        r#"{"content":"d","allowed_mentions":{"parse":["everyone"]}}"#,
        r#"{"content":"e","flags":4096}"#,
        r#"{"content":"f","username":null,"avatar_url":null,"tts":"yes","allowed_mentions":[],"flags":{"x":1}}"#,
    ];
    for body in bodies {
        let answer = w.send(&hook.path(), body).await;
        assert_eq!(answer.status, 204, "{body}: {}", answer.text());
    }
    assert_eq!(w.messages(), before + bodies.len() as i64);
    // The parameters: accepted and ignored.
    let query = w.send(&format!("{}?thread_id=123&with_components=true&wait=false&other=1", hook.path()), r#"{"content":"g"}"#).await;
    assert_eq!(query.status, 204, "{}", query.text());
    assert!(empty(&query));
    assert_eq!(w.messages(), before + bodies.len() as i64 + 1);
    // An ignored field never changes who the message is from.
    assert_eq!(w.last_message().await["author"]["displayName"], "Deploys");
}

#[tokio::test]
async fn every_field_that_would_show_something_is_refused_by_name_also_beside_content_and_nothing_is_stored() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();
    for field in ["embeds", "components", "poll", "attachments", "thread_name", "applied_tags"] {
        for body in [format!(r#"{{"{field}":[]}}"#), format!(r#"{{"content":"hi","{field}":"x"}}"#)] {
            let refused = w.send(&hook.path(), &body).await;
            assert_eq!(refused.status, 400, "{body}: {}", refused.text());
            let problem = refused.json::<Value>();
            let named = problem["errors"][field][0].as_str().unwrap_or_else(|| panic!("{field} is not named: {problem}"));
            assert!(named.contains(field), "{named}");
        }
    }
    assert_eq!(w.messages(), before);
}

#[tokio::test]
async fn a_form_a_payload_json_and_files_are_415_and_an_unknown_or_repeated_field_is_400() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();
    let form = "--b\r\nContent-Disposition: form-data; name=\"content\"\r\n\r\nhi\r\n--b--\r\n";
    for (kind, body) in [
        ("multipart/form-data; boundary=b", form),
        ("multipart/form-data; boundary=b", "--b\r\nContent-Disposition: form-data; name=\"payload_json\"\r\n\r\n{}\r\n--b--\r\n"),
        ("application/x-www-form-urlencoded", "content=hi"),
        ("text/plain", r#"{"content":"hi"}"#),
        ("application/xml", "<content>hi</content>"),
    ] {
        let refused = w.sender.send(Request::new(Method::POST, &hook.path()).body(kind, body)).await;
        assert_eq!(refused.status, 415, "{kind}: {}", refused.text());
    }
    // A body with no type at all.
    let untyped = w.sender.send(Request::new(Method::POST, &hook.path()).untyped_body(r#"{"content":"hi"}"#)).await;
    assert_eq!(untyped.status, 415);
    // A member that only a form has.
    assert_eq!(w.send(&hook.path(), r#"{"content":"hi","payload_json":"{}"}"#).await.status, 415);

    for (body, field) in [
        (r#"{"content":"hi","colour":1}"#, "colour"),
        (r#"{"content":"a","content":"b"}"#, "content"),
        (r#"{"content":"a","username":"x","username":"y"}"#, "username"),
    ] {
        let refused = w.send(&hook.path(), body).await;
        assert_eq!(refused.status, 400, "{body}: {}", refused.text());
        assert!(refused.json::<Value>()["errors"][field][0].is_string(), "{body}: {}", refused.text());
    }
    for body in ["", "null", "[]", r#"{"content":"hi"} x"#, r#"{"content":"hi""#] {
        assert_eq!(w.send(&hook.path(), body).await.status, 400, "{body:?}");
    }
    assert_eq!(w.messages(), before);
    // The types of JSON that are allowed.
    for kind in ["application/json", "application/json; charset=utf-8", "application/vnd.example+json"] {
        let accepted = w.sender.send(Request::new(Method::POST, &hook.path()).body(kind, r#"{"content":"hi"}"#)).await;
        assert_eq!(accepted.status, 204, "{kind}: {}", accepted.text());
    }
}

#[tokio::test]
async fn the_slack_and_github_suffixes_are_not_routed() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();
    for suffix in ["slack", "github"] {
        for path in [format!("{}/{suffix}", hook.path()), format!("{}/{suffix}", hook.bare())] {
            let answer = w.send(&path, r#"{"content":"hi"}"#).await;
            assert_eq!(answer.status, 404, "{path}");
        }
    }
    assert_eq!(w.messages(), before);
}

#[tokio::test]
async fn the_secret_may_come_in_a_bearer_header_on_the_route_without_it() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();
    let with = |value: String, path: String| {
        w.sender.send(Request::new(Method::POST, &path).header("Authorization", &value).json(&json!({ "content": "hi" })))
    };

    let accepted = with(format!("Bearer {}", hook.secret), hook.bare()).await;
    assert_eq!(accepted.status, 204, "{}", accepted.text());
    assert!(empty(&accepted));
    assert_eq!(with(format!("bearer {}", hook.secret), hook.bare()).await.status, 204);
    assert_eq!(w.messages(), before + 2);

    for (value, path) in [
        ("Bearer wrong".to_string(), hook.bare()),
        (format!("Basic {}", hook.secret), hook.bare()),
        (hook.secret.clone(), hook.bare()),
        ("Bearer ".to_string(), hook.bare()),
        // The URL's own secret decides on the route that has one.
        (format!("Bearer {}", hook.secret), format!("{}/wrong", hook.bare())),
    ] {
        let refused = with(value.clone(), path.clone()).await;
        assert_eq!(refused.status, 404, "{value} {path}");
    }
    assert_eq!(w.messages(), before + 2);
}

#[tokio::test]
async fn the_content_boundary_is_2000_utf16_units_after_trimming_and_a_blank_one_is_refused() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();
    async fn at(w: &World, hook: &Hook, text: String) -> Response {
        w.say(hook, &text).await
    }

    // A character outside the BMP is two units: 1,998 and one of them make 2,000.
    assert_eq!(at(&w, &hook, format!("{}😀", "a".repeat(1998))).await.status, 204);
    assert_eq!(at(&w, &hook, "a".repeat(2000)).await.status, 204);
    assert_eq!(at(&w, &hook, format!("  \n{}\t ", "a".repeat(2000))).await.status, 204, "white space does not count");
    assert_eq!(w.messages(), before + 3);
    assert_eq!(w.last_message().await["content"], "a".repeat(2000), "stored trimmed");
    for (text, name) in [
        (format!("{}😀", "a".repeat(1999)), "2,001 units"),
        ("a".repeat(2001), "2,001 characters"),
        ("😀".repeat(1001), "1,001 characters of two units"),
        (String::new(), "empty"),
        ("   ".to_string(), "blank"),
        ("\t\n\u{a0}\u{3000}".to_string(), "Unicode white space"),
    ] {
        let refused = at(&w, &hook, text).await;
        assert_eq!(refused.status, 400, "{name}: {}", refused.text());
        let problem = refused.json::<Value>();
        assert!(problem["errors"]["content"][0].as_str().unwrap().contains("2000"), "{name}: {problem}");
    }
    for body in [r#"{}"#, r#"{"content":null}"#, r#"{"content":5}"#, r#"{"content":["a"]}"#] {
        let refused = w.send(&hook.path(), body).await;
        assert_eq!(refused.status, 400, "{body}");
        assert!(refused.json::<Value>()["errors"]["content"][0].is_string(), "{body}");
    }
    assert_eq!(w.messages(), before + 3);
}

#[tokio::test]
async fn a_body_over_16_kib_is_413_and_one_at_the_limit_is_read() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();
    // An ignored member makes up the length, so that only the size is in question.
    let of_size = |size: usize| {
        let frame = r#"{"content":"hi","username":""}"#;
        format!(r#"{{"content":"hi","username":"{}"}}"#, "x".repeat(size - frame.len()))
    };
    let at_limit = of_size(16 * 1024);
    assert_eq!(at_limit.len(), 16 * 1024);

    let accepted = w.send(&hook.path(), &at_limit).await;
    let over = w.send(&hook.path(), &of_size(16 * 1024 + 1)).await;
    let far_over = w.send(&hook.path(), &of_size(1024 * 1024)).await;

    assert_eq!(accepted.status, 204, "{}", accepted.text());
    assert_eq!(over.status, 413);
    assert_eq!(far_over.status, 413);
    // A body that does not say how long it is, and outgrows the limit, is 413 too.
    let streamed = w.sender.post_zeros(&hook.path(), None, 16 * 1024 + 1).await;
    assert_eq!(streamed.status, 413, "{}", streamed.text());
    assert_eq!(w.messages(), before + 1);
}

#[tokio::test]
async fn thirty_one_failed_lookups_from_one_address_are_429_with_retry_after_and_a_correct_post_is_refused_too() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();
    for number in 1..=30 {
        let wrong = w.send(&format!("{}/wrong-{number}", hook.bare()), r#"{"content":"hi"}"#).await;
        assert_eq!(wrong.status, 404, "{number}");
        assert!(wrong.header("retry-after").is_none());
    }

    let limited = w.send(&format!("{}/wrong-31", hook.bare()), r#"{"content":"hi"}"#).await;

    assert_eq!(limited.status, 429, "{}", limited.text());
    let wait: u64 = limited.header("retry-after").expect("Retry-After").parse().expect("whole seconds");
    assert!((1..=WINDOW_SECONDS).contains(&wait), "{wait}");
    // The address is refused whatever it sends: a correct post, the header
    // form, an id that is not one and an id nobody has all get this one answer,
    // and none says anything about which ids exist.
    for path in [hook.path(), format!("/api/webhooks/{}/{}", Id::random(), hook.secret), "/api/webhooks/nope/x".to_string()] {
        let refused = w.send(&path, r#"{"content":"hi"}"#).await;
        assert_eq!(refused.status, 429, "{path}");
        assert_eq!(refused.json::<Value>()["title"], limited.json::<Value>()["title"]);
        assert!(refused.header("retry-after").is_some());
    }
    let by_header = w.sender.send(Request::new(Method::POST, &hook.bare()).header("Authorization", &format!("Bearer {}", hook.secret)).json(&json!({ "content": "hi" }))).await;
    assert_eq!(by_header.status, 429);
    assert_eq!(w.messages(), before, "nothing was stored");
    // Only the address that failed is limited: signed-in routes are not touched.
    assert_eq!(w.ada.client.get(&format!("/api/channels/{}/messages", w.general)).await.status, 200);
}

#[tokio::test]
async fn a_wrong_secret_cannot_use_up_a_webhooks_allowance() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();
    // Twenty-nine failures of the address, which is under its own limit.
    for number in 1..=29 {
        assert_eq!(w.send(&format!("{}/wrong-{number}", hook.bare()), r#"{"content":"hi"}"#).await.status, 404);
    }

    for number in 1..=30 {
        let accepted = w.say(&hook, &format!("post {number}")).await;
        assert_eq!(accepted.status, 204, "{number}: {}", accepted.text());
    }

    assert_eq!(w.messages(), before + 30, "all thirty of the holder's posts were accepted");
    assert_eq!(w.say(&hook, "post 31").await.status, 429);
}

#[tokio::test]
async fn every_lookup_that_fails_gives_the_same_status_and_body() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let rotated = w.hook("Rotated").await;
    let removed = w.hook("Removed").await;
    let in_a_deleted_channel = {
        // A webhook whose channel goes: made on a channel of the instance's server.
        let channel = Id::random();
        let server: String = w.server.database().query_row("SELECT \"Id\" FROM \"Servers\" ORDER BY \"CreatedAt\", \"Id\" LIMIT 1", [], |row| row.get(0)).unwrap();
        w.server
            .database()
            .execute(
                "INSERT INTO \"Channels\" (\"Id\", \"ServerId\", \"Name\", \"Kind\", \"Position\", \"Topic\", \"SlowModeSeconds\", \"HideAfterInactivityHours\", \"UserLimit\", \"SectionId\")
                 VALUES (?1, ?2, 'doomed', 0, 40, '', 0, 0, 0, NULL)",
                params![channel, server],
            )
            .unwrap();
        let made = w
            .owner
            .client
            .post_json("/api/admin/webhooks", &json!({ "name": "Doomed", "channelId": channel }))
            .await;
        assert_eq!(made.status, 201, "{}", made.text());
        Hook::from_answer(&made.json::<Value>())
    };
    assert_eq!(w.owner.client.send(Request::new(Method::POST, &format!("/api/admin/webhooks/{}/rotate", rotated.id))).await.status, 200);
    assert_eq!(w.owner.client.send(Request::new(Method::DELETE, &format!("/api/admin/webhooks/{}", removed.id))).await.status, 204);
    w.server.database().execute("DELETE FROM \"Channels\" WHERE \"Name\" = 'doomed'", []).unwrap();
    let json_body = json!({ "content": "hi" });
    let post = |path: String, headers: Vec<(&'static str, String)>| {
        let mut request = Request::new(Method::POST, &path).json(&json_body);
        for (name, value) in headers {
            request = request.header(name, &value);
        }
        w.sender.send(request)
    };
    let bearer = |secret: &str| vec![("Authorization", format!("Bearer {secret}"))];
    let before = w.messages();

    let mut answers: Vec<(&str, Response)> = Vec::new();
    answers.push(("not an id", post("/api/webhooks/not-an-id/secret".into(), vec![]).await));
    answers.push(("an id that is too short", post(format!("/api/webhooks/{}/{}", &hook.id[..35], hook.secret), vec![]).await));
    answers.push(("an unknown id", post(format!("/api/webhooks/{}/{}", Id::random(), hook.secret), vec![]).await));
    answers.push(("a wrong secret", post(format!("/api/webhooks/{}/{}", hook.id, "x".repeat(43)), vec![]).await));
    answers.push(("a secret that is too long", post(format!("/api/webhooks/{}/{}", hook.id, "x".repeat(3000)), vec![]).await));
    answers.push(("the secret of another webhook", post(format!("/api/webhooks/{}/{}", hook.id, rotated.secret), vec![]).await));
    answers.push(("a rotated webhook", post(rotated.path(), vec![]).await));
    answers.push(("a deleted webhook", post(removed.path(), vec![]).await));
    answers.push(("a deleted channel", post(in_a_deleted_channel.path(), vec![]).await));
    answers.push(("no secret at all", post(hook.bare(), vec![]).await));
    answers.push(("a wrong bearer", post(hook.bare(), bearer("wrong")).await));
    answers.push(("an empty bearer", post(hook.bare(), bearer("")).await));
    answers.push(("a session cookie and no secret", w.ada.client.post_json(&hook.bare(), &json_body).await));
    switch(&w.server, false);
    answers.push(("the switch off", post(hook.path(), vec![]).await));
    answers.push(("the switch off, by header", post(hook.bare(), bearer(&hook.secret)).await));

    let (_, reference) = &answers[0];
    for (what, answer) in &answers {
        assert_eq!(answer.status, 404, "{what}: {}", answer.text());
        assert_eq!(answer.body, reference.body, "{what}");
        assert!(empty(answer), "{what}");
        assert_eq!(answer.header("content-type"), reference.header("content-type"), "{what}");
        assert_eq!(answer.header("content-length"), reference.header("content-length"), "{what}");
    }
    assert_eq!(w.messages(), before);
    // The switch was the only thing wrong with that one.
    switch(&w.server, true);
    assert_eq!(w.say(&hook, "back").await.status, 204);
}

#[tokio::test]
async fn webhooks_switched_off_answer_404_and_store_nothing_until_they_are_on_again() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();
    assert_eq!(w.say(&hook, "on").await.status, 204);

    switch(&w.server, false);
    let off = w.send(&format!("{}?wait=true", hook.path()), r#"{"content":"off"}"#).await;

    assert_eq!(off.status, 404);
    assert!(empty(&off));
    assert_eq!(w.messages(), before + 1);
    assert_eq!(w.total("SELECT COUNT(*) FROM \"Webhooks\""), 1, "the record is kept");
    // A column that is NULL is off as well.
    w.server.database().execute("UPDATE \"OperationsSettings\" SET \"IncomingWebhooksEnabled\" = NULL", []).unwrap();
    assert_eq!(w.say(&hook, "null").await.status, 404);
    switch(&w.server, true);
    assert_eq!(w.say(&hook, "on again").await.status, 204);
    assert_eq!(w.messages(), before + 2);
}

/// Turns the switch through the Cockpit route, as the instance owner does.
async fn cockpit_switch(w: &World, on: bool) -> Response {
    w.owner
        .client
        .send(Request::new(Method::PUT, "/api/cockpit/settings").json(&json!({
            "instanceName": "Orbit", "timeZone": "UTC", "mailingEnabled": false, "mailFromAddress": "",
            "inviteMailEnabled": false, "recoveryMailEnabled": false, "alertMailEnabled": false,
            "backupRetentionDays": 14, "logRetentionDays": 30, "orphanObjectRetentionDays": 1,
            "automaticCleanupEnabled": true, "incomingWebhooksEnabled": on
        })))
        .await
}

#[tokio::test]
async fn delete_the_channel_or_disable_webhooks_in_cockpit_then_post_404_and_nothing_stored_until_enabled_again() {
    let w = world().await;
    let survivor = w.hook("Survivor").await;
    let doomed = {
        let channel = Id::random();
        let server: String = w.server.database().query_row("SELECT \"Id\" FROM \"Servers\" ORDER BY \"CreatedAt\", \"Id\" LIMIT 1", [], |row| row.get(0)).unwrap();
        w.server
            .database()
            .execute(
                "INSERT INTO \"Channels\" (\"Id\", \"ServerId\", \"Name\", \"Kind\", \"Position\", \"Topic\", \"SlowModeSeconds\", \"HideAfterInactivityHours\", \"UserLimit\", \"SectionId\")
                 VALUES (?1, ?2, 'doomed', 0, 40, '', 0, 0, 0, NULL)",
                params![channel, server],
            )
            .unwrap();
        let made = w.owner.client.post_json("/api/admin/webhooks", &json!({ "name": "Doomed", "channelId": channel })).await;
        assert_eq!(made.status, 201, "{}", made.text());
        (Hook::from_answer(&made.json::<Value>()), channel)
    };
    let (doomed, channel) = doomed;
    assert_eq!(w.say(&doomed, "while it lives").await.status, 204);
    let before = w.messages();

    // The channel goes, and its webhook with it.
    let deleted = w.owner.client.send(Request::new(Method::DELETE, &format!("/api/admin/channels/{channel}"))).await;
    assert_eq!(deleted.status, 204, "{}", deleted.text());
    let gone = w.say(&doomed, "after").await;
    assert_eq!(gone.status, 404);
    assert!(empty(&gone));

    // Webhooks off in Cockpit: the webhook that is left answers the same.
    let off = cockpit_switch(&w, false).await;
    assert_eq!(off.status, 200, "{}", off.text());
    let refused = w.send(&format!("{}?wait=true", survivor.path()), r#"{"content":"off"}"#).await;
    assert_eq!(refused.status, 404);
    assert!(empty(&refused));
    assert_eq!(w.messages(), before);
    assert_eq!(w.total("SELECT COUNT(*) FROM \"Webhooks\""), 1, "the survivor is kept");

    // On again in Cockpit: it works.
    let on = cockpit_switch(&w, true).await;
    assert_eq!(on.status, 200, "{}", on.text());
    assert_eq!(w.say(&survivor, "back").await.status, 204);
    assert_eq!(w.messages(), before + 1);
}

// ---- Idempotency

async fn keyed(w: &World, hook: &Hook, key: &str, content: &str, wait: bool) -> Response {
    let path = if wait { format!("{}?wait=true", hook.path()) } else { hook.path() };
    w.sender.send(Request::new(Method::POST, &path).header("Idempotency-Key", key).json(&json!({ "content": content }))).await
}

#[tokio::test]
async fn the_same_idempotency_key_with_other_content_answers_409_and_stores_nothing() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();
    assert_eq!(keyed(&w, &hook, "k-1", "one", false).await.status, 204);

    let other = keyed(&w, &hook, "k-1", "two", false).await;

    assert_eq!(other.status, 409, "{}", other.text());
    let problem = other.json::<Value>();
    assert_eq!(problem["code"], "idempotency-key-reused");
    assert_eq!(w.messages(), before + 1);
    // The same content, whatever white space it came in, is the same content.
    assert_eq!(keyed(&w, &hook, "k-1", "  one ", false).await.status, 204);
    assert_eq!(w.messages(), before + 1);
    // A key is the webhook's own: another webhook, or another key, posts.
    let second = w.hook("Other").await;
    assert_eq!(keyed(&w, &second, "k-1", "two", false).await.status, 204);
    assert_eq!(keyed(&w, &hook, "K-1", "two", false).await.status, 204, "keys are case sensitive");
    assert_eq!(w.messages(), before + 3);
}

#[tokio::test]
async fn a_repeat_under_wait_true_answers_with_the_first_message_also_after_it_was_deleted() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();
    let first = keyed(&w, &hook, "k-2", "shipped", true).await;
    assert_eq!(first.status, 200, "{}", first.text());
    let first = first.json::<Value>();

    let again = keyed(&w, &hook, "k-2", "shipped", true).await;
    assert_eq!(again.status, 200, "{}", again.text());
    assert_eq!(again.json::<Value>(), first);
    assert_eq!(w.messages(), before + 1);

    // The first message is deleted by a moderator; the key still answers.
    let deleted = w.owner.client.send(Request::new(Method::DELETE, &format!("/api/messages/{}", first["id"].as_str().unwrap()))).await;
    assert_eq!(deleted.status, 204, "{}", deleted.text());
    let after = w.messages();
    let once_more = keyed(&w, &hook, "k-2", "shipped", true).await;
    assert_eq!(once_more.status, 200, "{}", once_more.text());
    assert_eq!(once_more.json::<Value>(), first);
    assert_eq!(keyed(&w, &hook, "k-2", "shipped", false).await.status, 204);
    assert_eq!(w.messages(), after, "nothing was stored for the repeats");
}

#[tokio::test]
async fn a_key_is_good_for_five_minutes_and_not_after() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();
    assert_eq!(keyed(&w, &hook, "k-3", "shipped", false).await.status, 204);
    let written = |ago: u64| {
        w.server
            .database()
            .execute(
                "UPDATE \"WebhookIdempotencyKeys\" SET \"CreatedAt\" = ?1",
                params![Timestamp::now().minus(Duration::from_secs(ago))],
            )
            .unwrap();
    };

    written(290);
    assert_eq!(keyed(&w, &hook, "k-3", "shipped", false).await.status, 204);
    assert_eq!(w.messages(), before + 1, "inside the five minutes it is a repeat");
    written(310);
    assert_eq!(keyed(&w, &hook, "k-3", "shipped", false).await.status, 204);
    assert_eq!(w.messages(), before + 2, "past them it is a new post");
    // The key now answers for the new one, and other content is no longer a conflict past the time.
    written(310);
    assert_eq!(keyed(&w, &hook, "k-3", "different", false).await.status, 204);
    assert_eq!(w.messages(), before + 3);
}

#[tokio::test]
async fn a_malformed_idempotency_key_answers_400_and_stores_nothing() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();

    for key in ["".to_string(), "two words".to_string(), "k".repeat(65), "tab\there".to_string()] {
        let refused = keyed(&w, &hook, &key, "shipped", false).await;
        assert_eq!(refused.status, 400, "{key:?}: {}", refused.text());
        assert!(refused.json::<Value>()["errors"]["Idempotency-Key"][0].is_string(), "{key:?}");
    }
    // The same header twice is not a key.
    let twice = w
        .sender
        .send(Request::new(Method::POST, &hook.path()).header("Idempotency-Key", "a").header("Idempotency-Key", "a").json(&json!({ "content": "x" })))
        .await;
    assert_eq!(twice.status, 400);
    assert_eq!(w.messages(), before);
    // The longest and the widest that are allowed.
    assert_eq!(keyed(&w, &hook, &"k".repeat(64), "one", false).await.status, 204);
    assert_eq!(keyed(&w, &hook, "~!@#$%^&*()_+-=[]{};:'\",.<>/?|`", "two", false).await.status, 204);
    assert_eq!(w.messages(), before + 2);
}

#[tokio::test]
async fn the_housekeeping_purges_the_keys_whose_five_minutes_are_over() {
    let folder = TempDir::new();
    let first = Server::start_in(folder.path(), &[]).await;
    let w = world_on(first).await;
    let hook = w.hook("Deploys").await;
    assert_eq!(keyed(&w, &hook, "old", "one", false).await.status, 204);
    assert_eq!(keyed(&w, &hook, "fresh", "two", false).await.status, 204);
    w.server
        .database()
        .execute(
            "UPDATE \"WebhookIdempotencyKeys\" SET \"CreatedAt\" = ?1 WHERE \"Key\" = 'old'",
            params![Timestamp::now().minus(Duration::from_secs(6 * 60))],
        )
        .unwrap();
    assert!(w.stop().await);

    // The housekeeping runs at the start of the instance once the worker is named.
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
        .prepare("SELECT \"Key\" FROM \"WebhookIdempotencyKeys\"")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    kept.sort();
    assert_eq!(kept, ["fresh"]);
}

// ---- What a plain sender is spared

#[tokio::test]
async fn a_plain_curl_post_is_left_alone_by_the_client_gate_and_the_cross_site_check_and_there_is_no_preflight() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();

    // What a bare `curl -H 'Content-Type: application/json' -d ...` sends: no
    // client header, no cookie. Here even the headers a hostile page would
    // add are present, and none of it matters without a cookie.
    let curl = w
        .sender
        .send(
            Request::new(Method::POST, &hook.path())
                .header("User-Agent", "curl/8.5.0")
                .header("Accept", "*/*")
                .json(&json!({ "content": "from curl" })),
        )
        .await;
    assert_eq!(curl.status, 204, "{}", curl.text());
    let framed = w
        .sender
        .send(
            Request::new(Method::POST, &hook.path())
                .header("Origin", "null")
                .header("Sec-Fetch-Site", "cross-site")
                .json(&json!({ "content": "from elsewhere" })),
        )
        .await;
    assert_eq!(framed.status, 204, "{}", framed.text());
    assert_eq!(w.messages(), before + 2);

    // No client header is asked for, and a version that is too old is not a reason either.
    let old = w
        .sender
        .send(
            Request::new(Method::POST, &hook.path())
                .header("X-Stellarr-Client", "desktop")
                .header("X-Stellarr-Client-Version", "0.0.1")
                .json(&json!({ "content": "old client" })),
        )
        .await;
    assert_eq!(old.status, 204, "{}", old.text());

    // A preflight is answered by nothing that allows a page to call the route.
    for path in [hook.path(), hook.bare()] {
        let preflight = w
            .sender
            .send(
                Request::new(Method::OPTIONS, &path)
                    .header("Origin", "http://localhost:3000")
                    .header("Access-Control-Request-Method", "POST")
                    .header("Access-Control-Request-Headers", "content-type"),
            )
            .await;
        assert_eq!(preflight.status, 405, "{path}");
        assert!(preflight.header("access-control-allow-origin").is_none(), "{path}");
        assert!(preflight.header("access-control-allow-methods").is_none(), "{path}");
    }
    // A read is not a post.
    assert_eq!(w.sender.get(&hook.path()).await.status, 405);
}

#[tokio::test]
async fn a_query_that_wait_cannot_read_is_a_bad_request_naming_it() {
    let w = world().await;
    let hook = w.hook("Deploys").await;
    let before = w.messages();

    let refused = w.send(&format!("{}?wait=maybe", hook.path()), r#"{"content":"hi"}"#).await;
    let twice = w.send(&format!("{}?wait=true&wait=false", hook.path()), r#"{"content":"hi"}"#).await;

    assert_eq!(refused.status, 400, "{}", refused.text());
    assert!(refused.json::<Value>()["errors"]["wait"][0].is_string());
    assert_eq!(twice.status, 400);
    assert_eq!(w.messages(), before);
}
