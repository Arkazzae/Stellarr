//! Hub payloads are invalidations only. Fetch the viewer's own snapshot,
//! including private signup state and account-wide invitation counts.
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
    pub queue: bool,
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
            queue: true,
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
            "ScheduledMessageChanged" if id("id") => {
                self.account_queue = true;
                let target = &data["target"];
                self.queue |= target["kind"] == "conversation"
                    || target["channelId"] == scope.channel_id
                        && (target["serverId"].is_null() || target["serverId"] == scope.server_id);
            }
            "ScheduledMessageRemoved" if id("id") => {
                self.account_queue = true;
                self.queue = true;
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Inbox(Option<u64>),
    Queue,
    AccountQueue,
    Direct(String),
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
}
impl Target {
    pub fn affected(&self, c: Changes) -> bool {
        match self {
            Self::Soundboard => c.board,
            Self::Activities(_) => c.activity,
            Self::Inbox(_) => c.inbox,
            Self::AccountQueue => c.account_queue,
            Self::Queue | Self::Direct(_) => c.queue,
            Self::Events | Self::Meeting(_) | Self::People(..) => c.events,
            Self::Commands | Self::Suggestions(_) => c.commands,
            Self::Outcome(_) => c.outcome,
            Self::Emoji | Self::Reactions(_) => c.emoji,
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
    pub(crate) fn matches(&self, s: &Scope) -> bool {
        self.user == s.user_id
            && self.server == s.server_id
            && (matches!(self.target, Target::Inbox(_)) || self.channel == s.channel_id)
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
            Inbox(before) => A::Inbox(*before),
            Queue => A::Schedule,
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
            Direct(id) if valid_id(id) => {
                return social::plan::rows(api, id).await.map(Page::Direct);
            }
            Direct(_) => return Err(INVALID),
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
    Direct(Vec<agenda::Scheduled>),
    Emoji(Vec<String>),
    Soundboard(crate::voice::board::Board),
    Activities(crate::chat_ops::activities::Library),
}

#[test]
fn every_scheduled_change_reaches_the_account_list() {
    use serde_json::json;
    let s = Scope {
        origin: "http://localhost".into(),
        user_id: "me".into(),
        server_id: "here".into(),
        channel_id: "room".into(),
    };
    let row = |state: &str, channel: &str| json!({"id":"m","state":state,"target":{"kind":"channel","channelId":channel,"serverId":"here"}});
    // Created or edited elsewhere, failed here, deleted, and sent: the
    // author's list hears each one; a channel's own list only its own.
    for (name, data, here) in [
        ("ScheduledMessageChanged", row("pending", "other"), false),
        ("ScheduledMessageChanged", row("failed", "room"), true),
        (
            "ScheduledMessageRemoved",
            json!({"id":"m","sent":false}),
            true,
        ),
        (
            "ScheduledMessageRemoved",
            json!({"id":"m","sent":true}),
            true,
        ),
    ] {
        let mut c = Changes::default();
        assert!(c.record(&s, name, &data));
        assert!(c.account_queue, "{name} {data}");
        assert_eq!(c.queue, here, "{name} {data}");
    }
    let mut c = Changes::default();
    assert!(!c.record(&s, "ScheduledMessageChanged", &json!({"id":""})));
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
        ("ScheduledMessageRemoved", json!({"id":"m","sent":false})),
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
    assert_eq!(c, Changes::all());
    let mut read = Read {
        user: "me".into(),
        server: "here".into(),
        channel: "room".into(),
        nonce: "menu".into(),
        target: Target::Direct("dm".into()),
    };
    assert!(read.matches(&s));
    read.channel = "other".into();
    assert!(!read.matches(&s));
    read.target = Target::Inbox(None);
    assert!(read.matches(&s));
    read.server = "other".into();
    assert!(!read.matches(&s));
    read.server = "here".into();
    read.user = "notme".into();
    assert!(!read.matches(&s));
}
