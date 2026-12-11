//! The instance's GIF provider in the operator's panel: choosing it by its
//! address, and checking it.
//!
//! The address is recognised once, when it is saved (see
//! [`crate::gifs::address`]): GIPHY by its host, anything else by asking it
//! for its manifest, which is validated and stored with it. Requests never
//! guess the type again. Saving takes a fresh second step, as saving the
//! offsite backup's destination does: it decides where this server sends the
//! provider's key and fetches pictures from.
//!
//! The manifest is always read without the key, at save and at check alike:
//! a key stored earlier never goes to an address the operator has only typed.
//! The key goes with the searches and look-ups of the saved provider only.
//! It belongs to that provider's origin: when the address moves to another
//! origin, or the provider stops being custom, it is removed in the same
//! transaction.

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use stellarr_messages::MessageKey;

use crate::database::DbError;
use crate::gifs::address::{self, Typed};
use crate::gifs::protocol::{self, Manifest, ManifestError};
use crate::gifs::provider::{self, Chosen, Kind};
use crate::gifs::upstream::Failure;
use crate::http::{ApiError, ApiResult, Problem, json_response};
use crate::panel;
use crate::permissions::membership::InstanceOwner;
use crate::secrets::{self, ResolvedSecrets};
use crate::state::AppState;
use crate::values::{Id, Timestamp};

/// The most bytes of a manifest that are read.
const MANIFEST_BYTES: usize = 64 * 1024;

/// The fields of the settings that describe the GIF provider (contract C1).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct GifFields {
    gifs_enabled: bool,
    gif_provider: Option<&'static str>,
    gif_provider_address: String,
    gif_provider_name: Option<String>,
    gif_provider_media_hosts: Vec<String>,
    gif_provider_key_configured: bool,
}

pub(super) fn fields(switch: Option<bool>, chosen: Option<&Chosen>, secrets: &ResolvedSecrets) -> GifFields {
    let in_effect = provider::in_effect(switch, chosen, secrets);
    let kind = provider::chosen_kind(chosen, secrets);
    let custom = chosen.filter(|chosen| chosen.kind == Kind::Custom);
    let manifest = custom.and_then(|chosen| chosen.manifest.as_ref());
    GifFields {
        gifs_enabled: in_effect.kind().is_some(),
        gif_provider: kind.map(Kind::name),
        gif_provider_address: match (kind, custom) {
            (Some(Kind::Custom), Some(chosen)) => chosen.address.clone(),
            (Some(Kind::Giphy), _) => "giphy".to_string(),
            _ => String::new(),
        },
        gif_provider_name: manifest.map(|manifest| manifest.name.clone()),
        gif_provider_media_hosts: match (custom, manifest) {
            (Some(chosen), Some(manifest)) => {
                let mut hosts: Vec<String> = address::host_of(&chosen.address).into_iter().collect();
                for host in &manifest.media_hosts {
                    if !hosts.contains(host) {
                        hosts.push(host.clone());
                    }
                }
                hosts
            }
            _ => Vec::new(),
        },
        gif_provider_key_configured: match kind {
            Some(Kind::Giphy) => secrets.get(&secrets::GIPHY_API_KEY).is_set(),
            Some(Kind::Custom) => secrets.get(&secrets::GIFS_CUSTOM_API_KEY).is_set(),
            None => false,
        },
    }
}

/// The fields as they stand in `db` for `server`.
pub(super) fn read_fields(db: &Connection, server: Id, secrets: &ResolvedSecrets) -> rusqlite::Result<GifFields> {
    let chosen = provider::load(db, server)?;
    Ok(fields(provider::switch(db, server)?, chosen.as_ref(), secrets))
}

/// A sentence for the operator about a provider that gave no valid manifest.
fn manifest_problem(state: &AppState, failure: &Probe) -> Result<ApiError, ApiError> {
    let messages = state.messages();
    let sentence = match failure {
        Probe::Locked(status) => messages.get(
            MessageKey::CockpitGifProviderManifestLocked,
            &[("reason", &format!("HTTP {status}"))],
        )?,
        Probe::Failed(Failure::KeyRefused(status)) => messages.get(
            MessageKey::CockpitGifProviderKeyRefused,
            &[("reason", &format!("HTTP {status}"))],
        )?,
        Probe::Failed(Failure::Limited) => messages.get(MessageKey::CockpitGifProviderBusy, &[])?,
        Probe::Failed(Failure::NotFound) => {
            messages.get(MessageKey::CockpitGifProviderNotAProvider, &[("reason", &"HTTP 404")])?
        }
        Probe::Failed(Failure::Unreachable(reason)) => {
            messages.get(MessageKey::CockpitGifProviderUnreachable, &[("reason", reason)])?
        }
        Probe::Failed(Failure::Unusable(reason)) => {
            messages.get(MessageKey::CockpitGifProviderNotAProvider, &[("reason", reason)])?
        }
        Probe::Manifest(ManifestError::NotAManifest) => messages.get(
            MessageKey::CockpitGifProviderNotAProvider,
            &[("reason", &ManifestError::NotAManifest.to_string())],
        )?,
        Probe::Manifest(ManifestError::Unsupported(version)) => messages.get(
            MessageKey::CockpitGifProviderUnsupported,
            &[("version", version)],
        )?,
        Probe::Manifest(ManifestError::Invalid(why)) => {
            messages.get(MessageKey::CockpitGifProviderManifestInvalid, &[("reason", why)])?
        }
    };
    Ok(Problem::new(StatusCode::BAD_GATEWAY)
        .title(sentence.clone())
        .detail(sentence)
        .into())
}

/// Why a provider gave no manifest, or failed the check.
enum Probe {
    /// The manifest asked for a key (`401`/`403`), which it is never sent.
    Locked(u16),
    Failed(Failure),
    Manifest(ManifestError),
}

/// Asks a custom provider for its manifest, without the key, and validates it.
async fn probe(state: &AppState, base: &str) -> Result<Manifest, Probe> {
    let bytes = state
        .gifs()
        .upstream()
        .api(base, "/v1/provider", None, MANIFEST_BYTES)
        .await
        .map_err(|failure| match failure {
            Failure::KeyRefused(status) => Probe::Locked(status),
            failure => Probe::Failed(failure),
        })?;
    protocol::parse_manifest(&bytes).map_err(Probe::Manifest)
}

#[derive(Deserialize)]
struct Choice {
    address: Option<String>,
}

/// `PUT /api/cockpit/integrations/gifs/provider` (contract C2).
pub(super) async fn choose(State(state): State<AppState>, request: Request) -> ApiResult<Response> {
    let panel::Bound { caller, server, body } = panel::bind_then_gate::<Choice>(&state, request, true).await?;
    let Some(Choice { address: Some(typed) }) = body else {
        return Err(ApiError::bad_request());
    };
    let messages = *state.messages();
    let Some(recognised) = address::recognise(&typed) else {
        return Err(Problem::new(StatusCode::UNPROCESSABLE_ENTITY)
            .title(messages.get(MessageKey::CockpitGifProviderAddressInvalid, &[])?)
            .into());
    };
    let before = state
        .database()
        .read(move |db| -> Result<_, DbError> { Ok(provider::load(db, server)?) })
        .await?;
    let manifest = match &recognised {
        Typed::Custom(base) => {
            match probe(&state, base).await {
                Ok(manifest) => Some(manifest),
                Err(failure) => return Err(manifest_problem(&state, &failure)?),
            }
        }
        Typed::Nothing | Typed::Giphy => None,
    };
    let writing = state.clone();
    let answer = state
        .database()
        .write(move |tx| -> Result<GifFields, ApiError> {
            // Whether the key stays was decided on what was stored; it must
            // still be.
            if provider::load(tx, server)? != before {
                return Err(ApiError::conflict());
            }
            let now = Timestamp::now();
            let was_custom = before.as_ref().filter(|chosen| chosen.kind == Kind::Custom);
            let key_stays = match (&recognised, was_custom) {
                (Typed::Custom(base), Some(chosen)) => address::same_origin(&chosen.address, base),
                (Typed::Custom(_), None) => true,
                (_, Some(_)) => false,
                (_, None) => true,
            };
            if !key_stays {
                secrets::clear(tx, &secrets::GIFS_CUSTOM_API_KEY)?;
            }
            let audit = match &recognised {
                Typed::Nothing => {
                    provider::clear(tx, server)?;
                    messages.get(MessageKey::AuditGifProviderCleared, &[])?
                }
                Typed::Giphy => {
                    provider::save(tx, server, Kind::Giphy, "giphy", None, now)?;
                    messages.get(MessageKey::AuditGifProviderSet, &[("address", &"giphy")])?
                }
                Typed::Custom(base) => {
                    provider::save(tx, server, Kind::Custom, base, manifest.as_ref(), now)?;
                    messages.get(MessageKey::AuditGifProviderSet, &[("address", base)])?
                }
            };
            panel::record(tx, server, caller.user, audit)?;
            let secrets = secrets::read(tx, &writing.settings().secrets, writing.sealer())?;
            Ok(read_fields(tx, server, &secrets)?)
        })
        .await?;
    Ok(json_response(StatusCode::OK, &answer))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Tested {
    connected: bool,
    provider: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

/// `POST /api/cockpit/integrations/gifs/test` (contract C3): tries the
/// provider chosen for the instance with its key, whether GIFs are switched
/// on or not.
pub(super) async fn test(State(state): State<AppState>, InstanceOwner(server): InstanceOwner) -> ApiResult<Response> {
    let reading = state.clone();
    let (chosen, secrets) = state
        .database()
        .read(move |db| -> Result<_, DbError> {
            Ok((
                provider::load(db, server)?,
                secrets::read(db, &reading.settings().secrets, reading.sealer())?,
            ))
        })
        .await?;
    let messages = *state.messages();
    match provider::chosen_kind(chosen.as_ref(), &secrets) {
        None => Err(Problem::new(StatusCode::CONFLICT)
            .title(messages.get(MessageKey::CockpitGifsNothingToTest, &[])?)
            .into()),
        Some(Kind::Giphy) => {
            let key = secrets.get(&secrets::GIPHY_API_KEY);
            if !key.is_set() {
                return Err(Problem::new(StatusCode::CONFLICT)
                    .title(messages.get(MessageKey::CockpitGiphyKeyMissing, &[])?)
                    .into());
            }
            super::integrations::test_giphy_key(&state, key.expose()).await?;
            Ok(json_response(
                StatusCode::OK,
                &Tested {
                    connected: true,
                    provider: "giphy",
                    name: None,
                },
            ))
        }
        Some(Kind::Custom) => {
            let chosen = chosen.expect("a custom provider is a stored one");
            let key = secrets.get(&secrets::GIFS_CUSTOM_API_KEY);
            let key = key.is_set().then(|| key.expose().to_string());
            let manifest = match probe(&state, &chosen.address).await {
                Ok(manifest) => manifest,
                Err(failure) => return Err(manifest_problem(&state, &failure)?),
            };
            // Stored afresh, unless the choice moved meanwhile.
            let fresh = manifest.clone();
            let before = chosen.clone();
            let stored = state
                .database()
                .write(move |tx| -> Result<Option<Chosen>, DbError> {
                    if provider::load(tx, server)?.as_ref() != Some(&before) {
                        return Ok(None);
                    }
                    provider::save(tx, server, Kind::Custom, &before.address, Some(&fresh), Timestamp::now())?;
                    Ok(provider::load(tx, server)?)
                })
                .await?
                .ok_or_else(ApiError::conflict)?;
            let origin = protocol::Origin::new(&stored.address, &manifest)
                .ok_or_else(|| ApiError::internal("a stored address does not parse"))?;
            let page = state
                .gifs()
                .upstream()
                .api(&stored.address, "/v1/search?offset=0&limit=1", key.as_deref(), 1024 * 1024)
                .await;
            let failure = match page {
                Ok(bytes) if protocol::read_page(&origin, &bytes, 0).is_some() => None,
                Ok(_) => Some(Probe::Failed(Failure::Unusable("the search did not answer with a page".into()))),
                Err(Failure::NotFound) => Some(Probe::Failed(Failure::Unusable("the search answered HTTP 404".into()))),
                Err(failure) => Some(Probe::Failed(failure)),
            };
            if let Some(failure) = failure {
                return Err(manifest_problem(&state, &failure)?);
            }
            Ok(json_response(
                StatusCode::OK,
                &Tested {
                    connected: true,
                    provider: "custom",
                    name: Some(manifest.name),
                },
            ))
        }
    }
}
