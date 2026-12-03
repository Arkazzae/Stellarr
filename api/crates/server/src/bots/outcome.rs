//! `GET /api/interactions/{interactionId}`: how an invoker whose connection
//! missed `CommandFinished` reads the end of an interaction (`sdk/BOT-CONTRACT.md`,
//! Appendix C.3).
//!
//! It answers the body of that event, with `"outcome": "pending"` and nulls
//! while the interaction is pending, for as long as the row exists. Only the
//! invoker may read it: anybody else, and an id that names nothing, gets the
//! same 404, so the route says nothing about whose interaction an id is. The
//! caller's own server is not asked for: the row belongs to the invoker, not to
//! a place.

use axum::extract::State;

use super::endings::Finished;
use super::interactions;
use crate::auth::Caller;
use crate::http::{ApiError, ApiResult, Json, Path};
use crate::state::AppState;
use crate::values::Id;

pub(super) async fn read(
    State(state): State<AppState>,
    caller: Caller,
    Path(interaction): Path<Id>,
) -> ApiResult<Json<Finished>> {
    let found = state
        .database()
        .read(move |db| -> Result<_, ApiError> { Ok(interactions::find(db, interaction)?) })
        .await?;
    found
        .filter(|row| row.invoker == caller.user)
        .map(|row| Json(Finished::of(&row)))
        .ok_or_else(ApiError::not_found)
}
