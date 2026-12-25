//! The instance owner's side of bots: the catalog in Cockpit
//! (`/api/cockpit/bots`, `sdk/BOT-CONTRACT.md` sections 2 and 3).
//!
//! Every change asks for a fresh second step and writes a line to the audit of
//! the instance's own server (`panel::record`), naming the bot and what was
//! done and never a credential. The two reads, the list and the review of a
//! manifest, ask for the owner alone. A credential is answered once, by the
//! route that made it, and only its hash is kept.
//!
//! What a change does beyond the database is done through [`hooks`] (a live
//! connection, the pending interactions, the list of revisions in use) and
//! [`events`], after the change has committed.

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use stellarr_messages::{MessageKey, Messages};

use super::difference::{self, Difference};
use super::interactions::Interaction;
use super::manifest::{self, BotCommand, BotManifest, NAME_BYTES};
use super::store::{self, Entry};
use super::{events, hooks};
use crate::activities::author_url;
use crate::auth::{Caller, tokens};
use crate::http::{ApiError, ApiResult, Endpoints, Path, Problem, json_response};
use crate::http::{created, no_content, no_store};
use crate::integrations;
use crate::messages::field_problem;
use crate::panel::{self, FreshInstanceOwner, bind_then_gate};
use crate::permissions::membership::InstanceOwner;
use crate::state::AppState;
use crate::values::{Id, Timestamp};

const SLUG_TAKEN: &str = "bot-exists";
const SLUG_MISMATCH: &str = "bot-slug-mismatch";
const DIGEST_CHANGED: &str = "bot-digest-mismatch";
const NOT_HIGHER: &str = "bot-version-not-higher";

/// 4401: the credential is no longer valid, and the operator needs a new one.
const CREDENTIAL_ENDED: u16 = 4401;
/// 4403: the application is disabled.
const DISABLED: u16 = 4403;

pub fn routes() -> Endpoints {
    Endpoints::new()
        .get("/api/cockpit/bots", list)
        .authorized()
        .post("/api/cockpit/bots/review", review)
        .json_body()
        .authorized()
        .post("/api/cockpit/bots", admit)
        .json_body()
        .authorized()
        .post("/api/cockpit/bots/{id}/revisions", approve)
        .json_body()
        .authorized()
        .patch("/api/cockpit/bots/{id}", edit)
        .json_body()
        .authorized()
        .post("/api/cockpit/bots/{id}/credential", rotate)
        .authorized()
        .delete("/api/cockpit/bots/{id}", remove)
        .authorized()
}

/// A name and an address: of the author, or of the operator.
#[derive(Debug, Serialize)]
pub(super) struct Party {
    pub(super) name: String,
    pub(super) url: String,
}

/// An entry of the catalog as Cockpit shows it. It has no credential.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Bot {
    id: Id,
    slug: String,
    name: String,
    description: String,
    author: Party,
    operator: Party,
    version: String,
    enabled: bool,
    paired: bool,
    online: bool,
    answering: bool,
    installations: i64,
    permissions: Vec<String>,
    commands: Vec<BotCommand>,
}

fn bot(state: &AppState, entry: Entry) -> Bot {
    let Entry {
        app,
        manifest,
        installations,
    } = entry;
    Bot {
        id: app.id,
        slug: app.slug,
        name: manifest.name,
        description: manifest.description,
        author: Party {
            name: manifest.author.name,
            url: manifest.author.url,
        },
        operator: Party {
            name: app.operator_name,
            url: app.operator_url,
        },
        version: app.current_version,
        enabled: app.enabled,
        paired: app.paired,
        online: hooks::is_online(state, app.id),
        answering: hooks::is_answering(state, app.id),
        installations,
        permissions: manifest.permissions,
        commands: manifest.commands,
    }
}

/// A conflict with its code and its title in the instance's language.
pub(super) fn conflict(
    messages: &Messages,
    key: MessageKey,
    values: &[(&str, stellarr_messages::Value<'_>)],
    code: &str,
) -> ApiError {
    match messages.get(key, values) {
        Ok(title) => Problem::new(StatusCode::CONFLICT)
            .title(title)
            .with("code", code)
            .into(),
        Err(error) => error.into(),
    }
}

/// The operator as a request names it.
#[derive(Debug, Deserialize)]
struct OperatorInput {
    name: String,
    url: String,
}

/// The operator an owner records: a name that is not blank, of at most 64
/// UTF-8 bytes and without a control character, and an address by the rule of
/// the manifest's `author.url`. The name is kept as it is trimmed.
fn valid_operator(messages: &Messages, input: OperatorInput) -> Result<(String, String), ApiError> {
    let name = input.name.trim();
    if name.is_empty() || name.len() > NAME_BYTES || name.chars().any(char::is_control) {
        return Err(field_problem(
            "operator.name",
            messages,
            MessageKey::BotOperatorNameInvalid,
            &[("max", &NAME_BYTES)],
        ));
    }
    if !author_url(&input.url) {
        return Err(field_problem(
            "operator.url",
            messages,
            MessageKey::BotOperatorUrlInvalid,
            &[],
        ));
    }
    Ok((name.to_string(), input.url))
}

/// The catalog.
async fn list(State(state): State<AppState>, _: InstanceOwner) -> ApiResult<Response> {
    let entries = state
        .database()
        .read(|db| -> Result<Vec<Entry>, ApiError> {
            store::list(db)?
                .into_iter()
                .map(|app| store::entry(db, app))
                .collect()
        })
        .await?;
    let bots: Vec<Bot> = entries.into_iter().map(|entry| bot(&state, entry)).collect();
    Ok(json_response(StatusCode::OK, &Bots { bots }))
}

#[derive(Serialize)]
struct Bots {
    bots: Vec<Bot>,
}

#[derive(Debug, Deserialize)]
struct Submitted {
    manifest: String,
}

#[derive(Serialize)]
struct Existing {
    id: Id,
    version: String,
    difference: Difference,
}

#[derive(Serialize)]
struct Reviewed {
    manifest: BotManifest,
    digest: String,
    existing: Option<Existing>,
}

/// Reads a manifest and says what it is, and what it would change when its
/// slug is already in the catalog, against the revision approved. Stores
/// nothing.
async fn review(State(state): State<AppState>, request: Request) -> ApiResult<Response> {
    let input = bind_then_gate::<Submitted>(&state, request, false)
        .await?
        .body
        .ok_or_else(ApiError::bad_request)?;
    let manifest = manifest::parse(input.manifest.as_bytes())?;
    let digest = manifest::digest(input.manifest.as_bytes());
    let slug = manifest.id.clone();
    let compared = manifest.clone();
    let existing = state
        .database()
        .read(move |db| -> Result<Option<Existing>, ApiError> {
            let Some(app) = store::find_by_slug(db, &slug)? else {
                return Ok(None);
            };
            let approved = store::current(db, &app)?.manifest()?;
            Ok(Some(Existing {
                id: app.id,
                version: app.current_version,
                difference: difference::compare(&approved, &compared),
            }))
        })
        .await?;
    Ok(json_response(
        StatusCode::OK,
        &Reviewed {
            manifest,
            digest,
            existing,
        },
    ))
}

#[derive(Debug, Deserialize)]
struct Admission {
    manifest: String,
    operator: OperatorInput,
}

#[derive(Serialize)]
struct Admitted {
    bot: Bot,
    token: Option<String>,
}

/// Admits a bot: stores the application with its first revision, enabled and
/// not yet paired, and makes its credential, answered once. The same bytes for
/// a slug that is already in the catalog answer the entry again and make
/// nothing.
async fn admit(State(state): State<AppState>, request: Request) -> ApiResult<Response> {
    let panel::Bound {
        caller,
        server,
        body,
    } = bind_then_gate::<Admission>(&state, request, true).await?;
    let input = body.ok_or_else(ApiError::bad_request)?;
    let manifest = manifest::parse(input.manifest.as_bytes())?;
    let messages = *state.messages();
    let (operator_name, operator_url) = valid_operator(&messages, input.operator)?;
    let digest = manifest::digest(input.manifest.as_bytes());
    let text = input.manifest;
    let token = tokens::random(32);
    let (entry, token) = state
        .database()
        .write(move |tx| -> Result<(Entry, Option<String>), ApiError> {
            if let Some(app) = store::find_by_slug(tx, &manifest.id)? {
                if store::current(tx, &app)?.digest != digest {
                    return Err(conflict(
                        &messages,
                        MessageKey::BotSlugTaken,
                        &[("slug", &manifest.id)],
                        SLUG_TAKEN,
                    ));
                }
                return Ok((store::entry(tx, app)?, None));
            }
            let id = Id::random();
            let now = Timestamp::now();
            tx.execute(
                "INSERT INTO \"BotApps\" (\"Id\", \"Slug\", \"CurrentVersion\", \"OperatorName\", \"OperatorUrl\",
                    \"CredentialHash\", \"PairedAt\", \"IsEnabled\", \"CreatedAt\", \"UpdatedAt\")
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, 1, ?7, ?7)",
                params![
                    id,
                    manifest.id,
                    manifest.version,
                    operator_name,
                    operator_url,
                    tokens::hash(&token),
                    now
                ],
            )?;
            store::add_revision(tx, id, &manifest, &digest, &text, now)?;
            panel::record(
                tx,
                server,
                caller.user,
                messages.get(
                    MessageKey::AuditBotAdmitted,
                    &[
                        ("name", &manifest.name),
                        ("slug", &manifest.id),
                        ("version", &manifest.version),
                    ],
                )?,
            )?;
            let app = store::find(tx, id)?.ok_or_else(ApiError::not_found)?;
            Ok((store::entry(tx, app)?, Some(token)))
        })
        .await?;
    let made = token.is_some();
    let location = format!("/api/cockpit/bots/{}", entry.app.id);
    let answer = Admitted {
        bot: bot(&state, entry),
        token,
    };
    Ok(no_store(if made {
        created(location, &answer)
    } else {
        json_response(StatusCode::OK, &answer)
    }))
}


#[derive(Serialize)]
struct Approved {
    bot: Bot,
    moved: i64,
    pinned: i64,
}

/// What the transaction of an approval leaves for after the commit.
struct Approval {
    entry: Entry,
    moved: i64,
    pinned: i64,
    /// The servers with an installation, told when something changed.
    servers: Vec<Id>,
    changed: bool,
}

/// Approves a new revision of a bot. The version has to rank above the
/// approved one, the manifest has to be the bot's own, and a version that was
/// approved already has to come with the digest it was approved under. The
/// same bytes again answer the entry and change nothing.
///
/// What each installation does is decided between the revision it is pinned to
/// and the new one: a change of text, or one that only removes commands, moves
/// it to the new revision at once, and any other leaves it where its owner put
/// it. A revision that was superseded stays, for the installations pinned to
/// it and as the record of what was approved under which digest.
async fn approve(
    State(state): State<AppState>,
    Path(id): Path<Id>,
    request: Request,
) -> ApiResult<Response> {
    let panel::Bound {
        caller,
        server,
        body,
    } = bind_then_gate::<Submitted>(&state, request, true).await?;
    let input = body.ok_or_else(ApiError::bad_request)?;
    let manifest = manifest::parse(input.manifest.as_bytes())?;
    let messages = *state.messages();
    let digest = manifest::digest(input.manifest.as_bytes());
    let text = input.manifest;
    let approval = state
        .database()
        .write(move |tx| -> Result<Approval, ApiError> {
            let app = store::find(tx, id)?.ok_or_else(ApiError::not_found)?;
            if manifest.id != app.slug {
                return Err(conflict(
                    &messages,
                    MessageKey::BotSlugMismatch,
                    &[("slug", &manifest.id), ("expected", &app.slug)],
                    SLUG_MISMATCH,
                ));
            }
            let installations = store::installations(tx, id)?;
            if let Some(known) = store::revision(tx, id, &manifest.version)? {
                if known.digest != digest {
                    return Err(conflict(
                        &messages,
                        MessageKey::BotDigestChanged,
                        &[("version", &manifest.version)],
                        DIGEST_CHANGED,
                    ));
                }
                if app.current_version == manifest.version {
                    let pinned = installations
                        .iter()
                        .filter(|installation| installation.version != manifest.version)
                        .count() as i64;
                    return Ok(Approval {
                        entry: store::entry(tx, app)?,
                        moved: 0,
                        pinned,
                        servers: Vec::new(),
                        changed: false,
                    });
                }
            }
            if manifest::compare_versions(&manifest.version, &app.current_version)
                != Some(std::cmp::Ordering::Greater)
            {
                return Err(conflict(
                    &messages,
                    MessageKey::BotVersionNotHigher,
                    &[("version", &app.current_version)],
                    NOT_HIGHER,
                ));
            }
            let now = Timestamp::now();
            store::add_revision(tx, id, &manifest, &digest, &text, now)?;
            tx.execute(
                "UPDATE \"BotApps\" SET \"CurrentVersion\" = ?2, \"UpdatedAt\" = ?3 WHERE \"Id\" = ?1",
                params![id, manifest.version, now],
            )?;
            let (mut moved, mut pinned) = (0i64, 0i64);
            for installation in &installations {
                let before = store::revision(tx, id, &installation.version)?
                    .ok_or_else(|| {
                        ApiError::internal(format!(
                            "installation {} is pinned to a revision that is gone",
                            installation.id
                        ))
                    })?
                    .manifest()?;
                if difference::compare(&before, &manifest).moves_at_once() {
                    tx.execute(
                        "UPDATE \"BotInstallations\" SET \"Version\" = ?2 WHERE \"Id\" = ?1",
                        params![installation.id, manifest.version],
                    )?;
                    // The bot's name is the name of its author row, so a
                    // name the update changed follows the installations it moves.
                    if before.name != manifest.name {
                        integrations::rename_author(tx, installation.author, &manifest.name)?;
                    }
                    moved += 1;
                } else {
                    pinned += 1;
                }
            }
            panel::record(
                tx,
                server,
                caller.user,
                messages.get(
                    MessageKey::AuditBotUpdated,
                    &[
                        ("name", &manifest.name),
                        ("slug", &manifest.id),
                        ("version", &manifest.version),
                        ("moved", &moved),
                        ("pinned", &pinned),
                    ],
                )?,
            )?;
            let servers = store::servers(tx, id)?;
            let app = store::find(tx, id)?.ok_or_else(ApiError::not_found)?;
            Ok(Approval {
                entry: store::entry(tx, app)?,
                moved,
                pinned,
                servers,
                changed: true,
            })
        })
        .await?;
    if approval.changed {
        hooks::installations_changed(&state, id);
        events::commands_changed(&state, &approval.servers);
        state.bot_revisions_alarm().ring();
    }
    Ok(json_response(
        StatusCode::OK,
        &Approved {
            bot: bot(&state, approval.entry),
            moved: approval.moved,
            pinned: approval.pinned,
        },
    ))
}

#[derive(Debug, Deserialize)]
struct Edit {
    #[serde(default)]
    operator: Option<OperatorInput>,
    #[serde(default)]
    enabled: Option<bool>,
}

#[derive(Serialize)]
struct Edited {
    bot: Bot,
    token: Option<String>,
}

/// What the transaction of an edit leaves for after the commit.
struct Edits {
    entry: Entry,
    token: Option<String>,
    /// How the connection is to be closed, if it is.
    close: Option<u16>,
    servers: Vec<Id>,
    commands: bool,
    /// The interactions the edit ended `invalid`, whose invokers are told.
    ended: Vec<Interaction>,
}

/// Records another operator and/or enables or disables the bot.
///
/// Any edit of the operator's name or address is a change. It rotates the
/// credential (the old one stops working and its connection is closed), marks
/// the pending interactions invalid and answers the new token once. The
/// installations are not rewritten: each records the operator its owner
/// accepted, and waits for the new one while that differs from the app's.
/// Saying what the bot already has changes nothing and writes nothing.
async fn edit(
    State(state): State<AppState>,
    Path(id): Path<Id>,
    request: Request,
) -> ApiResult<Response> {
    let panel::Bound {
        caller,
        server,
        body,
    } = bind_then_gate::<Edit>(&state, request, true).await?;
    let input = body.ok_or_else(ApiError::bad_request)?;
    if input.operator.is_none() && input.enabled.is_none() {
        return Err(ApiError::bad_request());
    }
    let messages = *state.messages();
    let operator = input
        .operator
        .map(|operator| valid_operator(&messages, operator))
        .transpose()?;
    let wanted = input.enabled;
    let edits = state
        .database()
        .write(move |tx| -> Result<Edits, ApiError> {
            let app = store::find(tx, id)?.ok_or_else(ApiError::not_found)?;
            let name = store::current(tx, &app)?.manifest()?.name;
            let mut token = None;
            let mut close = None;
            let mut commands = false;
            let mut ended = Vec::new();
            let now = Timestamp::now();
            if let Some((operator_name, operator_url)) = operator
                && (operator_name != app.operator_name || operator_url != app.operator_url)
            {
                let fresh = tokens::random(32);
                tx.execute(
                    "UPDATE \"BotApps\" SET \"OperatorName\" = ?2, \"OperatorUrl\" = ?3, \"CredentialHash\" = ?4,
                        \"UpdatedAt\" = ?5 WHERE \"Id\" = ?1",
                    params![id, operator_name, operator_url, tokens::hash(&fresh), now],
                )?;
                ended.extend(hooks::invalidate_pending(tx, hooks::Scope::Application(id))?);
                panel::record(
                    tx,
                    server,
                    caller.user,
                    messages.get(
                        MessageKey::AuditBotOperatorChanged,
                        &[
                            ("name", &name),
                            ("slug", &app.slug),
                            ("operator", &operator_name),
                        ],
                    )?,
                )?;
                token = Some(fresh);
                close = Some(CREDENTIAL_ENDED);
                commands = true;
            }
            if let Some(enabled) = wanted
                && enabled != app.enabled
            {
                tx.execute(
                    "UPDATE \"BotApps\" SET \"IsEnabled\" = ?2, \"UpdatedAt\" = ?3 WHERE \"Id\" = ?1",
                    params![id, enabled, now],
                )?;
                if !enabled {
                    ended.extend(hooks::invalidate_pending(tx, hooks::Scope::Application(id))?);
                    close.get_or_insert(DISABLED);
                }
                let key = if enabled {
                    MessageKey::AuditBotEnabled
                } else {
                    MessageKey::AuditBotDisabled
                };
                panel::record(
                    tx,
                    server,
                    caller.user,
                    messages.get(key, &[("name", &name), ("slug", &app.slug)])?,
                )?;
                commands = true;
            }
            let servers = if commands {
                store::servers(tx, id)?
            } else {
                Vec::new()
            };
            let app = store::find(tx, id)?.ok_or_else(ApiError::not_found)?;
            Ok(Edits {
                entry: store::entry(tx, app)?,
                token,
                close,
                servers,
                commands,
                ended,
            })
        })
        .await?;
    hooks::tell_invokers(&state, &edits.ended);
    if let Some(code) = edits.close {
        hooks::close_connection(&state, id, code);
    }
    if edits.commands {
        events::commands_changed(&state, &edits.servers);
    }
    Ok(no_store(json_response(
        StatusCode::OK,
        &Edited {
            bot: bot(&state, edits.entry),
            token: edits.token,
        },
    )))
}

#[derive(Serialize)]
struct Issued {
    token: String,
}

/// Makes a new credential: the old one stops working at once, its connection
/// is closed with 4401 and the pending interactions are invalid. The new one
/// is answered once.
async fn rotate(
    State(state): State<AppState>,
    caller: Caller,
    FreshInstanceOwner(server): FreshInstanceOwner,
    Path(id): Path<Id>,
) -> ApiResult<Response> {
    let messages = *state.messages();
    let token = tokens::random(32);
    let kept = token.clone();
    let ended = state
        .database()
        .write(move |tx| -> Result<Vec<Interaction>, ApiError> {
            let app = store::find(tx, id)?.ok_or_else(ApiError::not_found)?;
            let name = store::current(tx, &app)?.manifest()?.name;
            tx.execute(
                "UPDATE \"BotApps\" SET \"CredentialHash\" = ?2, \"UpdatedAt\" = ?3 WHERE \"Id\" = ?1",
                params![id, tokens::hash(&kept), Timestamp::now()],
            )?;
            let ended = hooks::invalidate_pending(tx, hooks::Scope::Application(id))?;
            panel::record(
                tx,
                server,
                caller.user,
                messages.get(
                    MessageKey::AuditBotCredentialRotated,
                    &[("name", &name), ("slug", &app.slug)],
                )?,
            )?;
            Ok(ended)
        })
        .await?;
    hooks::tell_invokers(&state, &ended);
    hooks::close_connection(&state, id, CREDENTIAL_ENDED);
    Ok(no_store(json_response(StatusCode::OK, &Issued { token })))
}

/// Removes the bot: its credential goes with it, and so do its revisions and
/// its installations, each of which retires its author row. The connection is
/// closed with 4401.
async fn remove(
    State(state): State<AppState>,
    caller: Caller,
    FreshInstanceOwner(server): FreshInstanceOwner,
    Path(id): Path<Id>,
) -> ApiResult<Response> {
    let messages = *state.messages();
    let (servers, ended) = state
        .database()
        .write(move |tx| -> Result<(Vec<Id>, Vec<Interaction>), ApiError> {
            let app = store::find(tx, id)?.ok_or_else(ApiError::not_found)?;
            let name = store::current(tx, &app)?.manifest()?.name;
            let servers = store::servers(tx, id)?;
            let ended = hooks::invalidate_pending(tx, hooks::Scope::Application(id))?;
            for installation in store::installations(tx, id)? {
                integrations::retire_author(tx, installation.author)?;
            }
            tx.execute("DELETE FROM \"BotApps\" WHERE \"Id\" = ?1", [id])?;
            panel::record(
                tx,
                server,
                caller.user,
                messages.get(
                    MessageKey::AuditBotRemoved,
                    &[("name", &name), ("slug", &app.slug)],
                )?,
            )?;
            Ok((servers, ended))
        })
        .await?;
    hooks::tell_invokers(&state, &ended);
    state.bot_gateway().breaker().forget(id);
    hooks::close_connection(&state, id, CREDENTIAL_ENDED);
    events::commands_changed(&state, &servers);
    Ok(no_content())
}
