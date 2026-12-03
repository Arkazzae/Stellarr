//! The rows of webhooks, read and written. The routes that manage them and the
//! route that posts through one both stand on these.

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::values::{Id, Timestamp};

/// A webhook as stored. `secret_hash` is [`crate::auth::tokens::hash`] of the
/// secret in its URL; the secret itself is kept nowhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Webhook {
    pub id: Id,
    pub server: Id,
    pub channel: Id,
    /// The author row its messages are posted as.
    pub author: Id,
    pub name: String,
    pub secret_hash: String,
    pub created_by: Id,
    pub created_at: Timestamp,
    pub rotated_at: Option<Timestamp>,
}

const COLUMNS: &str = "\"Id\", \"ServerId\", \"ChannelId\", \"AuthorId\", \"Name\", \"SecretHash\", \"CreatedById\", \"CreatedAt\", \"RotatedAt\"";

fn read(row: &Row<'_>) -> rusqlite::Result<Webhook> {
    Ok(Webhook {
        id: row.get(0)?,
        server: row.get(1)?,
        channel: row.get(2)?,
        author: row.get(3)?,
        name: row.get(4)?,
        secret_hash: row.get(5)?,
        created_by: row.get(6)?,
        created_at: row.get(7)?,
        rotated_at: row.get(8)?,
    })
}

/// The webhook with the id, of whichever server: what the execute route
/// finds, since its URL names no server.
pub fn find(db: &Connection, id: Id) -> rusqlite::Result<Option<Webhook>> {
    db.query_row(
        &format!("SELECT {COLUMNS} FROM \"Webhooks\" WHERE \"Id\" = ?1"),
        [id],
        read,
    )
    .optional()
}

/// The webhook with the id when it belongs to `server`; one of another server
/// is as unknown as one that is not there.
pub fn find_in(db: &Connection, server: Id, id: Id) -> rusqlite::Result<Option<Webhook>> {
    db.query_row(
        &format!("SELECT {COLUMNS} FROM \"Webhooks\" WHERE \"Id\" = ?1 AND \"ServerId\" = ?2"),
        params![id, server],
        read,
    )
    .optional()
}

/// The webhooks of the server, oldest first.
pub fn list(db: &Connection, server: Id) -> rusqlite::Result<Vec<Webhook>> {
    let mut statement = db.prepare(&format!(
        "SELECT {COLUMNS} FROM \"Webhooks\" WHERE \"ServerId\" = ?1 ORDER BY \"CreatedAt\", \"Id\""
    ))?;
    statement.query_map([server], read)?.collect()
}

/// How many webhooks the server has.
pub fn count(db: &Connection, server: Id) -> rusqlite::Result<i64> {
    db.query_row(
        "SELECT count(*) FROM \"Webhooks\" WHERE \"ServerId\" = ?1",
        [server],
        |row| row.get(0),
    )
}

/// Whether the instance lets webhooks be made and used: the owner's switch in
/// Cockpit, kept in the instance server's operations row. A row that is not
/// there, or a column that is NULL or 0, is off.
pub fn enabled(db: &Connection) -> rusqlite::Result<bool> {
    let on: Option<Option<i64>> = db
        .query_row(
            "SELECT \"IncomingWebhooksEnabled\" FROM \"OperationsSettings\"
             WHERE \"ServerId\" = (SELECT \"Id\" FROM \"Servers\" ORDER BY \"CreatedAt\", \"Id\" LIMIT 1)",
            [],
            |row| row.get(0),
        )
        .optional()?;
    Ok(crate::instance::operations::incoming_webhooks_on(on.flatten()))
}

/// The name of the channel, none when it is gone.
pub fn channel_name(db: &Connection, channel: Id) -> rusqlite::Result<Option<String>> {
    db.query_row(
        "SELECT \"Name\" FROM \"Channels\" WHERE \"Id\" = ?1",
        [channel],
        |row| row.get(0),
    )
    .optional()
}
