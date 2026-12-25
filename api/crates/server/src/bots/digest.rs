//! The digests an interaction row keeps: of the arguments of the invocation and
//! of the text of the reply (`sdk/BOT-CONTRACT.md`, section 5, *Interaction
//! record*); and the digest the key of a message a bot sent on its own keeps
//! of its text (`sends`).
//!
//! All are HMAC-SHA-256 under a key derived from the instance's master key
//! (`seal::Sealer::derive_key`), one key for each purpose. The master key lives
//! in the `keys` folder, not in the database, so a copy of the database alone
//! cannot test a guess against a digest: a plain hash of a short text, such as
//! a dice expression, is reversed by a dictionary, and the contract says the
//! arguments stay out of history and backups. The key is the same after a
//! restart, which a repeated request id and a retried reply rely on.
//! A restore that brings the database back under another master key does not
//! match an old digest, which is harmless: a restore deletes every interaction
//! row and every key (`sdk/BOT-CONTRACT.md`, section 3).

use aws_lc_rs::hmac;

use crate::encoding::hex_upper;
use crate::seal::Sealer;

const ARGUMENTS: &str = "bot-arguments-digest";
const REPLIES: &str = "bot-reply-digest";
const MESSAGES: &str = "bot-message-digest";

fn keyed(sealer: &Sealer, purpose: &str, bytes: &[u8]) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, &sealer.derive_key(purpose));
    hex_upper(hmac::sign(&key, bytes).as_ref())
}

/// The digest of an invocation's arguments, written in a fixed order.
pub fn arguments(sealer: &Sealer, canonical: &[u8]) -> String {
    keyed(sealer, ARGUMENTS, canonical)
}

/// The digest of a reply's text, as the worker sent it.
pub fn reply(sealer: &Sealer, text: &str) -> String {
    keyed(sealer, REPLIES, text.as_bytes())
}

/// The digest of the text of a message a bot sent on its own, trimmed as it
/// is stored.
pub fn message(sealer: &Sealer, text: &str) -> String {
    keyed(sealer, MESSAGES, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::digest::{SHA256, digest};

    use super::*;

    #[test]
    fn a_digest_is_keyed_stable_and_not_the_plain_hash() {
        let sealer = Sealer::from_key([7u8; 32]);
        let one = reply(&sealer, "2d6 → 8");
        assert_eq!(one.len(), 64);
        assert_eq!(one, reply(&Sealer::from_key([7u8; 32]), "2d6 → 8"));
        assert_ne!(one, reply(&Sealer::from_key([8u8; 32]), "2d6 → 8"));
        assert_ne!(one, reply(&sealer, "2d6 → 9"));
        assert_ne!(one, hex_upper(digest(&SHA256, "2d6 → 8".as_bytes()).as_ref()));
    }

    #[test]
    fn no_two_purposes_share_a_key() {
        let sealer = Sealer::from_key([7u8; 32]);
        assert_ne!(arguments(&sealer, b"x"), reply(&sealer, "x"));
        assert_ne!(message(&sealer, "x"), reply(&sealer, "x"));
        assert_ne!(message(&sealer, "x"), arguments(&sealer, b"x"));
    }
}
