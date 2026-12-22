//! Words not sent yet, kept between runs as the web keeps them
//! (`stellarr-composer-drafts`, lib/platform/drafts.ts): one record for each
//! channel, thread and conversation of an account, encrypted conversations
//! included, every one sealed under a key only this device can use.
//!
//! The records lie in a folder of their instance that only this user can
//! read, under names that tell nothing. The system keystore holds the key,
//! as it holds the kept session's. Drafts last as long as the session: they
//! go to disk only for a sign-in kept on this device, and signing out or the
//! server ending the session deletes them with their key. Without a keystore,
//! or for a sign-in that is not kept, they stay in memory until the app quits.
//!
//! One thread does all of it in order, so an older edit can never land after
//! the delete for a delivered message. The newest words of a place replace
//! those still waiting. Edits wait a moment for the next ones; a delete goes
//! at once and never needs the key.
//!
//! Files wait with their words. Their bytes as they were added lie in sealed
//! files of their own beside the record, which names them in their order, so
//! an edit never writes them again. The words go first: a large file must not
//! hold them up. A file no record names goes when the drafts are next read.
#[cfg(test)]
mod tests;

use crate::chat_ops::{
    agenda::clock::{self, Timestamp},
    uploads::{Source, Waiting},
};
use crate::e2ee::locker::{self, Keystore};
use ring::aead;
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
        mpsc as std_mpsc,
    },
};
use tokio::{
    sync::{mpsc, oneshot},
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

/// How long an edit waits for the next one before it goes to disk.
const PAUSE: Duration = Duration::from_millis(400);
/// The longest record read back: a full field, escaped and sealed.
const RECORD: u64 = 1024 * 1024;
/// The largest file kept. The web keeps whatever the browser has room for;
/// no server takes a request larger than this, so a larger one never goes out.
const FILE: u64 = 128 * 1024 * 1024;
/// What a sealed file is longer by: its tag and its nonce.
const SEAL: u64 = 16 + 12;

/// Where words are being written, as the web's `draftScope` names it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    Channel {
        server: String,
        channel: String,
        /// The first message of the thread written in.
        thread: Option<String>,
    },
    Direct(String),
}

/// What waits in a field.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Draft {
    pub text: Zeroizing<String>,
    /// The language of a code message, empty when the reader is to guess it;
    /// none for plain words.
    pub code: Option<String>,
    /// When the message is to go out, if a time was chosen.
    pub at: Option<Timestamp>,
    /// The files to go with it, in their order.
    pub files: Vec<Waiting>,
}
// Never the words.
impl std::fmt::Debug for Draft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Draft({} B, {} files)",
            self.text.len(),
            self.files.len()
        )
    }
}

/// A draft's file as it lies sealed on this device, with what opens it.
#[derive(Clone)]
pub struct Sealed {
    name: String,
    size: u64,
    path: PathBuf,
    key: Key,
    aad: String,
}
impl PartialEq for Sealed {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path
    }
}
impl Eq for Sealed {}
impl Sealed {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn size(&self) -> u64 {
        self.size
    }
    /// The bytes as they were added; none once the draft is gone, or for a
    /// file changed since. Blocks.
    pub(crate) fn open(&self) -> Option<Zeroizing<Vec<u8>>> {
        let mut bytes = Zeroizing::new(locker::read_limited(&self.path, FILE + SEAL)?);
        let cut = bytes.len().checked_sub(12)?;
        let iv = bytes.split_off(cut);
        let nonce = aead::Nonce::try_assume_unique_for_key(&iv).ok()?;
        let size = crate::e2ee::aes(&self.key)
            .ok()?
            .open_in_place(nonce, aead::Aad::from(&self.aad), &mut bytes)
            .ok()?
            .len();
        bytes.truncate(size);
        (size as u64 == self.size).then_some(bytes)
    }
}

/// A record as it is sealed. The place it belongs to is in it, and its name
/// is in the seal, so a file moved to another name opens nothing.
#[derive(Serialize, Deserialize)]
struct Record<'a> {
    place: Cow<'a, Place>,
    text: Cow<'a, str>,
    code: Option<Cow<'a, str>>,
    at: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    files: Vec<Listed>,
}
/// A file of the draft, sealed beside the record.
#[derive(Clone, Serialize, Deserialize)]
struct Listed {
    id: String,
    name: String,
    size: u64,
}

/// What the keeper tells the app.
#[derive(Debug)]
pub enum News {
    /// The drafts this device keeps for `user`, just signed in. Saves for
    /// them carry `ticket`.
    Kept {
        ticket: u64,
        user: String,
        drafts: Vec<(Place, Draft)>,
    },
    /// This device could not save what waits here.
    Unsaved(Place),
    /// It could now, or nothing waits here any more.
    Saved(Place),
    /// The person lost their place on this server: its drafts are gone.
    Lost(String),
}

enum Job {
    Open {
        ticket: u64,
        origin: String,
        user: String,
        keep: bool,
    },
    Save(u64, Place, Option<Draft>),
    Enter(String, String),
    LoseServer(String, String),
    Forget(String, oneshot::Sender<()>),
    Finish(std_mpsc::SyncSender<()>),
}

struct Handle {
    jobs: mpsc::UnboundedSender<Job>,
    news: Mutex<std_mpsc::Receiver<News>>,
}
/// The keeper of this run. Without `start`, as in tests, nothing is kept.
static KEEPER: OnceLock<Handle> = OnceLock::new();

fn send(job: Job) {
    if let Some(keeper) = KEEPER.get() {
        let _ = keeper.jobs.send(job);
    }
}

/// Starts keeping drafts: on this device after `keep_on_device`, or else, as
/// in tests, in memory. `wake` runs after each piece of `news`.
pub fn start(wake: impl Fn() + Send + 'static) {
    let root = locker::directory()
        .filter(|_| locker::kept_on_device())
        .and_then(|d| Some(d.parent()?.join("drafts")));
    let store = root.as_deref().and_then(locker::system);
    let keeper = Keeper::new(store, root.unwrap_or_default());
    let (jobs, inbox) = mpsc::unbounded_channel();
    let (tx, news) = std_mpsc::channel();
    let news = Mutex::new(news);
    if KEEPER.set(Handle { jobs, news }).is_err() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("stellarr-drafts".into())
        .spawn(move || {
            if let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                runtime.block_on(keeper.serve(inbox, |news| {
                    if tx.send(news).is_ok() {
                        wake()
                    }
                }));
            }
        });
}

/// The next thing the keeper has to tell, if any.
pub fn news() -> Option<News> {
    KEEPER.get()?.news.lock().ok()?.try_recv().ok()
}

/// Keeps what waits at `place`, or deletes it with none.
pub fn save(ticket: u64, place: Place, draft: Option<Draft>) {
    send(Job::Save(ticket, place, draft))
}

/// Writes what still waits, for at most `limit`: the app is closing.
pub fn finish(limit: std::time::Duration) {
    let (done, wait) = std_mpsc::sync_channel(1);
    if KEEPER.get().is_some() {
        send(Job::Finish(done));
        let _ = wait.recv_timeout(limit);
    }
}

/// The ticket of the newest sign-in.
static TICKET: AtomicU64 = AtomicU64::new(0);

/// The ticket of the last sign-in so far: what comes under it or an earlier
/// one is not for a sign-in that starts now.
pub fn latest() -> u64 {
    TICKET.load(Ordering::Relaxed)
}

/// `user` signed in at `origin`, with the session kept on this device or not.
pub(crate) fn open(origin: &str, user: &str, keep: bool) {
    send(Job::Open {
        ticket: TICKET.fetch_add(1, Ordering::Relaxed) + 1,
        origin: origin.into(),
        user: user.into(),
        keep,
    })
}

/// The person lost their place on `server`: what was written there goes, as
/// on the web (`forgetServerDrafts`).
pub(crate) fn lose_server(origin: &str, server: &str) {
    send(Job::LoseServer(origin.into(), server.into()))
}

/// The person is on `server`, perhaps again.
pub(crate) fn enter(origin: &str, server: &str) {
    send(Job::Enter(origin.into(), server.into()))
}

/// The session at `origin` ended: every draft written in it goes with its
/// key (`clearDrafts`). Returns once they are gone.
pub(crate) async fn forget(origin: &str) {
    if KEEPER.get().is_some() {
        let (done, wait) = oneshot::channel();
        send(Job::Forget(origin.into(), done));
        let _ = wait.await;
    }
}

/// Names folders, files and keystore items without revealing what they are.
fn hash(parts: &[&str]) -> String {
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    for part in std::iter::once(&"stellarr/drafts/v1").chain(parts) {
        hash.update(&(part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    data_encoding::HEXLOWER.encode(&hash.finish().as_ref()[..16])
}

/// The start of every file name of `user`.
fn own(user: &str) -> String {
    hash(&["user", user])
}
/// The start of every file name of `user` on `server`.
fn on_server(user: &str, server: &str) -> String {
    format!("{}-{}", own(user), hash(&["server", server]))
}
/// What the names of a place's record and its files start with.
fn stem(user: &str, place: &Place) -> String {
    match place {
        Place::Channel {
            server,
            channel,
            thread,
        } => {
            let start = on_server(user, server);
            let rest = match thread {
                Some(root) => hash(&["thread", channel, root]),
                None => hash(&["channel", channel]),
            };
            format!("{start}-{rest}")
        }
        Place::Direct(id) => format!("{}-direct-{}", own(user), hash(&["direct", id])),
    }
}
fn file_name(user: &str, place: &Place) -> String {
    format!("{}.draft", stem(user, place))
}
/// The name of the file kept under `id` for the draft at `place`.
fn kept_name(user: &str, place: &Place, id: &str) -> String {
    format!("{}-{}.file", stem(user, place), hash(&["file", id]))
}

/// Deletes a file, or empties one that cannot be deleted. False when the
/// words are still there.
fn erase(path: &Path) -> bool {
    match std::fs::remove_file(path) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => std::fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(path)
            .is_ok(),
    }
}

/// Deletes what is kept of a draft: its record first, so a stop halfway
/// leaves only files no record names. False when any of it is still there.
fn erase_place(folder: &Path, user: &str, place: &Place) -> bool {
    let start = format!("{}-", stem(user, place));
    let mut gone = erase(&folder.join(file_name(user, place)));
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(&start) {
            gone &= erase(&entry.path());
        }
    }
    gone
}

type Key = Arc<Zeroizing<Vec<u8>>>;

/// What seals the records of an open session.
enum Lock {
    /// Nothing is kept yet: the first record makes the key, so the keystore
    /// is not asked before there is anything to keep.
    New,
    Key(Key),
    /// Records stay in memory.
    Memory,
}

struct Open {
    ticket: u64,
    origin: String,
    user: String,
    lock: Lock,
    /// What is not on disk yet, the newest of each place: words to write, or
    /// none to delete. Without a key they wait here until the app quits.
    waiting: HashMap<Place, Option<Draft>>,
    due: Option<Instant>,
    /// Servers lost since: words still on their way from there are not kept.
    lost: HashSet<String>,
    /// The files sealed on disk, by their drafts.
    sealed: HashMap<Place, Vec<Listed>>,
    /// Files that could not be read when they were to be kept, or are too
    /// large: told once, and not tried again with every edit.
    skipped: HashSet<String>,
    /// The places told of as unsaved, until they are saved.
    told: HashSet<Place>,
    /// The keystore would not have a key, so nothing here can be saved.
    refused: bool,
}

struct Keeper {
    store: Option<Arc<dyn Keystore>>,
    root: PathBuf,
    open: Option<Open>,
}

impl Keeper {
    fn new(store: Option<Arc<dyn Keystore>>, root: PathBuf) -> Self {
        Self {
            store,
            root,
            open: None,
        }
    }

    async fn serve(mut self, mut jobs: mpsc::UnboundedReceiver<Job>, tell: impl Fn(News)) {
        loop {
            let due = self.open.as_ref().and_then(|open| open.due);
            let job = tokio::select! {
                biased;
                _ = tokio::time::sleep_until(due.unwrap_or_else(Instant::now)), if due.is_some() => None,
                job = jobs.recv() => match job {
                    Some(job) => Some(job),
                    None => return,
                },
            };
            match job {
                None => self.write(&tell).await,
                Some(Job::Open {
                    ticket,
                    origin,
                    user,
                    keep,
                }) => {
                    self.write(&tell).await;
                    let drafts = self.begin(ticket, origin, user.clone(), keep).await;
                    tell(News::Kept {
                        ticket,
                        user,
                        drafts,
                    });
                }
                Some(Job::Save(ticket, place, draft)) => {
                    if self.take(ticket, place, draft) {
                        self.write(&tell).await
                    }
                }
                Some(Job::Enter(origin, server)) => {
                    if let Some(open) = self.open.as_mut().filter(|open| open.origin == origin) {
                        open.lost.remove(&server);
                    }
                }
                Some(Job::LoseServer(origin, server)) => {
                    self.lose_server(&origin, &server);
                    tell(News::Lost(server));
                }
                Some(Job::Forget(origin, done)) => {
                    self.forget(&origin).await;
                    let _ = done.send(());
                }
                Some(Job::Finish(done)) => {
                    self.write(&tell).await;
                    let _ = done.send(());
                }
            }
        }
    }

    fn folder(&self, origin: &str) -> PathBuf {
        self.root.join(hash(&["origin", origin]))
    }

    /// The drafts of the account that just signed in. The same account
    /// signing in again also finds what never reached the disk. Whatever
    /// else lies in the instance's folder goes: another account's drafts,
    /// half a file from a run stopped while saving, a record that does not
    /// open.
    async fn begin(
        &mut self,
        ticket: u64,
        origin: String,
        user: String,
        keep: bool,
    ) -> Vec<(Place, Draft)> {
        let (waiting, told) = match self.open.take() {
            Some(open) if open.origin == origin && open.user == user => (open.waiting, open.told),
            _ => Default::default(),
        };
        let (lock, mut found) = if keep {
            self.read(&origin, &user).await
        } else {
            self.clear(&origin).await;
            (Lock::Memory, HashMap::new())
        };
        let mut sealed = HashMap::new();
        for (place, draft) in &found {
            let list = draft.files.iter().map(|file| Listed {
                id: file.id.clone(),
                name: file.source.name(),
                size: file.source.size(),
            });
            sealed.insert(place.clone(), list.collect());
        }
        for (place, draft) in &waiting {
            match draft {
                Some(draft) => found.insert(place.clone(), draft.clone()),
                None => found.remove(place),
            };
        }
        self.open = Some(Open {
            ticket,
            origin,
            user,
            lock,
            due: (!waiting.is_empty()).then(|| Instant::now() + PAUSE),
            waiting,
            lost: HashSet::new(),
            sealed,
            skipped: HashSet::new(),
            told,
            refused: false,
        });
        found.into_iter().collect()
    }

    async fn read(&self, origin: &str, user: &str) -> (Lock, HashMap<Place, Draft>) {
        let mut found = HashMap::new();
        let Some(store) = &self.store else {
            return (Lock::Memory, found);
        };
        let (mut names, mut files) = (vec![], HashSet::new());
        let folder = self.folder(origin);
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            match entry.file_name().into_string() {
                Ok(name) if name.starts_with(&own(user)) && name.ends_with(".draft") => {
                    names.push(name)
                }
                Ok(name) if name.starts_with(&own(user)) && name.ends_with(".file") => {
                    files.insert(name);
                }
                _ => {
                    erase(&entry.path());
                }
            }
        }
        if names.is_empty() {
            for name in files {
                erase(&folder.join(name));
            }
            return (Lock::New, found);
        }
        let item = item(origin);
        let key: Key = match locker::timed(store.load(&item)).await {
            Ok(Some(key)) if key.len() == 32 => Arc::new(key),
            // Without their key the records open nothing.
            Ok(_) => {
                for name in names.into_iter().chain(files) {
                    erase(&folder.join(name));
                }
                return (Lock::New, found);
            }
            // A keystore that cannot answer now leaves them for the next run.
            Err(_) => return (Lock::Memory, found),
        };
        for name in names {
            let path = folder.join(&name);
            let kept = locker::read_limited(&path, RECORD)
                .and_then(|bytes| unseal(&key, &item, &name, &bytes))
                .filter(|(place, ..)| file_name(user, place) == name);
            let Some((place, mut draft, list)) = kept else {
                erase(&path);
                continue;
            };
            // A file lost or cut short leaves the draft its words and its
            // other files.
            for Listed { id, name, size } in list {
                let own = kept_name(user, &place, &id);
                let path = folder.join(&own);
                let whole = |m: std::fs::Metadata| m.is_file() && m.len() == size + SEAL;
                if path.symlink_metadata().is_ok_and(whole) && files.remove(&own) {
                    let source = Source::Kept(Sealed {
                        name,
                        size,
                        path,
                        key: key.clone(),
                        aad: aad(&item, &own),
                    });
                    draft.files.push(Waiting { id, source });
                }
            }
            found.insert(place, draft);
        }
        for name in files {
            erase(&folder.join(name));
        }
        (Lock::Key(key), found)
    }

    /// Takes the newest words of a place. True when they are to go to disk
    /// at once: a delete does.
    fn take(&mut self, ticket: u64, place: Place, draft: Option<Draft>) -> bool {
        let Some(open) = self.open.as_mut().filter(|open| open.ticket == ticket) else {
            return false;
        };
        if matches!(&place, Place::Channel { server, .. } if open.lost.contains(server)) {
            return false;
        }
        let delete = draft.is_none();
        open.waiting.insert(place, draft);
        if !delete {
            open.due.get_or_insert_with(|| Instant::now() + PAUSE);
        }
        delete
    }

    /// Writes and deletes what waits. What could not be written goes on
    /// waiting for the next time and is told, and told again once it is.
    async fn write(&mut self, tell: &impl Fn(News)) {
        let Some(open) = &mut self.open else { return };
        open.due = None;
        if open.waiting.is_empty() {
            return;
        }
        let folder = self.root.join(hash(&["origin", &open.origin]));
        open.waiting.retain(|place, draft| {
            let gone = draft.is_none() && erase_place(&folder, &open.user, place);
            if gone {
                open.sealed.remove(place);
                if open.told.remove(place) {
                    tell(News::Saved(place.clone()))
                }
            }
            !gone
        });
        if open.waiting.values().all(Option::is_none) {
            return;
        }
        let item = item(&open.origin);
        if matches!(open.lock, Lock::New) {
            open.lock = match new_key(self.store.as_deref(), &item).await {
                Some(key) => Lock::Key(key),
                None => {
                    open.refused = true;
                    Lock::Memory
                }
            };
        }
        let Lock::Key(key) = &open.lock else {
            let drafts = open.waiting.iter().filter(|(_, draft)| draft.is_some());
            for (place, _) in drafts.filter(|_| open.refused) {
                if open.told.insert(place.clone()) {
                    tell(News::Unsaved(place.clone()))
                }
            }
            return;
        };
        // Every record first, with the files that are there already.
        let record = |place: &Place, draft: &Draft, sealed: &[Listed]| {
            let name = file_name(&open.user, place);
            let listed = |f: &Waiting| sealed.iter().find(|s| s.id == f.id).cloned();
            let files = draft.files.iter().filter_map(listed).collect();
            seal(key, &item, &name, place, draft, files)
                .filter(|bytes| bytes.len() as u64 <= RECORD)
                .is_some_and(|bytes| locker::store_file(&folder.join(&name), &bytes).is_ok())
        };
        let mut failed = HashSet::new();
        for (place, draft) in &open.waiting {
            let sealed = open.sealed.get(place).map_or(&[][..], Vec::as_slice);
            if let Some(draft) = draft
                && !record(place, draft, sealed)
            {
                failed.insert(place.clone());
            }
        }
        // Those whose words are safe without all of their files.
        let mut short = HashSet::new();
        for (place, draft) in &open.waiting {
            let Some(draft) = draft.as_ref().filter(|_| !failed.contains(place)) else {
                continue;
            };
            let sealed = open.sealed.entry(place.clone()).or_default();
            let before = sealed.len();
            for file in &draft.files {
                if sealed.iter().any(|s| s.id == file.id) || open.skipped.contains(&file.id) {
                    continue;
                }
                let name = kept_name(&open.user, place, &file.id);
                let Some((bytes, size)) = seal_file(key, &aad(&item, &name), &file.source) else {
                    open.skipped.insert(file.id.clone());
                    short.insert(place.clone());
                    continue;
                };
                if locker::store_file(&folder.join(&name), &bytes).is_ok() {
                    sealed.push(Listed {
                        id: file.id.clone(),
                        name: file.source.name(),
                        size,
                    });
                } else {
                    failed.insert(place.clone());
                }
            }
            if sealed.len() > before && !record(place, draft, sealed) {
                failed.insert(place.clone());
                continue;
            }
            // Only now does no record name the files taken out of the draft.
            sealed.retain(|s| {
                draft.files.iter().any(|f| f.id == s.id)
                    || !erase(&folder.join(kept_name(&open.user, place, &s.id)))
            });
        }
        open.waiting.retain(|place, draft| {
            let left = draft.is_none() || failed.contains(place);
            if !left && !short.contains(place) && open.told.remove(place) {
                tell(News::Saved(place.clone()))
            }
            left
        });
        failed.extend(short);
        for place in failed {
            open.told.insert(place.clone());
            tell(News::Unsaved(place))
        }
    }

    fn lose_server(&mut self, origin: &str, server: &str) {
        let Some(open) = self.open.as_mut().filter(|open| open.origin == origin) else {
            return;
        };
        open.lost.insert(server.into());
        let there =
            |place: &Place| matches!(place, Place::Channel { server: s, .. } if s == server);
        open.waiting.retain(|place, _| !there(place));
        open.sealed.retain(|place, _| !there(place));
        let start = on_server(&open.user, server);
        let folder = self.folder(origin);
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().starts_with(&start) {
                erase(&entry.path());
            }
        }
    }

    async fn forget(&mut self, origin: &str) {
        self.open.take_if(|open| open.origin == origin);
        self.clear(origin).await;
    }

    /// Deletes every record of `origin`, then their key, which leaves any
    /// record that could not be deleted unreadable.
    async fn clear(&self, origin: &str) {
        let folder = self.folder(origin);
        if folder.symlink_metadata().is_err() {
            return;
        }
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            erase(&entry.path());
        }
        let _ = std::fs::remove_dir(&folder);
        if let Some(store) = &self.store {
            let _ = locker::timed(store.delete(&item(origin))).await;
        }
    }
}

/// The keystore item with the key of an instance's drafts.
fn item(origin: &str) -> String {
    format!("drafts-{}", hash(&["origin", origin]))
}

/// A new key the keystore holds, or none where it holds nothing.
async fn new_key(store: Option<&dyn Keystore>, item: &str) -> Option<Key> {
    let mut key = Zeroizing::new(vec![0; 32]);
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut key).ok()?;
    locker::timed(store?.save(item, &key)).await.ok()?;
    Some(Arc::new(key))
}

fn aad(item: &str, name: &str) -> String {
    format!("stellarr/drafts/v1|{item}|{name}")
}

fn seal(
    key: &[u8],
    item: &str,
    name: &str,
    place: &Place,
    draft: &Draft,
    files: Vec<Listed>,
) -> Option<Vec<u8>> {
    let record = Zeroizing::new(
        serde_json::to_vec(&Record {
            place: Cow::Borrowed(place),
            text: Cow::Borrowed(&draft.text),
            code: draft.code.as_deref().map(Cow::Borrowed),
            at: draft.at.map(|at| at.to_string()),
            files,
        })
        .ok()?,
    );
    let sealed = crate::e2ee::seal(key, &record, aad(item, name).as_bytes()).ok()?;
    Some(sealed.to_string().into_bytes())
}

/// The draft of a record, its files only listed yet.
fn unseal(key: &[u8], item: &str, name: &str, bytes: &[u8]) -> Option<(Place, Draft, Vec<Listed>)> {
    let sealed = serde_json::from_slice(bytes).ok()?;
    let plain = crate::e2ee::open(key, &sealed, aad(item, name).as_bytes()).ok()?;
    let record: Record = serde_json::from_slice(&plain).ok()?;
    Some((
        record.place.into_owned(),
        Draft {
            text: Zeroizing::new(record.text.into_owned()),
            code: record.code.map(Cow::into_owned),
            at: record.at.as_deref().and_then(clock::parse),
            files: vec![],
        },
        record.files,
    ))
}

/// A file's bytes sealed as they are, their nonce at the end, and how many
/// there were. None when they cannot be read or are too many.
fn seal_file(key: &[u8], aad: &str, source: &Source) -> Option<(Vec<u8>, u64)> {
    let mut bytes = source.read(FILE)?;
    let size = bytes.len() as u64;
    let mut iv = [0; 12];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut iv).ok()?;
    let nonce = aead::Nonce::assume_unique_for_key(iv);
    crate::e2ee::aes(key)
        .ok()?
        .seal_in_place_append_tag(nonce, aead::Aad::from(aad), &mut *bytes)
        .ok()?;
    bytes.extend_from_slice(&iv);
    Some((std::mem::take(&mut *bytes), size))
}
