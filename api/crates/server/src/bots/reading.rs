//! What a bot reads while it answers a member: the messages of the channel it
//! was called in, and their files (`sdk/BOT-CONTRACT.md`, section 5,
//! *Conversations*). Two routes under `/api/bot/interactions/{interactionId}`,
//! which take the bot's credential and no session.
//!
//! In the order of the checks:
//!
//! 1. **The credential**, against the gateway's own table and its limit on
//!    failed authentications (`gateway::application`): 429, 401, 403.
//! 2. **The rate** of the application: 429.
//! 3. **The interaction** ([`open`]), in the read transaction that answers: it is
//!    this application's (404), it is pending inside its window, the journal
//!    shows no change that concerns it, and the caller may still do what they
//!    did (410). So what a bot reads is never more than an answer committed at
//!    that moment would rest on.
//! 4. **What is in reach**: with `history.read` in both revisions, the channel
//!    back from the message that called the bot, or for a command from the
//!    moment it was accepted, [`MOST_MESSAGES`] different messages at most.
//!    Without it, the calling message and the one it replies to; a command has
//!    neither (403).
//!
//! A file is in reach when it belongs to the calling message, to the one that
//! replies to, or to a message this interaction was handed. An id of anything
//! else, of another channel or of a private conversation, finds nothing: every
//! statement here names the interaction's channel.
//!
//! What an interaction was handed is kept in memory ([`Reads`]) until it ends,
//! which also stops a file that is still being sent. A restart forgets it, and
//! the bot, whose connection it closed, reads the page again.
//!
//! No text, name or file name is logged, stored or repeated in an error.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use stellarr_storage::Error as StoreError;
use tokio::sync::watch;

use super::commands::Exposed;
use super::gateway::{self, Refused};
use super::interactions::{self, Interaction, State as Phase};
use super::invoke::actor_id;
use super::{journal, replies, store};
use crate::assets;
use crate::database::DbError;
use crate::http::{ApiError, Origin, Path, Problem, QueryValues, WindowLimiter, json_response};
use crate::messages::dto::{self, MessageDto};
use crate::settings::BotDispatchLimits;
use crate::state::AppState;
use crate::values::{Id, Timestamp, json_ids};

/// The most different messages one interaction is handed.
const MOST_MESSAGES: usize = 200;
/// The messages of a page that asks for no number.
const DEFAULT_PAGE: i32 = 50;
/// The most messages of a page.
const LARGEST_PAGE: i32 = 100;

/// Where a message stands in its channel: the order of the transcript.
type Place = (Timestamp, Id);

/// What one pending interaction was handed.
struct Reading {
    messages: HashMap<Id, Timestamp>,
    /// Bytes of files.
    bytes: u64,
    until: Timestamp,
    /// Dropped with the rest when the interaction ends: whoever still sends a
    /// file stops.
    going: watch::Sender<()>,
}

/// What the pending interactions were handed, and how often each application
/// asked; held in the application state.
pub struct Reads {
    requests: WindowLimiter<Id>,
    readings: Mutex<HashMap<Id, Reading>>,
}

impl Reads {
    pub fn new(limits: &BotDispatchLimits) -> Reads {
        Reads {
            requests: WindowLimiter::new(limits.read_rate, limits.read_window),
            readings: Mutex::default(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Id, Reading>> {
        self.readings.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The reading of a pending interaction, begun if need be. One whose window
    /// is over goes then: nobody may have said that it ended, as when its
    /// server was deleted.
    fn of<T>(&self, row: &Interaction, now: Timestamp, with: impl FnOnce(&mut Reading) -> T) -> T {
        let mut readings = self.lock();
        if !readings.contains_key(&row.id) {
            readings.retain(|_, reading| reading.until > now);
        }
        with(readings.entry(row.id).or_insert_with(|| Reading {
            messages: HashMap::new(),
            bytes: 0,
            until: row.expires_at,
            going: watch::Sender::new(()),
        }))
    }

    /// The interaction has ended.
    pub fn ended(&self, interaction: Id) {
        self.lock().remove(&interaction);
    }

    /// Counts a file of `bytes` that is about to be sent.
    fn charge(&self, interaction: Id, bytes: u64, most: u64) -> Result<(), Refusal> {
        let mut readings = self.lock();
        let reading = readings.get_mut(&interaction).ok_or(Refusal::Ended)?;
        let total = reading.bytes.saturating_add(bytes);
        if total > most {
            return Err(Refusal::TooMuch);
        }
        reading.bytes = total;
        Ok(())
    }
}

/// Why nothing is answered.
#[derive(Debug)]
enum Refusal {
    Credential(Refused),
    Limited(Duration),
    /// No interaction of this application, or no file in reach.
    Missing,
    Ended,
    /// A command of a bot without `history.read`.
    NotPermitted,
    /// The files asked for are over the limit of one interaction.
    TooMuch,
    Failed(ApiError),
}

impl From<ApiError> for Refusal {
    fn from(error: ApiError) -> Refusal {
        Refusal::Failed(error)
    }
}

impl From<DbError> for Refusal {
    fn from(error: DbError) -> Refusal {
        Refusal::Failed(error.into())
    }
}

impl From<rusqlite::Error> for Refusal {
    fn from(error: rusqlite::Error) -> Refusal {
        Refusal::Failed(error.into())
    }
}

impl Refusal {
    fn answer(self, state: &AppState) -> Response {
        let coded = |status, code: &str| Problem::new(status).with("code", code).into_response();
        match self {
            Refusal::Credential(refused) => refused.answer(state),
            Refusal::Limited(wait) => gateway::too_many(state, wait),
            Refusal::Missing => ApiError::not_found().into_response(),
            Refusal::Ended => coded(StatusCode::GONE, "interaction_ended"),
            Refusal::NotPermitted => coded(StatusCode::FORBIDDEN, "not_permitted"),
            Refusal::TooMuch => coded(StatusCode::PAYLOAD_TOO_LARGE, "attachment_limit"),
            Refusal::Failed(error) => error.into_response(),
        }
    }
}

/// The application whose credential the request carries, inside its rate.
async fn application(state: &AppState, origin: &Origin) -> Result<Id, Refusal> {
    let app = gateway::application(state, &origin.address, &origin.headers)
        .await?
        .map_err(Refusal::Credential)?;
    state.bot_reads().requests.try_acquire(app).map_err(Refusal::Limited)?;
    Ok(app)
}

/// An answer that no cache keeps.
fn private(state: &AppState, answer: Result<Response, Refusal>) -> Response {
    let mut response = answer.unwrap_or_else(|refusal| refusal.answer(state));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// A pending interaction that may be read through.
struct Open {
    row: Interaction,
    bot: Exposed,
    /// The message that called the bot, and the one it replies to.
    source: Option<Place>,
    replied_to: Option<Place>,
}

fn open(db: &Connection, app: Id, interaction: &str, now: Timestamp) -> Result<Open, Refusal> {
    let row = Id::parse(interaction)
        .map(|id| interactions::find(db, id))
        .transpose()?
        .flatten()
        .filter(|row| row.app == app)
        .ok_or(Refusal::Missing)?;
    if row.state != Phase::Pending || row.expires_at <= now || journal::invalidates(db, &row)? {
        return Err(Refusal::Ended);
    }
    let bot = replies::standing(db, &row, now)?.ok_or(Refusal::Ended)?;
    let Some(message) = row.source_message else {
        return if bot.history {
            Ok(Open { row, bot, source: None, replied_to: None })
        } else {
            Err(Refusal::NotPermitted)
        };
    };
    let source = place(db, row.channel, message)?.ok_or(Refusal::Ended)?;
    let target: Option<Id> = db.query_row(
        "SELECT \"ReplyToMessageId\" FROM \"Messages\" WHERE \"Id\" = ?1",
        [message],
        |row| row.get(0),
    )?;
    let replied_to = match target {
        Some(target) => place(db, row.channel, target)?,
        None => None,
    };
    Ok(Open { row, bot, source: Some(source), replied_to })
}

/// Where a message of the channel stands. A notice of the instance is none.
fn place(db: &Connection, channel: Id, message: Id) -> rusqlite::Result<Option<Place>> {
    db.prepare_cached(
        "SELECT \"CreatedAt\", \"Id\" FROM \"Messages\" WHERE \"Id\" = ?1 AND \"ChannelId\" = ?2 AND \"IsSystem\" = 0",
    )?
    .query_row(params![message, channel], |row| Ok((row.get(0)?, row.get(1)?)))
    .optional()
}

/* ------------------------------------------------------------ messages */

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Author {
    /// As `actorId` in the frames: never the account's id.
    id: String,
    kind: &'static str,
    name: String,
    /// What `@` calls; null for a webhook.
    handle: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct File {
    id: Id,
    name: String,
    #[serde(rename = "type")]
    content_type: String,
    size: i64,
    width: Option<i64>,
    height: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    id: Id,
    author: Author,
    text: String,
    created_at: Timestamp,
    edited_at: Option<Timestamp>,
    reply_to: Option<Id>,
    attachments: Vec<File>,
}

#[derive(Serialize)]
struct Name {
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    /// Newest first.
    messages: Vec<Message>,
    more: bool,
    replied_to: Option<Message>,
    channel: Name,
    server: Name,
}

/// What a page is asked for with.
struct Asked {
    limit: usize,
    before: Option<Id>,
}

impl Asked {
    fn of(query: &QueryValues) -> Result<Asked, ApiError> {
        let limit = query.int("limit")?.unwrap_or(DEFAULT_PAGE);
        if !(1..=LARGEST_PAGE).contains(&limit) {
            return Err(query.invalid("limit"));
        }
        let before = match query.text("before")? {
            None => None,
            Some(text) => Some(Id::parse(&text).ok_or_else(|| query.invalid("before"))?),
        };
        Ok(Asked { limit: limit as usize, before })
    }
}

pub(super) async fn messages(
    State(state): State<AppState>,
    origin: Origin,
    Path(interaction): Path<String>,
    query: QueryValues,
) -> Response {
    let answer = read_messages(&state, &origin, interaction, query).await;
    private(&state, answer)
}

async fn read_messages(
    state: &AppState,
    origin: &Origin,
    interaction: String,
    query: QueryValues,
) -> Result<Response, Refusal> {
    let app = application(state, origin).await?;
    let asked = Asked::of(&query)?;
    let reading = state.clone();
    let page = state
        .database()
        .read(move |db| -> Result<Page, Refusal> {
            let now = Timestamp::now();
            let open = open(db, app, &interaction, now)?;
            page(db, &reading, &open, &asked, now)?.ok_or_else(|| query.invalid("before").into())
        })
        .await?;
    Ok(json_response(StatusCode::OK, &page))
}

/// The page, or none when `before` is no message the interaction may have read.
fn page(
    db: &Connection,
    state: &AppState,
    open: &Open,
    asked: &Asked,
    now: Timestamp,
) -> Result<Option<Page>, Refusal> {
    let Open { row, bot, source, replied_to } = open;
    // The page goes on from a message that may have been deleted since it was
    // read, so where it stood is known from the reading first.
    let before: Option<Place> = match asked.before {
        None => None,
        Some(id) => {
            let known = state.bot_reads().of(row, now, |reading| reading.messages.get(&id).copied());
            match known {
                Some(at) => Some((at, id)),
                None => match place(db, row.channel, id)? {
                    Some(found) => Some(found),
                    None => return Ok(None),
                },
            }
        }
    };
    // One more than asked says whether there are more.
    let mut found: Vec<Place> = if bot.history {
        let newest = source.unwrap_or((row.created_at, Id::from_bytes([0xff; 16])));
        back(db, row.channel, newest, before, asked.limit + 1)?
    } else {
        let mut called: Vec<Place> = source.iter().chain(replied_to).copied().collect();
        called.retain(|place| before.is_none_or(|before| *place < before));
        called.sort_unstable_by(|a, b| b.cmp(a));
        called
    };
    let quoted = replied_to.filter(|_| before.is_none());
    let more = state.bot_reads().of(row, now, |reading| {
        if let Some((at, id)) = quoted {
            reading.messages.insert(id, at);
        }
        let mut kept = 0;
        for (at, id) in found.iter().take(asked.limit) {
            if reading.messages.len() >= MOST_MESSAGES && !reading.messages.contains_key(id) {
                break;
            }
            reading.messages.insert(*id, *at);
            kept += 1;
        }
        let next = found.get(kept).map(|(_, id)| *id);
        found.truncate(kept);
        next.is_some_and(|next| reading.messages.len() < MOST_MESSAGES || reading.messages.contains_key(&next))
    });

    let key = store::actor_key(db, bot.installation.id)?;
    let load = |ids: &[Id]| -> Result<Vec<Message>, Refusal> {
        dto::load(db, state.messages(), ids, None)?
            .into_iter()
            .map(|message| Ok(shown(db, bot, &key, message)?))
            .collect()
    };
    let ids: Vec<Id> = found.iter().map(|(_, id)| *id).collect();
    let name = |table: &str, id: Id| -> rusqlite::Result<Name> {
        db.query_row(&format!("SELECT \"Name\" FROM \"{table}\" WHERE \"Id\" = ?1"), [id], |row| {
            Ok(Name { name: row.get(0)? })
        })
    };
    Ok(Some(Page {
        messages: load(&ids)?,
        more,
        replied_to: match quoted {
            Some((_, id)) => load(&[id])?.pop(),
            None => None,
        },
        channel: name("Channels", row.channel)?,
        server: name("Servers", row.server)?,
    }))
}

/// The members' and integrations' messages of the channel from `newest` back,
/// that one included, or from before `before`.
fn back(
    db: &Connection,
    channel: Id,
    newest: Place,
    before: Option<Place>,
    limit: usize,
) -> rusqlite::Result<Vec<Place>> {
    let (from, comparison) = match before {
        Some(before) if before <= newest => (before, "<"),
        _ => (newest, "<="),
    };
    db.prepare_cached(&format!(
        "SELECT \"CreatedAt\", \"Id\" FROM \"Messages\"
         WHERE \"ChannelId\" = ?1 AND \"IsSystem\" = 0 AND \"CreatedAt\" <= ?2
           AND (\"CreatedAt\" < ?2 OR \"Id\" {comparison} ?3)
         ORDER BY \"CreatedAt\" DESC, \"Id\" DESC LIMIT ?4"
    ))?
    .query_map(
        params![channel, from.0, from.1, i64::try_from(limit).unwrap_or(i64::MAX)],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?
    .collect()
}

/// A message as a bot is shown it.
fn shown(db: &Connection, bot: &Exposed, key: &[u8], message: MessageDto) -> rusqlite::Result<Message> {
    let author = Id::parse(&message.author.id);
    let slug = || -> rusqlite::Result<Option<String>> {
        db.query_row(
            "SELECT \"Slug\" FROM \"IntegrationAuthors\" WHERE \"UserId\" = ?1",
            [author],
            |row| row.get(0),
        )
        .optional()
        .map(Option::flatten)
    };
    let (kind, handle) = match message.integration.as_ref().map(|marker| marker.kind) {
        None => ("member", Some(message.author.username)),
        Some("bot") if author == Some(bot.installation.author) => ("self", slug()?),
        Some("bot") => ("bot", slug()?),
        Some(_) => ("webhook", None),
    };
    Ok(Message {
        id: message.id,
        author: Author {
            id: author.map(|id| actor_id(key, id)).unwrap_or_default(),
            kind,
            name: message.author.display_name,
            handle,
        },
        text: message.content,
        created_at: message.created_at,
        edited_at: message.edited_at,
        reply_to: message.reply_to.map(|target| target.id),
        attachments: message
            .attachments
            .into_iter()
            .map(|file| File {
                id: file.id,
                name: file.name,
                content_type: file.content_type,
                size: file.size,
                width: file.width,
                height: file.height,
            })
            .collect(),
    })
}

/* --------------------------------------------------------------- files */

/// A file in the store.
struct Object {
    key: String,
    content_type: String,
}

pub(super) async fn attachment(
    State(state): State<AppState>,
    origin: Origin,
    Path((interaction, attachment)): Path<(String, String)>,
    query: QueryValues,
) -> Response {
    let answer = read_attachment(&state, &origin, interaction, attachment, query).await;
    private(&state, answer)
}

async fn read_attachment(
    state: &AppState,
    origin: &Origin,
    interaction: String,
    attachment: String,
    query: QueryValues,
) -> Result<Response, Refusal> {
    let app = application(state, origin).await?;
    let preview = match query.text("preview")?.as_deref() {
        None | Some("0" | "false") => false,
        Some("1" | "true") => true,
        Some(_) => return Err(query.invalid("preview").into()),
    };
    let reading = state.clone();
    let (row, object, mut going) = state
        .database()
        .read(move |db| -> Result<_, Refusal> {
            let now = Timestamp::now();
            let open = open(db, app, &interaction, now)?;
            let object = Id::parse(&attachment)
                .map(|id| object(db, &reading, &open, id, preview, now))
                .transpose()?
                .flatten()
                .ok_or(Refusal::Missing)?;
            let going = reading.bot_reads().of(&open.row, now, |reading| reading.going.subscribe());
            Ok((open.row, object, going))
        })
        .await?;
    let stored = match state.storage().get(&object.key, None).await {
        Ok(stored) => stored,
        Err(StoreError::NotFound(_)) => return Err(Refusal::Missing),
        Err(error) => return Err(ApiError::internal(error).into()),
    };
    let length = stored.length;
    state
        .bot_reads()
        .charge(row.id, length, state.settings().bot_dispatch.read_bytes)?;
    // The interaction may have ended between the read above and the moment its
    // reading was begun, and then nobody says so again.
    let id = row.id;
    let pending = state
        .database()
        .read(move |db| -> Result<bool, Refusal> {
            Ok(interactions::find(db, id)?.is_some_and(|row| row.state == Phase::Pending))
        })
        .await?;
    if !pending {
        state.bot_reads().ended(id);
        return Err(Refusal::Ended);
    }

    let mut response = Response::new(Body::empty());
    let headers = response.headers_mut();
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    if let Ok(value) = HeaderValue::from_str(&object.content_type) {
        headers.insert(header::CONTENT_TYPE, value);
    }
    let left = Timestamp::now().until(row.expires_at);
    *response.body_mut() = assets::stream_until(stored, async move {
        tokio::select! {
            // Nothing is ever sent: it only ends, with the interaction.
            _ = going.changed() => {}
            () = tokio::time::sleep(left) => {}
        }
    });
    Ok(response)
}

/// The file `id` in the store, when it is in reach: the picture's preview or the
/// video's still when that is asked for and there is one.
fn object(
    db: &Connection,
    state: &AppState,
    open: &Open,
    id: Id,
    preview: bool,
    now: Timestamp,
) -> Result<Option<Object>, Refusal> {
    let mut messages: Vec<Id> = open.source.iter().chain(&open.replied_to).map(|(_, id)| *id).collect();
    if open.bot.history {
        state
            .bot_reads()
            .of(&open.row, now, |reading| messages.extend(reading.messages.keys()));
    }
    Ok(db
        .query_row(
            "SELECT a.\"ObjectKey\", a.\"ContentType\", a.\"PreviewObjectKey\", a.\"PreviewContentType\",
                    a.\"PosterObjectKey\", a.\"PosterContentType\"
             FROM \"MessageAttachments\" l
             JOIN \"Messages\" m ON m.\"Id\" = l.\"MessageId\"
             JOIN \"ImageAttachments\" a ON a.\"Id\" = l.\"AttachmentId\"
             WHERE l.\"AttachmentId\" = ?1 AND m.\"ChannelId\" = ?2 AND m.\"IsSystem\" = 0 AND a.\"IsEncrypted\" = 0
               AND m.\"Id\" IN (SELECT value FROM json_each(?3))
             LIMIT 1",
            params![id, open.row.channel, json_ids(&messages)],
            |row| {
                let still = |at: usize| -> rusqlite::Result<Option<Object>> {
                    let key: Option<String> = row.get(at)?;
                    Ok(key
                        .zip(row.get(at + 1)?)
                        .map(|(key, content_type)| Object { key, content_type }))
                };
                let smaller = if preview { still(2)?.or(still(4)?) } else { None };
                Ok(match smaller {
                    Some(smaller) => smaller,
                    None => Object { key: row.get(0)?, content_type: row.get(1)? },
                })
            },
        )
        .optional()?)
}

#[cfg(test)]
mod tests {
    use stellarr_messages::{Language, Messages};

    use super::*;

    fn asked(query: &str) -> Option<(usize, Option<Id>)> {
        Asked::of(&QueryValues::parse(Some(query), &Messages::new(Language::English)))
            .ok()
            .map(|asked| (asked.limit, asked.before))
    }

    #[test]
    fn a_page_is_one_to_a_hundred_messages_and_fifty_when_it_does_not_say() {
        assert_eq!(asked(""), Some((50, None)));
        assert_eq!(asked("limit=1"), Some((1, None)));
        assert_eq!(asked("limit=100"), Some((100, None)));
        for bad in ["limit=0", "limit=101", "limit=-1", "limit=ten", "limit=", "limit=1&limit=2"] {
            assert_eq!(asked(bad), None, "{bad}");
        }
        let id = Id::random();
        assert_eq!(asked(&format!("before={id}")), Some((50, Some(id))));
        assert_eq!(asked("before=m2"), None);
    }
}
