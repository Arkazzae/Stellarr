//! A member's private conversation with a bot (`sdk/BOT-CONTRACT.md`, section 5,
//! *In private*): who may open one, that every message there calls the bot, one
//! call at a time, that the bot reads this conversation and nothing else, and
//! what is left when the bot is not available any more.
//!
//! The instance, its people and the bots are those of `bots_conversations`.

use std::time::Duration;

use http::Method;
use rusqlite::params;
use serde_json::{Value, json};
use stellarr_api::values::{Id, Timestamp};

use crate::bots_conversations::{
    DISK, MANY, OPERATOR_URL, QUIET, Scene, TALKS, Talker, call, calls, code_of, decline, id, interaction, keys,
    manifest, message_of, reply, texts, told,
};
use crate::support::{BotClient, HubClient, Person, Response};
use crate::uploads::{Form, PNG};

/// A bot that answers those who write to it in private, and does nothing else.
const PRIVATE: &[&str] = &["direct.respond"];

impl Scene {
    /// A bot of this name, installed without a channel.
    async fn private(&self, slug: &str) -> Talker {
        self.talker_in(slug, PRIVATE, &[]).await
    }

    async fn try_open(&self, who: &Person, author: &str) -> Response {
        who.client.post_json("/api/social/conversations", &json!({ "userId": author })).await
    }

    async fn open(&self, who: &Person, author: &str) -> String {
        let opened = self.try_open(who, author).await;
        assert_eq!(opened.status, 200, "{}", opened.text());
        opened.json::<Value>()["id"].as_str().unwrap().to_string()
    }

    async fn try_write(&self, who: &Person, conversation: &str, body: Value) -> Response {
        who.client.post_json(&format!("/api/social/conversations/{conversation}/messages"), &body).await
    }

    /// Writes in the conversation, and answers the message's id.
    async fn write(&self, who: &Person, conversation: &str, body: Value) -> String {
        let written = self.try_write(who, conversation, body).await;
        assert_eq!(written.status, 201, "{}", written.text());
        written.json::<Value>()["id"].as_str().unwrap().to_string()
    }

    async fn tell(&self, who: &Person, conversation: &str, text: &str) -> String {
        self.write(who, conversation, json!({ "content": text })).await
    }

    /// The messages of the conversation, the oldest first.
    async fn written(&self, who: &Person, conversation: &str) -> Vec<Value> {
        let history = who.client.get(&format!("/api/social/conversations/{conversation}/messages")).await;
        assert_eq!(history.status, 200, "{}", history.text());
        history.json::<Value>()["messages"].as_array().unwrap().clone()
    }

    /// The conversation as the friends screen of `who` lists it.
    async fn listed(&self, who: &Person, conversation: &str) -> Value {
        let state = who.client.get("/api/social").await.json::<Value>();
        let conversations = state["conversations"].as_array().unwrap();
        conversations.iter().find(|listed| listed["id"] == conversation).unwrap_or_else(|| panic!("{state}")).clone()
    }

    async fn available(&self, who: &Person, conversation: &str) -> bool {
        self.listed(who, conversation).await["bot"]["available"].as_bool().unwrap()
    }

    async fn kick(&self, who: &Person) {
        let gone = call(&self.maya.client, Method::DELETE, &format!("/api/admin/members/{}", who.id), &self.orbit, None).await;
        assert_eq!(gone.status, 204, "{}", gone.text());
    }

    async fn block(&self, who: &Person, method: Method, author: &str) -> u16 {
        call(&who.client, method, &format!("/api/social/blocks/{author}"), &self.orbit, None).await.status.as_u16()
    }

    /// Changes the bot in Cockpit: `path` follows its id.
    async fn admin(&self, app: &str, method: Method, path: &str, body: Value) {
        let changed = self.cockpit(method, &format!("/api/cockpit/bots/{app}{path}"), Some(body)).await;
        assert_eq!(changed.status, 200, "{}", changed.text());
    }

    async fn revise(&self, slug: &str, app: &str, version: &str, permissions: &[&str]) {
        self.admin(app, Method::POST, "/revisions", json!({ "manifest": manifest(slug, version, permissions) })).await;
    }
}

/// The next call of the bot: its interaction and the message that made it.
async fn called(bot: &mut BotClient) -> (String, String) {
    let frame = bot.frame_of("message.invoke").await;
    assert_eq!(frame["trigger"], "direct", "{frame}");
    (interaction(&frame), frame["messageId"].as_str().unwrap().to_string())
}

/// What the connection is told until it has been told all of `names`.
async fn told_all(hub: &mut HubClient, names: &[&str]) -> Vec<Value> {
    let mut records = Vec::new();
    for _ in 0..40 {
        records.extend(hub.quiet_for(Duration::from_millis(250)).await);
        if names.iter().all(|name| records.iter().any(|record| record["name"] == *name)) {
            return records;
        }
    }
    panic!("not told {names:?}: {records:?}");
}

/// Waits until the connection is told to read its conversations again.
async fn told_to_look(hub: &mut HubClient) {
    told_all(hub, &["SocialChanged"]).await;
}

/// The conversation is still there to read, and nothing can be written in it.
async fn is_shut(s: &Scene, conversation: &str, why: &str) {
    assert!(!s.available(&s.ada, conversation).await, "{why}");
    assert!(!s.written(&s.ada, conversation).await.is_empty(), "{why}");
    let refused = s.try_write(&s.ada, conversation, json!({ "content": "hello?" })).await;
    assert_eq!((refused.status.as_u16(), code_of(&refused)), (403, "bot_unavailable".to_string()), "{why}: {}", refused.text());
    assert_eq!(refused.json::<Value>()["title"], "Helium is not available now.", "{why}");
}

// ---------------------------------------------------------------------------
// Writing to a bot, and its answer

#[tokio::test]
async fn a_member_writes_to_a_bot_in_private_and_it_reads_the_conversation_and_answers_there() {
    let s = Scene::new().await;
    let mut helium = s.private("helium").await;
    let mut hub = s.hub(&s.ada).await;
    let mut other = s.hub(&s.ben).await;
    let card = s.ada.client.get(&format!("/api/integrations/{}", helium.author)).await.json::<Value>();
    assert_eq!(card["direct"], true, "{card}");

    let conversation = s.open(&s.ada, &helium.author).await;
    assert_eq!(s.open(&s.ada, &helium.author).await, conversation, "a member has one with a bot");
    assert!(calls(&mut helium.bot).await.is_empty(), "opening it says nothing");
    let source = s.tell(&s.ada, &conversation, "What is on **today**?").await;

    // The frame has a conversation where a mention has a channel.
    let frame = helium.bot.frame_of("message.invoke").await;
    assert_eq!(
        keys(&frame),
        [
            "actorId", "channelId", "conversationId", "expiresAt", "installationId", "interactionId", "manifestVersion",
            "messageId", "serverId", "trigger", "ttlMs", "type"
        ]
    );
    assert_eq!(
        (&frame["trigger"], &frame["channelId"], &frame["conversationId"], &frame["messageId"], &frame["serverId"], &frame["installationId"]),
        (&json!("direct"), &Value::Null, &json!(conversation), &json!(source), &json!(s.orbit), &json!(helium.installation))
    );
    assert!((290_000..=300_000).contains(&frame["ttlMs"].as_u64().unwrap()), "{frame}");
    let actor = frame["actorId"].as_str().unwrap();
    assert_ne!(actor, s.ada.id, "the account's id is not sent");
    let asked = interaction(&frame);

    let page = s.page(&helium, &asked, "").await;
    let stored = &s.written(&s.ada, &conversation).await[0];
    assert_eq!(
        page,
        json!({
            "messages": [{
                "id": source,
                "author": { "id": actor, "kind": "member", "name": "Ada", "handle": "ada" },
                "text": "What is on **today**?",
                "createdAt": stored["createdAt"], "editedAt": null, "replyTo": null, "attachments": []
            }],
            "more": false,
            "repliedTo": null,
            "channel": null,
            "server": { "name": "Orbit" }
        })
    );

    let answer = message_of(&reply(&mut helium.bot, &asked, "  A *concert*.\n").await);
    let written = s.written(&s.ada, &conversation).await;
    assert_eq!(written.len(), 2);
    assert_eq!((&written[1]["id"], &written[1]["content"], &written[1]["author"]["id"]), (&json!(answer), &json!("A *concert*."), &json!(helium.author)));

    // The member is told of the answer and of the end, and nobody else.
    let records = hub.quiet_for(QUIET).await;
    let of = |name: &str| -> Vec<&Value> {
        records.iter().filter(|record| record["name"] == name).map(|record| &record["data"]).collect()
    };
    assert_eq!(of("DirectMessageCreated").iter().map(|message| &message["id"]).collect::<Vec<_>>(), [&json!(source), &json!(answer)]);
    let end = json!({
        "interactionId": asked, "channelId": null, "conversationId": conversation, "outcome": "answered", "messageId": answer,
        "reason": null, "kind": "direct", "sourceMessageId": source, "installationId": helium.installation,
        "bot": { "name": "Helium", "slug": "helium", "authorId": helium.author }
    });
    assert_eq!(of("CommandFinished"), [&end]);
    let told_others = other.quiet_for(QUIET).await;
    assert!(!told_others.iter().any(|record| ["DirectMessageCreated", "SocialChanged", "CommandFinished"].contains(&record["name"].as_str().unwrap_or_default())), "{told_others:?}");
    assert_eq!(s.ada.client.get(&format!("/api/interactions/{asked}")).await.json::<Value>(), end);
    assert_eq!(s.ben.client.get(&format!("/api/interactions/{asked}")).await.status, 404);

    // The list of conversations says what it is, and counts the answer.
    let listed = s.listed(&s.ada, &conversation).await;
    assert_eq!(
        listed["bot"],
        json!({ "slug": "helium", "operator": { "name": "Helium Club", "url": OPERATOR_URL }, "available": true })
    );
    assert_eq!((&listed["peer"]["id"], &listed["peer"]["displayName"]), (&json!(helium.author), &json!("Helium")));
    assert_eq!((&listed["unread"], &listed["encryption"]["state"]), (&json!(1), &json!("off")));
    let person = s.open(&s.ada, &s.ben.id).await;
    assert_eq!(s.listed(&s.ada, &person).await["bot"], Value::Null);
}

#[tokio::test]
async fn writing_in_private_never_invites_a_bot_to_voice() {
    let s = Scene::new().await;
    let mut bot = s.talker_in("helium", &["direct.respond", "mentions.respond", "voice.play"], &[]).await;
    let conversation = s.open(&s.ada, &bot.author).await;
    s.tell(&s.ada, &conversation, "hello").await;
    let frame = bot.bot.frame_of("message.invoke").await;
    assert!(frame.get("voice").is_none());
    bot.bot.send(&json!({ "type": "voice.join", "interactionId": interaction(&frame) })).await;
    assert_eq!(bot.bot.frame_of("voice.error").await["code"], "not_permitted");
}

#[tokio::test]
async fn what_is_written_while_the_bot_is_at_one_call_waits_for_the_next() {
    let s = Scene::new().await;
    let mut helium = s.private("helium").await;
    let conversation = s.open(&s.ada, &helium.author).await;
    let first = s.tell(&s.ada, &conversation, "one").await;
    let (asked, source) = called(&mut helium.bot).await;
    assert_eq!(source, first);

    s.tell(&s.ada, &conversation, "two").await;
    let picture = s.upload(&s.ada, Form::new().file("file", "a.png", "image/png", PNG)).await;
    let body = json!({ "content": "three", "attachmentIds": [picture], "clientMessageId": Id::random().to_string() });
    let third = s.write(&s.ada, &conversation, body.clone()).await;
    assert!(calls(&mut helium.bot).await.is_empty(), "one call at a time");
    assert_eq!(texts(&s.page(&helium, &asked, "").await), ["one"], "and it is of what there was");
    assert_eq!(s.read(&helium.token, &asked, &format!("attachments/{picture}")).await.status, 404);

    message_of(&reply(&mut helium.bot, &asked, "One.").await);
    let (asked, source) = called(&mut helium.bot).await;
    assert_eq!(source, third, "the newest calls, once, for all of them");
    let page = s.page(&helium, &asked, "").await;
    assert_eq!(texts(&page), ["One.", "three", "two", "one"]);
    let authors: Vec<_> = page["messages"].as_array().unwrap().iter().map(|message| message["author"]["kind"].as_str().unwrap()).collect();
    assert_eq!(authors, ["self", "member", "member", "member"]);
    assert_eq!(page["messages"][0]["author"]["handle"], "helium");
    assert_eq!(s.read(&helium.token, &asked, &format!("attachments/{picture}")).await.status, 200);

    // The first page reaches the message that calls, whatever it is asked for.
    let page = s.page(&helium, &asked, "?limit=1").await;
    assert_eq!((texts(&page), &page["more"]), (vec!["One.", "three"], &json!(true)));
    assert_eq!(texts(&s.page(&helium, &asked, &format!("?limit=1&before={third}")).await), ["two"]);

    // Nothing is left, so nothing calls again: not the end, nor the client that
    // sends its message twice.
    decline(&mut helium.bot, &asked).await;
    let again = s.try_write(&s.ada, &conversation, body).await;
    assert_eq!((again.status.as_u16(), &again.json::<Value>()["id"]), (200, &json!(third)));
    assert!(calls(&mut helium.bot).await.is_empty());
    assert_eq!(s.total("SELECT COUNT(*) FROM \"BotInteractions\""), 2);

    // Another member's conversation has a call of its own.
    s.tell(&s.ada, &conversation, "four").await;
    called(&mut helium.bot).await;
    let bens = s.open(&s.ben, &helium.author).await;
    let bens = s.tell(&s.ben, &bens, "me too").await;
    assert_eq!(called(&mut helium.bot).await.1, bens);
}

#[tokio::test]
async fn a_bot_whose_worker_is_away_is_still_available_and_reads_later_what_was_written() {
    let s = Scene::with(&[MANY, ("Testing__BotOfflineGraceMs", "100")]).await;
    let mut helium = s.private("helium").await;
    let conversation = s.open(&s.ada, &helium.author).await;
    let mut hub = s.hub(&s.ada).await;
    helium.bot.hang_up().await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    let source = s.tell(&s.ada, &conversation, "are you there?").await;

    let ends = told(&mut hub, "CommandFinished", QUIET).await;
    let [end] = ends.as_slice() else { panic!("she is told once: {ends:?}") };
    assert_eq!(
        *end,
        json!({
            "interactionId": interaction(end), "channelId": null, "conversationId": conversation, "outcome": "unavailable",
            "messageId": null, "reason": null, "kind": "direct", "sourceMessageId": source, "installationId": helium.installation,
            "bot": { "name": "Helium", "slug": "helium", "authorId": helium.author }
        })
    );
    assert!(s.available(&s.ada, &conversation).await, "only its worker is away");
    assert_eq!(s.total("SELECT COUNT(*) FROM \"BotInteractions\""), 0);

    let mut bot = BotClient::connect(s.server.address(), &helium.token).await;
    assert!(calls(&mut bot).await.is_empty(), "nothing is sent late");
    s.tell(&s.ada, &conversation, "and now?").await;
    let (asked, _) = called(&mut bot).await;
    helium.bot = bot;
    assert_eq!(texts(&s.page(&helium, &asked, "").await), ["and now?", "are you there?"]);
}

#[tokio::test]
async fn a_message_sent_later_calls_the_bot_when_it_goes_out() {
    let s = Scene::with(&[MANY, ("Testing__Workers", "scheduled-messages")]).await;
    let mut helium = s.private("helium").await;
    let conversation = s.open(&s.ada, &helium.author).await;
    let later = json!({ "content": "good morning", "sendAt": Timestamp::now().plus(Duration::from_secs(3600)).to_wire_text() });
    let made = s.ada.client.post_json(&format!("/api/social/conversations/{conversation}/scheduled"), &later).await;
    assert_eq!(made.status, 201, "{}", made.text());
    assert!(calls(&mut helium.bot).await.is_empty());

    let scheduled = made.json::<Value>()["id"].as_str().unwrap().to_string();
    let sent = call(&s.ada.client, Method::POST, &format!("/api/scheduled/{scheduled}/send"), &s.orbit, None).await;
    assert!(sent.status.is_success(), "{}", sent.text());

    let (asked, _) = called(&mut helium.bot).await;
    assert_eq!(texts(&s.page(&helium, &asked, "").await), ["good morning"]);
}

#[tokio::test]
async fn only_the_member_sees_that_the_bot_is_writing_to_them() {
    let s = Scene::with(&[MANY, ("Testing__Workers", "bot-typing")]).await;
    let mut helium = s.private("helium").await;
    let conversation = s.open(&s.ada, &helium.author).await;
    let (mut ada, mut ben) = (s.hub(&s.ada).await, s.hub(&s.ben).await);

    s.tell(&s.ada, &conversation, "hello").await;
    called(&mut helium.bot).await;

    let seen = told(&mut ada, "TypingChanged", Duration::from_millis(1500)).await;
    assert!(!seen.is_empty());
    for notice in &seen {
        assert_eq!(keys(notice), ["channelId", "displayName", "expiresAt", "userId"]);
        assert_eq!(
            (&notice["channelId"], &notice["userId"], &notice["displayName"]),
            (&json!(conversation), &json!(helium.author), &json!("Helium"))
        );
    }
    assert!(told(&mut ben, "TypingChanged", QUIET).await.is_empty());
}

#[tokio::test]
async fn the_answer_is_owed_the_member_as_a_persons_message_is() {
    let s = Scene::new().await;
    let mut helium = s.private("helium").await;
    let db = s.server.database();
    db.execute(
        "INSERT OR REPLACE INTO \"UserPreferences\" (\"UserId\", \"DesktopNotifications\", \"MentionPopups\", \"CallRingtone\",
             \"EmailNotifications\", \"PushNotifications\", \"MentionsOnly\", \"MessageSound\", \"JoinLeaveSound\",
             \"AllowDirectMessages\", \"AllowFriendRequests\", \"ShowPresence\", \"DeveloperMode\", \"ReducedMotion\",
             \"MutedChannelIdsJson\", \"VadSensitivity\")
         VALUES (?1, 1, 1, 1, 1, 1, 0, 1, 1, 0, 1, 1, 0, 0, '[]', 60)",
        [id(&s.ada.id)],
    )
    .unwrap();
    db.execute(
        "UPDATE \"Users\" SET \"Email\" = 'ada@example.test', \"NormalizedEmail\" = 'ADA@EXAMPLE.TEST', \"ProviderVerifiedEmail\" = 'ADA@EXAMPLE.TEST' WHERE \"Id\" = ?1",
        [id(&s.ada.id)],
    )
    .unwrap();
    let conversation = s.open(&s.ada, &helium.author).await;
    s.tell(&s.ada, &conversation, "who is it?").await;
    let (asked, _) = called(&mut helium.bot).await;

    let answer = message_of(&reply(&mut helium.bot, &asked, "It is @ben. @everyone knows.").await);

    let owed: Vec<(Id, Id)> = db
        .prepare("SELECT \"SourceMessageId\", \"RecipientId\" FROM \"NotificationDeliveries\"")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(owed, [(id(&answer), id(&s.ada.id))], "and nobody it names");
    assert_eq!(s.total("SELECT COUNT(*) FROM \"UserNotifications\""), 0);
    let read = s.ada.client.post_json(&format!("/api/social/conversations/{conversation}/read"), &json!({})).await;
    assert_eq!(read.status, 204, "{}", read.text());
    assert_eq!(s.listed(&s.ada, &conversation).await["unread"], 0);
}

// ---------------------------------------------------------------------------
// Who may, and what a conversation with a bot is not

#[tokio::test]
async fn a_conversation_is_opened_by_a_member_of_the_server_with_a_bot_that_answers_in_private() {
    let s = Scene::new().await;
    let helium = s.private("helium").await;
    let mut krypton = s.talker("krypton", TALKS).await;
    let dora = s.server.register("dora").await;

    // Somebody who is not on the server, and a bot that did not ask for it.
    assert_eq!(s.try_open(&dora, &helium.author).await.status, 404);
    assert_eq!(s.try_open(&s.ada, &krypton.author).await.status, 404);
    let card = s.ada.client.get(&format!("/api/integrations/{}", krypton.author)).await.json::<Value>();
    assert_eq!(card["direct"], false, "{card}");
    // Neither can block it: there is nothing between them.
    assert_eq!(s.block(&dora, Method::POST, &helium.author).await, 404);
    assert_eq!(s.block(&s.ada, Method::POST, &krypton.author).await, 404);
    assert_eq!(s.total("SELECT COUNT(*) FROM \"DirectConversations\""), 0);

    // One the member has, but the bot does not answer in: a row that nothing
    // but the database could have made.
    let (a, b) = if id(&s.ada.id) < id(&krypton.author) { (&s.ada.id, &krypton.author) } else { (&krypton.author, &s.ada.id) };
    let made = Id::random();
    s.server
        .database()
        .execute(
            "INSERT INTO \"DirectConversations\" (\"Id\", \"UserAId\", \"UserBId\", \"CreatedAt\", \"EncryptionState\") VALUES (?1, ?2, ?3, ?4, 'Off')",
            params![made, id(a), id(b), Timestamp::now()],
        )
        .unwrap();
    let refused = s.try_write(&s.ada, &made.to_string(), json!({ "content": "@krypton hello" })).await;
    assert_eq!((refused.status.as_u16(), code_of(&refused)), (403, "bot_unavailable".to_string()));
    assert!(calls(&mut krypton.bot).await.is_empty());

    // Nobody but the member is in it.
    let conversation = s.open(&s.ada, &helium.author).await;
    for who in [&s.ben, &s.maya, &s.owner, &dora] {
        assert_eq!(s.try_write(who, &conversation, json!({ "content": "hello" })).await.status, 404);
        assert_eq!(who.client.get(&format!("/api/social/conversations/{conversation}/messages")).await.status, 404);
    }
}

#[tokio::test]
async fn a_bot_that_answers_in_private_is_installed_without_a_channel_and_no_other_is() {
    let s = Scene::new().await;
    s.private("helium").await;
    s.talker_in("krypton", &["direct.respond", "mentions.respond"], &[]).await;
    let listed = call(&s.maya.client, Method::GET, "/api/admin/bots", &s.orbit, None).await.json::<Value>();
    let states: Vec<(&str, &str)> = listed["bots"]
        .as_array()
        .unwrap_or_else(|| panic!("{listed}"))
        .iter()
        .map(|bot| (bot["app"]["slug"].as_str().unwrap_or_default(), bot["installation"]["state"].as_str().unwrap_or_default()))
        .collect();
    assert_eq!(states, [("helium", "active"), ("krypton", "active")], "{listed}");

    let admitted = s
        .cockpit(
            Method::POST,
            "/api/cockpit/bots",
            Some(json!({ "manifest": manifest("xenon", "1.0.0", TALKS), "operator": { "name": "Helium Club", "url": OPERATOR_URL } })),
        )
        .await;
    let app = admitted.json::<Value>()["bot"]["id"].as_str().unwrap().to_string();
    let path = format!("/api/admin/bots/{app}/install");
    for body in [json!({}), json!({ "channelIds": [] })] {
        let refused = call(&s.maya.client, Method::POST, &path, &s.orbit, Some(body)).await;
        assert_eq!(refused.status, 400, "{}", refused.text());
    }
}

#[tokio::test]
async fn a_conversation_with_a_bot_has_no_encryption_no_call_no_commands_and_no_polls() {
    let s = Scene::new().await;
    let mut helium = s.talker_in("helium", &["commands.respond", "direct.respond"], &[&s.lobby]).await;
    let conversation = s.open(&s.ada, &helium.author).await;

    let refused = call(&s.ada.client, Method::POST, &format!("/api/social/conversations/{conversation}/encryption/request"), &s.orbit, None).await;
    assert_eq!(refused.status, 403, "{}", refused.text());
    assert!(!code_of(&refused).is_empty(), "{}", refused.text());
    assert_eq!(s.listed(&s.ada, &conversation).await["encryption"]["state"], "off");

    let mut hub = s.hub(&s.ada).await;
    let joined = hub.invoke("JoinVoice", json!([conversation])).await;
    assert_eq!((&joined["type"], &joined["message"]), (&json!("error"), &json!("Unknown voice room.")), "{joined}");

    let path = format!("/api/channels/{conversation}/commands");
    assert_eq!(call(&s.ada.client, Method::GET, &path, &s.orbit, None).await.status, 404);
    let command = json!({ "installationId": helium.installation, "name": "status", "args": {}, "requestId": "r1" });
    assert_eq!(call(&s.ada.client, Method::POST, &path, &s.orbit, Some(command)).await.status, 404);

    let poll = json!({ "content": "", "poll": { "question": "Tea?", "answers": [{ "text": "Yes" }, { "text": "No" }], "multiple": false } });
    assert_eq!(s.try_write(&s.ada, &conversation, poll).await.status, 400);
    assert!(calls(&mut helium.bot).await.is_empty());
}

#[tokio::test]
async fn nothing_of_any_other_conversation_or_of_a_channel_is_reached_from_a_private_call() {
    let s = Scene::new().await;
    // It may read channels too, and it is in one that Ada sees.
    let mut helium = s.talker_in("helium", &["direct.respond", "history.read", "mentions.respond"], &[&s.lobby]).await;
    let mut krypton = s.private("krypton").await;
    let picture = |name: &str| Form::new().file("file", name, "image/png", PNG);

    let bens = s.open(&s.ben, &helium.author).await;
    let in_bens = s.upload(&s.ben, picture("ben.png")).await;
    let ben_said = s.write(&s.ben, &bens, json!({ "content": "of Ben", "attachmentIds": [in_bens] })).await;
    let (bens_call, _) = called(&mut helium.bot).await;

    let with_krypton = s.open(&s.ada, &krypton.author).await;
    let in_krypton = s.upload(&s.ada, picture("krypton.png")).await;
    let to_krypton = s.write(&s.ada, &with_krypton, json!({ "content": "to Krypton", "attachmentIds": [in_krypton] })).await;
    let (kryptons_call, _) = called(&mut krypton.bot).await;

    let with_ben = s.open(&s.ada, &s.ben.id).await;
    let in_person = s.upload(&s.ada, picture("person.png")).await;
    let to_ben = s.write(&s.ada, &with_ben, json!({ "content": "to Ben", "attachmentIds": [in_person] })).await;

    let in_lobby = s.upload(&s.ada, picture("lobby.png")).await;
    let in_channel = s.send(&s.ada, &s.lobby, json!({ "content": "@helium in the lobby", "attachmentIds": [in_lobby] })).await;
    let mention = interaction(&helium.bot.frame_of("message.invoke").await);

    let own = s.open(&s.ada, &helium.author).await;
    let in_own = s.upload(&s.ada, picture("own.png")).await;
    let source = s.write(&s.ada, &own, json!({ "content": "of Ada", "attachmentIds": [in_own] })).await;
    let (asked, _) = called(&mut helium.bot).await;

    let page = s.page(&helium, &asked, "?limit=100").await;
    assert_eq!((texts(&page), &page["more"]), (vec!["of Ada"], &json!(false)));
    assert_eq!(s.read(&helium.token, &asked, &format!("attachments/{in_own}")).await.status, 200);
    for elsewhere in [&ben_said, &to_krypton, &to_ben, &in_channel, &own, &Id::random().to_string()] {
        assert_eq!(s.read(&helium.token, &asked, &format!("messages?before={elsewhere}")).await.status, 400, "{elsewhere}");
    }
    for file in [&in_bens, &in_krypton, &in_person, &in_lobby, &ben_said, &Id::random().to_string()] {
        assert_eq!(s.read(&helium.token, &asked, &format!("attachments/{file}")).await.status, 404, "{file}");
    }

    // The other way round: neither the channel's call nor Ben's reaches Ada's.
    assert_eq!(texts(&s.page(&helium, &mention, "").await), ["@helium in the lobby"]);
    assert_eq!(texts(&s.page(&helium, &bens_call, "").await), ["of Ben"]);
    for elsewhere in [&mention, &bens_call] {
        assert_eq!(s.read(&helium.token, elsewhere, &format!("messages?before={source}")).await.status, 400);
        assert_eq!(s.read(&helium.token, elsewhere, &format!("attachments/{in_own}")).await.status, 404);
    }
    // And another bot's call is not this one's, nor is this one's another's.
    for path in ["messages".to_string(), format!("attachments/{in_krypton}")] {
        assert_eq!(s.read(&helium.token, &kryptons_call, &path).await.status, 404);
        assert_eq!(s.read(&krypton.token, &asked, &path).await.status, 404);
    }
}

// ---------------------------------------------------------------------------
// The end of it

#[tokio::test]
async fn whoever_leaves_the_server_can_read_the_conversation_and_nothing_more_until_they_are_back() {
    let s = Scene::with(&[MANY, DISK, ("Testing__Workers", "realtime-sessions")]).await;
    let mut helium = s.private("helium").await;
    let conversation = s.open(&s.ada, &helium.author).await;
    s.tell(&s.ada, &conversation, "hello").await;
    let (asked, _) = called(&mut helium.bot).await;
    // Another member going is nothing to her.
    let mut hub = s.hub(&s.ada).await;
    s.kick(&s.ben).await;
    assert!(told(&mut hub, "SocialChanged", Duration::from_secs(1)).await.is_empty());
    s.page(&helium, &asked, "").await;

    s.kick(&s.ada).await;

    told_to_look(&mut hub).await;
    is_shut(&s, &conversation, "she is not a member").await;
    assert_eq!(s.try_open(&s.ada, &helium.author).await.status, 404);
    let refused = s.read(&helium.token, &asked, "messages").await;
    assert_eq!((refused.status.as_u16(), code_of(&refused)), (410, "interaction_ended".to_string()));
    assert_eq!(reply(&mut helium.bot, &asked, "Hello.").await["code"], "access_revoked");
    assert_eq!(s.written(&s.ada, &conversation).await.len(), 1);

    let mut hub = s.hub(&s.ada).await;
    s.join(&s.ada).await;
    told_to_look(&mut hub).await;
    assert!(s.available(&s.ada, &conversation).await);
    assert_eq!(s.open(&s.ada, &helium.author).await, conversation);
    s.tell(&s.ada, &conversation, "I am back").await;
    let (asked, _) = called(&mut helium.bot).await;
    assert_eq!(texts(&s.page(&helium, &asked, "").await), ["I am back", "hello"]);
}

#[tokio::test]
async fn a_bot_that_is_disabled_changed_or_removed_is_not_available_and_the_member_is_told() {
    let s = Scene::new().await;
    let mut helium = s.private("helium").await;
    let conversation = s.open(&s.ada, &helium.author).await;
    let mut hub = s.hub(&s.ada).await;
    let mut other = s.hub(&s.ben).await;
    s.tell(&s.ada, &conversation, "one").await;
    let (asked, _) = called(&mut helium.bot).await;
    hub.quiet_for(QUIET).await;

    // The call that is pending ends with what it rests on, and she is told so.
    s.admin(&helium.app, Method::PATCH, "", json!({ "enabled": false })).await;
    let records = told_all(&mut hub, &["CommandFinished", "SocialChanged"]).await;
    let end = &records.iter().find(|record| record["name"] == "CommandFinished").unwrap()["data"];
    assert_eq!((&end["interactionId"], &end["outcome"], &end["conversationId"]), (&json!(asked), &json!("invalid"), &json!(conversation)), "{end}");
    is_shut(&s, &conversation, "it is disabled").await;
    s.admin(&helium.app, Method::PATCH, "", json!({ "enabled": true })).await;
    told_to_look(&mut hub).await;
    assert!(s.available(&s.ada, &conversation).await);
    helium.bot = BotClient::connect(s.server.address(), &helium.token).await;

    // A revision that does not ask for it takes at once.
    s.tell(&s.ada, &conversation, "two").await;
    let (asked, _) = called(&mut helium.bot).await;
    hub.quiet_for(QUIET).await;
    s.revise("helium", &helium.app, "1.1.0", &["mentions.respond"]).await;
    told_to_look(&mut hub).await;
    is_shut(&s, &conversation, "it does not ask for it").await;
    assert_eq!(s.read(&helium.token, &asked, "messages").await.status, 410);
    s.revise("helium", &helium.app, "1.2.0", PRIVATE).await;
    assert!(s.available(&s.ada, &conversation).await);

    // Another operator, until the server's owner accepts them.
    hub.quiet_for(QUIET).await;
    let operator = json!({ "name": "Neon Club", "url": "https://neon.example" });
    s.admin(&helium.app, Method::PATCH, "", json!({ "operator": operator })).await;
    told_to_look(&mut hub).await;
    is_shut(&s, &conversation, "nobody accepted who runs it").await;
    assert_eq!(s.listed(&s.ada, &conversation).await["bot"]["operator"]["name"], "Helium Club");
    let accepted = call(
        &s.maya.client,
        Method::POST,
        &format!("/api/admin/bots/{}/accept", helium.app),
        &s.orbit,
        Some(json!({ "operator": operator })),
    )
    .await;
    assert_eq!(accepted.status, 200, "{}", accepted.text());
    let listed = s.listed(&s.ada, &conversation).await;
    assert_eq!(listed["bot"], json!({ "slug": "helium", "operator": operator, "available": true }));

    // Removed for good: the one installed after it is somebody else.
    hub.quiet_for(QUIET).await;
    let removed = call(&s.maya.client, Method::DELETE, &format!("/api/admin/bots/{}", helium.app), &s.orbit, None).await;
    assert_eq!(removed.status, 204, "{}", removed.text());
    told_to_look(&mut hub).await;
    is_shut(&s, &conversation, "it is not installed").await;
    let path = format!("/api/admin/bots/{}/install", helium.app);
    let again = call(&s.maya.client, Method::POST, &path, &s.orbit, Some(json!({ "channelIds": [] }))).await;
    assert_eq!(again.status, 200, "{}", again.text());
    is_shut(&s, &conversation, "that is another installation").await;
    let author: Id = s.server.database().query_row("SELECT \"AuthorId\" FROM \"BotInstallations\"", [], |row| row.get(0)).unwrap();
    assert_ne!(author.to_string(), helium.author);
    assert_ne!(s.open(&s.ada, &author.to_string()).await, conversation);
    assert!(told(&mut other, "SocialChanged", QUIET).await.is_empty(), "Ben has no conversation with it");
}

#[tokio::test]
async fn a_member_blocks_a_bot_which_ends_what_they_wait_for_and_lets_it_back() {
    let s = Scene::new().await;
    let mut helium = s.private("helium").await;
    let conversation = s.open(&s.ada, &helium.author).await;
    s.tell(&s.ada, &conversation, "hello").await;
    let (asked, _) = called(&mut helium.bot).await;
    let mut hub = s.hub(&s.ada).await;

    assert_eq!(s.block(&s.ada, Method::POST, &helium.author).await, 204);

    let ends = told(&mut hub, "CommandFinished", QUIET).await;
    assert_eq!((ends.len(), &ends[0]["outcome"]), (1, &json!("invalid")), "{ends:?}");
    assert_eq!(reply(&mut helium.bot, &asked, "Hello.").await["code"], "access_revoked");
    assert_eq!(s.read(&helium.token, &asked, "messages").await.status, 410);
    assert_eq!(s.try_write(&s.ada, &conversation, json!({ "content": "hello?" })).await.status, 403);
    assert_eq!(s.try_open(&s.ada, &helium.author).await.status, 403);
    let state = s.ada.client.get("/api/social").await.json::<Value>();
    assert!(state["conversations"].as_array().unwrap().iter().all(|c| c["id"] != conversation));
    assert_eq!(state["blocked"][0]["id"], helium.author);
    let card = async |who: &Person| who.client.get(&format!("/api/integrations/{}", helium.author)).await.json::<Value>()["direct"].clone();
    assert_eq!((card(&s.ada).await, card(&s.ben).await), (json!(false), json!(true)), "it is hers alone");
    let history = s.ada.client.get(&format!("/api/social/conversations/{conversation}/messages")).await;
    assert_eq!(history.status, 404);

    assert_eq!(s.block(&s.ada, Method::DELETE, &helium.author).await, 204);
    assert!(s.available(&s.ada, &conversation).await);
    assert_eq!(s.written(&s.ada, &conversation).await.len(), 1);
    s.tell(&s.ada, &conversation, "hello again").await;
    called(&mut helium.bot).await;
}

#[tokio::test]
async fn the_conversation_outlives_the_server_and_still_says_who_the_bot_was() {
    let s = Scene::with(&[MANY, DISK, ("Testing__Workers", "realtime-sessions")]).await;
    let mut helium = s.private("helium").await;
    let conversation = s.open(&s.ada, &helium.author).await;
    s.tell(&s.ada, &conversation, "hello").await;
    let (asked, _) = called(&mut helium.bot).await;
    message_of(&reply(&mut helium.bot, &asked, "Hello.").await);
    let mut hub = s.hub(&s.ada).await;

    let deleted = s.cockpit(Method::DELETE, &format!("/api/cockpit/servers/{}", s.orbit), None).await;
    assert_eq!(deleted.status, 204, "{}", deleted.text());

    told_to_look(&mut hub).await;
    is_shut(&s, &conversation, "its server is gone").await;
    let listed = s.listed(&s.ada, &conversation).await;
    assert_eq!(
        listed["bot"],
        json!({ "slug": "helium", "operator": { "name": "Helium Club", "url": OPERATOR_URL }, "available": false })
    );
    assert_eq!(listed["peer"]["displayName"], "Helium");
}
