//! Moderating a live voice session without touching the membership: sending a
//! member out of a voice channel, or from one voice channel to another. The
//! same requests do it to a bot that plays there, named by its account, and
//! one more mutes such a bot for everybody.
//!
//! Both are the moderator's act and need what the permissions module decides
//! for it in the room (and in both rooms, for a move). A moderator who does not
//! see the room is answered as for a room that does not exist.

use std::collections::HashSet;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use stellarr_messages::{MessageKey, MissingValue};

use super::hub::send_to_connections;
use super::players::Moved;
use super::rooms::broadcast_snapshot;
use crate::auth::Caller;
use crate::bots::playing::{self, Installed};
use crate::database::DbError;
use crate::http::{ApiError, ApiResult, Json, Path};
use crate::permissions::audit::{self, AuditChange, AuditEvent};
use crate::permissions::authorization::{self, MemberAuthorization};
use crate::permissions::membership::ActiveServer;
use crate::realtime::Realtime;
use crate::state::AppState;
use crate::values::Id;

/// The room somebody is sent to, as a request names it. A member that is
/// missing reads as no room at all, which the moderator does not see; one that
/// is there must be an id, `null` included. Only an object is a request, and
/// members nobody asked for are ignored.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MoveRequest {
    #[serde(default = "nobody")]
    target_channel_id: Id,
}

fn nobody() -> Id {
    Id::from_bytes([0; 16])
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Kicked {
    channel_id: Id,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MovedTo {
    from_channel_id: Id,
    to_channel_id: Id,
}

enum Refusal {
    NotFound,
    Forbidden,
}

fn refusal(decision: &MemberAuthorization) -> Option<Refusal> {
    match decision {
        MemberAuthorization::Allowed { .. } => None,
        MemberAuthorization::NotFound => Some(Refusal::NotFound),
        MemberAuthorization::Forbidden => Some(Refusal::Forbidden),
    }
}

/// What moderating a bot in the channel is refused with, if it is.
fn refusal_for_bot(
    db: &Connection,
    actor: Id,
    server: Id,
    channel: Id,
) -> rusqlite::Result<Option<Refusal>> {
    let may = authorization::moderates_voice_bots(db, actor, server, channel)?;
    Ok(match may {
        Some(true) => None,
        Some(false) => Some(Refusal::Forbidden),
        None => Some(Refusal::NotFound),
    })
}

fn refuse(refusal: Refusal) -> ApiError {
    match refusal {
        Refusal::NotFound => ApiError::not_found(),
        Refusal::Forbidden => ApiError::forbidden(),
    }
}

fn channel_name(db: &Connection, channel: Id) -> rusqlite::Result<String> {
    db.query_row(
        "SELECT \"Name\" FROM \"Channels\" WHERE \"Id\" = ?1",
        [channel],
        |row| row.get(0),
    )
}

fn realtime(state: &AppState) -> ApiResult<std::sync::Arc<Realtime>> {
    state
        .realtime()
        .cloned()
        .ok_or_else(|| ApiError::internal("there is no hub to hold voice seats"))
}

/// The line of the audit log for what was done to a bot.
fn on_bot(action: &str, sentence: String, bot: Installed, change: AuditChange) -> AuditEvent {
    AuditEvent {
        action: action.to_string(),
        sentence,
        target_type: Some("bot".to_string()),
        target_id: Some(bot.id),
        target_name: Some(bot.name),
        changes: vec![change],
    }
}

enum Kick {
    Refused(Refusal),
    Done(Vec<String>),
}

/// Sends a member out of a voice channel, every connection of theirs that sits
/// there. Kicking somebody who has already gone is the end state that was
/// asked for.
pub(super) async fn kick_from_voice(
    State(state): State<AppState>,
    caller: Caller,
    ActiveServer(server): ActiveServer,
    Path((channel, target)): Path<(Id, Id)>,
) -> ApiResult<Response> {
    let realtime = realtime(&state)?;
    let messages = *state.messages();
    let held = realtime.clone();
    let shared = state.clone();
    let actor = caller.user;
    let outcome = state
        .database()
        .write(move |tx| -> Result<Kick, Failure> {
            if let Some(bot) = playing::installed(tx, server, target)? {
                if let Some(refused) = refusal_for_bot(tx, actor, server, channel)? {
                    return Ok(Kick::Refused(refused));
                }
                // Its session tells the room and the bot's worker itself.
                if shared.voice().players().kick(channel, target) {
                    let channel_name = channel_name(tx, channel)?;
                    let sentence = messages.get(
                        MessageKey::AuditVoiceDisconnected,
                        &[("name", &bot.name), ("channel", &channel_name)],
                    )?;
                    let change = AuditChange {
                        field: "channel".to_string(),
                        from: Some(channel_name),
                        ..AuditChange::default()
                    };
                    audit::record(tx, server, actor, &on_bot("voice.disconnect", sentence, bot, change))?;
                }
                return Ok(Kick::Done(Vec::new()));
            }
            let decision = authorization::kick_voice_member(tx, actor, server, channel, target)?;
            if let Some(refused) = refusal(&decision) {
                return Ok(Kick::Refused(refused));
            }

            let presence = held.presence();
            let seated = presence.voice_connections_of(target, channel);
            presence.remove_user_from_voice_channels(target, &HashSet::from([channel]));
            if !seated.is_empty() {
                let name = crate::instance::users::User::display_name(tx, target)?;
                let channel_name = channel_name(tx, channel)?;
                audit::record(
                    tx,
                    server,
                    actor,
                    &AuditEvent {
                        action: "voice.disconnect".to_string(),
                        sentence: messages.get(
                            MessageKey::AuditVoiceDisconnected,
                            &[("name", &name), ("channel", &channel_name)],
                        )?,
                        target_type: Some("member".to_string()),
                        target_id: Some(target),
                        target_name: Some(name),
                        changes: vec![AuditChange {
                            field: "channel".to_string(),
                            from: Some(channel_name),
                            ..AuditChange::default()
                        }],
                    },
                )?;
            }
            Ok(Kick::Done(seated))
        })
        .await
        .map_err(ApiError::from)?;

    match outcome {
        Kick::Refused(refused) => Err(refuse(refused)),
        Kick::Done(seated) => {
            if !seated.is_empty() {
                state.activities().sync_voice_channel(&state, channel).await;
                send_to_connections(
                    &state,
                    seated,
                    "VoiceChannelKicked",
                    &Kicked {
                        channel_id: channel,
                    },
                );
                if let Err(error) = broadcast_snapshot(&state, channel).await {
                    tracing::warn!(%error, "a room was not told that somebody was sent out of it");
                }
            }
            Ok(StatusCode::NO_CONTENT.into_response())
        }
    }
}

enum Move {
    Refused(Refusal),
    Unchanged,
    /// Nobody of that account sat in the room, or another bot plays where this
    /// one was to go.
    Conflict,
    /// A bot, whose session tells whoever has to know.
    MovedBot,
    Done(Vec<String>),
}

/// Sends a member from one voice channel to another. The connections keep
/// their seats and their mute state; the client is told to rebuild its peers
/// for the new room.
pub(super) async fn move_between_voice_channels(
    State(state): State<AppState>,
    caller: Caller,
    ActiveServer(server): ActiveServer,
    Path((channel, target)): Path<(Id, Id)>,
    Json(request): Json<MoveRequest>,
) -> ApiResult<Response> {
    let realtime = realtime(&state)?;
    let messages = *state.messages();
    let held = realtime.clone();
    let shared = state.clone();
    let actor = caller.user;
    let destination = request.target_channel_id;
    let outcome = state
        .database()
        .write(move |tx| -> Result<Move, Failure> {
            if let Some(bot) = playing::installed(tx, server, target)? {
                // The room it is to go to first, as for a member.
                for room in [destination, channel] {
                    if let Some(refused) = refusal_for_bot(tx, actor, server, room)? {
                        return Ok(Move::Refused(refused));
                    }
                }
                if channel == destination {
                    return Ok(Move::Unchanged);
                }
                if shared.voice().players().relocate(channel, target, destination) != Moved::Done {
                    return Ok(Move::Conflict);
                }
                let (from, to) = (channel_name(tx, channel)?, channel_name(tx, destination)?);
                let sentence = messages.get(
                    MessageKey::AuditVoiceMoved,
                    &[("name", &bot.name), ("from", &from), ("to", &to)],
                )?;
                let change = AuditChange {
                    field: "channel".to_string(),
                    from: Some(from),
                    to: Some(to),
                    ..AuditChange::default()
                };
                audit::record(tx, server, actor, &on_bot("voice.move", sentence, bot, change))?;
                return Ok(Move::MovedBot);
            }
            let decision =
                authorization::move_voice_member(tx, actor, server, channel, destination, target)?;
            if let Some(refused) = refusal(&decision) {
                return Ok(Move::Refused(refused));
            }
            if channel == destination {
                return Ok(Move::Unchanged);
            }

            let cursor = crate::database::realtime_cursor(tx)?;
            let moved = held
                .presence()
                .move_voice_at(target, channel, destination, cursor);
            if !moved.moved {
                return Ok(Move::Conflict);
            }

            let from = channel_name(tx, channel)?;
            let to = channel_name(tx, destination)?;
            let name = crate::instance::users::User::display_name(tx, target)?;
            audit::record(
                tx,
                server,
                actor,
                &AuditEvent {
                    action: "voice.move".to_string(),
                    sentence: messages.get(
                        MessageKey::AuditVoiceMoved,
                        &[("name", &name), ("from", &from), ("to", &to)],
                    )?,
                    target_type: Some("member".to_string()),
                    target_id: Some(target),
                    target_name: Some(name),
                    changes: vec![AuditChange {
                        field: "channel".to_string(),
                        from: Some(from),
                        to: Some(to),
                        ..AuditChange::default()
                    }],
                },
            )?;
            Ok(Move::Done(moved.connection_ids))
        })
        .await
        .map_err(ApiError::from)?;

    match outcome {
        Move::Refused(refused) => Err(refuse(refused)),
        Move::Unchanged | Move::MovedBot => Ok(StatusCode::NO_CONTENT.into_response()),
        Move::Conflict => Err(ApiError::conflict()),
        Move::Done(connections) => {
            send_to_connections(
                &state,
                connections,
                "VoiceChannelMoved",
                &MovedTo {
                    from_channel_id: channel,
                    to_channel_id: destination,
                },
            );
            state.activities().sync_voice_channel(&state, channel).await;
            for room in [channel, destination] {
                if let Err(error) = broadcast_snapshot(&state, room).await {
                    tracing::warn!(%error, "a room was not told that somebody was moved");
                }
            }
            Ok(StatusCode::NO_CONTENT.into_response())
        }
    }
}

/// Mutes a bot that plays in the channel for everybody there, until a moderator
/// lets it be heard again.
pub(super) async fn mute_bot(
    state: State<AppState>,
    caller: Caller,
    server: ActiveServer,
    place: Path<(Id, Id)>,
) -> ApiResult<StatusCode> {
    set_bot_muted(state, caller, server, place, true).await
}

pub(super) async fn unmute_bot(
    state: State<AppState>,
    caller: Caller,
    server: ActiveServer,
    place: Path<(Id, Id)>,
) -> ApiResult<StatusCode> {
    set_bot_muted(state, caller, server, place, false).await
}

async fn set_bot_muted(
    State(state): State<AppState>,
    caller: Caller,
    ActiveServer(server): ActiveServer,
    Path((channel, target)): Path<(Id, Id)>,
    muted: bool,
) -> ApiResult<StatusCode> {
    let refused = state
        .database()
        .read(move |db| -> Result<Option<Refusal>, DbError> {
            Ok(refusal_for_bot(db, caller.user, server, channel)?)
        })
        .await?;
    match refused {
        Some(refused) => Err(refuse(refused)),
        None if state.voice().players().mute(channel, target, muted) => Ok(StatusCode::NO_CONTENT),
        None => Err(ApiError::not_found()),
    }
}

/// What can go wrong inside the change: the database, or a text of the
/// catalogue asked for without a value it needs, which is a mistake in the code
/// that asked.
#[derive(Debug)]
enum Failure {
    Database(DbError),
    Message(MissingValue),
}

impl From<DbError> for Failure {
    fn from(error: DbError) -> Failure {
        Failure::Database(error)
    }
}

impl From<rusqlite::Error> for Failure {
    fn from(error: rusqlite::Error) -> Failure {
        Failure::Database(error.into())
    }
}

impl From<MissingValue> for Failure {
    fn from(error: MissingValue) -> Failure {
        Failure::Message(error)
    }
}

impl From<Failure> for ApiError {
    fn from(failure: Failure) -> ApiError {
        match failure {
            Failure::Database(error) => error.into(),
            Failure::Message(error) => ApiError::internal(error),
        }
    }
}
