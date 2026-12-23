use data_encoding::HEXLOWER;
use ring::digest;
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    io::{self, Read, Write},
};

/// The SHA-256 of a file, written in lower-case hexadecimal.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Digest([u8; 32]);

impl Digest {
    /// The digest of everything in `from`, which also goes to `to`, and how
    /// many bytes that is. It stops with an error past `most` bytes, so that
    /// nobody's endless file fills a disk.
    pub fn copy(from: &mut dyn Read, to: &mut dyn Write, most: u64) -> io::Result<(Digest, u64)> {
        let mut sum = digest::Context::new(&digest::SHA256);
        let mut buffer = vec![0; 1 << 18];
        let mut size = 0;
        loop {
            let read = match from.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => &buffer[..read],
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            size += read.len() as u64;
            if size > most {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
            sum.update(read);
            to.write_all(read)?;
        }
        let sum = sum.finish();
        let sum = sum.as_ref().try_into().expect("SHA-256 has 32 bytes");
        Ok((Digest(sum), size))
    }

    /// The digest of bytes in memory.
    pub fn of(bytes: &[u8]) -> Digest {
        let sum = digest::digest(&digest::SHA256, bytes);
        Digest(sum.as_ref().try_into().expect("SHA-256 has 32 bytes"))
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&HEXLOWER.encode(&self.0))
    }
}

impl fmt::Debug for Digest {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl TryFrom<String> for Digest {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let bytes = HEXLOWER.decode(text.as_bytes()).ok();
        let bytes = bytes.and_then(|bytes| bytes.try_into().ok());
        bytes.map(Digest).ok_or("not a SHA-256")
    }
}

impl From<Digest> for String {
    fn from(digest: Digest) -> Self {
        digest.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_is_whole_or_refused() {
        // More than one buffer, and not a multiple of it.
        let bytes: Vec<u8> = (0..600_000u32).map(|n| n as u8).collect();
        let mut out = vec![];
        let (digest, size) = Digest::copy(&mut &bytes[..], &mut out, 600_000).unwrap();
        assert_eq!((digest, size), (Digest::of(&bytes), 600_000));
        assert!(out == bytes);
        let over = Digest::copy(&mut &bytes[..], &mut io::sink(), 599_999);
        assert_eq!(over.unwrap_err().kind(), io::ErrorKind::FileTooLarge);
    }

    #[test]
    fn a_digest_is_written_one_way() {
        // FIPS 180-2's example.
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(Digest::of(b"abc").to_string(), abc);
        assert_eq!(Digest::try_from(abc.to_owned()), Ok(Digest::of(b"abc")));
        for text in [&abc[1..], &abc.to_uppercase(), "", "zz"] {
            assert!(Digest::try_from(text.to_owned()).is_err(), "{text:?}");
        }
    }
}
