use data_encoding::BASE64;
use ring::signature::{ED25519, UnparsedPublicKey};

/// The public keys a manifest may be signed with, each under its name.
#[derive(Clone, Debug, Default)]
pub struct Keys(Vec<(String, [u8; 32])>);

impl Keys {
    /// The keys of `keys.txt`: `name key` a line, `#` before a remark. A line
    /// that is neither gives no key.
    pub fn read(text: &str) -> Keys {
        let lines = text.lines().map(|line| line.trim());
        let lines = lines.filter(|line| !line.is_empty() && !line.starts_with('#'));
        Keys(lines.filter_map(Keys::line).collect())
    }

    fn line(line: &str) -> Option<(String, [u8; 32])> {
        let (name, key) = line.split_once(' ')?;
        let key = BASE64.decode(key.trim().as_bytes()).ok()?;
        Some((name.to_owned(), key.try_into().ok()?))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether the key of that name made this signature of `message`.
    pub(crate) fn signed(&self, name: &str, signature: &[u8], message: &[u8]) -> bool {
        self.0
            .iter()
            .filter(|(known, _)| known == name)
            .any(|(_, key)| {
                let key = UnparsedPublicKey::new(&ED25519, key);
                key.verify(message, signature).is_ok()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_of_the_keys_that_are_compiled_in_is_a_key() {
        let text = include_str!("../keys.txt");
        let lines = text.lines().filter(|line| !line.starts_with('#'));
        let keys = Keys::read(text);
        assert_eq!(keys.0.len(), lines.count());
        // One key would be lost together with everybody who trusts it.
        assert!(keys.0.len() != 1, "the release's key has no spare");
        for (at, (name, key)) in keys.0.iter().enumerate() {
            let others = &keys.0[at + 1..];
            assert!(others.iter().all(|(n, k)| n != name && k != key));
        }
    }

    #[test]
    fn what_is_no_key_gives_none() {
        let key = BASE64.encode(&[7; 32]);
        assert_eq!(Keys::read(&format!("# a remark\n\na {key}\r\n")).0.len(), 1);
        for text in [
            "",
            "a",
            "a !",
            &key,
            &format!("a {}", BASE64.encode(&[7; 31])),
        ] {
            assert!(Keys::read(text).is_empty(), "{text:?}");
        }
    }
}
