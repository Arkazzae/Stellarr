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
//! [`store`] holds the lookups the execute route reuses.

mod routes;
pub mod store;

use crate::http::Endpoints;

/// How many webhooks a server has at most.
pub const LIMIT: i64 = 20;
/// The longest a webhook's name is, in UTF-8 bytes: the bound a bot's name has.
pub const MAX_NAME_BYTES: usize = 64;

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
}
