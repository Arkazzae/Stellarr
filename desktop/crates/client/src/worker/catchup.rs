//! What is read of every channel beside the open one, in one queue with one
//! limit: once the hub is joined, for a channel that appears later, and again
//! after every lost connection. A sign-out, a change of server and a lost
//! connection end it with whatever is on its way.
//!
//! The snapshot a session starts from holds the messages of the first channel
//! alone, so the unread counts are read here, when the web reads them
//! (useReconnectSync.ts): the newest page of every text channel, and after a
//! lost connection what the channel's journal lists since. The web keeps those
//! messages. This reads who wrote each one and when, counts, and lets go.
use super::unread::Marks;
use crate::{ACCESS, Event, ResultWire, SESSION, http::Api};
use serde::Deserialize;
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::task::JoinSet;

/// The web's page (chat/shared.ts `PAGE_SIZE`): of a channel left for long,
/// this many of the newest messages can count.
pub(super) const PAGE: usize = 50;
/// Asked for first. Most channels reach what was read within this many rows,
/// and then no more of them are needed for the same count.
const FEW: usize = 10;
/// Channels read at once.
const LANES: usize = 6;
/// Journal pages replayed before the newest page is read instead, as for the
/// open channel.
const REPLAYS: usize = 8;

#[derive(Deserialize)]
pub(super) struct Author {
    pub id: String,
}
/// What a count needs of a message.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Row {
    pub id: String,
    pub author: Author,
    pub created_at: String,
}
/// The newest rows of a channel, oldest first.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    messages: Vec<Row>,
    next_cursor: Option<String>,
    sync_cursor: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Change {
    message_id: String,
    message: Option<Row>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Journal {
    changes: Vec<Change>,
    next_cursor: String,
    has_more: bool,
    reset_required: bool,
}

/// What the server said of one channel, and the journal position it holds at.
pub(super) enum Found {
    Newest(Vec<Row>, String),
    Changes(Vec<(String, Option<Row>)>, String),
}
pub(super) type Answer = (String, ResultWire<Found>);

async fn newest(api: &Api, channel: &str, since: OffsetDateTime) -> ResultWire<Found> {
    let mut limit = FEW;
    loop {
        let request = api.client.get(api.path(channel)).query(&[("limit", limit)]);
        let page: Page = crate::http::read(api.session(request)).await?;
        let read = |row: &Row| {
            OffsetDateTime::parse(&row.created_at, &Rfc3339).is_ok_and(|at| at <= since)
        };
        if limit == PAGE || page.next_cursor.is_none() || page.messages.first().is_some_and(read) {
            return Ok(Found::Newest(page.messages, page.sync_cursor));
        }
        limit = PAGE;
    }
}

async fn fetch(
    api: &Api,
    channel: &str,
    since: OffsetDateTime,
    cursor: Option<String>,
) -> ResultWire<Found> {
    if let Some(mut after) = cursor {
        let mut changes = Vec::new();
        for _ in 0..REPLAYS {
            let request = api
                .client
                .get(format!("{}/sync", api.path(channel)))
                .query(&[("after", &after)]);
            let page: Journal = crate::http::read(api.session(request)).await?;
            if page.reset_required {
                break;
            }
            changes.extend(page.changes.into_iter().map(|c| (c.message_id, c.message)));
            after = page.next_cursor;
            if !page.has_more {
                return Ok(Found::Changes(changes, after));
            }
        }
    }
    newest(api, channel, since).await
}

#[derive(Default)]
pub(super) struct Catchup {
    waiting: VecDeque<String>,
    /// Unanswered, to be asked again with the next repair.
    failed: Vec<String>,
    running: JoinSet<Answer>,
    /// Messages the hub reported made and deleted while answers were on their
    /// way: an answer read before that knows nothing of it.
    created: HashSet<String>,
    deleted: HashSet<String>,
}
impl Catchup {
    pub fn busy(&self) -> bool {
        !self.waiting.is_empty() || !self.running.is_empty()
    }
    pub fn add(&mut self, channel: &str) {
        if !self.waiting.iter().any(|id| id == channel) {
            self.waiting.push_back(channel.into());
        }
    }
    /// The connection is gone, and every channel is asked for again after it.
    pub fn stop(&mut self) {
        *self = Self::default();
    }
    pub fn retry(&mut self) {
        for id in std::mem::take(&mut self.failed) {
            self.add(&id);
        }
    }
    pub fn created(&mut self, message: &str) {
        if self.busy() {
            self.created.insert(message.into());
        }
    }
    pub fn deleted(&mut self, message: &str) {
        if self.busy() {
            self.deleted.insert(message.into());
        }
    }
    /// Sends what fits in the lanes.
    pub fn send(&mut self, api: &Arc<Api>, marks: &Marks) {
        while self.running.len() < LANES
            && let Some(id) = self.waiting.pop_front()
        {
            let api = api.clone();
            let since = marks.since(&id);
            let cursor = marks.cursor(&id).map(str::to_owned);
            self.running.spawn(async move {
                let found = fetch(&api, &id, since, cursor).await;
                (id, found)
            });
        }
    }
    pub async fn answer(&mut self) -> Option<Answer> {
        self.running.join_next().await?.ok()
    }
    /// Takes an answer into the counts, and says what it changed.
    pub fn take(&mut self, marks: &mut Marks, answer: Answer) -> ResultWire<Option<Event>> {
        let (id, found) = answer;
        let count = match found {
            Ok(Found::Newest(rows, cursor)) => {
                marks.seek(&id, &cursor);
                marks.settle(&id, &rows, &self.created, &self.deleted)
            }
            Ok(Found::Changes(changes, cursor)) => {
                marks.seek(&id, &cursor);
                marks.replay(&id, &changes, &self.deleted)
            }
            Err(SESSION) => return Err(SESSION),
            // The channel went, and the hub says so on its own.
            Err(ACCESS) => None,
            Err(_) => {
                self.failed.push(id.clone());
                None
            }
        };
        if !self.busy() {
            self.created.clear();
            self.deleted.clear();
        }
        Ok(count.map(|n| Event::Unread(id, n)))
    }
}
