//! A PIN on its way to a key: its shape, and CTAP2's two ways of hiding it.
use super::*;
use aws_lc_rs::{
    agreement::{ECDH_P256, PrivateKey, UnparsedPublicKey, agree},
    cipher::{
        AES_256, DecryptingKey, DecryptionContext, EncryptingKey, EncryptionContext,
        UnboundCipherKey,
    },
    hkdf, hmac,
    iv::FixedLength,
    rand,
};
use icu_normalizer::ComposingNormalizerBorrowed;

const SHORT: &str = "Ten PIN jest za krótki dla tego klucza.";
const LONG: &str = "Ten PIN jest za długi dla klucza sprzętowego.";

/// The PIN as CTAP2 takes it: in NFC, and from four characters, or as many as
/// the key asks for, to 63 bytes. One of another shape is no key's PIN, so it
/// is not worth one of the few tries.
pub(super) fn shaped(pin: &str, least: u64) -> ResultWire<Zeroizing<String>> {
    if pin.len() > 1024 || pin.contains('\0') {
        return Err(LONG);
    }
    // NFC makes a letter three times as long at most. With the room set aside
    // no copy is left where a growing string was.
    let mut ready = Zeroizing::new(String::with_capacity(3 * pin.len()));
    ComposingNormalizerBorrowed::new_nfc()
        .normalize_to(pin, &mut *ready)
        .map_err(|_| LONG)?;
    if ready.len() > 63 {
        return Err(LONG);
    }
    if (ready.chars().count() as u64) < least.max(4) {
        return Err(SHORT);
    }
    Ok(ready)
}
/// What a key compares a PIN by.
pub(super) fn hash(pin: &str) -> Zeroizing<[u8; 16]> {
    let mut hash = Zeroizing::new([0; 16]);
    hash.copy_from_slice(&digest(&SHA256, pin.as_bytes()).as_ref()[..16]);
    hash
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Protocol {
    One = 1,
    Two = 2,
}
impl Protocol {
    pub(super) fn numbered(number: u64) -> Option<Self> {
        match number {
            1 => Some(Self::One),
            2 => Some(Self::Two),
            _ => None,
        }
    }
    /// A token as the key gave it, if it is as long as one can be.
    pub(super) fn token(self, token: Zeroizing<Vec<u8>>) -> Option<Zeroizing<Vec<u8>>> {
        let fits = token.len() == 32 || (self == Self::One && token.len() == 16);
        fits.then_some(token)
    }
    /// Shows the key that a request comes from who was given the token.
    pub(super) fn sign(self, token: &[u8], message: &[u8]) -> Vec<u8> {
        let tag = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, token), message);
        let length = match self {
            Self::One => 16,
            Self::Two => 32,
        };
        tag.as_ref()[..length].to_vec()
    }
}

/// A public point's two halves.
pub(super) struct Point(pub(super) [u8; 32], pub(super) [u8; 32]);
impl Point {
    pub(super) fn of(key: &PrivateKey) -> Option<Self> {
        let point = key.compute_public_key().ok()?;
        let (x, y) = point.as_ref().strip_prefix(&[4])?.split_at_checked(32)?;
        Some(Self(x.try_into().ok()?, y.try_into().ok()?))
    }
}

/// The secret both sides reach without sending it.
pub(super) struct Shared {
    pub(super) protocol: Protocol,
    key: Zeroizing<[u8; 32]>,
}
impl Shared {
    /// Nothing if the other side's point is not on the curve.
    pub(super) fn with(protocol: Protocol, own: &PrivateKey, point: &Point) -> Option<Self> {
        let point = [&[4][..], &point.0, &point.1].concat();
        agree(own, UnparsedPublicKey::new(&ECDH_P256, point), (), |z| {
            let mut key = Zeroizing::new([0; 32]);
            match protocol {
                Protocol::One => key.copy_from_slice(digest(&SHA256, z).as_ref()),
                Protocol::Two => hkdf::Salt::new(hkdf::HKDF_SHA256, &[0; 32])
                    .extract(z)
                    .expand(&[b"CTAP2 AES key"], hkdf::HKDF_SHA256)
                    .and_then(|okm| okm.fill(&mut *key))
                    .map_err(|_| ())?,
            }
            Ok(Self { protocol, key })
        })
        .ok()
    }
    pub(super) fn seal(&self, plain: &[u8]) -> Option<Vec<u8>> {
        let mut iv = [0; 16];
        let mut sealed = Vec::with_capacity(16 + plain.len());
        if self.protocol == Protocol::Two {
            rand::fill(&mut iv).ok()?;
            sealed.extend(iv);
        }
        let start = sealed.len();
        sealed.extend_from_slice(plain);
        let key = UnboundCipherKey::new(&AES_256, &*self.key).ok()?;
        EncryptingKey::cbc(key)
            .ok()?
            .less_safe_encrypt(
                &mut sealed[start..],
                EncryptionContext::Iv128(FixedLength::from(iv)),
            )
            .ok()?;
        Some(sealed)
    }
    pub(super) fn open(&self, sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
        let (iv, sealed) = match self.protocol {
            Protocol::One => (&[0; 16][..], sealed),
            Protocol::Two => sealed.split_at_checked(16)?,
        };
        let iv = FixedLength::try_from(iv).ok()?;
        let mut plain = Zeroizing::new(sealed.to_vec());
        let key = UnboundCipherKey::new(&AES_256, &*self.key).ok()?;
        DecryptingKey::cbc(key)
            .ok()?
            .decrypt(&mut plain, DecryptionContext::Iv128(iv))
            .ok()?;
        Some(plain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pin_of_a_shape_no_key_has_is_refused() {
        for (typed, least, wanted) in [
            ("", 4, Err(SHORT)),
            ("123", 4, Err(SHORT)),
            ("1234", 4, Ok("1234")),
            // A key may ask for more, never for less.
            ("12345", 6, Err(SHORT)),
            ("123456", 6, Ok("123456")),
            ("123", 0, Err(SHORT)),
            ("12\u{0}34", 4, Err(LONG)),
            // Composed as the key keeps it, and counted so.
            ("z\u{307}o\u{301}ł\u{105}", 4, Ok("żółą")),
            ("o\u{301}o\u{301}", 4, Err(SHORT)),
        ] {
            let shaped = shaped(typed, least);
            assert_eq!(
                shaped.as_ref().map(|pin| pin.as_str()),
                wanted.as_ref().copied()
            );
        }
        // Bytes, not characters: 31 letters and a digit are 63.
        assert!(shaped(&("ż".repeat(31) + "1"), 4).is_ok());
        assert_eq!(shaped(&"ż".repeat(32), 4).err(), Some(LONG));
        assert!(shaped(&"1".repeat(63), 4).is_ok());
        assert_eq!(shaped(&"1".repeat(64), 4).err(), Some(LONG));
        assert_eq!(shaped(&"1".repeat(100_000), 4).err(), Some(LONG));
    }

    #[test]
    fn both_sides_reach_one_secret_and_a_bad_point_none() {
        let [ours, theirs] = [(); 2].map(|()| PrivateKey::generate(&ECDH_P256).unwrap());
        let (us, them) = (Point::of(&ours).unwrap(), Point::of(&theirs).unwrap());
        for protocol in [Protocol::One, Protocol::Two] {
            let sealed = Shared::with(protocol, &ours, &them)
                .unwrap()
                .seal(&[9; 32])
                .unwrap();
            let shared = Shared::with(protocol, &theirs, &us).unwrap();
            assert_eq!(*shared.open(&sealed).unwrap(), [9; 32]);
            for cut in [1, 15, 17, 31] {
                let sealed = &sealed[..sealed.len() - cut];
                assert!(shared.open(sealed).is_none(), "{cut}");
            }
            let mut off = Point(them.0, them.1);
            off.1[31] ^= 1;
            assert!(Shared::with(protocol, &ours, &off).is_none());
            assert!(Shared::with(protocol, &ours, &Point([0; 32], [0; 32])).is_none());
        }
        for (protocol, length, fits) in [
            (Protocol::One, 16, true),
            (Protocol::One, 32, true),
            (Protocol::Two, 32, true),
            (Protocol::Two, 16, false),
            (Protocol::One, 0, false),
            (Protocol::Two, 48, false),
        ] {
            let token = Zeroizing::new(vec![0; length]);
            assert_eq!(protocol.token(token).is_some(), fits);
        }
    }
}
