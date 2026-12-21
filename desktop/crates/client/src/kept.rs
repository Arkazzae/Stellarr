//! What this device keeps between runs for signing in, as the web keeps its
//! session cookie and the address it was opened at.
//!
//! The session of a sign-in with "keep me signed in" is sealed in a file only
//! this user can read, under a random wrapping key that the system keystore
//! holds: the keystore that guards the encryption keys. Each kept session gets
//! a key of its own. Where there is no keystore nothing is kept, and a file
//! that does not open is deleted. Signing out, the server ending the session
//! and a sign-in without the choice delete the file and its key.
//!
//! The mark an instance sets on a device whose second step it should not ask
//! for again, which a browser keeps as a cookie, is sealed the same way, apart
//! from the session. Signing out leaves it, as it leaves the browser's. Where
//! it cannot be kept, it stays in memory until the app quits.
//!
//! The last instance signed in to is no secret and sits in the app's config.
//! Tests, which never call `keep_on_device`, keep all of it in memory.
#[cfg(test)]
mod tests;

use crate::e2ee::locker::{self, Keystore, Memory};
use crate::http::Api;
use reqwest::header::HeaderValue;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};
use zeroize::Zeroizing;

const SEALED_LIMIT: u64 = 16 * 1024;
const COOKIE_LIMIT: usize = 4096;
/// What is kept, which names its file and keystore item and is sealed in:
/// the session, and the mark of a remembered device.
pub(crate) const SESSION: &str = "session";
pub(crate) const TRUST: &str = "trust";

#[derive(Serialize, Deserialize)]
struct Sealed<'a> {
    origin: &'a str,
    cookie: &'a str,
}

/// Where sessions are kept: the keystore for their keys and the folder for
/// the sealed files, or memory for both.
#[derive(Clone)]
pub(crate) struct Shelf {
    store: Arc<dyn Keystore>,
    dir: Option<PathBuf>,
    memory: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

/// The shelf of this device, or None where nothing can be kept.
fn shelf() -> Option<Shelf> {
    if !locker::kept_on_device() {
        static MEMORY: OnceLock<Shelf> = OnceLock::new();
        return Some(
            MEMORY
                .get_or_init(|| Shelf::new(Arc::new(Memory::default()), None))
                .clone(),
        );
    }
    let dir = locker::directory()?.parent()?.join("session");
    Some(Shelf::new(locker::system(&dir)?, Some(dir)))
}

/// Names files and keystore items without revealing the instance.
fn name(origin: &str) -> String {
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    for part in ["stellarr/session", origin] {
        hash.update(&(part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    data_encoding::HEXLOWER.encode(&hash.finish().as_ref()[..16])
}

/// A session cookie as the server sets it: one `name=value` pair, printable,
/// with nothing that would start another.
fn cookie_pair(text: &str) -> bool {
    text.len() <= COOKIE_LIMIT
        && text
            .split_once('=')
            .is_some_and(|(name, _)| !name.is_empty())
        && text
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b';' | b',' | b'"' | b'\\'))
}

impl Shelf {
    pub(crate) fn new(store: Arc<dyn Keystore>, dir: Option<PathBuf>) -> Self {
        Self {
            store,
            dir,
            memory: Arc::default(),
        }
    }
    /// The file of `name`, a file name such as `{hash}.session`.
    fn file(&self, name: &str) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join(name))
    }
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        match self.file(name) {
            Some(path) => locker::read_limited(&path, SEALED_LIMIT),
            None => self.memory.lock().ok()?.get(name).cloned(),
        }
    }
    fn write(&self, name: &str, bytes: &[u8]) -> bool {
        match self.file(name) {
            Some(path) => locker::store_file(&path, bytes).is_ok(),
            None => self
                .memory
                .lock()
                .map(|mut m| {
                    m.insert(name.to_owned(), bytes.to_vec());
                })
                .is_ok(),
        }
    }
    fn erase(&self, name: &str) {
        match self.file(name) {
            Some(path) => locker::remove(&path),
            None => {
                if let Ok(mut m) = self.memory.lock() {
                    m.remove(name);
                }
            }
        }
    }

    /// Seals `cookie` as the `what` kept for `origin`, under a new key.
    /// False when the keystore or the disk refused, and nothing is kept.
    pub(crate) async fn keep(&self, what: &str, origin: &str, cookie: &HeaderValue) -> bool {
        let (name, item) = names(what, origin);
        let Some(text) = cookie.to_str().ok().filter(|t| cookie_pair(t)) else {
            self.forget(what, origin).await;
            return false;
        };
        let Ok(body) = serde_json::to_vec(&Sealed {
            origin,
            cookie: text,
        }) else {
            return false;
        };
        let body = Zeroizing::new(body);
        let mut key = Zeroizing::new([0u8; 32]);
        if ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut *key).is_err() {
            return false;
        }
        let Ok(sealed) = crate::e2ee::seal(&*key, &body, aad(what, &item).as_bytes()) else {
            return false;
        };
        // The key goes first: a file the keystore holds no key for opens
        // nothing, and is deleted when it is read.
        if locker::timed(self.store.save(&item, &*key)).await.is_err()
            || !self.write(&name, sealed.to_string().as_bytes())
        {
            self.forget(what, origin).await;
            return false;
        }
        true
    }

    /// The `what` kept for `origin`. A file that does not open, or opens to
    /// anything but a cookie of this instance, is deleted with its key. A
    /// keystore that cannot answer now leaves both for the next run.
    pub(crate) async fn take(&self, what: &str, origin: &str) -> Option<HeaderValue> {
        let (name, item) = names(what, origin);
        let Some(bytes) = self.read(&name) else {
            // A file too large, or not a file at all, is of no use. Without
            // one the keystore is not asked: a key left behind is replaced by
            // the next one kept.
            if self
                .file(&name)
                .is_some_and(|p| p.symlink_metadata().is_ok())
            {
                self.forget(what, origin).await;
            }
            return None;
        };
        let key = match locker::timed(self.store.load(&item)).await {
            Ok(Some(key)) if key.len() == 32 => key,
            Ok(_) => {
                self.forget(what, origin).await;
                return None;
            }
            Err(_) => return None,
        };
        let opened = serde_json::from_slice::<serde_json::Value>(&bytes)
            .ok()
            .and_then(|sealed| crate::e2ee::open(&key, &sealed, aad(what, &item).as_bytes()).ok())
            .and_then(|plain| {
                let kept: Sealed = serde_json::from_slice(&plain).ok()?;
                if kept.origin != origin || !cookie_pair(kept.cookie) {
                    return None;
                }
                HeaderValue::from_str(kept.cookie).ok()
            });
        match opened {
            Some(mut cookie) => {
                cookie.set_sensitive(true);
                Some(cookie)
            }
            None => {
                self.forget(what, origin).await;
                None
            }
        }
    }

    /// Deletes the `what` kept for `origin` and its key. The file goes even
    /// when the keystore cannot be reached, which leaves the key useless.
    pub(crate) async fn forget(&self, what: &str, origin: &str) {
        let (name, item) = names(what, origin);
        let _ = locker::timed(self.store.delete(&item)).await;
        self.erase(&name);
    }
}

/// The file and keystore item of the `what` kept for `origin`.
fn names(what: &str, origin: &str) -> (String, String) {
    let name = name(origin);
    (format!("{name}.{what}"), format!("{what}-{name}"))
}

/// What the seal is bound to: the kind and the keystore item it belongs to.
fn aad(what: &str, item: &str) -> String {
    format!("stellarr/{what}|{item}")
}

/// Whether a session is kept for the instance at `address`, so the app can
/// open on its outline rather than on the sign-in form. The keystore is not
/// asked: one that then opens nothing leads to the form after all.
pub fn keeps_session(address: &str) -> bool {
    let Ok(origin) = crate::http::origin(address) else {
        return false;
    };
    let name = names(SESSION, &origin).0;
    shelf().is_some_and(|shelf| match shelf.file(&name) {
        Some(path) => path.symlink_metadata().is_ok_and(|file| file.is_file()),
        None => shelf.read(&name).is_some(),
    })
}

/// The session this device kept for `origin`, if any still opens.
pub(crate) async fn take(origin: &str) -> Option<HeaderValue> {
    shelf()?.take(SESSION, origin).await
}

/// Deletes the session this device kept for `origin`.
pub(crate) async fn forget(origin: &str) {
    if let Some(shelf) = shelf() {
        shelf.forget(SESSION, origin).await
    }
}

/// A kept session opened: its instance is the one to open next time again.
pub(crate) fn opened(origin: &str) {
    remember_instance(origin);
}

/// Marks of remembered devices that could not be kept on this device, by
/// instance, for the rest of this run.
static MARKS: Mutex<BTreeMap<String, HeaderValue>> = Mutex::new(BTreeMap::new());

/// The mark `origin` set on this device to skip its second step, if any.
pub(crate) async fn trusted(origin: &str) -> Option<HeaderValue> {
    let held = MARKS
        .lock()
        .ok()
        .and_then(|marks| marks.get(origin).cloned());
    if held.is_some() {
        return held;
    }
    shelf()?.take(TRUST, origin).await
}

/// Keeps the mark `origin` set when the person asked it to remember this
/// device, in place of any earlier one; in memory when it cannot be kept.
pub(crate) async fn trust(origin: &str, mark: &HeaderValue) {
    let kept = match shelf() {
        Some(shelf) => shelf.keep(TRUST, origin, mark).await,
        None => false,
    };
    hold(origin, mark, kept);
}

fn hold(origin: &str, mark: &HeaderValue, kept: bool) {
    if let Ok(mut marks) = MARKS.lock() {
        if kept {
            marks.remove(origin);
        } else {
            marks.insert(origin.to_owned(), mark.clone());
        }
    }
}

/// A sign-in went through: the instance becomes the one to open next time,
/// and its session is kept when the person chose so, or else forgotten.
pub(crate) async fn signed_in(api: &Api, keep: bool) {
    remember_instance(&api.origin);
    let Some(shelf) = shelf() else { return };
    if keep {
        shelf.keep(SESSION, &api.origin, &api.cookie).await;
    } else {
        shelf.forget(SESSION, &api.origin).await;
    }
}

#[derive(Serialize, Deserialize)]
struct Config {
    origin: String,
}

fn config() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    }?;
    base.is_absolute()
        .then(|| base.join("stellarr").join("instance.json"))
}

static LAST: Mutex<Option<String>> = Mutex::new(None);

fn read_instance(path: &Path) -> Option<String> {
    let bytes = locker::read_limited(path, 4096)?;
    let config: Config = serde_json::from_slice(&bytes).ok()?;
    crate::http::origin(&config.origin).ok()
}

/// The instance this device last signed in to, to open the app at.
pub fn last_instance() -> Option<String> {
    if !locker::kept_on_device() {
        return LAST.lock().ok()?.clone();
    }
    read_instance(&config()?)
}

fn remember_instance(origin: &str) {
    if !locker::kept_on_device() {
        if let Ok(mut last) = LAST.lock() {
            *last = Some(origin.to_owned());
        }
        return;
    }
    let Some(path) = config() else { return };
    if let Ok(bytes) = serde_json::to_vec(&Config {
        origin: origin.to_owned(),
    }) {
        let _ = locker::store_file(&path, &bytes);
    }
}
