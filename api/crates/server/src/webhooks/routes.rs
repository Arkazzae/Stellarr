//! The five routes that manage webhooks. Every one is the owner's alone, and
//! refuses anybody else as handing a server over does.

use axum::Extension;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use stellarr_messages::{MessageKey, Messages};

use super::store::{self, Webhook};
use super::{LIMIT, MAX_NAME_BYTES};
use crate::auth::{Caller, fresh, tokens};
use crate::http::{ApiError, ApiResult, ClientInfo, Json, Path, Problem, json_response};
use crate::http::{created, no_content, no_store};
use crate::integrations::{self, Kind};
use crate::messages::field_problem;
use crate::permissions::audit::{self, AuditChange, AuditEvent};
use crate::permissions::membership::ActiveServer;
use crate::permissions::roles::Member;
use crate::permissions::visibility::{self, ChannelKind};
use crate::servers::Object;
use crate::state::AppState;
use crate::values::{Id, Timestamp};

const DISABLED: &str = "webhooks-disabled";
const TOO_MANY: &str = "webhook-limit";

/// A webhook as the owner sees it. It has no secret and no URL: only the
/// answers to making one and to rotating it say those.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct WebhookDto {
    id: Id,
    name: String,
    channel_id: Id,
    created_at: Timestamp,
    rotated_at: Option<Timestamp>,
}

impl From<&Webhook> for WebhookDto {
    fn from(webhook: &Webhook) -> WebhookDto {
        WebhookDto {
            id: webhook.id,
            name: webhook.name.clone(),
            channel_id: webhook.channel,
            created_at: webhook.created_at,
            rotated_at: webhook.rotated_at,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Listing {
    webhooks: Vec<WebhookDto>,
    limit: i64,
    enabled: bool,
}

/// The webhook with the URL its sender posts to, answered once.
#[derive(Serialize)]
struct Issued {
    webhook: WebhookDto,
    url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Create {
    name: Option<Value>,
    channel_id: Option<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rename {
    name: Option<Value>,
}

/// Only the current owner of the server: holding `manageServer` is not
/// enough, and nobody who is not a member is told anything.
fn require_owner(db: &Connection, server: Id, user: Id) -> Result<(), ApiError> {
    match Member::load(db, server, user)? {
        Some(member) if member.is_owner() => Ok(()),
        _ => Err(ApiError::forbidden()),
    }
}

/// A conflict with its code and its title in the instance's language.
fn conflict(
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

/// The name a webhook is given: trimmed, not blank, at most
/// [`MAX_NAME_BYTES`] bytes of UTF-8, with no control character (as a bot's name
/// and an operator's are).
///
/// A name that is not text is refused as a blank one is, naming the field.
fn valid_name(messages: &Messages, name: Option<Value>) -> Result<String, ApiError> {
    let name = name.as_ref().and_then(Value::as_str).map_or("", str::trim);
    if name.is_empty() || name.len() > MAX_NAME_BYTES || name.chars().any(char::is_control) {
        return Err(field_problem(
            "name",
            messages,
            MessageKey::WebhookNameInvalid,
            &[("max", &MAX_NAME_BYTES)],
        ));
    }
    Ok(name.to_string())
}

/// What the line of the audit says, and which fields it names.
struct Entry<'a> {
    action: &'static str,
    sentence: MessageKey,
    webhook: &'a Webhook,
    /// The name of the webhook's channel, a change of every entry.
    channel: Option<String>,
    changes: Vec<AuditChange>,
}

/// Writes the server's audit line for a change, in the transaction of the
/// change. It names the webhook and its channel and holds no secret.
fn record(
    db: &Connection,
    messages: &Messages,
    server: Id,
    actor: Id,
    entry: Entry<'_>,
) -> Result<(), ApiError> {
    let sentence = messages.get(entry.sentence, &[("name", &entry.webhook.name)])?;
    let mut changes = entry.changes;
    if let Some(channel) = entry.channel {
        changes.push(AuditChange {
            field: "channel".into(),
            to: Some(channel),
            ..AuditChange::default()
        });
    }
    audit::record(
        db,
        server,
        actor,
        &AuditEvent {
            action: entry.action.into(),
            sentence,
            target_type: Some("webhook".into()),
            target_id: Some(entry.webhook.id),
            target_name: Some(entry.webhook.name.clone()),
            changes,
        },
    )?;
    Ok(())
}

/// The origin the URL of a webhook starts with: the instance's public one,
/// else the address this request came to, as an invite's does.
fn origin(state: &AppState, client: &ClientInfo, headers: &HeaderMap) -> String {
    let public = &state.settings().operations.public_url;
    if !public.is_empty() {
        return public.trim_end_matches('/').to_string();
    }
    let host = client.host.clone().unwrap_or_else(|| {
        headers
            .get(header::HOST)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_string()
    });
    format!("{}://{host}", client.scheme)
}

fn url(origin: &str, webhook: Id, secret: &str) -> String {
    format!("{origin}/api/webhooks/{webhook}/{secret}")
}

/// The server's webhooks, how many it may have, and whether the instance
/// lets new ones be made.
pub async fn list(
    State(state): State<AppState>,
    caller: Caller,
    ActiveServer(server): ActiveServer,
) -> ApiResult<Response> {
    let listing = state
        .database()
        .read(move |db| -> Result<Listing, ApiError> {
            require_owner(db, server, caller.user)?;
            Ok(Listing {
                webhooks: store::list(db, server)?.iter().map(WebhookDto::from).collect(),
                limit: LIMIT,
                enabled: store::enabled(db)?,
            })
        })
        .await?;
    Ok(json_response(StatusCode::OK, &listing))
}

/// Makes a webhook for a text channel of the server. The second step comes
/// first, as it does for a hand-over, so that its refusal takes precedence.
pub async fn create(
    State(state): State<AppState>,
    caller: Caller,
    ActiveServer(server): ActiveServer,
    Extension(client): Extension<ClientInfo>,
    headers: HeaderMap,
    request: Option<Json<Object<Create>>>,
) -> ApiResult<Response> {
    fresh::require(&state, caller, None).await?;
    let Some(Json(Object(request))) = request else {
        return Err(ApiError::bad_request());
    };
    let origin = origin(&state, &client, &headers);
    let _turn = state.mutation_gate().enter().await;
    let messages = *state.messages();
    let issued = state
        .database()
        .write(move |tx| -> Result<Issued, ApiError> {
            require_owner(tx, server, caller.user)?;
            let name = valid_name(&messages, request.name)?;
            let channel = request
                .channel_id
                .as_ref()
                .and_then(Value::as_str)
                .and_then(Id::parse)
                .map(|id| visibility::place(tx, id, Some(server), Some(ChannelKind::Text), None))
                .transpose()?
                .flatten()
                .ok_or_else(|| {
                    field_problem("channelId", &messages, MessageKey::WebhookChannelInvalid, &[])
                })?;
            if !store::enabled(tx)? {
                return Err(conflict(&messages, MessageKey::WebhooksDisabled, &[], DISABLED));
            }
            if store::count(tx, server)? >= LIMIT {
                return Err(conflict(
                    &messages,
                    MessageKey::WebhookLimit,
                    &[("max", &LIMIT)],
                    TOO_MANY,
                ));
            }
            let id = Id::random();
            let secret = tokens::random(32);
            let author = integrations::create_author(tx, Kind::Webhook, server, id, &name)?;
            let now = Timestamp::now();
            tx.execute(
                "INSERT INTO \"Webhooks\" (\"Id\", \"ServerId\", \"ChannelId\", \"AuthorId\", \"Name\", \"SecretHash\", \"CreatedById\", \"CreatedAt\", \"RotatedAt\")
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL)",
                params![id, server, channel.id, author, name, tokens::hash(&secret), caller.user, now],
            )?;
            let webhook = Webhook {
                id,
                server,
                channel: channel.id,
                author,
                name: name.clone(),
                secret_hash: String::new(),
                created_by: caller.user,
                created_at: now,
                rotated_at: None,
            };
            record(
                tx,
                &messages,
                server,
                caller.user,
                Entry {
                    action: "webhook.create",
                    sentence: MessageKey::AuditWebhookCreated,
                    webhook: &webhook,
                    channel: Some(channel.name),
                    changes: vec![AuditChange {
                        field: "name".into(),
                        to: Some(name),
                        ..AuditChange::default()
                    }],
                },
            )?;
            Ok(Issued {
                webhook: WebhookDto::from(&webhook),
                url: url(&origin, id, &secret),
            })
        })
        .await?;
    let location = format!("/api/admin/webhooks/{}", issued.webhook.id);
    Ok(no_store(created(location, &issued)))
}

/// Gives the webhook another name, and its author row too, so that what it
/// posted already shows the new one.
pub async fn rename(
    State(state): State<AppState>,
    caller: Caller,
    ActiveServer(server): ActiveServer,
    Path(id): Path<Id>,
    request: Option<Json<Object<Rename>>>,
) -> ApiResult<Response> {
    let Some(Json(Object(request))) = request else {
        return Err(ApiError::bad_request());
    };
    let _turn = state.mutation_gate().enter().await;
    let messages = *state.messages();
    let renamed = state
        .database()
        .write(move |tx| -> Result<WebhookDto, ApiError> {
            require_owner(tx, server, caller.user)?;
            let Some(mut webhook) = store::find_in(tx, server, id)? else {
                return Err(ApiError::not_found());
            };
            let name = valid_name(&messages, request.name)?;
            if name != webhook.name {
                let before = std::mem::replace(&mut webhook.name, name);
                tx.execute(
                    "UPDATE \"Webhooks\" SET \"Name\" = ?2 WHERE \"Id\" = ?1",
                    params![id, webhook.name],
                )?;
                integrations::rename_author(tx, webhook.author, &webhook.name)?;
                let channel = store::channel_name(tx, webhook.channel)?;
                let change = AuditChange::changed("name", Some(&before), Some(&webhook.name));
                record(
                    tx,
                    &messages,
                    server,
                    caller.user,
                    Entry {
                        action: "webhook.update",
                        sentence: MessageKey::AuditWebhookUpdated,
                        webhook: &webhook,
                        channel,
                        changes: audit::only([change]),
                    },
                )?;
            }
            Ok(WebhookDto::from(&webhook))
        })
        .await?;
    Ok(json_response(StatusCode::OK, &renamed))
}

/// Makes a new secret, which stops the old one working at once, and answers
/// the new URL. Asks for a fresh second step as making a webhook does.
pub async fn rotate(
    State(state): State<AppState>,
    caller: Caller,
    ActiveServer(server): ActiveServer,
    Extension(client): Extension<ClientInfo>,
    headers: HeaderMap,
    Path(id): Path<Id>,
) -> ApiResult<Response> {
    fresh::require(&state, caller, None).await?;
    let origin = origin(&state, &client, &headers);
    let _turn = state.mutation_gate().enter().await;
    let messages = *state.messages();
    let issued = state
        .database()
        .write(move |tx| -> Result<Issued, ApiError> {
            require_owner(tx, server, caller.user)?;
            let Some(mut webhook) = store::find_in(tx, server, id)? else {
                return Err(ApiError::not_found());
            };
            let secret = tokens::random(32);
            let now = Timestamp::now();
            tx.execute(
                "UPDATE \"Webhooks\" SET \"SecretHash\" = ?2, \"RotatedAt\" = ?3 WHERE \"Id\" = ?1",
                params![id, tokens::hash(&secret), now],
            )?;
            webhook.rotated_at = Some(now);
            let channel = store::channel_name(tx, webhook.channel)?;
            record(
                tx,
                &messages,
                server,
                caller.user,
                Entry {
                    action: "webhook.rotate",
                    sentence: MessageKey::AuditWebhookRotated,
                    webhook: &webhook,
                    channel,
                    changes: Vec::new(),
                },
            )?;
            Ok(Issued {
                webhook: WebhookDto::from(&webhook),
                url: url(&origin, id, &secret),
            })
        })
        .await?;
    Ok(no_store(json_response(StatusCode::OK, &issued)))
}

/// Deletes the webhook and ends its author row, which goes with it when it
/// posted nothing and stays for its messages otherwise.
pub async fn delete(
    State(state): State<AppState>,
    caller: Caller,
    ActiveServer(server): ActiveServer,
    Path(id): Path<Id>,
) -> ApiResult<Response> {
    let _turn = state.mutation_gate().enter().await;
    let messages = *state.messages();
    state
        .database()
        .write(move |tx| -> Result<(), ApiError> {
            require_owner(tx, server, caller.user)?;
            let Some(webhook) = store::find_in(tx, server, id)? else {
                return Err(ApiError::not_found());
            };
            let channel = store::channel_name(tx, webhook.channel)?;
            tx.execute("DELETE FROM \"Webhooks\" WHERE \"Id\" = ?1", [id])?;
            integrations::retire_author(tx, webhook.author)?;
            record(
                tx,
                &messages,
                server,
                caller.user,
                Entry {
                    action: "webhook.delete",
                    sentence: MessageKey::AuditWebhookDeleted,
                    webhook: &webhook,
                    channel,
                    changes: Vec::new(),
                },
            )?;
            Ok(())
        })
        .await?;
    Ok(no_content())
}
