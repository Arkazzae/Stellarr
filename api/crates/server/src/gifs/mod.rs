//! GIFs from a custom provider, which this server asks on behalf of members:
//! their browsers talk only to this instance, and the provider's key never
//! leaves this server.
//!
//! `GET /api/gifs/search`, `GET /api/gifs/{id}` and the pictures of a GIF,
//! `GET /api/gifs/{id}/preview`, `/full` and `/still`. Every route answers
//! `409` while the provider in effect is not a custom one (see
//! [`provider::in_effect`]), and never gives out a provider's address or key.
//!
//! GIPHY, the built-in provider, is not asked here: its terms want each
//! member's browser to talk to it, so the browser is handed its key instead
//! (`/api/config/giphy`).

pub mod address;
mod cache;
pub mod protocol;
pub mod provider;
mod routes;
pub(crate) mod upstream;

use std::sync::Mutex;

use crate::http::{Endpoints, RateLimitPolicy};

pub use cache::Cache;
pub use upstream::Upstream;

/// What the process keeps for the GIF routes: the bounded requests to
/// providers and the small memory of their answers.
#[derive(Default)]
pub struct Kept {
    upstream: Upstream,
    cache: Mutex<Cache>,
}

impl Kept {
    pub fn upstream(&self) -> &Upstream {
        &self.upstream
    }

    pub fn cache(&self) -> std::sync::MutexGuard<'_, Cache> {
        self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub fn routes() -> Endpoints {
    Endpoints::new()
        .get("/api/gifs/search", routes::search)
        .authorized()
        .rate_limit(RateLimitPolicy::GifSearch)
        .get("/api/gifs/{id}", routes::item)
        .authorized()
        .rate_limit(RateLimitPolicy::GifMedia)
        .get("/api/gifs/{id}/preview", routes::preview)
        .authorized()
        .rate_limit(RateLimitPolicy::GifMedia)
        .get("/api/gifs/{id}/full", routes::full)
        .authorized()
        .rate_limit(RateLimitPolicy::GifMedia)
        .get("/api/gifs/{id}/still", routes::still)
        .authorized()
        .rate_limit(RateLimitPolicy::GifMedia)
}
