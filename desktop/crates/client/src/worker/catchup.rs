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
//!
//! The threads the rail lists under a channel are read whole, as the web reads
//! them (useThreadCatalogue.ts): once for every channel, and again where a
//! lost connection hid a change.
//!
//! What runs on the voice channels is read once for each connection
//! (ActivitiesProvider.tsx), and what the hub says meanwhile goes over it.
use super::unread::Marks;
use crate::{
    ACCESS, Event, ResultWire, SESSION,
    chat_ops::{
        self, Thread,
        activities::{Live, Running},
    },
    http::Api,
};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet, VecDeque},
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
/// Reads on their way at once, of both kinds together.
const LANES: usize = 6;
/// Journal pages replayed before the newest page is read instead, as for the
/// open channel.
const REPLAYS: usize = 8;

/// What is read of a channel, by its id, and what runs on all of them.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Ask {
    Count(String),
    Threads(String),
    Running,
}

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

/// What the server said of one channel, with the journal position it holds
/// at, or of all.
pub(super) enum Found {
    Newest(Vec<Row>, String),
    Changes(Vec<(String, Option<Row>)>, String),
    Threads(Vec<Thread>),
    Running(Running),
}
pub(super) type Answer = (Ask, ResultWire<Found>);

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
    waiting: VecDeque<Ask>,
    /// Unanswered, to be asked again with the next repair.
    failed: Vec<Ask>,
    running: JoinSet<Answer>,
    /// Channels whose threads are being read, and those of them asked for
    /// once more meanwhile: the answer on its way is older than that wish.
    reading: HashSet<String>,
    again: HashSet<String>,
    /// Channels whose threads were read in this session, and are not to be
    /// read again yet.
    listed: HashSet<String>,
    /// Channels whose threads were asked for on this connection: nothing that
    /// happened before it can be missing from them.
    asked: HashSet<String>,
    /// Messages the hub reported made and deleted while answers were on their
    /// way: an answer read before that knows nothing of it.
    created: HashSet<String>,
    deleted: HashSet<String>,
    /// What the hub said of the channels' activities while the answer about
    /// all of them was on its way.
    told: Option<HashMap<String, Option<Live>>>,
}
impl Catchup {
    pub fn busy(&self) -> bool {
        !self.waiting.is_empty() || !self.running.is_empty()
    }
    /// Asks for one read. A read that is waiting already is not doubled, and
    /// threads on their way are read once more in place of that answer.
    pub fn add(&mut self, ask: Ask) {
        if let Ask::Threads(id) = &ask {
            // Whatever ends this read early, `start` asks for it again.
            self.listed.remove(id);
            self.asked.insert(id.clone());
            if self.reading.contains(id) {
                self.again.insert(id.clone());
                return;
            }
        }
        if !self.waiting.contains(&ask) {
            self.waiting.push_back(ask);
        }
    }
    /// An answer on its way may miss what the hub says of this channel now.
    pub fn reading_threads(&self, channel: &str) -> bool {
        self.reading.contains(channel)
    }
    /// The hub is joined: the open channel's threads first, then the counts of
    /// the others, which change the rail before anyone looks for a thread.
    /// Threads read earlier are read again only where a count finds a change.
    pub fn start(&mut self, ids: &[String], open: &str) {
        self.add(Ask::Running);
        if !open.is_empty() {
            self.add(Ask::Threads(open.into()));
        }
        let others = || ids.iter().filter(|id| *id != open);
        for id in others() {
            self.add(Ask::Count(id.clone()));
        }
        for id in others() {
            if !self.listed.contains(id) {
                self.add(Ask::Threads(id.clone()));
            }
        }
    }
    /// The connection is gone, and `start` follows the next one.
    pub fn stop(&mut self) {
        *self = Self {
            listed: std::mem::take(&mut self.listed),
            ..Self::default()
        };
    }
    pub fn retry(&mut self) {
        for ask in std::mem::take(&mut self.failed) {
            self.add(ask);
        }
    }
    pub fn told(&mut self, channel: &str, live: &Option<Live>) {
        if let Some(told) = &mut self.told {
            told.insert(channel.into(), live.clone());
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
            && let Some(ask) = self.waiting.pop_front()
        {
            let api = api.clone();
            match ask {
                Ask::Count(id) => {
                    let since = marks.since(&id);
                    let cursor = marks.cursor(&id).map(str::to_owned);
                    self.running.spawn(async move {
                        let found = fetch(&api, &id, since, cursor).await;
                        (Ask::Count(id), found)
                    });
                }
                Ask::Threads(id) => {
                    self.reading.insert(id.clone());
                    self.running.spawn(async move {
                        let found = chat_ops::catalogue(&api, &id).await;
                        (Ask::Threads(id), found.map(Found::Threads))
                    });
                }
                Ask::Running => {
                    self.told = Some(HashMap::new());
                    self.running.spawn(async move {
                        let found = chat_ops::activities::running(&api).await;
                        (Ask::Running, found.map(Found::Running))
                    });
                }
            }
        }
    }
    pub async fn answer(&mut self) -> Option<Answer> {
        self.running.join_next().await?.ok()
    }
    /// Takes an answer in, and says what it changed.
    pub fn take(&mut self, marks: &mut Marks, answer: Answer) -> ResultWire<Option<Event>> {
        let (ask, found) = answer;
        let id = match &ask {
            Ask::Count(id) => id.clone(),
            Ask::Threads(id) => {
                self.reading.remove(id);
                if self.again.remove(id) {
                    self.add(ask);
                    return Ok(None);
                }
                id.clone()
            }
            Ask::Running => String::new(),
        };
        let event = match found {
            Ok(Found::Newest(rows, cursor)) => {
                // Nothing says what the channel's threads did meanwhile.
                if !self.asked.contains(&id) {
                    self.add(Ask::Threads(id.clone()));
                }
                marks.seek(&id, &cursor);
                let count = marks.settle(&id, &rows, &self.created, &self.deleted);
                count.map(|n| Event::Unread(id, n))
            }
            Ok(Found::Changes(changes, cursor)) => {
                if !changes.is_empty() && !self.asked.contains(&id) {
                    self.add(Ask::Threads(id.clone()));
                }
                marks.seek(&id, &cursor);
                let count = marks.replay(&id, &changes, &self.deleted);
                count.map(|n| Event::Unread(id, n))
            }
            Ok(Found::Threads(threads)) => {
                self.listed.insert(id.clone());
                Some(Event::Threads(id, threads))
            }
            Ok(Found::Running(mut all)) => {
                for (channel, live) in self.told.take().unwrap_or_default() {
                    match live {
                        Some(live) => all.insert(channel, live),
                        None => all.remove(&channel),
                    };
                }
                Some(Event::Running(all))
            }
            Err(SESSION) => return Err(SESSION),
            // The channel went, and the hub says so on its own.
            Err(ACCESS) => None,
            Err(_) => {
                self.failed.push(ask);
                None
            }
        };
        if !self.busy() {
            self.created.clear();
            self.deleted.clear();
            self.told = None;
        }
        Ok(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(catchup: &mut Catchup) -> Vec<String> {
        let ask = |ask| match ask {
            Ask::Count(id) => format!("count {id}"),
            Ask::Threads(id) => format!("threads {id}"),
            Ask::Running => "running".into(),
        };
        catchup.waiting.drain(..).map(ask).collect()
    }
    fn threads(catchup: &mut Catchup, marks: &mut Marks, id: &str) -> Option<Event> {
        let answer = (Ask::Threads(id.into()), Ok(Found::Threads(vec![])));
        catchup.take(marks, answer).unwrap()
    }
    fn count(catchup: &mut Catchup, marks: &mut Marks, id: &str, found: Found) {
        let answer = (Ask::Count(id.into()), Ok(found));
        assert!(catchup.take(marks, answer).unwrap().is_none());
    }

    #[test]
    fn threads_are_read_again_only_after_a_change_and_never_shown_stale() {
        let ids = ["a", "b", "c"].map(str::to_owned);
        let mut marks = Marks::new("me", Default::default());
        let mut all = Catchup::default();
        all.start(&ids, "b");
        assert_eq!(
            asked(&mut all),
            [
                "running",
                "threads b",
                "count a",
                "count c",
                "threads a",
                "threads c"
            ]
        );
        // The hub reports a change of a while its threads are being read.
        all.reading.insert("a".into());
        assert!(all.reading_threads("a"));
        all.add(Ask::Threads("a".into()));
        assert!(threads(&mut all, &mut marks, "a").is_none());
        assert_eq!(asked(&mut all), ["threads a"]);
        for id in &ids {
            assert!(matches!(
                threads(&mut all, &mut marks, id),
                Some(Event::Threads(..))
            ));
        }

        // A count that comes later on the same connection asks for nothing.
        let newest = Found::Newest(vec![], "0".into());
        count(&mut all, &mut marks, "a", newest);
        assert!(asked(&mut all).is_empty());

        // The next connection: a has no change, c has one.
        all.stop();
        all.start(&ids, "b");
        assert_eq!(
            asked(&mut all),
            ["running", "threads b", "count a", "count c"]
        );
        let change = || Found::Changes(vec![("m".into(), None)], "2".into());
        count(
            &mut all,
            &mut marks,
            "a",
            Found::Changes(vec![], "1".into()),
        );
        count(&mut all, &mut marks, "c", change());
        assert_eq!(asked(&mut all), ["threads c"]);

        // That read is lost with the connection, and is not forgotten though
        // the journal has nothing newer to say.
        all.stop();
        all.start(&ids, "b");
        assert_eq!(
            asked(&mut all),
            ["running", "threads b", "count a", "count c", "threads c"]
        );
    }

    #[test]
    fn a_read_that_failed_waits_for_the_next_repair() {
        let mut marks = Marks::new("me", Default::default());
        let mut all = Catchup::default();
        for ask in [Ask::Count("a".into()), Ask::Threads("a".into())] {
            let failed = all.take(&mut marks, (ask, Err("offline"))).unwrap();
            assert!(failed.is_none());
        }
        let gone = (Ask::Count("b".into()), Err(ACCESS));
        assert!(all.take(&mut marks, gone).unwrap().is_none());
        assert!(!all.busy());
        all.retry();
        assert_eq!(asked(&mut all), ["count a", "threads a"]);
        let ended = (Ask::Count("a".into()), Err(SESSION));
        assert!(all.take(&mut marks, ended).is_err());
    }

    #[test]
    fn what_the_hub_says_meanwhile_goes_over_the_answer() {
        let live = |name: &str| Live {
            install: "i".into(),
            participants: vec![],
            host: String::new(),
            name: name.into(),
            seats: None,
            icon: None,
        };
        let mut marks = Marks::new("me", Default::default());
        let mut all = Catchup::default();
        // Before the question nothing needs to be kept.
        all.told("ended", &None);
        all.told = Some(HashMap::new());
        all.told("ended", &None);
        all.told("swapped", &None);
        all.told("swapped", &Some(live("new")));
        all.told("begun", &Some(live("begun")));
        let old = ["ended", "swapped", "kept"].map(|c| (c.to_owned(), live(c)));
        let answer = (Ask::Running, Ok(Found::Running(old.into())));
        let Some(Event::Running(now)) = all.take(&mut marks, answer).unwrap() else {
            panic!("no answer")
        };
        let mut names: Vec<_> = now.iter().map(|(c, l)| (&**c, &*l.name)).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [("begun", "begun"), ("kept", "kept"), ("swapped", "new")]
        );
        assert!(all.told.is_none());
    }
}
