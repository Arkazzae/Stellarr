//! What a release says of itself, in `stellarr-desktop-update.json`:
//!
//! ```text
//! release 3sZk…base64 of an Ed25519 signature…==
//! {"format":1,"product":"stellarr-desktop","version":"0.2.0",…}
//! ```
//!
//! The signatures come first, a line for each key that signed. From the first
//! line that begins with `{` to the end of the file is what they sign, to the
//! byte. One signature by a key this build knows is enough, so that a release
//! can carry the old key's and the new one's while keys change hands.

use crate::{Digest, Keys, Version};
use data_encoding::BASE64;
use serde::Deserialize;
use std::{collections::BTreeMap, fmt};

/// The manifest's name among the files of a release.
pub const NAME: &str = "stellarr-desktop-update.json";
/// More than any manifest has: it names six packages.
pub const LARGEST: u64 = 64 * 1024;
/// More than a package will have; they are at 224 MB.
const LARGEST_PACKAGE: u64 = 1 << 30;
/// How many signatures are looked at.
const SIGNATURES: usize = 8;
const PRODUCT: &str = "stellarr-desktop";

/// Why a manifest is not believed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// No key of this build signed it.
    Signature,
    /// It is signed, and this build cannot read it.
    Unreadable,
    /// It is signed, for something else than this app.
    Product,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Refused::Signature => "no key of this build signed it",
            Refused::Unreadable => "it is signed and cannot be read",
            Refused::Product => "it is signed for something else",
        })
    }
}

/// A release whose signature fits.
#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub version: Version,
    /// The day of the release, as `2026-12-31`.
    pub date: String,
    packages: BTreeMap<String, Package>,
}

/// One file to download.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Package {
    /// Its name among the release's files.
    pub file: String,
    pub size: u64,
    pub sha256: Digest,
}

#[derive(Deserialize)]
struct Body {
    format: u32,
    product: String,
    version: Version,
    date: String,
    packages: BTreeMap<String, Package>,
}

impl Manifest {
    /// Reads the file when one of `keys` signed it. Nothing in it is looked at
    /// before that.
    pub fn read(file: &[u8], keys: &Keys) -> Result<Manifest, Refused> {
        let body = signed(file, keys).ok_or(Refused::Signature)?;
        let body: Body = serde_json::from_slice(body).map_err(|_| Refused::Unreadable)?;
        if body.product != PRODUCT {
            return Err(Refused::Product);
        }
        let packages = body.packages.values();
        if body.format != 1 || !day(&body.date) || !packages.into_iter().all(sound) {
            return Err(Refused::Unreadable);
        }
        Ok(Manifest {
            version: body.version,
            date: body.date,
            packages: body.packages,
        })
    }

    /// The package of that kind. A release may come without one.
    pub fn package(&self, kind: &str) -> Option<&Package> {
        self.packages.get(kind)
    }
}

/// The part of the file that a known key signed.
fn signed<'a>(file: &'a [u8], keys: &Keys) -> Option<&'a [u8]> {
    if file.len() as u64 > LARGEST {
        return None;
    }
    let mut rest = file;
    let mut signatures = vec![];
    while !rest.starts_with(b"{") {
        let end = rest.iter().position(|byte| *byte == b'\n')?;
        let line = std::str::from_utf8(&rest[..end]).ok()?;
        let (name, signature) = line.trim_end().split_once(' ')?;
        signatures.push((name, BASE64.decode(signature.as_bytes()).ok()?));
        rest = &rest[end + 1..];
        if signatures.len() > SIGNATURES {
            return None;
        }
    }
    let mut signatures = signatures.iter();
    let fits = signatures.any(|(name, signature)| keys.signed(name, signature, rest));
    fits.then_some(rest)
}

/// Whether the text is a day, to be shown as one.
fn day(text: &str) -> bool {
    let shape = |(at, byte): (usize, u8)| match at {
        4 | 7 => byte == b'-',
        _ => byte.is_ascii_digit(),
    };
    text.len() == 10 && text.bytes().enumerate().all(shape)
}

/// Whether a package can be fetched and kept: its name is that of a file and
/// not of a path, whoever reads it, and its size is one a package has.
fn sound(package: &Package) -> bool {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"._-".contains(&byte);
    let name = &package.file;
    (1..=100).contains(&name.len())
        && name.bytes().all(plain)
        && !name.starts_with(['.', '-'])
        && (1..=LARGEST_PACKAGE).contains(&package.size)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    /// A key of a test's own, by its number.
    pub(crate) struct Signer(Ed25519KeyPair, String);

    impl Signer {
        pub(crate) fn new(number: u8) -> Signer {
            let pair = Ed25519KeyPair::from_seed_unchecked(&[number; 32]).unwrap();
            Signer(pair, format!("key-{number}"))
        }

        pub(crate) fn public(&self) -> String {
            let key = BASE64.encode(self.0.public_key().as_ref());
            format!("{} {key}\n", self.1)
        }

        pub(crate) fn line(&self, body: &str) -> String {
            let signature = BASE64.encode(self.0.sign(body.as_bytes()).as_ref());
            format!("{} {signature}\n", self.1)
        }

        pub(crate) fn sign(&self, body: &str) -> String {
            self.line(body) + body
        }
    }

    pub(crate) fn body(version: &str, kind: &str, file: &str, bytes: &[u8]) -> String {
        let (size, digest) = (bytes.len(), Digest::of(bytes));
        format!(
            r#"{{"format":1,"product":"stellarr-desktop","version":"{version}","date":"2026-12-31","packages":{{"{kind}":{{"file":"{file}","size":{size},"sha256":"{digest}"}}}}}}"#
        )
    }

    fn sample() -> String {
        body("0.2.0", "linux-x64-deb", "stellarr.deb", b"a package")
    }

    #[test]
    fn a_signed_manifest_is_read() {
        let signer = Signer::new(1);
        let keys = Keys::read(&signer.public());
        let read = Manifest::read(signer.sign(&sample()).as_bytes(), &keys).unwrap();
        assert_eq!(read.version, Version(0, 2, 0));
        assert_eq!(read.date, "2026-12-31");
        let package = read.package("linux-x64-deb").unwrap();
        assert_eq!((package.file.as_str(), package.size), ("stellarr.deb", 9));
        assert_eq!(package.sha256, Digest::of(b"a package"));
        assert_eq!(read.package("linux-x64-rpm"), None);
        // What a later release adds does not trouble this one.
        let later = sample().replacen('{', r#"{"notes":{"pl":"x"},"#, 1);
        assert!(Manifest::read(signer.sign(&later).as_bytes(), &keys).is_ok());
    }

    #[test]
    fn one_known_key_among_the_signatures_is_enough() {
        let (old, new) = (Signer::new(1), Signer::new(2));
        let file = old.line(&sample()) + &new.sign(&sample());
        for keys in [old.public(), new.public(), old.public() + &new.public()] {
            assert!(Manifest::read(file.as_bytes(), &Keys::read(&keys)).is_ok());
        }
        let stranger = Keys::read(&Signer::new(3).public());
        let refused = Manifest::read(file.as_bytes(), &stranger);
        assert_eq!(refused, Err(Refused::Signature));
    }

    #[test]
    fn nothing_unsigned_is_believed() {
        let signer = Signer::new(1);
        let keys = Keys::read(&signer.public());
        let refused = |file: &str| {
            let read = Manifest::read(file.as_bytes(), &keys);
            assert_eq!(read, Err(Refused::Signature), "{file}");
        };
        let good = signer.sign(&sample());
        refused("");
        refused("{");
        refused(&sample());
        refused(&format!("key-1 AAAA\n{}", sample()));
        // Another key under the name of the known one.
        refused(&Signer(Signer::new(2).0, "key-1".into()).sign(&sample()));
        // The signature of another text, and text before or after the signed.
        refused(&(signer.line("{}") + &sample()));
        refused(&good.replace("0.2.0", "0.3.0"));
        refused(&good.replacen('{', "{ ", 1));
        refused(&format!("{good}\n"));
        refused(&format!("{good}{}", " ".repeat(LARGEST as usize)));
        refused(&signer.line(&sample()).repeat(SIGNATURES + 1));
        assert!(Manifest::read(good.as_bytes(), &Keys::default()).is_err());
        // Every byte counts, the signature's too.
        let good = good.into_bytes();
        for at in 0..good.len() {
            let mut bad = good.clone();
            bad[at] ^= 1;
            assert!(Manifest::read(&bad, &keys).is_err(), "byte {at}");
        }
    }

    #[test]
    fn a_signature_does_not_make_nonsense_a_release() {
        let signer = Signer::new(1);
        let keys = Keys::read(&signer.public());
        let read = |body: &str| Manifest::read(signer.sign(body).as_bytes(), &keys);
        let other = sample().replace("stellarr-desktop", "stellarr-server");
        assert_eq!(read(&other), Err(Refused::Product));
        for (from, to) in [
            (r#""format":1"#, r#""format":2"#),
            ("0.2.0", "0.2"),
            ("2026-12-31", "tomorrow"),
            ("2026-12-31", "2026-12-3<"),
            ("stellarr.deb", "../stellarr.deb"),
            ("stellarr.deb", "a/stellarr.deb"),
            ("stellarr.deb", "..\\\\stellarr.deb"),
            ("stellarr.deb", ".profile"),
            ("stellarr.deb", "-o"),
            ("stellarr.deb", "a b"),
            ("stellarr.deb", "a?b"),
            ("stellarr.deb", ""),
            (r#""size":9"#, r#""size":0"#),
            (r#""size":9"#, r#""size":-1"#),
            (r#""size":9"#, r#""size":1073741825"#),
            (r#""sha256":""#, r#""sha256":"0"#),
        ] {
            let changed = sample().replace(from, to);
            assert_ne!(changed, sample());
            assert_eq!(read(&changed), Err(Refused::Unreadable), "{to}");
        }
    }
}
