//! Bots that play in voice channels (`sdk/BOT-CONTRACT.md`, section 5, *Playing
//! in a voice channel*): who lets one in, what the room is shown of it, what a
//! moderator does to it, what ends it, and the connection its sound goes over.
//!
//! The media server is [`FakeMedia`]: it keeps what it is fed and plays none of
//! it until a test says so. The real one is tested in `media/tests/source.rs`.
//! The timings are shortened through `Testing__BotVoiceTicketMs`,
//! `Testing__BotVoiceEmptyMs` and `Testing__BotVoiceCallMs`.

use std::time::{Duration, Instant};

use http::Method;
use rusqlite::params;
use serde_json::{Value, json};
use stellarr_api::values::Id;

use crate::support::{BotClient, FakeMedia, Fed, Person, Response, SOUND, until, upgrade_at};
use crate::voice::{
    CONNECT, MODERATE_MEMBERS, Peer, QUIET, Rig, VIEW_CHANNEL, add_channel, add_server, in_room, muted_of,
    occupants_of, signal,
};

const PLAYS: &[&str] = &["commands.respond", "voice.play"];
const OPERATOR_URL: &str = "https://music.example";
/// Ten seconds of sound, which is what the instance takes ahead.
const FULL: usize = 500;

fn title(slug: &str) -> String {
    let (first, rest) = slug.split_at(1);
    first.to_uppercase() + rest
}

fn manifest(slug: &str, version: &str, permissions: &[&str]) -> String {
    json!({
        "protocol": 1, "id": slug, "version": version, "name": title(slug),
        "description": "Plays music in a voice channel.",
        "author": { "name": "Music Club", "url": OPERATOR_URL },
        "permissions": permissions,
        "commands": [{ "name": "play", "description": "Play something.", "options": [] }]
    })
    .to_string()
}

fn operator(name: &str) -> Value {
    json!({ "name": name, "url": OPERATOR_URL })
}

/// A packet of 20 ms, one frame, as Opus writes it; `n` tells it from others.
fn packet(n: usize) -> Vec<u8> {
    let mut packet = vec![0xfc];
    packet.extend((n as u32).to_be_bytes());
    packet
}

/// The packets as one message has them.
fn message<'a>(packets: impl IntoIterator<Item = &'a Vec<u8>>) -> Vec<u8> {
    let mut bytes = Vec::new();
    for packet in packets {
        bytes.extend(u16::try_from(packet.len()).unwrap().to_be_bytes());
        bytes.extend(packet);
    }
    bytes
}

fn packets(range: std::ops::Range<usize>) -> Vec<Vec<u8>> {
    range.map(packet).collect()
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_else(|| panic!("no {name}: {value}"))
}

fn keys(value: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = value.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    keys
}

/// A bot admitted, installed on the instance's server for its text channel, and
/// its worker.
struct Dj {
    app: String,
    token: String,
    installation: String,
    author: String,
    bot: BotClient,
}

/// A bot that plays: its session and the ticket to its sound connection.
struct Session {
    id: String,
    ticket: String,
}

struct Scene {
    rig: Rig,
}

impl std::ops::Deref for Scene {
    type Target = Rig;
    fn deref(&self) -> &Rig {
        &self.rig
    }
}

impl Scene {
    async fn new() -> Scene {
        Scene::with(&[]).await
    }

    async fn with(extra: &[(&str, &str)]) -> Scene {
        let mut variables = vec![("Testing__BotInvocationRate", "1000"), ("Testing__BotSupersedeGuardMs", "20")];
        variables.extend_from_slice(extra);
        Scene { rig: Rig::start_with(&variables).await }
    }

    async fn dj(&self, slug: &str) -> Dj {
        self.bot(slug, PLAYS).await
    }

    async fn bot(&self, slug: &str, permissions: &[&str]) -> Dj {
        let body = json!({ "manifest": manifest(slug, "1.0.0", permissions), "operator": operator("Music Club") });
        let admitted = self.owned(Method::POST, "/api/cockpit/bots", Some(body)).await;
        let app = text(&admitted["bot"], "id").to_string();
        let token = text(&admitted, "token").to_string();
        let bot = BotClient::connect(self.server.address(), &token).await;
        let body = json!({ "channelIds": [self.general] });
        let installed = self.owned(Method::POST, &format!("/api/admin/bots/{app}/install"), Some(body)).await;
        let installation = text(&installed["installation"], "id").to_string();
        let author: Id = self
            .db()
            .query_row(
                "SELECT \"AuthorId\" FROM \"BotInstallations\" WHERE \"Id\" = ?1",
                [Id::parse(&installation)],
                |row| row.get(0),
            )
            .unwrap();
        Dj { app, token, installation, author: author.to_string(), bot }
    }

    /// A request of the instance's owner, who owns the server too, that must
    /// succeed.
    async fn owned(&self, method: Method, path: &str, body: Option<Value>) -> Value {
        let response = self.call(&self.owner, method, path, body).await;
        assert!(response.status.is_success(), "{path}: {} {}", response.status, response.text());
        if response.text().is_empty() { Value::Null } else { response.json() }
    }

    /// A person who sits in the room.
    async fn seated(&self, name: &str, room: Id) -> (Person, Peer) {
        let person = self.person(name).await;
        let mut peer = self.connect(&person).await;
        peer.join(room).await;
        (person, peer)
    }

    /// Runs the bot's command as `who`, in the text channel: the frame its
    /// worker is sent.
    async fn ask(&self, who: &Person, dj: &mut Dj) -> Value {
        let body = json!({
            "installationId": dj.installation, "name": "play", "args": {}, "requestId": Id::random().to_string()
        });
        let path = format!("/api/channels/{}/commands", self.general);
        let answer = self.call(who, Method::POST, &path, Some(body)).await;
        assert_eq!(answer.status, 202, "{}", answer.text());
        dj.bot.frame_of("command.invoke").await
    }

    /// The bot is called by `who` and asks to join: what it is answered.
    async fn joins(&self, who: &Person, dj: &mut Dj) -> Value {
        let call = self.ask(who, dj).await;
        dj.join(text(&call, "interactionId")).await
    }

    /// The bot plays where `who` sits.
    async fn plays(&self, who: &Person, dj: &mut Dj) -> Session {
        session_of(&self.joins(who, dj).await)
    }

    async fn sound(&self, session: &Session) -> BotClient {
        BotClient::sound(self.server.address(), &session.ticket).await
    }

    fn member(&self, room: Id, dj: &Dj) -> String {
        format!("/api/admin/channels/{room}/members/{}", dj.author)
    }

    async fn mutes(&self, who: &Person, method: Method, room: Id, dj: &Dj) -> Response {
        self.call(who, method, &format!("/api/admin/channels/{room}/bots/{}/mute", dj.author), None).await
    }

    /// The lines of the audit about bots in voice channels.
    fn audit(&self) -> Vec<(String, String, Value)> {
        let db = self.db();
        let mut statement = db
            .prepare(
                "SELECT \"Action\", \"Summary\", \"ChangesJson\" FROM \"ServerAuditEntries\"
                 WHERE \"TargetType\" = 'bot' AND (\"Action\" = 'bot.play' OR \"Action\" LIKE 'voice.%')
                 ORDER BY \"CreatedAt\", rowid",
            )
            .unwrap();
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get::<_, String>(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .map(|(action, summary, changes)| (action, summary, serde_json::from_str(&changes).unwrap()))
            .collect()
    }

    /// Waits until the media server has no source and the room shows only
    /// `people`.
    async fn is_over(&self, room: Id, people: &[&str]) {
        until(|| self.media.sources().is_empty()).await;
        self.occupants_become(room, people).await;
    }
}

fn session_of(joined: &Value) -> Session {
    assert_eq!(joined["type"], "voice.joined", "{joined}");
    Session {
        id: text(joined, "sessionId").to_string(),
        ticket: text(joined, "ticket").to_string(),
    }
}

impl Dj {
    async fn join(&mut self, interaction: &str) -> Value {
        self.bot.send(&json!({ "type": "voice.join", "interactionId": interaction })).await;
        self.bot
            .frame_where(|frame| {
                matches!(frame["type"].as_str(), Some("voice.joined" | "voice.error")) && frame["interactionId"] == interaction
            })
            .await
    }

    async fn says(&mut self, kind: &str, session: &str) {
        self.bot.send(&json!({ "type": kind, "sessionId": session })).await;
    }

    async fn shows(&mut self, session: &str, playing: Value) {
        self.bot.send(&json!({ "type": "voice.now", "sessionId": session, "text": playing })).await;
    }

    /// Asks for another ticket to the sound connection of the session.
    async fn resumes(&mut self, session: &mut Session) {
        self.says("voice.resume", &session.id).await;
        session.ticket = text(&self.bot.frame_of("voice.ticket").await, "ticket").to_string();
    }

    /// `voice.left` of the session, with its reason.
    async fn left(&mut self, session: &Session) -> String {
        let left = self.bot.frame_of("voice.left").await;
        assert_eq!(keys(&left), ["reason", "sessionId", "type"]);
        assert_eq!(left["sessionId"], session.id);
        text(&left, "reason").to_string()
    }
}

fn code_of(answer: &Value) -> &str {
    assert_eq!(answer["type"], "voice.error", "{answer}");
    text(answer, "code")
}

/// The bot in a snapshot of a room.
fn bot_in<'a>(snapshot: &'a Value, author: &str) -> &'a Value {
    let all = snapshot["participants"].as_array().unwrap();
    all.iter().find(|one| one["userId"] == author).unwrap_or(&Value::Null)
}

/// The next `buffer` that says `received`.
async fn received(sound: &mut BotClient, count: u64) -> Value {
    sound.frame_where(|told| told["type"] == "buffer" && told["received"] == count).await
}

// ---------------------------------------------------------------------------
// Coming

#[tokio::test]
async fn a_bot_comes_to_the_channel_of_the_member_who_called_it_and_the_room_is_shown_it() {
    let s = Scene::new().await;
    let (maja, _maja_peer) = s.seated("maja", s.salon).await;
    let jonas = s.person("jonas").await;
    let mut observer = s.connect(&jonas).await;
    let mut dj = s.dj("juke").await;
    assert_eq!(dj.bot.ready()["features"], json!(["messages.send", "conversations", "voice.play"]));

    let call = s.ask(&maja, &mut dj).await;
    assert_eq!(call["voice"], json!({ "channelId": s.salon }));
    let joined = dj.join(text(&call, "interactionId")).await;

    let session = session_of(&joined);
    assert_eq!(
        joined,
        json!({
            "type": "voice.joined", "interactionId": call["interactionId"], "sessionId": session.id,
            "installationId": dj.installation, "channelId": s.salon, "ticket": session.ticket, "listeners": 1
        })
    );
    // The media server has a source of the bot's account, and no session.
    let source = &s.media.sources()[&s.media.source().await];
    assert_eq!((&source.room, &source.user, source.muted), (&s.salon.to_string(), &dj.author, false));
    assert_eq!(s.media.count("POST", "/v1/sessions"), 0);

    // It comes after the people, who are shown as they always were.
    let shown = observer.next_where("VoiceParticipantChanged", |room| occupants_of(room).len() == 2).await;
    assert_eq!(shown["channelId"], json!(s.salon));
    let person = json!({ "userId": maja.id, "displayName": "Maja", "muted": false, "sharing": false, "camera": false });
    let bot = json!({
        "userId": dj.author, "displayName": "Juke", "muted": false, "sharing": false, "camera": false,
        "bot": true, "playing": false, "nowPlaying": null
    });
    assert_eq!(shown["participants"], json!([person, bot]));
    // Whoever loads the client later is told the same.
    let boot = s.owned(Method::GET, "/api/bootstrap", None).await;
    assert_eq!(boot["voice"][s.salon.to_string()], json!([person, bot]));

    assert_eq!(
        s.audit(),
        [(
            "bot.play".to_string(),
            "Maja called the bot Juke into #voice".to_string(),
            json!([{ "field": "channel", "to": "voice" }])
        )]
    );

    // The bot leaves by itself.
    dj.says("voice.leave", &session.id).await;
    assert_eq!(dj.left(&session).await, "left");
    s.is_over(s.salon, &[&maja.id]).await;
    dj.says("voice.leave", &session.id).await;
    assert_eq!(dj.left(&session).await, "left", "said again for one that is over");
}

#[tokio::test]
async fn an_invocation_says_where_the_member_sits_only_to_a_bot_that_may_play_there() {
    let s = Scene::new().await;
    let (maja, mut peer) = s.seated("maja", s.salon).await;
    let (elsewhere, foreign) = add_server(&s.db(), &maja.id);
    let mut dj = s.bot("juke", &["commands.respond", "mentions.respond", "voice.play"]).await;
    let mut other = s.bot("dice", &["commands.respond", "mentions.respond"]).await;

    // Another bot is not told, and may not come.
    let call = s.ask(&maja, &mut other).await;
    assert!(call.get("voice").is_none(), "{call}");
    assert_eq!(code_of(&other.join(text(&call, "interactionId")).await), "not_permitted");

    // A mention says it as a command does.
    let path = format!("/api/channels/{}/messages", s.general);
    let sent = s.call(&maja, Method::POST, &path, Some(json!({ "content": "@juke @dice play something" }))).await;
    assert_eq!(sent.status, 201, "{}", sent.text());
    let mention = dj.bot.frame_of("message.invoke").await;
    assert_eq!(mention["voice"], json!({ "channelId": s.salon }));
    assert!(other.bot.frame_of("message.invoke").await.get("voice").is_none());

    // Who sits on another server, or nowhere, sits nowhere for this one.
    drop(peer);
    let mut there = s.connect_to(&format!("?serverId={elsewhere}"), &maja).await;
    there.join(foreign).await;
    let call = s.ask(&maja, &mut dj).await;
    assert_eq!((call.get("voice"), call["voice"].is_null()), (Some(&Value::Null), true));
    assert_eq!(code_of(&dj.join(text(&call, "interactionId")).await), "not_in_voice");
    there.leave().await;
    assert_eq!(code_of(&s.joins(&maja, &mut dj).await), "not_in_voice");

    // Where they sit counts when the bot asks, not when they called.
    let call = s.ask(&maja, &mut dj).await;
    peer = s.connect(&maja).await;
    peer.join(s.night).await;
    let joined = dj.join(text(&call, "interactionId")).await;
    assert_eq!(joined["channelId"], json!(s.night), "{joined}");
}

#[tokio::test]
async fn a_bot_needs_a_call_of_its_own_that_is_not_long_over() {
    let s = Scene::with(&[("Testing__BotVoiceCallMs", "400")]).await;
    let (maja, _peer) = s.seated("maja", s.salon).await;
    let mut dj = s.dj("juke").await;
    let mut thief = s.dj("thief").await;

    // The call is somebody else's, or nobody's.
    let call = s.ask(&maja, &mut dj).await;
    let interaction = text(&call, "interactionId").to_string();
    assert_eq!(code_of(&thief.join(&interaction).await), "unknown_interaction");
    assert_eq!(code_of(&thief.join(&Id::random().to_string()).await), "unknown_interaction");
    assert_eq!(code_of(&thief.join("nonsense").await), "unknown_interaction");
    for wrong in [
        json!({ "type": "voice.join" }),
        json!({ "type": "voice.join", "interactionId": 5 }),
        json!({ "type": "voice.join", "interactionId": interaction, "channelId": s.night }),
    ] {
        dj.bot.send(&wrong).await;
        assert_eq!(code_of(&dj.bot.frame_of("voice.error").await), "invalid_frame", "{wrong}");
    }

    // Answered a moment ago is soon enough, and later is not.
    dj.bot.send(&json!({ "type": "interaction.reply", "interactionId": interaction, "text": "On my way" })).await;
    assert_eq!(dj.bot.frame_of("interaction.result").await["interactionId"], interaction);
    let session = session_of(&dj.join(&interaction).await);
    dj.says("voice.leave", &session.id).await;
    dj.left(&session).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(code_of(&dj.join(&interaction).await), "unknown_interaction");

    // One it declined was no call to play.
    let call = s.ask(&maja, &mut dj).await;
    let interaction = text(&call, "interactionId").to_string();
    dj.bot.send(&json!({ "type": "interaction.decline", "interactionId": interaction })).await;
    dj.bot.frame_of("interaction.result").await;
    assert_eq!(code_of(&dj.join(&interaction).await), "unknown_interaction");
    assert!(s.media.sources().is_empty());
}

#[tokio::test]
async fn one_bot_plays_in_a_channel_and_a_bot_in_one_channel() {
    let s = Scene::new().await;
    let (maja, _maja_peer) = s.seated("maja", s.salon).await;
    let (ada, _ada_peer) = s.seated("ada", s.night).await;
    let (mut first, mut second) = (s.dj("juke").await, s.dj("radio").await);
    let session = s.plays(&maja, &mut first).await;

    assert_eq!(code_of(&s.joins(&maja, &mut second).await), "busy");
    assert_eq!(code_of(&s.joins(&ada, &mut first).await), "busy");
    s.plays(&ada, &mut second).await;

    // Asked for again where it plays, it is the same session, with a ticket in
    // place of the last.
    let again = session_of(&s.joins(&maja, &mut first).await);
    assert_eq!(again.id, session.id);
    assert_ne!(again.ticket, session.ticket);
    assert_eq!(refused_sound(&s, Some(&session.ticket)).await, 401);
    s.sound(&again).await;
    assert_eq!(s.media.count("POST", "/v1/sources"), 2);
    assert_eq!(s.audit().len(), 2, "coming again is not news");
}

#[tokio::test]
async fn a_member_calls_a_bot_only_where_they_could_go_themselves_and_not_too_often() {
    let s = Scene::new().await;
    let (maja, _peer) = s.seated("maja", s.salon).await;
    let mut dj = s.dj("juke").await;
    // They sit there, but could not come again: a moderator had moved them.
    s.channel_override(s.base_role(), s.salon, 0, CONNECT);
    for _ in 0..10 {
        assert_eq!(code_of(&s.joins(&maja, &mut dj).await), "not_permitted");
    }
    s.db().execute("DELETE FROM \"PermissionOverrides\"", []).unwrap();

    // Only what could have been is counted, ten times in a minute.
    let mut last = s.plays(&maja, &mut dj).await;
    for _ in 1..10 {
        last = s.plays(&maja, &mut dj).await;
    }
    let refused = s.joins(&maja, &mut dj).await;
    assert_eq!(code_of(&refused), "rate_limited");
    let wait = refused["retryAfterMs"].as_u64().unwrap();
    assert!((1..=60_001).contains(&wait), "{refused}");
    assert_eq!(keys(&refused), ["code", "interactionId", "retryAfterMs", "type"]);
    s.sound(&last).await;
}

#[tokio::test]
async fn a_bot_does_not_come_without_the_media_server_and_leaves_when_it_is_gone() {
    let s = Scene::new().await;
    let (maja, _peer) = s.seated("maja", s.salon).await;
    let mut dj = s.dj("juke").await;
    s.media.set_down(true);
    assert_eq!(code_of(&s.joins(&maja, &mut dj).await), "unavailable");
    s.media.set_down(false);
    assert_eq!(s.audit().len(), 0);

    // The place is free again at once.
    let session = until_joined(&s, &maja, &mut dj).await;
    let mut sound = s.sound(&session).await;
    s.media.drop_source(&s.media.source().await);
    assert_eq!(dj.left(&session).await, "error");
    assert_eq!(sound.close().await, (4000, "error".to_string()));
    s.is_over(s.salon, &[&maja.id]).await;
}

/// Joins as soon as the instance has found the media server again.
async fn until_joined(s: &Scene, who: &Person, dj: &mut Dj) -> Session {
    for _ in 0..50 {
        let answer = s.joins(who, dj).await;
        if answer["type"] == "voice.joined" {
            return session_of(&answer);
        }
        assert_eq!(code_of(&answer), "unavailable");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the media server never came back");
}

// ---------------------------------------------------------------------------
// In the room

#[tokio::test]
async fn a_bot_is_not_one_of_the_people_in_the_room() {
    let s = Scene::new().await;
    s.db().execute("UPDATE \"Channels\" SET \"UserLimit\" = 2 WHERE \"Id\" = ?1", [s.salon]).unwrap();
    let (maja, mut maja_peer) = s.seated("maja", s.salon).await;
    let mut dj = s.dj("juke").await;
    let session = s.plays(&maja, &mut dj).await;

    // It takes no seat of the limit and is no listener.
    let (ada, mut ada_peer) = s.seated("ada", s.salon).await;
    let heard = dj.bot.frame_of("voice.state").await;
    assert_eq!(
        heard,
        json!({
            "type": "voice.state", "sessionId": session.id, "installationId": dj.installation,
            "channelId": s.salon, "listeners": 2, "muted": false
        })
    );
    let ben = s.person("ben").await;
    let mut ben_peer = s.connect(&ben).await;
    ben_peer.refused("JoinVoice", json!([s.salon]), "Voice room is full.").await;

    // Nothing that people send each other goes to it, and a client that takes
    // it for a person loses nothing by trying.
    maja_peer.ok("SendVoiceSignal", json!([signal(s.salon, "state", "{\"muted\":true}", Some(&dj.author))])).await;
    assert!(ada_peer.drain("VoiceSignal").await.is_empty());
    s.occupants_become(s.salon, &[&maja.id, &ada.id, &dj.author]).await;
    let mut told = dj.bot.frames_for(QUIET).await;
    told.retain(|frame| frame["type"] != "revisions.changed");
    assert!(told.is_empty(), "{told:?}");
}

#[tokio::test]
async fn the_room_is_shown_whether_a_bot_plays_and_what() {
    let s = Scene::new().await;
    let (maja, mut peer) = s.seated("maja", s.salon).await;
    let mut dj = s.dj("juke").await;
    let session = s.plays(&maja, &mut dj).await;
    let author = dj.author.clone();
    let shown = |playing: bool, now: Value| {
        let author = author.clone();
        move |room: &Value| bot_in(room, &author)["playing"] == playing && bot_in(room, &author)["nowPlaying"] == now
    };

    dj.shows(&session.id, json!("  Maya Fischer - Low Tide ")).await;
    peer.next_where("VoiceParticipantChanged", shown(false, json!("Maya Fischer - Low Tide"))).await;
    let mut sound = s.sound(&session).await;
    sound.send_binary(&message(&packets(0..50))).await;
    peer.next_where("VoiceParticipantChanged", shown(true, json!("Maya Fischer - Low Tide"))).await;
    // Paused is not playing, and neither is having nothing left.
    sound.send(&json!({ "type": "pause" })).await;
    peer.next_where("VoiceParticipantChanged", shown(false, json!("Maya Fischer - Low Tide"))).await;
    sound.send(&json!({ "type": "resume" })).await;
    peer.next_where("VoiceParticipantChanged", shown(true, json!("Maya Fischer - Low Tide"))).await;
    s.media.plays(&s.media.source().await, 50, 0);
    dj.shows(&session.id, Value::Null).await;
    peer.next_where("VoiceParticipantChanged", shown(false, Value::Null)).await;

    // A bot that changes it all the time has the room told once a second.
    peer.drain("VoiceParticipantChanged").await;
    let begun = Instant::now();
    for n in 0..60 {
        dj.shows(&session.id, json!(format!("Track {n}"))).await;
    }
    peer.next_where("VoiceParticipantChanged", shown(false, json!("Track 59"))).await;
    let seconds = usize::try_from(begun.elapsed().as_secs()).unwrap();
    let told = s.server.events().iter().filter(|event| event.to_string().contains("\"Track ")).count();
    assert!(told <= seconds + 2, "{told} in {seconds} s");

    for wrong in [
        json!({ "type": "voice.now", "sessionId": session.id, "text": "a".repeat(129) }),
        json!({ "type": "voice.now", "sessionId": session.id, "text": "two\nlines" }),
        json!({ "type": "voice.now", "sessionId": session.id, "text": "" }),
        json!({ "type": "voice.now", "sessionId": session.id }),
    ] {
        dj.bot.send(&wrong).await;
        let refused = dj.bot.frame_of("voice.error").await;
        assert_eq!(
            refused,
            json!({ "type": "voice.error", "interactionId": null, "sessionId": session.id, "code": "invalid_frame" })
        );
    }
    // What it plays is in no log.
    assert!(!s.server.log().join("\n").contains("Low Tide"));
    assert!(s.audit().iter().all(|line| !format!("{line:?}").contains("Low Tide")));
}

// ---------------------------------------------------------------------------
// A moderator

#[tokio::test]
async fn a_moderator_removes_a_bot() {
    let s = Scene::new().await;
    let (maja, mut peer) = s.seated("maja", s.salon).await;
    let mut dj = s.dj("juke").await;
    let session = s.plays(&maja, &mut dj).await;
    let mut sound = s.sound(&session).await;

    // Somebody who may not is told so, whatever the room.
    let refused = s.call(&maja, Method::DELETE, &s.member(s.salon, &dj), None).await;
    assert_eq!(refused.status, 403);
    let gone = s.call(&s.owner, Method::DELETE, &s.member(Id::random(), &dj), None).await;
    assert_eq!(gone.status, 404);
    // It is not in that one, which is what was asked for.
    s.owned(Method::DELETE, &s.member(s.night, &dj), None).await;
    assert_eq!(s.media.sources().len(), 1);

    s.owned(Method::DELETE, &s.member(s.salon, &dj), None).await;
    assert_eq!(dj.left(&session).await, "kicked");
    assert_eq!(sound.close().await, (4000, "kicked".to_string()));
    peer.next_where("VoiceParticipantChanged", |room| occupants_of(room) == std::slice::from_ref(&maja.id)).await;
    s.is_over(s.salon, &[&maja.id]).await;
    let audit = s.audit();
    assert_eq!(audit.len(), 2, "{audit:?}");
    assert_eq!(audit[1].0, "voice.disconnect");
    assert_eq!(audit[1].1, "Owner disconnected Juke from #voice");
    assert_eq!(audit[1].2, json!([{ "field": "channel", "from": "voice" }]));

    // Who may moderate need not own the server.
    let ilya = s.person("ilya").await;
    s.give_role(&ilya, "Moderators", 3, MODERATE_MEMBERS | VIEW_CHANNEL);
    let session = s.plays(&maja, &mut dj).await;
    assert_eq!(s.call(&ilya, Method::DELETE, &s.member(s.salon, &dj), None).await.status, 204);
    assert_eq!(dj.left(&session).await, "kicked");
}

#[tokio::test]
async fn a_bot_that_a_moderator_muted_is_muted_until_a_moderator_says_otherwise() {
    let s = Scene::new().await;
    let (maja, mut peer) = s.seated("maja", s.salon).await;
    let mut dj = s.dj("juke").await;
    let session = s.plays(&maja, &mut dj).await;
    let author = dj.author.clone();
    let is = |muted: bool| {
        let author = author.clone();
        move |room: &Value| muted_of(room, &author) == Some(muted)
    };
    let muted_at_media = |media: &FakeMedia| media.sources().values().all(|source| source.muted);

    assert_eq!(s.mutes(&maja, Method::PUT, s.salon, &dj).await.status, 403);
    assert_eq!(s.mutes(&s.owner, Method::PUT, s.night, &dj).await.status, 404, "it does not play there");
    let muted = s.mutes(&s.owner, Method::PUT, s.salon, &dj).await;
    assert_eq!((muted.status.as_u16(), muted.text()), (204, String::new()));
    peer.next_where("VoiceParticipantChanged", is(true)).await;
    let told = dj.bot.frame_of("voice.state").await;
    assert_eq!((&told["sessionId"], &told["muted"]), (&json!(session.id), &json!(true)));
    assert!(muted_at_media(&s.media));

    // Leaving and coming back does not undo it: it is never heard on the way.
    dj.says("voice.leave", &session.id).await;
    dj.left(&session).await;
    s.is_over(s.salon, &[&maja.id]).await;
    let session = s.plays(&maja, &mut dj).await;
    peer.next_where("VoiceParticipantChanged", is(true)).await;
    assert_eq!(dj.bot.frame_of("voice.state").await["muted"], true);
    assert!(muted_at_media(&s.media));

    assert_eq!(s.mutes(&s.owner, Method::DELETE, s.salon, &dj).await.status, 204);
    peer.next_where("VoiceParticipantChanged", is(false)).await;
    let told = dj.bot.frame_of("voice.state").await;
    assert_eq!((&told["sessionId"], &told["muted"]), (&json!(session.id), &json!(false)));
    assert!(!muted_at_media(&s.media));
}

#[tokio::test]
async fn a_moderator_moves_a_bot_and_it_plays_on() {
    let s = Scene::new().await;
    let quiet = add_channel(&s.db(), s.server_id, "quiet", 1, 0);
    let (maja, mut peer) = s.seated("maja", s.salon).await;
    let (ada, _ada_peer) = s.seated("ada", s.night).await;
    let (mut dj, mut other) = (s.dj("juke").await, s.dj("radio").await);
    let session = s.plays(&maja, &mut dj).await;
    let mut sound = s.sound(&session).await;
    sound.send_binary(&message(&packets(0..3))).await;
    let to = |room: Id| Some(json!({ "targetChannelId": room }));

    assert_eq!(s.call(&maja, Method::PATCH, &s.member(s.salon, &dj), to(s.night)).await.status, 403);
    assert_eq!(s.call(&s.owner, Method::PATCH, &s.member(quiet, &dj), to(s.night)).await.status, 409);
    s.owned(Method::PATCH, &s.member(s.salon, &dj), to(s.night)).await;

    let told = dj.bot.frame_where(|frame| frame["type"] == "voice.state" && frame["channelId"] == json!(s.night)).await;
    assert_eq!((&told["sessionId"], &told["listeners"]), (&json!(session.id), &json!(1)));
    peer.next_where("VoiceParticipantChanged", |room| in_room(s.salon)(room) && occupants_of(room).len() == 1).await;
    s.occupants_become(s.night, &[&ada.id, &dj.author]).await;
    // The same source, with all it was given.
    let source = s.media.source().await;
    assert_eq!(s.media.sources()[&source].room, s.night.to_string());
    sound.send_binary(&message(&packets(3..4))).await;
    let fed: Vec<Fed> = packets(0..4).into_iter().map(Fed::Packet).collect();
    assert_eq!(s.media.fed(&source, 4).await, fed);
    let audit = s.audit();
    assert_eq!(audit[1].0, "voice.move");
    assert_eq!(audit[1].1, "Owner moved Juke from #voice to #night-shift");

    // There is one bot in a channel, moved there or not.
    s.plays(&maja, &mut other).await;
    assert_eq!(s.call(&s.owner, Method::PATCH, &s.member(s.salon, &other), to(s.night)).await.status, 409);
    s.owned(Method::PATCH, &s.member(s.salon, &other), to(quiet)).await;
    s.occupants_become(quiet, &[&other.author]).await;
}

// ---------------------------------------------------------------------------
// The end

#[tokio::test]
async fn a_bot_leaves_when_what_let_it_in_is_taken_away() {
    let s = Scene::with(&[("Testing__BotOfflineGraceMs", "20000")]).await;
    let (maja, _peer) = s.seated("maja", s.salon).await;

    // Uninstalled.
    let mut dj = s.dj("juke").await;
    let session = s.plays(&maja, &mut dj).await;
    let mut sound = s.sound(&session).await;
    s.owned(Method::DELETE, &format!("/api/admin/bots/{}", dj.app), None).await;
    assert_eq!(dj.left(&session).await, "revoked");
    assert_eq!(sound.close().await, (4000, "revoked".to_string()));
    s.is_over(s.salon, &[&maja.id]).await;

    // Disabled in Cockpit, and its credential made anew: the worker's own
    // connection is closed too.
    for (slug, method, path, body) in [
        ("disabled", Method::PATCH, "", Some(json!({ "enabled": false }))),
        ("rotated", Method::POST, "/credential", None),
        ("removed", Method::DELETE, "", None),
    ] {
        let mut dj = s.dj(slug).await;
        let session = s.plays(&maja, &mut dj).await;
        let mut sound = s.sound(&session).await;
        s.owned(method, &format!("/api/cockpit/bots/{}{path}", dj.app), body).await;
        assert_eq!(sound.close().await, (4000, "revoked".to_string()), "{slug}");
        s.is_over(s.salon, &[&maja.id]).await;
    }

    // Another operator, whom the server's owner has not accepted.
    let mut dj = s.dj("moved").await;
    let session = s.plays(&maja, &mut dj).await;
    let mut sound = s.sound(&session).await;
    let body = json!({ "operator": operator("Somebody Else") });
    s.owned(Method::PATCH, &format!("/api/cockpit/bots/{}", dj.app), Some(body)).await;
    assert_eq!(sound.close().await, (4000, "revoked".to_string()));
    s.is_over(s.salon, &[&maja.id]).await;

    // A revision without the permission counts as soon as it is approved.
    let mut dj = s.dj("quieter").await;
    let session = s.plays(&maja, &mut dj).await;
    let approve = |slug: &str, version: &str, permissions: &[&str]| Some(json!({ "manifest": manifest(slug, version, permissions) }));
    let revisions = format!("/api/cockpit/bots/{}/revisions", dj.app);
    s.owned(Method::POST, &revisions, approve("quieter", "1.1.0", &["commands.respond"])).await;
    assert_eq!(dj.left(&session).await, "revoked");
    assert_eq!(code_of(&s.joins(&maja, &mut dj).await), "not_permitted");

    // One that keeps it changes nothing until the server's owner accepts it,
    // and then the bot has to be called again.
    let mut dj = s.dj("newer").await;
    let session = s.plays(&maja, &mut dj).await;
    let revisions = format!("/api/cockpit/bots/{}/revisions", dj.app);
    s.owned(Method::POST, &revisions, approve("newer", "1.1.0", &["commands.respond", "voice.play", "messages.send"])).await;
    let told = dj.bot.frames_for(QUIET).await;
    assert!(told.iter().all(|frame| frame["type"] != "voice.left"), "{told:?}");
    s.owned(Method::POST, &format!("/api/admin/bots/{}/accept", dj.app), Some(json!({ "version": "1.1.0" }))).await;
    assert_eq!(dj.left(&session).await, "revoked");
    s.is_over(s.salon, &[&maja.id]).await;
    s.plays(&maja, &mut dj).await;
}

#[tokio::test]
async fn a_bot_leaves_a_channel_that_is_deleted() {
    let s = Scene::new().await;
    let (maja, _peer) = s.seated("maja", s.night).await;
    let mut dj = s.dj("juke").await;
    let session = s.plays(&maja, &mut dj).await;

    s.owned(Method::DELETE, &format!("/api/admin/channels/{}", s.night), None).await;

    assert_eq!(dj.left(&session).await, "revoked");
    until(|| s.media.sources().is_empty()).await;
}

#[tokio::test]
async fn a_bot_leaves_when_nobody_has_listened_for_a_while() {
    let s = Scene::with(&[("Testing__BotVoiceEmptyMs", "1500")]).await;
    let (maja, mut peer) = s.seated("maja", s.salon).await;
    let mut dj = s.dj("juke").await;
    let session = s.plays(&maja, &mut dj).await;

    // Somebody who is back in time keeps it.
    peer.leave().await;
    assert_eq!(dj.bot.frame_of("voice.state").await["listeners"], 0);
    tokio::time::sleep(Duration::from_millis(700)).await;
    peer.join(s.salon).await;
    assert_eq!(dj.bot.frame_of("voice.state").await["listeners"], 1);
    tokio::time::sleep(Duration::from_millis(1300)).await;
    assert_eq!(s.media.sources().len(), 1);

    let begun = Instant::now();
    peer.leave().await;
    assert_eq!(dj.left(&session).await, "empty");
    assert!(begun.elapsed() >= Duration::from_millis(1500), "{:?}", begun.elapsed());
    s.is_over(s.salon, &[]).await;
}

#[tokio::test]
async fn a_bot_whose_worker_lost_its_connection_plays_on_for_a_while() {
    let s = Scene::with(&[("Testing__BotOfflineGraceMs", "1200")]).await;
    let (maja, _peer) = s.seated("maja", s.salon).await;
    let mut dj = s.dj("juke").await;
    let session = s.plays(&maja, &mut dj).await;
    let mut sound = s.sound(&session).await;

    // Back in time, it is told where it plays and goes on.
    dj.bot.hang_up().await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut bot = BotClient::connect(s.server.address(), &dj.token).await;
    let told = bot.frame_of("voice.state").await;
    assert_eq!(
        (&told["sessionId"], &told["installationId"], &told["channelId"], &told["listeners"]),
        (&json!(session.id), &json!(dj.installation), &json!(s.salon), &json!(1))
    );
    // So it does when a second worker takes the place of the first, once that
    // has stood for the guard.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut newer = BotClient::connect(s.server.address(), &dj.token).await;
    assert_eq!(bot.close().await.0, 4001);
    assert_eq!(newer.frame_of("voice.state").await["sessionId"], session.id);
    tokio::time::sleep(Duration::from_millis(1400)).await;
    sound.send_binary(&message(&packets(0..1))).await;
    received(&mut sound, 1).await;

    newer.hang_up().await;
    assert_eq!(sound.close().await, (4000, "error".to_string()));
    s.is_over(s.salon, &[&maja.id]).await;
}

// ---------------------------------------------------------------------------
// The sound

/// The status an upgrade of the sound connection is refused with.
async fn refused_sound(s: &Scene, ticket: Option<&str>) -> u16 {
    let (path, protocol) = SOUND;
    let bearer = format!("Bearer {}", ticket.unwrap_or_default());
    let mut headers = vec![("Sec-WebSocket-Protocol", protocol)];
    if ticket.is_some() {
        headers.push(("Authorization", &bearer));
    }
    let (answer, _stream) = upgrade_at(s.server.address(), path, &headers).await;
    if answer.status == 401 {
        assert_eq!(answer.header("www-authenticate"), Some("Bearer"));
    }
    answer.status
}

#[tokio::test]
async fn a_ticket_opens_one_sound_connection_for_a_moment() {
    let s = Scene::with(&[("Testing__BotVoiceTicketMs", "400")]).await;
    let (maja, _peer) = s.seated("maja", s.salon).await;
    let mut dj = s.dj("juke").await;
    let session = s.plays(&maja, &mut dj).await;

    assert_eq!(refused_sound(&s, None).await, 401);
    assert_eq!(refused_sound(&s, Some("nonsense")).await, 401);
    assert_eq!(refused_sound(&s, Some(&dj.token)).await, 401, "the bot's credential is no ticket");
    let bearer = format!("Bearer {}", session.ticket);
    let headers = [("Authorization", bearer.as_str()), ("Sec-WebSocket-Protocol", "stellarr.bot.v1")];
    let (wrong, _stream) = upgrade_at(s.server.address(), SOUND.0, &headers).await;
    assert_eq!(wrong.status, 400);

    let mut sound = s.sound(&session).await;
    assert_eq!(
        sound.frame().await,
        json!({ "type": "buffer", "ms": 0, "received": 0, "ended": 0 })
    );
    assert_eq!(refused_sound(&s, Some(&session.ticket)).await, 401, "it was used");

    // Another is asked for, and takes the place of the connection.
    dj.says("voice.resume", &session.id).await;
    let ticket = dj.bot.frame_of("voice.ticket").await;
    assert_eq!(keys(&ticket), ["sessionId", "ticket", "type"]);
    let next = Session { id: session.id.clone(), ticket: text(&ticket, "ticket").to_string() };
    let mut newer = s.sound(&next).await;
    assert_eq!(sound.close().await, (4001, "superseded".to_string()));
    newer.send_binary(&message(&packets(0..1))).await;
    received(&mut newer, 1).await;

    dj.says("voice.resume", &session.id).await;
    let late = text(&dj.bot.frame_of("voice.ticket").await, "ticket").to_string();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(refused_sound(&s, Some(&late)).await, 401, "it was too late");

    // There is none for a session that is over, or that is another's.
    let mut thief = s.dj("thief").await;
    thief.says("voice.resume", &session.id).await;
    thief.left(&session).await;
    thief.says("voice.leave", &session.id).await;
    thief.left(&session).await;
    thief.shows(&session.id, json!("Mine now")).await;
    received(&mut newer, 1).await;
    dj.says("voice.leave", &session.id).await;
    dj.left(&session).await;
    dj.says("voice.resume", &session.id).await;
    assert_eq!(dj.left(&session).await, "error");
}

#[tokio::test]
async fn what_a_bot_sends_reaches_the_media_server_in_order_and_it_is_told_how_far_it_is_ahead() {
    let s = Scene::new().await;
    let (maja, _peer) = s.seated("maja", s.salon).await;
    let mut dj = s.dj("juke").await;
    let session = s.plays(&maja, &mut dj).await;
    let mut sound = s.sound(&session).await;
    let source = s.media.source().await;

    sound.send_binary(&message(&packets(0..60))).await;
    sound.send(&json!({ "type": "pause" })).await;
    sound.send(&json!({ "type": "resume" })).await;
    sound.send(&json!({ "type": "end" })).await;
    sound.send_binary(&message(&packets(60..61))).await;

    let mut fed: Vec<Fed> = packets(0..60).into_iter().map(Fed::Packet).collect();
    fed.extend([Fed::Pause, Fed::Resume, Fed::End, Fed::Packet(packet(60))]);
    assert_eq!(s.media.fed(&source, 64).await, fed);
    // Packets and commands are counted, and what is left lasts 20 ms each.
    assert_eq!(received(&mut sound, 64).await, json!({ "type": "buffer", "ms": 1220, "received": 64, "ended": 0 }));

    s.media.plays(&source, 50, 0);
    let told = sound.frame_where(|told| told["ms"] == 220).await;
    assert_eq!(told, json!({ "type": "buffer", "ms": 220, "received": 64, "ended": 0 }));
    // The end is said when it is reached, and only for an end.
    s.media.plays(&source, 11, 1);
    assert_eq!(sound.frame_of("drained").await, json!({ "type": "drained", "ended": 1 }));
    let told = sound.frame_where(|told| told["ended"] == 1 && told["type"] == "buffer").await;
    assert_eq!(told["ms"], 20);
    s.media.plays(&source, 1, 0);
    sound.frame_where(|told| told["ms"] == 0 && told["ended"] == 1).await;
    let later = sound.frames_for(QUIET).await;
    assert!(later.iter().all(|told| told["type"] == "buffer"), "{later:?}");

    // A flush is passed on, and the media server says what it dropped.
    sound.send_binary(&message(&packets(61..71))).await;
    sound.send(&json!({ "type": "flush" })).await;
    assert_eq!(s.media.fed(&source, 75).await.last(), Some(&Fed::Flush));
    s.media.plays(&source, 10, 0);
    sound.frame_where(|told| told["ms"] == 0 && told["received"] == 75).await;
}

#[tokio::test]
async fn a_bot_that_is_ten_seconds_ahead_is_not_read_until_there_is_room() {
    let s = Scene::new().await;
    let (maja, _peer) = s.seated("maja", s.salon).await;
    let mut dj = s.dj("juke").await;
    let session = s.plays(&maja, &mut dj).await;
    let mut sound = s.sound(&session).await;
    let source = s.media.source().await;

    for n in 0..12 {
        sound.send_binary(&message(&packets(n * 50..(n + 1) * 50))).await;
    }
    // The tenth message fills it. The one after it is held, and the last not
    // read.
    let fed = s.media.fed(&source, FULL).await;
    assert_eq!(fed.len(), FULL);
    let full = sound.frame_where(|told| told["ms"] == 10_000 || told["ms"] == 11_000).await;
    assert_eq!(full["type"], "buffer");
    tokio::time::sleep(QUIET).await;
    assert_eq!(s.media.fed(&source, FULL).await.len(), FULL, "no more than the media server takes");

    // A moderator does not wait for it.
    let begun = Instant::now();
    assert_eq!(s.mutes(&s.owner, Method::PUT, s.salon, &dj).await.status, 204);
    until(|| s.media.sources()[&source].muted).await;
    assert!(begun.elapsed() < Duration::from_secs(2), "{:?}", begun.elapsed());

    s.media.plays(&source, 30, 0);
    assert_eq!(s.media.fed(&source, FULL + 30).await.len(), FULL + 30);
    s.media.plays(&source, 470, 0);
    let all: Vec<Fed> = packets(0..600).into_iter().map(Fed::Packet).collect();
    assert_eq!(s.media.fed(&source, 600).await, all);
    received(&mut sound, 600).await;
}

#[tokio::test]
async fn sound_that_is_not_what_was_agreed_closes_its_connection_and_harms_nobody() {
    let s = Scene::new().await;
    let (maja, _peer) = s.seated("maja", s.salon).await;
    let mut dj = s.dj("juke").await;
    let mut session = s.plays(&maja, &mut dj).await;
    let source = s.media.source().await;
    let loud = |bytes: usize| {
        let mut packet = vec![0xfc];
        packet.resize(bytes, 0);
        packet
    };
    let mut one_too_many = vec![0xff; 3];
    one_too_many.extend(message(&packets(0..1)));

    let wrong: [(&[u8], &str); 7] = [
        (&[], "a message holds at least one packet"),
        (&[0, 0], "a packet has 1 to 1275 bytes"),
        (&message(&[loud(1276)]), "a packet has 1 to 1275 bytes"),
        (&[0, 5, 0xfc, 1], "the lengths of the packets do not fit the message"),
        (&one_too_many, "the lengths of the packets do not fit the message"),
        // 10 ms, and two frames in one packet.
        (&message(&[vec![0xf4, 1, 2]]), "a packet is one Opus frame of 20 ms"),
        (&message(&[vec![0xfd, 1, 2]]), "a packet is one Opus frame of 20 ms"),
    ];
    for (n, (bytes, reason)) in wrong.into_iter().enumerate() {
        let mut sound = s.sound(&session).await;
        sound.send_binary(bytes).await;
        assert_eq!(sound.close().await, (1002, reason.to_string()), "{n}");
        dj.resumes(&mut session).await;
    }

    // More than 64 KiB in a message.
    let mut sound = s.sound(&session).await;
    sound.send_binary(&message(&vec![loud(1275); 52])).await;
    assert_eq!(sound.close().await.0, 1009);
    dj.resumes(&mut session).await;

    // More than 256 kbit/s, in messages that are each small enough.
    let mut sound = s.sound(&session).await;
    for _ in 0..6 {
        sound.send_binary(&message(&vec![loud(1200); 20])).await;
    }
    assert_eq!(sound.close().await, (1002, "the sound has more than 256 kbit/s".to_string()));
    for unknown in ["{\"type\":\"louder\"}", "{\"type\":5}", "louder", "[]"] {
        dj.resumes(&mut session).await;
        let mut sound = s.sound(&session).await;
        sound.send_text(unknown).await;
        assert_eq!(sound.close().await, (1002, "unknown command".to_string()), "{unknown}");
    }

    // The bot is still there, muted by nobody and with its count kept.
    s.occupants_become(s.salon, &[&maja.id, &dj.author]).await;
    let before = s.media.sources()[&source].fed.len();
    dj.resumes(&mut session).await;
    let mut sound = s.sound(&session).await;
    assert_eq!(sound.frame().await["received"], before);
    sound.send_binary(&message(&packets(0..1))).await;
    assert_eq!(s.media.fed(&source, before + 1).await.last(), Some(&Fed::Packet(packet(0))));
}

#[tokio::test]
async fn a_bot_is_let_in_nowhere_that_a_member_s_own_rights_do_not_reach() {
    let s = Scene::new().await;
    let secret = add_channel(&s.db(), s.server_id, "secret", 1, 0);
    s.channel_override(s.base_role(), secret, 0, VIEW_CHANNEL);
    let (maja, ada) = (s.person("maja").await, s.person("ada").await);
    s.db()
        .execute(
            "INSERT INTO \"MemberPermissionOverrides\" (\"Id\", \"ServerId\", \"TargetType\", \"TargetId\", \"UserId\", \"AllowMask\", \"DenyMask\")
             VALUES (?1, ?2, 0, ?3, ?4, ?5, 0)",
            params![Id::random(), s.server_id, secret, Id::parse(&maja.id), VIEW_CHANNEL],
        )
        .unwrap();
    let mut hidden = s.connect(&maja).await;
    hidden.join(secret).await;
    let mut observer = s.connect(&ada).await;
    let mut dj = s.dj("juke").await;

    let session = s.plays(&maja, &mut dj).await;

    // Whoever does not see the channel does not see the bot in it either.
    hidden.next_where("VoiceParticipantChanged", |room| occupants_of(room).len() == 2).await;
    assert!(observer.drain("VoiceParticipantChanged").await.is_empty());
    let boot = s.call(&ada, Method::GET, "/api/bootstrap", None).await;
    assert!(!boot.text().contains(&dj.author), "{}", boot.text());
    // Nor may somebody act on it who does not.
    let ilya = s.person("ilya").await;
    s.give_role(&ilya, "Moderators", 3, MODERATE_MEMBERS | VIEW_CHANNEL);
    s.base_role_loses(VIEW_CHANNEL);
    assert_eq!(s.call(&ada, Method::DELETE, &s.member(secret, &dj), None).await.status, 404);
    assert_eq!(s.mutes(&ada, Method::PUT, secret, &dj).await.status, 404);
    dj.says("voice.leave", &session.id).await;
    dj.left(&session).await;
}
