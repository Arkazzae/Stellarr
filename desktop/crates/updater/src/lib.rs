//! Brings new versions of Stellarr Desktop to the person who runs it.
//!
//! What a version consists of is said by its [manifest], a file of the release
//! that is signed with a key only the release has. Everything else, the list
//! of versions, the server a package comes from and the package itself, is
//! believed only as far as the manifest vouches for it.

mod digest;
mod keys;
pub mod manifest;
mod version;

pub use digest::Digest;
pub use keys::Keys;
pub use version::Version;
