//! Posting through a webhook: `POST /api/webhooks/{id}/{secret}`, and
//! `POST /api/webhooks/{id}` with the secret in `Authorization: Bearer`.
//!
//! The sender is not signed in and sends neither a client header nor a
//! cookie, so neither route is `.authorized()`, and none of the pipeline's
//! checks that look at a session or a client version reaches it (the client
//! gate covers the paths of signing in alone, and the cross-site check only
//! looks at a request that carries the session cookie). The body is read here
//! and not by the `Json` extractor, because the Discord table of the contract
//! has to be applied field by field.
//!
//! ## The order of the checks
//!
//! 1. **The address.** An address that has had 30 lookups fail in the last
//!    minute is refused with 429 before anything about the request is read:
//!    not the id, not the secret. The answer is the same whatever the id is, so
//!    a limited address learns nothing about which ids exist, and it stays
//!    refused when it comes with a correct secret.
//! 2. **The secret.** The webhook is found and the secret compared in constant
//!    time with the stored hash (an unknown id is compared against a decoy, so
//!    it costs the same). Everything that is wrong here is one answer, 404 with
//!    no body, and counts as a failed lookup against the address.
//! 3. **The request.** Only now is the query, the `Idempotency-Key` and the
//!    body looked at (400, 413 for a body over the limit; a wrong content type
//!    was refused by the pipeline with 415, which says nothing about any id).
//!    A sender who has not shown the secret is told nothing about its body.
//! 4. **The webhook's allowance.** Of 30 posts a minute, taken once the
//!    secret has been shown and the request is well formed. It is taken after
//!    the secret on purpose: a wrong secret never reaches it, so nobody who
//!    only knows an id can use up a webhook's posts. A request refused for its
//!    body does not use it either. A retry that an idempotency key answers
//!    does, as it is a request of the secret's holder that reached the write.
//! 5. **The write.** One transaction re-reads the webhook (the URL may have
//!    been rotated or deleted since step 2), checks the instance's switch,
//!    answers an idempotency key already used, stores the message and writes
//!    the key. What is gone here is the same 404 and counts against the address
//!    as well.
//!
//! Nothing here ever logs, records or answers the secret or the posted
//! content.

use std::cell::RefCell;
use std::collections::HashSet;
use std::time::Duration;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use bytes::Bytes;
use http_body_util::{BodyExt, LengthLimitError, Limited};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use serde::de::{self, DeserializeSeed, Deserializer, MapAccess, Visitor};
use serde_json::Value;
use stellarr_messages::{MessageKey, Messages};

use super::store::{self, Webhook};
use super::{IDEMPOTENCY_WINDOW, MAX_CONTENT_UNITS};
use crate::auth::tokens;
use crate::http::{ApiError, ApiResult, Origin, Path, Problem, QueryValues, json_response, no_content};
use crate::messages::post::{self, Marker, Stored};
use crate::messages::{Reason, Stop, field_problem, trimmed, units};
use crate::state::AppState;
use crate::values::{Id, Timestamp};

/// The most a body may be, which the route's rules ask the pipeline for as
/// well.
pub const MAX_BODY_BYTES: usize = 16 * 1024;

/// What a secret longer than this is: wrong, without being hashed. The ones
/// the instance makes are 43 characters.
const MAX_SECRET_BYTES: usize = 256;

/// A hash that no secret has, which an unknown id is compared against so that
/// it costs what a wrong secret for a known one does.
const NO_SECRET: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Accepted, and ignored: the author and the label always come from the
/// webhook, and the rest has no meaning here.
const IGNORED: [&str; 5] = ["username", "avatar_url", "tts", "allowed_mentions", "flags"];

/// Refused by name, also beside `content`, so that nothing a sender meant to
/// show is dropped in silence.
const REFUSED: [&str; 6] = [
    "embeds",
    "components",
    "poll",
    "attachments",
    "thread_name",
    "applied_tags",
];

/// The longest name of a field that an answer repeats.
const MOST_NAME_CHARACTERS: usize = 64;

/// What `?wait=true` answers. These are Discord's own names, snake_case: the
/// one deliberate exception to the API's camelCase, because the senders this
/// route is made for were written against Discord and read this object.
#[derive(Serialize)]
struct Executed {
    id: Id,
    channel_id: Id,
    content: String,
}

pub async fn in_url(
    State(state): State<AppState>,
    origin: Origin,
    Path((id, secret)): Path<(String, String)>,
    query: QueryValues,
    body: Body,
) -> ApiResult<Response> {
    run(&state, &origin, &id, Some(secret), &query, body).await
}

pub async fn with_header(
    State(state): State<AppState>,
    origin: Origin,
    Path(id): Path<String>,
    query: QueryValues,
    body: Body,
) -> ApiResult<Response> {
    let secret = bearer(&origin.headers);
    run(&state, &origin, &id, secret, &query, body).await
}

/// The secret of `Authorization: Bearer <secret>`; none for anything else,
/// including a second `Authorization` header.
fn bearer(headers: &HeaderMap) -> Option<String> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    let (scheme, secret) = value.to_str().ok()?.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| secret.trim().to_string())
}

async fn run(
    state: &AppState,
    origin: &Origin,
    id: &str,
    secret: Option<String>,
    query: &QueryValues,
    body: Body,
) -> ApiResult<Response> {
    let messages = state.messages();

    // 1. A limited address is told so before anything else is looked at.
    if let Some(delay) = state.webhook_lookups().waiting(&origin.address) {
        return too_many(messages, delay);
    }

    // 2. The secret.
    let Some(hook) = find(state, id, secret.clone()).await? else {
        return Ok(missing(state, origin));
    };
    let secret = secret.unwrap_or_default();

    // 3. The request.
    let wait = query.flag("wait")?.unwrap_or(false);
    let key = idempotency_key(&origin.headers, messages)?;
    let bytes = read_body(&origin.headers, body).await?;
    let content = content_of(&bytes, messages)?;

    // 4. The webhook's allowance.
    if let Err(delay) = state.webhook_posts().try_acquire(hook.id) {
        return too_many(messages, delay);
    }

    // 5. The write.
    let digest = tokens::hash(&content);
    let message_texts = *messages;
    let hook_id = hook.id;
    let text = content.clone();
    let written = state
        .database()
        .write(move |tx| -> Result<Written, Stop> {
            // The URL may have been rotated or deleted, or the switch turned
            // off, since it was looked at.
            let Some(hook) = store::find(tx, hook_id)? else {
                return Ok(Written::Gone);
            };
            if !tokens::matches(&secret, &hook.secret_hash) || !store::enabled(tx)? {
                return Ok(Written::Gone);
            }
            if let Some(key) = &key {
                // A key that is past its five minutes is as good as gone,
                // whether or not housekeeping has swept it yet.
                tx.execute(
                    "DELETE FROM \"WebhookIdempotencyKeys\" WHERE \"WebhookId\" = ?1 AND \"Key\" = ?2 AND \"CreatedAt\" < ?3",
                    params![hook.id, key, Timestamp::now().minus(IDEMPOTENCY_WINDOW)],
                )?;
                let first: Option<(String, Id)> = tx
                    .query_row(
                        "SELECT \"ContentHash\", \"MessageId\" FROM \"WebhookIdempotencyKeys\" WHERE \"WebhookId\" = ?1 AND \"Key\" = ?2",
                        params![hook.id, key],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?;
                if let Some((first_digest, message)) = first {
                    // The first message may have been deleted since: what a
                    // repeat is answered with does not depend on it.
                    return Ok(if first_digest == digest {
                        Written::Repeated(message)
                    } else {
                        Written::Reused
                    });
                }
            }
            let stored = match post::post_integration(
                tx,
                &message_texts,
                hook.server,
                hook.author,
                hook.channel,
                &text,
                &Marker::webhook(),
            ) {
                Ok(stored) => stored,
                // The channel went without the trigger having reached the
                // webhook yet, which it does in the same transaction.
                Err(Stop::Refused(Reason::Gone, _)) => return Ok(Written::Gone),
                Err(other) => return Err(other),
            };
            if let Some(key) = &key {
                tx.execute(
                    "INSERT INTO \"WebhookIdempotencyKeys\" (\"WebhookId\", \"Key\", \"ContentHash\", \"MessageId\", \"CreatedAt\") VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![hook.id, key, digest, stored.message.id, Timestamp::now()],
                )?;
            }
            Ok(Written::Posted(Box::new(stored), hook))
        })
        .await;

    let (message, channel) = match written {
        Err(stop) => return Ok(stop.into_response(messages)),
        Ok(Written::Gone) => return Ok(missing(state, origin)),
        Ok(Written::Reused) => return conflict(messages),
        Ok(Written::Repeated(message)) => (message, hook.channel),
        Ok(Written::Posted(stored, hook)) => {
            let message = stored.message.id;
            // The message is stored: a failure to tell people of it is no
            // reason to tell the sender that it was not, since the sender
            // would send it again.
            if let Err(error) = post::announce(state, hook.server, hook.author, &stored).await {
                tracing::warn!("a webhook message was stored but could not be announced: {error:?}");
            }
            (message, hook.channel)
        }
    };
    if wait {
        return Ok(json_response(
            StatusCode::OK,
            &Executed {
                id: message,
                channel_id: channel,
                content,
            },
        ));
    }
    Ok(no_content())
}

/// The body, which is 413 when it is over [`MAX_BODY_BYTES`] whether its
/// length was declared or not. (`http::read_all` answers 400 for a body that
/// outgrows the limit after it was announced, which the contract's table does
/// not allow for this route.)
async fn read_body(headers: &HeaderMap, body: Body) -> Result<Bytes, ApiError> {
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    if declared.is_some_and(|length| length > MAX_BODY_BYTES as u64) {
        return Err(ApiError::TooLarge);
    }
    match Limited::new(body, MAX_BODY_BYTES).collect().await {
        Ok(collected) => Ok(collected.to_bytes()),
        Err(error) if error.downcast_ref::<LengthLimitError>().is_some() => Err(ApiError::TooLarge),
        Err(_) => Err(ApiError::bad_request()),
    }
}

/// What the write came to.
enum Written {
    /// The webhook, its channel or the switch was gone by the time it was
    /// asked.
    Gone,
    /// The key was used with other content.
    Reused,
    /// The key was used with this content, for this message.
    Repeated(Id),
    Posted(Box<Stored>, Webhook),
}

/// The webhook the URL names when the secret is its own and the instance lets
/// webhooks be used; none otherwise, for any reason.
async fn find(state: &AppState, id: &str, secret: Option<String>) -> Result<Option<Webhook>, ApiError> {
    let id = Id::parse(id);
    let secret = secret.filter(|secret| !secret.is_empty() && secret.len() <= MAX_SECRET_BYTES);
    state
        .database()
        .read(move |db| -> Result<Option<Webhook>, ApiError> {
            let found = match id {
                Some(id) => store::find(db, id)?,
                None => None,
            };
            let stored = found.as_ref().map_or(NO_SECRET, |hook| hook.secret_hash.as_str());
            let right = secret
                .as_deref()
                .is_some_and(|secret| tokens::matches(secret, stored));
            let Some(found) = found.filter(|_| right) else {
                return Ok(None);
            };
            Ok(store::enabled(db)?.then_some(found))
        })
        .await
}

/// The one answer to every lookup that fails: 404 with no body. It counts
/// against the address.
fn missing(state: &AppState, origin: &Origin) -> Response {
    state.webhook_lookups().record(origin.address.clone());
    axum::response::IntoResponse::into_response(ApiError::not_found())
}

/// 429, with how long to wait in whole seconds (at least one).
fn too_many(messages: &Messages, wait: Duration) -> ApiResult<Response> {
    let seconds = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
    let seconds = seconds.max(1);
    let title = messages.get(MessageKey::WebhookRateLimited, &[("seconds", &seconds)])?;
    let mut response = axum::response::IntoResponse::into_response(
        Problem::new(StatusCode::TOO_MANY_REQUESTS).title(title),
    );
    response.headers_mut().insert(
        header::RETRY_AFTER,
        HeaderValue::from_str(&seconds.to_string()).map_err(ApiError::internal)?,
    );
    Ok(response)
}

fn conflict(messages: &Messages) -> ApiResult<Response> {
    let title = messages.get(MessageKey::WebhookIdempotencyKeyReused, &[])?;
    Ok(axum::response::IntoResponse::into_response(
        Problem::new(StatusCode::CONFLICT)
            .title(title)
            .with("code", "idempotency-key-reused"),
    ))
}

/// The `Idempotency-Key`: none when it is not sent, 1 to 64 visible ASCII
/// characters when it is. Sending it twice is not sending a key.
fn idempotency_key(headers: &HeaderMap, messages: &Messages) -> Result<Option<String>, ApiError> {
    let mut values = headers.get_all("idempotency-key").iter();
    let Some(first) = values.next() else {
        return Ok(None);
    };
    let key = first
        .to_str()
        .ok()
        .filter(|key| (1..=64).contains(&key.len()) && key.bytes().all(|byte| (0x21..=0x7e).contains(&byte)));
    match key {
        Some(key) if values.next().is_none() => Ok(Some(key.to_string())),
        _ => Err(field_problem(
            "Idempotency-Key",
            messages,
            MessageKey::WebhookIdempotencyKeyInvalid,
            &[],
        )),
    }
}

/// The members of a JSON object in the order they came, which refuses a
/// member that is there twice and says which. serde would accept it for a
/// member it does not model, and the last one would win.
struct Members<'a> {
    repeated: &'a RefCell<Option<String>>,
}

impl<'de> DeserializeSeed<'de> for Members<'_> {
    type Value = Vec<(String, Value)>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Members<'_> {
    type Value = Vec<(String, Value)>;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut seen = HashSet::new();
        let mut members = Vec::new();
        while let Some(name) = map.next_key::<String>()? {
            if !seen.insert(name.clone()) {
                *self.repeated.borrow_mut() = Some(name);
                return Err(de::Error::custom("a member appears twice"));
            }
            members.push((name, map.next_value::<Value>()?));
        }
        Ok(members)
    }
}

/// A name as an answer may repeat it.
fn shown(name: &str) -> String {
    name.chars().take(MOST_NAME_CHARACTERS).collect()
}

/// `content`, trimmed, of a body that follows the table of the contract:
///
/// | Member | Answer |
/// | --- | --- |
/// | `username`, `avatar_url`, `tts`, `allowed_mentions`, `flags` | ignored, whatever the value |
/// | `embeds`, `components`, `poll`, `attachments`, `thread_name`, `applied_tags` | 400 naming it, also beside `content` |
/// | `payload_json`, `files` | 415: they only come in a form |
/// | a member twice, or any other | 400 naming it |
/// | `content` | required, text, not blank, at most 2,000 UTF-16 units |
fn content_of(bytes: &[u8], messages: &Messages) -> Result<String, ApiError> {
    let repeated = RefCell::new(None);
    let mut reader = serde_json::Deserializer::from_slice(bytes);
    let read = Members { repeated: &repeated }
        .deserialize(&mut reader)
        .and_then(|members| reader.end().map(|()| members));
    let members = match read {
        Ok(members) => members,
        Err(_) => {
            return Err(match repeated.into_inner() {
                Some(name) => {
                    let name = shown(&name);
                    field_problem(&name, messages, MessageKey::WebhookFieldRepeated, &[("field", &name)])
                }
                None => field_problem("body", messages, MessageKey::WebhookBodyInvalid, &[]),
            });
        }
    };

    if members
        .iter()
        .any(|(name, _)| name == "payload_json" || name == "files" || name.starts_with("files["))
    {
        return Err(ApiError::status(StatusCode::UNSUPPORTED_MEDIA_TYPE));
    }
    if let Some((name, _)) = members.iter().find(|(name, _)| REFUSED.contains(&name.as_str())) {
        return Err(field_problem(
            name,
            messages,
            MessageKey::WebhookFieldUnsupported,
            &[("field", name)],
        ));
    }
    if let Some((name, _)) = members
        .iter()
        .find(|(name, _)| name != "content" && !IGNORED.contains(&name.as_str()))
    {
        let name = shown(name);
        return Err(field_problem(
            &name,
            messages,
            MessageKey::WebhookFieldUnknown,
            &[("field", &name)],
        ));
    }

    let text = members
        .iter()
        .find_map(|(name, value)| (name == "content").then_some(value))
        .and_then(Value::as_str)
        .map(trimmed)
        .filter(|text| !text.is_empty() && units(text) <= MAX_CONTENT_UNITS);
    match text {
        Some(text) => Ok(text.to_string()),
        None => Err(field_problem(
            "content",
            messages,
            MessageKey::WebhookContentInvalid,
            &[("max", &MAX_CONTENT_UNITS)],
        )),
    }
}

#[cfg(test)]
mod tests;
