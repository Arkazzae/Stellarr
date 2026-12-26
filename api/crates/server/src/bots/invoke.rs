//! Invoking a command: `POST /api/channels/{channelId}/commands`
//! (`sdk/BOT-CONTRACT.md`, section 4 points 2, 3 and 6, section 5 from
//! `command.invoke` to *Limits*, and Appendix C.2).
//!
//! Everything is decided in one write transaction, in this order, so that a
//! refusal stores nothing and takes no slow-mode time:
//!
//! 1. 404 for whatever is unknown or not usable by the caller: the channel, the
//!    installation, the command (the checks of `commands`, run again here as
//!    the contract requires), a request id that is none of those.
//! 2. 400 for the arguments, each fault named `args.<option>`.
//! 3. The request id: a repeat by the same member of the same installation,
//!    channel and id within five minutes answers the interaction's current
//!    state, for the same command and arguments, and 409 `request_reused` for
//!    others. It comes before everything below, so a repeat is answered
//!    whether or not the worker is there, the member has to wait for slow mode,
//!    or a limit is reached; it dispatches nothing and counts for nothing.
//! 4. 503 `bot_unavailable` while the worker is not `Online` (inside the 30
//!    seconds after it closed, or after them) or the instance has stopped
//!    dispatching to it (`breaker`: five timeouts in a row; the pause, then one
//!    invocation as a trial).
//! 5. 429 with `Retry-After` and a `code`: `rate_limited` (5 invocations per
//!    10 seconds per member), `pending_limit` (64 pending per installation),
//!    `bot_saturated` (256 per application), then slow mode (`slow_mode`,
//!    the answer of a message, `manageChannels` exempt).
//! 6. Acceptance: the invoker's post time, the interaction row (pending,
//!    expiring 15 seconds on, or 5 minutes for a bot that may read the channel
//!    while it answers, the journal's highest sequence number).
//!
//! After the commit the frame `command.invoke` goes to the worker, once. A
//! worker that left between the check and the send misses it; nothing is
//! queued, and the caller's interaction times out.
//!
//! The `requestId` is 1 to 64 visible ASCII characters (U+0021 to U+007E).
//! `actorId` is the first 128 bits of HMAC-SHA-256, keyed with the
//! installation's `ActorKey`, of the 16 bytes of the member's account id (the
//! UUID's binary form, not its text), in base64url without padding.

use std::time::Duration;

use aws_lc_rs::hmac;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use stellarr_messages::{MessageKey, Messages};

use super::arguments::{self, Checked};
use super::commands::{self, Exposed};
use super::gateway::{self, Presence};
use super::interactions::{self, Acceptance, Interaction, State as Phase, Trigger};
use super::playing::{self, Seat};
use super::{hooks, store};
use crate::auth::Caller;
use crate::encoding::base64_url;
use crate::http::{ApiError, ApiResult, Json, Path, Problem, json_response};
use crate::messages::{field_problem, post::slow_mode_wait};
use crate::permissions::membership::ActiveServer;
use crate::permissions::privileges::MANAGE_CHANNELS;
use crate::state::AppState;
use crate::values::{Id, Timestamp};

/// The most characters of a request id.
const MAX_REQUEST_ID: usize = 64;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Invocation {
    installation_id: Option<Value>,
    name: Option<Value>,
    args: Option<Value>,
    request_id: Option<Value>,
}

/// The body of an answer: the 202 of an accepted invocation, and what a repeat
/// of its request id answers, which by then may be an end.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    interaction_id: Id,
    state: &'static str,
    expires_at: Timestamp,
    message_id: Option<Id>,
}

impl Status {
    fn of(row: &Interaction) -> Status {
        Status {
            interaction_id: row.id,
            state: row.state.word(),
            expires_at: row.expires_at,
            message_id: row.message_id,
        }
    }
}

/// The frame a worker is sent for an accepted invocation (section 5), and
/// nothing else.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CommandInvoke {
    #[serde(rename = "type")]
    kind: &'static str,
    interaction_id: Id,
    installation_id: Id,
    server_id: Id,
    channel_id: Id,
    actor_id: String,
    manifest_version: String,
    name: String,
    args: Map<String, Value>,
    /// Where the member sits, for a bot that may play there and no other.
    #[serde(skip_serializing_if = "Option::is_none")]
    voice: Option<Option<Seat>>,
    expires_at: Timestamp,
    ttl_ms: u64,
}

/// Which limit refused an invocation.
#[derive(Debug, Clone, Copy)]
pub(super) enum Limit {
    Rate,
    Pending,
    Saturated,
}

impl Limit {
    fn code(self) -> &'static str {
        match self {
            Limit::Rate => "rate_limited",
            Limit::Pending => "pending_limit",
            Limit::Saturated => "bot_saturated",
        }
    }

    fn message(self) -> MessageKey {
        match self {
            Limit::Rate => MessageKey::BotRateLimited,
            Limit::Pending => MessageKey::BotPendingLimit,
            Limit::Saturated => MessageKey::BotSaturated,
        }
    }
}

/// What the transaction came to.
enum Outcome {
    /// Nothing the caller may use: 404.
    Gone,
    /// A repeat of a request id: the interaction as it is.
    Repeat(Box<Interaction>),
    /// A request id used for something else: 409.
    Reused,
    Unavailable,
    Limited(Limit, Duration),
    /// Slow mode: the whole seconds to wait.
    SlowMode(i64),
    Accepted(Box<Accepted>),
}

struct Accepted {
    row: Interaction,
    app: Id,
    frame: CommandInvoke,
}

/// The actor id of a member for an installation: see the module's text.
pub fn actor_id(key: &[u8], user: Id) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, key);
    let tag = hmac::sign(&key, user.as_bytes());
    base64_url(&tag.as_ref()[..16])
}

/// A request id of 1 to 64 visible ASCII characters.
fn request_id_of(messages: &Messages, value: Option<&Value>) -> Result<String, ApiError> {
    match value {
        Some(Value::String(text))
            if !text.is_empty()
                && text.len() <= MAX_REQUEST_ID
                && text.bytes().all(|byte| (0x21..=0x7e).contains(&byte)) =>
        {
            Ok(text.clone())
        }
        _ => Err(field_problem("requestId", messages, MessageKey::BotRequestIdInvalid, &[])),
    }
}

/// What the caller asked for, as far as it can be read before the database is.
struct Request {
    user: Id,
    server: Id,
    channel: Id,
    installation: Id,
    name: String,
    args: Option<Value>,
    request_id: String,
}

pub async fn invoke(
    State(state): State<AppState>,
    caller: Caller,
    ActiveServer(server): ActiveServer,
    Path(channel): Path<Id>,
    Json(body): Json<Invocation>,
) -> ApiResult<Response> {
    let messages = *state.messages();
    let request_id = request_id_of(&messages, body.request_id.as_ref())?;
    // What names nothing is not found, as an unknown installation is.
    let installation = body
        .installation_id
        .as_ref()
        .and_then(Value::as_str)
        .and_then(Id::parse);
    let name = body.name.as_ref().and_then(Value::as_str).map(str::to_string);
    let (Some(installation), Some(name)) = (installation, name) else {
        return Err(ApiError::not_found());
    };
    let request = Request {
        user: caller.user,
        server,
        channel,
        installation,
        name,
        args: body.args,
        request_id,
    };

    let working = state.clone();
    let outcome = state
        .database()
        .write(move |tx| -> Result<Outcome, ApiError> { decide(tx, &working, &messages, request) })
        .await?;

    match outcome {
        Outcome::Gone => Err(ApiError::not_found()),
        Outcome::Repeat(row) => {
            let status = if row.state == Phase::Pending {
                StatusCode::ACCEPTED
            } else {
                StatusCode::OK
            };
            Ok(json_response(status, &Status::of(&row)))
        }
        Outcome::Reused => Ok(Problem::new(StatusCode::CONFLICT)
            .title(messages.get(MessageKey::BotRequestReused, &[])?)
            .with("code", "request_reused")
            .into_response()),
        Outcome::Unavailable => Ok(Problem::new(StatusCode::SERVICE_UNAVAILABLE)
            .title(messages.get(MessageKey::BotWorkerUnavailable, &[])?)
            .with("code", "bot_unavailable")
            .into_response()),
        Outcome::Limited(limit, wait) => {
            let seconds = whole_seconds(wait);
            let problem = Problem::new(StatusCode::TOO_MANY_REQUESTS)
                .title(messages.get(limit.message(), &[("seconds", &seconds)])?)
                .with("code", limit.code());
            with_retry_after(problem, seconds)
        }
        Outcome::SlowMode(seconds) => {
            // The answer of a message in slow mode (`Stop::SlowMode`: the same
            // status, title, detail and header), which has no code; this one
            // adds `slow_mode`.
            let problem = Problem::new(StatusCode::TOO_MANY_REQUESTS)
                .title(messages.get(MessageKey::SlowModeActive, &[])?)
                .detail(messages.get(MessageKey::SlowModeWait, &[("seconds", &seconds)])?)
                .with("code", "slow_mode");
            with_retry_after(problem, u64::try_from(seconds).unwrap_or(1))
        }
        Outcome::Accepted(accepted) => {
            let Accepted { row, app, mut frame } = *accepted;
            // The row is stored; what the worker is told is the time that is
            // left now. A worker that is not there misses the frame.
            frame.ttl_ms = u64::try_from(Timestamp::now().until(row.expires_at).as_millis()).unwrap_or(0);
            // The breaker keeps the connection the frame went to: a timeout
            // after that connection was lost or superseded is not counted.
            if let Some(connection) = gateway::send_on(&state, app, &frame) {
                state.bot_gateway().breaker().sent(app, row.id, connection);
            }
            state.bot_interactions_alarm().ring();
            Ok(json_response(StatusCode::ACCEPTED, &Status::of(&row)))
        }
    }
}

/// How long to wait, in whole seconds, at least one.
fn whole_seconds(wait: Duration) -> u64 {
    (wait.as_secs() + u64::from(wait.subsec_nanos() > 0)).max(1)
}

fn with_retry_after(problem: Problem, seconds: u64) -> ApiResult<Response> {
    let mut response = problem.into_response();
    response.headers_mut().insert(
        header::RETRY_AFTER,
        HeaderValue::from_str(&seconds.to_string()).map_err(ApiError::internal)?,
    );
    Ok(response)
}

/// The limit that keeps the member from calling the bot now and how long it
/// does, the member's rate first; none when there is room. It counts nothing:
/// the caller records the member's rate once it has accepted.
pub(super) fn limited(
    tx: &rusqlite::Connection,
    state: &AppState,
    user: Id,
    installation: Id,
    app: Id,
    now: Timestamp,
) -> rusqlite::Result<Option<(Limit, Duration)>> {
    let limits = &state.settings().bot_dispatch;
    if let Some(wait) = state.bot_invocations().waiting(&user) {
        return Ok(Some((Limit::Rate, wait)));
    }
    let until = |first: Option<Timestamp>| now.until(first.unwrap_or(now));
    let installation_waiting = interactions::waiting_on_installation(tx, installation, now)?;
    if installation_waiting.count >= limits.pending_per_installation {
        return Ok(Some((Limit::Pending, until(installation_waiting.first_expiry))));
    }
    let app_waiting = interactions::waiting_on_application(tx, app, now)?;
    if app_waiting.count >= limits.pending_per_application {
        return Ok(Some((Limit::Saturated, until(app_waiting.first_expiry))));
    }
    Ok(None)
}

/// The decisions of the module's text, in the caller's write transaction.
fn decide(
    tx: &rusqlite::Connection,
    state: &AppState,
    messages: &Messages,
    request: Request,
) -> Result<Outcome, ApiError> {
    let limits = &state.settings().bot_dispatch;
    let now = Timestamp::now();

    // 1. What the caller may use.
    let Some(ground) = commands::ground(tx, request.user, request.server, request.channel)? else {
        return Ok(Outcome::Gone);
    };
    if !ground.may_invoke {
        return Ok(Outcome::Gone);
    }
    let Some(Exposed {
        installation,
        app,
        pinned,
        commands,
        history,
        plays,
        ..
    }) = commands::exposed(tx, &ground, now)?
        .into_iter()
        .find(|bot| bot.installation.id == request.installation)
    else {
        return Ok(Outcome::Gone);
    };
    let Some(command) = commands.iter().find(|command| command.name == request.name) else {
        return Ok(Outcome::Gone);
    };

    // 2. The arguments, as the pinned revision shapes them.
    let Checked { args, digest } = arguments::check(messages, state.sealer(), command, request.args)?;

    // 3. A repeat of a request id.
    if let Some(row) = interactions::find_request(
        tx,
        installation.id,
        request.channel,
        request.user,
        &request.request_id,
    )? {
        // A row can answer a repeat for the five minutes of the receipt window
        // and for the window of the interaction itself, whose reply a retry
        // may still be after. Past that, a row that has ended makes way for
        // the id (the unique key holds until housekeeping sweeps it), and one
        // that is still pending is never removed.
        let stale = row.state != Phase::Pending && row.expires_at.plus(limits.receipt) <= now;
        if stale {
            interactions::remove(tx, row.id)?;
        } else if row.command == request.name && row.arguments_digest == digest {
            return Ok(Outcome::Repeat(Box::new(row)));
        } else {
            return Ok(Outcome::Reused);
        }
    }

    // 4. A worker that is not there, or that answers nothing.
    if gateway::presence(state, app.id) != Presence::Online || !hooks::may_dispatch(state, app.id) {
        return Ok(Outcome::Unavailable);
    }

    // 5. The limits. The member's rate counts accepted invocations, and only
    // once everything has passed.
    if let Some((limit, wait)) = limited(tx, state, request.user, installation.id, app.id, now)? {
        return Ok(Outcome::Limited(limit, wait));
    }
    let last: Option<Timestamp> = tx
        .query_row(
            "SELECT \"LastPostedAt\" FROM \"ChannelPostTimes\" WHERE \"ChannelId\" = ?1 AND \"UserId\" = ?2",
            params![request.channel, request.user],
            |row| row.get(0),
        )
        .optional()?;
    let slow = ground.place.slow_mode_seconds;
    if slow > 0
        && !ground.held.has(MANAGE_CHANNELS)
        && let Some(wait) = last.and_then(|last| slow_mode_wait(last, slow, now))
    {
        return Ok(Outcome::SlowMode(wait));
    }

    // 6. Acceptance. The invocation counts as the invoker's post: the time is
    // written whatever the channel's slow mode, as a message's trigger writes
    // it, and the time it replaced stays on the row (`interactions`).
    tx.execute(
        "INSERT INTO \"ChannelPostTimes\" (\"ChannelId\", \"UserId\", \"LastPostedAt\") VALUES (?1, ?2, ?3)
         ON CONFLICT (\"ChannelId\", \"UserId\") DO UPDATE SET \"LastPostedAt\" = excluded.\"LastPostedAt\"",
        params![request.channel, request.user, now],
    )?;
    let id = Id::random();
    let window = if history { limits.call_window } else { limits.window };
    let expires_at = now.plus(window);
    interactions::insert(
        tx,
        &Acceptance {
            id,
            server: request.server,
            installation: installation.id,
            app: app.id,
            channel: request.channel,
            invoker: request.user,
            trigger: Trigger::Command,
            source_message: None,
            request_id: &request.request_id,
            command: &request.name,
            arguments_digest: &digest,
            accepted_at: now,
            expires_at,
            journal_seq: interactions::journal_mark(tx)?,
            wrote_post_time: Some(now),
            replaced_post_time: last,
        },
    )?;
    state.bot_invocations().record(request.user);
    // When the breaker is open and its pause is over, this invocation is the
    // trial. Claimed here, in the transaction that accepted it, so that two
    // invocations at once cannot both be.
    hooks::claim_trial(state, app.id, id, window);

    let voice = playing::told(tx, state, plays, request.server, request.user)?;
    let key = store::actor_key(tx, installation.id)?;
    let row = interactions::find(tx, id)?
        .ok_or_else(|| ApiError::internal("an interaction was not found after it was stored"))?;
    Ok(Outcome::Accepted(Box::new(Accepted {
        app: app.id,
        frame: CommandInvoke {
            kind: "command.invoke",
            interaction_id: id,
            installation_id: installation.id,
            server_id: request.server,
            channel_id: request.channel,
            actor_id: actor_id(&key, request.user),
            manifest_version: pinned.version,
            name: request.name,
            args,
            voice,
            expires_at,
            ttl_ms: 0,
        },
        row,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The actor id is a fixed function of the key and the account, so a
    /// change that breaks it breaks every worker's memory of its users.
    #[test]
    fn the_actor_id_is_22_characters_of_base64url_and_depends_on_key_and_account() {
        let ada = Id::parse("00000000-0000-4000-8000-000000000001").unwrap();
        let ben = Id::parse("00000000-0000-4000-8000-000000000002").unwrap();
        let one = actor_id(&[1u8; 32], ada);
        assert_eq!(one.len(), 22);
        assert!(one.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        assert_eq!(one, actor_id(&[1u8; 32], ada));
        assert_ne!(one, actor_id(&[2u8; 32], ada));
        assert_ne!(one, actor_id(&[1u8; 32], ben));
        assert!(!one.contains(&ada.to_string()));
    }

    #[test]
    fn a_request_id_is_one_to_64_visible_ascii_characters() {
        let messages = Messages::new(stellarr_messages::Language::English);
        let good = |text: &str| request_id_of(&messages, Some(&Value::String(text.to_string()))).is_ok();
        assert!(good("r1"));
        assert!(good("a-b_c.d~!"));
        assert!(good(&"x".repeat(64)));
        assert!(!good(""));
        assert!(!good(&"x".repeat(65)));
        assert!(!good("a b"));
        assert!(!good("tab\t"));
        assert!(!good("zażółć"));
        assert!(request_id_of(&messages, None).is_err());
        assert!(request_id_of(&messages, Some(&Value::from(5))).is_err());
    }
}
