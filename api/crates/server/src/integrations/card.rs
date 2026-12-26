//! The card a client shows when the name of an integration's author is
//! opened: what the author is, who runs it and whether it still exists. It is
//! not a profile; the author row has none.

use axum::extract::State;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;

use super::Kind;
use crate::auth::Caller;
use crate::http::{ApiError, ApiResult, Json, Path};
use crate::permissions::membership::is_member;
use crate::state::AppState;
use crate::values::Id;

/// The operator a bot's installation was accepted for.
#[derive(Debug, Serialize)]
pub struct OperatorDto {
    name: String,
    url: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationDto {
    id: Id,
    kind: &'static str,
    name: String,
    /// The bot's catalog slug; null for a webhook.
    slug: Option<String>,
    /// Who runs the bot; null for a webhook.
    operator: Option<OperatorDto>,
    /// Whether the webhook or the installation still exists. A card of one
    /// that has gone is still shown, for the messages it left.
    active: bool,
    /// Whether a mention of the bot, or a reply to it, calls it on the server,
    /// in the channels chosen for that.
    mentions: bool,
    /// Whether it may read the recent messages of a channel in which it was
    /// called.
    reads_history: bool,
    /// Whether the reader may open a private conversation with the bot now.
    direct: bool,
}

/// The card of an author row, for a member of the server it belongs to. Anybody
/// else, and an id that is no author row, is answered as for a row that is not
/// there.
pub async fn read(
    State(state): State<AppState>,
    caller: Caller,
    Path(author): Path<Id>,
) -> ApiResult<Json<IntegrationDto>> {
    let user = caller.user;
    let found = state
        .database()
        .read(move |db| -> Result<Option<IntegrationDto>, ApiError> { card(db, author, user) })
        .await?;
    found.map(Json).ok_or_else(ApiError::not_found)
}

/// What an author row and its description hold.
struct Stored {
    code: i64,
    server: Id,
    name: String,
    slug: Option<String>,
    operator_name: Option<String>,
    operator_url: Option<String>,
}

pub(super) fn card(db: &Connection, author: Id, viewer: Id) -> Result<Option<IntegrationDto>, ApiError> {
    let row: Option<Stored> = db
        .query_row(
            "SELECT a.\"Kind\", a.\"ServerId\", u.\"DisplayName\", a.\"Slug\", a.\"OperatorName\", a.\"OperatorUrl\"
             FROM \"IntegrationAuthors\" a JOIN \"Users\" u ON u.\"Id\" = a.\"UserId\"
             WHERE a.\"UserId\" = ?1",
            [author],
            |row| {
                Ok(Stored {
                    code: row.get(0)?,
                    server: row.get(1)?,
                    name: row.get(2)?,
                    slug: row.get(3)?,
                    operator_name: row.get(4)?,
                    operator_url: row.get(5)?,
                })
            },
        )
        .optional()?;
    let Some(Stored {
        code,
        server,
        name,
        slug,
        operator_name,
        operator_url,
    }) = row
    else {
        return Ok(None);
    };
    let Some(kind) = Kind::from_code(code) else {
        return Ok(None);
    };
    if !is_member(db, server, viewer)? {
        return Ok(None);
    }
    let ((mentions, reads_history), direct) = match kind {
        Kind::Webhook => ((false, false), false),
        Kind::Bot => (
            crate::bots::conversation_rights(db, author)?,
            crate::bots::private::available(db, author, viewer)?,
        ),
    };
    let (slug, operator) = match kind {
        Kind::Webhook => (None, None),
        Kind::Bot => (
            slug,
            operator_name
                .zip(operator_url)
                .map(|(name, url)| OperatorDto { name, url }),
        ),
    };
    Ok(Some(IntegrationDto {
        id: author,
        kind: kind.name(),
        name,
        slug,
        operator,
        active: active(db, author, kind)?,
        mentions,
        reads_history,
        direct,
    }))
}

/// Whether what the author row stands for still exists. The one place that
/// knows where each kind is kept.
fn active(db: &Connection, author: Id, kind: Kind) -> rusqlite::Result<bool> {
    match kind {
        Kind::Webhook => db.query_row(
            "SELECT EXISTS (SELECT 1 FROM \"Webhooks\" WHERE \"AuthorId\" = ?1)",
            [author],
            |row| row.get(0),
        ),
        Kind::Bot => db.query_row(
            "SELECT EXISTS (SELECT 1 FROM \"BotInstallations\" WHERE \"AuthorId\" = ?1)",
            [author],
            |row| row.get(0),
        ),
    }
}
