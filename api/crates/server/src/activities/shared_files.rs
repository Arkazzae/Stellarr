//! Files in shared storage (`session.storage.files`): the bytes are an object
//! in the store under a random key, and a row in `ActivityStoredFiles` says
//! which activity, scope and account they belong to (`shared_files.sql`).
//!
//! The frame never names an instance address: the parent page sends and
//! fetches the bytes with the frame's lease, over the two routes here, and
//! hands a `Blob` over the media port. `sdk/dev/room.js` gives its verdict on
//! every call before a byte is read, as for records and boards. What the
//! store serves is inert: the media type a frame gave is metadata the SDK
//! puts on the `Blob`, never what the response says it is.
use axum::{
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::live::{ActivityParent, Scope, storage_verdict};
use super::shared_store::{Scoped, Store, channel_exists, refuse};
use crate::{
    auth::Caller,
    http::{ApiError, ApiResult, Json, Path, Query},
    object_store::staging_dir,
    state::AppState,
    uploads::Staged,
    values::{Id, Timestamp},
};

/// What the server counts; `sdk/test/fixtures/storage-limits.json` holds
/// these too. Totals per activity count the instance scope and every channel.
pub(super) mod limits {
    pub const FILE_BYTES: i64 = 16 * 1024 * 1024;
    pub const FILES: i64 = 10_000;
    pub const ACTIVITY_FILE_BYTES: i64 = 512 * 1024 * 1024;
    pub const ACCOUNT_FILE_BYTES: i64 = 64 * 1024 * 1024;
    pub const CHANNEL_FILE_BYTES: i64 = 128 * 1024 * 1024;
}

/// The folder of the store that holds these files' objects.
pub(crate) const FILE_OBJECTS: &str = "activity-files/";

/// Where a file's bytes are kept: a key that says nothing of its name.
fn object_key(id: Id) -> String {
    format!("{FILE_OBJECTS}{id}")
}

struct File {
    id: Id,
    name: String,
    content_type: String,
    bytes: i64,
    author: Id,
    created_at: i64,
}

const COLUMNS: &str =
    "\"Id\", \"Name\", \"ContentType\", \"SizeBytes\", \"UploadedById\", \"CreatedAt\"";

fn read_file(row: &rusqlite::Row) -> rusqlite::Result<File> {
    Ok(File {
        id: row.get(0)?,
        name: row.get(1)?,
        content_type: row.get(2)?,
        bytes: row.get(3)?,
        author: row.get(4)?,
        created_at: row.get(5)?,
    })
}

impl File {
    fn shown(&self) -> Value {
        json!({
            "id": self.id, "name": self.name, "type": self.content_type, "size": self.bytes,
            "author": self.author, "createdAt": self.created_at,
        })
    }
}

/// A file of this scope, with the key of its object.
fn find(db: &Connection, scoped: &Scoped, id: Id) -> rusqlite::Result<Option<(File, String)>> {
    db.query_row(
        &format!(
            "SELECT {COLUMNS}, \"ObjectKey\" FROM \"ActivityStoredFiles\"
             WHERE \"Id\"=?1 AND \"Source\"=?2 AND \"Activity\"=?3 AND \"Channel\"=?4"
        ),
        params![id, scoped.source, scoped.activity, scoped.channel],
        |row| Ok((read_file(row)?, row.get(6)?)),
    )
    .optional()
}

/// A page of the scope's files in a fixed order, with the cursor of the next.
fn list(db: &Connection, scoped: &Scoped, after: Option<Id>, limit: i64) -> ApiResult<Value> {
    let mut statement = db.prepare(&format!(
        "SELECT {COLUMNS} FROM \"ActivityStoredFiles\"
         WHERE \"Source\"=?1 AND \"Activity\"=?2 AND \"Channel\"=?3 AND \"Id\" > ?4
         ORDER BY \"Id\" LIMIT ?5"
    ))?;
    let after = after.map(|id| id.to_db_text()).unwrap_or_default();
    let files = statement
        .query_map(
            params![
                scoped.source,
                scoped.activity,
                scoped.channel,
                after,
                limit + 1
            ],
            read_file,
        )?
        .collect::<Result<Vec<_>, _>>()?;
    let page = usize::try_from(limit).unwrap_or(0);
    let next = (files.len() > page)
        .then(|| page.checked_sub(1).and_then(|last| files.get(last)))
        .flatten()
        .map(|file| file.id);
    let items: Vec<Value> = files.iter().take(page).map(File::shown).collect();
    Ok(json!({ "items": items, "next": next }))
}

/// Keeps the row of a stored object, within every quota. The installation
/// and the channel must still exist: an Uninstall or a deleted channel
/// between the verdict and here would otherwise leave a row nothing deletes.
fn insert(db: &Connection, scoped: &Scoped, file: &File, key: &str) -> ApiResult<()> {
    let installed: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM \"ActivityInstalls\" WHERE \"Source\"=?1 AND \"Activity\"=?2)",
        params![scoped.source, scoped.activity],
        |row| row.get(0),
    )?;
    if !installed {
        return Err(refuse("notFound", "This activity is no longer installed."));
    }
    if scoped.in_channel() && !channel_exists(db, &scoped.channel)? {
        return Err(refuse("notFound", "This channel no longer exists."));
    }
    let (count, total): (i64, i64) = db.query_row(
        "SELECT COUNT(*), COALESCE(SUM(\"SizeBytes\"), 0) FROM \"ActivityStoredFiles\"
         WHERE \"Source\"=?1 AND \"Activity\"=?2",
        params![scoped.source, scoped.activity],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if count >= limits::FILES {
        return Err(refuse("quota", "This activity already keeps 10000 files."));
    }
    if total + file.bytes > limits::ACTIVITY_FILE_BYTES {
        return Err(refuse("quota", "This activity's files would pass 512 MiB."));
    }
    let own: i64 = db.query_row(
        "SELECT COALESCE(SUM(\"SizeBytes\"), 0) FROM \"ActivityStoredFiles\"
         WHERE \"Source\"=?1 AND \"Activity\"=?2 AND \"UploadedById\"=?3",
        params![scoped.source, scoped.activity, file.author],
        |row| row.get(0),
    )?;
    if own + file.bytes > limits::ACCOUNT_FILE_BYTES {
        return Err(refuse(
            "quota",
            "Your files in this activity would pass 64 MiB.",
        ));
    }
    // An account's own files count to that account's limit alone.
    if scoped.in_channel() {
        let here: i64 = db.query_row(
            "SELECT COALESCE(SUM(\"SizeBytes\"), 0) FROM \"ActivityStoredFiles\"
             WHERE \"Source\"=?1 AND \"Activity\"=?2 AND \"Channel\"=?3",
            params![scoped.source, scoped.activity, scoped.channel],
            |row| row.get(0),
        )?;
        if here + file.bytes > limits::CHANNEL_FILE_BYTES {
            return Err(refuse(
                "quota",
                "This channel's files of this activity would pass 128 MiB.",
            ));
        }
    }
    db.execute(
        "INSERT INTO \"ActivityStoredFiles\" (\"Id\", \"Source\", \"Activity\", \"Channel\", \"Name\",
           \"ContentType\", \"SizeBytes\", \"UploadedById\", \"ObjectKey\", \"CreatedAt\")
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            file.id,
            scoped.source,
            scoped.activity,
            scoped.channel,
            file.name,
            file.content_type,
            file.bytes,
            file.author,
            key,
            file.created_at
        ],
    )?;
    Ok(())
}

/// Notes the upload of `key` as under way, before its object is written.
fn begin(db: &Connection, key: &str, at: Timestamp) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO \"ActivityFileUploads\" (\"ObjectKey\", \"StartedAt\") VALUES (?1, ?2)",
        params![key, at],
    )?;
    Ok(())
}

/// Keeps the row of an object whose upload was noted, and clears the note in
/// the same transaction. A note the housekeeping took meanwhile means the
/// object is queued for deletion: the file is not kept.
fn finish(db: &Connection, scoped: &Scoped, file: &File, key: &str) -> ApiResult<()> {
    let noted = db.execute(
        "DELETE FROM \"ActivityFileUploads\" WHERE \"ObjectKey\"=?1",
        [key],
    )?;
    if noted != 1 {
        return Err(refuse("failed", "The upload took too long."));
    }
    insert(db, scoped, file, key)
}

/// Takes the object of an upload that is not kept back out of the store, and
/// clears its note. A store that cannot be reached gets the key on the
/// deletion queue instead; a database that cannot be written leaves the note
/// for the housekeeping.
async fn abandon(state: &AppState, key: &str) {
    let deleted = state.storage().delete(key).await;
    if let Err(cause) = &deleted {
        tracing::warn!(%cause, key = %key, "an activity file that was not kept waits on the deletion queue");
    }
    let (key, queue) = (key.to_owned(), deleted.is_err());
    let cleared = state
        .database()
        .write(move |tx| -> Result<(), crate::database::DbError> {
            tx.execute(
                "DELETE FROM \"ActivityFileUploads\" WHERE \"ObjectKey\"=?1",
                [&key],
            )?;
            if queue {
                crate::housekeeping::queue_deletion(tx, &key, Timestamp::now())?;
            }
            Ok(())
        })
        .await;
    if let Err(cause) = cleared {
        tracing::warn!(%cause, "the note of an activity file that was not kept stays for the housekeeping");
    }
}

fn verdict_file(verdict: &Value) -> ApiResult<Id> {
    verdict["file"]
        .as_str()
        .and_then(Id::parse)
        .ok_or_else(ApiError::bad_request)
}

/// Answers the calls on files that carry no bytes, on the room's verdict.
pub(super) async fn run(state: &AppState, store: Store, verdict: Value) -> ApiResult<Value> {
    let scoped = Scoped::of(store, verdict["scope"].as_str().unwrap_or_default())?;
    match verdict["call"].as_str().unwrap_or_default() {
        "fileInfo" => {
            let id = verdict_file(&verdict)?;
            state
                .database()
                .read(move |db| -> ApiResult<Value> {
                    Ok(json!({ "file": find(db, &scoped, id)?.map(|(file, _)| file.shown()) }))
                })
                .await
        }
        "fileList" => {
            let after = match verdict["after"].as_str() {
                Some(text) => Some(Id::parse(text).ok_or_else(ApiError::bad_request)?),
                None => None,
            };
            let limit = verdict["limit"]
                .as_i64()
                .ok_or_else(ApiError::bad_request)?;
            state
                .database()
                .read(move |db| list(db, &scoped, after, limit))
                .await
        }
        "fileDelete" => {
            let id = verdict_file(&verdict)?;
            let actor = verdict["actor"]
                .as_str()
                .and_then(Id::parse)
                .ok_or_else(ApiError::bad_request)?;
            // Only the host of a session under host authority is `host`.
            let host = verdict["host"] == true;
            state
                .database()
                .write(move |tx| -> ApiResult<Value> {
                    // Gone already, perhaps by this very call before its answer was lost.
                    let Some((file, _)) = find(tx, &scoped, id)? else {
                        return Ok(json!({}));
                    };
                    if file.author != actor && !host {
                        return Err(refuse(
                            "readOnly",
                            "Only its author, or the host, deletes a file.",
                        ));
                    }
                    // The trigger queues the object for deletion.
                    tx.execute("DELETE FROM \"ActivityStoredFiles\" WHERE \"Id\"=?1", [id])?;
                    Ok(json!({}))
                })
                .await
        }
        _ => Err(ApiError::bad_request()),
    }
}

/// The scope, name and media type of an upload; the lease and the frame ride
/// in headers, so that they stay out of addresses and logs.
#[derive(Deserialize)]
pub(super) struct Upload {
    scope: String,
    name: String,
    #[serde(rename = "type")]
    content_type: String,
}

fn lease(headers: &HeaderMap) -> ApiResult<((Id, Id), String)> {
    let header = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
    let install = header("x-stellarr-install")
        .and_then(Id::parse)
        .ok_or_else(ApiError::forbidden)?;
    let access = header("x-stellarr-access")
        .and_then(Id::parse)
        .ok_or_else(ApiError::forbidden)?;
    let frame = header("x-stellarr-frame")
        .filter(|frame| !frame.is_empty() && frame.len() <= 128)
        .ok_or_else(ApiError::bad_request)?;
    Ok(((install, access), frame.to_owned()))
}

/// Stores one file. The room's verdict on the declared size comes before a
/// byte is read, and the body may not pass it: it goes to the staging folder
/// as it arrives, so that the uploads under way hold no file whole in
/// memory. The key is noted before the object is written; the quotas are
/// checked on the row in the transaction that writes it and clears the note,
/// and a refused row takes its object back out of the store. A note that
/// stays, because the server stopped in between, is the housekeeping's.
pub(super) async fn upload(
    State(state): State<AppState>,
    caller: Caller,
    Path(path): Path<String>,
    ActivityParent(origin): ActivityParent,
    Query(query): Query<Upload>,
    request: Request,
) -> ApiResult<Json<Value>> {
    let channel = Scope::from_path(&path, caller.user)?;
    let (parts, body) = request.into_parts();
    let (lease, frame) = lease(&parts.headers)?;
    let declared = parts
        .headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<i64>().ok())
        .ok_or_else(|| ApiError::status(StatusCode::LENGTH_REQUIRED))?;
    let action = json!({
        "op": "storage", "frame": frame, "scope": query.scope, "call": "filePut",
        "name": query.name, "type": query.content_type, "bytes": declared,
    });
    let (verdict, store) = {
        let _gate = state.activities().changes.read().await;
        storage_verdict(&state, channel, caller, &origin, lease, action).await?
    };
    let scoped = Scoped::of(store, verdict["scope"].as_str().unwrap_or_default())?;
    // The room let no size through beyond the limit; this holds the body to it.
    let length = u64::try_from(declared.clamp(0, limits::FILE_BYTES)).unwrap_or(0);
    let staged = Staged::from_body(&staging_dir(state.settings()), length, body)
        .await
        .map_err(ApiError::internal)?
        .filter(|staged| i64::try_from(staged.length).ok() == Some(declared))
        .ok_or_else(ApiError::bad_request)?;
    let file = File {
        id: Id::random(),
        name: verdict["name"].as_str().unwrap_or_default().to_owned(),
        content_type: verdict["type"].as_str().unwrap_or_default().to_owned(),
        bytes: declared,
        author: caller.user,
        created_at: Timestamp::now().unix_millis(),
    };
    // The instance's own limits on stored bytes hold for these files too.
    let _admitted = crate::uploads::transfer::reserve(&state, caller.user, declared).await?;
    let key = object_key(file.id);
    let noted = key.clone();
    state
        .database()
        .write(move |tx| -> ApiResult<()> { Ok(begin(tx, &noted, Timestamp::now())?) })
        .await?;
    let shown = file.shown();
    let kept: ApiResult<()> = async {
        crate::uploads::transfer::store_file(&state, &key, &staged).await?;
        let row = key.clone();
        state
            .database()
            .write(move |tx| finish(tx, &scoped, &file, &row))
            .await
    }
    .await;
    if let Err(error) = kept {
        abandon(&state, &key).await;
        return Err(error);
    }
    Ok(Json(shown))
}

/// Sends one file's bytes to the parent page, which hands them to the frame.
/// A POST, so that the browser names the page's origin as for every other
/// call of a frame.
pub(super) async fn download(
    State(state): State<AppState>,
    caller: Caller,
    Path(path): Path<String>,
    ActivityParent(origin): ActivityParent,
    Json(input): Json<Value>,
) -> ApiResult<Response> {
    let channel = Scope::from_path(&path, caller.user)?;
    let install = input["install"]
        .as_str()
        .and_then(Id::parse)
        .ok_or_else(ApiError::bad_request)?;
    let access = input["access"]
        .as_str()
        .and_then(Id::parse)
        .ok_or_else(ApiError::forbidden)?;
    let mut action = input["action"].clone();
    if action["call"] != "fileGet" {
        return Err(ApiError::bad_request());
    }
    action["op"] = json!("storage");
    let (verdict, store) = {
        let _gate = state.activities().changes.read().await;
        storage_verdict(&state, channel, caller, &origin, (install, access), action).await?
    };
    let id = verdict_file(&verdict)?;
    let scoped = Scoped::of(store, verdict["scope"].as_str().unwrap_or_default())?;
    let found = state
        .database()
        .read(move |db| -> ApiResult<_> { Ok(find(db, &scoped, id)?) })
        .await?;
    let Some((file, key)) = found else {
        return Err(refuse("notFound", "No such file."));
    };
    let stored = match state.storage().get(&key, None).await {
        Ok(stored) => stored,
        Err(stellarr_storage::Error::NotFound(_)) => {
            return Err(refuse("notFound", "No such file."));
        }
        Err(error) => return Err(ApiError::internal(error)),
    };
    let mut response = Response::new(Body::empty());
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(stored.length));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    // `room.js` let only a plain media type through, which a header holds as it is.
    if let Ok(value) = HeaderValue::from_str(&file.content_type) {
        headers.insert("x-stellarr-file-type", value);
    }
    *response.body_mut() = crate::assets::stream(stored);
    Ok(response)
}

/// A page of an installation's files for Cockpit, each with its scope and,
/// in a channel, the channel and server it belongs to. Files of an account's
/// own scope are its own: Cockpit counts them (`usage`) and lists none.
pub(super) fn cockpit_page(
    db: &Connection,
    (source, activity): (&str, &str),
    after: Option<Id>,
    limit: i64,
) -> rusqlite::Result<Value> {
    let mut statement = db.prepare(
        "SELECT f.\"Id\", f.\"Name\", f.\"ContentType\", f.\"SizeBytes\", f.\"UploadedById\", f.\"CreatedAt\",
                f.\"Channel\", u.\"DisplayName\", c.\"Name\", s.\"Name\", d.\"Id\" IS NOT NULL
         FROM \"ActivityStoredFiles\" f
         LEFT JOIN \"Users\" u ON u.\"Id\" = f.\"UploadedById\"
         LEFT JOIN \"Channels\" c ON c.\"Id\" = f.\"Channel\"
         LEFT JOIN \"Servers\" s ON s.\"Id\" = c.\"ServerId\"
         LEFT JOIN \"DirectConversations\" d ON d.\"Id\" = f.\"Channel\"
         WHERE f.\"Source\"=?1 AND f.\"Activity\"=?2 AND f.\"Id\" > ?3
           AND substr(f.\"Channel\", 1, 1) <> '@'
         ORDER BY f.\"Id\" LIMIT ?4",
    )?;
    let after = after.map(|id| id.to_db_text()).unwrap_or_default();
    let rows = statement
        .query_map(params![source, activity, after, limit + 1], |row| {
            let file = read_file(row)?;
            let channel: String = row.get(6)?;
            let author: Option<String> = row.get(7)?;
            let place = if channel.is_empty() {
                Value::Null
            } else {
                // A direct call has no name to show but who is in it, which
                // stays private; a channel that is gone has none either.
                json!({
                    "id": Id::parse(&channel),
                    "name": row.get::<_, Option<String>>(8)?,
                    "server": row.get::<_, Option<String>>(9)?,
                    "direct": row.get::<_, bool>(10)?,
                })
            };
            let mut shown = file.shown();
            shown["author"] = json!({ "id": file.author, "name": author });
            shown["scope"] = json!(if channel.is_empty() {
                "instance"
            } else {
                "channel"
            });
            shown["channel"] = place;
            Ok((file.id, shown))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let page = usize::try_from(limit).unwrap_or(0);
    let next = (rows.len() > page)
        .then(|| page.checked_sub(1).and_then(|last| rows.get(last)))
        .flatten()
        .map(|(id, _)| *id);
    let items: Vec<Value> = rows
        .into_iter()
        .take(page)
        .map(|(_, shown)| shown)
        .collect();
    Ok(json!({ "items": items, "next": next }))
}

/// Deletes one file of an installation from Cockpit; false when it has none
/// by that id among those Cockpit lists. The trigger queues its object for
/// deletion.
pub(super) fn cockpit_delete(
    db: &Connection,
    (source, activity): (&str, &str),
    id: Id,
) -> rusqlite::Result<bool> {
    Ok(db.execute(
        "DELETE FROM \"ActivityStoredFiles\" WHERE \"Id\"=?1 AND \"Source\"=?2 AND \"Activity\"=?3
           AND substr(\"Channel\", 1, 1) <> '@'",
        params![id, source, activity],
    )? > 0)
}

#[cfg(test)]
mod tests {
    use super::super::shared_store::Reach;
    use super::*;

    const LIMITS: &str = include_str!("../../../../../sdk/test/fixtures/storage-limits.json");

    #[test]
    fn the_server_counts_files_to_the_limits_the_simulator_keeps() {
        let fixture: Value = serde_json::from_str(LIMITS).unwrap();
        let limits = &fixture["limits"];
        for (name, value) in [
            ("fileBytes", limits::FILE_BYTES),
            ("files", limits::FILES),
            ("activityFileBytes", limits::ACTIVITY_FILE_BYTES),
            ("accountFileBytes", limits::ACCOUNT_FILE_BYTES),
            ("channelFileBytes", limits::CHANNEL_FILE_BYTES),
        ] {
            assert_eq!(limits[name].as_i64(), Some(value), "{name}");
        }
    }

    const SOURCE: &str = "https://github.com/test/demo";

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.pragma_update(None, "foreign_keys", true).unwrap();
        db.execute_batch(
            "CREATE TABLE Users (Id TEXT PRIMARY KEY, DisplayName TEXT NOT NULL, AvatarUrl TEXT);
             CREATE TABLE Servers (Id TEXT PRIMARY KEY, Name TEXT NOT NULL);
             CREATE TABLE Channels (Id TEXT PRIMARY KEY, ServerId TEXT, Name TEXT NOT NULL);
             CREATE TABLE DirectConversations (Id TEXT PRIMARY KEY);
             CREATE TABLE ActivityInstalls (Id TEXT PRIMARY KEY, Source TEXT, Activity TEXT);
             CREATE TABLE ObjectDeletions (ObjectKey TEXT PRIMARY KEY, QueuedAt TEXT NOT NULL);
             INSERT INTO ActivityInstalls VALUES ('install', 'https://github.com/test/demo', 'board');",
        )
        .unwrap();
        db.execute_batch(include_str!("shared_store.sql")).unwrap();
        db.execute_batch(include_str!("shared_files.sql")).unwrap();
        db.execute_batch(include_str!("shared_file_uploads.sql"))
            .unwrap();
        db.execute_batch(include_str!("own_store.sql")).unwrap();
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
            source: SOURCE.into(),
            activity: "board".into(),
            channel: channel.into(),
            reach: if channel.is_empty() {
                Reach::Instance
            } else {
                Reach::Channel(Id::parse(channel).unwrap_or_else(Id::random))
            },
        }
    }

    fn own(account: Id) -> Scoped {
        Scoped::of(
            Store {
                source: SOURCE.into(),
                activity: "board".into(),
                channel: None,
                account,
            },
            "mine",
        )
        .unwrap()
    }

    /// Keeps a file of `bytes` by `author` without its bytes, and its key.
    fn keep(db: &Connection, store: &Scoped, author: Id, bytes: i64) -> ApiResult<String> {
        let file = File {
            id: Id::random(),
            name: "a.png".into(),
            content_type: "image/png".into(),
            bytes,
            author,
            created_at: 1,
        };
        let key = object_key(file.id);
        insert(db, store, &file, &key)?;
        Ok(key)
    }

    fn queued(db: &Connection) -> i64 {
        db.query_row("SELECT COUNT(*) FROM ObjectDeletions", [], |row| row.get(0))
            .unwrap()
    }

    fn status(error: ApiError) -> StatusCode {
        match error {
            ApiError::Problem(problem) => problem.status(),
            other => panic!("not a refusal: {other:?}"),
        }
    }

    #[test]
    fn files_keep_to_the_account_the_channel_and_the_activity() {
        let db = database();
        let alice = person(&db, "Alice");
        let bob = person(&db, "Bob");
        let room = Id::random();
        db.execute("INSERT INTO Channels(Id, Name) VALUES(?1, 'salon')", [room])
            .unwrap();
        let here = scoped(&room.to_db_text());
        let sixteen = limits::FILE_BYTES;
        for _ in 0..4 {
            keep(&db, &here, alice, sixteen).unwrap();
        }
        // Alice has 64 MiB here; one byte more is hers to free.
        let full = keep(&db, &scoped(""), alice, 1).unwrap_err();
        assert_eq!(status(full), StatusCode::INSUFFICIENT_STORAGE);
        for _ in 0..4 {
            keep(&db, &here, bob, sixteen).unwrap();
        }
        // The channel holds 128 MiB of this activity.
        let carol = person(&db, "Carol");
        assert!(keep(&db, &here, carol, 1).is_err());
        keep(&db, &scoped(""), carol, sixteen).unwrap();
        // 512 MiB for the activity, both scopes together.
        for index in 0..30 {
            let uploader = person(&db, &format!("p{index}"));
            let _ = keep(&db, &scoped(""), uploader, sixteen);
        }
        let total: i64 = db
            .query_row(
                "SELECT SUM(SizeBytes) FROM ActivityStoredFiles",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(total, limits::ACTIVITY_FILE_BYTES);
        // A channel deleted meanwhile takes no new file.
        let gone = Id::random();
        let refused = keep(&db, &scoped(&gone.to_db_text()), alice, 1).unwrap_err();
        assert_eq!(status(refused), StatusCode::NOT_FOUND);
    }

    #[test]
    fn every_way_a_file_goes_queues_its_object() {
        let db = database();
        let alice = person(&db, "Alice");
        let bob = person(&db, "Bob");
        let room = Id::random();
        let call = Id::random();
        db.execute("INSERT INTO Servers(Id, Name) VALUES('S', 'Home')", [])
            .unwrap();
        db.execute(
            "INSERT INTO Channels(Id, ServerId, Name) VALUES(?1, 'S', 'salon')",
            [room],
        )
        .unwrap();
        db.execute("INSERT INTO DirectConversations(Id) VALUES(?1)", [call])
            .unwrap();
        let instance = scoped("");
        let first = keep(&db, &instance, alice, 10).unwrap();
        keep(&db, &scoped(&room.to_db_text()), bob, 10).unwrap();
        keep(&db, &scoped(&call.to_db_text()), bob, 10).unwrap();
        let page = cockpit_page(&db, (SOURCE, "board"), None, 10).unwrap();
        let places: Vec<_> = page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                (
                    item["scope"].clone(),
                    item["channel"]["server"].clone(),
                    item["channel"]["direct"].clone(),
                )
            })
            .collect();
        assert!(places.contains(&(json!("instance"), Value::Null, Value::Null)));
        assert!(places.contains(&(json!("channel"), json!("Home"), json!(false))));
        assert!(places.contains(&(json!("channel"), Value::Null, json!(true))));

        // Cockpit deletes one; the channel and the call take theirs.
        let id = Id::parse(first.trim_start_matches("activity-files/")).unwrap();
        assert!(cockpit_delete(&db, (SOURCE, "board"), id).unwrap());
        assert!(!cockpit_delete(&db, (SOURCE, "board"), id).unwrap());
        assert_eq!(queued(&db), 1);
        db.execute("DELETE FROM Channels WHERE Id=?1", [room])
            .unwrap();
        db.execute("DELETE FROM DirectConversations WHERE Id=?1", [call])
            .unwrap();
        assert_eq!(queued(&db), 3);
        // An account that goes takes its files.
        keep(&db, &instance, bob, 10).unwrap();
        db.execute("DELETE FROM Users WHERE Id=?1", [bob]).unwrap();
        assert_eq!(queued(&db), 4);
        // A wipe, then an Uninstall.
        keep(&db, &instance, alice, 10).unwrap();
        super::super::shared_store::wipe(&db, SOURCE, "board").unwrap();
        assert_eq!(queued(&db), 5);
        keep(&db, &instance, alice, 10).unwrap();
        db.execute("DELETE FROM ActivityInstalls", []).unwrap();
        assert_eq!(queued(&db), 6);
        let left: i64 = db
            .query_row("SELECT COUNT(*) FROM ActivityStoredFiles", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(left, 0);
        // Nothing is kept for an activity that is no longer installed.
        assert_eq!(
            status(keep(&db, &instance, alice, 10).unwrap_err()),
            StatusCode::NOT_FOUND
        );
    }

    #[test]
    fn a_file_is_kept_only_while_its_upload_is_noted_and_its_note_goes_with_the_row() {
        let db = database();
        let alice = person(&db, "Alice");
        let store = scoped("");
        let file = || File {
            id: Id::random(),
            name: "a.png".into(),
            content_type: "image/png".into(),
            bytes: 1,
            author: alice,
            created_at: 1,
        };
        let notes = |db: &Connection| -> i64 {
            db.query_row("SELECT COUNT(*) FROM ActivityFileUploads", [], |row| {
                row.get(0)
            })
            .unwrap()
        };
        let kept = file();
        let key = object_key(kept.id);
        begin(&db, &key, Timestamp::now()).unwrap();
        assert_eq!(notes(&db), 1);
        finish(&db, &store, &kept, &key).unwrap();
        assert_eq!(notes(&db), 0);

        // The housekeeping took the note of a slow one: its object is queued
        // for deletion, and no row may name it.
        let late = file();
        let key = object_key(late.id);
        begin(&db, &key, Timestamp::now()).unwrap();
        db.execute("DELETE FROM ActivityFileUploads", []).unwrap();
        let refused = finish(&db, &store, &late, &key).unwrap_err();
        assert_eq!(status(refused), StatusCode::INTERNAL_SERVER_ERROR);
        let rows: i64 = db
            .query_row("SELECT COUNT(*) FROM ActivityStoredFiles", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(rows, 1);
    }

    #[test]
    fn a_page_of_files_ends_with_the_cursor_of_the_next() {
        let db = database();
        let alice = person(&db, "Alice");
        let store = scoped("");
        for _ in 0..5 {
            keep(&db, &store, alice, 1).unwrap();
        }
        let first = list(&db, &store, None, 3).unwrap();
        assert_eq!(first["items"].as_array().unwrap().len(), 3);
        let next = Id::parse(first["next"].as_str().unwrap()).unwrap();
        assert_eq!(first["items"][2]["id"], json!(next));
        let rest = list(&db, &store, Some(next), 3).unwrap();
        assert_eq!(rest["items"].as_array().unwrap().len(), 2);
        assert_eq!(rest["next"], Value::Null);
    }

    #[test]
    fn an_accounts_own_files_count_to_it_alone_stay_out_of_cockpits_list_and_go_with_it() {
        let db = database();
        let alice = person(&db, "Alice");
        let bob = person(&db, "Bob");
        let sixteen = limits::FILE_BYTES;
        // Files of her own: no channel holds them, and her 64 MiB does.
        for _ in 0..4 {
            keep(&db, &own(alice), alice, sixteen).unwrap();
        }
        let full = keep(&db, &own(alice), alice, 1).unwrap_err();
        assert_eq!(status(full), StatusCode::INSUFFICIENT_STORAGE);
        keep(&db, &own(bob), bob, sixteen).unwrap();
        keep(&db, &scoped(""), bob, 1).unwrap();
        let theirs = |who: Id| {
            list(&db, &own(who), None, 100).unwrap()["items"]
                .as_array()
                .unwrap()
                .len()
        };
        assert_eq!((theirs(alice), theirs(bob)), (4, 1));
        // Cockpit counts them, and lists only the instance's file.
        let page = cockpit_page(&db, (SOURCE, "board"), None, 100).unwrap();
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        assert_eq!(page["items"][0]["scope"], "instance");
        let used = super::super::shared_store::usage(&db, SOURCE, "board").unwrap();
        assert_eq!(used["mine"]["files"], 5);
        assert_eq!(used["mine"]["accounts"], 2);
        assert_eq!(used["channel"]["channels"], 0);
        let hers = list(&db, &own(alice), None, 1).unwrap()["items"][0]["id"]
            .as_str()
            .and_then(Id::parse)
            .unwrap();
        assert!(!cockpit_delete(&db, (SOURCE, "board"), hers).unwrap());
        // The account goes, and its files with it, their objects queued.
        let before = queued(&db);
        db.execute("DELETE FROM Users WHERE Id=?1", [alice])
            .unwrap();
        assert_eq!(theirs(alice), 0);
        assert_eq!(queued(&db), before + 4);
    }
}
