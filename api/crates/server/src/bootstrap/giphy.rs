//! Which GIF provider the web client offers, with what it needs to use it.
//!
//! `GET /api/config/gifs` names the provider in effect (see
//! [`crate::gifs::provider`]): GIPHY with its key, which is a public
//! web-integration credential its terms want each browser to use; or a custom
//! provider by its name, its link and its attribution, which the browser asks
//! through this server, so its key and its addresses are never handed out.
//! `GET /api/config/giphy` is the older answer, kept for clients that read
//! it: GIPHY on or off, and its key only while GIPHY is the provider.
//!
//! Serving this at run time lets the operator choose the provider and turn
//! GIFs on or off in the panel, with no rebuild of the web client and no
//! restart.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;

use crate::database::DbError;
use crate::gifs::protocol::Attribution;
use crate::gifs::provider::{self, InEffect};
use crate::http::{ApiResult, json_response};
use crate::secrets::{self, ResolvedSecrets};
use crate::state::AppState;

/// The older answer: GIFs from GIPHY on or off, and the key only while on.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Giphy {
    pub enabled: bool,
    pub api_key: String,
}

impl std::fmt::Debug for Giphy {
    // The key is never printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Giphy {{ enabled: {} }}", self.enabled)
    }
}

/// GIPHY is on only while it is the provider in effect; off, its key is not
/// handed out, also while a custom provider is in effect.
pub fn resolve(in_effect: &InEffect, secrets: &ResolvedSecrets) -> Giphy {
    let enabled = matches!(in_effect, InEffect::Giphy);
    Giphy {
        enabled,
        api_key: if enabled {
            secrets.get(&secrets::GIPHY_API_KEY).expose().to_string()
        } else {
            String::new()
        },
    }
}

/// The answer of `/api/config/gifs`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gifs {
    provider: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    giphy: Option<GiphyKey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    custom: Option<CustomProvider>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GiphyKey {
    api_key: String,
}

/// What a browser knows of a custom provider: never its address, its media
/// hosts or its key.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CustomProvider {
    name: String,
    link: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    attribution: Option<Attribution>,
}

impl std::fmt::Debug for Gifs {
    // The key is never printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Gifs {{ provider: {:?} }}", self.provider)
    }
}

pub fn describe(in_effect: &InEffect, secrets: &ResolvedSecrets) -> Gifs {
    match in_effect {
        InEffect::None => Gifs {
            provider: None,
            giphy: None,
            custom: None,
        },
        InEffect::Giphy => Gifs {
            provider: Some("giphy"),
            giphy: Some(GiphyKey {
                api_key: secrets.get(&secrets::GIPHY_API_KEY).expose().to_string(),
            }),
            custom: None,
        },
        InEffect::Custom(custom) => Gifs {
            provider: Some("custom"),
            giphy: None,
            custom: Some(CustomProvider {
                name: custom.manifest.name.clone(),
                link: custom.manifest.link.clone(),
                attribution: custom.manifest.attribution.clone(),
            }),
        },
    }
}

async fn read(state: &AppState) -> Result<provider::Read, crate::http::ApiError> {
    let reading = state.clone();
    Ok(state
        .database()
        .read(move |db| -> Result<provider::Read, DbError> {
            Ok(provider::read(db, &reading.settings().secrets, reading.sealer())?)
        })
        .await?)
}

pub async fn config(State(state): State<AppState>) -> ApiResult<Response> {
    let read = read(&state).await?;
    Ok(json_response(StatusCode::OK, &resolve(&read.in_effect(), &read.secrets)))
}

pub async fn gifs(State(state): State<AppState>) -> ApiResult<Response> {
    let read = read(&state).await?;
    Ok(json_response(StatusCode::OK, &describe(&read.in_effect(), &read.secrets)))
}
