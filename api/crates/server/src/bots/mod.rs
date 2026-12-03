//! Bots: applications an instance owner admits and server owners install, whose
//! worker answers the commands members run (`sdk/BOT-CONTRACT.md`).
//!
//! `manifest` reads `stellarr.bot.json`, which an owner imports in Cockpit.

pub mod manifest;

use crate::http::Endpoints;

/// No route yet: the packages that follow add their files to this module.
pub fn routes() -> Endpoints {
    Endpoints::new()
}
