//! The member routes of a custom provider (contract B3).
//!
//! What a member is answered comes from this instance's origin under their
//! session, so a picture is passed on only with the kind read from its own
//! bytes, `nosniff`, and none of the provider's headers.

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Instant;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use bytes::Bytes;
use hyper::body::{Body as HttpBody, Frame};
use tokio::sync::OwnedSemaphorePermit;
use tracing::{debug, warn};

use super::cache::{Item, PageAnswer, PageKey};
use super::protocol::{Gif, Origin, Rendition, is_gif_id, read_page};
use super::provider::{self, Custom, InEffect};
use super::upstream::{Failure, Media};
use crate::auth::Caller;
use crate::database::DbError;
use crate::encoding::percent_encode;
use crate::http::{ApiError, ApiResult, Path, QueryValues, json_response};
use crate::secrets;
use crate::state::AppState;

/// The languages a provider is asked in.
const LOCALES: [&str; 3] = ["en", "pl", "de"];
/// The longest search, in characters; a longer one is cut.
const MAX_QUERY: usize = 50;
/// The furthest a search goes.
const MAX_OFFSET: u64 = 4999;
/// The most GIFs one page holds, and how many a page holds when not told.
const MAX_LIMIT: u64 = 50;
const DEFAULT_LIMIT: u64 = 24;
/// The most bytes of a page of a search that are read.
const PAGE_BYTES: usize = 1024 * 1024;
/// The most bytes of one GIF that are read.
const GIF_BYTES: usize = 64 * 1024;

/// The custom provider in effect, with its key; a `409` otherwise.
struct Provider {
    custom: Custom,
    origin: Origin,
    key: Option<String>,
}

async fn provider(state: &AppState) -> Result<Provider, ApiError> {
    let reading = state.clone();
    let (in_effect, key) = state
        .database()
        .read(move |db| -> Result<_, DbError> {
            let read = provider::read(db, &reading.settings().secrets, reading.sealer())?;
            let key = read.secrets.get(&secrets::GIFS_CUSTOM_API_KEY);
            let key = key.is_set().then(|| key.expose().to_string());
            Ok((read.in_effect(), key))
        })
        .await?;
    let InEffect::Custom(custom) = in_effect else {
        return Err(ApiError::conflict());
    };
    let origin = custom.origin().ok_or_else(|| ApiError::status(StatusCode::BAD_GATEWAY))?;
    Ok(Provider { custom, origin, key })
}

/// What a member is told when the provider gave nothing usable: by status
/// alone, as the clients read it. The operator finds the reason in the log.
fn refusal(failure: Failure) -> ApiError {
    match failure {
        Failure::NotFound => ApiError::not_found(),
        Failure::Limited => {
            debug!("a GIF request waits for the provider: too many at once, or it asked to wait");
            ApiError::status(StatusCode::TOO_MANY_REQUESTS)
        }
        Failure::KeyRefused(_) | Failure::Unreachable(_) | Failure::Unusable(_) => {
            warn!("the GIF provider gave nothing usable: {failure}");
            ApiError::status(StatusCode::BAD_GATEWAY)
        }
    }
}

pub(super) async fn search(State(state): State<AppState>, _caller: Caller, query: QueryValues) -> ApiResult<Response> {
    let q: String = query
        .text("q")?
        .unwrap_or_default()
        .trim()
        .chars()
        .take(MAX_QUERY)
        .collect();
    let offset = query.long("offset")?.map_or(0, |offset| offset.clamp(0, MAX_OFFSET as i64) as u64);
    let limit = query
        .long("limit")?
        .map_or(DEFAULT_LIMIT, |limit| limit.clamp(1, MAX_LIMIT as i64) as u64);
    let asked = query.text("locale")?.unwrap_or_default();
    let locale = LOCALES
        .iter()
        .find(|known| known.eq_ignore_ascii_case(&asked))
        .copied()
        .unwrap_or(LOCALES[0]);
    let provider = provider(&state).await?;
    let generation = provider.custom.generation.clone();
    let key = PageKey {
        q,
        locale,
        offset,
        limit,
    };
    if let Some(page) = state.gifs().cache().page(&generation, &key, Instant::now()) {
        return Ok(json_response(StatusCode::OK, &*page));
    }
    let mut path = format!("/v1/search?locale={locale}&offset={offset}&limit={limit}");
    if !key.q.is_empty() {
        path.push_str(&format!("&q={}", percent_encode(&key.q)));
    }
    let bytes = state
        .gifs()
        .upstream()
        .api(&provider.custom.address, &path, provider.key.as_deref(), PAGE_BYTES)
        .await
        // A provider has no "no such search": anything but a page is a failure.
        .map_err(|failure| match failure {
            Failure::NotFound => refusal(Failure::Unusable("HTTP 404 for a search".into())),
            other => refusal(other),
        })?;
    let Some(page) = read_page(&provider.origin, &bytes, offset) else {
        return Err(refusal(Failure::Unusable("a search answered with no page".into())));
    };
    let answer = Arc::new(PageAnswer {
        items: page.gifs.iter().map(Item::of).collect(),
        offset: page.offset,
        total: page.total,
    });
    {
        let now = Instant::now();
        let mut cache = state.gifs().cache();
        for gif in page.gifs {
            cache.remember(&generation, gif, now);
        }
        cache.remember_page(&generation, key, Arc::clone(&answer), now);
    }
    Ok(json_response(StatusCode::OK, &*answer))
}

/// The GIF of an id: remembered, or asked of the provider.
async fn gif(state: &AppState, provider: &Provider, id: &str) -> Result<Gif, ApiError> {
    if !is_gif_id(id) {
        return Err(ApiError::not_found());
    }
    let generation = &provider.custom.generation;
    if let Some(gif) = state.gifs().cache().gif(generation, id, Instant::now()) {
        return Ok(gif);
    }
    let bytes = state
        .gifs()
        .upstream()
        .api(
            &provider.custom.address,
            &format!("/v1/gifs/{id}"),
            provider.key.as_deref(),
            GIF_BYTES,
        )
        .await
        .map_err(refusal)?;
    let gif = serde_json::from_slice(&bytes)
        .ok()
        .and_then(|value| provider.origin.read_gif(&value))
        .filter(|gif| gif.id == id)
        .ok_or_else(|| refusal(Failure::Unusable("a GIF that breaks the protocol".into())))?;
    state
        .gifs()
        .cache()
        .remember(generation, gif.clone(), Instant::now());
    Ok(gif)
}

pub(super) async fn item(State(state): State<AppState>, _caller: Caller, Path(id): Path<String>) -> ApiResult<Response> {
    let provider = provider(&state).await?;
    let gif = gif(&state, &provider, &id).await?;
    Ok(json_response(StatusCode::OK, &Item::of(&gif)))
}

pub(super) async fn preview(state: State<AppState>, caller: Caller, id: Path<String>) -> ApiResult<Response> {
    media(state, caller, id, Rendition::Preview).await
}

pub(super) async fn full(state: State<AppState>, caller: Caller, id: Path<String>) -> ApiResult<Response> {
    media(state, caller, id, Rendition::Full).await
}

pub(super) async fn still(state: State<AppState>, caller: Caller, id: Path<String>) -> ApiResult<Response> {
    media(state, caller, id, Rendition::Still).await
}

async fn media(
    State(state): State<AppState>,
    _caller: Caller,
    Path(id): Path<String>,
    rendition: Rendition,
) -> ApiResult<Response> {
    let provider = provider(&state).await?;
    let gif = gif(&state, &provider, &id).await?;
    let Some(address) = gif.address(rendition) else {
        return Err(ApiError::not_found());
    };
    let media = state
        .gifs()
        .upstream()
        .media(&provider.origin, address, rendition)
        .await
        .map_err(refusal)?;
    let (kind, length, body) = match media {
        Media::Whole { kind, bytes, budget } => {
            let length = bytes.len() as u64;
            (kind, length, Body::new(Held { bytes: Some(bytes), _budget: budget }))
        }
        Media::Streaming {
            kind,
            length,
            head,
            mut rest,
            turn,
        } => {
            let (sender, body) = crate::http::stream::channel(4);
            tokio::spawn(async move {
                // The turn is held until the picture has been passed on.
                let _turn = turn;
                if sender.send(Ok(head)).await.is_err() {
                    return;
                }
                loop {
                    match rest.chunk().await {
                        Ok(Some(chunk)) => {
                            if sender.send(Ok(chunk)).await.is_err() {
                                return;
                            }
                        }
                        Ok(None) => return,
                        Err(error) => {
                            debug!("a GIF picture broke off: {error}");
                            let _ = sender.send(Err(io::Error::other("the provider broke off"))).await;
                            return;
                        }
                    }
                }
            });
            (kind, length, body)
        }
    };
    let mut response = Response::new(body);
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind.content_type()));
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=86400"),
    );
    Ok(response)
}

/// A picture read whole, with its share of the budget of such pictures,
/// which goes back when the body is done with.
struct Held {
    bytes: Option<Bytes>,
    _budget: OwnedSemaphorePermit,
}

impl HttpBody for Held {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, io::Error>>> {
        Poll::Ready(self.get_mut().bytes.take().map(|bytes| Ok(Frame::data(bytes))))
    }

    fn is_end_stream(&self) -> bool {
        self.bytes.is_none()
    }

    fn size_hint(&self) -> hyper::body::SizeHint {
        hyper::body::SizeHint::with_exact(self.bytes.as_ref().map_or(0, |bytes| bytes.len() as u64))
    }
}
