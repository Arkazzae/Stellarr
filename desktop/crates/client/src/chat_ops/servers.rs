//! Joining changes membership only. The existing switch command opens a server
//! after pending sends and drafts have been checked.
pub mod import;
use super::*;
use crate::Channel;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Import(Box<import::Request>),
    Discover,
    Join(String),
    Invite(String),
    Create(Box<NewServer>),
}
/// A server to create, as the web's create dialog fills it in. Channel names
/// are slugs already; a channel name left out keeps the server's default,
/// and an empty voice name creates no voice channel.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewServer {
    pub name: String,
    pub description: String,
    pub is_public: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_channel_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_channel_name: Option<String>,
    pub mentions_only: bool,
    pub voice_join_sound: bool,
}
impl NewServer {
    /// A private server with only a name: everything else as the server
    /// starts one.
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: String::new(),
            is_public: false,
            text_channel_name: None,
            voice_channel_name: None,
            mentions_only: true,
            voice_join_sound: true,
        }
    }
}
#[derive(Debug)]
pub enum View {
    Import(Box<import::Reply>),
    Public(Vec<Listing>),
    Joined(Channel),
}
/// A public server the viewer has not joined, as the directory lists it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
}
/// An invite that expired, ran out of uses or names a server the viewer
/// cannot reach.
pub const INVITE_INVALID: &str = "Zaproszenie wygasło lub nie istnieje.";
/// The code at the end of an invite link, or the code itself when that is
/// all that was pasted, as the web reads it.
pub fn invite_code(value: &str) -> String {
    let trimmed = value.trim();
    let path = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
    path.split('/')
        .rfind(|part| !part.is_empty())
        .unwrap_or(trimmed)
        .to_owned()
}
pub(super) async fn execute(api: &Api, request: Request) -> ResultWire<View> {
    let url = |suffix: &str| format!("{}/api/{suffix}", api.origin);
    let post = |suffix: &str| api.session(api.client.post(url(suffix)));
    let joined: Channel = match request {
        Request::Import(req) => {
            return import::execute(api, *req)
                .await
                .map(|r| View::Import(Box::new(r)));
        }
        Request::Discover => {
            let servers: Vec<Listing> =
                read(api.session(api.client.get(url("servers/discover")))).await?;
            if !servers.iter().all(|s| valid_id(&s.id)) {
                return Err(INVALID);
            }
            return Ok(View::Public(servers));
        }
        Request::Join(key) if valid_id(&key) => {
            let s: Channel = read(post(&format!("servers/{key}/join"))).await?;
            if s.id != key {
                return Err(INVALID);
            }
            s
        }
        Request::Invite(link) if valid_id(&invite_code(&link)) => {
            let code = invite_code(&link);
            let response = post(&format!("invites/{code}/join"))
                .send()
                .await
                .map_err(|_| NETWORK)?;
            if response.status().as_u16() == 404 {
                return Err(INVITE_INVALID);
            }
            crate::http::status(response.status().as_u16())?;
            crate::http::decode(response).await?
        }
        Request::Create(server) if !server.name.trim().is_empty() => {
            read(post("servers").json(&*server)).await?
        }
        _ => return Err("Sprawdź kod zaproszenia lub nazwę serwera."),
    };
    if !valid_id(&joined.id) {
        return Err(INVALID);
    }
    Ok(View::Joined(joined))
}

/// How long an invite link has left, in the coarsest unit that fits:
/// minutes under an hour, hours under a day, days beyond.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expiry {
    Never,
    Expired,
    Minutes(u64),
    Hours(u64),
    Days(u64),
}
/// What is left of an invite at `now`, as the web counts it. A date that
/// cannot be read never expires, the way the server treats a missing one.
pub fn invite_expiry(expires_at: Option<&str>, now: std::time::SystemTime) -> Expiry {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    let Some(at) = expires_at.and_then(|at| OffsetDateTime::parse(at, &Rfc3339).ok()) else {
        return Expiry::Never;
    };
    let left = (at - OffsetDateTime::from(now)).whole_milliseconds();
    if left <= 0 {
        return Expiry::Expired;
    }
    let left = left as u64;
    let (minute, hour, day) = (60_000, 3_600_000, 86_400_000);
    let round = |unit: u64| (left + unit / 2) / unit;
    if left < hour {
        Expiry::Minutes(round(minute))
    } else if left < day {
        Expiry::Hours(round(hour))
    } else {
        Expiry::Days(round(day))
    }
}

#[test]
fn invites_count_down_in_the_coarsest_unit() {
    use std::time::{Duration, UNIX_EPOCH};
    // 2026-01-01T00:00:00Z.
    let now = UNIX_EPOCH + Duration::from_secs(1_767_225_600);
    for (at, left) in [
        (None, Expiry::Never),
        (Some("not a date"), Expiry::Never),
        (Some("2025-12-31T23:59:00Z"), Expiry::Expired),
        (Some("2026-01-01T00:00:00Z"), Expiry::Expired),
        (Some("2026-01-01T00:20:29Z"), Expiry::Minutes(20)),
        (Some("2026-01-01T05:31:00Z"), Expiry::Hours(6)),
        (Some("2026-01-08T00:00:00Z"), Expiry::Days(7)),
    ] {
        assert_eq!(invite_expiry(at, now), left, "{at:?}");
    }
}

#[test]
fn a_named_server_leaves_the_channels_to_the_server() {
    let named = serde_json::to_value(NewServer::named("Crew")).unwrap();
    assert_eq!(
        named,
        json!({"name":"Crew","description":"","isPublic":false,"mentionsOnly":true,"voiceJoinSound":true})
    );
    let full = NewServer {
        text_channel_name: Some("lobby".into()),
        voice_channel_name: Some(String::new()),
        ..NewServer::named("Crew")
    };
    let full = serde_json::to_value(full).unwrap();
    assert_eq!(full["textChannelName"], "lobby");
    assert_eq!(full["voiceChannelName"], "");
}

#[test]
fn invite_links_give_their_code() {
    for (pasted, code) in [
        ("abc123", "abc123"),
        ("  https://stellarr.example/invite/abc123  ", "abc123"),
        ("stellarr.example/invite/abc123/?x=1#top", "abc123"),
        ("/invite/abc123", "abc123"),
    ] {
        assert_eq!(invite_code(pasted), code);
    }
}

impl View {
    pub fn joined(&self) -> Option<Channel> {
        match self {
            Self::Joined(s) => Some(s.clone()),
            Self::Import(reply) => {
                if let Ok(import::View::Job(Some(job))) = &reply.result {
                    Some(Channel {
                        id: job.server_id.clone()?,
                        name: job.name.clone(),
                    })
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}
