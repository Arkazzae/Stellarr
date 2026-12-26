//! Bots: applications an instance owner admits and server owners install, whose
//! worker answers the commands members run (`sdk/BOT-CONTRACT.md`).
//!
//! `manifest` reads `stellarr.bot.json`, which an owner imports in Cockpit.
//! `catalog` is that side of it: the routes under `/api/cockpit/bots`, which
//! admit an application, approve its updates, record its operator, make and
//! rotate its credential, disable and remove it. `difference` says what an
//! update changes and what that does to an installation. `hooks` are the seams
//! that the gateway and the endings fill later, and `events` are the hub
//! events the catalog and the installations publish. `installations` is the
//! server owner's side, `/api/admin/bots`: what a server can install, and
//! installing, choosing channels, accepting a revision or an operator and
//! uninstalling. `revisions` is the worker `bot-revisions`, which tells
//! whom it concerns that a superseded revision's limit has run out.
//!
//! The member's side is `commands`, `GET /api/channels/{channelId}/commands`,
//! which lists what a member may invoke in a channel, and `invoke`, the `POST`
//! that accepts an invocation and sends the worker `command.invoke`.
//! `arguments` checks an invocation's arguments against the command, and
//! `interactions` is the table of invocations, which the packages that end them
//! read and change. `replies` takes the worker's reply and decline, `endings` is
//! the one way a pending interaction ends, `journal` the rule that says a change
//! after its acceptance has made it invalid, and `digest` the keyed digests the
//! row keeps. `outcome` is `GET /api/interactions/{interactionId}`, how a
//! caller who missed `CommandFinished` reads the end, `timeouts` the worker
//! `bot-interactions` that ends what nobody answered, and `breaker` what the
//! instance does about a worker that answers nothing.
//!
//! `calls` is the other way to a bot: a member's message that names it or replies
//! to it. `reading` is what a bot may read while it answers, the two routes
//! under `/api/bot` that take its credential, and `typing` the worker
//! `bot-typing`, which shows the channel that it is writing.
//!
//! `private` is the conversation a member has with a bot alone, in which every
//! message calls it.
//!
//! `sends` is what a bot posts on its own, in the channels its server's owner
//! chose for that, and how its worker is told which those are.
//!
//! `playing` is what lets a bot into the voice channel of a member who called
//! it, and takes it out again; what it does there is `voice/players`.

mod arguments;
mod breaker;
pub(crate) mod calls;
mod catalog;
mod commands;
mod digest;
pub mod difference;
pub mod endings;
pub mod events;
pub mod gateway;
pub mod hooks;
mod installations;
pub mod interactions;
mod invoke;
pub mod journal;
pub mod manifest;
mod outcome;
pub mod playing;
pub(crate) mod private;
pub mod reading;
pub mod replies;
pub mod revisions;
pub mod sends;
mod store;
pub mod timeouts;
pub mod typing;

pub use commands::conversation_rights;

use crate::http::{ApiError, Endpoints, Problem};

/// The most bytes the body of an invocation holds: 8 options of 512 bytes, with
/// room for the rest and for escapes.
const INVOCATION_BODY_BYTES: usize = 16 * 1024;

/// A manifest that fails a rule is a 400 that names the field and the rule.
impl From<manifest::ManifestError> for ApiError {
    fn from(error: manifest::ManifestError) -> ApiError {
        Problem::invalid_field("manifest", error.message().to_string())
    }
}

pub fn routes() -> Endpoints {
    catalog::routes()
        .merge(installations::routes())
        .merge(
            Endpoints::new()
                .get("/api/channels/{channelId}/commands", commands::list)
                .authorized()
                .post("/api/channels/{channelId}/commands", invoke::invoke)
                .json_body_up_to(INVOCATION_BODY_BYTES)
                .authorized()
                .get("/api/interactions/{interactionId}", outcome::read)
                .authorized()
                // A bot's credential and no session: `reading` asks for it.
                .get("/api/bot/interactions/{interactionId}/messages", reading::messages)
                .get(
                    "/api/bot/interactions/{interactionId}/attachments/{attachmentId}",
                    reading::attachment,
                ),
        )
}
