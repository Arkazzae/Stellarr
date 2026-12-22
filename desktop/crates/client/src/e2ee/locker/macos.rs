//! One random key in the login keychain, under which the secret of every
//! item is sealed in a file beside the sealed keys. The keychain lets an item
//! be read only by the build that made it, and a build without a developer's
//! signature is another one after every update. The system then asks the
//! person: once for the one key, not once for everything kept here.
use super::{Bytes, Fault, Keystore, Pending, read_limited, remove, store_file};
use crate::e2ee::{open, seal, setup::random};
use security_framework::{
    base::Error,
    passwords::{PasswordOptions, generic_password, set_generic_password_options},
};
use std::{path::PathBuf, sync::Mutex};
use zeroize::Zeroizing;

const SERVICE: &str = "online.stellarr.Stellarr";
const ACCOUNT: &str = "keys";
/// What the system's question and Keychain Access call it.
const LABEL: &str = "Stellarr Desktop";

pub(super) struct Keychain(pub(super) PathBuf);

/// The key, once the keychain gave it, or that the person refused it: a run
/// asks at most once.
static KEY: Mutex<Option<Result<Bytes, Fault>>> = Mutex::new(None);

fn entry() -> PasswordOptions {
    PasswordOptions::new_generic_password(SERVICE, ACCOUNT)
}

fn fault(error: Error) -> Fault {
    match error.code() {
        // errSecInteractionNotAllowed: locked, with nobody it may ask.
        -25308 => Fault::Locked,
        // errSecUserCanceled, errSecAuthFailed and errSecNoAccessForItem.
        -128 | -25293 | -25243 => Fault::Refused,
        _ => Fault::Failed,
    }
}

/// The key in the keychain. Without one there `make` puts a new one in.
fn key(make: bool) -> Result<Option<Bytes>, Fault> {
    // Held while the system asks: the answer is for everyone waiting.
    let mut known = KEY.lock().map_err(|_| Fault::Failed)?;
    if let Some(known) = &*known {
        return known.clone().map(Some);
    }
    let found = match generic_password(entry()) {
        Ok(key) => Ok(Some(Zeroizing::new(key))),
        // errSecItemNotFound
        Err(error) if error.code() == -25300 => Ok(None),
        Err(error) => Err(fault(error)),
    };
    let found = match found {
        Ok(Some(key)) if key.len() == 32 => Ok(key),
        Ok(_) if make => {
            let key = Zeroizing::new(random::<32>().map_err(|_| Fault::Failed)?.to_vec());
            let mut entry = entry();
            entry.set_label(LABEL);
            set_generic_password_options(&key, entry)
                .map(|()| key)
                .map_err(fault)
        }
        Ok(_) => return Ok(None),
        Err(fault) => Err(fault),
    };
    if matches!(found, Ok(_) | Err(Fault::Refused)) {
        *known = Some(found.clone());
    }
    found.map(Some)
}

/// On a thread of its own, not one of the runtime's: the system may be asking
/// the person, and quitting must not wait for the answer.
async fn apart<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, Fault> + Send + 'static,
) -> Result<T, Fault> {
    let (done, answer) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("stellarr-keychain".into())
        .spawn(move || {
            let _ = done.send(job());
        })
        .map_err(|_| Fault::Failed)?;
    answer.await.map_err(|_| Fault::Failed)?
}

fn aad(item: &str) -> String {
    format!("stellarr/keychain|{item}")
}

impl Keychain {
    fn path(&self, item: &str) -> PathBuf {
        self.0.join(format!("{item}.keychain"))
    }
}

impl Keystore for Keychain {
    fn load<'a>(&'a self, item: &'a str) -> Pending<'a, Option<Bytes>> {
        let (path, aad) = (self.path(item), aad(item));
        Box::pin(apart(move || {
            // Where nothing is kept, the keychain is not asked.
            if path.symlink_metadata().is_err() {
                return Ok(None);
            }
            let sealed = read_limited(&path, 4096).ok_or(Fault::Failed)?;
            let sealed = serde_json::from_slice(&sealed).map_err(|_| Fault::Failed)?;
            let Some(key) = key(false)? else {
                return Ok(None);
            };
            open(&key, &sealed, aad.as_bytes())
                .map(Some)
                .map_err(|_| Fault::Failed)
        }))
    }

    fn save<'a>(&'a self, item: &'a str, secret: &'a [u8]) -> Pending<'a, ()> {
        let (path, aad) = (self.path(item), aad(item));
        let secret = Zeroizing::new(secret.to_vec());
        Box::pin(apart(move || {
            let key = key(true)?.ok_or(Fault::Failed)?;
            let sealed = seal(&key, &secret, aad.as_bytes()).map_err(|_| Fault::Failed)?;
            store_file(&path, sealed.to_string().as_bytes()).map_err(|_| Fault::Failed)
        }))
    }

    fn delete<'a>(&'a self, item: &'a str) -> Pending<'a, ()> {
        let path = self.path(item);
        Box::pin(async move {
            remove(&path);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locked_a_refused_and_a_failing_keychain_are_told_apart() {
        for (code, told) in [
            (-25308, Fault::Locked),
            (-128, Fault::Refused),
            (-25293, Fault::Refused),
            (-25291, Fault::Failed),
        ] {
            assert_eq!(fault(Error::from_code(code)), told, "{code}");
        }
    }
}
