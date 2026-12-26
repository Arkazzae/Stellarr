//! The bot gateway: the WebSocket at `/hubs/bots` that a bot's worker opens
//! to the instance (`sdk/BOT-CONTRACT.md`, section 5).
//!
//! It is a mount of its own on `stellarr-websocket` and not the member hub:
//! another subprotocol (`stellarr.bot.v1`), another envelope, no `Origin`, no
//! cookie, a bearer credential instead.
//!
//! - [`upgrade`] is the HTTP side: the credential, the failed-authentication
//!   limit, 401 and 429 before the upgrade, 4401 and 4403 after it.
//! - [`sound`] is the other WebSocket, `/hubs/bots/voice`, which carries what
//!   a bot plays in a voice channel (`voice/players`).
//! - `connection` is one worker's connection: `ready`, the pings, the frames
//!   in, and how it ends.
//! - `registry` says which application has a live connection: one each, the
//!   newer superseding the older.
//! - `lookup` is the SQL, and `frames` the frames the gateway itself reads and
//!   writes.
//!
//! What the rest of the server uses is here: [`send`] a frame to an
//! application's worker, its [`presence`], and the hooks of `bots/hooks.rs`
//! that close its connection and have it look again at what it is told.
//!
//! Timings are the contract's (`BotGatewayTiming`); the Testing environment
//! shortens them.

mod connection;
mod failures;
mod frames;
mod lookup;
mod registry;
mod sound;
mod upgrade;

use std::time::Duration;

use serde::Serialize;
use tokio::sync::OnceCell;

pub use self::frames::Revisions;
pub use self::registry::Presence;
pub(super) use self::upgrade::{Refused, application, too_many};
use self::failures::AuthFailures;
use self::registry::{Command, Registry};
use crate::bots::breaker::Breaker;
use crate::bots::events;
use crate::database::DbError;
use crate::http::Endpoints;
use crate::releases::discovery;
use crate::settings::BotGatewayTiming;
use crate::state::AppState;
use crate::values::Id;

/// The path the gateway is served at.
const PATH: &str = "/hubs/bots";

/// The subprotocol a worker asks for.
pub const SUBPROTOCOL: &str = "stellarr.bot.v1";

/// The most bytes a frame of the instance holds.
pub const MAX_FRAME_BYTES: usize = 32 * 1024;

/// The most bytes a frame of a worker may hold, which `ready` tells it. The
/// longest answer to a mention is as long as the longest message, 100,000
/// UTF-16 units, and JSON writes one of them in at most six bytes.
pub const MAX_WORKER_FRAME_BYTES: usize = 640 * 1024;
const _: () = assert!(6 * crate::messages::MAX_CODE_CONTENT_UNITS + 1024 <= MAX_WORKER_FRAME_BYTES);

/// The feature of `ready` for bots that a message calls and that read while
/// they answer (`calls`, `reading`).
pub const CONVERSATIONS: &str = "conversations";

/// A connection that was silent for too long is closed with this code.
pub const GOING_AWAY: u16 = 1001;
/// The instance is restarting; the code the member hub sends on shutdown.
pub const RESTARTING: u16 = 1012;
/// A connection that would supersede one accepted a moment before.
pub const TOO_SOON: u16 = 1013;
/// The instance could not serve the connection.
pub const INTERNAL: u16 = 1011;
/// Superseded by a newer connection.
pub const SUPERSEDED: u16 = 4001;
/// The credential is unknown, revoked or rotated.
pub const UNAUTHORIZED: u16 = 4401;
/// The application is disabled in Cockpit.
pub const DISABLED: u16 = 4403;

/// How long one write to a worker may take before the worker is taken to be
/// gone.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a close may wait for the peer's answer.
const CLOSE_GRACE: Duration = Duration::from_secs(3);
/// How long a stopping instance waits for its connections to say goodbye.
const SHUTDOWN_WAIT: Duration = Duration::from_secs(3);

/// What the process keeps for the gateway; held in the application state.
pub struct Gateway {
    registry: Registry,
    breaker: Breaker,
    failures: AuthFailures,
    timing: BotGatewayTiming,
    instance: OnceCell<Id>,
}

impl Gateway {
    pub fn new(timing: &BotGatewayTiming) -> Gateway {
        Gateway {
            registry: Registry::default(),
            breaker: Breaker::default(),
            failures: AuthFailures::new(timing.auth_window),
            timing: *timing,
            instance: OnceCell::new(),
        }
    }

    fn registry(&self) -> &Registry {
        &self.registry
    }

    /// The breaker of the endings package: what the instance does about a
    /// worker that answers nothing.
    pub(crate) fn breaker(&self) -> &Breaker {
        &self.breaker
    }

    fn failures(&self) -> &AuthFailures {
        &self.failures
    }

    fn timing(&self) -> &BotGatewayTiming {
        &self.timing
    }

    /// The id of this instance, as the discovery document has it.
    async fn instance(&self, state: &AppState) -> Option<Id> {
        let found = self
            .instance
            .get_or_try_init(|| async {
                if let Some(id) = state.settings().discovery.instance_id {
                    return Ok(id);
                }
                let root = state.settings().data_root.clone();
                tokio::task::spawn_blocking(move || discovery::instance_id(&root))
                    .await
                    .map_err(std::io::Error::other)?
            })
            .await;
        match found {
            Ok(id) => Some(*id),
            Err(error) => {
                tracing::warn!("the instance id could not be read: {error}");
                None
            }
        }
    }
}

/// The gateway's endpoint at `/hubs/bots`, and `/hubs/bots/voice` below it.
pub fn endpoints(state: AppState) -> Endpoints {
    let router = upgrade::router(state.clone()).merge(sound::router(state));
    Endpoints::new().service(PATH, router)
}

/// Whether the application has a worker: connected, inside the grace after its
/// connection closed, or neither.
pub fn presence(state: &AppState, app: Id) -> Presence {
    state
        .bot_gateway()
        .registry()
        .presence(app, state.bot_gateway().timing().offline_grace)
}

/// Sends `frame` to the application's live connection. False when it has none
/// (it is offline, or in its grace); true when the frame was queued, which is
/// not that the worker has it.
pub fn send<T: Serialize>(state: &AppState, app: Id, frame: &T) -> bool {
    match serde_json::to_string(frame) {
        Ok(text) => state.bot_gateway().registry().tell(app, Command::Frame(text)),
        Err(_) => false,
    }
}

/// [`send`], answering the id of the connection the frame was queued on, which
/// the breaker keeps to tell a timeout that counts from one that a lost
/// connection explains. `None` when there is no live connection.
pub fn send_on<T: Serialize>(state: &AppState, app: Id, frame: &T) -> Option<u64> {
    let text = serde_json::to_string(frame).ok()?;
    state.bot_gateway().registry().tell_on(app, Command::Frame(text))
}

/// The id of the application's live connection, when it has one. A new
/// connection of the same worker has another id.
pub fn connection(state: &AppState, app: Id) -> Option<u64> {
    state.bot_gateway().registry().live_id(app)
}

/// Closes the application's live connection with `code`. False when it has
/// none.
pub(super) fn close(state: &AppState, app: Id, code: u16) -> bool {
    let reason = match code {
        UNAUTHORIZED => "unauthorized",
        DISABLED => "disabled",
        _ => "closed",
    };
    state
        .bot_gateway()
        .registry()
        .tell(app, Command::Close(code, reason))
}

/// Tells the application's live connection to read its revisions and its
/// destinations again. The connection does it in its own task, so that two
/// changes arrive in order.
pub(super) fn look_again(state: &AppState, app: Id) {
    state.bot_gateway().registry().tell(app, Command::Look);
}

/// The same for every live connection, after a change that names no
/// application: a channel or a server that is gone.
pub(super) fn look_again_all(state: &AppState) {
    state.bot_gateway().registry().look_all();
}

/// Closes every connection with `code` and waits, for a moment, until they
/// have written their close frames: a stopping instance closes its workers
/// with 1012 ([`RESTARTING`]) so that they start over.
pub async fn close_all(state: &AppState, code: u16) {
    let registry = state.bot_gateway().registry();
    registry.close_all(code, "the instance is restarting");
    let _ = tokio::time::timeout(SHUTDOWN_WAIT, async {
        while registry.live_count() > 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
}

/// Starts the clock of the grace after `app`'s connection closed: when it runs
/// out and the application has not come back, the servers that have it
/// installed are told that their commands changed.
fn start_grace(state: AppState, app: Id, epoch: u64) {
    let grace = state.bot_gateway().timing().offline_grace;
    tokio::spawn(async move {
        tokio::time::sleep(grace).await;
        if state.bot_gateway().registry().expire(app, epoch) {
            tell_servers(&state, app).await;
        }
    });
}

/// Tells every server that has an installation of `app` that its commands may
/// have changed.
async fn tell_servers(state: &AppState, app: Id) {
    let servers = state
        .database()
        .read(move |db| -> Result<_, DbError> { Ok(crate::bots::store::servers(db, app)?) })
        .await;
    match servers {
        Ok(servers) => events::commands_changed(state, &servers),
        Err(error) => tracing::warn!("the servers of a bot could not be read: {error}"),
    }
}
