//! Server administration of bots: what a server can install and what it has
//! installed (`/api/admin/bots`, `sdk/BOT-CONTRACT.md` sections 1, 3 and 4).
//!
//! Changes are reserved for the server owner and administrators:
//! holding `manageServer` is not enough. Installing and accepting ask for a
//! fresh second step. Each change writes the server's audit in its own
//! transaction, naming the bot and what changed and holding neither an
//! argument nor a credential, and tells the rest of the feature through
//! [`hooks`] and [`events`] once it has committed.
//!
//! Nothing stores what an installation waits for: [`standing`] works it out
//! from the installation, the application and the clock, so a setting that
//! changes or a limit that runs out needs no write.

use std::collections::HashSet;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use stellarr_messages::{MessageKey, Messages};

use super::catalog::{Party, conflict};
use super::difference::{self, Difference};
use super::interactions::Interaction;
use super::manifest::{BotCommand, BotManifest, DIRECT, MENTIONS, RESPOND};
use super::sends;
use super::store::{self, App, Held, Purpose};
use super::{events, hooks};
use crate::auth::{Caller, fresh};
use crate::http::{ApiError, ApiResult, Endpoints, Json, Path, json_response, no_content};
use crate::integrations::{self, Kind, Operator};
use crate::messages::field_problem;
use crate::permissions::audit::{self, AuditChange, AuditEvent};
use crate::permissions::membership::ActiveServer;
use crate::permissions::{authorization, membership, privileges};
use crate::permissions::visibility::{self, ChannelKind, ChannelPlace};
use crate::servers::Object;
use crate::state::AppState;
use crate::values::{Id, Timestamp};
use crate::webhooks::store::channel_name;

const NOT_READY: &str = "bot-not-ready";
const INSTALLED_ELSEWHERE: &str = "bot-installed";
const VERSION_MOVED: &str = "bot-version-changed";
const OPERATOR_MOVED: &str = "bot-operator-changed";

pub fn routes() -> Endpoints {
    Endpoints::new()
        .get("/api/bots/roster", roster)
        .authorized()
        .get("/api/admin/bots", list)
        .authorized()
        .post("/api/admin/bots/{id}/install", install)
        .json_body()
        .authorized()
        .put("/api/admin/bots/{id}/channels", edit_channels)
        .json_body()
        .authorized()
        .post("/api/admin/bots/{id}/accept", accept)
        .json_body()
        .authorized()
        .delete("/api/admin/bots/{id}", uninstall)
        .authorized()
}

/// What an application shows a server owner: the entry of the catalog as its
/// current revision describes it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AppDto {
    id: Id,
    slug: String,
    name: String,
    description: String,
    author: Party,
    operator: Party,
    version: String,
    online: bool,
    /// Whether the instance's owner has the bot enabled; a bot that is not is
    /// listed only where it is installed, and exposes no command there.
    enabled: bool,
    /// What the current revision asks for.
    permissions: Vec<String>,
    commands: Vec<BotCommand>,
}

/// What a newer revision that waits for the owner changes, and when the
/// revision the installation is on stops being supported.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Pending {
    version: String,
    difference: Difference,
    expires_at: Timestamp,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InstallationDto {
    id: Id,
    /// Where its commands work.
    channel_ids: Vec<Id>,
    /// Where it may post on its own.
    message_channel_ids: Vec<Id>,
    /// What the owner accepted that the current revision still asks for: the
    /// permissions the installation has.
    permissions: Vec<String>,
    version: String,
    operator: Party,
    state: &'static str,
    pending: Option<Pending>,
}

#[derive(Debug, Serialize)]
struct EntryDto {
    app: AppDto,
    installation: Option<InstallationDto>,
}

#[derive(Serialize)]
struct Listing {
    bots: Vec<EntryDto>,
}

/// What an installation waits for, if anything. An operator that is not the
/// accepted one comes first: it is the one that sends the arguments to somebody
/// the owner never approved. `placed` is whether it has somewhere to do what it
/// may ([`usable`]).
pub(super) fn standing(
    held: &Held,
    app: &App,
    limit: Option<Timestamp>,
    placed: bool,
    now: Timestamp,
) -> &'static str {
    if held.operator_name != app.operator_name || held.operator_url != app.operator_url {
        "awaiting-operator"
    } else if limit.is_some_and(|limit| limit <= now) {
        "awaiting-revision"
    } else if !placed {
        "needs-channel"
    } else {
        "active"
    }
}

/// Whether an installation is of use with the channels it has: those of a
/// permission it does not have count for nothing, and a bot that members write
/// to in private needs none.
fn usable(permissions: &[String], commands: &[Id], messages: &[Id]) -> bool {
    let has = |name: &str| permissions.iter().any(|held| held == name);
    has(DIRECT)
        || (!commands.is_empty() && (has(RESPOND) || has(MENTIONS)))
        || (!messages.is_empty() && has(sends::PERMISSION))
}

/// The entry of one application on one server.
fn present(
    db: &Connection,
    state: &AppState,
    app: App,
    held: Option<Held>,
    grace: Duration,
    now: Timestamp,
) -> Result<EntryDto, ApiError> {
    let current = store::current(db, &app)?.manifest()?;
    let installation = match held {
        None => None,
        Some(held) => {
            let channels = store::channels(db, held.id)?;
            let message_channels = store::message_channels(db, held.id)?;
            let limit = store::limit(db, &held, &app, grace)?;
            let pinned = pinned_manifest(db, &held)?;
            let permissions: Vec<String> = pinned
                .permissions
                .iter()
                .filter(|permission| current.may(permission))
                .cloned()
                .collect();
            let pending = limit.map(|expires_at| Pending {
                version: app.current_version.clone(),
                difference: difference::compare(&pinned, &current),
                expires_at,
            });
            let placed = usable(&permissions, &channels, &message_channels);
            Some(InstallationDto {
                id: held.id,
                state: standing(&held, &app, limit, placed, now),
                channel_ids: channels,
                message_channel_ids: message_channels,
                permissions,
                version: held.version,
                operator: Party {
                    name: held.operator_name,
                    url: held.operator_url,
                },
                pending,
            })
        }
    };
    Ok(EntryDto {
        app: AppDto {
            id: app.id,
            slug: app.slug,
            name: current.name,
            description: current.description,
            author: Party {
                name: current.author.name,
                url: current.author.url,
            },
            operator: Party {
                name: app.operator_name,
                url: app.operator_url,
            },
            version: app.current_version,
            online: hooks::is_online(state, app.id),
            enabled: app.enabled,
            permissions: current.permissions,
            commands: current.commands,
        },
        installation,
    })
}

/// The entry of the application on the server, after a change.
fn entry_of(
    db: &Connection,
    state: &AppState,
    server: Id,
    app: App,
) -> Result<EntryDto, ApiError> {
    let held = store::held(db, server, app.id)?;
    present(db, state, app, held, store::grace(db)?, Timestamp::now())
}

/// A roster entry grants no command, channel visibility or membership.
/// Only the public identity of the installed revision and worker presence
/// go to members, independently of the channels they can see.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RosterBot {
    author_id: Id,
    name: String,
    slug: String,
    online: bool,
}

async fn roster(
    State(state): State<AppState>,
    caller: Caller,
    ActiveServer(server): ActiveServer,
) -> ApiResult<Response> {
    let reading = state.clone();
    let bots = state
        .database()
        .read(move |db| -> Result<Vec<RosterBot>, ApiError> {
            if !membership::is_member(db, server, caller.user)? {
                return Err(ApiError::forbidden());
            }
            let mut query = db.prepare(
                r#"SELECT i."AuthorId", u."DisplayName", a."Slug", a."Id", a."IsEnabled"
                   FROM "BotInstallations" i
                   JOIN "BotApps" a ON a."Id" = i."AppId"
                   JOIN "Users" u ON u."Id" = i."AuthorId"
                   WHERE i."ServerId" = ?1 ORDER BY u."DisplayName", a."Slug""#,
            )?;
            let bots = query.query_map([server], |row| {
                Ok(RosterBot {
                    author_id: row.get(0)?,
                    name: row.get(1)?,
                    slug: row.get(2)?,
                    online: row.get::<_, bool>(4)? && hooks::is_online(&reading, row.get(3)?),
                })
            })?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(bots)
        })
        .await?;
    Ok(json_response(StatusCode::OK, &bots))
}

/// Owners have every server privilege. A role with only manageServer
/// cannot grant a worker access to messages.
fn require_admin(db: &Connection, server: Id, user: Id) -> Result<(), ApiError> {
    if authorization::server_wide(db, user, server)? & privileges::ADMINISTRATOR == 0 {
        return Err(ApiError::forbidden());
    }
    Ok(())
}

/// The field of a request that selects the channels for `purpose`.
fn field(purpose: Purpose) -> &'static str {
    match purpose {
        Purpose::Commands => "channelIds",
        Purpose::Messages => "messageChannelIds",
    }
}

/// Whether the manifest asks for a permission the channels for `purpose` are of
/// use to. Those chosen for commands are where members can call the bot, so a
/// mention counts as much as a command.
fn has_use(manifest: &BotManifest, purpose: Purpose) -> bool {
    match purpose {
        Purpose::Commands => manifest.callable(),
        Purpose::Messages => manifest.may(sends::PERMISSION),
    }
}

/// The text channels a request selects for `purpose`, none when it does not
/// say. Each has to be a text channel of this server; a repeated one counts
/// once. A bot whose `manifest` does not ask for the permission gets no channel
/// for it.
fn selected(
    db: &Connection,
    messages: &Messages,
    server: Id,
    manifest: &BotManifest,
    purpose: Purpose,
    ids: Option<Value>,
) -> Result<Option<Vec<ChannelPlace>>, ApiError> {
    let invalid = |key| field_problem(field(purpose), messages, key, &[]);
    let ids = match ids {
        None => return Ok(None),
        Some(Value::Array(ids)) => ids,
        Some(_) => return Err(invalid(MessageKey::BotChannelsInvalid)),
    };
    let mut places: Vec<ChannelPlace> = Vec::new();
    for id in ids {
        let place = id
            .as_str()
            .and_then(Id::parse)
            .map(|id| visibility::place(db, id, Some(server), Some(ChannelKind::Text), None))
            .transpose()?
            .flatten()
            .ok_or_else(|| invalid(MessageKey::BotChannelsInvalid))?;
        if !places.iter().any(|known| known.id == place.id) {
            places.push(place);
        }
    }
    if !places.is_empty() && !has_use(manifest, purpose) {
        return Err(invalid(MessageKey::BotChannelsUnused));
    }
    if purpose == Purpose::Messages && places.len() > sends::MAX_CHANNELS {
        return Err(field_problem(
            field(purpose),
            messages,
            MessageKey::BotMessageChannelsTooMany,
            &[("max", &sends::MAX_CHANNELS)],
        ));
    }
    Ok(Some(places))
}

/// What a change leaves for after its commit.
struct Done {
    entry: EntryDto,
    /// The revisions in use, or where the bot may post, changed: its worker is
    /// told.
    worker: bool,
    /// The commands of the server's channels may have changed.
    commands: bool,
    /// The interactions the change ended `invalid`, whose invokers are told.
    ended: Vec<Interaction>,
}

/// Tells the rest of the feature what changed, after the commit.
fn announce(state: &AppState, server: Id, app: Id, done: &Done) {
    hooks::tell_invokers(state, &done.ended);
    if done.worker {
        hooks::installations_changed(state, app);
    }
    if done.commands {
        events::grants_changed(state, &[server]);
    }
    if done.worker || done.commands {
        state.bot_revisions_alarm().ring();
    }
}

/// The line of the server's audit for a change, in the transaction of the
/// change. It names the bot and the installation and holds no argument and no
/// credential.
fn record(
    db: &Connection,
    server: Id,
    actor: Id,
    action: &'static str,
    sentence: String,
    (installation, name): (Id, &str),
    changes: Vec<AuditChange>,
) -> Result<(), ApiError> {
    audit::record(
        db,
        server,
        actor,
        &AuditEvent {
            action: action.into(),
            sentence,
            target_type: Some("bot".into()),
            target_id: Some(installation),
            target_name: Some(name.to_string()),
            changes,
        },
    )?;
    Ok(())
}

fn manifest_of(db: &Connection, app: &App) -> Result<BotManifest, ApiError> {
    store::current(db, app)?.manifest()
}

/// The manifest of the revision the owner accepted.
fn pinned_manifest(db: &Connection, held: &Held) -> Result<BotManifest, ApiError> {
    store::revision(db, held.app, &held.version)?
        .ok_or_else(|| {
            ApiError::internal(format!(
                "installation {} is pinned to a revision that is gone",
                held.id
            ))
        })?
        .manifest()
}

/// What this server can install, and what it has installed. An application is
/// offered while it is enabled and paired; one that is installed stays listed
/// in whatever state it is in.
async fn list(
    State(state): State<AppState>,
    caller: Caller,
    ActiveServer(server): ActiveServer,
) -> ApiResult<Response> {
    let reading = state.clone();
    let bots = state
        .database()
        .read(move |db| -> Result<Vec<EntryDto>, ApiError> {
            require_admin(db, server, caller.user)?;
            let installed = store::held_on(db, server)?;
            let grace = store::grace(db)?;
            let now = Timestamp::now();
            let mut bots = Vec::new();
            for app in store::list(db)? {
                let held = installed.iter().find(|held| held.app == app.id).cloned();
                if held.is_none() && !(app.enabled && app.paired) {
                    continue;
                }
                bots.push(present(db, &reading, app, held, grace, now)?);
            }
            Ok(bots)
        })
        .await?;
    Ok(json_response(StatusCode::OK, &Listing { bots }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    channel_ids: Option<Value>,
    /// Clients from before bots could post do not send it.
    message_channel_ids: Option<Value>,
}

/// Installs the application on the server for the channels selected: those its
/// commands work in and, apart from them, those it may post in on its own. It
/// takes at least one of either, unless members can write to the bot in private,
/// which needs none. The same channels again answer the
/// installation that is there; other channels are a conflict, since changing
/// them is an edit of its own.
async fn install(
    State(state): State<AppState>,
    caller: Caller,
    ActiveServer(server): ActiveServer,
    Path(app_id): Path<Id>,
    request: Option<Json<Object<Selection>>>,
) -> ApiResult<Response> {
    fresh::require(&state, caller, None).await?;
    let Some(Json(Object(request))) = request else {
        return Err(ApiError::bad_request());
    };
    let _turn = state.mutation_gate().enter().await;
    let messages = *state.messages();
    let writing = state.clone();
    let done = state
        .database()
        .write(move |tx| -> Result<Done, ApiError> {
            require_admin(tx, server, caller.user)?;
            let app = store::find(tx, app_id)?.ok_or_else(ApiError::not_found)?;
            let manifest = manifest_of(tx, &app)?;
            let needs_none = manifest.may(DIRECT);
            let select = |purpose, ids| selected(tx, &messages, server, &manifest, purpose, ids);
            let commands = select(Purpose::Commands, request.channel_ids)?;
            let posts = select(Purpose::Messages, request.message_channel_ids)?;
            if commands.is_none() && posts.is_none() && !needs_none {
                return Err(field_problem("channelIds", &messages, MessageKey::BotChannelsInvalid, &[]));
            }
            let wanted = [
                (Purpose::Commands, commands.unwrap_or_default()),
                (Purpose::Messages, posts.unwrap_or_default()),
            ];
            if wanted.iter().all(|(_, places)| places.is_empty()) && !needs_none {
                let purpose = if manifest.callable() { Purpose::Commands } else { Purpose::Messages };
                return Err(field_problem(field(purpose), &messages, MessageKey::BotChannelsRequired, &[]));
            }
            if let Some(held) = store::held(tx, server, app_id)? {
                let mut same = true;
                for (purpose, places) in &wanted {
                    let have: HashSet<Id> =
                        store::channels_for(tx, held.id, *purpose)?.into_iter().collect();
                    same &= have.len() == places.len() && places.iter().all(|c| have.contains(&c.id));
                }
                if !same {
                    return Err(conflict(
                        &messages,
                        MessageKey::BotInstalledElsewhere,
                        &[],
                        INSTALLED_ELSEWHERE,
                    ));
                }
                return Ok(Done {
                    entry: entry_of(tx, &writing, server, app)?,
                    worker: false,
                    commands: false,
                    ended: Vec::new(),
                });
            }
            if !(app.enabled && app.paired) {
                return Err(conflict(&messages, MessageKey::BotUnavailable, &[], NOT_READY));
            }
            let id = Id::random();
            let mut key = [0u8; 32];
            aws_lc_rs::rand::fill(&mut key).expect("the system random number generator failed");
            let author = integrations::create_author(tx, Kind::Bot, server, id, &manifest.name)?;
            integrations::describe_author(
                tx,
                author,
                &app.slug,
                &Operator {
                    name: app.operator_name.clone(),
                    url: app.operator_url.clone(),
                },
            )?;
            tx.execute(
                "INSERT INTO \"BotInstallations\" (\"Id\", \"ServerId\", \"AppId\", \"AuthorId\", \"Version\", \"OperatorName\",
                    \"OperatorUrl\", \"ActorKey\", \"InstalledById\", \"CreatedAt\")
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    id,
                    server,
                    app_id,
                    author,
                    app.current_version,
                    app.operator_name,
                    app.operator_url,
                    key.to_vec(),
                    caller.user,
                    Timestamp::now()
                ],
            )?;
            let mut changes = Vec::new();
            for (purpose, places) in &wanted {
                for place in places {
                    store::add_channel(tx, id, *purpose, place.id)?;
                }
                if !places.is_empty() {
                    let names = places.iter().map(|place| place.name.clone()).collect();
                    changes.push(AuditChange::added(audited(*purpose), names));
                }
            }
            let sentence = messages.get(
                MessageKey::AuditBotInstalled,
                &[("name", &manifest.name), ("version", &app.current_version)],
            )?;
            record(
                tx,
                server,
                caller.user,
                "bot.install",
                sentence,
                (id, &manifest.name),
                changes,
            )?;
            Ok(Done {
                entry: entry_of(tx, &writing, server, app)?,
                worker: true,
                commands: true,
                ended: Vec::new(),
            })
        })
        .await?;
    announce(&state, server, app_id, &done);
    Ok(json_response(StatusCode::OK, &done.entry))
}

/// Replaces the channels the installation may answer in, those it may post in
/// on its own, or both; a list the request does not name stays as it is, so
/// that a client from before bots could post changes only what it shows. An
/// empty selection is allowed: the installation stays, with no command or
/// nowhere to post, and waits for a channel when it has none at all. Every
/// channel that is left out of the first invalidates what is pending there.
async fn edit_channels(
    State(state): State<AppState>,
    caller: Caller,
    ActiveServer(server): ActiveServer,
    Path(app_id): Path<Id>,
    request: Option<Json<Object<Selection>>>,
) -> ApiResult<Response> {
    let Some(Json(Object(request))) = request else {
        return Err(ApiError::bad_request());
    };
    let _turn = state.mutation_gate().enter().await;
    let messages = *state.messages();
    let writing = state.clone();
    let done = state
        .database()
        .write(move |tx| -> Result<Done, ApiError> {
            require_admin(tx, server, caller.user)?;
            let app = store::find(tx, app_id)?.ok_or_else(ApiError::not_found)?;
            let held = store::held(tx, server, app_id)?.ok_or_else(ApiError::not_found)?;
            let pinned = pinned_manifest(tx, &held)?;
            let select = |purpose, ids| selected(tx, &messages, server, &pinned, purpose, ids);
            let commands = select(Purpose::Commands, request.channel_ids)?;
            let posts = select(Purpose::Messages, request.message_channel_ids)?;
            if commands.is_none() && posts.is_none() {
                return Err(field_problem("channelIds", &messages, MessageKey::BotChannelsInvalid, &[]));
            }
            let mut ended = Vec::new();
            let mut changes = Vec::new();
            let mut changed = |purpose, wanted| -> Result<bool, ApiError> {
                let Some(change) = replace(tx, &held, purpose, wanted, &mut ended)? else {
                    return Ok(false);
                };
                changes.push(change);
                Ok(true)
            };
            let commands = changed(Purpose::Commands, commands)?;
            let worker = changed(Purpose::Messages, posts)?;
            if changes.is_empty() {
                return Ok(Done {
                    entry: entry_of(tx, &writing, server, app)?,
                    worker,
                    commands,
                    ended,
                });
            }
            let name = manifest_of(tx, &app)?.name;
            let sentence = messages.get(MessageKey::AuditBotChannels, &[("name", &name)])?;
            record(
                tx,
                server,
                caller.user,
                "bot.channels",
                sentence,
                (held.id, &name),
                changes,
            )?;
            Ok(Done {
                entry: entry_of(tx, &writing, server, app)?,
                worker,
                commands,
                ended,
            })
        })
        .await?;
    announce(&state, server, app_id, &done);
    Ok(json_response(StatusCode::OK, &done.entry))
}

/// What the audit calls the channels for `purpose`.
fn audited(purpose: Purpose) -> &'static str {
    match purpose {
        Purpose::Commands => "channels",
        Purpose::Messages => "messageChannels",
    }
}

/// Makes `wanted` the installation's channels for `purpose` and answers the
/// line of the audit for it: none when `wanted` is not given or is what is
/// there. What is pending in a channel that commands no longer work in ends,
/// and joins `ended`.
fn replace(
    tx: &Connection,
    held: &Held,
    purpose: Purpose,
    wanted: Option<Vec<ChannelPlace>>,
    ended: &mut Vec<Interaction>,
) -> Result<Option<AuditChange>, ApiError> {
    let Some(wanted) = wanted else {
        return Ok(None);
    };
    let have = store::channels_for(tx, held.id, purpose)?;
    let kept: HashSet<Id> = wanted.iter().map(|place| place.id).collect();
    let gone: Vec<Id> = have.iter().copied().filter(|id| !kept.contains(id)).collect();
    let new: Vec<&ChannelPlace> = wanted.iter().filter(|place| !have.contains(&place.id)).collect();
    if gone.is_empty() && new.is_empty() {
        return Ok(None);
    }
    let mut removed = Vec::new();
    for channel in gone {
        if purpose == Purpose::Commands {
            ended.extend(hooks::invalidate_pending(
                tx,
                hooks::Scope::Channel {
                    installation: held.id,
                    channel,
                },
            )?);
        }
        store::remove_channel(tx, held.id, purpose, channel)?;
        removed.extend(channel_name(tx, channel)?);
    }
    for place in &new {
        store::add_channel(tx, held.id, purpose, place.id)?;
    }
    let added: Vec<String> = new.iter().map(|place| place.name.clone()).collect();
    Ok(Some(AuditChange {
        field: audited(purpose).into(),
        added: (!added.is_empty()).then_some(added),
        removed: (!removed.is_empty()).then_some(removed),
        ..AuditChange::default()
    }))
}

#[derive(Debug, Deserialize)]
pub struct Named {
    name: String,
    url: String,
}

#[derive(Debug, Deserialize)]
pub struct Acceptance {
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    operator: Option<Named>,
}

/// Accepts what the owner was shown: the current revision, the operator the
/// catalog records, or both. Either is refused as a conflict when it is no
/// longer what is current, so an owner never accepts what they did not see.
///
/// A revision that no longer asks for a permission takes the channels chosen
/// for it along, so that a later one that asks again starts with none.
async fn accept(
    State(state): State<AppState>,
    caller: Caller,
    ActiveServer(server): ActiveServer,
    Path(app_id): Path<Id>,
    request: Option<Json<Object<Acceptance>>>,
) -> ApiResult<Response> {
    fresh::require(&state, caller, None).await?;
    let Some(Json(Object(request))) = request else {
        return Err(ApiError::bad_request());
    };
    if request.version.is_none() && request.operator.is_none() {
        return Err(ApiError::bad_request());
    }
    let _turn = state.mutation_gate().enter().await;
    let messages = *state.messages();
    let writing = state.clone();
    let done = state
        .database()
        .write(move |tx| -> Result<Done, ApiError> {
            require_admin(tx, server, caller.user)?;
            let app = store::find(tx, app_id)?.ok_or_else(ApiError::not_found)?;
            let held = store::held(tx, server, app_id)?.ok_or_else(ApiError::not_found)?;
            if request
                .version
                .as_deref()
                .is_some_and(|version| version != app.current_version)
            {
                return Err(conflict(
                    &messages,
                    MessageKey::BotVersionMoved,
                    &[("version", &app.current_version)],
                    VERSION_MOVED,
                ));
            }
            if request
                .operator
                .as_ref()
                .is_some_and(|operator| operator.name != app.operator_name || operator.url != app.operator_url)
            {
                return Err(conflict(
                    &messages,
                    MessageKey::BotOperatorMoved,
                    &[],
                    OPERATOR_MOVED,
                ));
            }
            let manifest = manifest_of(tx, &app)?;
            let (mut worker, mut commands) = (false, false);
            let mut ended = Vec::new();
            if request.version.is_some() && held.version != app.current_version {
                tx.execute(
                    "UPDATE \"BotInstallations\" SET \"Version\" = ?2 WHERE \"Id\" = ?1",
                    params![held.id, app.current_version],
                )?;
                integrations::rename_author(tx, held.author, &manifest.name)?;
                let mut changes = audit::only([AuditChange::changed(
                    "version",
                    Some(&held.version),
                    Some(&app.current_version),
                )]);
                for purpose in [Purpose::Commands, Purpose::Messages] {
                    if !has_use(&manifest, purpose) {
                        changes.extend(replace(tx, &held, purpose, Some(Vec::new()), &mut ended)?);
                    }
                }
                let sentence = messages.get(
                    MessageKey::AuditBotAccepted,
                    &[("name", &manifest.name), ("version", &app.current_version)],
                )?;
                record(
                    tx,
                    server,
                    caller.user,
                    "bot.accept",
                    sentence,
                    (held.id, &manifest.name),
                    changes,
                )?;
                (worker, commands) = (true, true);
            }
            if request.operator.is_some()
                && (held.operator_name != app.operator_name || held.operator_url != app.operator_url)
            {
                tx.execute(
                    "UPDATE \"BotInstallations\" SET \"OperatorName\" = ?2, \"OperatorUrl\" = ?3 WHERE \"Id\" = ?1",
                    params![held.id, app.operator_name, app.operator_url],
                )?;
                integrations::describe_author(
                    tx,
                    held.author,
                    &app.slug,
                    &Operator {
                        name: app.operator_name.clone(),
                        url: app.operator_url.clone(),
                    },
                )?;
                let sentence = messages.get(
                    MessageKey::AuditBotOperatorAccepted,
                    &[("name", &manifest.name), ("operator", &app.operator_name)],
                )?;
                record(
                    tx,
                    server,
                    caller.user,
                    "bot.operator",
                    sentence,
                    (held.id, &manifest.name),
                    audit::only([AuditChange::changed(
                        "operator",
                        Some(&held.operator_name),
                        Some(&app.operator_name),
                    )]),
                )?;
                (worker, commands) = (true, true);
            }
            Ok(Done {
                entry: entry_of(tx, &writing, server, app)?,
                worker,
                commands,
                ended,
            })
        })
        .await?;
    announce(&state, server, app_id, &done);
    Ok(json_response(StatusCode::OK, &done.entry))
}

/// Takes the bot off the server: what is pending is invalidated, the channels
/// go with the installation, and its author row is retired (it stays for the
/// messages it wrote). A reinstall is a new installation with a new author row.
async fn uninstall(
    State(state): State<AppState>,
    caller: Caller,
    ActiveServer(server): ActiveServer,
    Path(app_id): Path<Id>,
) -> ApiResult<Response> {
    let _turn = state.mutation_gate().enter().await;
    let messages = *state.messages();
    let ended = state
        .database()
        .write(move |tx| -> Result<Vec<Interaction>, ApiError> {
            require_admin(tx, server, caller.user)?;
            let app = store::find(tx, app_id)?.ok_or_else(ApiError::not_found)?;
            let held = store::held(tx, server, app_id)?.ok_or_else(ApiError::not_found)?;
            let name = manifest_of(tx, &app)?.name;
            let ended = hooks::invalidate_pending(tx, hooks::Scope::Installation(held.id))?;
            tx.execute("DELETE FROM \"BotInstallations\" WHERE \"Id\" = ?1", [held.id])?;
            integrations::retire_author(tx, held.author)?;
            let sentence = messages.get(MessageKey::AuditBotUninstalled, &[("name", &name)])?;
            record(
                tx,
                server,
                caller.user,
                "bot.uninstall",
                sentence,
                (held.id, &name),
                Vec::new(),
            )?;
            Ok(ended)
        })
        .await?;
    hooks::tell_invokers(&state, &ended);
    hooks::installations_changed(&state, app_id);
    events::grants_changed(&state, &[server]);
    state.bot_revisions_alarm().ring();
    Ok(no_content())
}
