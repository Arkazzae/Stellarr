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
    Create(String),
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
        Request::Create(name) if !name.trim().is_empty() => {
            read(post("servers").json(&json!({"name":name,"isPublic":false}))).await?
        }
        _ => return Err("Sprawdź kod zaproszenia lub nazwę serwera."),
    };
    if !valid_id(&joined.id) {
        return Err(INVALID);
    }
    Ok(View::Joined(joined))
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
