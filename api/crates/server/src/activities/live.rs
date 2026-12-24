mod camera;

use super::shared_store::{Notice, Reach};
use super::{Installed, LaunchMode, authority::Authority, frame, hostname, invalid, library};
use crate::{
    auth::{Caller, session},
    database::DbError,
    encoding::hex_lower,
    events::{Audience, Event},
    http::{ApiError, ApiResult, Json, Path, Problem, Query},
    instance::users::User,
    permissions::{membership, visibility},
    state::AppState,
    values::{Id, Timestamp},
};
use aws_lc_rs::digest::{SHA256, digest};
use axum::{
    body::Body,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
};
use bytes::Bytes;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::{Mutex, RwLock},
    time::{Duration, Instant},
};

use camera::CameraGrant;
pub(super) use camera::hub_camera;

#[derive(Clone, Copy, Hash, PartialEq, Eq, Debug)]
pub(super) enum Scope {
    Voice(Id),
    Personal(Id),
}
impl Scope {
    pub(super) fn from_path(value: &str, user: Id) -> ApiResult<Self> {
        if value == "personal" {
            Ok(Self::Personal(user))
        } else {
            Id::parse(value)
                .map(Self::Voice)
                .ok_or_else(ApiError::not_found)
        }
    }
    pub(super) fn mode(self) -> LaunchMode {
        match self {
            Self::Voice(_) => LaunchMode::Voice,
            Self::Personal(_) => LaunchMode::Personal,
        }
    }
    fn segment(self) -> String {
        match self {
            Self::Voice(channel) => channel.to_string(),
            Self::Personal(_) => "personal".into(),
        }
    }
    fn place(self) -> Value {
        match self {
            Self::Voice(channel) => json!({"id":channel}),
            Self::Personal(_) => Value::Null,
        }
    }
}
const LEASE_LIFETIME: Duration = Duration::from_secs(60);

type Place = (Id, Scope);
type Rooms = HashMap<Place, Mutex<Live>>;
#[derive(Default)]
pub(crate) struct Sessions {
    pub(crate) changes: tokio::sync::RwLock<()>,
    /// The packages owners are sending from a file.
    pub(super) packages: super::from_file::Packages,
    rooms: RwLock<Rooms>,
}
struct RoomStream {
    connection: String,
    frame: String,
}
struct Lease {
    user: Id,
    /// When the person came in, counted per room: whoever has been inside
    /// longest takes over from a host who leaves.
    joined: u64,
    account_session: Id,
    account_version: i64,
    parent_origin: String,
    token: Id,
    ticket: Option<Id>,
    cookie: Id,
    touched: Instant,
    stream: Option<RoomStream>,
    camera: Option<CameraGrant>,
}
/// A single wildcard-TLS label identifies the ZIP and its installation. Keeping
/// the version in the origin lets absolute and relative URLs share the ZIP root.
fn asset_label(installed: &Installed) -> String {
    let identity = format!("{}/{}", installed.install, installed.digest);
    let hash = digest(&SHA256, identity.as_bytes());
    hex_lower(&hash.as_ref()[..24])
}

struct Live {
    asset_label: String,
    installed: Installed,
    authority: Authority,
    leases: HashMap<Id, Lease>,
    camera_room: Id,
    used: Instant,
    /// Who launched the activity, or took it over from whoever did. Only the
    /// host ends it for everybody or swaps it for another; in a personal room
    /// it is the account itself.
    host: Id,
    /// How many people have come in, which numbers the next one.
    arrivals: u64,
    swept: Instant,
}
impl Live {
    fn new(installed: Installed, host: Id) -> ApiResult<Live> {
        Ok(Live {
            authority: Authority::new(&installed.manifest)?,
            asset_label: asset_label(&installed),
            installed,
            leases: HashMap::new(),
            camera_room: Id::random(),
            used: Instant::now(),
            host,
            arrivals: 0,
            swept: Instant::now(),
        })
    }
    /// The people inside, in the order they came in.
    fn participants(&self) -> Vec<Id> {
        let mut inside: Vec<&Lease> = self.leases.values().collect();
        inside.sort_by_key(|lease| lease.joined);
        inside.iter().map(|lease| lease.user).collect()
    }
    /// Takes somebody out: their lease, their part in the authority and their
    /// media session. A host who leaves hands the activity to whoever has been inside
    /// longest, and it keeps running.
    fn depart(&mut self, user: Id) {
        self.leases.remove(&user);
        self.authority.revoke(user);
        if self.host == user
            && let Some(next) = self
                .leases
                .values()
                .min_by_key(|lease| lease.joined)
                .map(|lease| lease.user)
        {
            self.host = next;
        }
    }
    /// Takes out everybody whose lease lapsed or who no longer sits where the
    /// activity runs.
    fn sweep(&mut self, state: &AppState, scope: Scope) {
        self.swept = Instant::now();
        let departed: Vec<Id> = self
            .leases
            .values()
            .filter(|lease| {
                lease.touched.elapsed() >= LEASE_LIFETIME || !seated(state, scope, lease.user)
            })
            .map(|lease| lease.user)
            .collect();
        for user in departed {
            self.depart(user);
        }
    }
    /// Whether the room still runs: a voice room while anybody is in it, a
    /// personal one for three minutes after its last use, and neither once its
    /// authority has ended the session.
    fn alive(&self, scope: Scope) -> bool {
        let used = match scope {
            Scope::Voice(_) => !self.leases.is_empty(),
            Scope::Personal(_) => self.used.elapsed() < Duration::from_secs(180),
        };
        used && !self.authority.expired()
    }
}
/// What the channel list shows of the activity that runs in a voice channel.
fn summary(channel: Id, live: &Live) -> Value {
    let artwork = super::artwork::urls(
        &live.installed,
        &format!("/api/activities/{channel}/art/{}", live.installed.install),
    );
    json!({
        "install": live.installed.install,
        "name": live.installed.manifest.name,
        "icon": artwork["icon"],
        "host": live.host,
        "participants": live.participants(),
        "seats": live.installed.manifest.seats,
    })
}
/// The activity that runs in a voice channel, with its installation.
fn voice_room(rooms: &Rooms, channel: Id) -> Option<(Id, &Mutex<Live>)> {
    rooms
        .iter()
        .find(|((_, scope), _)| *scope == Scope::Voice(channel))
        .map(|((install, _), live)| (*install, live))
}

/// Installation, host, arrivals and current count. A join increments arrivals
/// and a departure reduces the count. Only an announced roster needs sorting.
type Shown = (Id, Id, u64, usize);
fn shown(rooms: &mut Rooms, only: Option<Scope>) -> HashMap<Id, Shown> {
    rooms
        .iter_mut()
        .filter(|((_, scope), _)| only.is_none_or(|place| place == *scope))
        .filter_map(|((install, scope), room)| match scope {
            Scope::Voice(channel) => {
                let live = room.get_mut().unwrap();
                Some((
                    *channel,
                    (*install, live.host, live.arrivals, live.leases.len()),
                ))
            }
            Scope::Personal(_) => None,
        })
        .collect()
}
/// A voice channel whose activity looks other than it did.
struct Change {
    channel: Id,
    /// Another activity took the place of the one that ran: those who were in
    /// it hear that it ended before they hear of the next one.
    replaced: bool,
}
fn changes(before: &HashMap<Id, Shown>, after: &HashMap<Id, Shown>) -> Vec<Change> {
    let mut changed: Vec<Change> = Vec::new();
    for channel in before.keys().chain(after.keys()) {
        let (was, is) = (before.get(channel), after.get(channel));
        if was != is && !changed.iter().any(|change| change.channel == *channel) {
            changed.push(Change {
                channel: *channel,
                replaced: matches!((was, is), (Some(was), Some(is)) if was.0 != is.0),
            });
        }
    }
    changed
}

fn publish_voice_activity(
    state: &AppState,
    audience: Audience,
    channel: Id,
    activity: Option<Value>,
) {
    state.events().publish(Event::new(
        audience,
        "VoiceActivityChanged",
        &json!({ "channelId": channel, "activity": activity }),
    ));
}

/// Tells everybody who sees each of these voice channels, and whoever sits in
/// it, what runs there now: the channel list shows it to people outside the
/// call too. The audience is read first. What runs is read and sent under the
/// lock of the rooms, so no two announcements of a channel reach anybody in
/// the reverse order of the changes they follow.
async fn announce(state: &AppState, changed: Vec<Change>) {
    for change in changed {
        match crate::voice::rooms::audience(state, change.channel).await {
            Ok(Some(audience)) => state.activities().send_current(state, audience, &change),
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(%error, "a channel was not told which activity runs in it");
            }
        }
    }
}

/// Somebody as an activity sees them, with the portrait the frame loads
/// through `/_stellarr/avatars/` (`serve_avatar`), which serves any account's
/// current one: a board names people who are not in the room.
pub(super) fn person(id: Id, name: &str, avatar_url: Option<&str>) -> Value {
    let avatar = avatar_url
        .and_then(|url| url.strip_prefix("/assets/"))
        .and_then(Id::parse)
        .map(|asset| format!("/_stellarr/avatars/{id}/{asset}"));
    json!({ "id": id, "name": name, "avatar": avatar })
}

fn participant(user: &User) -> Value {
    let mut value = person(user.id, &user.display_name, user.avatar_url.as_deref());
    value["username"] = json!(user.username);
    value
}

impl Sessions {
    pub(crate) fn update_profile(&self, user: &User) -> ApiResult<()> {
        let person = participant(user);
        for room in self.rooms.read().unwrap().values() {
            let live = room.lock().unwrap();
            if live.leases.contains_key(&user.id) {
                live.authority.update_profile(&person)?;
            }
        }
        Ok(())
    }

    pub(super) fn pinned_digest(&self, id: Id, channel: Scope) -> Option<String> {
        self.rooms
            .read()
            .unwrap()
            .get(&(id, channel))
            .map(|room| room.lock().unwrap().installed.digest.clone())
    }
    /// Changes the rooms under their lock and names the voice channels whose
    /// activity looks other than before, for [`announce`] once the lock is
    /// released.
    fn update<T>(&self, only: Option<Scope>, op: impl FnOnce(&mut Rooms) -> T) -> (T, Vec<Change>) {
        let mut rooms = self.rooms.write().unwrap();
        let before = shown(&mut rooms, only);
        let output = op(&mut rooms);
        let after = shown(&mut rooms, only);
        (output, changes(&before, &after))
    }
    fn send_current(&self, state: &AppState, audience: Audience, change: &Change) {
        let rooms = self.rooms.read().unwrap();
        let current = voice_room(&rooms, change.channel)
            .map(|(_, live)| summary(change.channel, &live.lock().unwrap()));
        if change.replaced {
            publish_voice_activity(state, audience.clone(), change.channel, None);
        }
        publish_voice_activity(state, audience, change.channel, current);
    }
    /// Tells the rooms of an activity that a record of its shared storage
    /// changed (`records.watch`): the instance scope reaches each of them, a
    /// channel's the room that runs there, an account's own the rooms that
    /// account is in. Each room queues the notice for the frames that watch
    /// the scope, but the one in `origin` that made the change, and the hub
    /// wakes them to read it.
    pub(super) fn stored(&self, state: &AppState, origin: Place, notice: &Notice) {
        let rooms = self.rooms.read().unwrap();
        for (place, room) in rooms.iter() {
            let live = room.lock().unwrap();
            if live.installed.source != notice.source
                || live.installed.manifest.id != notice.activity
            {
                continue;
            }
            let owner = match notice.reach {
                Reach::Instance => None,
                Reach::Channel(channel) if place.1 == Scope::Voice(channel) => None,
                Reach::Mine(owner) if live.leases.contains_key(&owner) => Some(owner),
                Reach::Channel(_) | Reach::Mine(_) => continue,
            };
            let skip = (*place == origin).then_some(notice.actor);
            let woken = live.authority.stored(&notice.body, owner, skip);
            let Some(hub) = state.realtime() else {
                continue;
            };
            for user in woken {
                let Some(stream) = live.leases.get(&user).and_then(|lease| lease.stream.as_ref())
                else {
                    continue;
                };
                match stellarr_hub::Outbound::single("ActivityRoomUpdate", &json!({"frame": stream.frame})) {
                    Ok(message) => {
                        hub.hub().send_to_connection(&stream.connection, &message);
                    }
                    Err(error) => tracing::warn!(%error, "a frame was not woken to read a notice"),
                }
            }
        }
    }
    /// Ends every room of an installation that was turned off or removed.
    pub async fn remove(&self, state: &AppState, id: Id) {
        let (_, changed) = self.update(None, |rooms| {
            rooms.retain(|(installed, _), _| *installed != id)
        });
        announce(state, changed).await;
    }
    /// Tells a connection that has just taken a seat what runs in the room:
    /// somebody moved there may not see the channel, and so has not heard.
    pub(crate) fn announce_to_connection(&self, state: &AppState, connection: &str, channel: Id) {
        let active = voice_room(&self.rooms.read().unwrap(), channel)
            .map(|(_, live)| summary(channel, &live.lock().unwrap()));
        if active.is_some() {
            publish_voice_activity(
                state,
                Audience::Connection(connection.to_owned()),
                channel,
                active,
            );
        }
    }
    /// Takes whoever no longer sits in a voice room out of the activity that
    /// runs there, once a seat was freed, handing a host's place on, and tells
    /// everybody who sees the channel.
    pub(crate) async fn sync_voice_channel(&self, state: &AppState, channel: Id) {
        let (_, changed) = self.update(Some(Scope::Voice(channel)), |rooms| {
            prune(rooms, state, Some(Scope::Voice(channel)))
        });
        announce(state, changed).await;
    }
}
pub(super) fn config(state: &AppState) -> ApiResult<(String, String)> {
    let domain = state.settings().activity_domain.clone().unwrap_or_default();
    let origin = state
        .settings()
        .activity_origin
        .clone()
        .unwrap_or_else(|| state.settings().desktop.canonical_origin.clone());
    let url = stellarr_outbound::Url::parse(&origin).map_err(|_| {
        invalid("Configure the HTTPS instance origin and a separate activity domain.")
    })?;
    if !hostname(&domain)
        || !url.is_https()
        || origin != format!("https://{}", url.host_header())
        || url.host() == domain
        || url.host().ends_with(&format!(".{domain}"))
    {
        return Err(invalid(
            "Configure independent HTTPS instance and activity hostnames.",
        ));
    }
    Ok((origin, domain))
}
/// A wildcard deployment has a configured parent. For a fresh instance use
/// the HTTPS origin the browser actually opened, including the public port.
pub(super) struct ActivityParent(pub(super) String);

impl axum::extract::FromRequestParts<AppState> for ActivityParent {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        state: &AppState,
    ) -> ApiResult<Self> {
        let origin = if state.settings().activity_domain.is_some() {
            config(state)?.0
        } else {
            let client = parts
                .extensions
                .get::<crate::http::ClientInfo>()
                .ok_or_else(ApiError::forbidden)?;
            let host = client
                .host
                .as_deref()
                .or_else(|| parts.headers.get(header::HOST)?.to_str().ok())
                .ok_or_else(ApiError::forbidden)?;
            let origin = format!("https://{host}");
            let url = stellarr_outbound::Url::parse(&origin).map_err(|_| ApiError::forbidden())?;
            if !client.is_https() || url.host_header() != host {
                return Err(ApiError::forbidden());
            }
            origin
        };
        approved_origin(&parts.headers, &origin)?;
        Ok(Self(origin))
    }
}
/// Why a launch or an end was refused, which the client reads from the
/// problem's `code` to say why.
enum Refusal {
    /// No such installation, or it is turned off, or nothing runs to join or
    /// to end.
    NotFound,
    /// Another activity runs in the voice channel, and the launch did not ask
    /// to swap it.
    Running,
    /// Only the host ends an activity or swaps it for another.
    NotHost,
    /// Every seat of the activity is taken.
    Full,
    /// The release does not run on the device the launch named.
    UnsupportedDevice,
}
impl From<Refusal> for ApiError {
    fn from(refusal: Refusal) -> ApiError {
        let (status, code, title) = match refusal {
            Refusal::NotFound => (
                StatusCode::NOT_FOUND,
                "not-found",
                "This activity is not installed, not enabled or not running.",
            ),
            Refusal::Running => (
                StatusCode::CONFLICT,
                "activity-running",
                "Another activity is running in this channel.",
            ),
            Refusal::NotHost => (
                StatusCode::FORBIDDEN,
                "not-host",
                "Only the host can end or swap this activity.",
            ),
            Refusal::Full => (StatusCode::CONFLICT, "full", "This activity is full."),
            Refusal::UnsupportedDevice => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "unsupported-device",
                "This activity does not support this device.",
            ),
        };
        Problem::new(status).title(title).with("code", code).into()
    }
}
fn seated(state: &AppState, scope: Scope, user: Id) -> bool {
    let Scope::Voice(channel) = scope else {
        return scope == Scope::Personal(user);
    };
    state.realtime().is_some_and(|hub| {
        !hub.presence()
            .voice_connections_of(user, channel)
            .is_empty()
    })
}
pub(super) fn check(state: &AppState, channel: Scope, user: Id) -> ApiResult<()> {
    if seated(state, channel, user) {
        Ok(())
    } else {
        Err(ApiError::forbidden())
    }
}
/// Whether the person sees the voice channel an activity runs in, as their
/// channel list shows it, without sitting in it.
pub(super) async fn sees(state: &AppState, channel: Scope, user: Id) -> ApiResult<bool> {
    let (Scope::Voice(room), Some(realtime)) = (channel, state.realtime()) else {
        return Ok(false);
    };
    let realtime = realtime.clone();
    Ok(state
        .database()
        .read(move |db| -> Result<bool, DbError> {
            Ok(crate::voice::rooms::sees(db, realtime.presence(), room, user)?)
        })
        .await?)
}
fn approved_origin(headers: &HeaderMap, origin: &str) -> ApiResult<()> {
    if headers.get(header::ORIGIN).and_then(|h| h.to_str().ok()) == Some(origin) {
        Ok(())
    } else {
        Err(ApiError::forbidden())
    }
}
/// Ends what no longer runs and takes out whoever left, in the rooms of one
/// place or, without one, in all of them.
fn prune(rooms: &mut Rooms, state: &AppState, only: Option<Scope>) {
    rooms.retain(|(_, scope), live| {
        if only.is_some_and(|only| only != *scope) {
            return true;
        }
        let live = live.get_mut().unwrap();
        live.sweep(state, *scope);
        live.alive(*scope)
    })
}
/// The instance's owner, whom the picker names as the one who installs
/// activities, and whether that is the person asking: the account the
/// operator panel lets in.
fn instance_owner(db: &rusqlite::Connection, viewer: Id) -> rusqlite::Result<(Value, bool)> {
    use rusqlite::OptionalExtension;
    let owner = match membership::instance_server(db)? {
        Some(server) => db
            .query_row(
                "SELECT u.\"Id\", u.\"DisplayName\", u.\"AvatarUrl\" FROM \"ServerMembers\" m
                 JOIN \"ServerRoles\" r ON r.\"Id\" = m.\"RoleId\" JOIN \"Users\" u ON u.\"Id\" = m.\"UserId\"
                 WHERE m.\"ServerId\" = ?1 AND r.\"IsOwner\" = 1 LIMIT 1",
                [server],
                |row| {
                    let id: Id = row.get(0)?;
                    let name: String = row.get(1)?;
                    let avatar: Option<String> = row.get(2)?;
                    Ok(json!({"id": id, "name": name, "avatar": avatar}))
                },
            )
            .optional()?,
        None => None,
    };
    let viewer_is_owner = membership::find_administered_server(db, viewer)?.is_some();
    Ok((json!(owner), viewer_is_owner))
}
#[derive(Deserialize)]
pub(super) struct ActiveLaunch {
    install: Id,
    access: Id,
}
#[derive(Deserialize)]
pub(super) struct Device {
    device: String,
    lease: Option<ActiveLaunch>,
}
pub(super) async fn available(
    State(state): State<AppState>,
    caller: Caller,
    Path(path): Path<String>,
    ActivityParent(_): ActivityParent,
    Json(input): Json<Device>,
) -> ApiResult<Json<Value>> {
    let channel = Scope::from_path(&path, caller.user)?;
    check(&state, channel, caller.user)?;
    let viewer = caller.user;
    let (owner, viewer_is_owner) = state
        .database()
        .read(move |db| -> Result<(Value, bool), DbError> { Ok(instance_owner(db, viewer)?) })
        .await?;
    let _gate = state.activities().changes.read().await;
    let all = library(&state).await?;
    // What only a voice channel runs, which a personal picker names so that
    // nobody looks for it there in vain.
    let voice_only: Vec<String> = match channel {
        Scope::Personal(_) => all
            .iter()
            .filter(|entry| {
                entry.enabled && !entry.manifest.launch_modes.contains(&LaunchMode::Personal)
            })
            .map(|entry| entry.manifest.name.clone())
            .collect(),
        Scope::Voice(_) => Vec::new(),
    };
    // The releases whose files this person's device may keep: each enabled
    // installation's current one, whatever it launches in, and below the one
    // pinned by any session they are in, unless the owner lets devices keep
    // none of its files. The web client deletes the rest.
    let kept: HashSet<Id> = all
        .iter()
        .filter(|entry| entry.keep_files)
        .map(|entry| entry.install)
        .collect();
    let mut installed: Vec<Value> = all
        .iter()
        .filter(|entry| entry.enabled && entry.keep_files)
        .map(|entry| json!({"install": entry.install, "digest": entry.digest}))
        .collect();
    let (listed, changed) = state.activities().update(Some(channel), |rooms| -> ApiResult<(Vec<Value>, Option<Value>)> {
        prune(rooms, &state, Some(channel));
        for ((install, _), room) in rooms.iter_mut() {
            let live = room.get_mut().unwrap();
            if live.leases.contains_key(&caller.user) && kept.contains(install) {
                let pinned = json!({"install": install, "digest": live.installed.digest});
                if !installed.contains(&pinned) {
                    installed.push(pinned);
                }
            }
        }
        if let Some(active) = input.lease {
            // A static page may never open an SDK connection. Its parent keeps
            // this specific launch alive for as long as the frame is displayed.
            let gone = || ApiError::status(StatusCode::GONE);
            let live = rooms.get_mut(&(active.install, channel)).ok_or_else(gone)?.get_mut().unwrap();
            let lease = live
                .leases
                .get_mut(&caller.user)
                .filter(|lease| lease.account_session == caller.session && lease.token == active.access)
                .ok_or_else(gone)?;
            let now = Instant::now();
            lease.touched = now;
            live.used = now;
        }
        let rooms: &Rooms = rooms;
        let list:Vec<Value>=all.into_iter().filter(|entry|entry.enabled).filter_map(|entry|{
            let live=rooms.get(&(entry.install,channel));
            let guard=live.map(|room| room.lock().unwrap());
            let current=guard.as_ref().map_or(&entry,|room|&room.installed);
            if !current.manifest.launch_modes.contains(&channel.mode()){ return None; }
            let artwork=super::artwork::urls(current,&format!("/api/activities/{}/art/{}",channel.segment(),entry.install));
            Some(json!({"install":entry.install,"name":current.manifest.name,"version":current.manifest.version,"running":live.is_some(),
                   "description":current.manifest.description,"artwork":artwork,
                   "supported":current.manifest.supports(&input.device),"devices":current.manifest.devices,"seats":current.manifest.seats,
                   "minPlayers":current.manifest.min_players,"categories":current.manifest.categories,"author":current.manifest.author,
                   "solo":current.manifest.launch_modes.contains(&LaunchMode::Personal),
                   "permissions":current.manifest.permissions}))
        }).collect();
        let running = match channel {
            Scope::Voice(room) => voice_room(rooms, room).map(|(_, live)| summary(room, &live.lock().unwrap())),
            Scope::Personal(_) => None,
        };
        Ok((list, running))
    });
    announce(&state, changed).await;
    let (list, running) = listed?;
    Ok(Json(json!({
        "activities": list,
        "voiceOnly": voice_only,
        "live": running,
        "owner": owner,
        "viewerIsOwner": viewer_is_owner,
        "installed": installed,
    })))
}
#[derive(Deserialize)]
pub(super) struct Launch {
    #[serde(default)]
    install: Option<Id>,
    device: String,
    /// Swap the activity that runs in the voice channel for this one, which
    /// only its host may do.
    #[serde(default)]
    replace: bool,
}
pub(super) async fn launch(
    State(state): State<AppState>,
    caller: Caller,
    Path(path): Path<String>,
    ActivityParent(origin): ActivityParent,
    Json(input): Json<Launch>,
) -> ApiResult<Json<Value>> {
    let channel = Scope::from_path(&path, caller.user)?;
    let _gate = state.activities().changes.read().await;
    let all = library(&state).await?;
    check(&state, channel, caller.user)?;
    let user = state
        .database()
        .read(move |db| User::find(db, caller.user))
        .await?
        .ok_or_else(ApiError::forbidden)?;
    let (launched, changed) = state.activities().update(None, |rooms| -> ApiResult<Value> {
        prune(rooms, &state, None);
        // A voice channel runs one activity at a time; a person runs as many
        // personal ones as they like.
        let running = match channel {
            Scope::Voice(room) => voice_room(rooms, room).map(|(install, live)| (install, live.lock().unwrap().host)),
            Scope::Personal(_) => None,
        };
        let (install_id, replaced) = match (input.install, running) {
            (Some(requested), Some((current, host))) if requested != current => {
                if !input.replace {
                    return Err(Refusal::Running.into());
                }
                if host != caller.user {
                    return Err(Refusal::NotHost.into());
                }
                (requested, Some(current))
            }
            (Some(requested), _) => (requested, None),
            (None, Some((current, _))) => (current, None),
            (None, None) => {
                return Err(match channel {
                    Scope::Voice(_) => ApiError::from(Refusal::NotFound),
                    Scope::Personal(_) => ApiError::bad_request(),
                });
            }
        };
        let key = (install_id, channel);
        // As the library has it now, not as it was when the room started.
        let keep_files = all
            .iter()
            .any(|entry| entry.install == install_id && entry.keep_files);
        let current = all
            .into_iter()
            .find(|a| a.install == install_id && a.enabled);
        let allowed_mode = rooms.get(&key).map_or_else(
            || {
                current
                    .as_ref()
                    .map(|c| c.manifest.launch_modes.contains(&channel.mode()))
                    .ok_or(Refusal::NotFound)
            },
            |room| Ok(room.lock().unwrap().installed.manifest.launch_modes.contains(&channel.mode())),
        )?;
        if !allowed_mode {
            return Err(ApiError::forbidden());
        }
        if !rooms.contains_key(&key) {
            let current = current.ok_or(Refusal::NotFound)?;
            if !current.manifest.supports(&input.device) {
                return Err(Refusal::UnsupportedDevice.into());
            }
            if rooms.len().saturating_sub(usize::from(replaced.is_some())) >= 64 {
                return Err(ApiError::status(StatusCode::TOO_MANY_REQUESTS));
            }
            let started = Live::new(current, caller.user)?;
            // The host swaps the activity for another: the one that ran ends
            // for everybody in it, as an end does, and the host hosts the next.
            if let Some(replaced) = replaced {
                rooms.remove(&(replaced, channel));
            }
            rooms.insert(key, Mutex::new(started));
        }
        let live = rooms.get_mut(&key).expect("joined room").get_mut().unwrap();
        if !live.installed.manifest.supports(&input.device) {
            return Err(Refusal::UnsupportedDevice.into());
        }
        let cap = live
            .installed
            .manifest
            .seats
            .map_or(128, |seats| usize::from(seats).min(128));
        // Somebody who opens the activity again keeps their place in the order.
        let joined = match live.leases.get(&caller.user) {
            Some(lease) => lease.joined,
            None if live.leases.len() >= cap => return Err(Refusal::Full.into()),
            None => {
                live.arrivals += 1;
                live.arrivals
            }
        };
        let token = Id::random();
        let ticket = Id::random();
        let asset_key = Id::random();
        let src = if let Some(domain) = &state.settings().activity_domain {
            let port = stellarr_outbound::Url::parse(&origin)
                .map_err(ApiError::internal)?
                .port();
            let suffix = if port == 443 {
                String::new()
            } else {
                format!(":{port}")
            };
            format!(
                "https://{}.{domain}{suffix}/_stellarr/start/{ticket}",
                live.asset_label
            )
        } else {
            format!("{origin}/_activity/{asset_key}/index.html")
        };
        live.leases.insert(
            caller.user,
            Lease {
                user: caller.user,
                joined,
                account_session: caller.session,
                account_version: user.session_version,
                token,
                ticket: Some(ticket),
                cookie: asset_key,
                parent_origin: origin,
                touched: Instant::now(),
                stream: None,
                camera: None,
            },
        );
        live.used = Instant::now();
        Ok(json!({
            "install": install_id,
            // The release this launch runs, which keys the copies of its files
            // that the web client keeps.
            "digest": live.installed.digest,
            // False when the owner lets devices keep none: the client then
            // holds the files for this frame alone.
            "keepFiles": keep_files,
            "src": src,
            "access": token,
            "title": live.installed.manifest.name,
            "permissions": live.installed.manifest.permissions,
            "embedHosts": live.installed.manifest.connects.iter().map(|c| &c.host).collect::<Vec<_>>(),
            "host": live.host,
        }))
    });
    announce(&state, changed).await;
    Ok(Json(launched?))
}

pub(super) async fn leave(
    State(state): State<AppState>,
    caller: Caller,
    Path(path): Path<String>,
    ActivityParent(_): ActivityParent,
    Json(input): Json<ActiveLaunch>,
) -> ApiResult<Json<Value>> {
    let channel = Scope::from_path(&path, caller.user)?;
    let key = (input.install, channel);
    let (still_running, changed) = state.activities().update(Some(channel), |rooms| {
        prune(rooms, &state, Some(channel));
        if let Some(live) = rooms.get_mut(&key).map(|room| room.get_mut().unwrap())
            && live
                .leases
                .get(&caller.user)
                .is_some_and(|l| l.account_session == caller.session && l.token == input.access)
        {
            live.depart(caller.user);
            if live.leases.is_empty() {
                rooms.remove(&key);
            }
        }
        rooms.contains_key(&key)
    });
    announce(&state, changed).await;
    Ok(Json(json!({ "ok": true, "running": still_running })))
}
#[derive(Deserialize)]
pub(super) struct End {
    /// The personal room to end; without it, every personal room of the
    /// account. A voice channel runs one activity, which is the one ended.
    #[serde(default)]
    install: Option<Id>,
}
/// Ends the activity for everybody in it, which only its host may do.
pub(super) async fn end(
    State(state): State<AppState>,
    caller: Caller,
    Path(path): Path<String>,
    ActivityParent(_): ActivityParent,
    input: Option<Json<End>>,
) -> ApiResult<Json<Value>> {
    let channel = Scope::from_path(&path, caller.user)?;
    let only = input.and_then(|Json(end)| end.install);
    let (ended, changed) = state
        .activities()
        .update(Some(channel), |rooms| -> ApiResult<()> {
            prune(rooms, &state, Some(channel));
            let ending: Vec<Place> = rooms
                .keys()
                .copied()
                .filter(|(install, place)| {
                    *place == channel && only.is_none_or(|only| only == *install)
                })
                .collect();
            if ending.is_empty() {
                return Err(Refusal::NotFound.into());
            }
            if ending
                .iter()
                .any(|key| rooms[key].lock().unwrap().host != caller.user)
            {
                return Err(Refusal::NotHost.into());
            }
            // A room takes its authority with it: every lease, camera and the
            // session's state are gone, and a frame that still calls is told the
            // session ended.
            for key in ending {
                rooms.remove(&key);
            }
            Ok(())
        });
    announce(&state, changed).await;
    ended?;
    Ok(Json(json!({ "ok": true })))
}
#[derive(Deserialize)]
pub(super) struct Listed {
    server: Id,
}
/// What runs in the voice channels of a server that the person sees, for the
/// channel list to show until `VoiceActivityChanged` says otherwise.
pub(super) async fn running(
    State(state): State<AppState>,
    caller: Caller,
    Query(query): Query<Listed>,
) -> ApiResult<Json<Value>> {
    let (server, user) = (query.server, caller.user);
    let channels = state
        .database()
        .read(move |db| -> Result<Option<Vec<Id>>, DbError> {
            if !membership::is_member(db, server, user)? {
                return Ok(None);
            }
            let mut channels = crate::voice::voice_channels_of(db, server)?;
            if let Some(view) = visibility::of_member(db, user, server)? {
                channels.retain(|channel| view.channels.contains(channel));
            }
            Ok(Some(channels))
        })
        .await?
        .ok_or_else(ApiError::forbidden)?;
    let (listed, changed) = state.activities().update(None, |rooms| {
        prune(rooms, &state, None);
        let rooms: &Rooms = rooms;
        channels
            .iter()
            .filter_map(|channel| {
                voice_room(rooms, *channel).map(|(_, live)| {
                    json!({"channelId": channel, "activity": summary(*channel, &live.lock().unwrap())})
                })
            })
            .collect::<Vec<Value>>()
    });
    announce(&state, changed).await;
    Ok(Json(json!(listed)))
}
#[derive(Deserialize)]
pub(super) struct Action {
    install: Id,
    access: Id,
    action: Value,
}
async fn in_session<T>(
    state: &AppState,
    channel: Scope,
    caller: Caller,
    input: &Action,
    origin: &str,
    op: impl FnOnce(&mut Live) -> ApiResult<T>,
) -> ApiResult<T> {
    let key = (input.install, channel);
    let sessions = state.activities();
    // A shared registry guard pins this installation while other rooms run independently.
    let (result, changed, expired) = {
        let rooms = sessions.rooms.read().unwrap();
        let mut live = rooms
            .get(&key)
            .ok_or_else(|| ApiError::status(StatusCode::GONE))?
            .lock()
            .unwrap();
        let before = live.leases.len();
        let sweep =
            live.swept.elapsed() >= Duration::from_secs(1) || !seated(state, channel, caller.user);
        let expired = sweep && {
            live.sweep(state, channel);
            !live.alive(channel)
        };
        let result = if expired {
            Err(ApiError::status(StatusCode::GONE))
        } else if let Some(lease) = live.leases.get_mut(&caller.user).filter(|l| {
            l.account_session == caller.session
                && l.parent_origin == origin
                && l.token == input.access
                && l.touched.elapsed() < LEASE_LIFETIME
        }) {
            lease.touched = Instant::now();
            live.used = Instant::now();
            op(&mut live)
        } else {
            Err(ApiError::forbidden())
        };
        let empty = matches!(channel, Scope::Voice(_)) && live.leases.is_empty();
        (result, before != live.leases.len(), expired || empty)
    };
    if expired {
        let mut rooms = sessions.rooms.write().unwrap();
        if rooms
            .get_mut(&key)
            .is_some_and(|room| !room.get_mut().unwrap().alive(channel))
        {
            rooms.remove(&key);
        }
    }
    if (changed || expired)
        && let Scope::Voice(channel) = channel
    {
        announce(
            state,
            vec![Change {
                channel,
                replaced: false,
            }],
        )
        .await;
    }
    result
}

/// The authority selects the recipients. Private state and checkpoints are fetched
/// with the recipient's own authenticated read. Only live messages travel in events.
fn run_action(
    state: &AppState,
    channel: Scope,
    live: &mut Live,
    caller: Caller,
    person: &Value,
    input: &Value,
    connection: Option<&str>,
) -> ApiResult<Value> {
    let op = input["op"].as_str().unwrap_or("");
    let subscribers = if op == "send" {
        live.leases
            .values()
            .filter(|l| l.stream.is_some() && seated(state, channel, l.user))
            .map(|l| l.user)
            .collect()
    } else {
        Vec::new()
    };
    let output = live.authority.run(person, input, &subscribers)?;
    if output.get("error").is_some() {
        return Ok(output);
    }
    if let Some(lease) = live.leases.get_mut(&caller.user) {
        if op == "open" || op == "disconnect" {
            lease.stream = None;
            lease.camera = None;
        } else if op == "read"
            && input["roomEvents"] == true
            && let (Some(connection), Some(frame)) = (connection, input["frame"].as_str())
        {
            lease.stream = Some(RoomStream {
                connection: connection.into(),
                frame: frame.into(),
            });
        }
    }
    if op == "close" {
        live.depart(caller.user);
    }
    if let Some(hub) = state.realtime() {
        let recipients: HashSet<Id> = output["recipients"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|id| id.as_str().and_then(Id::parse))
            .collect();
        let host = output["host"].as_str().and_then(Id::parse);
        let changed = matches!(
            op,
            "write" | "open" | "close" | "disconnect" | "seat" | "transfer" | "decide"
        );
        if changed || host.is_some() || !recipients.is_empty() {
            for lease in live.leases.values() {
                let Some(stream) = &lease.stream else {
                    continue;
                };
                let mut event = json!({"frame":stream.frame});
                if recipients.contains(&lease.user) {
                    event["message"] = output["message"].clone();
                } else if changed || host == Some(lease.user) {
                    if op == "decide"
                        && input["from"].as_str().and_then(Id::parse) == Some(lease.user)
                        && output["value"]["conflict"] != true
                    {
                        event["settled"] = input["id"].clone();
                    }
                } else {
                    continue;
                }
                let message = stellarr_hub::Outbound::single("ActivityRoomUpdate", &event)
                    .map_err(ApiError::internal)?;
                hub.hub().send_to_connection(&stream.connection, &message);
            }
        }
    }
    Ok(output)
}

pub(super) async fn hub_room(
    cx: crate::realtime::Context,
    path: String,
    input: Action,
) -> ApiResult<Value> {
    let caller = Caller {
        user: cx.user(),
        session: cx.session(),
    };
    let channel = Scope::from_path(&path, caller.user)?;
    if !matches!(
        input.action["op"].as_str(),
        Some(
            "read"
                | "send"
                | "submit"
                | "decide"
                | "write"
                | "sync"
                | "checkpoint"
                | "seat"
                | "transfer"
                | "close"
                | "disconnect"
                | "watch"
        )
    ) {
        return Err(ApiError::bad_request());
    }
    let state = cx.state();
    let _gate = state.activities().changes.read().await;
    let mut reply = in_session(state, channel, caller, &input, &cx.who().origin, |live| {
        run_action(
            state,
            channel,
            live,
            caller,
            &json!({"id":caller.user}),
            &input.action,
            Some(cx.connection_id()),
        )
    })
    .await?;
    // Delivery metadata belongs to the authority, never to the initiating frame.
    if reply.get("error").is_some() {
        return Ok(reply);
    }
    Ok(json!({"value": reply["value"].take()}))
}

/// The room authority's verdict on a shared storage call that carries a
/// file's bytes, which do not ride the `room` route, and whose data it
/// reaches. The caller holds the activities gate. A refusal is a problem
/// with its reason as `code`.
pub(super) async fn storage_verdict(
    state: &AppState,
    channel: Scope,
    caller: Caller,
    origin: &str,
    (install, access): (Id, Id),
    action: Value,
) -> ApiResult<(Value, super::shared_store::Store)> {
    let input = Action {
        install,
        access,
        action,
    };
    let person = json!({"id": caller.user});
    let (mut output, store) = in_session(state, channel, caller, &input, origin, |live| {
        let output = run_action(state, channel, live, caller, &person, &input.action, None)?;
        let store = super::shared_store::Store {
            source: live.installed.source.clone(),
            activity: live.installed.manifest.id.clone(),
            channel: match channel {
                Scope::Voice(room) => Some(room),
                Scope::Personal(_) => None,
            },
            account: caller.user,
        };
        Ok((output, store))
    })
    .await?;
    if let Some(error) = output.get("error") {
        let status = output["status"]
            .as_u64()
            .and_then(|s| StatusCode::from_u16(s as u16).ok())
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let mut problem = Problem::new(status)
            .title(error.as_str().unwrap_or("Activity rejected the operation."));
        if let Some(code) = output["code"].as_str() {
            problem = problem.with("code", code);
        }
        return Err(problem.into());
    }
    Ok((output["value"].take(), store))
}

/// What a room call reaches beyond the session: an account's progress, or
/// the activity's shared storage.
enum Kept {
    Progress(super::progress::ProgressKey),
    Shared(super::shared_store::Store),
}

pub(super) async fn room(
    State(state): State<AppState>,
    caller: Caller,
    Path(path): Path<String>,
    ActivityParent(origin): ActivityParent,
    Json(input): Json<Action>,
) -> ApiResult<Response> {
    let channel = Scope::from_path(&path, caller.user)?;
    let _gate = state.activities().changes.read().await;
    let mut person = json!({"id": caller.user});
    if input.action["op"] == "open" {
        let user = state
            .database()
            .read(move |db| User::find(db, caller.user))
            .await?
            .ok_or_else(ApiError::forbidden)?;
        person = participant(&user);
    }
    let (mut output, kept) = in_session(&state, channel, caller, &input, &origin, |live| {
        let output = run_action(&state, channel, live, caller, &person, &input.action, None)?;
        let source = live.installed.source.clone();
        let activity = live.installed.manifest.id.clone();
        let kept = match input.action["op"].as_str() {
            Some("loadProgress" | "saveProgress") => {
                Some(Kept::Progress(super::progress::ProgressKey {
                    user: caller.user,
                    source,
                    activity,
                }))
            }
            Some("storage") => Some(Kept::Shared(super::shared_store::Store {
                source,
                activity,
                channel: match channel {
                    Scope::Voice(room) => Some(room),
                    Scope::Personal(_) => None,
                },
                account: caller.user,
            })),
            _ => None,
        };
        Ok((output, kept))
    })
    .await?;
    if let Some(error) = output.get("error") {
        let status = output["status"]
            .as_u64()
            .and_then(|s| StatusCode::from_u16(s as u16).ok())
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let message = error.as_str().unwrap_or("Activity rejected the operation.");
        // A refusal of shared storage names its reason, which the frame reads as `error.code`.
        if let Some(code) = output["code"].as_str() {
            return Err(Problem::new(status)
                .title(message)
                .with("code", code)
                .into());
        }
        return Ok(Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, "text/plain")
            .body(Body::from(
                error
                    .as_str()
                    .unwrap_or("Activity rejected the operation.")
                    .to_owned(),
            ))
            .unwrap());
    }
    let mut value = output["value"].take();
    match kept {
        Some(Kept::Progress(key)) => value = key.run(&state, input.action).await?,
        // The verdict of the room's authority, never the frame's request, says what to do.
        Some(Kept::Shared(store)) => {
            let (answer, notice) = super::shared_store::run(&state, store, value).await?;
            if let Some(notice) = notice {
                state
                    .activities()
                    .stored(&state, (input.install, channel), &notice);
            }
            value = answer;
        }
        None if input.action["op"] == "open" => {
            value["place"] = channel.place();
            value["launchMode"] = json!(channel.mode());
            value["standalone"] = json!(false);
            value["roomHub"] = json!(state.realtime().is_some());
            value["progress"] = json!(true);
            value["storage"] = json!(true);
            value["storageMine"] = json!(true);
            value["storageWatch"] = json!(true);
        }
        None => {}
    }
    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(value.to_string()))
        .unwrap())
}
const SDK: &str = include_str!("../../../../../sdk/client.js");
const MEDIA: &str = include_str!("../../../../../sdk/media.js");
pub(super) async fn asset_root(state: State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    asset(state, Path("index.html".to_owned()), headers).await
}

pub(super) async fn asset(
    State(state): State<AppState>,
    Path(path): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let _gate = state.activities().changes.read().await;
    let (origin, domain) = config(&state)?;
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(ApiError::forbidden)?;
    let label = host
        .strip_suffix(&format!(".{domain}"))
        .ok_or_else(ApiError::not_found)?;
    let avatar = avatar_path(&path)?;
    let (cookie, install, digest, manifest, credential) = {
        let rooms = state.activities().rooms.read().unwrap();
        let received: HashSet<_> = headers
            .get(header::COOKIE)
            .and_then(|s| s.to_str().ok())
            .unwrap_or("")
            .split(';')
            .filter_map(|p| p.trim().split_once('='))
            .filter(|(key, _)| key.starts_with("__Host-stellarr-act-"))
            .filter_map(|(_, s)| Id::parse(s))
            .collect();
        let ticket = path.strip_prefix("_stellarr/start/").and_then(Id::parse);
        let mut found = None;
        for ((installation, channel), room) in rooms.iter() {
            let mut guard = room.lock().unwrap();
            let live = &mut *guard;
            if live.asset_label != label
                || avatar.is_some_and(|(owner, _)| {
                    !live.leases.contains_key(&owner) || !seated(&state, *channel, owner)
                })
            {
                continue;
            }
            for lease in live.leases.values_mut() {
                if lease.touched.elapsed() >= LEASE_LIFETIME
                    || !seated(&state, *channel, lease.user)
                {
                    continue;
                }
                let cookie = match ticket {
                    Some(value) if lease.ticket == Some(value) => {
                        lease.ticket = None;
                        Some((lease.cookie, *channel))
                    }
                    None if received.contains(&lease.cookie) => None,
                    _ => continue,
                };
                found = Some((
                    cookie,
                    *installation,
                    live.installed.digest.clone(),
                    live.installed.manifest.clone(),
                    (lease.user, lease.account_version, lease.account_session),
                ));
                break;
            }
            if found.is_some() {
                break;
            }
        }
        found.ok_or_else(ApiError::forbidden)?
    };
    verify_asset_session(&state, credential).await?;
    if let Some((owner, asset)) = avatar {
        return serve_avatar(&state, credential, owner, asset, headers).await;
    }
    if let Some((cookie, scope)) = cookie {
        let key = match scope {
            Scope::Personal(id) => format!("personal-{id}"),
            Scope::Voice(id) => format!("voice-{id}"),
        };

        return Ok(Response::builder().status(StatusCode::FOUND).header(header::LOCATION,"/index.html")
            .header(header::SET_COOKIE,format!("__Host-stellarr-act-{key}={cookie}; Path=/; Secure; HttpOnly; SameSite=None; Partitioned"))
            .header(header::CACHE_CONTROL,"no-store").header(header::REFERRER_POLICY,"no-referrer").body(Body::empty()).unwrap());
    }
    let (content_type, served) = read_asset(&state, install, digest, path, &headers).await?;
    frame::answer(
        frame::dedicated_headers(&origin, &manifest),
        content_type,
        served,
    )
}

fn avatar_path(path: &str) -> ApiResult<Option<(Id, Id)>> {
    let Some(suffix) = path.strip_prefix("_stellarr/avatars/") else {
        return Ok(None);
    };
    let (owner, asset) = suffix.split_once('/').ok_or_else(ApiError::not_found)?;
    Ok(Some((
        Id::parse(owner).ok_or_else(ApiError::not_found)?,
        Id::parse(asset).ok_or_else(ApiError::not_found)?,
    )))
}

async fn serve_avatar(
    state: &AppState,
    credential: (Id, i64, Id),
    owner: Id,
    asset: Id,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let current = state
        .database()
        .read(move |db| -> ApiResult<bool> {
            Ok(db.query_row(
                "SELECT EXISTS(SELECT 1 FROM Users WHERE Id=?1 AND AvatarUrl=?2)",
                rusqlite::params![owner, format!("/assets/{asset}")],
                |row| row.get(0),
            )?)
        })
        .await?;
    if !current {
        return Err(ApiError::forbidden());
    }
    let mut response = crate::assets::download(
        State(state.clone()),
        Caller {
            user: credential.0,
            session: credential.2,
        },
        Path(asset),
        headers,
    )
    .await?;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    Ok(response)
}

async fn verify_asset_session(state: &AppState, credential: (Id, i64, Id)) -> ApiResult<()> {
    let current = state.clone();
    let active = state
        .database()
        .read(move |db| {
            let (user, version, session_id) = credential;
            let checked = session::authenticate(
                db,
                current.sealer(),
                &current.settings().environment,
                true,
                session::Ticket::of_connection(user, version, session_id),
                Timestamp::now(),
            )?;
            Ok::<_, crate::database::DbError>(matches!(
                checked,
                session::Authentication::SignedIn { .. }
            ))
        })
        .await?;
    if !active {
        return Err(ApiError::forbidden());
    }
    Ok(())
}

/// The part of a file of the release that the request asks for. Only that
/// part is read from the database, however large the file.
async fn read_asset(
    state: &AppState,
    install: Id,
    digest: String,
    path: String,
    headers: &HeaderMap,
) -> ApiResult<(&'static str, frame::Served)> {
    let wanted = frame::Wanted::of(headers);
    Ok(match path.as_str() {
        "_stellarr/sdk/v1.js" => (
            "text/javascript",
            frame::Served::of(Bytes::from_static(SDK.as_bytes()), &wanted),
        ),
        "_stellarr/sdk/media.js" => (
            "text/javascript",
            frame::Served::of(Bytes::from_static(MEDIA.as_bytes()), &wanted),
        ),
        _ => {
            let mime = frame::media_type(&path);
            let served = state
                .database()
                .read(move |db| -> ApiResult<frame::Served> {
                    use rusqlite::OptionalExtension;
                    let row: i64 = db.query_row(
                    "SELECT f.rowid FROM ActivityFiles f JOIN ActivityInstalls i ON i.Id=f.Install
                     WHERE i.Enabled=1 AND f.Install=?1 AND f.Digest=?2 AND f.Path=?3",
                    rusqlite::params![install, digest, path],
                    |row| row.get(0),
                ).optional()?.ok_or_else(ApiError::not_found)?;
                    let blob =
                        db.blob_open(rusqlite::MAIN_DB, c"ActivityFiles", c"Content", row, true)?;
                    let length = blob.len() as u64;
                    let range = wanted.range(length);
                    let (start, count) = frame::Served::span(&range, length);
                    let mut bytes = vec![0; count as usize];
                    blob.read_at_exact(&mut bytes, start as usize)?;
                    Ok(frame::Served {
                        length,
                        range,
                        bytes: Bytes::from(bytes),
                    })
                })
                .await?;
            (mime, served)
        }
    })
}

/// This URL carries a read-only, per-launch capability. The sandbox sends
/// anonymous CORS requests for modules and fonts, including relative imports.
pub(super) async fn sandbox_asset(
    State(state): State<AppState>,
    Path((key, path)): Path<(Id, String)>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    if state.settings().activity_domain.is_some()
        || headers.contains_key("service-worker")
        || headers
            .get("sec-fetch-dest")
            .is_some_and(|d| d == "serviceworker" || d == "sharedworker")
    {
        return Err(ApiError::forbidden());
    }
    let _gate = state.activities().changes.read().await;
    let avatar = avatar_path(&path)?;
    let (install, digest, manifest, origin, credential) = {
        let rooms = state.activities().rooms.read().unwrap();
        rooms
            .iter()
            .find_map(|((install, scope), room)| {
                let live = room.lock().unwrap();
                let lease = live.leases.values().find(|l| l.cookie == key)?;
                if avatar.is_some_and(|(owner, _)| {
                    !live.leases.contains_key(&owner) || !seated(&state, *scope, owner)
                }) {
                    return None;
                }
                (lease.touched.elapsed() < LEASE_LIFETIME && seated(&state, *scope, lease.user))
                    .then(|| {
                        (
                            *install,
                            live.installed.digest.clone(),
                            live.installed.manifest.clone(),
                            lease.parent_origin.clone(),
                            (lease.user, lease.account_version, lease.account_session),
                        )
                    })
            })
            .ok_or_else(ApiError::forbidden)?
    };
    verify_asset_session(&state, credential).await?;
    if let Some((owner, asset)) = avatar {
        return serve_avatar(&state, credential, owner, asset, headers).await;
    }
    // Only Stellarr scripts run in this document. Its frame-src follows the
    // installation's grants, including on redirects to other providers.
    if path == "_stellarr/embed.html" {
        return frame::embed_document(&origin, &manifest);
    }
    let (mime, served) = read_asset(&state, install, digest, path, &headers).await?;
    let files = format!("{origin}/_activity/{key}/");
    frame::answer(
        frame::opaque_headers(&origin, &files, &manifest),
        mime,
        served,
    )
}

/// The files of the release a launch runs, by path and length, for the web
/// client that keeps copies of them on the device (`session.assets`). It asks
/// with its session and the launch's lease in `X-Stellarr-Access`, and is
/// answered under the checks the files themselves are served under
/// ([`sandbox_asset`]): a live lease of this account session, a seat, a
/// signed-in session and an enabled installation. Never cached.
pub(super) async fn files(
    State(state): State<AppState>,
    caller: Caller,
    Path((path, install)): Path<(String, Id)>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let channel = Scope::from_path(&path, caller.user)?;
    let access = headers
        .get("x-stellarr-access")
        .and_then(|value| value.to_str().ok())
        .and_then(Id::parse)
        .ok_or_else(ApiError::forbidden)?;
    let _gate = state.activities().changes.read().await;
    let (digest, credential) = {
        let rooms = state.activities().rooms.read().unwrap();
        let live = rooms
            .get(&(install, channel))
            .ok_or_else(ApiError::forbidden)?
            .lock()
            .unwrap();
        let lease = live
            .leases
            .get(&caller.user)
            .filter(|lease| {
                lease.token == access
                    && lease.account_session == caller.session
                    && lease.touched.elapsed() < LEASE_LIFETIME
                    && seated(&state, channel, lease.user)
            })
            .ok_or_else(ApiError::forbidden)?;
        (
            live.installed.digest.clone(),
            (lease.user, lease.account_version, lease.account_session),
        )
    };
    verify_asset_session(&state, credential).await?;
    let pinned = digest.clone();
    let files = state
        .database()
        .read(move |db| -> ApiResult<Vec<Value>> {
            use rusqlite::OptionalExtension;
            let enabled: bool = db
                .query_row(
                    "SELECT Enabled FROM ActivityInstalls WHERE Id=?1",
                    [install],
                    |row| row.get(0),
                )
                .optional()?
                .unwrap_or(false);
            if !enabled {
                return Err(ApiError::forbidden());
            }
            let mut listed = db.prepare(
                "SELECT Path, length(Content) FROM ActivityFiles WHERE Install=?1 AND Digest=?2 ORDER BY Path",
            )?;
            let rows = listed.query_map(rusqlite::params![install, pinned], |row| {
                let path: String = row.get(0)?;
                let bytes: i64 = row.get(1)?;
                Ok(json!({"path": path, "bytes": bytes}))
            })?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
        .await?;
    Response::builder()
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, "private, no-store")
        .body(Body::from(
            json!({"digest": digest, "files": files}).to_string(),
        ))
        .map_err(ApiError::internal)
}

pub(super) async fn sandbox_sdk(Path(file): Path<String>) -> ApiResult<Response> {
    let source = match file.as_str() {
        "v1.js" => SDK,
        "media.js" => MEDIA,
        "embed-frame.js" => frame::EMBED_FRAME,
        _ => return Err(ApiError::not_found()),
    };
    let mut builder = Response::builder();
    for (name, value) in frame::SDK_HEADERS {
        builder = builder.header(name, value);
    }
    builder.body(Body::from(source)).map_err(ApiError::internal)
}

#[cfg(test)]
mod asset_response_tests {
    use super::*;

    /// Every file of a frame, whatever its type, answers ranges as the
    /// simulator does (`sdk/test/fixtures/frame-parity.json`).
    #[tokio::test]
    async fn installed_files_serve_browser_ranges() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../../sdk/test/fixtures/frame-parity.json"
        ))
        .unwrap();
        for case in fixture["ranges"]["cases"].as_array().unwrap() {
            let label = case["label"].as_str().unwrap();
            let mut headers = HeaderMap::new();
            for line in case["range"]
                .as_array()
                .cloned()
                .unwrap_or_else(|| vec![case["range"].clone()])
            {
                if let Some(line) = line.as_str() {
                    headers.append(header::RANGE, HeaderValue::from_str(line).unwrap());
                }
            }
            if let Some(since) = case["ifRange"].as_str() {
                headers.insert(header::IF_RANGE, HeaderValue::from_str(since).unwrap());
            }
            let length = case["length"].as_u64().unwrap();
            let content: Bytes = (0..length).map(|byte| byte as u8).collect();
            for content_type in ["video/mp4", "application/octet-stream", "text/html; charset=utf-8"] {
                let served = frame::Served::of(content.clone(), &frame::Wanted::of(&headers));
                let response = frame::answer(Vec::new(), content_type, served).unwrap();
                assert_eq!(response.status(), case["status"].as_u64().unwrap() as u16, "{label}");
                assert_eq!(response.headers()[header::ACCEPT_RANGES], "bytes", "{label}");
                assert_eq!(
                    response.headers().get(header::CONTENT_RANGE).map(|v| v.to_str().unwrap()),
                    case["contentRange"].as_str(),
                    "{label}"
                );
                let expected: Vec<u8> = match (case["first"].as_u64(), case["last"].as_u64()) {
                    (Some(first), Some(last)) => (first..=last).map(|byte| byte as u8).collect(),
                    _ if response.status() == StatusCode::OK => content.to_vec(),
                    _ => Vec::new(),
                };
                assert_eq!(
                    response.headers()[header::CONTENT_LENGTH],
                    expected.len().to_string(),
                    "{label}"
                );
                let body = axum::body::to_bytes(response.into_body(), 1 << 10).await.unwrap();
                assert_eq!(body.as_ref(), expected.as_slice(), "{label}");
            }
        }
    }
}
