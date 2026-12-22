//! Discord is contacted only by the authenticated Stellarr server.
use super::*;
use serde::Serialize;
use std::{
    collections::HashSet,
    sync::{Arc, Weak},
};
use zeroize::Zeroizing;

#[derive(Default)]
pub struct Token(Arc<Zeroizing<String>>);
impl Token {
    pub fn append(&mut self, value: &str) -> bool {
        let v = value.trim();
        if v.is_empty() || self.len() + v.len() > 256 || !v.bytes().all(|b| b.is_ascii_graphic()) {
            return false;
        }
        let s = Arc::make_mut(&mut self.0);
        if s.is_empty() {
            s.reserve(256)
        }
        s.push_str(v);
        true
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn pop(&mut self) {
        Arc::make_mut(&mut self.0).pop();
    }
    pub fn request(&self, nonce: String, task: Task) -> Request {
        Request {
            nonce,
            task,
            token: Arc::downgrade(&self.0),
        }
    }
}
#[derive(Clone)]
pub struct Request {
    pub nonce: String,
    pub task: Task,
    token: Weak<Zeroizing<String>>,
}
impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Import([redacted])")
    }
}
impl PartialEq for Request {
    fn eq(&self, other: &Self) -> bool {
        self.nonce == other.nonce && self.task == other.task && self.token.ptr_eq(&other.token)
    }
}
impl Eq for Request {}
#[derive(Clone, PartialEq, Eq)]
pub enum Task {
    Latest,
    Servers,
    Preview(String),
    Start(String, Options),
    Status(String),
    Resume(String),
    Discard(String),
}
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub source_id: String,
    pub name: String,
    pub channel_ids: Vec<String>,
    pub history: History,
    pub include_threads: bool,
}
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum History {
    Structure,
    All,
    Since { since: String },
}
pub fn cutoff(date: &str) -> Option<History> {
    let day = date.parse::<jiff::civil::Date>().ok()?;
    if day.to_string() != date {
        return None;
    }
    let ts = day
        .at(0, 0, 0, 0)
        .to_zoned(jiff::tz::TimeZone::system())
        .ok()?
        .timestamp();
    (ts <= jiff::Timestamp::now()).then(|| History::Since {
        since: ts.to_string(),
    })
}
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Text,
    Voice,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub section_id: Option<String>,
    pub can_copy_history: bool,
    pub has_own_messages: bool,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub name: String,
    pub message_content: bool,
    pub sections: Vec<Channel>,
    pub channels: Vec<Entry>,
    pub restricted_channels: usize,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sources {
    pub servers: Vec<Channel>,
    pub install_url: String,
}
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Running,
    Completed,
    Failed,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub messages: u64,
    pub skipped_messages: u64,
    pub messages_missing_attachments: u64,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub id: String,
    pub name: String,
    pub state: State,
    pub server_id: Option<String>,
    pub total_sources: Option<u64>,
    pub completed_sources: u64,
    pub channels_imported: u64,
    pub sections_imported: u64,
    pub history_requested: bool,
    #[serde(default)]
    pub pending_attachments: u64,
    pub report: Option<Report>,
    pub error: Option<String>,
}
#[derive(Debug)]
pub struct Reply {
    pub nonce: String,
    pub result: Result<View, String>,
}
#[derive(Debug)]
pub enum View {
    Sources(Sources),
    Preview(Preview),
    Job(Option<Status>),
    Discarded,
}
fn unique<'a>(ids: impl Iterator<Item = &'a str>) -> bool {
    let mut set = HashSet::new();
    ids.into_iter().all(|id| {
        !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit()) && set.insert(id)
    })
}
fn guid(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok_and(|v| v.to_string() == id)
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Body<'a> {
    bot_token: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    options: Option<&'a Options>,
}
pub(super) async fn execute(api: &Api, req: Request) -> ResultWire<Reply> {
    let result = match exchange(api, &req).await {
        Err(crate::SESSION) => return Err(crate::SESSION),
        Err(_) => Err(String::new()),
        Ok(v) => v,
    };
    Ok(Reply {
        nonce: req.nonce,
        result,
    })
}
async fn exchange(api: &Api, req: &Request) -> ResultWire<Result<View, String>> {
    use Task::*;
    if crate::http::origin(&api.origin)? != api.origin {
        return Err(INVALID);
    }
    let root = format!("{}/api/servers/discord", api.origin);
    let jobs = format!("{root}/imports");
    let owner = req.token.upgrade().ok_or(INVALID)?;
    let mut body = Body {
        bot_token: owner.as_str(),
        source_id: None,
        id: None,
        options: None,
    };
    let mut expected = None;
    let request = match &req.task {
        Latest => api.client.get(format!("{jobs}/latest")),
        Status(id) | Discard(id) if guid(id) => {
            expected = Some(id);
            let url = format!("{jobs}/{id}");
            if matches!(req.task, Discard(_)) {
                api.client.delete(url)
            } else {
                api.client.get(url)
            }
        }
        task if !owner.is_empty() => {
            let url = match task {
                Servers => format!("{root}/servers"),
                Preview(id) if unique(std::iter::once(id.as_str())) => {
                    body.source_id = Some(id);
                    format!("{root}/preview")
                }
                Start(id, options) if guid(id) => {
                    expected = Some(id);
                    body.id = Some(id);
                    body.options = Some(options);
                    jobs
                }
                Resume(id) if guid(id) => {
                    expected = Some(id);
                    format!("{jobs}/{id}/resume")
                }
                _ => return Err(INVALID),
            };
            api.client.post(url).json(&body)
        }
        _ => return Err(INVALID),
    };
    drop(owner);
    let response = api.session(request).send().await.map_err(|_| NETWORK)?;
    let code = response.status().as_u16();
    if code == 401 {
        return Err(crate::SESSION);
    }
    if !(200..300).contains(&code) {
        if !(400..500).contains(&code) {
            return Err(NETWORK);
        }
        let value: Value = crate::http::decode(response).await.unwrap_or_default();
        let reason = match code {
            403 => "access",
            404 => "missing",
            429 => "discord-rate-limited",
            _ => value
                .get("code")
                .and_then(Value::as_str)
                .filter(|s| s.starts_with("discord-") && s.len() < 64)
                .unwrap_or("rejected"),
        };
        return Ok(Err(reason.into()));
    }
    use crate::http::decode;
    Ok(Ok(match req.task {
        Servers => {
            let s: Sources = decode(response).await?;
            if !s
                .install_url
                .starts_with("https://discord.com/oauth2/authorize?")
                || super::super::safe_link(&s.install_url).is_none()
                || !unique(s.servers.iter().map(|s| s.id.as_str()))
            {
                return Err(INVALID);
            }
            View::Sources(s)
        }
        Preview(_) => {
            let p: self::Preview = decode(response).await?;
            if p.channels.len() > 500
                || !unique(p.channels.iter().map(|c| c.id.as_str()))
                || !unique(p.sections.iter().map(|s| s.id.as_str()))
            {
                return Err(INVALID);
            }
            View::Preview(p)
        }
        Discard(_) => View::Discarded,
        _ => {
            let job: Option<self::Status> = decode(response).await?;
            if let Some(j) = &job {
                if !guid(&j.id)
                    || expected.is_some_and(|id| id != &j.id)
                    || j.server_id.as_deref().is_some_and(|id| !valid_id(id))
                {
                    return Err(INVALID);
                }
            } else if expected.is_some() {
                return Err(INVALID);
            }
            View::Job(job)
        }
    }))
}

#[cfg(test)]
mod tests;
