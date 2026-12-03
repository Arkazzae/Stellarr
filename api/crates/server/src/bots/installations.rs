//! The server owner's side of bots: what a server can install and what it has
//! installed (`/api/admin/bots`, `sdk/BOT-CONTRACT.md` sections 1, 3 and 4).
//!
//! Every route is the current owner's alone, as handing the server over is:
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
use super::manifest::{BotCommand, BotManifest};
use super::store::{self, App, Held};
use super::{events, hooks};
use crate::auth::{Caller, fresh};
use crate::http::{ApiError, ApiResult, Endpoints, Json, Path, json_response, no_content};
use crate::integrations::{self, Kind, Operator};
use crate::messages::field_problem;
use crate::permissions::audit::{self, AuditChange, AuditEvent};
use crate::permissions::membership::ActiveServer;
use crate::permissions::roles::Member;
use crate::permissions::visibility::{self, ChannelKind, ChannelPlace};
use crate::servers::Object;
use crate::state::AppState;
use crate::values::{Id, Timestamp};
use crate::webhooks::store::channel_name;

const UNAVAILABLE: &str = "bot-unavailable";
const INSTALLED_ELSEWHERE: &str = "bot-installed";
const VERSION_MOVED: &str = "bot-version-changed";
const OPERATOR_MOVED: &str = "bot-operator-changed";

pub fn routes() -> Endpoints {
    Endpoints::new()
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
    channel_ids: Vec<Id>,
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
/// the owner never approved.
pub(super) fn standing(
    held: &Held,
    app: &App,
    limit: Option<Timestamp>,
    channels: usize,
    now: Timestamp,
) -> &'static str {
    if held.operator_name != app.operator_name || held.operator_url != app.operator_url {
        "awaiting-operator"
    } else if limit.is_some_and(|limit| limit <= now) {
        "awaiting-revision"
    } else if channels == 0 {
        "needs-channel"
    } else {
        "active"
    }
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
            let limit = store::limit(db, &held, &app, grace)?;
            let pending = match limit {
                Some(expires_at) => {
                    let pinned = store::revision(db, app.id, &held.version)?
                        .ok_or_else(|| {
                            ApiError::internal(format!(
                                "installation {} is pinned to a revision that is gone",
                                held.id
                            ))
                        })?
                        .manifest()?;
                    Some(Pending {
                        version: app.current_version.clone(),
                        difference: difference::compare(&pinned, &current),
                        expires_at,
                    })
                }
                None => None,
            };
            Some(InstallationDto {
                id: held.id,
                state: standing(&held, &app, limit, channels.len(), now),
                channel_ids: channels,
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

/// Only the current owner of the server: holding `manageServer` is not
/// enough, and nobody who is not a member is told anything.
fn require_owner(db: &Connection, server: Id, user: Id) -> Result<(), ApiError> {
    match Member::load(db, server, user)? {
        Some(member) if member.is_owner() => Ok(()),
        _ => Err(ApiError::forbidden()),
    }
}

/// The text channels a request selects. Each has to be a text channel of this
/// server; a repeated one counts once. An empty selection is refused when
/// `required` (an installation needs a channel) and allowed otherwise (an
/// installation may be left without one).
fn selected(
    db: &Connection,
    messages: &Messages,
    server: Id,
    ids: Option<Value>,
    required: bool,
) -> Result<Vec<ChannelPlace>, ApiError> {
    let invalid = |key| field_problem("channelIds", messages, key, &[]);
    let Some(Value::Array(ids)) = ids else {
        return Err(invalid(MessageKey::BotChannelsInvalid));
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
    if required && places.is_empty() {
        return Err(invalid(MessageKey::BotChannelsRequired));
    }
    Ok(places)
}

/// What a change leaves for after its commit.
struct Done {
    entry: EntryDto,
    /// The list of revisions in use changed.
    revisions: bool,
    /// The commands of the server's channels may have changed.
    commands: bool,
    /// The interactions the change ended `invalid`, whose invokers are told.
    ended: Vec<Interaction>,
}

/// Tells the rest of the feature what changed, after the commit.
fn announce(state: &AppState, server: Id, app: Id, done: &Done) {
    hooks::tell_invokers(state, &done.ended);
    if done.revisions {
        hooks::revisions_changed(state, app);
    }
    if done.commands {
        events::commands_changed(state, &[server]);
    }
    if done.revisions || done.commands {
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
            require_owner(db, server, caller.user)?;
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
}

/// Installs the application on the server for the channels selected. The same
/// channels again answer the installation that is there; other channels are a
/// conflict, since changing them is an edit of its own.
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
            require_owner(tx, server, caller.user)?;
            let app = store::find(tx, app_id)?.ok_or_else(ApiError::not_found)?;
            let wanted = selected(tx, &messages, server, request.channel_ids, true)?;
            if let Some(held) = store::held(tx, server, app_id)? {
                let have: HashSet<Id> = store::channels(tx, held.id)?.into_iter().collect();
                let same = have.len() == wanted.len() && wanted.iter().all(|c| have.contains(&c.id));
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
                    revisions: false,
                    commands: false,
                    ended: Vec::new(),
                });
            }
            if !(app.enabled && app.paired) {
                return Err(conflict(&messages, MessageKey::BotUnavailable, &[], UNAVAILABLE));
            }
            let manifest = manifest_of(tx, &app)?;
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
            for place in &wanted {
                tx.execute(
                    "INSERT INTO \"BotInstallationChannels\" (\"InstallationId\", \"ChannelId\") VALUES (?1, ?2)",
                    params![id, place.id],
                )?;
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
                vec![AuditChange::added(
                    "channels",
                    wanted.iter().map(|place| place.name.clone()).collect(),
                )],
            )?;
            Ok(Done {
                entry: entry_of(tx, &writing, server, app)?,
                revisions: true,
                commands: true,
                ended: Vec::new(),
            })
        })
        .await?;
    announce(&state, server, app_id, &done);
    Ok(json_response(StatusCode::OK, &done.entry))
}

/// Replaces the channels the installation may answer in. An empty selection is
/// allowed: the installation stays, with no command, and waits for a channel.
/// Every channel that is left out invalidates what is pending there.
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
            require_owner(tx, server, caller.user)?;
            let app = store::find(tx, app_id)?.ok_or_else(ApiError::not_found)?;
            let held = store::held(tx, server, app_id)?.ok_or_else(ApiError::not_found)?;
            let wanted = selected(tx, &messages, server, request.channel_ids, false)?;
            let have = store::channels(tx, held.id)?;
            let kept: HashSet<Id> = wanted.iter().map(|place| place.id).collect();
            let removed: Vec<Id> = have.iter().copied().filter(|id| !kept.contains(id)).collect();
            let added: Vec<&ChannelPlace> = wanted.iter().filter(|place| !have.contains(&place.id)).collect();
            if removed.is_empty() && added.is_empty() {
                return Ok(Done {
                    entry: entry_of(tx, &writing, server, app)?,
                    revisions: false,
                    commands: false,
                    ended: Vec::new(),
                });
            }
            let mut removed_names = Vec::new();
            let mut ended = Vec::new();
            for &channel in &removed {
                ended.extend(hooks::invalidate_pending(
                    tx,
                    hooks::Scope::Channel {
                        installation: held.id,
                        channel,
                    },
                )?);
                tx.execute(
                    "DELETE FROM \"BotInstallationChannels\" WHERE \"InstallationId\" = ?1 AND \"ChannelId\" = ?2",
                    params![held.id, channel],
                )?;
                removed_names.extend(channel_name(tx, channel)?);
            }
            for place in &added {
                tx.execute(
                    "INSERT INTO \"BotInstallationChannels\" (\"InstallationId\", \"ChannelId\") VALUES (?1, ?2)",
                    params![held.id, place.id],
                )?;
            }
            let name = manifest_of(tx, &app)?.name;
            let sentence = messages.get(MessageKey::AuditBotChannels, &[("name", &name)])?;
            let added_names: Vec<String> = added.iter().map(|place| place.name.clone()).collect();
            record(
                tx,
                server,
                caller.user,
                "bot.channels",
                sentence,
                (held.id, &name),
                vec![AuditChange {
                    field: "channels".into(),
                    added: (!added_names.is_empty()).then_some(added_names),
                    removed: (!removed_names.is_empty()).then_some(removed_names),
                    ..AuditChange::default()
                }],
            )?;
            Ok(Done {
                entry: entry_of(tx, &writing, server, app)?,
                revisions: false,
                commands: true,
                ended,
            })
        })
        .await?;
    announce(&state, server, app_id, &done);
    Ok(json_response(StatusCode::OK, &done.entry))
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
            require_owner(tx, server, caller.user)?;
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
            let (mut revisions, mut commands) = (false, false);
            if request.version.is_some() && held.version != app.current_version {
                tx.execute(
                    "UPDATE \"BotInstallations\" SET \"Version\" = ?2 WHERE \"Id\" = ?1",
                    params![held.id, app.current_version],
                )?;
                integrations::rename_author(tx, held.author, &manifest.name)?;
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
                    audit::only([AuditChange::changed(
                        "version",
                        Some(&held.version),
                        Some(&app.current_version),
                    )]),
                )?;
                (revisions, commands) = (true, true);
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
                commands = true;
            }
            Ok(Done {
                entry: entry_of(tx, &writing, server, app)?,
                revisions,
                commands,
                ended: Vec::new(),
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
            require_owner(tx, server, caller.user)?;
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
    hooks::revisions_changed(&state, app_id);
    events::commands_changed(&state, &[server]);
    state.bot_revisions_alarm().ring();
    Ok(no_content())
}
