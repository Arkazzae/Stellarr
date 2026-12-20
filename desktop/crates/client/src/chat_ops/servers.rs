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
    Public(Vec<Channel>),
    Joined(Channel),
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
            let servers: Vec<Channel> =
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
        Request::Invite(code) if valid_id(&code) => {
            read(post(&format!("invites/{code}/join"))).await?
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
