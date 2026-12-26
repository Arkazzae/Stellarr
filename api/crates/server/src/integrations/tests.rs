//! The author rows of webhooks and bots, and what posting as one does and
//! leaves undone.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::State as Extract;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use rusqlite::params;
use serde_json::{Value, json};
use stellarr_messages::{Language, Messages};

use super::*;
use crate::auth::Caller;
use crate::events::{Event, EventPublisher, Unconnected};
use crate::http::{Json, Path};
use crate::messages::dto;
use crate::messages::post::{self, Marker, Posted, Stored, Submission, advance_read, post_integration};
use crate::messages::{Reason, Stop};
use crate::permissions::fixture::World;
use crate::permissions::membership::ActiveServer;
use crate::seal::Sealer;
use crate::settings::Settings;
use crate::state::AppState;
use crate::testing::TempDir;

fn messages() -> Messages {
    Messages::new(Language::English)
}

#[derive(Default)]
struct Recorder(Mutex<Vec<Event>>);

impl EventPublisher for Recorder {
    fn publish(&self, event: Event) {
        self.0.lock().unwrap().push(event);
    }
}

/// A server of the permissions fixture with a state on top of it, so that a
/// post can be announced and a route answered.
struct Place {
    world: World,
    _data: TempDir,
    state: AppState,
    events: Arc<Recorder>,
}

impl Place {
    fn new() -> Place {
        let world = World::new();
        let data = TempDir::new();
        let settings = Settings::load(&[
            ("STELLARR_ENVIRONMENT".to_string(), "Testing".to_string()),
            ("STELLARR_DATA_ROOT".to_string(), data.path().display().to_string()),
        ])
        .unwrap();
        let events = Arc::new(Recorder::default());
        let state = AppState::new(
            settings,
            world.database.clone(),
            events.clone(),
            Arc::new(Unconnected),
            Sealer::from_key([5; 32]),
            Sealer::from_key([6; 32]),
        );
        Place {
            world,
            _data: data,
            state,
            events,
        }
    }

    fn author(&self, kind: Kind, name: &str) -> Id {
        create_author(&self.world.db, kind, self.world.server, Id::random(), name).unwrap()
    }

    fn webhook_says(&self, author: Id, text: &str) -> Stored {
        let world = &self.world;
        post_integration(&world.db, &messages(), world.server, author, world.general, text, &Marker::webhook())
            .unwrap_or_else(|stop| panic!("the message was not posted: {stop:?}"))
    }

    fn published(&self, name: &str) -> Vec<Value> {
        self.events
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|event| event.name == name)
            .map(|event| serde_json::from_str(&event.payload).unwrap())
            .collect()
    }

    fn caller(user: Id) -> Caller {
        Caller {
            user,
            session: Id::random(),
        }
    }

    async fn edit(&self, user: Id, message: Id) -> StatusCode {
        crate::messages::edit::edit(
            Extract(self.state.clone()),
            Self::caller(user),
            ActiveServer(self.world.server),
            Path(message),
            Json(serde_json::from_value(json!({ "content": "rewritten" })).unwrap()),
        )
        .await
        .unwrap_or_else(IntoResponse::into_response)
        .status()
    }

    async fn delete(&self, user: Id, message: Id) -> StatusCode {
        crate::messages::edit::delete(
            Extract(self.state.clone()),
            Self::caller(user),
            ActiveServer(self.world.server),
            Path(message),
        )
        .await
        .unwrap_or_else(IntoResponse::into_response)
        .status()
    }
}

fn count(world: &World, sql: &str, parameter: impl rusqlite::ToSql) -> i64 {
    world.db.query_row(sql, [parameter], |row| row.get(0)).unwrap()
}

fn total(world: &World, sql: &str) -> i64 {
    world.db.query_row(sql, [], |row| row.get(0)).unwrap()
}

fn content_of(world: &World, message: Id) -> String {
    world
        .db
        .query_row("SELECT \"Content\" FROM \"Messages\" WHERE \"Id\" = ?1", [message], |row| row.get(0))
        .unwrap()
}

// ---- The rows

#[test]
fn an_author_row_is_a_disabled_account_with_nothing_to_sign_in_with_and_nobody_finds_it() {
    let place = Place::new();
    let w = &place.world;
    for (kind, owner_text) in [(Kind::Webhook, "webhook"), (Kind::Bot, "bot")] {
        let owner = Id::random();
        let author = create_author(&w.db, kind, w.server, owner, "Deploy notices").unwrap();

        type Row = (String, String, String, Option<String>, Option<String>, Option<String>, bool, i64, bool, String, Option<String>, String);
        let row: Row = w
            .db
            .query_row(
                "SELECT \"Username\", \"NormalizedUsername\", \"DisplayName\", \"PasswordHash\", \"Email\", \"NormalizedEmail\", \"IsDisabled\",
                        \"SessionVersion\", \"SecurityRecoveryRequired\", \"AvatarColor\", \"AvatarUrl\", \"Origin\"
                 FROM \"Users\" WHERE \"Id\" = ?1",
                [author],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                        row.get(8)?,
                        row.get(9)?,
                        row.get(10)?,
                        row.get(11)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(row.0, format!("{owner_text}:{owner}"));
        assert_eq!(row.1, row.0.to_uppercase());
        assert_eq!(row.2, "Deploy notices");
        assert_eq!((&row.3, &row.4, &row.5), (&None, &None, &None), "no password and no address");
        assert!(row.6, "disabled");
        assert_eq!((row.7, row.8), (0, false));
        assert!(row.9.starts_with("oklch("), "{}", row.9);
        assert_eq!(row.10, None);
        assert_eq!(row.11, owner_text);
        assert!(row.0.contains(':'), "a colon is not a name character, so nobody can register it");

        // Which server it belongs to, and nothing of a bot's yet.
        let (stored_kind, server, slug, operator): (i64, Id, Option<String>, Option<String>) = w
            .db
            .query_row(
                "SELECT \"Kind\", \"ServerId\", \"Slug\", \"OperatorName\" FROM \"IntegrationAuthors\" WHERE \"UserId\" = ?1",
                [author],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!((stored_kind, server, slug, operator), (kind.code(), w.server, None, None));

        // A member of nowhere, and no account that can be reached.
        assert_eq!(count(w, "SELECT COUNT(*) FROM \"ServerMembers\" WHERE \"UserId\" = ?1", author), 0);
        assert!(!crate::social::is_reachable(&w.db, author).unwrap());
    }
}

#[test]
fn an_author_row_is_named_by_the_owner_it_is_made_for_and_two_make_two_rows() {
    let place = Place::new();
    let w = &place.world;
    let owner = Id::random();
    let first = create_author(&w.db, Kind::Webhook, w.server, owner, "One").unwrap();
    let second = create_author(&w.db, Kind::Webhook, w.server, Id::random(), "One").unwrap();
    assert_ne!(first, second);
    assert_eq!(Kind::Webhook.username(owner), format!("webhook:{owner}"));
    // The same owner twice would be the same username: the instance refuses it.
    assert!(create_author(&w.db, Kind::Webhook, w.server, owner, "Again").is_err());
}

#[test]
fn retiring_an_author_deletes_the_row_that_wrote_nothing_and_keeps_the_one_that_did() {
    let place = Place::new();
    let w = &place.world;
    let idle = place.author(Kind::Webhook, "Idle");
    let busy = place.author(Kind::Webhook, "Busy");
    let said = place.webhook_says(busy, "hello").message.id;

    assert!(retire_author(&w.db, idle).unwrap());
    assert!(!retire_author(&w.db, busy).unwrap());

    assert_eq!(count(w, "SELECT COUNT(*) FROM \"Users\" WHERE \"Id\" = ?1", idle), 0);
    assert_eq!(count(w, "SELECT COUNT(*) FROM \"IntegrationAuthors\" WHERE \"UserId\" = ?1", idle), 0);
    // The one that wrote stays with its last name, for the message to show.
    assert_eq!(count(w, "SELECT COUNT(*) FROM \"Users\" WHERE \"Id\" = ?1", busy), 1);
    assert_eq!(count(w, "SELECT COUNT(*) FROM \"IntegrationAuthors\" WHERE \"UserId\" = ?1", busy), 1);
    let shown = dto::load(&w.db, &messages(), &[said], None).unwrap();
    assert_eq!(shown[0].author.display_name, "Busy");

    // Once its last message is gone, it can be retired.
    w.db.execute("DELETE FROM \"Messages\" WHERE \"Id\" = ?1", [said]).unwrap();
    assert!(retire_author(&w.db, busy).unwrap());
    assert_eq!(count(w, "SELECT COUNT(*) FROM \"Users\" WHERE \"Id\" = ?1", busy), 0);
}

#[test]
fn retiring_never_deletes_an_account_that_is_not_an_author_row() {
    let place = Place::new();
    let w = &place.world;
    assert!(!retire_author(&w.db, w.jo).unwrap());
    assert_eq!(count(w, "SELECT COUNT(*) FROM \"Users\" WHERE \"Id\" = ?1", w.jo), 1);
}

#[test]
fn renaming_an_author_changes_what_its_messages_show_and_leaves_a_person_alone() {
    let place = Place::new();
    let w = &place.world;
    let author = place.author(Kind::Webhook, "Before");
    let said = place.webhook_says(author, "hello").message.id;

    rename_author(&w.db, author, "After").unwrap();
    rename_author(&w.db, w.jo, "Not a webhook").unwrap();

    let shown = dto::load(&w.db, &messages(), &[said], None).unwrap();
    assert_eq!(shown[0].author.display_name, "After");
    let jo: String = w.db.query_row("SELECT \"DisplayName\" FROM \"Users\" WHERE \"Id\" = ?1", [w.jo], |row| row.get(0)).unwrap();
    assert_eq!(jo, "jo Display");
}

#[test]
fn a_bot_that_a_member_has_a_conversation_with_is_kept_when_it_is_retired() {
    let place = Place::new();
    let w = &place.world;
    let bot = place.author(Kind::Bot, "Dice");
    let (a, b) = crate::social::pair(bot, w.ilya);
    w.db.execute(
        "INSERT INTO \"DirectConversations\" (\"Id\", \"UserAId\", \"UserBId\", \"CreatedAt\", \"EncryptionState\") VALUES (?1, ?2, ?3, ?4, 'Off')",
        params![Id::random(), a, b, Timestamp::now()],
    )
    .unwrap();

    assert!(!retire_author(&w.db, bot).unwrap());
    assert_eq!(count(w, "SELECT COUNT(*) FROM \"IntegrationAuthors\" WHERE \"UserId\" = ?1", bot), 1);

    w.db.execute("DELETE FROM \"DirectConversations\"", []).unwrap();
    assert!(retire_author(&w.db, bot).unwrap());
}

#[test]
fn describing_a_bot_records_its_slug_and_operator_for_the_card() {
    let place = Place::new();
    let w = &place.world;
    let bot = place.author(Kind::Bot, "Dice");
    let operator = Operator {
        name: "Dice Club".to_string(),
        url: "https://dice.example".to_string(),
    };

    describe_author(&w.db, bot, "dice", &operator).unwrap();

    let card = card::card(&w.db, bot, w.ilya).unwrap().unwrap();
    let card = serde_json::to_value(card).unwrap();
    assert_eq!(
        card,
        json!({
            "id": bot.to_string(), "kind": "bot", "name": "Dice", "slug": "dice",
            "operator": { "name": "Dice Club", "url": "https://dice.example" }, "active": false,
            "mentions": false, "readsHistory": false, "direct": false
        })
    );
}

#[test]
fn the_card_is_for_members_of_the_authors_server_and_says_whether_the_webhook_is_still_there() {
    let place = Place::new();
    let w = &place.world;
    let author = place.author(Kind::Webhook, "Deploys");
    let card = |viewer: Id, who: Id| card::card(&w.db, who, viewer).unwrap().map(|card| serde_json::to_value(card).unwrap());

    // A webhook shows no slug and no operator, and is not active until a
    // webhook names it.
    let before = card(w.ilya, author).unwrap();
    assert_eq!(before["kind"], "webhook");
    assert_eq!(before["name"], "Deploys");
    assert!(before["slug"].is_null() && before["operator"].is_null());
    assert_eq!(before["active"], false);

    w.db.execute(
        "INSERT INTO \"Webhooks\" (\"Id\", \"ServerId\", \"ChannelId\", \"AuthorId\", \"Name\", \"SecretHash\", \"CreatedById\", \"CreatedAt\")
         VALUES (?1, ?2, ?3, ?4, 'Deploys', 'h', ?5, ?6)",
        params![Id::random(), w.server, w.general, author, w.maja, crate::values::Timestamp::now()],
    )
    .unwrap();
    assert_eq!(card(w.ilya, author).unwrap()["active"], true);

    // Somebody who is no member of the server, a person, and an id that is
    // nothing at all, are answered alike.
    let stranger = w.user("stranger");
    assert!(card(stranger, author).is_none());
    assert!(card(w.ilya, w.jo).is_none());
    assert!(card(w.ilya, Id::random()).is_none());

    // Disabled or not, a member of the server sees it; the card outlives the
    // webhook for the messages it left.
    w.db.execute("DELETE FROM \"Webhooks\"", []).unwrap();
    assert_eq!(card(w.nils, author).unwrap()["active"], false);
}

// ---- Posting as an author

fn give_ilya_every_way_of_being_told(w: &World) {
    w.db.execute(
        "INSERT INTO \"UserPreferences\" (\"UserId\", \"DesktopNotifications\", \"MentionPopups\", \"CallRingtone\",
             \"EmailNotifications\", \"PushNotifications\", \"MentionsOnly\", \"MessageSound\", \"JoinLeaveSound\",
             \"AllowDirectMessages\", \"AllowFriendRequests\", \"ShowPresence\", \"DeveloperMode\", \"ReducedMotion\",
             \"MutedChannelIdsJson\", \"VadSensitivity\")
         VALUES (?1, 1, 1, 1, 1, 1, 0, 1, 1, 1, 1, 1, 0, 0, '[]', 60)",
        [w.ilya],
    )
    .unwrap();
    w.db.execute(
        "UPDATE \"Users\" SET \"Email\" = 'ilya@example.test', \"NormalizedEmail\" = 'ILYA@EXAMPLE.TEST',
                \"ProviderVerifiedEmail\" = 'ILYA@EXAMPLE.TEST' WHERE \"Id\" = ?1",
        [w.ilya],
    )
    .unwrap();
}

const CALLS: &str = "@everyone @wszyscy @here @obecni and @ilya, hello";

#[test]
fn a_member_s_post_with_the_same_words_does_tell_people_which_is_what_the_next_tests_leave_out() {
    // The control: without it the tests that count nothing prove nothing.
    let place = Place::new();
    let w = &place.world;
    give_ilya_every_way_of_being_told(w);
    let submission = Submission {
        channel: w.general,
        author: w.maja,
        content: CALLS.to_string(),
        attachments: Vec::new(),
        reply_to: None,
        client_id: None,
        scheduled: None,
        poll: None,
        event: None,
    };

    let Ok(Posted::Stored(stored)) = post::post(&w.db, &messages(), &Unconnected, w.server, &submission) else {
        panic!("the owner's post was refused");
    };

    assert!(stored.message.mentions_everyone);
    assert!(!stored.mentions.is_empty());
    assert!(count(w, "SELECT COUNT(*) FROM \"UserNotifications\" WHERE \"UserId\" = ?1", w.ilya) > 0);
    assert!(count(w, "SELECT COUNT(*) FROM \"NotificationDeliveries\" WHERE \"RecipientId\" = ?1", w.ilya) > 0);
    assert_eq!(count(w, "SELECT COUNT(*) FROM \"ChannelPostTimes\" WHERE \"UserId\" = ?1", w.maja), 1);
    assert_eq!(count(w, "SELECT COUNT(*) FROM \"ChannelReads\" WHERE \"UserId\" = ?1", w.maja), 1);
    assert!(stored.read.is_some());
}

#[test]
fn an_integration_message_calls_on_nobody_and_writes_no_inbox_entry_and_no_delivery() {
    let place = Place::new();
    let w = &place.world;
    give_ilya_every_way_of_being_told(w);
    let author = place.author(Kind::Webhook, "Alarm");

    let stored = place.webhook_says(author, CALLS);

    // The words are kept as they were written, and call on nobody.
    assert_eq!(stored.message.content, CALLS);
    assert!(!stored.message.mentions_everyone && !stored.message.mentions_here);
    assert_eq!(count(w, "SELECT \"GroupMention\" FROM \"Messages\" WHERE \"Id\" = ?1", stored.message.id), 0);
    assert!(stored.mentions.is_empty());
    assert_eq!(total(w, "SELECT COUNT(*) FROM \"UserNotifications\""), 0);
    assert_eq!(total(w, "SELECT COUNT(*) FROM \"NotificationDeliveries\""), 0);
}

#[test]
fn each_group_word_is_plain_text_in_an_integration_message_whatever_it_says() {
    let place = Place::new();
    let author = place.author(Kind::Webhook, "Alarm");
    for word in ["@everyone", "@wszyscy", "@here", "@obecni", "@EVERYONE", "@Wszyscy"] {
        let stored = place.webhook_says(author, &format!("{word} the build is red"));
        assert!(!stored.message.mentions_everyone && !stored.message.mentions_here, "{word}");
        assert_eq!(count(&place.world, "SELECT \"GroupMention\" FROM \"Messages\" WHERE \"Id\" = ?1", stored.message.id), 0, "{word}");
    }
}

#[test]
fn an_integration_message_starts_no_slow_mode_waits_for_none_and_moves_no_read_marker() {
    let place = Place::new();
    let w = &place.world;
    w.db.execute("UPDATE \"Channels\" SET \"SlowModeSeconds\" = 3600 WHERE \"Id\" = ?1", [w.general]).unwrap();
    let author = place.author(Kind::Webhook, "Chatty");
    let earlier = crate::values::Timestamp::now();
    advance_read(&w.db, w.general, w.ilya, earlier).unwrap();

    // Twice, at once, in a channel where a member would wait an hour.
    let first = place.webhook_says(author, "one");
    let second = place.webhook_says(author, "two");

    assert_ne!(first.message.id, second.message.id);
    assert!(first.read.is_none() && second.read.is_none());
    assert_eq!(total(w, "SELECT COUNT(*) FROM \"ChannelPostTimes\""), 0, "no post time for anybody");
    assert_eq!(count(w, "SELECT COUNT(*) FROM \"ChannelReads\" WHERE \"UserId\" = ?1", author), 0);
    let marker: crate::values::Timestamp = w
        .db
        .query_row("SELECT \"LastReadAt\" FROM \"ChannelReads\" WHERE \"UserId\" = ?1", [w.ilya], |row| row.get(0))
        .unwrap();
    assert_eq!(marker, earlier, "nobody's read marker moved");
    assert_eq!(total(w, "SELECT COUNT(*) FROM \"ChannelReads\""), 1);
}

#[test]
fn an_integration_message_is_in_history_in_the_journal_sync_replays_and_in_the_search_index() {
    let place = Place::new();
    let w = &place.world;
    let author = place.author(Kind::Webhook, "Alarm");

    let id = place.webhook_says(author, "a findable gadget").message.id;

    let loaded = dto::load(&w.db, &messages(), &[id], None).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(
        count(w, "SELECT COUNT(*) FROM \"Messages\" WHERE \"Id\" = ?1 AND \"IntegrationKind\" = 1", id),
        1
    );
    // The journal a client replays after a dropped connection (kind 0 is an
    // upsert).
    let journaled: i64 = w
        .db
        .query_row(
            "SELECT COUNT(*) FROM \"MessageChanges\" WHERE \"MessageId\" = ?1 AND \"ChannelId\" = ?2 AND \"Kind\" = 0",
            params![id, w.general],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(journaled, 1);
    let found: Vec<Id> = w
        .db
        .prepare("SELECT \"MessageId\" FROM \"MessageSearch\" WHERE \"MessageSearch\" MATCH 'gadget'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(found, vec![id]);
}

#[test]
fn an_integration_message_leaves_no_post_time_even_for_a_bot_reply_that_names_its_invoker() {
    let place = Place::new();
    let w = &place.world;
    let bot = place.author(Kind::Bot, "Dice");
    post_integration(&w.db, &messages(), w.server, bot, w.general, "4", &Marker::bot(w.ilya, "rzut")).unwrap();
    // What the invoker's own slow-mode time is, is written by the acceptance of
    // the invocation, not by the reply.
    assert_eq!(total(w, "SELECT COUNT(*) FROM \"ChannelPostTimes\""), 0);
}

#[test]
fn what_cannot_be_posted_as_an_integration_is_refused_before_anything_is_written() {
    let place = Place::new();
    let w = &place.world;
    let author = place.author(Kind::Webhook, "Alarm");
    let say = |server: Id, author: Id, channel: Id, text: &str, marker: &Marker| {
        post_integration(&w.db, &messages(), server, author, channel, text, marker)
    };
    let webhook = Marker::webhook();

    // A voice channel, a channel that is not there, another server's.
    for channel in [w.voice, Id::random()] {
        assert!(matches!(say(w.server, author, channel, "x", &webhook), Err(Stop::Refused(Reason::Gone, _))), "{channel}");
    }
    assert!(matches!(say(Id::random(), author, w.general, "x", &webhook), Err(Stop::Refused(Reason::Gone, _))));
    // An account that is not an author row of this server and kind.
    assert!(say(w.server, w.jo, w.general, "x", &webhook).is_err());
    assert!(say(w.server, author, w.general, "x", &Marker::bot(w.jo, "rzut")).is_err());
    // Text that no message may be: nothing, blanks, more than a message holds.
    for text in ["", "   \n ", &"x".repeat(200_000)] {
        assert!(say(w.server, author, w.general, text, &webhook).is_err(), "{}", text.len());
    }
    assert_eq!(total(w, "SELECT COUNT(*) FROM \"Messages\""), 0);
}

// ---- Announcing

#[tokio::test]
async fn an_integration_message_is_published_as_created_with_its_marker_and_is_never_queued_for_a_preview() {
    let place = Place::new();
    let w = &place.world;
    let author = place.author(Kind::Webhook, "Alarm");
    let stored = place.webhook_says(author, "see https://example.test/page now");

    post::announce(&place.state, w.server, author, &stored).await.unwrap();

    let created = place.published("MessageCreated");
    assert_eq!(created.len(), 1);
    assert_eq!(created[0]["id"], stored.message.id.to_string());
    assert_eq!(created[0]["integration"], json!({ "kind": "webhook", "invoker": null, "command": null }));
    assert!(place.published("ChannelReadChanged").is_empty(), "no read marker moved");
    let queued = tokio::time::timeout(Duration::from_millis(150), place.state.previews().next()).await;
    assert!(queued.is_err(), "a marked message is not unfurled: {queued:?}");
}

#[tokio::test]
async fn a_member_s_message_with_a_link_is_queued_for_a_preview_by_the_same_announce() {
    // The control of the test before.
    let place = Place::new();
    let w = &place.world;
    let submission = Submission {
        channel: w.general,
        author: w.ilya,
        content: "see https://example.test/page now".to_string(),
        attachments: Vec::new(),
        reply_to: None,
        client_id: None,
        scheduled: None,
        poll: None,
        event: None,
    };
    let Ok(Posted::Stored(stored)) = post::post(&w.db, &messages(), &Unconnected, w.server, &submission) else {
        panic!("the post was refused");
    };

    post::announce(&place.state, w.server, w.ilya, &stored).await.unwrap();

    let queued = tokio::time::timeout(Duration::from_secs(5), place.state.previews().next()).await.unwrap();
    assert_eq!(queued.message, stored.message.id);
    assert!(place.published("MessageCreated")[0]["integration"].is_null());
}

// ---- What a message shows

#[test]
fn a_webhook_message_carries_its_kind_and_no_invoker_and_a_member_s_message_carries_null() {
    let place = Place::new();
    let w = &place.world;
    let author = place.author(Kind::Webhook, "Alarm");
    let hook = place.webhook_says(author, "built").message;
    let member = {
        let submission = Submission {
            channel: w.general,
            author: w.ilya,
            content: "hi".to_string(),
            attachments: Vec::new(),
            reply_to: None,
            client_id: None,
            scheduled: None,
            poll: None,
            event: None,
        };
        let Ok(Posted::Stored(stored)) = post::post(&w.db, &messages(), &Unconnected, w.server, &submission) else {
            panic!("the post was refused");
        };
        stored.message
    };

    let hook = serde_json::to_value(&hook).unwrap();
    let member = serde_json::to_value(&member).unwrap();

    assert_eq!(hook["integration"], json!({ "kind": "webhook", "invoker": null, "command": null }));
    assert_eq!(hook["author"]["origin"], "webhook");
    assert_eq!(hook["author"]["displayName"], "Alarm");
    assert!(member.as_object().unwrap().contains_key("integration"));
    assert!(member["integration"].is_null());
}

#[test]
fn a_bot_reply_names_its_invoker_as_they_are_called_when_it_is_read_and_null_once_they_are_gone() {
    let place = Place::new();
    let w = &place.world;
    let bot = place.author(Kind::Bot, "Dice");
    let id = post_integration(&w.db, &messages(), w.server, bot, w.general, "2d6 = 7", &Marker::bot(w.ilya, "rzut"))
        .unwrap()
        .message
        .id;
    let read = || serde_json::to_value(&dto::load(&w.db, &messages(), &[id], None).unwrap()[0]).unwrap();

    assert_eq!(
        read()["integration"],
        json!({ "kind": "bot", "invoker": { "id": w.ilya.to_string(), "displayName": "ilya Display" }, "command": "rzut" })
    );
    assert_eq!(read()["author"]["origin"], "bot");

    // A new name is the one shown.
    w.db.execute("UPDATE \"Users\" SET \"DisplayName\" = 'Ilya K.' WHERE \"Id\" = ?1", [w.ilya]).unwrap();
    assert_eq!(read()["integration"]["invoker"]["displayName"], "Ilya K.");

    // The account goes: the reply stays, the marker still says it is a bot's
    // and which command it answers, and names nobody.
    w.db.execute("DELETE FROM \"Users\" WHERE \"Id\" = ?1", [w.ilya]).unwrap();
    assert_eq!(read()["integration"], json!({ "kind": "bot", "invoker": null, "command": "rzut" }));
}

#[test]
fn the_quote_of_a_reply_to_an_integration_message_reads_like_any_other() {
    let place = Place::new();
    let w = &place.world;
    let author = place.author(Kind::Webhook, "Alarm");
    let hook = place.webhook_says(author, "build 42 failed").message.id;

    let quotes = dto::references(&w.db, &messages(), &[hook]).unwrap();

    assert_eq!(quotes[0].author_name, "Alarm");
    assert_eq!(quotes[0].preview, "build 42 failed");
}

// ---- Editing and deleting

#[tokio::test]
async fn nobody_edits_a_marked_message_whatever_they_hold_and_a_moderator_still_deletes_it() {
    let place = Place::new();
    let w = &place.world;
    let author = place.author(Kind::Webhook, "Alarm");
    let id = place.webhook_says(author, "original").message.id;

    // Members, the moderator and the owner, who holds everything.
    for user in [w.ilya, w.ada, w.maja] {
        assert_eq!(place.edit(user, id).await, StatusCode::NOT_FOUND, "{user}");
    }
    assert_eq!(content_of(w, id), "original");

    // Even a marked message that has a member for its author, which no route
    // makes: the marker is what refuses, not whose it is.
    let theirs = {
        let submission = Submission {
            channel: w.general,
            author: w.ilya,
            content: "mine".to_string(),
            attachments: Vec::new(),
            reply_to: None,
            client_id: None,
            scheduled: None,
            poll: None,
            event: None,
        };
        let Ok(Posted::Stored(stored)) = post::post(&w.db, &messages(), &Unconnected, w.server, &submission) else {
            panic!("the post was refused");
        };
        stored.message.id
    };
    assert_eq!(place.edit(w.ilya, theirs).await, StatusCode::OK, "an unmarked one is edited by its author");
    w.db.execute("UPDATE \"Messages\" SET \"IntegrationKind\" = 1 WHERE \"Id\" = ?1", [theirs]).unwrap();
    assert_eq!(place.edit(w.ilya, theirs).await, StatusCode::NOT_FOUND);
    assert_eq!(content_of(w, theirs), "rewritten");

    // Delete is as it was: a member without the permission is refused, and
    // whoever manages messages removes it.
    assert_eq!(place.delete(w.nils, id).await, StatusCode::NOT_FOUND);
    assert_eq!(place.delete(w.ada, id).await, StatusCode::NO_CONTENT);
    assert_eq!(count(w, "SELECT COUNT(*) FROM \"Messages\" WHERE \"Id\" = ?1", id), 0);
    assert_eq!(place.published("MessageDeleted").len(), 1);
}
