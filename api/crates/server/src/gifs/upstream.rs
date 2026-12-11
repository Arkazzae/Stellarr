//! The requests this server makes to a custom provider: its API, with the
//! key, and its media, without.
//!
//! The API is asked only at the address the operator typed, and no redirect
//! is followed: the key goes with every request there and must go nowhere
//! else. Media is fetched hop by hop, each hop held to the hosts the provider
//! may use (see [`Origin::media_target`]), with no key, no cookie and none of
//! the member's headers. What comes back is never trusted: its kind is read
//! from its bytes, and its size is held to the cap of its rendition while it
//! is read.
//!
//! The process idles at a few tens of mebibytes, so the requests are bounded:
//! [`RUNNING`] at once with [`QUEUED`] more waiting, and a picture whose size
//! is not announced is read whole only within a shared budget of
//! [`BUFFER_BUDGET`] bytes. A picture whose size is announced is passed on as
//! it arrives.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use stellarr_embeds::ImageKind;
use stellarr_outbound::header::{ACCEPT, AUTHORIZATION, CONTENT_LENGTH, LOCATION, USER_AGENT};
use stellarr_outbound::{AddressPolicy, Client, Error, HeaderValue, Request, Response, ResponseBody, Url};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::protocol::{Origin, Rendition, SNIFF_BYTES, media_kind};

/// Requests to providers that run at once, across the process.
pub const RUNNING: usize = 8;
/// Requests that may wait for one of those; beyond them a request is told the
/// provider is asked too often.
pub const QUEUED: usize = 64;
/// How long a request waits for its turn.
const WAIT: Duration = Duration::from_secs(15);
/// The bytes all pictures of unannounced size may take at once.
pub const BUFFER_BUDGET: usize = 16 * 1024 * 1024;
/// The unit the budget is counted in.
const BUFFER_UNIT: usize = 64 * 1024;
/// How long one API request may take, whole.
const API_TIMEOUT: Duration = Duration::from_secs(10);
/// How long one picture may take, whole, its body included.
const MEDIA_TIMEOUT: Duration = Duration::from_secs(30);
/// How many redirects a picture may go through.
const MEDIA_REDIRECTS: usize = 3;
/// Room above a cap for the head of an answer, which the client counts toward
/// the ceiling with the body.
const HEAD_ALLOWANCE: usize = 64 * 1024;
const USER_AGENT_VALUE: &str = "Stellarr/2.0";

/// Why a provider gave nothing usable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// It refused the key: the status.
    KeyRefused(u16),
    /// It has no such GIF.
    NotFound,
    /// It, or this server's bound on requests to it, says to wait.
    Limited,
    /// It could not be reached, or answered with a failure: why.
    Unreachable(String),
    /// It answered with something that breaks the protocol: what.
    Unusable(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::KeyRefused(status) => write!(f, "HTTP {status}"),
            Failure::NotFound => f.write_str("HTTP 404"),
            Failure::Limited => f.write_str("HTTP 429"),
            Failure::Unreachable(why) | Failure::Unusable(why) => f.write_str(why),
        }
    }
}

fn failure_of(error: &Error) -> Failure {
    if error.is_timeout() {
        Failure::Unreachable("timeout".into())
    } else if error.is_too_large() {
        Failure::Unusable("the answer is over its size cap".into())
    } else if error.is_address_refused() {
        Failure::Unreachable("the address is not allowed".into())
    } else {
        // The kind of failure names the host at most: never a path or a query.
        Failure::Unreachable(error.to_string())
    }
}

/// A picture, checked, ready to be passed on.
pub enum Media {
    /// Read whole, with its share of the budget, which is to be held until
    /// the bytes are passed on.
    Whole {
        kind: ImageKind,
        bytes: Bytes,
        budget: OwnedSemaphorePermit,
    },
    /// Its first bytes, read and checked, and the rest still on its way: as
    /// many bytes in all as `length`.
    Streaming {
        kind: ImageKind,
        length: u64,
        head: Bytes,
        rest: Box<ResponseBody>,
        /// The request's turn, held until the body has been passed on.
        turn: OwnedSemaphorePermit,
    },
}

/// The requests to custom providers, and their bounds.
pub struct Upstream {
    client: Client,
    running: Arc<Semaphore>,
    queue: Semaphore,
    buffers: Arc<Semaphore>,
}

impl Default for Upstream {
    fn default() -> Upstream {
        Upstream {
            client: Client::new(),
            running: Arc::new(Semaphore::new(RUNNING)),
            queue: Semaphore::new(QUEUED),
            buffers: Arc::new(Semaphore::new(BUFFER_BUDGET / BUFFER_UNIT)),
        }
    }
}

impl Upstream {
    /// A turn to make one request, or [`Failure::Limited`] when too many
    /// wait already or the wait is too long.
    async fn turn(&self) -> Result<OwnedSemaphorePermit, Failure> {
        if let Ok(permit) = Arc::clone(&self.running).try_acquire_owned() {
            return Ok(permit);
        }
        let _place = self.queue.try_acquire().map_err(|_| Failure::Limited)?;
        match tokio::time::timeout(WAIT, Arc::clone(&self.running).acquire_owned()).await {
            Ok(Ok(permit)) => Ok(permit),
            _ => Err(Failure::Limited),
        }
    }

    /// Asks the provider's API at `base` + `path` and reads at most `cap`
    /// bytes of its JSON answer. The key goes as a bearer token, and since
    /// no redirect is followed it reaches no other address.
    pub async fn api(&self, base: &str, path: &str, key: Option<&str>, cap: usize) -> Result<Bytes, Failure> {
        let _turn = self.turn().await?;
        let mut request = Request::get(&format!("{base}{path}"))
            .map_err(|error| failure_of(&error))?
            .header(USER_AGENT, HeaderValue::from_static(USER_AGENT_VALUE))
            .header(ACCEPT, HeaderValue::from_static("application/json"))
            .timeout(API_TIMEOUT)
            .connect_timeout(API_TIMEOUT)
            .max_response_bytes((cap + HEAD_ALLOWANCE) as u64)
            .max_redirects(0)
            // The host the operator typed: it may be on their own network.
            .policy(AddressPolicy::Anywhere);
        if let Some(key) = key {
            let mut value = HeaderValue::from_str(&format!("Bearer {key}"))
                .map_err(|_| Failure::KeyRefused(0))?;
            value.set_sensitive(true);
            request = request.header(AUTHORIZATION, value);
        }
        let mut response = self
            .client
            .send(request)
            .await
            .map_err(|error| failure_of(&error))?;
        match response.status.as_u16() {
            200 => {}
            status @ (401 | 403) => return Err(Failure::KeyRefused(status)),
            404 => return Err(Failure::NotFound),
            429 => return Err(Failure::Limited),
            status @ 300..=399 => {
                return Err(Failure::Unusable(format!("HTTP {status}: a redirect")));
            }
            status => return Err(Failure::Unreachable(format!("HTTP {status}"))),
        }
        let (bytes, truncated) = response
            .body
            .read_up_to(cap)
            .await
            .map_err(|error| failure_of(&error))?;
        if truncated {
            return Err(Failure::Unusable("the answer is over its size cap".into()));
        }
        Ok(bytes)
    }

    /// Fetches one rendition of a GIF from `address`, following redirects
    /// only to where the provider's media may be.
    pub async fn media(&self, origin: &Origin, address: &str, rendition: Rendition) -> Result<Media, Failure> {
        let turn = self.turn().await?;
        let cap = rendition.cap();
        let accept = match rendition {
            Rendition::Still => "image/gif,image/webp,image/png,image/jpeg",
            Rendition::Preview | Rendition::Full => "image/gif,image/webp",
        };
        let mut next = address.to_string();
        let mut hops = 0;
        let response = loop {
            let Some((url, policy)) = origin.media_target(&next) else {
                return Err(Failure::Unusable("a picture is outside the provider's hosts".into()));
            };
            let request = Request::get(&written(&url))
                .map_err(|error| failure_of(&error))?
                .header(USER_AGENT, HeaderValue::from_static(USER_AGENT_VALUE))
                .header(ACCEPT, HeaderValue::from_static(accept))
                .timeout(MEDIA_TIMEOUT)
                .connect_timeout(API_TIMEOUT)
                .max_response_bytes((cap + HEAD_ALLOWANCE) as u64)
                .max_redirects(0)
                // The bytes are read as they came: a compressed picture is
                // not a picture.
                .decompress(false)
                .policy(policy);
            let response = self
                .client
                .send(request)
                .await
                .map_err(|error| failure_of(&error))?;
            let status = response.status.as_u16();
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                hops += 1;
                let location = response
                    .headers
                    .get(LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or_else(|| Failure::Unusable("a redirect without a location".into()))?;
                if hops > MEDIA_REDIRECTS {
                    return Err(Failure::Unusable("too many redirects".into()));
                }
                let joined = url
                    .join(location)
                    .map_err(|_| Failure::Unusable("a redirect that cannot be followed".into()))?;
                next = written(&joined);
                continue;
            }
            if status != 200 {
                return Err(Failure::Unreachable(format!("HTTP {status} for a picture")));
            }
            break response;
        };
        self.read_media(response, rendition, turn).await
    }

    async fn read_media(
        &self,
        response: Response,
        rendition: Rendition,
        turn: OwnedSemaphorePermit,
    ) -> Result<Media, Failure> {
        let cap = rendition.cap();
        let over = || Failure::Unusable("a picture is over its size cap".into());
        let not_a_picture = || Failure::Unusable("a picture is not of a kind that is passed on".into());
        let Response { headers, mut body, .. } = response;
        let announced = headers
            .get(CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u64>().ok());
        match announced {
            Some(length) if length > cap as u64 => Err(over()),
            Some(0) => Err(not_a_picture()),
            Some(length) => {
                // Enough of it to tell what it is; the rest is passed on as
                // it comes, and the connection's own framing holds it to the
                // length it announced.
                let mut head = Vec::with_capacity(SNIFF_BYTES * 2);
                while head.len() < SNIFF_BYTES {
                    match body.chunk().await.map_err(|error| failure_of(&error))? {
                        Some(chunk) => head.extend_from_slice(&chunk),
                        None => break,
                    }
                }
                let kind = media_kind(rendition, &head).ok_or_else(not_a_picture)?;
                Ok(Media::Streaming {
                    kind,
                    length,
                    head: Bytes::from(head),
                    rest: Box::new(body),
                    turn,
                })
            }
            None => {
                // Read whole, so that one over its cap is refused before a
                // byte of it is passed on, within the shared budget.
                let units = u32::try_from(cap.div_ceil(BUFFER_UNIT)).unwrap_or(u32::MAX);
                let budget = match tokio::time::timeout(
                    WAIT,
                    Arc::clone(&self.buffers).acquire_many_owned(units),
                )
                .await
                {
                    Ok(Ok(permit)) => permit,
                    _ => return Err(Failure::Limited),
                };
                let (bytes, truncated) = body
                    .read_up_to(cap)
                    .await
                    .map_err(|error| failure_of(&error))?;
                drop(turn);
                if truncated {
                    return Err(over());
                }
                let kind = media_kind(rendition, &bytes).ok_or_else(not_a_picture)?;
                Ok(Media::Whole {
                    kind,
                    bytes,
                    budget,
                })
            }
        }
    }
}

/// A URL written out again, to be requested.
fn written(url: &Url) -> String {
    let scheme = if url.is_https() { "https" } else { "http" };
    format!("{scheme}://{}{}", url.host_header(), url.path_and_query())
}
