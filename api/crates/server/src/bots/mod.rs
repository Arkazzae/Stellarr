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

mod catalog;
pub mod difference;
pub mod events;
pub mod gateway;
pub mod hooks;
mod installations;
pub mod manifest;
pub mod replies;
pub mod revisions;
mod store;

use crate::http::{ApiError, Endpoints, Problem};

/// A manifest that fails a rule is a 400 that names the field and the rule.
impl From<manifest::ManifestError> for ApiError {
    fn from(error: manifest::ManifestError) -> ApiError {
        Problem::invalid_field("manifest", error.message().to_string())
    }
}

pub fn routes() -> Endpoints {
    catalog::routes().merge(installations::routes())
}
