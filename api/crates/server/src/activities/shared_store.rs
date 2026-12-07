//! Shared storage of activities (`session.storage`): JSON records and ranked
//! boards that every launch of an activity on the instance shares, and the
//! same for one voice channel or call. Keyed by the release's source and
//! activity id like progress, without the account, so an Update keeps them
//! and an Uninstall deletes them (`shared_store.sql`).
//!
//! `sdk/dev/room.js` has checked each call before it comes here, as it runs
//! in the session's authority: the `storage.shared` permission, who may write,
//! every argument and the call budget. Its verdict is the only input; the
//! frame's own request is never read. `sdk/dev/storage.js` keeps the same
//! rules for `stellarr dev`.
use axum::http::StatusCode;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    http::{ApiError, ApiResult, Problem},
    state::AppState,
    values::{Id, Timestamp},
};

/// What the server counts; `sdk/test/fixtures/storage-limits.json` holds
/// these and the limits `room.js` checks to the same numbers. Totals per
/// activity count the instance scope and every channel together.
pub(super) mod limits {
    pub const RECORDS: i64 = 10_000;
    pub const RECORD_BYTES: i64 = 32 * 1024 * 1024;
    pub const CHANNEL_RECORDS: i64 = 2_000;
    pub const PAGE_BYTES: i64 = 1024 * 1024;
    pub const BOARDS: i64 = 64;
    pub const CHANNEL_BOARDS: i64 = 16;
    pub const BOARD_ENTRIES: i64 = 100_000;
}

/// A refusal the frame reads as `error.code`, with the status `room.js` gives the same code.
pub(super) fn refuse(code: &'static str, title: &str) -> ApiError {
    let status = match code {
        "permission" | "readOnly" => StatusCode::FORBIDDEN,
        "conflict" => StatusCode::CONFLICT,
        "notFound" => StatusCode::NOT_FOUND,
        "tooLarge" => StatusCode::PAYLOAD_TOO_LARGE,
        "quota" => StatusCode::INSUFFICIENT_STORAGE,
        "rateLimited" => StatusCode::TOO_MANY_REQUESTS,
        "unavailable" => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    Problem::new(status).title(title).with("code", code).into()
}

/// Whose data a call reaches: the activity, and the room's channel when it
/// runs in one (a voice channel or a direct call), never one the frame names.
pub(super) struct Store {
    pub source: String,
    pub activity: String,
    pub channel: Option<Id>,
}

/// The call as `room.js` passed it.
#[derive(Deserialize)]
struct Verdict {
    scope: String,
    call: String,
    actor: Id,
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    value: Option<String>,
    #[serde(default)]
    bytes: Option<i64>,
    #[serde(default)]
    expected: Option<i64>,
    #[serde(default)]
    prefix: Option<String>,
    #[serde(default)]
    after: Option<String>,
    #[serde(default)]
    limit: Option<i64>,
    #[serde(default)]
    board: Option<String>,
    #[serde(default)]
    person: Option<String>,
    #[serde(default)]
    score: Option<f64>,
    #[serde(default)]
    data: Option<String>,
    #[serde(default)]
    keep: Option<String>,
    #[serde(default)]
    order: Option<String>,
    #[serde(default)]
    offset: Option<i64>,
}

fn given<T>(value: Option<T>) -> ApiResult<T> {
    value.ok_or_else(ApiError::bad_request)
}

/// One scope of one activity: `channel` is `""` for the instance.
pub(super) struct Scoped {
    pub(super) source: String,
    pub(super) activity: String,
    pub(super) channel: String,
}

struct Record {
    revision: i64,
    previous: i64,
    value: String,
    bytes: i64,
    author: Option<Id>,
    updated_at: i64,
}

fn parsed(text: &str) -> ApiResult<Value> {
    serde_json::from_str(text).map_err(ApiError::internal)
}

impl Scoped {
    /// What a verdict on `scope` reaches of `store`: the channel scope only
    /// where the session runs in one.
    pub(super) fn of(store: Store, scope: &str) -> ApiResult<Scoped> {
        let channel = match scope {
            "instance" => String::new(),
            "channel" => store
                .channel
                .ok_or_else(|| -> ApiError {
                    Problem::new(StatusCode::BAD_REQUEST)
                        .title("This session has no channel.")
                        .into()
                })?
                .to_db_text(),
            _ => return Err(ApiError::bad_request()),
        };
        Ok(Scoped {
            source: store.source,
            activity: store.activity,
            channel,
        })
    }

    fn record(&self, db: &Connection, key: &str) -> rusqlite::Result<Option<Record>> {
        db.query_row(
            "SELECT Revision, Previous, Value, Bytes, Author, UpdatedAt FROM ActivityRecords
             WHERE Source=?1 AND Activity=?2 AND Channel=?3 AND Key=?4",
            params![self.source, self.activity, self.channel, key],
            |row| {
                Ok(Record {
                    revision: row.get(0)?,
                    previous: row.get(1)?,
                    value: row.get(2)?,
                    bytes: row.get(3)?,
                    author: row.get(4)?,
                    updated_at: row.get(5)?,
                })
            },
        )
        .optional()
    }

    fn shown(key: &str, record: &Record) -> ApiResult<Value> {
        Ok(json!({
            "key": key, "revision": record.revision, "value": parsed(&record.value)?,
            "author": record.author, "updatedAt": record.updated_at,
        }))
    }

    /// The next revision of the activity, which no record of it ever had.
    fn next_revision(&self, db: &Connection) -> rusqlite::Result<i64> {
        db.query_row(
            "INSERT INTO ActivityStoreRevisions(Source, Activity, Revision) VALUES(?1, ?2, 1)
             ON CONFLICT(Source, Activity) DO UPDATE SET Revision = Revision + 1 RETURNING Revision",
            params![self.source, self.activity],
            |row| row.get(0),
        )
    }

    fn count(&self, db: &Connection, sql: &str, channel: bool) -> rusqlite::Result<i64> {
        if channel {
            db.query_row(
                sql,
                params![self.source, self.activity, self.channel],
                |row| row.get(0),
            )
        } else {
            db.query_row(sql, params![self.source, self.activity], |row| row.get(0))
        }
    }

    fn set_record(&self, db: &Connection, verdict: Verdict) -> ApiResult<Value> {
        let key = given(verdict.key)?;
        let value = given(verdict.value)?;
        let bytes = given(verdict.bytes)?;
        let current = self.record(db, &key)?;
        let same = |record: &Record| record.value == value && record.author == Some(verdict.actor);
        if let Some(expected) = verdict.expected
            && current.as_ref().map_or(0, |record| record.revision) != expected
        {
            // A lost acknowledgement may replay the same conditional write.
            if let Some(record) = &current
                && record.previous == expected
                && same(record)
            {
                return Ok(json!({ "revision": record.revision }));
            }
            return Err(refuse("conflict", "The record changed. Read it again."));
        }
        // Writing again what the record already holds from the same person changes nothing.
        if let Some(record) = &current
            && same(record)
        {
            return Ok(json!({ "revision": record.revision }));
        }
        if current.is_none() {
            let held = self.count(
                db,
                "SELECT COUNT(*) FROM ActivityRecords WHERE Source=?1 AND Activity=?2",
                false,
            )?;
            if held >= limits::RECORDS {
                return Err(refuse(
                    "quota",
                    "This activity already holds 10000 records.",
                ));
            }
            if !self.channel.is_empty()
                && self.count(
                    db,
                    "SELECT COUNT(*) FROM ActivityRecords WHERE Source=?1 AND Activity=?2 AND Channel=?3",
                    true,
                )? >= limits::CHANNEL_RECORDS
            {
                return Err(refuse(
                    "quota",
                    "This channel already holds 2000 records of this activity.",
                ));
            }
        }
        let total = self.count(
            db,
            "SELECT COALESCE(SUM(Bytes), 0) FROM ActivityRecords WHERE Source=?1 AND Activity=?2",
            false,
        )?;
        if total - current.as_ref().map_or(0, |record| record.bytes) + bytes > limits::RECORD_BYTES
        {
            return Err(refuse(
                "quota",
                "This activity's records would pass 32 MiB.",
            ));
        }
        let revision = self.next_revision(db)?;
        db.execute(
            "INSERT INTO ActivityRecords(Source, Activity, Channel, Key, Revision, Previous, Value, Bytes, Author, UpdatedAt)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(Source, Activity, Channel, Key) DO UPDATE SET Revision=excluded.Revision,
               Previous=excluded.Previous, Value=excluded.Value, Bytes=excluded.Bytes,
               Author=excluded.Author, UpdatedAt=excluded.UpdatedAt",
            params![
                self.source,
                self.activity,
                self.channel,
                key,
                revision,
                current.as_ref().map_or(0, |record| record.revision),
                value,
                bytes,
                verdict.actor,
                Timestamp::now().unix_millis()
            ],
        )?;
        Ok(json!({ "revision": revision }))
    }

    fn delete_record(&self, db: &Connection, verdict: Verdict) -> ApiResult<Value> {
        let key = given(verdict.key)?;
        // Gone already, perhaps by this very call before its answer was lost.
        let Some(current) = self.record(db, &key)? else {
            return Ok(json!({}));
        };
        if verdict
            .expected
            .is_some_and(|expected| expected != current.revision)
        {
            return Err(refuse("conflict", "The record changed. Read it again."));
        }
        db.execute(
            "DELETE FROM ActivityRecords WHERE Source=?1 AND Activity=?2 AND Channel=?3 AND Key=?4",
            params![self.source, self.activity, self.channel, key],
        )?;
        Ok(json!({}))
    }

    /// A page in key order. SQLite compares text by its UTF-8 bytes, and a
    /// prefix is matched by characters, not by `LIKE`, whose wildcards and
    /// case folding would match other keys.
    fn list(&self, db: &Connection, verdict: Verdict) -> ApiResult<Value> {
        let prefix = verdict.prefix.unwrap_or_default();
        let after = verdict.after.unwrap_or_default();
        let limit = given(verdict.limit)?;
        let mut statement = db.prepare(
            "SELECT Key, Revision, Previous, Value, Bytes, Author, UpdatedAt FROM ActivityRecords
             WHERE Source=?1 AND Activity=?2 AND Channel=?3 AND Key > ?4 AND Key >= ?5
               AND substr(Key, 1, length(?5)) = ?5
             ORDER BY Key LIMIT ?6",
        )?;
        let rows = statement
            .query_map(
                params![
                    self.source,
                    self.activity,
                    self.channel,
                    after,
                    prefix,
                    limit + 1
                ],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        Record {
                            revision: row.get(1)?,
                            previous: row.get(2)?,
                            value: row.get(3)?,
                            bytes: row.get(4)?,
                            author: row.get(5)?,
                            updated_at: row.get(6)?,
                        },
                    ))
                },
            )?
            .collect::<Result<Vec<_>, _>>()?;
        let mut items = Vec::new();
        let mut bytes = 0;
        let mut last: Option<&str> = None;
        for (key, record) in &rows {
            // A page ends at its size or at about 1 MiB of values, whichever comes first.
            if items.len() as i64 == limit
                || (!items.is_empty() && bytes + record.bytes > limits::PAGE_BYTES)
            {
                return Ok(json!({ "items": items, "next": last }));
            }
            let mut item = Self::shown(key, record)?;
            item["bytes"] = json!(record.bytes);
            items.push(item);
            bytes += record.bytes;
            last = Some(key);
        }
        Ok(json!({ "items": items, "next": null }))
    }

    fn entry(
        &self,
        db: &Connection,
        board: &str,
        person: Id,
    ) -> rusqlite::Result<Option<(f64, Option<String>, i64)>> {
        db.query_row(
            "SELECT Score, Data, UpdatedAt FROM ActivityBoards
             WHERE Source=?1 AND Activity=?2 AND Channel=?3 AND Board=?4 AND UserId=?5",
            params![self.source, self.activity, self.channel, board, person],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
    }

    fn save(&self, db: &Connection, verdict: Verdict) -> ApiResult<Value> {
        let board = given(verdict.board)?;
        let person = given(verdict.person.as_deref().and_then(Id::parse))?;
        let score = given(verdict.score)?;
        let data = verdict.data;
        let shown = |score: f64, data: &Option<String>, at: i64| -> ApiResult<Value> {
            Ok(
                json!({ "score": score, "data": data.as_deref().map(parsed).transpose()?, "updatedAt": at }),
            )
        };
        let current = self.entry(db, &board, person)?;
        if let Some((held, kept, at)) = &current {
            // `keep` holds the better of the two; a tie keeps the one that came first.
            let better = match verdict.keep.as_deref() {
                Some("higher") => score > *held,
                Some("lower") => score < *held,
                _ => true,
            };
            if !better {
                let mut reply = shown(*held, kept, *at)?;
                reply["saved"] = json!(false);
                return Ok(reply);
            }
            if held.total_cmp(&score).is_eq() && *kept == data {
                let mut reply = shown(*held, kept, *at)?;
                reply["saved"] = json!(true);
                return Ok(reply);
            }
        }
        let entries = db.query_row(
            "SELECT COUNT(*) FROM ActivityBoards WHERE Source=?1 AND Activity=?2 AND Channel=?3 AND Board=?4",
            params![self.source, self.activity, self.channel, board],
            |row| row.get::<_, i64>(0),
        )?;
        if entries == 0 {
            let boards = self.count(
                db,
                "SELECT COUNT(*) FROM (SELECT DISTINCT Channel, Board FROM ActivityBoards WHERE Source=?1 AND Activity=?2)",
                false,
            )?;
            if boards >= limits::BOARDS {
                return Err(refuse("quota", "This activity already has 64 boards."));
            }
            if !self.channel.is_empty()
                && self.count(
                    db,
                    "SELECT COUNT(DISTINCT Board) FROM ActivityBoards WHERE Source=?1 AND Activity=?2 AND Channel=?3",
                    true,
                )? >= limits::CHANNEL_BOARDS
            {
                return Err(refuse("quota", "This channel already has 16 boards of this activity."));
            }
        }
        if current.is_none() && entries >= limits::BOARD_ENTRIES {
            return Err(refuse("quota", "This board already holds 100000 entries."));
        }
        let at = Timestamp::now().unix_millis();
        db.execute(
            "INSERT INTO ActivityBoards(Source, Activity, Channel, Board, UserId, Score, Data, UpdatedAt)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(Source, Activity, Channel, Board, UserId) DO UPDATE SET
               Score=excluded.Score, Data=excluded.Data, UpdatedAt=excluded.UpdatedAt",
            params![self.source, self.activity, self.channel, board, person, score, data, at],
        )?;
        let mut reply = shown(score, &data, at)?;
        reply["saved"] = json!(true);
        Ok(reply)
    }

    fn remove(&self, db: &Connection, verdict: Verdict) -> ApiResult<Value> {
        let board = given(verdict.board)?;
        let person = given(verdict.person.as_deref().and_then(Id::parse))?;
        db.execute(
            "DELETE FROM ActivityBoards WHERE Source=?1 AND Activity=?2 AND Channel=?3 AND Board=?4 AND UserId=?5",
            params![self.source, self.activity, self.channel, board, person],
        )?;
        Ok(json!({}))
    }

    /// Best first: by score in the order asked for, then whoever got there
    /// first, then by account so that pages never overlap.
    fn top(&self, db: &Connection, verdict: Verdict) -> ApiResult<Value> {
        let board = given(verdict.board)?;
        let descending = verdict.order.as_deref() != Some("asc");
        let limit = given(verdict.limit)?;
        let offset = given(verdict.offset)?;
        let total: i64 = db.query_row(
            "SELECT COUNT(*) FROM ActivityBoards WHERE Source=?1 AND Activity=?2 AND Channel=?3 AND Board=?4",
            params![self.source, self.activity, self.channel, board],
            |row| row.get(0),
        )?;
        let order = if descending { "DESC" } else { "ASC" };
        let mut statement = db.prepare(&format!(
            "SELECT b.UserId, u.DisplayName, u.AvatarUrl, b.Score, b.Data, b.UpdatedAt
             FROM ActivityBoards b JOIN Users u ON u.Id = b.UserId
             WHERE b.Source=?1 AND b.Activity=?2 AND b.Channel=?3 AND b.Board=?4
             ORDER BY b.Score {order}, b.UpdatedAt, b.UserId LIMIT ?5 OFFSET ?6"
        ))?;
        let rows = statement
            .query_map(
                params![
                    self.source,
                    self.activity,
                    self.channel,
                    board,
                    limit,
                    offset
                ],
                |row| {
                    Ok((
                        row.get::<_, Id>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, f64>(3)?,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, i64>(5)?,
                    ))
                },
            )?
            .collect::<Result<Vec<_>, _>>()?;
        let mut items = Vec::with_capacity(rows.len());
        for (index, (id, name, avatar, score, data, at)) in rows.into_iter().enumerate() {
            items.push(json!({
                "rank": offset + index as i64 + 1,
                "person": super::live::person(id, &name, avatar.as_deref()),
                "score": score, "data": data.as_deref().map(parsed).transpose()?, "updatedAt": at,
            }));
        }
        Ok(json!({ "items": items, "total": total }))
    }

    /// One person's entry with its rank in the order asked for.
    fn ranked(&self, db: &Connection, verdict: Verdict) -> ApiResult<Value> {
        let board = given(verdict.board)?;
        // Somebody who is no account has no entry.
        let Some(person) = verdict.person.as_deref().and_then(Id::parse) else {
            return Ok(json!({ "entry": null }));
        };
        let found = db
            .query_row(
                "SELECT u.DisplayName, u.AvatarUrl, b.Score, b.Data, b.UpdatedAt
                 FROM ActivityBoards b JOIN Users u ON u.Id = b.UserId
                 WHERE b.Source=?1 AND b.Activity=?2 AND b.Channel=?3 AND b.Board=?4 AND b.UserId=?5",
                params![self.source, self.activity, self.channel, board, person],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, f64>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, i64>(4)?,
                    ))
                },
            )
            .optional()?;
        let Some((name, avatar, score, data, at)) = found else {
            return Ok(json!({ "entry": null }));
        };
        let better = if verdict.order.as_deref() == Some("asc") {
            "<"
        } else {
            ">"
        };
        let ahead: i64 = db.query_row(
            &format!(
                "SELECT COUNT(*) FROM ActivityBoards
                 WHERE Source=?1 AND Activity=?2 AND Channel=?3 AND Board=?4
                   AND (Score {better} ?5 OR (Score = ?5 AND (UpdatedAt < ?6 OR (UpdatedAt = ?6 AND UserId < ?7))))"
            ),
            params![self.source, self.activity, self.channel, board, score, at, person],
            |row| row.get(0),
        )?;
        Ok(json!({ "entry": {
            "rank": ahead + 1, "person": super::live::person(person, &name, avatar.as_deref()),
            "score": score, "data": data.as_deref().map(parsed).transpose()?, "updatedAt": at,
        } }))
    }
}

/// Whether the room's channel or direct conversation still exists. A write
/// after it is gone would leave rows that nothing deletes.
pub(super) fn channel_exists(db: &Connection, channel: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM \"Channels\" WHERE \"Id\"=?1)
             OR EXISTS(SELECT 1 FROM \"DirectConversations\" WHERE \"Id\"=?1)",
        [channel],
        |row| row.get(0),
    )
}

/// Answers one call on the room's verdict. The caller holds the activities
/// gate for reading, so an Uninstall cannot run in between.
pub(super) async fn run(state: &AppState, store: Store, verdict: Value) -> ApiResult<Value> {
    let call = verdict["call"].as_str().unwrap_or_default();
    if call.starts_with("file") {
        return super::shared_files::run(state, store, verdict).await;
    }
    let verdict: Verdict = serde_json::from_value(verdict).map_err(ApiError::internal)?;
    let scoped = Scoped::of(store, &verdict.scope)?;
    match verdict.call.as_str() {
        "recordGet" => {
            state
                .database()
                .read(move |db| -> ApiResult<Value> {
                    let key = given(verdict.key)?;
                    let record = scoped.record(db, &key)?;
                    Ok(json!({ "record": record.map(|r| Scoped::shown(&key, &r)).transpose()? }))
                })
                .await
        }
        "recordList" => {
            state
                .database()
                .read(move |db| scoped.list(db, verdict))
                .await
        }
        "boardTop" => {
            state
                .database()
                .read(move |db| scoped.top(db, verdict))
                .await
        }
        "boardGet" => {
            state
                .database()
                .read(move |db| scoped.ranked(db, verdict))
                .await
        }
        "recordSet" | "recordDelete" | "boardSave" | "boardRemove" => {
            state
                .database()
                .write(move |tx| -> ApiResult<Value> {
                    if !scoped.channel.is_empty() && !channel_exists(tx, &scoped.channel)? {
                        return Err(refuse("notFound", "This channel no longer exists."));
                    }
                    match verdict.call.as_str() {
                        "recordSet" => scoped.set_record(tx, verdict),
                        "recordDelete" => scoped.delete_record(tx, verdict),
                        "boardSave" => scoped.save(tx, verdict),
                        _ => scoped.remove(tx, verdict),
                    }
                })
                .await
        }
        _ => Err(ApiError::bad_request()),
    }
}

/// What an activity keeps, for each scope, as Cockpit shows it.
pub(super) fn usage(db: &Connection, source: &str, activity: &str) -> rusqlite::Result<Value> {
    let nothing = json!({ "records": 0, "recordBytes": 0, "boards": 0, "entries": 0, "files": 0, "fileBytes": 0 });
    let mut scopes = [nothing.clone(), nothing];
    let mut records = db.prepare(
        "SELECT Channel <> '', COUNT(*), COALESCE(SUM(Bytes), 0) FROM ActivityRecords
         WHERE Source=?1 AND Activity=?2 GROUP BY Channel <> ''",
    )?;
    for row in records.query_map(params![source, activity], |row| {
        Ok((
            row.get::<_, bool>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })? {
        let (channel, count, bytes) = row?;
        scopes[usize::from(channel)]["records"] = json!(count);
        scopes[usize::from(channel)]["recordBytes"] = json!(bytes);
    }
    let mut boards = db.prepare(
        "SELECT Channel <> '', COUNT(DISTINCT Channel || ' ' || Board), COUNT(*) FROM ActivityBoards
         WHERE Source=?1 AND Activity=?2 GROUP BY Channel <> ''",
    )?;
    for row in boards.query_map(params![source, activity], |row| {
        Ok((
            row.get::<_, bool>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })? {
        let (channel, count, entries) = row?;
        scopes[usize::from(channel)]["boards"] = json!(count);
        scopes[usize::from(channel)]["entries"] = json!(entries);
    }
    let mut files = db.prepare(
        "SELECT Channel <> '', COUNT(*), COALESCE(SUM(SizeBytes), 0) FROM ActivityStoredFiles
         WHERE Source=?1 AND Activity=?2 GROUP BY Channel <> ''",
    )?;
    for row in files.query_map(params![source, activity], |row| {
        Ok((
            row.get::<_, bool>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })? {
        let (channel, count, bytes) = row?;
        scopes[usize::from(channel)]["files"] = json!(count);
        scopes[usize::from(channel)]["fileBytes"] = json!(bytes);
    }
    let channels: i64 = db.query_row(
        "SELECT COUNT(*) FROM (SELECT Channel FROM ActivityRecords WHERE Source=?1 AND Activity=?2 AND Channel <> ''
         UNION SELECT Channel FROM ActivityBoards WHERE Source=?1 AND Activity=?2 AND Channel <> ''
         UNION SELECT Channel FROM ActivityStoredFiles WHERE Source=?1 AND Activity=?2 AND Channel <> '')",
        params![source, activity],
        |row| row.get(0),
    )?;
    let [instance, mut channel] = scopes;
    channel["channels"] = json!(channels);
    Ok(json!({ "instance": instance, "channel": channel }))
}

/// Deletes everything an activity keeps, in both scopes, files included.
/// Revisions keep counting, so none is ever given twice.
pub(super) fn wipe(db: &Connection, source: &str, activity: &str) -> rusqlite::Result<()> {
    db.execute(
        "DELETE FROM ActivityRecords WHERE Source=?1 AND Activity=?2",
        params![source, activity],
    )?;
    db.execute(
        "DELETE FROM ActivityBoards WHERE Source=?1 AND Activity=?2",
        params![source, activity],
    )?;
    // Each file's object is queued for deletion by `shared_files.sql`.
    db.execute(
        "DELETE FROM ActivityStoredFiles WHERE Source=?1 AND Activity=?2",
        params![source, activity],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: &str = include_str!("../../../../../sdk/test/fixtures/storage-limits.json");

    #[test]
    fn the_server_counts_to_the_limits_the_simulator_keeps() {
        let fixture: Value = serde_json::from_str(LIMITS).unwrap();
        let limits = &fixture["limits"];
        for (name, value) in [
            ("records", limits::RECORDS),
            ("recordBytes", limits::RECORD_BYTES),
            ("channelRecords", limits::CHANNEL_RECORDS),
            ("pageBytes", limits::PAGE_BYTES),
            ("boards", limits::BOARDS),
            ("channelBoards", limits::CHANNEL_BOARDS),
            ("boardEntries", limits::BOARD_ENTRIES),
        ] {
            assert_eq!(limits[name].as_i64(), Some(value), "{name}");
        }
    }

    fn status(error: ApiError) -> StatusCode {
        match error {
            ApiError::Problem(problem) => problem.status(),
            other => panic!("not a refusal: {other:?}"),
        }
    }

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.pragma_update(None, "foreign_keys", true).unwrap();
        db.execute_batch(
            "CREATE TABLE Users (Id TEXT PRIMARY KEY, DisplayName TEXT NOT NULL, AvatarUrl TEXT);
             CREATE TABLE Channels (Id TEXT PRIMARY KEY);
             CREATE TABLE DirectConversations (Id TEXT PRIMARY KEY);
             CREATE TABLE ActivityInstalls (Id TEXT PRIMARY KEY, Source TEXT, Activity TEXT);",
        )
        .unwrap();
        db.execute_batch(
            "CREATE TABLE ObjectDeletions (ObjectKey TEXT PRIMARY KEY, QueuedAt TEXT NOT NULL);",
        )
        .unwrap();
        db.execute_batch(include_str!("shared_store.sql")).unwrap();
        db.execute_batch(include_str!("shared_files.sql")).unwrap();
        db
    }

    fn person(db: &Connection, name: &str) -> Id {
        let id = Id::random();
        db.execute(
            "INSERT INTO Users(Id, DisplayName) VALUES(?1, ?2)",
            params![id, name],
        )
        .unwrap();
        id
    }

    fn scoped(channel: &str) -> Scoped {
        Scoped {
            source: "https://github.com/test/demo".into(),
            activity: "board".into(),
            channel: channel.into(),
        }
    }

    fn verdict(actor: Id, call: Value) -> Verdict {
        let mut call = call;
        call["actor"] = json!(actor);
        call["scope"] = json!("instance");
        if let Some(value) = call.get("value").cloned() {
            let text = value.to_string();
            call["bytes"] = json!(text.len());
            call["value"] = json!(text);
        }
        serde_json::from_value(call).unwrap()
    }

    #[test]
    fn records_compare_and_set_survive_a_replay_and_never_repeat_a_revision() {
        let db = database();
        let alice = person(&db, "Alice");
        let bob = person(&db, "Bob");
        let store = scoped("");
        let set = |who: Id, value: Value, expected: Option<i64>| {
            let mut call = json!({"call": "recordSet", "key": "doc", "value": value});
            if let Some(expected) = expected {
                call["expected"] = json!(expected);
            }
            store.set_record(&db, verdict(who, call))
        };
        assert_eq!(set(alice, json!({"v": 1}), Some(0)).unwrap()["revision"], 1);
        assert_eq!(set(alice, json!({"v": 1}), Some(0)).unwrap()["revision"], 1);
        let conflict = set(bob, json!({"v": 2}), Some(0)).unwrap_err();
        assert_eq!(status(conflict), StatusCode::CONFLICT);
        assert_eq!(set(bob, json!({"v": 2}), Some(1)).unwrap()["revision"], 2);
        assert_eq!(set(bob, json!({"v": 2}), None).unwrap()["revision"], 2);
        let delete = |expected: i64| {
            store.delete_record(
                &db,
                verdict(
                    alice,
                    json!({"call": "recordDelete", "key": "doc", "expected": expected}),
                ),
            )
        };
        assert!(delete(1).is_err());
        assert_eq!(delete(2).unwrap(), json!({}));
        assert_eq!(delete(2).unwrap(), json!({}));
        assert_eq!(set(alice, json!(1), Some(0)).unwrap()["revision"], 3);
        assert!(set(alice, json!(2), Some(1)).is_err());
        let record = store.record(&db, "doc").unwrap().unwrap();
        assert_eq!(
            (record.revision, record.previous, record.author),
            (3, 0, Some(alice))
        );
        // The account goes; what it wrote stays without an author.
        db.execute("DELETE FROM Users WHERE Id=?1", [alice])
            .unwrap();
        assert_eq!(store.record(&db, "doc").unwrap().unwrap().author, None);
    }

    #[test]
    fn a_page_follows_byte_order_and_stops_near_a_mebibyte() {
        let db = database();
        let alice = person(&db, "Alice");
        let store = scoped("");
        for key in [
            "img/\u{10000}",
            "img/\u{ffff}",
            "img/a",
            "note",
            "img/b",
            "img%",
        ] {
            store
                .set_record(
                    &db,
                    verdict(
                        alice,
                        json!({"call": "recordSet", "key": key, "value": key}),
                    ),
                )
                .unwrap();
        }
        let page = |prefix: &str, after: Option<&str>, limit: i64| {
            let mut call = json!({"call": "recordList", "prefix": prefix, "limit": limit});
            if let Some(after) = after {
                call["after"] = json!(after);
            }
            store.list(&db, verdict(alice, call)).unwrap()
        };
        let first = page("img/", None, 3);
        let keys: Vec<_> = first["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["key"].clone())
            .collect();
        assert_eq!(
            keys,
            [json!("img/a"), json!("img/b"), json!("img/\u{ffff}")]
        );
        assert_eq!(first["next"], "img/\u{ffff}");
        let rest = page("img/", Some("img/\u{ffff}"), 3);
        assert_eq!(rest["items"][0]["key"], "img/\u{10000}");
        assert_eq!(rest["next"], Value::Null);
        assert_eq!(page("img%", None, 50)["items"].as_array().unwrap().len(), 1);
        let big = "x".repeat(60 * 1024);
        for index in 0..20 {
            store
                .set_record(
                    &db,
                    verdict(alice, json!({"call": "recordSet", "key": format!("big/{index:02}"), "value": big})),
                )
                .unwrap();
        }
        let capped = page("big/", None, 100);
        assert_eq!(capped["items"].as_array().unwrap().len(), 17);
        assert_eq!(capped["next"], "big/16");
    }

    #[test]
    fn a_channel_holds_2000_records_and_its_rows_go_with_it() {
        let db = database();
        let alice = person(&db, "Alice");
        let room = Id::random();
        db.execute("INSERT INTO Channels(Id) VALUES(?1)", [room])
            .unwrap();
        let store = scoped(&room.to_db_text());
        for index in 0..limits::CHANNEL_RECORDS {
            store
                .set_record(
                    &db,
                    verdict(
                        alice,
                        json!({"call": "recordSet", "key": format!("k{index}"), "value": index}),
                    ),
                )
                .unwrap();
        }
        let full = store
            .set_record(
                &db,
                verdict(
                    alice,
                    json!({"call": "recordSet", "key": "more", "value": 1}),
                ),
            )
            .unwrap_err();
        assert_eq!(status(full), StatusCode::INSUFFICIENT_STORAGE);
        scoped("")
            .set_record(
                &db,
                verdict(
                    alice,
                    json!({"call": "recordSet", "key": "more", "value": 1}),
                ),
            )
            .unwrap();
        let used = usage(&db, &store.source, &store.activity).unwrap();
        assert_eq!(used["channel"]["records"], 2000);
        assert_eq!(used["channel"]["channels"], 1);
        assert_eq!(used["instance"]["records"], 1);
        db.execute("DELETE FROM Channels WHERE Id=?1", [room])
            .unwrap();
        let used = usage(&db, &store.source, &store.activity).unwrap();
        assert_eq!(used["channel"]["records"], 0);
        assert_eq!(used["instance"]["records"], 1);
        db.execute(
            "INSERT INTO ActivityInstalls(Id, Source, Activity) VALUES('X', ?1, ?2)",
            params![store.source, store.activity],
        )
        .unwrap();
        db.execute("DELETE FROM ActivityInstalls", []).unwrap();
        assert_eq!(
            usage(&db, &store.source, &store.activity).unwrap()["instance"]["records"],
            0
        );
    }

    #[test]
    fn a_direct_call_keeps_its_own_data_until_the_conversation_goes() {
        let db = database();
        let alice = person(&db, "Alice");
        let call = Id::random();
        db.execute("INSERT INTO DirectConversations(Id) VALUES(?1)", [call])
            .unwrap();
        let store = scoped(&call.to_db_text());
        store
            .set_record(
                &db,
                verdict(alice, json!({"call": "recordSet", "key": "k", "value": 1})),
            )
            .unwrap();
        store
            .save(
                &db,
                verdict(
                    alice,
                    json!({"call": "boardSave", "board": "best", "person": alice, "score": 1}),
                ),
            )
            .unwrap();
        let used = usage(&db, &store.source, &store.activity).unwrap();
        assert_eq!(used["channel"]["records"], 1);
        assert_eq!(used["channel"]["entries"], 1);
        db.execute("DELETE FROM DirectConversations WHERE Id=?1", [call])
            .unwrap();
        let used = usage(&db, &store.source, &store.activity).unwrap();
        assert_eq!(
            used["channel"],
            json!({"records": 0, "recordBytes": 0, "boards": 0, "entries": 0, "files": 0, "fileBytes": 0, "channels": 0})
        );
    }

    #[test]
    fn boards_keep_the_better_score_and_rank_ties_by_who_came_first() {
        let db = database();
        let alice = person(&db, "Alice");
        let bob = person(&db, "Bob");
        let store = scoped("");
        let save = |who: Id, score: f64, keep: Option<&str>| {
            let mut call =
                json!({"call": "boardSave", "board": "speed", "person": who, "score": score});
            if let Some(keep) = keep {
                call["keep"] = json!(keep);
            }
            store.save(&db, verdict(who, call)).unwrap()
        };
        assert_eq!(save(alice, 30.0, None)["saved"], true);
        assert_eq!(save(alice, 40.0, Some("lower"))["saved"], false);
        assert_eq!(save(alice, 30.0, Some("lower"))["saved"], false);
        std::thread::sleep(std::time::Duration::from_millis(3));
        assert_eq!(save(bob, 30.0, None)["saved"], true);
        let top = |order: &str, offset: i64| {
            store
                .top(&db, verdict(alice, json!({"call": "boardTop", "board": "speed", "order": order, "limit": 10, "offset": offset})))
                .unwrap()
        };
        let fastest = top("asc", 0);
        assert_eq!(fastest["total"], 2);
        assert_eq!(fastest["items"][0]["person"]["name"], "Alice");
        assert_eq!(fastest["items"][1]["rank"], 2);
        std::thread::sleep(std::time::Duration::from_millis(3));
        save(bob, 25.0, Some("lower"));
        let rank = |order: &str| {
            store
                .ranked(&db, verdict(bob, json!({"call": "boardGet", "board": "speed", "person": alice, "order": order})))
                .unwrap()["entry"]["rank"]
                .clone()
        };
        assert_eq!(rank("asc"), 2);
        assert_eq!(rank("desc"), 1);
        assert_eq!(top("desc", 1)["items"][0]["person"]["name"], "Bob");
        db.execute("DELETE FROM Users WHERE Id=?1", [bob]).unwrap();
        assert_eq!(top("desc", 0)["total"], 1);
    }

    #[test]
    fn a_channel_keeps_16_boards_and_the_activity_64() {
        let db = database();
        let alice = person(&db, "Alice");
        let save = |channel: &str, board: String| {
            scoped(channel).save(
                &db,
                verdict(
                    alice,
                    json!({"call": "boardSave", "board": board, "person": alice, "score": 1}),
                ),
            )
        };
        for room in ["a", "b", "c", "d"] {
            for index in 0..16 {
                save(room, format!("b{index}")).unwrap();
            }
            assert!(save(room, "b16".into()).is_err());
        }
        assert!(save("", "b0".into()).is_err());
        assert!(save("a", "b0".into()).is_ok());
    }
}
