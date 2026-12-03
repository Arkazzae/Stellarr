//! The rows of `BotInteractions`: one invocation of a command, from its
//! acceptance to the end that the endings package (B8) and the reply package
//! (B7) give it (`sdk/BOT-CONTRACT.md`, section 5, *Interaction record*).
//!
//! This module reads and writes the row; it decides nothing. The routes in
//! `invoke` accept an invocation and insert it; whoever ends one reads it here
//! and changes `State` in the transaction of the end.
//!
//! How the invoker's slow-mode time is recorded, for the package that gives it
//! back (section 4.6): the acceptance writes the invoker's post time for the
//! channel (`ChannelPostTimes.LastPostedAt`) as `WrotePostTime` and keeps the
//! value it replaced as `ReplacedPostTime`, which is `NULL` when the invoker had
//! no post time in that channel. An end without a message gives the time back
//! only while `ChannelPostTimes.LastPostedAt` still equals `WrotePostTime`: it
//! then writes `ReplacedPostTime` back, or deletes the row of `ChannelPostTimes`
//! when that is `NULL`. Both timestamps are the same value, bound once.

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::int_enum;
use crate::values::{Id, Timestamp};

int_enum! {
    /// What an interaction has come to. Stored as the integers of
    /// `bots/schema.sql`.
    pub enum State { Pending = 0, Answered = 1, Declined = 2, Timeout = 3, Invalid = 4 }
}

impl State {
    /// The word the wire uses (Appendix C.2 and C.3).
    pub fn word(self) -> &'static str {
        match self {
            State::Pending => "pending",
            State::Answered => "answered",
            State::Declined => "declined",
            State::Timeout => "timeout",
            State::Invalid => "invalid",
        }
    }
}

/// A stored interaction.
#[derive(Debug, Clone)]
pub struct Interaction {
    pub id: Id,
    pub server: Id,
    pub installation: Id,
    pub app: Id,
    pub channel: Id,
    pub invoker: Id,
    pub request_id: String,
    pub command: String,
    pub arguments_digest: String,
    pub state: State,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
    pub ended_at: Option<Timestamp>,
    /// The highest `RealtimeChanges.Seq` when it was accepted.
    pub journal_seq: i64,
    pub wrote_post_time: Option<Timestamp>,
    pub replaced_post_time: Option<Timestamp>,
    pub message_id: Option<Id>,
    pub reply_digest: Option<String>,
    pub decline_reason: Option<String>,
}

const COLUMNS: &str = "\"Id\", \"ServerId\", \"InstallationId\", \"AppId\", \"ChannelId\", \"InvokerId\",
    \"RequestId\", \"Command\", \"ArgumentsDigest\", \"State\", \"ExpiresAt\", \"CreatedAt\", \"EndedAt\",
    \"JournalSeq\", \"WrotePostTime\", \"ReplacedPostTime\", \"MessageId\", \"ReplyDigest\", \"DeclineReason\"";

fn from_row(row: &Row<'_>) -> rusqlite::Result<Interaction> {
    Ok(Interaction {
        id: row.get(0)?,
        server: row.get(1)?,
        installation: row.get(2)?,
        app: row.get(3)?,
        channel: row.get(4)?,
        invoker: row.get(5)?,
        request_id: row.get(6)?,
        command: row.get(7)?,
        arguments_digest: row.get(8)?,
        state: row.get(9)?,
        expires_at: row.get(10)?,
        created_at: row.get(11)?,
        ended_at: row.get(12)?,
        journal_seq: row.get(13)?,
        wrote_post_time: row.get(14)?,
        replaced_post_time: row.get(15)?,
        message_id: row.get(16)?,
        reply_digest: row.get(17)?,
        decline_reason: row.get(18)?,
    })
}

pub fn find(db: &Connection, id: Id) -> rusqlite::Result<Option<Interaction>> {
    db.query_row(
        &format!("SELECT {COLUMNS} FROM \"BotInteractions\" WHERE \"Id\" = ?1"),
        [id],
        from_row,
    )
    .optional()
}

/// The interaction a request id names: the one the same member made for the
/// same installation and channel under that id.
pub fn find_request(
    db: &Connection,
    installation: Id,
    channel: Id,
    invoker: Id,
    request_id: &str,
) -> rusqlite::Result<Option<Interaction>> {
    db.query_row(
        &format!(
            "SELECT {COLUMNS} FROM \"BotInteractions\"
             WHERE \"InstallationId\" = ?1 AND \"ChannelId\" = ?2 AND \"InvokerId\" = ?3 AND \"RequestId\" = ?4"
        ),
        params![installation, channel, invoker, request_id],
        from_row,
    )
    .optional()
}

fn collect(db: &Connection, tail: &str, values: impl rusqlite::Params) -> rusqlite::Result<Vec<Interaction>> {
    let mut statement = db.prepare_cached(&format!("SELECT {COLUMNS} FROM \"BotInteractions\" {tail}"))?;
    statement.query_map(values, from_row)?.collect()
}

/// Every pending interaction of an application.
pub fn pending_of_application(db: &Connection, app: Id) -> rusqlite::Result<Vec<Interaction>> {
    collect(db, "WHERE \"AppId\" = ?1 AND \"State\" = 0", [app])
}

/// Every pending interaction of an installation, in every channel.
pub fn pending_of_installation(db: &Connection, installation: Id) -> rusqlite::Result<Vec<Interaction>> {
    collect(db, "WHERE \"InstallationId\" = ?1 AND \"State\" = 0", [installation])
}

/// The pending interactions of an installation in one channel.
pub fn pending_in_channel(db: &Connection, installation: Id, channel: Id) -> rusqlite::Result<Vec<Interaction>> {
    collect(
        db,
        "WHERE \"InstallationId\" = ?1 AND \"ChannelId\" = ?2 AND \"State\" = 0",
        params![installation, channel],
    )
}

/// Every pending interaction, whatever its window.
pub fn pending(db: &Connection) -> rusqlite::Result<Vec<Interaction>> {
    collect(db, "WHERE \"State\" = 0", [])
}

/// The pending interactions whose window is over at `now`, the first to expire
/// first, at most `limit`.
pub fn due(db: &Connection, now: Timestamp, limit: i64) -> rusqlite::Result<Vec<Interaction>> {
    collect(
        db,
        "WHERE \"State\" = 0 AND \"ExpiresAt\" <= ?1 ORDER BY \"ExpiresAt\" LIMIT ?2",
        params![now, limit],
    )
}

/// When the first pending interaction expires, if one is pending.
pub fn next_expiry(db: &Connection) -> rusqlite::Result<Option<Timestamp>> {
    db.query_row(
        "SELECT MIN(\"ExpiresAt\") FROM \"BotInteractions\" WHERE \"State\" = 0",
        [],
        |row| row.get(0),
    )
}

/// Removes an interaction, which the caller has found to be too old to answer
/// a repeat any more.
pub fn remove(db: &Connection, id: Id) -> rusqlite::Result<()> {
    db.execute("DELETE FROM \"BotInteractions\" WHERE \"Id\" = ?1", [id])?;
    Ok(())
}

/// What waits on an installation or an application: how many interactions are
/// pending and still inside their window, and when the first of them expires.
/// A pending row past its expiry is not counted: it is as good as ended
/// whether or not the sweep of the endings package has marked it yet.
#[derive(Debug, Clone, Copy)]
pub struct Waiting {
    pub count: i64,
    pub first_expiry: Option<Timestamp>,
}

fn waiting(db: &Connection, column: &str, id: Id, now: Timestamp) -> rusqlite::Result<Waiting> {
    let (count, first_expiry): (i64, Option<Timestamp>) = db.query_row(
        &format!(
            "SELECT COUNT(*), MIN(\"ExpiresAt\") FROM \"BotInteractions\"
             WHERE \"{column}\" = ?1 AND \"State\" = 0 AND \"ExpiresAt\" > ?2"
        ),
        params![id, now],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(Waiting { count, first_expiry })
}

pub fn waiting_on_installation(db: &Connection, installation: Id, now: Timestamp) -> rusqlite::Result<Waiting> {
    waiting(db, "InstallationId", installation, now)
}

pub fn waiting_on_application(db: &Connection, app: Id, now: Timestamp) -> rusqlite::Result<Waiting> {
    waiting(db, "AppId", app, now)
}

/// The highest sequence number of the journal now (`0` while it is empty). The
/// row of an interaction records it at acceptance, and an interaction is
/// invalid once a row that concerns it comes after it.
pub fn journal_mark(db: &Connection) -> rusqlite::Result<i64> {
    db.query_row("SELECT COALESCE(MAX(Seq), 0) FROM RealtimeChanges", [], |row| row.get(0))
}

/// What an acceptance stores.
pub struct Acceptance<'a> {
    pub id: Id,
    pub server: Id,
    pub installation: Id,
    pub app: Id,
    pub channel: Id,
    pub invoker: Id,
    pub request_id: &'a str,
    pub command: &'a str,
    pub arguments_digest: &'a str,
    pub accepted_at: Timestamp,
    pub expires_at: Timestamp,
    pub journal_seq: i64,
    pub wrote_post_time: Timestamp,
    pub replaced_post_time: Option<Timestamp>,
}

/// Stores a pending interaction.
pub fn insert(db: &Connection, row: &Acceptance<'_>) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO \"BotInteractions\" (\"Id\", \"ServerId\", \"InstallationId\", \"AppId\", \"ChannelId\", \"InvokerId\",
             \"RequestId\", \"Command\", \"ArgumentsDigest\", \"State\", \"ExpiresAt\", \"CreatedAt\", \"JournalSeq\",
             \"WrotePostTime\", \"ReplacedPostTime\")
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, ?11, ?12, ?13, ?14)",
        params![
            row.id,
            row.server,
            row.installation,
            row.app,
            row.channel,
            row.invoker,
            row.request_id,
            row.command,
            row.arguments_digest,
            row.expires_at,
            row.accepted_at,
            row.journal_seq,
            row.wrote_post_time,
            row.replaced_post_time,
        ],
    )?;
    Ok(())
}
