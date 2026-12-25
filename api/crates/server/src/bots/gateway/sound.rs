//! The HTTP upgrade at `/hubs/bots/voice`, over which a bot sends what it plays
//! in a voice channel (`voice/players`).
//!
//! The bearer is the ticket the worker was sent with `voice.joined` or
//! `voice.ticket`. It opens one connection within 30 seconds, for the session it
//! was made for, and says nothing else, so a wrong one is answered 401 and no
//! close code. Wrong ones count as the gateway's failed authentications do, and
//! no `Origin` or cookie is looked at, for the gateway's reasons (`upgrade`).

use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::header::SEC_WEBSOCKET_PROTOCOL;
use axum::http::{HeaderValue, StatusCode};
use axum::response::Response;
use axum::routing::get;
use stellarr_websocket::{self as websocket, HandshakeError};

use super::upgrade::{http_response, offers, presented, refuse, too_many, unauthorized};
use crate::http::ClientInfo;
use crate::state::AppState;
use crate::voice::players;

/// The subprotocol a worker asks for.
const SUBPROTOCOL: &str = "stellarr.bot.voice.v1";

pub(super) fn router(state: AppState) -> Router {
    Router::new().route(
        "/voice",
        get(move |request: Request| {
            let state = state.clone();
            async move { connect(state, request) }
        }),
    )
}

fn connect(state: AppState, request: Request) -> Response {
    let (mut parts, _) = request.into_parts();
    let on_upgrade = websocket::take_upgrade(&mut parts);
    let address = parts
        .extensions
        .get::<ClientInfo>()
        .map_or_else(|| "unknown".to_string(), |client| client.address.to_string());
    let failures = state.bot_gateway().failures();
    if let Some(delay) = failures.waiting(&address) {
        return too_many(&state, delay);
    }
    let mut handshake = match websocket::accept(&parts) {
        Ok(response) => response,
        Err(error) => return refuse(error.response(), error.message()),
    };
    if !offers(&parts.headers, SUBPROTOCOL) {
        return refuse(
            http_response(StatusCode::BAD_REQUEST),
            "Expected WebSocket subprotocol stellarr.bot.voice.v1",
        );
    }
    let Some(on_upgrade) = on_upgrade else {
        let error = HandshakeError::NoUpgradeSupport;
        return refuse(error.response(), error.message());
    };
    // Last, as a ticket is used up by being looked at.
    let presented = presented(&parts.headers);
    let session = presented.token.and_then(|token| state.voice().players().redeem(token));
    let Some(session) = session else {
        failures.record(&address, presented.header);
        return unauthorized();
    };

    handshake
        .headers_mut()
        .insert(SEC_WEBSOCKET_PROTOCOL, HeaderValue::from_static(SUBPROTOCOL));
    tokio::spawn(async move {
        let config = websocket::Config {
            max_message_size: players::MAX_MESSAGE_BYTES,
            ..websocket::Config::default()
        };
        match websocket::upgraded(on_upgrade, config).await {
            Ok((sender, receiver)) => players::connect(&state, session, sender, receiver),
            Err(error) => tracing::debug!(%error, "a bot's sound connection was dropped before it was upgraded"),
        }
    });
    handshake.map(|()| Body::empty())
}
