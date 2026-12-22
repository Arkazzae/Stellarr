//! Keys this device keeps between sign-ins, as the web client keeps them in
//! IndexedDB. The system keystore guards one random wrapping key per instance
//! and account. The validated account backup payload and this device's key
//! are sealed with it in a local file, so the keystore never holds them.
//! Confirmed safety codes hold no secret and stay in a plain file beside it.
//! Signing out deletes the wrapping key and the sealed file. Confirmations
//! remain, as on the web.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;

use super::*;
use serde::Serialize;
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

pub type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T, Fault>> + Send + 'a>>;

/// Why keys stay in memory until sign-out or exit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The app did not ask to keep keys, as in tests.
    Off,
    /// The system has no keystore service.
    Missing,
    /// The Secret Service keyring or the keychain is locked. Windows DPAPI
    /// has no locked state.
    #[cfg(any(target_os = "linux", target_os = "macos", test))]
    Locked,
    /// The person did not let the app read its key in the keychain. Only
    /// macOS asks.
    #[cfg(any(target_os = "macos", test))]
    Refused,
    /// Reading or writing failed.
    Failed,
}

/// Where this device keeps its encryption keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    /// Sealed on disk under a wrapping key held by the system keystore.
    System,
    /// In memory for this session only.
    Session(Fault),
}

/// One secret per item. Implementations never see account or device keys.
pub trait Keystore: Send + Sync {
    fn load<'a>(&'a self, item: &'a str) -> Pending<'a, Option<Bytes>>;
    fn save<'a>(&'a self, item: &'a str, secret: &'a [u8]) -> Pending<'a, ()>;
    fn delete<'a>(&'a self, item: &'a str) -> Pending<'a, ()>;
}

/// The keystore of a session without one, and the fake one in tests.
#[derive(Default)]
pub struct Memory {
    items: Mutex<HashMap<String, Bytes>>,
    fault: Mutex<Option<Fault>>,
}
impl Memory {
    #[cfg(test)]
    pub(crate) fn fail(&self, fault: Option<Fault>) {
        *self.fault.lock().unwrap() = fault;
    }
    #[cfg(test)]
    pub(crate) fn holds(&self, item: &str) -> bool {
        self.items.lock().unwrap().contains_key(item)
    }
    fn with<T>(&self, job: impl FnOnce(&mut HashMap<String, Bytes>) -> T) -> Result<T, Fault> {
        if let Some(fault) = *self.fault.lock().map_err(|_| Fault::Failed)? {
            return Err(fault);
        }
        Ok(job(&mut *self.items.lock().map_err(|_| Fault::Failed)?))
    }
}
impl Keystore for Memory {
    fn load<'a>(&'a self, item: &'a str) -> Pending<'a, Option<Bytes>> {
        Box::pin(std::future::ready(self.with(|m| m.get(item).cloned())))
    }
    fn save<'a>(&'a self, item: &'a str, secret: &'a [u8]) -> Pending<'a, ()> {
        let secret = Zeroizing::new(secret.to_vec());
        Box::pin(std::future::ready(self.with(|m| {
            m.insert(item.to_owned(), secret);
        })))
    }
    fn delete<'a>(&'a self, item: &'a str) -> Pending<'a, ()> {
        Box::pin(std::future::ready(self.with(|m| {
            m.remove(item);
        })))
    }
}

static KEEP: AtomicBool = AtomicBool::new(false);

/// Keeps this device's encryption keys between sign-ins. Without this call,
/// as in tests, keys stay in memory until sign-out or exit.
pub fn keep_on_device() {
    KEEP.store(true, Ordering::Relaxed)
}

/// Whether the app asked to keep things on this device; tests do not.
pub(crate) fn kept_on_device() -> bool {
    KEEP.load(Ordering::Relaxed)
}

// A keystore that does not answer must not hold up sign-in or unlocking. On
// macOS it may be the person who has not answered yet: after an update the
// system asks for their password first.
const PATIENCE: std::time::Duration =
    std::time::Duration::from_secs(if cfg!(target_os = "macos") { 60 } else { 3 });
pub(crate) async fn timed<T>(job: Pending<'_, T>) -> Result<T, Fault> {
    tokio::time::timeout(PATIENCE, job)
        .await
        .unwrap_or(Err(Fault::Failed))
}

pub(crate) fn directory() -> Option<PathBuf> {
    Some(crate::system::data_dir()?.join("e2ee"))
}

#[cfg(target_os = "linux")]
pub(crate) fn system(_: &Path) -> Option<Arc<dyn Keystore>> {
    Some(Arc::new(linux::SecretService))
}
#[cfg(windows)]
pub(crate) fn system(dir: &Path) -> Option<Arc<dyn Keystore>> {
    Some(Arc::new(windows::Dpapi(dir.to_owned())))
}
#[cfg(target_os = "macos")]
pub(crate) fn system(dir: &Path) -> Option<Arc<dyn Keystore>> {
    Some(Arc::new(macos::Keychain(dir.to_owned())))
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub(crate) fn system(_: &Path) -> Option<Arc<dyn Keystore>> {
    None
}

// Names files and keystore items without revealing the instance or account.
fn item(origin: &str, user: &str) -> String {
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    for part in ["stellarr/e2ee/local/v1", origin, user] {
        hash.update(&(part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    data_encoding::HEXLOWER.encode(&hash.finish().as_ref()[..16])
}

pub(crate) fn read_limited(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > limit {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    std::fs::File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

pub(crate) fn store_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)?;
    let tmp = path.with_extension(uuid::Uuid::new_v4().to_string());
    let mut options = std::fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.create_new(true).write(true).open(&tmp)?;
    let result = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    let result = result.and_then(|_| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result
}

// An unremovable file still needs the deleted wrapping key.
pub(crate) fn remove(path: &Path) {
    let _ = std::fs::remove_file(path);
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Local<'a> {
    version: u8,
    #[serde(borrow)]
    account: Option<Kept<'a>>,
    #[serde(borrow)]
    device: Option<Kept<'a>>,
}
// The account entry carries the exact backup payload, the device entry the
// raw private scalar. Both are bound to a public key the server reports.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept<'a> {
    #[serde(default)]
    key_id: &'a str,
    public_key: &'a str,
    secret: &'a str,
}
struct Entry {
    key_id: String,
    public_key: String,
    secret: Bytes,
}

pub(crate) struct Locker {
    store: Arc<dyn Keystore>,
    dir: Option<PathBuf>,
    item: String,
    storage: Storage,
    wrap: Option<Bytes>,
    // The sealed entries when nothing is written to disk.
    sealed: Option<Value>,
    // How many account keys were kept here since the sign-in.
    kept: u32,
    pub(super) trust: Trust,
}
impl Default for Locker {
    fn default() -> Self {
        Self::session(Fault::Off)
    }
}
impl Locker {
    fn session(fault: Fault) -> Self {
        Self {
            store: Arc::new(Memory::default()),
            dir: None,
            item: String::new(),
            storage: Storage::Session(fault),
            wrap: None,
            sealed: None,
            kept: 0,
            trust: Trust::default(),
        }
    }

    /// Reads the wrapping key once per sign-in. A missing, locked or failing
    /// keystore leaves keys in memory for this session.
    pub(crate) async fn open(origin: &str, user: &str) -> Self {
        if !KEEP.load(Ordering::Relaxed) {
            return Self::default();
        }
        let Some(dir) = directory() else {
            return Self::session(Fault::Missing);
        };
        match system(&dir) {
            Some(store) => Self::with(store, dir, origin, user).await,
            None => {
                let mut locker = Self::session(Fault::Missing);
                locker.trust = Trust::load(dir.join(format!("{}.trust", item(origin, user))));
                locker
            }
        }
    }

    pub(crate) async fn with(
        store: Arc<dyn Keystore>,
        dir: PathBuf,
        origin: &str,
        user: &str,
    ) -> Self {
        let item = item(origin, user);
        let mut locker = Self {
            trust: Trust::load(dir.join(format!("{item}.trust"))),
            store,
            dir: Some(dir),
            item,
            storage: Storage::System,
            wrap: None,
            sealed: None,
            kept: 0,
        };
        match timed(locker.store.load(&locker.item)).await {
            Ok(Some(key)) if key.len() == 32 => locker.wrap = Some(key),
            // Without its wrapping key a sealed file opens nothing.
            Ok(_) => locker.remove_file(),
            Err(fault) => locker.storage = Storage::Session(fault),
        }
        locker
    }

    /// Whether there are keys here that nothing but this value holds.
    pub(super) fn in_memory(&self) -> bool {
        self.sealed.is_some()
    }
    pub(super) fn storage(&self) -> Storage {
        self.storage
    }

    fn file(&self) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join(format!("{}.keys", self.item)))
    }
    fn remove_file(&mut self) {
        if let Some(path) = self.file() {
            remove(&path)
        }
        self.sealed = None;
    }
    fn aad(&self) -> String {
        format!("stellarr/e2ee/local/v1|{}", self.item)
    }

    fn local(&self) -> Option<Bytes> {
        let wrap = self.wrap.as_ref()?;
        let sealed = if self.storage == Storage::System {
            serde_json::from_slice(&read_limited(&self.file()?, 64 * 1024)?).ok()?
        } else {
            self.sealed.clone()?
        };
        open(wrap, &sealed, self.aad().as_bytes()).ok()
    }

    fn entries(&self) -> (Option<Entry>, Option<Entry>) {
        let Some(local) = self.local() else {
            return (None, None);
        };
        let Ok(parsed) = serde_json::from_slice::<Local>(&local) else {
            return (None, None);
        };
        if parsed.version != 1 {
            return (None, None);
        }
        let entry = |kept: Option<Kept>| {
            let kept = kept?;
            Some(Entry {
                key_id: kept.key_id.to_owned(),
                public_key: kept.public_key.to_owned(),
                secret: decode(kept.secret).ok()?,
            })
        };
        (entry(parsed.account), entry(parsed.device))
    }

    async fn write(&mut self, account: Option<&Entry>, device: Option<&Entry>) {
        if account.is_none() && device.is_none() {
            return self.remove_file();
        }
        let size = |e: Option<&Entry>| {
            e.map_or(0, |e| {
                e.key_id.len() + e.public_key.len() + e.secret.len().div_ceil(3) * 4 + 64
            })
        };
        let mut body = Zeroizing::new(String::with_capacity(32 + size(account) + size(device)));
        body.push_str(r#"{"version":1"#);
        for (name, entry) in [("account", account), ("device", device)] {
            let Some(entry) = entry else { continue };
            // Both interpolated fields are restricted to safe ASCII. Keep the
            // secret in this single, pre-sized, zeroizing buffer.
            if !(entry.key_id.is_empty() || http::valid_id(&entry.key_id))
                || !decode(&entry.public_key).is_ok_and(|k| k.len() == 32)
            {
                return;
            }
            body.push_str(r#",""#);
            body.push_str(name);
            body.push_str(r#"":{"keyId":""#);
            body.push_str(&entry.key_id);
            body.push_str(r#"","publicKey":""#);
            body.push_str(&entry.public_key);
            body.push_str(r#"","secret":""#);
            BASE64.encode_append(&entry.secret, &mut body);
            body.push_str(r#""}"#);
        }
        body.push('}');
        if self.wrap.is_none() {
            let Ok(key) = setup::random::<32>() else {
                return;
            };
            let key = Zeroizing::new(key.to_vec());
            if self.storage == Storage::System
                && let Err(fault) = timed(self.store.save(&self.item, &key)).await
            {
                self.storage = Storage::Session(fault);
            }
            self.wrap = Some(key);
        }
        let Some(wrap) = &self.wrap else { return };
        let Ok(sealed) = seal(wrap, body.as_bytes(), self.aad().as_bytes()) else {
            return;
        };
        if self.storage == Storage::System {
            if let Some(path) = self.file()
                && store_file(&path, sealed.to_string().as_bytes()).is_ok()
            {
                return;
            }
            self.storage = Storage::Session(Fault::Failed);
        }
        self.sealed = Some(sealed);
    }

    /// Counts up with every account key kept here.
    pub(super) fn kept(&self) -> u32 {
        self.kept
    }
    /// Whether the account key kept here is the one `own` names.
    pub(super) fn holds(&self, own: &Value) -> bool {
        (self.entries().0).is_some_and(|k| {
            own["keyId"] == k.key_id.as_str() && own["publicKey"] == k.public_key.as_str()
        })
    }

    /// The account key kept for `own`, the server's current account key. A
    /// copy for any other key is deleted: a reset elsewhere left it behind.
    pub(super) async fn account(&mut self, own: &Value) -> ResultWire<Option<Account>> {
        let (account, device) = self.entries();
        let Some(kept) = account else {
            return Ok(None);
        };
        if kept.key_id != field(own, "keyId")? || kept.public_key != field(own, "publicKey")? {
            self.write(None, device.as_ref()).await;
            return Ok(None);
        }
        account_payload(kept.secret, own).map(Some)
    }

    /// Keeps a backup payload that opens `own`, and nothing else.
    pub(super) async fn keep(&mut self, own: &Value, payload: &[u8]) {
        let (Ok(key_id), Ok(public_key)) = (field(own, "keyId"), field(own, "publicKey")) else {
            return;
        };
        if account_payload(Zeroizing::new(payload.to_vec()), own).is_err() {
            return;
        }
        let account = Entry {
            key_id: key_id.to_owned(),
            public_key: public_key.to_owned(),
            secret: Zeroizing::new(payload.to_vec()),
        };
        let (_, device) = self.entries();
        self.write(Some(&account), device.as_ref()).await;
        self.kept += 1;
    }

    pub(super) fn device(&self) -> Option<(PrivateKey, String)> {
        let device = self.entries().1?;
        let private = PrivateKey::from_private_key(&X25519, &device.secret).ok()?;
        let public = BASE64.encode(private.compute_public_key().ok()?.as_ref());
        (public == device.public_key).then_some((private, public))
    }

    pub(super) async fn keep_device(&mut self, public: &str, raw: &[u8]) {
        let device = Entry {
            key_id: String::new(),
            public_key: public.to_owned(),
            secret: Zeroizing::new(raw.to_vec()),
        };
        let (account, _) = self.entries();
        self.write(account.as_ref(), Some(&device)).await;
    }

    /// Sign-out: the wrapping key and the sealed file go. The file goes even
    /// when the keystore cannot be reached, which leaves the key useless.
    pub(crate) async fn forget(&mut self) {
        let _ = timed(self.store.delete(&self.item)).await;
        self.remove_file();
        self.wrap = None;
    }
}

/// Explicit safety code confirmations, peer bindings and previously seen peer
/// account keys. Public data only, so it survives sign-out.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Trust {
    #[serde(skip)]
    path: Option<PathBuf>,
    // A file that is there but does not read is never written over: everyone
    // counts as said to differ until a code is confirmed, which sets it
    // aside and starts a new one.
    #[serde(skip)]
    damaged: bool,
    version: u8,
    verified: BTreeMap<String, Verified>,
    peers: BTreeMap<String, String>,
    known: BTreeMap<String, Vec<Value>>,
    // The conversations encrypted here once: true until the switch-off is
    // accepted on this device, then false. The web keeps no such mark.
    sealed: BTreeMap<String, bool>,
    // A file that did not read stood here before this one, or stands here
    // now. What it said is not known, so a conversation `sealed` does not
    // name counts as one that was encrypted.
    lost: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Verified {
    /// None once the codes were said to differ, as the web stores it.
    pub(super) code: Option<String>,
    pub(super) previous: Vec<String>,
    pub(super) at: String,
    /// This device's consent to plaintext with the person, as the web keeps
    /// it on the same record (store.ts 38–48).
    #[serde(default, rename = "plaintextAllowed")]
    pub(super) plain: bool,
}
const KNOWN: usize = 16;
// People and conversations kept, so the file stays under the size it is
// read at: each person takes at most a few kilobytes.
const PEOPLE: usize = 2048;
const TRUST_LIMIT: u64 = 8 << 20;
// What a damaged file says of everyone.
static DAMAGED: Verified = Verified {
    code: None,
    previous: Vec::new(),
    at: String::new(),
    plain: false,
};
/// A confirmation, a binding or a report that could not be kept on this
/// device: nothing changes until it can be.
pub(crate) const TRUST: &str = "Nie udało się zapisać kodu bezpieczeństwa na tym urządzeniu.";

fn safety_code(code: &str) -> bool {
    code.len() == 71
        && code.split(' ').count() == 12
        && code
            .split(' ')
            .all(|g| g.len() == 5 && g.bytes().all(|b| b.is_ascii_digit()))
}
fn public_key(key: &Value) -> Option<Value> {
    let id = key["keyId"].as_str()?;
    let public = key["publicKey"].as_str()?;
    (http::valid_id(id)
        && key["algorithm"] == "x25519"
        && BASE64.decode(public.as_bytes()).ok()?.len() == 32)
        .then(|| json!({"keyId":id,"algorithm":"x25519","publicKey":public}))
}

// Where a damaged file is set aside.
fn aside(path: &Path) -> PathBuf {
    path.with_extension("trust.damaged")
}

impl Trust {
    // No file yet is an empty one. One that does not read, is too large, was
    // changed or holds anything invalid is damaged, not missing. So is one
    // set aside before a new file could be written in its place.
    fn load(path: PathBuf) -> Self {
        let missing = |path: &Path| {
            (path.symlink_metadata()).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        };
        let read = if missing(&path) && missing(&aside(&path)) {
            Some(Self::default())
        } else {
            read_limited(&path, TRUST_LIMIT).and_then(|bytes| Self::read(&bytes))
        };
        let mut trust = read.unwrap_or_else(|| Self {
            damaged: true,
            lost: true,
            ..Self::default()
        });
        trust.path = Some(path);
        trust
    }
    // The first line is the digest of the rest, so that a file changed on
    // the disk does not read as a whole one with less in it. It holds no
    // secret: whoever can write this file could write the line as well.
    fn read(bytes: &[u8]) -> Option<Self> {
        let end = bytes.iter().position(|b| *b == b'\n')?;
        let (line, body) = (&bytes[..end], &bytes[end + 1..]);
        if line != Self::digest_line(body).as_bytes() {
            return None;
        }
        serde_json::from_slice(body).ok().filter(Self::valid)
    }
    fn digest_line(body: &[u8]) -> String {
        BASE64.encode(digest::digest(&digest::SHA256, body).as_ref())
    }
    fn valid(&self) -> bool {
        self.version == 1
            && self.verified.len() <= PEOPLE
            && self.peers.len() <= PEOPLE
            && self.known.len() <= PEOPLE
            && self.sealed.len() <= PEOPLE
            && self.sealed.keys().all(|id| http::valid_id(id))
            && self.verified.iter().all(|(peer, v)| {
                http::valid_id(peer)
                    && v.code.as_deref().is_none_or(safety_code)
                    && v.previous.len() <= KNOWN
                    && v.previous.iter().all(|c| safety_code(c))
                    && v.at.len() <= 64
            })
            && self
                .peers
                .iter()
                .all(|(id, peer)| http::valid_id(id) && http::valid_id(peer))
            && self.known.iter().all(|(peer, keys)| {
                http::valid_id(peer)
                    && keys.len() <= KNOWN
                    && keys.iter().all(|k| public_key(k).as_ref() == Some(k))
            })
    }
    // Written whole, or not at all: a damaged file stays as it is.
    fn save(&mut self) -> ResultWire<()> {
        if self.damaged {
            return Err(TRUST);
        }
        self.version = 1;
        let Some(path) = &self.path else {
            return Ok(());
        };
        let body = serde_json::to_vec(self).map_err(|_| TRUST)?;
        let bytes = [Self::digest_line(&body).as_bytes(), b"\n", &body[..]].concat();
        if bytes.len() as u64 > TRUST_LIMIT {
            return Err(TRUST);
        }
        store_file(path, &bytes).map_err(|_| TRUST)
    }

    /// Whether the file did not read. Everyone counts as said to differ
    /// until a code is confirmed.
    #[cfg(test)]
    pub(super) fn damaged(&self) -> bool {
        self.damaged
    }

    /// Pins the participant of a conversation on first use. A pin that
    /// cannot be kept refuses. Nothing is pinned while the file is damaged,
    /// where everyone counts as said to differ anyway.
    pub(super) fn bind(&mut self, conversation: &str, peer: &str) -> ResultWire<bool> {
        if let Some(bound) = self.peers.get(conversation) {
            return Ok(bound == peer);
        }
        if self.damaged {
            return Ok(true);
        }
        if self.peers.len() >= PEOPLE {
            return Err(TRUST);
        }
        self.peers.insert(conversation.into(), peer.into());
        if let Err(error) = self.save() {
            self.peers.remove(conversation);
            return Err(error);
        }
        Ok(true)
    }

    // The conversation bound to someone else, as another device's state
    // could leave it.
    #[cfg(test)]
    pub(super) fn rebind(&mut self, conversation: &str, peer: &str) {
        self.peers.insert(conversation.into(), peer.into());
    }

    /// A confirmed code that no longer matches must be compared again. Codes
    /// said to differ never match.
    pub(super) fn changed(&self, peer: &str, code: &str) -> bool {
        self.verification(peer)
            .is_some_and(|v| v.code.as_deref() != Some(code))
    }

    /// Kept on this device before it counts. Confirming a code is the way
    /// out of a damaged file: that file is set aside, under `.damaged`, and
    /// a new one starts with this confirmation and with what was said of
    /// plaintext in this session.
    pub(super) fn verify(&mut self, peer: &str, code: &str) -> ResultWire<()> {
        let damaged = self.damaged;
        if damaged {
            let path = self.path.as_ref().ok_or(TRUST)?;
            match std::fs::rename(path, aside(path)) {
                // Set aside already, when the new file could not be written.
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(TRUST),
                _ => self.damaged = false,
            }
        }
        let kept = self.record(peer, Some(code));
        self.damaged = damaged && kept.is_err();
        kept
    }

    /// The codes differ: kept like a confirmation, so the block outlives a
    /// restart until the code is compared and confirmed again.
    pub(super) fn differ(&mut self, peer: &str) -> ResultWire<()> {
        self.record(peer, None)
    }

    // As the web: the code it replaces joins the earlier ones. Nothing
    // changes unless it is kept.
    fn record(&mut self, peer: &str, code: Option<&str>) -> ResultWire<()> {
        if self.damaged || !self.verified.contains_key(peer) && self.verified.len() >= PEOPLE {
            return Err(TRUST);
        }
        let mut previous = Vec::new();
        let old = self.verified.remove(peer);
        for c in (old.iter()).flat_map(|o| o.previous.iter().chain(&o.code)) {
            if !previous.contains(c) {
                previous.push(c.clone());
            }
        }
        previous.retain(|c| Some(c.as_str()) != code);
        if previous.len() > KNOWN {
            previous.drain(..previous.len() - KNOWN);
        }
        self.verified.insert(
            peer.into(),
            Verified {
                code: code.map(Into::into),
                previous,
                at: jiff::Timestamp::now().to_string(),
                plain: false,
            },
        );
        let saved = self.save();
        if saved.is_err() {
            match old {
                Some(old) => self.verified.insert(peer.into(), old),
                None => self.verified.remove(peer),
            };
        }
        saved
    }

    pub(super) fn verification(&self, peer: &str) -> Option<&Verified> {
        if self.damaged {
            return Some(&DAMAGED);
        }
        self.verified.get(peer)
    }

    /// As the web's history check: messages under a code may be read when
    /// nothing is kept for this person, or the code is the confirmed one or
    /// one confirmed before. Codes said to differ keep the earlier ones.
    pub(super) fn may_read(&self, peer: &str, code: &str) -> bool {
        self.verification(peer)
            .is_none_or(|v| v.code.as_deref() == Some(code) || v.previous.iter().any(|c| c == code))
    }

    /// The codes `may_read` accepts, or None when it accepts any.
    pub(super) fn readable(&self, peer: &str) -> Option<Vec<String>> {
        let v = self.verification(peer)?;
        Some(v.code.iter().chain(&v.previous).cloned().collect())
    }

    pub(super) fn known(&self, peer: &str) -> &[Value] {
        self.known.get(peer).map_or(&[], Vec::as_slice)
    }

    /// As the web's plaintextAllowed (client.ts): plaintext with
    /// someone whose code was compared here needs this device's consent,
    /// which outlives a restart. A conversation bound to someone else never
    /// has it. Beyond the web, neither does one that was encrypted here
    /// until its switch-off is accepted on this device, whatever the server
    /// says of it since. While the file is damaged that is every
    /// conversation, and what is accepted holds for this session.
    pub(super) fn plain_allowed(&self, conversation: &str, peer: &str) -> bool {
        self.peers
            .get(conversation)
            .is_none_or(|bound| bound == peer)
            && !self.was_sealed(conversation)
            && self.verified.get(peer).is_none_or(|v| v.plain)
    }
    fn was_sealed(&self, conversation: &str) -> bool {
        (self.sealed.get(conversation).copied()).unwrap_or(self.lost)
    }

    /// The conversation is encrypted: kept until its switch-off is accepted
    /// here, and the consent to plaintext with its person goes, as on the
    /// web (keysOf in client.ts). Without `peer` it is the person it is
    /// bound to.
    pub(super) fn seal(&mut self, conversation: &str, peer: Option<&str>) -> ResultWire<()> {
        self.mark(conversation, peer, true, false)
    }

    /// The switch-off accepted here: consent to plaintext with the person,
    /// kept on their record as the web's setPlaintextAllowed keeps it.
    pub(super) fn accept_plain(&mut self, conversation: &str, peer: &str) -> ResultWire<()> {
        self.mark(conversation, Some(peer), false, true)
    }

    /// Encryption asked for, or our own request taken back: the consent
    /// goes, as on the web (switchConversation in client.ts), and nothing
    /// changes for someone never compared here. While the file is damaged
    /// everyone counts as compared.
    pub(super) fn withdraw_plain(&mut self, conversation: &str) -> ResultWire<()> {
        let sealed = self.damaged || self.was_sealed(conversation);
        self.mark(conversation, None, sealed, false)
    }

    // Both in one write, or neither. A damaged file is never written and
    // need not be: it holds back every conversation it is not told of here.
    fn mark(
        &mut self,
        conversation: &str,
        peer: Option<&str>,
        sealed: bool,
        plain: bool,
    ) -> ResultWire<()> {
        let peer = peer.or(self.peer_of(conversation)).map(str::to_owned);
        let person = (peer.as_ref())
            .and_then(|peer| self.verified.get(peer))
            .is_some_and(|v| v.plain != plain);
        let moved = self.was_sealed(conversation) != sealed;
        if !moved && !person {
            return Ok(());
        }
        let before = (self.sealed.clone(), self.verified.clone());
        if moved {
            if self.sealed.len() >= PEOPLE && !self.sealed.contains_key(conversation) {
                return Err(TRUST);
            }
            self.sealed.insert(conversation.into(), sealed);
        }
        if let Some(v) = peer.and_then(|peer| self.verified.get_mut(&peer)) {
            v.plain = plain;
        }
        let saved = if self.damaged { Ok(()) } else { self.save() };
        if saved.is_err() {
            (self.sealed, self.verified) = before;
        }
        saved
    }

    /// The person a conversation is bound to here.
    pub(super) fn peer_of(&self, conversation: &str) -> Option<&str> {
        self.peers.get(conversation).map(String::as_str)
    }

    /// Remembers a person's public account key for history. One that cannot
    /// be kept is not remembered: it would only widen what history reads.
    pub(super) fn know(&mut self, peer: &str, key: &Value) {
        let Some(key) = public_key(key) else { return };
        if self.damaged
            || self.known(peer).contains(&key)
            || !self.known.contains_key(peer) && self.known.len() >= PEOPLE
        {
            return;
        }
        let before = self.known.get(peer).cloned();
        let seen = self.known.entry(peer.into()).or_default();
        if seen.len() >= KNOWN {
            seen.remove(0);
        }
        seen.push(key);
        if self.save().is_err() {
            match before {
                Some(before) => self.known.insert(peer.into(), before),
                None => self.known.remove(peer),
            };
        }
    }
}
