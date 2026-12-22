//! Hub payloads are invalidations, so the viewer's own snapshot is fetched,
//! including private signup state and account-wide invitation counts. The
//! one exception is the author's scheduled messages: their events carry the
//! row as the list has it, and the row is taken as it comes.
use crate::{
    INVALID, ResultWire,
    chat_ops::{admin, agenda},
    http::{Api, valid_id},
    social,
};
use serde_json::Value;
use stellarr_cache::Scope;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Changes {
    pub inbox: bool,
    pub account_queue: bool,
    pub events: bool,
    pub commands: bool,
    pub outcome: bool,
    pub emoji: bool,
    pub board: bool,
    pub activity: bool,
}
impl Changes {
    pub(crate) fn all() -> Self {
        Self {
            inbox: true,
            account_queue: true,
            events: true,
            commands: true,
            outcome: true,
            emoji: true,
            board: true,
            activity: true,
        }
    }
    pub(crate) fn record(&mut self, scope: &Scope, name: &str, data: &Value) -> bool {
        let server = || data["serverId"] == scope.server_id;
        let id = |key: &str| data[key].as_str().is_some_and(valid_id);
        match name {
            "NotificationInboxChanged"
                if server() || (id("serverId") && data["global"] == true) =>
            {
                self.inbox = true
            }
            "SoundboardChanged" if server() => self.board = true,
            "VoiceActivityChanged"
                if id("channelId")
                    && data.get("activity").is_some_and(|a| {
                        a.is_null() || a["install"].is_string() && a["name"].is_string()
                    }) =>
            {
                self.activity = true
            }
            "EventChanged" if server() && id("id") => self.events = true,
            "EventSignupChanged" if id("eventId") && id("occurrenceId") => self.events = true,
            "ChannelCommandsChanged" if server() => self.commands = true,
            "CommandFinished" if id("interactionId") && data["channelId"] == scope.channel_id => {
                self.outcome = true
            }
            "EmojiChanged" if data.is_object() && (data.get("serverId").is_none() || server()) => {
                self.emoji = true
            }
            _ => return false,
        }
        true
    }
}

/// The names of the hub's events about the author's scheduled messages.
pub(crate) const QUEUED: [&str; 2] = ["ScheduledMessageChanged", "ScheduledMessageRemoved"];
/// One of the author's scheduled messages as the hub reports it: there as it
/// now is (made, changed or failed), or gone (deleted or sent).
#[derive(Clone, Debug)]
pub enum Queued {
    Changed(Box<agenda::Scheduled>),
    Removed(String),
}
impl Queued {
    /// What a scheduled message's event says, or None for another event
    /// or a row that does not hold together, which the list never takes.
    pub(crate) fn heard(name: &str, data: &Value) -> Option<Self> {
        match name {
            "ScheduledMessageChanged" => {
                let row: agenda::Scheduled = serde_json::from_value(data.clone()).ok()?;
                row.valid().then(|| Self::Changed(Box::new(row)))
            }
            "ScheduledMessageRemoved" => data["id"]
                .as_str()
                .filter(|id| valid_id(id))
                .map(|id| Self::Removed(id.into())),
            _ => None,
        }
    }
    pub fn id(&self) -> &str {
        match self {
            Self::Changed(row) => &row.id,
            Self::Removed(id) => id,
        }
    }
}

/// What the hub says of an event: how it stands for everyone, or the
/// reader's own place in it. A card on screen takes it as it comes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    Event(Box<agenda::Meeting>),
    Signup(agenda::Signup),
}
impl Heard {
    /// None for another event, or for one that does not hold together: the
    /// lists open then are still read again.
    pub(crate) fn of(name: &str, data: &Value) -> Option<Self> {
        match name {
            "EventChanged" => serde_json::from_value(data.clone()).ok().map(Self::Event),
            "EventSignupChanged" => serde_json::from_value(data.clone()).ok().map(Self::Signup),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Inbox(Option<u64>),
    AccountQueue,
    Events,
    Meeting(String),
    People(agenda::events::Version, Option<String>),
    Commands,
    Suggestions(u64),
    Outcome(String),
    Emoji,
    Reactions(String),
    Soundboard,
    Activities(String),
    /// What the instance can send this account outside the app.
    Delivery,
    /// One inbox entry of any server of the account, by its number: what it
    /// tells outside the window.
    Entry(u64),
}
impl Target {
    pub fn affected(&self, c: Changes) -> bool {
        match self {
            Self::Soundboard => c.board,
            Self::Activities(_) => c.activity,
            Self::Inbox(_) => c.inbox,
            Self::AccountQueue => c.account_queue,
            Self::Events | Self::Meeting(_) | Self::People(..) => c.events,
            Self::Commands | Self::Suggestions(_) => c.commands,
            Self::Outcome(_) => c.outcome,
            Self::Emoji | Self::Reactions(_) => c.emoji,
            // Nothing announces it; the settings ask when they open.
            Self::Delivery => false,
            Self::Entry(_) => false,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub user: String,
    pub server: String,
    pub channel: String,
    pub nonce: String,
    pub target: Target,
}
impl Read {
    /// The inbox, the author's scheduled messages, the server's events and
    /// sounds and what the instance can send the account belong to no
    /// channel, so switching channels neither drops their reads nor their
    /// answers. An inbox entry is read on the server it came from, the open
    /// one or not.
    pub(crate) fn matches(&self, s: &Scope) -> bool {
        self.user == s.user_id
            && (matches!(self.target, Target::Entry(_))
                || self.server == s.server_id
                    && (matches!(
                        self.target,
                        Target::Inbox(_)
                            | Target::AccountQueue
                            | Target::Events
                            | Target::Soundboard
                            | Target::Delivery
                    ) || self.channel == s.channel_id))
    }
    pub(crate) async fn fetch(&self, api: &Api, scope: &Scope) -> ResultWire<Page> {
        use Target::*;
        use agenda::{Request as A, events::Action};
        if !self.matches(scope) {
            return Err(INVALID);
        }
        let req = match &self.target {
            Soundboard => return crate::voice::board::load(api).await.map(Page::Soundboard),
            Activities(place) => {
                return crate::chat_ops::activities::catalogue(api, scope, place)
                    .await
                    .map(Page::Activities);
            }
            Delivery => return admin::delivery(api).await.map(Page::Delivery),
            Entry(sequence) => {
                let entry = crate::attention::Entry {
                    server: self.server.clone(),
                    sequence: *sequence,
                };
                return entry.read(api).await.map(Page::News);
            }
            Inbox(before) => A::Inbox(*before),
            AccountQueue => A::AccountQueue,
            Events => A::Events,
            Meeting(id) => A::Calendar(Action::Get(id.clone())),
            People(v, cursor) => A::Calendar(Action::People(v.clone(), cursor.clone())),
            Commands | Suggestions(_) => {
                return admin::execute(api, scope, admin::Request::Commands)
                    .await
                    .map(Page::Admin);
            }
            Outcome(id) => {
                return admin::execute(api, scope, admin::Request::Status(id.clone()))
                    .await
                    .map(Page::Admin);
            }
            Emoji | Reactions(_) => {
                let social::View::Emoji(rows) = social::plan::emoji(api).await? else {
                    return Err(INVALID);
                };
                return Ok(Page::Emoji(rows));
            }
        };
        agenda::execute(api, scope, req).await.map(Page::Agenda)
    }
}
#[derive(Debug)]
pub enum Page {
    Agenda(agenda::View),
    Admin(admin::Panel),
    Emoji(Vec<String>),
    Soundboard(crate::voice::board::Board),
    Activities(crate::chat_ops::activities::Library),
    News(Option<crate::attention::News>),
    Delivery(admin::Delivery),
}

#[test]
fn every_scheduled_event_carries_its_row() {
    use serde_json::json;
    let s = Scope {
        origin: "http://localhost".into(),
        user_id: "me".into(),
        server_id: "here".into(),
        channel_id: "room".into(),
    };
    // The row as the API's list has it, with what the client does not use.
    let row = json!({
        "id":"m","content":"Hi","attachments":[],"replyToMessageId":null,
        "sendAt":"2030-01-01T10:00:00Z","createdAt":"2029-12-31T10:00:00Z",
        "state":"failed","failure":{"code":"no_access"},
        "target":{"kind":"channel","serverId":"other","serverName":"Other",
                  "channelId":"c","channelName":"general"}
    });
    let Some(Queued::Changed(heard)) = Queued::heard("ScheduledMessageChanged", &row) else {
        panic!("the row is taken")
    };
    assert_eq!((heard.id.as_str(), heard.state.as_str()), ("m", "failed"));
    assert_eq!(heard.target.server_name.as_deref(), Some("Other"));
    assert_eq!(
        heard.failure.as_ref().map(|f| f.code.as_str()),
        Some("no_access")
    );
    let gone = Queued::heard("ScheduledMessageRemoved", &json!({"id":"m","sent":true}));
    assert!(matches!(gone, Some(Queued::Removed(id)) if id == "m"));
    // A row that does not hold together, or a bad id, is not taken.
    for (name, data) in [
        ("ScheduledMessageChanged", json!({"id":"m"})),
        ("ScheduledMessageChanged", {
            let mut r = row.clone();
            r["state"] = json!("sent");
            r
        }),
        ("ScheduledMessageChanged", {
            let mut r = row.clone();
            r["target"]["conversationId"] = json!("dm");
            r
        }),
        ("ScheduledMessageRemoved", json!({"id":"","sent":false})),
        ("EventChanged", row.clone()),
    ] {
        assert!(Queued::heard(name, &data).is_none(), "{name} {data}");
    }
    // Neither event marks a list to be read again.
    let mut c = Changes::default();
    for name in QUEUED {
        assert!(!c.record(&s, name, &row));
    }
    assert_eq!(c, Changes::default());
}
#[test]
fn burst_coalesces_and_invites_cross_servers_without_retargeting_reads() {
    use serde_json::json;
    let s = Scope {
        origin: "http://localhost".into(),
        user_id: "me".into(),
        server_id: "here".into(),
        channel_id: "room".into(),
    };
    let mut c = Changes::default();
    for (name, data) in [
        (
            "NotificationInboxChanged",
            json!({"serverId":"other","global":false}),
        ),
        ("EventChanged", json!({"serverId":"other","id":"e"})),
        ("ChannelCommandsChanged", json!({"serverId":"other"})),
        (
            "CommandFinished",
            json!({"channelId":"other","interactionId":"i"}),
        ),
        ("EmojiChanged", json!({"serverId":"other"})),
    ] {
        assert!(!c.record(&s, name, &data));
    }
    assert_eq!(c, Changes::default());
    for (name, data) in [
        (
            "NotificationInboxChanged",
            json!({"serverId":"other","global":true}),
        ),
        (
            "EventSignupChanged",
            json!({"eventId":"e","occurrenceId":"o"}),
        ),
        ("ChannelCommandsChanged", json!({"serverId":"here"})),
        (
            "CommandFinished",
            json!({"channelId":"room","interactionId":"i","outcome":"answered"}),
        ),
        ("EmojiChanged", json!({})),
        ("SoundboardChanged", json!({"serverId":"here"})),
        (
            "VoiceActivityChanged",
            json!({"channelId":"voice","activity":null}),
        ),
    ] {
        for _ in 0..50 {
            assert!(c.record(&s, name, &data));
        }
    }
    // Only a reconnect marks the scheduled lists; their events carry rows.
    assert_eq!(
        c,
        Changes {
            account_queue: false,
            ..Changes::all()
        }
    );
    let mut read = Read {
        user: "me".into(),
        server: "here".into(),
        channel: "room".into(),
        nonce: "menu".into(),
        target: Target::Commands,
    };
    assert!(read.matches(&s));
    read.channel = "other".into();
    assert!(!read.matches(&s));
    read.target = Target::Inbox(None);
    assert!(read.matches(&s));
    read.target = Target::Soundboard;
    assert!(read.matches(&s));
    read.target = Target::AccountQueue;
    assert!(read.matches(&s));
    read.server = "other".into();
    assert!(!read.matches(&s));
    // An entry is read on its own server, never for another account.
    read.target = Target::Entry(7);
    assert!(read.matches(&s));
    read.user = "notme".into();
    assert!(!read.matches(&s));
    read.target = Target::AccountQueue;
    read.server = "here".into();
    assert!(!read.matches(&s));
}
#[test]
fn an_events_change_and_a_place_in_it_reach_the_cards_as_they_are() {
    use serde_json::json;
    let event = json!({
        "id": "e", "serverId": "here", "name": "Gramy", "description": null,
        "place": {"kind": "voice", "channelId": "v"}, "timeZone": "UTC", "repeat": "none",
        "seats": 4, "createdBy": "a", "announceMessageId": "m", "occurrenceId": "o",
        "startsAt": "2026-04-05T18:00:00Z", "endsAt": null, "state": "live",
        "liveSince": "2026-04-05T18:01:00Z", "endedAt": null, "signedUp": 3, "waiting": 0,
        "faces": [], "mine": null, "myPosition": null, "revision": 7,
    });
    let Some(Heard::Event(heard)) = Heard::of("EventChanged", &event) else {
        panic!("the event is taken")
    };
    assert_eq!((heard.revision, heard.signed_up, heard.mine), (7, 3, None));
    let place = json!({
        "eventId": "e", "occurrenceId": "o", "mine": "waiting", "myPosition": 2, "revision": 8,
    });
    let Some(Heard::Signup(heard)) = Heard::of("EventSignupChanged", &place) else {
        panic!("the place is taken")
    };
    assert_eq!(
        (heard.mine.as_str(), heard.my_position),
        ("waiting", Some(2))
    );
    assert_eq!(Heard::of("EventChanged", &json!({"id": "e"})), None);
    assert_eq!(Heard::of("BoardChanged", &event), None);
}
