//! Incoming webhooks: a named secret URL with which an outside sender posts
//! text to one channel as an author of its own.
//!
//! This is the management of them, which only the current owner of a server
//! does (holding `manageServer` is not enough): list, create, rename, rotate
//! the secret and delete, all under `/api/admin/webhooks` and about the server
//! the request names with its `X-Stellarr-Server` header. Creating and rotating
//! ask for a fresh second step. The secret is shown by those two answers
//! alone; only its hash is kept, and it is in no audit line and no log.
//!
//! Each webhook has an author row (`integrations/`) made and retired with it,
//! and goes with its channel through a trigger and with its server through a
//! foreign key. The instance's own switch, `IncomingWebhooksEnabled`, only
//! stops new ones being made here: the rest keeps working so an owner can
//! clean up.
//!
//! [`store`] holds the lookups the execute route reuses, and [`execute`] is
//! that route: the sender's side, `POST /api/webhooks/{id}/{secret}`.

pub mod execute;
mod routes;
pub mod store;

use std::time::Duration;

use crate::http::{Endpoints, WindowLimiter};
use crate::values::Id;

/// How many webhooks a server has at most.
pub const LIMIT: i64 = 20;
/// The longest a webhook's name is, in UTF-8 bytes: the bound a bot's name has.
pub const MAX_NAME_BYTES: usize = 64;
/// The longest the text of a post is, in UTF-16 units after trimming: Discord's
/// bound, and well under what a member's message may be.
pub const MAX_CONTENT_UNITS: usize = 2_000;
/// How long an `Idempotency-Key` answers a repeat of its post.
pub const IDEMPOTENCY_WINDOW: Duration = Duration::from_secs(5 * 60);
/// How many posts a webhook accepts in a minute.
pub const POSTS_PER_MINUTE: u32 = 30;
/// How many lookups of a webhook may fail in a minute from one address.
pub const FAILED_LOOKUPS_PER_MINUTE: u32 = 30;

const MINUTE: Duration = Duration::from_secs(60);

/// The count of accepted posts of each webhook, held in the application state.
pub fn post_limiter() -> WindowLimiter<Id> {
    WindowLimiter::new(POSTS_PER_MINUTE, MINUTE)
}

/// The count of failed lookups of each client address, held in the
/// application state.
pub fn lookup_limiter() -> WindowLimiter<String> {
    WindowLimiter::new(FAILED_LOOKUPS_PER_MINUTE, MINUTE)
}

pub fn routes() -> Endpoints {
    Endpoints::new()
        .get("/api/admin/webhooks", routes::list)
        .authorized()
        .post("/api/admin/webhooks", routes::create)
        .json_body()
        .authorized()
        .patch("/api/admin/webhooks/{id}", routes::rename)
        .json_body()
        .authorized()
        .post("/api/admin/webhooks/{id}/rotate", routes::rotate)
        .authorized()
        .delete("/api/admin/webhooks/{id}", routes::delete)
        .authorized()
        // The sender's side: no session, no client header, no preflight. The
        // body is held to 16 KiB here, since the bundled proxy admits far more.
        .post("/api/webhooks/{id}/{secret}", execute::in_url)
        .json_body_up_to(execute::MAX_BODY_BYTES)
        .post("/api/webhooks/{id}", execute::with_header)
        .json_body_up_to(execute::MAX_BODY_BYTES)
}
