//! Brings new versions of Stellarr Desktop to the person who runs it.
//!
//! What a version consists of is said by its [manifest], a file of the release
//! that is signed with a key only the release has. Everything else, the list
//! of versions, the server a package comes from and the package itself, is
//! believed only as far as the manifest vouches for it.

mod apps;
mod digest;
mod fetch;
pub mod install;
mod keys;
pub mod manifest;
mod place;
mod prepare;
mod reason;
mod run;
mod source;
mod state;
mod swap;
#[cfg(test)]
mod testing;
mod updates;
mod version;
mod worker;

pub use digest::Digest;
pub use fetch::{Fetcher, Release};
pub use keys::Keys;
pub use place::{Kind, Place};
pub use reason::Reason;
pub use source::{Source, page};
pub use updates::{FINISH, Finished, Updates};
pub use version::Version;
pub use worker::{Offer, Status, Step, Worker};

use std::sync::OnceLock;

static LOG: OnceLock<fn(&str)> = OnceLock::new();

/// Where the lines about updates go. They name versions and reasons, and
/// nothing of the person's.
pub fn log_to(log: fn(&str)) {
    let _ = LOG.set(log);
}

pub(crate) fn log(text: &str) {
    if let Some(log) = LOG.get() {
        log(text);
    }
}
