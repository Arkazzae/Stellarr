//! Ending a friendship, blocking and unblocking.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use rusqlite::{Connection, OptionalExtension, params};

use super::{announce, pair};
use crate::auth::Caller;
use crate::bots::interactions::Interaction;
use crate::bots::{hooks, private};
use crate::database::DbError;
use crate::http::{ApiError, ApiResult, Path};
use crate::state::AppState;
use crate::values::{Id, Timestamp};

pub async fn remove_friend(
    State(state): State<AppState>,
    caller: Caller,
    Path(other): Path<Id>,
) -> ApiResult<Response> {
    let me = caller.user;
    let (a, b) = pair(me, other);
    let exists: bool = state
        .database()
        .read(move |db| -> Result<_, DbError> {
            Ok(db.query_row(
                "SELECT EXISTS (SELECT 1 FROM \"Friendships\" WHERE \"UserAId\" = ?1 AND \"UserBId\" = ?2)",
                params![a, b],
                |row| row.get(0),
            )?)
        })
        .await?;
    if !exists {
        return Err(ApiError::not_found());
    }
    state
        .database()
        .write(move |tx| -> Result<(), DbError> {
            tx.execute(
                "DELETE FROM \"Friendships\" WHERE \"UserAId\" = ?1 AND \"UserBId\" = ?2",
                params![a, b],
            )?;
            Ok(())
        })
        .await?;
    announce(&state, &[me, other]);
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Blocks somebody: the friendship and any pending request between the two go,
/// in both directions, and a call between them ends. Blocking again changes
/// nothing.
///
/// A bot can be blocked by whoever has a conversation with it, which ends what
/// they wait for there.
pub async fn block(
    State(state): State<AppState>,
    caller: Caller,
    Path(other): Path<Id>,
) -> ApiResult<Response> {
    let me = caller.user;
    if me == other {
        return Err(ApiError::not_found());
    }
    let (a, b) = pair(me, other);
    let ended = state
        .database()
        .write(move |tx| -> Result<Option<Vec<Interaction>>, DbError> {
            let conversation = if private::is_bot(tx, other)? {
                conversation_between(tx, a, b)?
            } else {
                None
            };
            if conversation.is_none() && !super::is_reachable(tx, other)? {
                return Ok(None);
            }
            tx.execute(
                "DELETE FROM \"Friendships\" WHERE \"UserAId\" = ?1 AND \"UserBId\" = ?2",
                params![a, b],
            )?;
            tx.execute(
                "DELETE FROM \"FriendRequests\"
                 WHERE (\"SenderId\" = ?1 AND \"ReceiverId\" = ?2) OR (\"SenderId\" = ?2 AND \"ReceiverId\" = ?1)",
                params![me, other],
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO \"UserBlocks\" (\"BlockerId\", \"BlockedId\", \"CreatedAt\") VALUES (?1, ?2, ?3)",
                params![me, other, Timestamp::now()],
            )?;
            Ok(Some(match conversation {
                Some(conversation) => private::blocked(tx, other, conversation)?,
                None => Vec::new(),
            }))
        })
        .await?
        .ok_or_else(ApiError::not_found)?;
    hooks::tell_invokers(&state, &ended);
    // The call between the two ends, and the people in it are told.
    crate::voice::end_direct_call(&state, a, b, me).await;
    announce(&state, &[me, other]);
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// The conversation of two people, given in stored order.
fn conversation_between(db: &Connection, a: Id, b: Id) -> rusqlite::Result<Option<Id>> {
    db.query_row(
        "SELECT \"Id\" FROM \"DirectConversations\" WHERE \"UserAId\" = ?1 AND \"UserBId\" = ?2",
        params![a, b],
        |row| row.get(0),
    )
    .optional()
}

pub async fn unblock(
    State(state): State<AppState>,
    caller: Caller,
    Path(other): Path<Id>,
) -> ApiResult<Response> {
    let me = caller.user;
    let exists: bool = state
        .database()
        .read(move |db| -> Result<_, DbError> {
            Ok(db.query_row(
                "SELECT EXISTS (SELECT 1 FROM \"UserBlocks\" WHERE \"BlockerId\" = ?1 AND \"BlockedId\" = ?2)",
                params![me, other],
                |row| row.get(0),
            )?)
        })
        .await?;
    if !exists {
        return Err(ApiError::not_found());
    }
    state
        .database()
        .write(move |tx| -> Result<(), DbError> {
            tx.execute(
                "DELETE FROM \"UserBlocks\" WHERE \"BlockerId\" = ?1 AND \"BlockedId\" = ?2",
                params![me, other],
            )?;
            Ok(())
        })
        .await?;
    announce(&state, &[me, other]);
    Ok(StatusCode::NO_CONTENT.into_response())
}
