//! Owner-approved, immutable activity releases and their voice-bound sessions.
mod artwork;
mod authority;
mod frame;
pub(crate) mod from_file;
mod live;
pub(crate) mod hub;
mod progress;
mod releases;
mod shared_files;
pub(crate) use shared_files::FILE_OBJECTS;
mod shared_store;
pub(crate) mod updates;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use tokio::sync::Semaphore;

use crate::http::{ApiError, ApiResult, Endpoints, Json, Path, Problem};
use crate::panel::bind_then_gate;
use crate::permissions::membership::InstanceOwner;
use crate::state::AppState;
use crate::values::{Id, Timestamp};
pub(crate) use live::Sessions;
use updates::newer;

static DOWNLOADS: Semaphore = Semaphore::const_new(2);
fn invalid(message: impl Into<String>) -> ApiError {
    Problem::invalid_field("activity", message.into())
}
fn activity_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn hostname(s: &str) -> bool {
    s.len() <= 253
        && s.contains('.')
        && s.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

#[derive(Clone, Deserialize, Serialize)]
struct Connect {
    host: String,
    why: String,
}
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
enum LaunchMode {
    Voice,
    Personal,
}
fn default_launch_modes() -> Vec<LaunchMode> {
    vec![LaunchMode::Voice]
}
/// What a manifest may ask for; `sdk/dev/files.js` accepts the same. The last
/// three change the frame itself (`frame.rs`) once the owner installs the
/// release; `storage.shared` opens shared storage (`shared_store.rs`), and
/// with `input.keyboardLock` the client locks the keyboard while the activity
/// has the screen, which no frame may do itself.
const PERMISSIONS: [&str; 8] = [
    "media.microphoneLevel",
    "media.cameraTile",
    "media.gifs",
    "storage.shared",
    "input.keyboardLock",
    "input.pointerLock",
    "clipboard.write",
    "display.wakeLock",
];
/// What a manifest may say an activity is, which the picker sorts by;
/// `sdk/dev/files.js` accepts the same, and the clients name them.
const CATEGORIES: [&str; 6] = ["games", "party", "drawing", "media", "quiz", "tools"];

/// Who made an activity, as its manifest names them.
#[derive(Clone, Deserialize, Serialize)]
struct Author {
    name: String,
    #[serde(default)]
    url: Option<String>,
}

/// An author's page: `https://`, a host as `connects` names one, and nothing
/// but printable ASCII after it. `sdk/dev/files.js` accepts the same.
pub(crate) fn author_url(url: &str) -> bool {
    url.len() <= 2048
        && url.strip_prefix("https://").is_some_and(|rest| {
            let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            hostname(&rest[..end]) && rest.bytes().all(|b| (0x21..=0x7e).contains(&b))
        })
}

#[derive(Clone, Deserialize, Serialize)]
struct Manifest {
    #[serde(default = "default_launch_modes", rename = "launchModes")]
    launch_modes: Vec<LaunchMode>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    cover: Option<String>,
    protocol: u16,
    id: String,
    name: String,
    description: String,
    version: String,
    #[serde(default)]
    permissions: Vec<String>,
    #[serde(default)]
    connects: Vec<Connect>,
    #[serde(default)]
    devices: Option<Vec<String>>,
    #[serde(default)]
    seats: Option<u16>,
    #[serde(default)]
    authority: Option<String>,
    #[serde(default)]
    author: Option<Author>,
    #[serde(default)]
    categories: Option<Vec<String>>,
    /// How many it takes; `seats` is how many it holds.
    #[serde(default, rename = "minPlayers")]
    min_players: Option<u16>,
}
impl Manifest {
    fn check(&self) -> ApiResult<()> {
        if self.launch_modes.is_empty()
            || self.launch_modes.len() != self.launch_modes.iter().collect::<HashSet<_>>().len()
        {
            return Err(invalid(
                "launchModes must list voice or personal at least once, without duplicates.",
            ));
        }
        if self.protocol != 1 {
            return Err(invalid(format!(
                "Protocol {} is unsupported. This instance supports protocol 1.",
                self.protocol
            )));
        }
        if let Some(name) = self
            .permissions
            .iter()
            .find(|p| !PERMISSIONS.contains(&p.as_str()))
        {
            return Err(invalid(format!("Unsupported permission: {name}")));
        }
        if !activity_id(&self.id)
            || self.name.trim().is_empty()
            || self.description.trim().is_empty()
            || self.name.len() > 240
            || self.description.len() > 4000
            || self.connects.len() > 64
            || self
                .connects
                .iter()
                .any(|c| !hostname(&c.host) || c.why.trim().is_empty() || c.why.len() > 1024)
            || self
                .authority
                .as_deref()
                .is_some_and(|a| !matches!(a, "shared" | "host"))
            || self.seats.is_some_and(|s| !(1..=128).contains(&s))
            || self.devices.as_ref().is_some_and(|d| {
                d.is_empty()
                    || d.iter()
                        .any(|s| !matches!(s.as_str(), "desktop" | "tablet" | "phone"))
            })
            || self.permissions.iter().collect::<HashSet<_>>().len() != self.permissions.len()
            || semver::Version::parse(&self.version).is_err()
        {
            return Err(invalid(
                "Invalid version, permissions, devices, authority, seats or external hosts in stellarr.json.",
            ));
        }
        if self.categories.as_ref().is_some_and(|categories| {
            !(1..=3).contains(&categories.len())
                || categories.iter().any(|c| !CATEGORIES.contains(&c.as_str()))
                || categories.iter().collect::<HashSet<_>>().len() != categories.len()
        }) {
            return Err(invalid(
                "categories must list 1 to 3 of games, party, drawing, media, quiz and tools, without duplicates.",
            ));
        }
        if self
            .min_players
            .is_some_and(|min| !(1..=128).contains(&min) || self.seats.is_some_and(|seats| min > seats))
        {
            return Err(invalid("minPlayers must be 1 to 128, and no more than seats."));
        }
        if self.author.as_ref().is_some_and(|author| {
            author.name.trim().is_empty()
                || author.name.len() > 64
                || author.url.as_deref().is_some_and(|url| !author_url(url))
        }) {
            return Err(invalid(
                "author needs a name of up to 64 bytes and, if it has one, an https url.",
            ));
        }
        Ok(())
    }
    fn supports(&self, device: &str) -> bool {
        matches!(device, "desktop" | "tablet" | "phone")
            && self
                .devices
                .as_ref()
                .is_none_or(|ds| ds.iter().any(|d| d == device))
    }
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Installed {
    install: Id,
    /// The address of its repository, or [`from_file::SOURCE`].
    source: String,
    enabled: bool,
    digest: String,
    /// The commit and the page of its release; none for a package from a file.
    revision: Option<String>,
    release: Option<String>,
    bytes: i64,
    manifest: Manifest,
    /// When the activity was first installed, and when its current version
    /// was; none for what was installed before either was kept.
    installed_at: Option<Timestamp>,
    updated_at: Option<Timestamp>,
    /// What the last look for a newer release than the current version found.
    check: Option<updates::Check>,
    /// Whether players' devices may keep its files between sessions
    /// (`session.assets`), which the owner switches in Cockpit.
    keep_files: bool,
}
impl Installed {
    /// Whether it came from a file the owner sent, and so has no repository.
    fn is_from_file(&self) -> bool {
        self.source == from_file::SOURCE
    }
}

const LIBRARY: &str = "SELECT i.Id,i.Source,i.Enabled,v.Digest,NULLIF(v.Revision,''),NULLIF(v.Release,''),v.Bytes,v.Manifest,
    i.InstalledAt,v.InstalledAt,c.CheckedAt,c.Version,c.Release,c.Error,i.KeepFiles
    FROM ActivityInstalls i JOIN ActivityVersions v ON v.Install=i.Id AND v.Digest=i.Digest
    LEFT JOIN ActivityUpdateChecks c ON c.Install=i.Id AND c.Digest=i.Digest";
fn installed(row: &rusqlite::Row<'_>) -> rusqlite::Result<Installed> {
    let text: String = row.get(7)?;
    let manifest = serde_json::from_str(&text).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(7, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(Installed {
        install: row.get(0)?,
        source: row.get(1)?,
        enabled: row.get(2)?,
        digest: row.get(3)?,
        revision: row.get(4)?,
        release: row.get(5)?,
        bytes: row.get(6)?,
        manifest,
        installed_at: row.get(8)?,
        updated_at: row.get(9)?,
        check: row
            .get::<_, Option<Timestamp>>(10)?
            .map(|checked_at| -> rusqlite::Result<_> {
                Ok(updates::Check {
                    checked_at,
                    version: row.get(11)?,
                    release: row.get(12)?,
                    error: row.get(13)?,
                })
            })
            .transpose()?,
        keep_files: row.get(14)?,
    })
}
async fn library(state: &AppState) -> ApiResult<Vec<Installed>> {
    state
        .database()
        .read(|db| -> ApiResult<_> {
            Ok(db
                .prepare(&format!("{LIBRARY} ORDER BY i.Source,i.Activity"))?
                .query_map([], installed)?
                .collect::<Result<Vec<_>, _>>()?)
        })
        .await
}
async fn list(State(state): State<AppState>, _: InstanceOwner) -> ApiResult<Json<Value>> {
    let entries = library(&state)
        .await?
        .into_iter()
        .map(|entry| {
            let artwork = artwork::urls(
                &entry,
                &format!("/api/cockpit/activities/{}/art", entry.install),
            );
            let mut value = json!(entry);
            value["artwork"] = artwork;
            value
        })
        .collect::<Vec<_>>();
    Ok(Json(json!({
        "activities": entries,
        "packageLimitBytes": state.settings().activity_package_limit,
        "hosting": state.settings().activity_domain.is_none() || live::config(&state).is_ok(),
        "checkHours": updates::INTERVAL.as_secs() / 3600,
    })))
}

#[derive(Deserialize)]
struct Lookup {
    url: String,
}
#[derive(Deserialize)]
struct Review {
    url: String,
    id: String,
    #[serde(default)]
    digest: Option<String>,
    #[serde(default)]
    revision: Option<String>,
    #[serde(default)]
    update: Option<Id>,
}

async fn discover(State(state): State<AppState>, request: Request) -> ApiResult<Json<Value>> {
    let input = bind_then_gate::<Lookup>(&state, request, false)
        .await?
        .body
        .ok_or_else(ApiError::bad_request)?;
    let _slot = DOWNLOADS
        .try_acquire()
        .map_err(|_| invalid("The installer is busy. Try again shortly."))?;
    let limit = state.settings().activity_package_limit;
    Ok(Json(json!(
        releases::discover(&input.url, None, limit).await?
    )))
}
async fn review(State(state): State<AppState>, request: Request) -> ApiResult<Json<Value>> {
    resolve(
        &state,
        bind_then_gate::<Review>(&state, request, false).await?.body,
        false,
    )
    .await
}
async fn install(State(state): State<AppState>, request: Request) -> ApiResult<Json<Value>> {
    resolve(
        &state,
        bind_then_gate::<Review>(&state, request, true).await?.body,
        true,
    )
    .await
}
async fn resolve(state: &AppState, input: Option<Review>, save: bool) -> ApiResult<Json<Value>> {
    let input = input.ok_or_else(ApiError::bad_request)?;
    let _slot = DOWNLOADS
        .try_acquire()
        .map_err(|_| invalid("The installer is busy. Try again shortly."))?;
    let limit = state.settings().activity_package_limit;
    let selection = releases::discover(&input.url, Some(&input.id), limit).await?;
    let choice = selection.entries.first().ok_or_else(ApiError::not_found)?;
    let entry = &choice.entry;
    if let Some(expected) = input.update {
        let old = library(state)
            .await?
            .into_iter()
            .find(|v| {
                v.install == expected && v.source == selection.source && v.manifest.id == entry.id
            })
            .ok_or_else(|| invalid("This installation changed. Reload the library."))?;
        if !newer(&old.manifest.version, &entry.version)? {
            return Ok(Json(json!({"current":true})));
        }
    }
    let revision = releases::revision(&selection, choice).await?;
    if save
        && (input.digest.as_deref() != Some(entry.sha256.as_str())
            || input.revision.as_deref() != Some(revision.as_str()))
    {
        return Err(invalid(
            "The release changed. Review the new version before installation.",
        ));
    }
    let package = releases::package(choice, limit).await?;
    let arriving = Arriving {
        source: selection.source,
        release: Some(choice.release.clone()),
        revision: Some(revision),
        digest: entry.sha256.clone(),
        bytes: entry.bytes,
        package,
    };
    let shown = arriving.shown()?;
    if save {
        arriving.save(state, input.update).await?;
    }
    Ok(Json(shown))
}

/// One version of an activity, read and checked, on its way into the library.
struct Arriving {
    source: String,
    /// The page of the release and its commit; none for a package from a file.
    release: Option<String>,
    revision: Option<String>,
    digest: String,
    bytes: u64,
    package: releases::Package,
}
impl Arriving {
    /// What the owner reviews before installing it.
    fn shown(&self) -> ApiResult<Value> {
        let Self { source, release, revision, digest, bytes, package } = self;
        let artwork = artwork::preview(&package.manifest, &package.files)?;
        Ok(
            json!({"source":source,"release":release,"revision":revision,"digest":digest,"bytes":bytes,
            "manifest":package.manifest,"artwork":artwork}),
        )
    }

    /// Makes it the current version: of a new installation, or of the one its
    /// source and id already have, which `update` must name if it names any.
    async fn save(self, state: &AppState, update: Option<Id>) -> ApiResult<()> {
        let Self { source, release, revision, digest, bytes, package } = self;
        let releases::Package { manifest, files } = package;
        let now = Timestamp::now();
        let _gate = state.activities().changes.write().await;
        state.database().write(move |tx| -> ApiResult<()> {
            let existing=tx.query_row(&format!("{LIBRARY} WHERE i.Source=?1 AND i.Activity=?2"),
                params![source,manifest.id],installed).optional()?;
            if update.is_some() && update != existing.as_ref().map(|v|v.install) {return Err(ApiError::conflict());}
            let id=if let Some(old)=existing {
                if !newer(&old.manifest.version,&manifest.version)? {return Err(invalid("An update must have higher SemVer precedence than the installed version."));}
                tx.execute("UPDATE ActivityInstalls SET Digest=?1 WHERE Id=?2",params![digest,old.install])?;
                updates::carry_over(tx,old.install,&old.digest,&digest,&manifest.version)?;
                old.install
            } else {
                let id=Id::random();
                // A copy on a device outlives a membership, so the files of an
                // activity that is not public stay on none until the owner says so.
                let keep_files=source!=from_file::SOURCE;
                tx.execute("INSERT INTO ActivityInstalls(Id,Source,Activity,Digest,Enabled,InstalledAt,KeepFiles) VALUES(?1,?2,?3,?4,1,?5,?6)",params![id,source,manifest.id,digest,now,keep_files])?;
                id
            };
            tx.execute("INSERT INTO ActivityVersions(Install,Digest,Revision,Release,Manifest,Bytes,InstalledAt) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![id,digest,revision.unwrap_or_default(),release.unwrap_or_default(),serde_json::to_string(&manifest).map_err(ApiError::internal)?,bytes as i64,now])?;
            let mut put=tx.prepare_cached("INSERT INTO ActivityFiles(Install,Digest,Path,Content) VALUES(?1,?2,?3,?4)")?;
            for(path,content)in files{put.execute(params![id,digest,path,content])?;}
            Ok(())
        }).await
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Change {
    Enable,
    Disable,
    Uninstall,
    /// Whether players' devices keep its files between sessions.
    KeepFiles,
    DropFiles,
}
#[derive(Deserialize)]
struct Set {
    action: Change,
}
async fn manage(
    State(state): State<AppState>,
    Path(id): Path<Id>,
    request: Request,
) -> ApiResult<Json<Value>> {
    let input = bind_then_gate::<Set>(&state, request, true)
        .await?
        .body
        .ok_or_else(ApiError::bad_request)?;
    let end = matches!(input.action, Change::Disable | Change::Uninstall);
    let _gate = state.activities().changes.write().await;
    state
        .database()
        .write(move |tx| -> ApiResult<()> {
            let count = match input.action {
                Change::Uninstall => {
                    tx.execute("DELETE FROM ActivityInstalls WHERE Id=?1", [id])?
                }
                Change::Enable | Change::Disable => tx.execute(
                    "UPDATE ActivityInstalls SET Enabled=?1 WHERE Id=?2",
                    params![!end, id],
                )?,
                Change::KeepFiles | Change::DropFiles => tx.execute(
                    "UPDATE ActivityInstalls SET KeepFiles=?1 WHERE Id=?2",
                    params![matches!(input.action, Change::KeepFiles), id],
                )?,
            };
            if count == 0 {
                return Err(ApiError::not_found());
            }
            Ok(())
        })
        .await?;
    if end {
        state.activities().remove(&state, id).await;
    }
    Ok(Json(json!({"ok":true})))
}
/// The source and activity id an installation's shared storage is kept under.
fn stored_as(db: &rusqlite::Connection, id: Id) -> ApiResult<(String, String)> {
    db.query_row(
        "SELECT Source, Activity FROM ActivityInstalls WHERE Id=?1",
        [id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()?
    .ok_or_else(ApiError::not_found)
}
/// What an installation keeps in shared storage, for each scope. Uninstall
/// deletes all of it, which Cockpit says before it asks.
async fn storage(
    State(state): State<AppState>,
    _: InstanceOwner,
    Path(id): Path<Id>,
) -> ApiResult<Json<Value>> {
    let usage = state
        .database()
        .read(move |db| -> ApiResult<Value> {
            let (source, activity) = stored_as(db, id)?;
            Ok(shared_store::usage(db, &source, &activity)?)
        })
        .await?;
    Ok(Json(usage))
}
/// Deletes everything an installation keeps in shared storage, in both
/// scopes, and answers with what is left: nothing.
async fn wipe_storage(
    State(state): State<AppState>,
    Path(id): Path<Id>,
    request: Request,
) -> ApiResult<Json<Value>> {
    bind_then_gate::<Value>(&state, request, true).await?;
    let _gate = state.activities().changes.write().await;
    let usage = state
        .database()
        .write(move |tx| -> ApiResult<Value> {
            let (source, activity) = stored_as(tx, id)?;
            shared_store::wipe(tx, &source, &activity)?;
            Ok(shared_store::usage(tx, &source, &activity)?)
        })
        .await?;
    Ok(Json(usage))
}
#[derive(Deserialize)]
struct FilePage {
    after: Option<Id>,
    limit: Option<i64>,
}
/// A page of the files an installation keeps in shared storage, with the
/// scope, channel and server of each.
async fn stored_files(
    State(state): State<AppState>,
    _: InstanceOwner,
    Path(id): Path<Id>,
    crate::http::Query(page): crate::http::Query<FilePage>,
) -> ApiResult<Json<Value>> {
    let limit = page.limit.unwrap_or(50);
    if !(1..=100).contains(&limit) {
        return Err(ApiError::bad_request());
    }
    let files = state
        .database()
        .read(move |db| -> ApiResult<Value> {
            let (source, activity) = stored_as(db, id)?;
            Ok(shared_files::cockpit_page(
                db,
                (&source, &activity),
                page.after,
                limit,
            )?)
        })
        .await?;
    Ok(Json(files))
}
/// Deletes one file an installation keeps, and answers with what it keeps now.
async fn delete_stored_file(
    State(state): State<AppState>,
    Path((id, file)): Path<(Id, Id)>,
    request: Request,
) -> ApiResult<Json<Value>> {
    bind_then_gate::<Value>(&state, request, true).await?;
    let _gate = state.activities().changes.write().await;
    let usage = state
        .database()
        .write(move |tx| -> ApiResult<Value> {
            let (source, activity) = stored_as(tx, id)?;
            if !shared_files::cockpit_delete(tx, (&source, &activity), file)? {
                return Err(ApiError::not_found());
            }
            Ok(shared_store::usage(tx, &source, &activity)?)
        })
        .await?;
    Ok(Json(usage))
}
/// Looks for a newer release of one installation now, as the worker in
/// `updates` does by itself, and answers with what it found. GitHub's request
/// limit is a 429, so that Cockpit stops asking about the others.
async fn check(
    State(state): State<AppState>,
    Path(id): Path<Id>,
    request: Request,
) -> ApiResult<Json<Value>> {
    bind_then_gate::<Value>(&state, request, false).await?;
    let entry = library(&state)
        .await?
        .into_iter()
        .find(|entry| entry.install == id)
        .ok_or_else(ApiError::not_found)?;
    if entry.is_from_file() {
        return Err(invalid(
            "This activity came from a file, so there is no repository to look at. A newer package updates it.",
        ));
    }
    let _slot = DOWNLOADS
        .try_acquire()
        .map_err(|_| invalid("The installer is busy. Try again shortly."))?;
    let looked = updates::check(&state, &entry).await?;
    if looked.limited {
        let reason = looked.check.error.unwrap_or_default();
        return Err(Problem::new(StatusCode::TOO_MANY_REQUESTS)
            .detail(reason)
            .into());
    }
    Ok(Json(json!(looked.check)))
}
pub fn routes() -> Endpoints {
    Endpoints::new()
        .get(
            "/api/cockpit/activities/{id}/art/{digest}/{kind}",
            artwork::owner,
        )
        .authorized()
        .get(
            "/api/activities/{channel}/art/{id}/{digest}/{kind}",
            artwork::participant,
        )
        .authorized()
        .get("/api/cockpit/activities", list)
        .authorized()
        .post("/api/cockpit/activities/discover", discover)
        .json_body()
        .authorized()
        .post("/api/cockpit/activities/review", review)
        .json_body()
        .authorized()
        .post("/api/cockpit/activities/install", install)
        .json_body()
        .authorized()
        .post("/api/cockpit/activities/uploads", from_file::begin)
        .json_body()
        .authorized()
        .put(
            "/api/cockpit/activities/uploads/{upload}/{offset}",
            from_file::part,
        )
        .authorized()
        .delete("/api/cockpit/activities/uploads/{upload}", from_file::cancel)
        .authorized()
        .post(
            "/api/cockpit/activities/uploads/{upload}/review",
            from_file::review,
        )
        .json_body()
        .authorized()
        .post(
            "/api/cockpit/activities/uploads/{upload}/install",
            from_file::install,
        )
        .json_body()
        .authorized()
        .post("/api/cockpit/activities/{id}/manage", manage)
        .json_body()
        .authorized()
        .post("/api/cockpit/activities/{id}/check", check)
        .json_body()
        .authorized()
        .get("/api/cockpit/activities/{id}/storage", storage)
        .authorized()
        .post("/api/cockpit/activities/{id}/storage/wipe", wipe_storage)
        .json_body()
        .authorized()
        .get("/api/cockpit/activities/{id}/storage/files", stored_files)
        .authorized()
        .post(
            "/api/cockpit/activities/{id}/storage/files/{file}/delete",
            delete_stored_file,
        )
        .json_body()
        .authorized()
        .post(
            "/api/activities/{channel}/storage/files",
            shared_files::upload,
        )
        .authorized()
        .rate_limit(crate::http::RateLimitPolicy::ActivityUploads)
        .post(
            "/api/activities/{channel}/storage/file",
            shared_files::download,
        )
        .json_body()
        .authorized()
        .post("/api/activities/{channel}/list", live::available)
        .json_body()
        .authorized()
        .post("/api/activities/{channel}/launch", live::launch)
        .json_body()
        .authorized()
        .post("/api/activities/{channel}/leave", live::leave)
        .json_body()
        .authorized()
        .post("/api/activities/{channel}/end", live::end)
        .json_body()
        .authorized()
        .get("/api/activities/live", live::running)
        .authorized()
        .get("/api/activities/{channel}/files/{id}", live::files)
        .authorized()
        .post("/api/activities/{channel}/room", live::room)
        .json_body_up_to(384 * 1024)
        .authorized()
        .json_body_up_to(128 * 1024)
        .authorized()
        .get("/_activity/{asset_key}/{*path}", live::sandbox_asset)
        .get("/_stellarr/sdk/{name}", live::sandbox_sdk)
        .get("/_activity-files", live::asset_root)
        .get("/_activity-files/{*path}", live::asset)
}

#[cfg(test)]
mod manifest_tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../../../../sdk/test/fixtures/manifest-parity.json");

    #[test]
    fn production_manifest_matches_sdk_cases() {
        let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
        let base = fixture["base"].as_object().unwrap();
        for case in fixture["cases"].as_array().unwrap() {
            let mut fields = base.clone();
            fields.extend(case["fields"].as_object().unwrap().clone());
            let accepted = serde_json::from_value::<Manifest>(Value::Object(fields))
                .is_ok_and(|manifest| manifest.check().is_ok());
            assert_eq!(accepted, case["valid"].as_bool().unwrap(), "{}", case["label"]);
        }
    }

    #[test]
    fn production_raw_manifest_matches_sdk_duplicate_field_cases() {
        let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
        let base = fixture["base"].to_string();
        let prefix = base.strip_suffix('}').unwrap();
        for case in fixture["rawCases"].as_array().unwrap() {
            let members = case["members"].as_str().unwrap();
            let raw = format!("{prefix},{members}}}");
            let accepted = serde_json::from_str::<Manifest>(&raw)
                .is_ok_and(|manifest| manifest.check().is_ok());
            assert_eq!(accepted, case["valid"].as_bool().unwrap(), "{}", case["label"]);
        }
    }

    #[test]
    fn unsigned_manifest_fields_reject_decimal_and_exponential_tokens() {
        let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
        let base = fixture["base"].to_string();
        for protocol in ["1.0", "1e0", "1.00000000000000001"] {
            let manifest = base.replacen("\"protocol\":1", &format!("\"protocol\":{protocol}"), 1);
            assert!(serde_json::from_str::<Manifest>(&manifest).is_err(), "{protocol}");
        }
        for seats in ["2.0", "2e0", "2.00000000000000001"] {
            let manifest = base.replacen("\"protocol\":1", &format!("\"protocol\":1,\"seats\":{seats}"), 1);
            assert!(serde_json::from_str::<Manifest>(&manifest).is_err(), "{seats}");
            let manifest = base.replacen("\"protocol\":1", &format!("\"protocol\":1,\"minPlayers\":{seats}"), 1);
            assert!(serde_json::from_str::<Manifest>(&manifest).is_err(), "minPlayers {seats}");
        }
    }
}
