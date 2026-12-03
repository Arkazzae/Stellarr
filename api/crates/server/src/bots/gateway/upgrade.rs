//! The HTTP upgrade at `/hubs/bots`.
//!
//! In the order of the checks:
//!
//! 1. **The address.** One that has had 30 authentications fail in the last
//!    minute is answered 429 with `Retry-After` before anything else is looked
//!    at, as `webhooks/execute.rs` does for failed lookups.
//! 2. **The WebSocket handshake.** A request that is not a valid upgrade is
//!    refused as the member hub refuses it. Nothing is counted.
//! 3. **The bearer.** No `Authorization: Bearer <token>` (one header, a token
//!    of 1 to 256 visible ASCII characters) is 401, and a failed
//!    authentication. No cookie is read, and `Origin` is ignored: a member's
//!    session gets nothing here.
//! 4. **The subprotocol.** Without `stellarr.bot.v1` the answer is 400.
//! 5. **The credential.** The application is the one whose `CredentialHash` is
//!    the hash of the token. An unknown, revoked or rotated token is let
//!    through the upgrade and closed at once with 4401, a disabled application
//!    with 4403, and both are failed authentications. Neither gets `ready`.
//!
//! Nothing here logs, stores or answers the token.

use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::header::{
    AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE, RETRY_AFTER, SEC_WEBSOCKET_PROTOCOL,
    WWW_AUTHENTICATE,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use stellarr_messages::MessageKey;
use stellarr_websocket::{self as websocket, HandshakeError};

use super::connection;
use super::lookup;
use super::{DISABLED, MAX_FRAME_BYTES, SUBPROTOCOL, UNAUTHORIZED};
use crate::auth::tokens;
use crate::http::{ApiError, ClientInfo, Problem};
use crate::state::AppState;

/// The longest token the gateway looks at. The ones the instance makes are 43
/// characters.
const MAX_TOKEN_BYTES: usize = 256;

pub(super) fn router(state: AppState) -> Router {
    Router::new().route(
        "/",
        get(move |request: Request| {
            let state = state.clone();
            async move { connect(state, request).await }
        }),
    )
}

/// What a completed upgrade is for.
enum Outcome {
    /// Serve the application whose credential has this hash.
    Serve(crate::values::Id, String),
    /// Close at once with this code.
    Close(u16, &'static str),
}

async fn connect(state: AppState, request: Request) -> Response {
    let (mut parts, _) = request.into_parts();
    let on_upgrade = websocket::take_upgrade(&mut parts);
    let address = parts
        .extensions
        .get::<ClientInfo>()
        .map_or_else(|| "unknown".to_string(), |client| client.address.to_string());
    let failures = state.bot_gateway().failures();

    // 1. A limited address is told so before anything else is looked at.
    if let Some(delay) = failures.waiting(&address) {
        return too_many(&state, delay);
    }

    // 2. The handshake.
    let mut handshake = match websocket::accept(&parts) {
        Ok(response) => response,
        Err(error) => return refuse(error.response(), error.message()),
    };

    // 3. The bearer.
    let presented = presented(&parts.headers);
    let Some(token) = presented.token else {
        failures.record(&address, presented.header);
        let mut response = ApiError::unauthorized().into_response();
        response
            .headers_mut()
            .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        return response;
    };

    // 4. The subprotocol.
    if !offers_bot_protocol(&parts.headers) {
        return refuse(
            http_response(StatusCode::BAD_REQUEST),
            "Expected WebSocket subprotocol stellarr.bot.v1",
        );
    }
    let Some(on_upgrade) = on_upgrade else {
        let error = HandshakeError::NoUpgradeSupport;
        return refuse(error.response(), error.message());
    };

    // 5. The credential.
    let hash = tokens::hash(token);
    let looked_for = hash.clone();
    let found = match state
        .database()
        .read(move |db| -> Result<_, crate::database::DbError> { Ok(lookup::find(db, &looked_for)?) })
        .await
    {
        Ok(found) => found,
        Err(error) => return ApiError::internal(error).into_response(),
    };
    let outcome = match found {
        None => Outcome::Close(UNAUTHORIZED, "unauthorized"),
        Some(found) if !found.enabled => Outcome::Close(DISABLED, "disabled"),
        Some(found) => Outcome::Serve(found.app, hash),
    };
    if matches!(outcome, Outcome::Close(..)) {
        failures.record(&address, presented.header);
    }

    handshake.headers_mut().insert(
        SEC_WEBSOCKET_PROTOCOL,
        HeaderValue::from_static(SUBPROTOCOL),
    );
    tokio::spawn(async move {
        let config = websocket::Config {
            max_message_size: MAX_FRAME_BYTES,
            ..websocket::Config::default()
        };
        let (sender, receiver) = match websocket::upgraded(on_upgrade, config).await {
            Ok(halves) => halves,
            Err(error) => {
                tracing::debug!(%error, "a bot connection was dropped before it was upgraded");
                return;
            }
        };
        match outcome {
            Outcome::Close(code, reason) => connection::refuse(sender, receiver, code, reason).await,
            Outcome::Serve(app, hash) => connection::serve(state, app, hash, sender, receiver).await,
        }
    });
    handshake.map(|()| Body::empty())
}

struct Presented<'a> {
    /// The whole `Authorization` value, for telling one attempt from another.
    header: Option<&'a str>,
    /// The token, when the header is one well-formed bearer.
    token: Option<&'a str>,
}

fn presented(headers: &HeaderMap) -> Presented<'_> {
    let mut values = headers.get_all(AUTHORIZATION).iter();
    let header = values.next().and_then(|value| value.to_str().ok());
    let token = match values.next() {
        // A second header is no bearer at all.
        Some(_) => None,
        None => header.and_then(well_formed),
    };
    Presented { header, token }
}

/// `Bearer <token>`: the scheme in any letter case, one space, and a token of
/// visible ASCII with no space in it.
fn well_formed(value: &str) -> Option<&str> {
    let (scheme, token) = value.split_once(' ')?;
    let usable = scheme.eq_ignore_ascii_case("bearer")
        && (1..=MAX_TOKEN_BYTES).contains(&token.len())
        && token.bytes().all(|byte| (0x21..=0x7e).contains(&byte));
    usable.then_some(token)
}

/// Whether the client offers `stellarr.bot.v1`.
fn offers_bot_protocol(headers: &HeaderMap) -> bool {
    headers
        .get_all(SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|protocol| protocol.trim() == SUBPROTOCOL)
}

fn http_response(status: StatusCode) -> axum::http::Response<()> {
    let mut response = axum::http::Response::new(());
    *response.status_mut() = status;
    response
}

fn refuse(response: axum::http::Response<()>, message: &'static str) -> Response {
    let mut response = response.map(|()| Body::from(message));
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("text/plain"));
    response.headers_mut().insert(
        CACHE_CONTROL,
        HeaderValue::from_static("no-cache, no-store"),
    );
    response
}

/// 429 with how long to wait in whole seconds (at least one).
fn too_many(state: &AppState, wait: Duration) -> Response {
    let seconds = (wait.as_secs() + u64::from(wait.subsec_nanos() > 0)).max(1);
    let title = state
        .messages()
        .get(MessageKey::WebhookRateLimited, &[("seconds", &seconds)])
        .unwrap_or_else(|_| "Too many requests.".to_string());
    let mut response = Problem::new(StatusCode::TOO_MANY_REQUESTS)
        .title(title)
        .into_response();
    response
        .headers_mut()
        .insert(RETRY_AFTER, HeaderValue::from(seconds));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bearer_is_one_scheme_and_one_token_of_visible_characters() {
        assert_eq!(well_formed("Bearer abc-DEF_123"), Some("abc-DEF_123"));
        assert_eq!(well_formed("bearer abc"), Some("abc"));
        let longest = format!("Bearer {}", "a".repeat(256));
        assert!(well_formed(&longest).is_some());
        let too_long = format!("Bearer {}", "a".repeat(257));
        for bad in [
            "",
            "Bearer",
            "Bearer ",
            "Bearer  abc",
            "Bearer abc ",
            "Bearer a b",
            "Basic abc",
            "Bearerabc",
            "Bearer \u{e9}",
            &too_long,
        ] {
            assert_eq!(well_formed(bad), None, "{bad:?}");
        }
    }
}
