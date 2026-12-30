//! Installing an activity from a package the owner sends: for one whose
//! repository is private, or that has none.
//!
//! The package is the ZIP `stellarr pack` writes. It arrives in parts, each a
//! request of its own, because a package may be large and neither this
//! server (`MAX_REQUEST_BODY_BYTES`), nginx nor a proxy in front of them lets
//! that through in one body. The parts are written into one file of the
//! staging folder, which is read for the owner's review and again for the
//! installation; the digest the owner reviewed must still be its digest then.
//!
//! What is being sent is known only in memory: a restart forgets it, as it
//! clears the staging folder. An account sends one package at a time, and
//! starting another forgets the one before, so what waits on disk is at most
//! one package for each owner, for [`IDLE`].
//!
//! Everything installed this way has one source, [`SOURCE`], so a package with
//! the id of an activity from GitHub is an installation of its own, with
//! shared data of its own. There is no repository to look at for updates: a
//! newer package from a file updates it.

use std::collections::HashMap;
use std::io::SeekFrom;
use std::path::{Path as FilePath, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{Request, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::fs::{File, OpenOptions};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

use super::{Arriving, DOWNLOADS, Installed, invalid, library, newer, releases};
use crate::auth::Caller;
use crate::background::Worker;
use crate::http::{ApiError, ApiResult, Json, Path};
use crate::object_store::staging_dir;
use crate::panel::bind_then_gate;
use crate::permissions::membership::InstanceOwner;
use crate::state::AppState;
use crate::values::Id;

/// The source of what was installed from a file, where others have the
/// address of their repository.
pub(super) const SOURCE: &str = "file";

/// The most one part may be. A part is held in memory while it is written,
/// and this is well below what the proxies in front of an instance let through.
const PART: usize = 8 * 1024 * 1024;
/// How long a package waits for its next part, its review or its installation.
const IDLE: Duration = Duration::from_secs(30 * 60);
const BETWEEN_SWEEPS: Duration = Duration::from_secs(5 * 60);

/// A package on its way in. Its file goes when the last holder lets go of it.
struct Sending {
    id: Id,
    /// Its whole length, as the owner's client declared it.
    bytes: u64,
    path: PathBuf,
    /// How much of it is here, from its first byte on. Whoever holds this
    /// writes to the file or reads it.
    received: tokio::sync::Mutex<u64>,
    touched: Mutex<Instant>,
}

impl Sending {
    async fn start(staging: &FilePath, bytes: u64) -> std::io::Result<Sending> {
        let id = Id::random();
        let path = staging.join(format!("{id}.activity"));
        File::create(&path).await?;
        Ok(Sending {
            id,
            bytes,
            path,
            received: tokio::sync::Mutex::new(0),
            touched: Mutex::new(Instant::now()),
        })
    }

    async fn write(&self, offset: u64, part: &[u8]) -> std::io::Result<()> {
        let mut file = OpenOptions::new().write(true).open(&self.path).await?;
        file.seek(SeekFrom::Start(offset)).await?;
        file.write_all(part).await?;
        file.flush().await
    }

    fn touch(&self, now: Instant) {
        *self.touched.lock().unwrap_or_else(PoisonError::into_inner) = now;
    }

    fn idle(&self, now: Instant) -> bool {
        let touched = *self.touched.lock().unwrap_or_else(PoisonError::into_inner);
        now.saturating_duration_since(touched) > IDLE
    }
}

impl Drop for Sending {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The packages being sent, one for each account.
#[derive(Default)]
pub(super) struct Packages(Mutex<HashMap<Id, Arc<Sending>>>);

impl Packages {
    fn all(&self) -> std::sync::MutexGuard<'_, HashMap<Id, Arc<Sending>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn keep(&self, account: Id, sending: Sending) -> Arc<Sending> {
        let sending = Arc::new(sending);
        self.all().insert(account, sending.clone());
        sending
    }

    /// The package `account` is sending under `id`, which counts as a use of it.
    fn find(&self, account: Id, id: Id, now: Instant) -> Option<Arc<Sending>> {
        let mut all = self.all();
        all.retain(|_, sending| !sending.idle(now));
        let sending = all.get(&account).filter(|sending| sending.id == id)?;
        sending.touch(now);
        Some(sending.clone())
    }

    fn forget(&self, account: Id, id: Id) -> bool {
        let mut all = self.all();
        let held = all.get(&account).is_some_and(|sending| sending.id == id);
        if held {
            all.remove(&account);
        }
        held
    }

    fn sweep(&self, now: Instant) {
        self.all().retain(|_, sending| !sending.idle(now));
    }
}

fn find(state: &AppState, caller: Caller, id: Id) -> ApiResult<Arc<Sending>> {
    state
        .activities()
        .packages
        .find(caller.user, id, Instant::now())
        .ok_or_else(ApiError::not_found)
}

fn unwritten(error: std::io::Error) -> ApiError {
    if error.kind() == std::io::ErrorKind::StorageFull {
        return invalid("The server's disk has no room for this package.");
    }
    ApiError::internal(error)
}

#[derive(Deserialize)]
pub(super) struct Announced {
    bytes: u64,
}

/// Starts sending a package of `bytes`; answers with its id and the most one
/// part may be.
pub(super) async fn begin(
    State(state): State<AppState>,
    request: Request,
) -> ApiResult<Json<Value>> {
    let bound = bind_then_gate::<Announced>(&state, request, false).await?;
    let bytes = bound.body.ok_or_else(ApiError::bad_request)?.bytes;
    if bytes == 0 {
        return Err(invalid("The file is empty."));
    }
    if bytes > state.settings().activity_package_limit {
        return Err(ApiError::status(StatusCode::PAYLOAD_TOO_LARGE));
    }
    let sending = Sending::start(&staging_dir(state.settings()), bytes)
        .await
        .map_err(unwritten)?;
    let sending = state
        .activities()
        .packages
        .keep(bound.caller.user, sending);
    Ok(Json(json!({"upload": sending.id, "partBytes": PART})))
}

/// Takes the part that starts at `offset`; answers with how much is here. A
/// part whose answer was lost may be sent again; one that would leave a gap is
/// a conflict, as is one sent while another is being written.
pub(super) async fn part(
    State(state): State<AppState>,
    _: InstanceOwner,
    caller: Caller,
    Path((id, offset)): Path<(Id, u64)>,
    request: Request,
) -> ApiResult<Json<Value>> {
    let sending = find(&state, caller, id)?;
    let mut received = sending
        .received
        .try_lock()
        .map_err(|_| ApiError::conflict())?;
    if offset > *received || offset >= sending.bytes {
        return Err(ApiError::conflict());
    }
    let room = usize::try_from(sending.bytes - offset).map_or(PART, |left| left.min(PART));
    let (head, body) = request.into_parts();
    let bytes = crate::http::read_all(&head.headers, body, room).await?;
    if bytes.is_empty() {
        return Err(ApiError::bad_request());
    }
    sending.write(offset, &bytes).await.map_err(unwritten)?;
    *received = (*received).max(offset + bytes.len() as u64);
    sending.touch(Instant::now());
    Ok(Json(json!({"received": *received})))
}

/// Forgets a package that is not installed after all.
pub(super) async fn cancel(
    State(state): State<AppState>,
    _: InstanceOwner,
    caller: Caller,
    Path(id): Path<Id>,
) -> ApiResult<StatusCode> {
    if state.activities().packages.forget(caller.user, id) {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found())
    }
}

/// Reads a package that has arrived whole, and finds the installation it
/// updates, if it was installed from a file before. With `update`, that must
/// be the one named.
async fn read(
    state: &AppState,
    sending: Arc<Sending>,
    update: Option<Id>,
) -> ApiResult<(Arriving, Option<Installed>)> {
    let received = sending
        .received
        .try_lock()
        .map_err(|_| ApiError::conflict())?;
    if *received != sending.bytes {
        return Err(invalid("The package has not arrived whole. Send it again."));
    }
    let _slot = DOWNLOADS
        .try_acquire()
        .map_err(|_| invalid("The installer is busy. Try again shortly."))?;
    let path = sending.path.clone();
    let limit = state.settings().activity_package_limit;
    let (digest, package) =
        tokio::task::spawn_blocking(move || releases::unpack_file(&path, limit))
            .await
            .map_err(ApiError::internal)??;
    let entries = library(state).await?;
    if let Some(expected) = update {
        let expected = entries
            .iter()
            .find(|entry| entry.install == expected && entry.is_from_file())
            .ok_or_else(|| invalid("This installation changed. Reload the library."))?;
        if expected.manifest.id != package.manifest.id {
            return Err(invalid(format!(
                "This package is {} ({}), not a version of {} ({}).",
                package.manifest.name, package.manifest.id, expected.manifest.name, expected.manifest.id,
            )));
        }
    }
    let current = entries
        .into_iter()
        .find(|entry| entry.is_from_file() && entry.manifest.id == package.manifest.id);
    if let Some(current) = &current
        && !newer(&current.manifest.version, &package.manifest.version)?
    {
        return Err(invalid(format!(
            "Version {} is installed, and this package is {}. An update needs a higher version in stellarr.json.",
            current.manifest.version, package.manifest.version,
        )));
    }
    let arriving = Arriving {
        source: SOURCE.to_owned(),
        release: None,
        revision: None,
        digest,
        bytes: sending.bytes,
        package,
    };
    Ok((arriving, current))
}

#[derive(Deserialize)]
pub(super) struct Look {
    #[serde(default)]
    update: Option<Id>,
}

/// What the package is and asks for, and the installation it updates.
pub(super) async fn review(
    State(state): State<AppState>,
    Path(id): Path<Id>,
    request: Request,
) -> ApiResult<Json<Value>> {
    let bound = bind_then_gate::<Look>(&state, request, false).await?;
    let sending = find(&state, bound.caller, id)?;
    let update = bound.body.and_then(|look| look.update);
    let (arriving, current) = read(&state, sending, update).await?;
    let mut shown = arriving.shown()?;
    shown["update"] = json!(current.map(|entry| entry.install));
    Ok(Json(shown))
}

#[derive(Deserialize)]
pub(super) struct Reviewed {
    #[serde(default)]
    digest: Option<String>,
    /// The installation the review said this updates.
    #[serde(default)]
    update: Option<Id>,
}

/// Installs exactly the package that was reviewed, and forgets the file.
pub(super) async fn install(
    State(state): State<AppState>,
    Path(id): Path<Id>,
    request: Request,
) -> ApiResult<Json<Value>> {
    let bound = bind_then_gate::<Reviewed>(&state, request, true).await?;
    let input = bound.body.ok_or_else(ApiError::bad_request)?;
    let sending = find(&state, bound.caller, id)?;
    let (arriving, current) = read(&state, sending, input.update).await?;
    if input.digest.as_deref() != Some(arriving.digest.as_str())
        || current.map(|entry| entry.install) != input.update
    {
        return Err(invalid(
            "The package or the library changed. Review it again before installation.",
        ));
    }
    let shown = arriving.shown()?;
    arriving.save(&state, input.update).await?;
    state.activities().packages.forget(bound.caller.user, id);
    Ok(Json(shown))
}

pub fn workers() -> Vec<Worker> {
    vec![Worker::new("activity-packages", |state, stop| async move {
        while stop.sleep(BETWEEN_SWEEPS).await {
            state.activities().packages.sweep(Instant::now());
        }
    })]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[tokio::test]
    async fn a_package_is_its_senders_alone_and_goes_with_its_file() {
        let folder = TempDir::new();
        let packages = Packages::default();
        let (maya, leo) = (Id::random(), Id::random());
        let now = Instant::now();
        let first = packages.keep(maya, Sending::start(folder.path(), 5).await.unwrap());
        assert!(packages.find(maya, first.id, now).is_some());
        assert!(packages.find(leo, first.id, now).is_none());

        first.write(0, b"abc").await.unwrap();
        // A part may come again, and the next goes on from where it ended.
        first.write(1, b"bcde").await.unwrap();
        assert_eq!(std::fs::read(&first.path).unwrap(), b"abcde");

        // Another package from the same account takes the place of the first,
        // whose file stays only while somebody still reads it.
        let second = packages.keep(maya, Sending::start(folder.path(), 9).await.unwrap());
        assert!(packages.find(maya, first.id, now).is_none());
        let path = first.path.clone();
        assert!(path.exists());
        drop(first);
        assert!(!path.exists());

        assert!(!packages.forget(leo, second.id));
        assert!(packages.forget(maya, second.id));
        let path = second.path.clone();
        drop(second);
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn a_package_nobody_goes_on_with_is_forgotten() {
        let folder = TempDir::new();
        let packages = Packages::default();
        let maya = Id::random();
        let sending = packages.keep(maya, Sending::start(folder.path(), 5).await.unwrap());
        let (id, path) = (sending.id, sending.path.clone());
        drop(sending);
        let started = Instant::now();

        // Each use of it starts the wait again.
        let later = started + IDLE - Duration::from_secs(1);
        assert!(packages.find(maya, id, later).is_some());
        packages.sweep(later + IDLE);
        assert!(path.exists());
        packages.sweep(later + IDLE + Duration::from_secs(1));
        assert!(!path.exists());
        assert!(packages.find(maya, id, later).is_none());
    }
}
