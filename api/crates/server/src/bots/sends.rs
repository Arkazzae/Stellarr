//! What a bot posts on its own: the frame `message.send` and its answers, and
//! the frame `destinations.changed`, which tells the worker where it may post
//! (`sdk/BOT-CONTRACT.md`, section 5, *Messages of its own*).
//!
//! A reply is let in by the member who invoked the command. Nobody asked for
//! what is sent here, so everything rests on what two owners agreed to: the
//! instance's owner approved a manifest with the permission `messages.send`,
//! and the server's owner accepted it and chose the channels. [`standing`] is
//! that question for one installation, and both the list the worker is given
//! and the transaction that stores a message ask it.
//!
//! A message is settled in one write transaction, which holds the single
//! writer: after a channel was taken away, a revision accepted, a credential
//! rotated or a bot disabled or uninstalled, nothing is stored that the change
//! forbids. In that transaction, in this order:
//!
//! 1. the credential of the connection is still the application's and the
//!    application is enabled, and the installation is the application's own
//!    (`unknown_installation`);
//! 2. the installation may send (`not_permitted`): its owner accepted the
//!    operator, its revision is inside its limit, and that revision and the
//!    current one both have the permission, so that an approval which takes the
//!    permission away counts at once;
//! 3. the channel is one the server's owner chose for this
//!    (`channel_not_allowed`), which is also the answer for a channel that is
//!    gone or was never there;
//! 4. the key, which is the channel's: a repeat with the same text gets the
//!    first message's id and posts nothing, whether or not that message still
//!    exists, and one with another text is a `conflict`;
//! 5. the rate (`rate_limited`), which only what is stored counts against.
//!
//! The message is stored as any integration's is (`post::post_integration`):
//! as the installation's author, marked as a bot's, with neither an invoker
//! nor a command.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Map, Value};

use super::digest;
use super::store::{self, App, Held};
use crate::http::ApiError;
use crate::messages::post::{self, Marker, Stored};
use crate::messages::{Reason, Stop, trimmed, units};
use crate::state::AppState;
use crate::values::{Id, Timestamp};

/// The permission a manifest asks for, and the name `ready.features` has for
/// the frames of this module.
pub const PERMISSION: &str = "messages.send";
/// How long a key answers a repeat of its message.
pub const KEY_WINDOW: Duration = Duration::from_secs(24 * 60 * 60);
/// The most channels one installation may post in, so that what a worker is
/// told of an installation always fits one frame.
pub const MAX_CHANNELS: usize = 100;

/// The most UTF-16 units of a message's text, as of a reply's.
const MAX_TEXT_UNITS: usize = 2_000;
/// The most characters of a key.
const MAX_KEY: usize = 64;

/// An answer to `message.send`: `message.result` or `message.error`. It names
/// the installation, the channel and the key as the worker wrote them, or null
/// for one that was not text.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    #[serde(rename = "type")]
    kind: &'static str,
    installation_id: Option<String>,
    channel_id: Option<String>,
    key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retry_after_ms: Option<u64>,
}

/// A frame that keeps the rules of the text and the key. The ids are what the
/// worker wrote, which need not be ids.
#[derive(Debug, PartialEq, Eq)]
struct Wanted {
    installation: String,
    channel: String,
    key: String,
    text: String,
}

/// Reads a frame of type `message.send`: `installationId`, `channelId`, `key`
/// and `text`, all text and nothing else beside them. The key is 1 to 64
/// visible ASCII characters. The text is measured and kept trimmed, as a
/// reply's is.
fn wanted(fields: &Map<String, Value>) -> Option<Wanted> {
    let known = |key: &String| {
        matches!(key.as_str(), "type" | "installationId" | "channelId" | "key" | "text")
    };
    let text_of = |name: &str| fields.get(name).and_then(Value::as_str);
    let key = text_of("key")?;
    let text = trimmed(text_of("text")?);
    let valid = fields.keys().all(known)
        && (1..=MAX_KEY).contains(&key.len())
        && key.bytes().all(|byte| (0x21..=0x7e).contains(&byte))
        && (1..=MAX_TEXT_UNITS).contains(&units(text));
    let (installation, channel) = (text_of("installationId")?, text_of("channelId")?);
    valid.then(|| Wanted {
        installation: installation.to_string(),
        channel: channel.to_string(),
        key: key.to_string(),
        text: text.to_string(),
    })
}

/// What the transaction came to.
enum Settled {
    Refused(&'static str),
    Limited(Duration),
    /// The key was used for this very message.
    Repeated(Id),
    Posted {
        stored: Box<Stored>,
        server: Id,
        author: Id,
    },
}

/// The worker of `app`, connected with the credential whose hash is `hash`,
/// sent a message. `None` when it could not be settled: nothing was stored and
/// the worker, which has no answer, sends it again with the same key.
pub async fn on_send(
    state: &AppState,
    app: Id,
    hash: &str,
    fields: &Map<String, Value>,
) -> Option<Answer> {
    let named = |name: &str| fields.get(name).and_then(Value::as_str).map(str::to_string);
    let mut answer = Answer {
        kind: "message.error",
        installation_id: named("installationId"),
        channel_id: named("channelId"),
        key: named("key"),
        message_id: None,
        code: None,
        retry_after_ms: None,
    };
    let Some(wanted) = wanted(fields) else {
        answer.code = Some("invalid_message");
        return Some(answer);
    };
    let (working, hash) = (state.clone(), hash.to_string());
    let settled = state
        .database()
        .write(move |tx| -> Result<Settled, ApiError> {
            if !store::credential_stands(tx, app, &hash)? {
                return Ok(Settled::Refused("unknown_installation"));
            }
            settle(tx, &working, app, &wanted, Timestamp::now())
        })
        .await;
    match settled {
        Err(error) => {
            tracing::error!("a message of a bot could not be settled: {error:?}");
            return None;
        }
        Ok(Settled::Refused(code)) => answer.code = Some(code),
        Ok(Settled::Limited(wait)) => {
            answer.code = Some("rate_limited");
            let wait = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX);
            answer.retry_after_ms = Some(wait.saturating_add(1));
        }
        Ok(Settled::Repeated(message)) => {
            answer.kind = "message.result";
            answer.message_id = Some(message);
        }
        Ok(Settled::Posted {
            stored,
            server,
            author,
        }) => {
            // The message is stored: failing to tell people of it is no
            // reason to tell the worker that it was not.
            if let Err(error) = post::announce(state, server, author, &stored).await {
                tracing::warn!("a bot's message was stored but could not be announced: {error:?}");
            }
            answer.kind = "message.result";
            answer.message_id = Some(stored.message.id);
        }
    }
    Some(answer)
}

fn settle(
    tx: &Connection,
    state: &AppState,
    app: Id,
    wanted: &Wanted,
    now: Timestamp,
) -> Result<Settled, ApiError> {
    let app = store::find(tx, app)?;
    let held = match (&app, Id::parse(&wanted.installation)) {
        (Some(app), Some(id)) => store::held_by_id(tx, app.id, id)?,
        _ => None,
    };
    let (Some(app), Some(held)) = (app, held) else {
        return Ok(Settled::Refused("unknown_installation"));
    };
    if !Standing::of(tx, &app, PERMISSION, now)?.may(tx, &held)? {
        return Ok(Settled::Refused("not_permitted"));
    }
    let channel = Id::parse(&wanted.channel);
    let chosen = store::message_channels(tx, held.id)?;
    let Some(channel) = channel.filter(|channel| chosen.contains(channel)) else {
        return Ok(Settled::Refused("channel_not_allowed"));
    };

    let text_digest = digest::message(state.sealer(), &wanted.text);
    // A key past its window is as good as gone, whether or not housekeeping
    // has swept it yet.
    tx.execute(
        "DELETE FROM \"BotMessageKeys\"
         WHERE \"InstallationId\" = ?1 AND \"ChannelId\" = ?2 AND \"Key\" = ?3 AND \"CreatedAt\" < ?4",
        params![held.id, channel, wanted.key, now.minus(KEY_WINDOW)],
    )?;
    let first: Option<(String, Id)> = tx
        .query_row(
            "SELECT \"TextDigest\", \"MessageId\" FROM \"BotMessageKeys\"
             WHERE \"InstallationId\" = ?1 AND \"ChannelId\" = ?2 AND \"Key\" = ?3",
            params![held.id, channel, wanted.key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((first_digest, message)) = first {
        return Ok(if first_digest == text_digest {
            Settled::Repeated(message)
        } else {
            Settled::Refused("conflict")
        });
    }

    if let Some(wait) = state.bot_messages().waiting(&held.id) {
        return Ok(Settled::Limited(wait));
    }
    let stored = match post::post_integration(
        tx,
        state.messages(),
        held.server,
        held.author,
        channel,
        &wanted.text,
        &Marker::bot_unasked(),
    ) {
        Ok(stored) => stored,
        // The channel went in a way no trigger has reached yet.
        Err(Stop::Refused(Reason::Gone, _)) => {
            return Ok(Settled::Refused("channel_not_allowed"));
        }
        Err(other) => {
            return Err(ApiError::internal(format!(
                "a message of a bot was refused: {other:?}"
            )));
        }
    };
    tx.execute(
        "INSERT INTO \"BotMessageKeys\" (\"InstallationId\", \"ChannelId\", \"Key\", \"TextDigest\", \"MessageId\", \"CreatedAt\")
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![held.id, channel, wanted.key, text_digest, stored.message.id, now],
    )?;
    state.bot_messages().record(held.id);
    Ok(Settled::Posted {
        stored: Box::new(stored),
        server: held.server,
        author: held.author,
    })
}

/// What of an application decides whether its installations may do what
/// `permission` lets them, read once for all of them.
pub(super) struct Standing<'a> {
    app: &'a App,
    permission: &'static str,
    grace: Duration,
    now: Timestamp,
    /// The current revision has the permission.
    current: bool,
}

impl<'a> Standing<'a> {
    pub(super) fn of(
        db: &Connection,
        app: &'a App,
        permission: &'static str,
        now: Timestamp,
    ) -> Result<Standing<'a>, ApiError> {
        Ok(Standing {
            app,
            permission,
            grace: store::grace(db)?,
            now,
            current: asks(db, app, &app.current_version, permission)?,
        })
    }

    /// Whether the installation may do it at all, wherever that is.
    pub(super) fn may(&self, db: &Connection, held: &Held) -> Result<bool, ApiError> {
        Ok(self.current
            && self.app.enabled
            && !self.suspended(db, held)?
            && (held.version == self.app.current_version
                || asks(db, self.app, &held.version, self.permission)?))
    }

    /// The installation waits for its owner: for an operator to be accepted, or
    /// for a revision whose limit has run out.
    fn suspended(&self, db: &Connection, held: &Held) -> rusqlite::Result<bool> {
        let operator = held.operator_name == self.app.operator_name
            && held.operator_url == self.app.operator_url;
        Ok(!operator
            || store::limit(db, held, self.app, self.grace)?.is_some_and(|limit| limit <= self.now))
    }
}

/// Whether the revision's manifest has the permission.
fn asks(db: &Connection, app: &App, version: &str, permission: &str) -> Result<bool, ApiError> {
    let revision = store::revision(db, app.id, version)?.ok_or_else(|| {
        ApiError::internal(format!("bot {} has no revision {version}", app.slug))
    })?;
    Ok(revision.manifest()?.may(permission))
}

/// Where an application's worker may post: the channels of each installation
/// that has any now. What a worker is told of an installation it may not send
/// for is nothing.
pub type Destinations = BTreeMap<Id, Vec<Id>>;

/// The list of `app`'s destinations as it is now.
pub fn destinations(db: &Connection, app: Id, now: Timestamp) -> Result<Destinations, ApiError> {
    let mut found = Destinations::new();
    let Some(app) = store::find(db, app)? else {
        return Ok(found);
    };
    let standing = Standing::of(db, &app, PERMISSION, now)?;
    if !standing.current || !app.enabled {
        return Ok(found);
    }
    let mut asked: HashMap<String, bool> = HashMap::new();
    for held in store::held_of(db, app.id)? {
        let asks = match asked.get(&held.version) {
            Some(asks) => *asks,
            None => {
                let asks = asks(db, &app, &held.version, PERMISSION)?;
                asked.insert(held.version.clone(), asks);
                asks
            }
        };
        if !asks || standing.suspended(db, &held)? {
            continue;
        }
        let mut channels = store::message_channels(db, held.id)?;
        channels.sort_unstable();
        if !channels.is_empty() {
            found.insert(held.id, channels);
        }
    }
    Ok(found)
}

/// One installation in `destinations.changed`: every channel it may post in,
/// none when it may no longer post at all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Destination {
    installation_id: Id,
    channel_ids: Vec<Id>,
}

/// `destinations.changed`.
#[derive(Debug, Serialize)]
pub struct DestinationsChanged {
    #[serde(rename = "type")]
    kind: &'static str,
    installations: Vec<Destination>,
    /// Another frame of the same news follows.
    more: bool,
}

/// An id in quotes and a comma.
const ID_BYTES: usize = 39;
/// The rest of one installation in the frame.
const ENTRY_BYTES: usize = 80;
/// What the entries of one frame may hold, leaving room for its envelope.
const FRAME_BYTES: usize = super::gateway::MAX_FRAME_BYTES - 256;
const _: () = assert!(ENTRY_BYTES + MAX_CHANNELS * ID_BYTES < FRAME_BYTES);

/// The frames that tell a worker the whole list, after `ready`: at least one,
/// also when it may post nowhere, so that the worker knows that it has it all.
pub fn whole(destinations: &Destinations) -> Vec<DestinationsChanged> {
    frames(changes(&Destinations::new(), destinations))
}

/// The frames that tell a worker what is not as it was last told; none when
/// nothing is.
pub fn news(told: &Destinations, now: &Destinations) -> Vec<DestinationsChanged> {
    let changes = changes(told, now);
    if changes.is_empty() {
        Vec::new()
    } else {
        frames(changes)
    }
}

fn changes(told: &Destinations, now: &Destinations) -> Vec<Destination> {
    let gone = told.keys().filter(|id| !now.contains_key(*id));
    let gone = gone.map(|id| Destination {
        installation_id: *id,
        channel_ids: Vec::new(),
    });
    let new = now.iter().filter(|(id, channels)| told.get(*id) != Some(*channels));
    gone.chain(new.map(|(id, channels)| Destination {
        installation_id: *id,
        channel_ids: channels.clone(),
    }))
    .collect()
}

fn frames(entries: Vec<Destination>) -> Vec<DestinationsChanged> {
    let mut frames = vec![Vec::new()];
    let mut bytes = 0;
    for entry in entries {
        let size = ENTRY_BYTES + entry.channel_ids.len() * ID_BYTES;
        if bytes + size > FRAME_BYTES {
            frames.push(Vec::new());
            bytes = 0;
        }
        bytes += size;
        frames.last_mut().expect("there is always a frame").push(entry);
    }
    let last = frames.len() - 1;
    let frame = |(at, installations)| DestinationsChanged {
        kind: "destinations.changed",
        installations,
        more: at < last,
    };
    frames.into_iter().enumerate().map(frame).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(value: Value) -> Option<Wanted> {
        let Value::Object(fields) = value else {
            panic!("an object")
        };
        wanted(&fields)
    }

    fn frame(patch: impl FnOnce(&mut Value)) -> Value {
        let mut value = json!({
            "type": "message.send", "installationId": "i", "channelId": "c", "key": "k", "text": "8"
        });
        patch(&mut value);
        value
    }

    #[test]
    fn a_message_holds_an_installation_a_channel_a_key_and_text_and_nothing_else() {
        assert!(read(frame(|_| {})).is_some());
        for name in ["installationId", "channelId", "key", "text"] {
            assert_eq!(read(frame(|v| v[name] = 8.into())), None, "{name}");
            assert_eq!(read(frame(|v| v[name] = Value::Null)), None, "{name}");
            let without = frame(|v| {
                v.as_object_mut().unwrap().remove(name);
            });
            assert_eq!(read(without), None, "{name}");
        }
        for name in ["authorId", "replyTo", "mentions", "embeds"] {
            assert_eq!(read(frame(|v| v[name] = "x".into())), None, "{name}");
        }
    }

    #[test]
    fn a_key_is_1_to_64_visible_ascii_characters() {
        let key = |key: &str| read(frame(|v| v["key"] = key.into())).is_some();
        assert!(key("a") && key("push/1024:~!") && key(&"a".repeat(64)));
        for bad in ["", " ", "a b", "a\n", "ż", "a\u{7f}", &"a".repeat(65)] {
            assert!(!key(bad), "{bad:?}");
        }
    }

    #[test]
    fn the_text_is_measured_and_kept_trimmed_as_a_reply_s_is() {
        let text = |text: &str| read(frame(|v| v["text"] = text.into())).map(|wanted| wanted.text);
        assert_eq!(text(" 8 \n\u{a0}").as_deref(), Some("8"));
        assert_eq!(text(" \n\u{2003}"), None);
        assert_eq!(text(&format!(" {} ", "a".repeat(2000))), Some("a".repeat(2000)));
        assert_eq!(text(&"a".repeat(2001)), None);
        assert!(text(&format!("{}😀", "a".repeat(1998))).is_some());
        assert_eq!(text(&format!("{}😀", "a".repeat(1999))), None);
    }

    fn list(installations: usize, channels: usize) -> Destinations {
        (0..installations)
            .map(|_| (Id::random(), (0..channels).map(|_| Id::random()).collect()))
            .collect()
    }

    #[test]
    fn a_worker_is_told_the_whole_list_even_when_it_is_empty() {
        let told = serde_json::to_value(whole(&Destinations::new())).unwrap();
        assert_eq!(told, json!([{ "type": "destinations.changed", "installations": [], "more": false }]));
    }

    #[test]
    fn a_long_list_is_cut_into_frames_that_each_fit_the_limit_and_the_last_says_so() {
        let list = list(60, MAX_CHANNELS);
        let frames = whole(&list);
        assert!(frames.len() > 1);
        let mut seen = Destinations::new();
        for (at, frame) in frames.iter().enumerate() {
            let text = serde_json::to_string(frame).unwrap();
            assert!(text.len() <= crate::bots::gateway::MAX_FRAME_BYTES, "{}", text.len());
            assert_eq!(frame.more, at + 1 < frames.len());
            for entry in &frame.installations {
                seen.insert(entry.installation_id, entry.channel_ids.clone());
            }
        }
        assert_eq!(seen, list);
    }

    #[test]
    fn news_names_what_changed_and_an_installation_that_is_gone_has_no_channels() {
        let before = list(3, 2);
        assert!(news(&before, &before).is_empty());
        let mut after = before.clone();
        let ids: Vec<Id> = before.keys().copied().collect();
        after.remove(&ids[0]);
        after.get_mut(&ids[1]).unwrap().pop();
        let told = news(&before, &after);
        assert_eq!(told.len(), 1);
        assert_eq!(
            told[0].installations,
            [
                Destination {
                    installation_id: ids[0],
                    channel_ids: vec![]
                },
                Destination {
                    installation_id: ids[1],
                    channel_ids: after[&ids[1]].clone()
                },
            ]
        );
    }
}
