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
#[cfg(test)]
mod tests;

use crate::chat_ops::agenda::clock::{self, Timestamp};
use crate::e2ee::locker::{self, Keystore};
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
}
// Never the words.
impl std::fmt::Debug for Draft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Draft({} B)", self.text.len())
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
    /// This device could not save the words written here.
    Unsaved(Place),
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
fn file_name(user: &str, place: &Place) -> String {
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
            format!("{start}-{rest}.draft")
        }
        Place::Direct(id) => format!("{}-direct-{}.draft", own(user), hash(&["direct", id])),
    }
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

type Key = Zeroizing<Vec<u8>>;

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
        let waiting = match self.open.take() {
            Some(open) if open.origin == origin && open.user == user => open.waiting,
            _ => HashMap::new(),
        };
        let (lock, mut found) = if keep {
            self.read(&origin, &user).await
        } else {
            self.clear(&origin).await;
            (Lock::Memory, HashMap::new())
        };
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
        });
        found.into_iter().collect()
    }

    async fn read(&self, origin: &str, user: &str) -> (Lock, HashMap<Place, Draft>) {
        let mut found = HashMap::new();
        let Some(store) = &self.store else {
            return (Lock::Memory, found);
        };
        let mut names = vec![];
        let folder = self.folder(origin);
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            match entry.file_name().into_string() {
                Ok(name) if name.starts_with(&own(user)) && name.ends_with(".draft") => {
                    names.push(name)
                }
                _ => {
                    erase(&entry.path());
                }
            }
        }
        if names.is_empty() {
            return (Lock::New, found);
        }
        let item = item(origin);
        let key = match locker::timed(store.load(&item)).await {
            Ok(Some(key)) if key.len() == 32 => key,
            // Without their key the records open nothing.
            Ok(_) => {
                for name in names {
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
                .filter(|(place, _)| file_name(user, place) == name);
            match kept {
                Some((place, draft)) => {
                    found.insert(place, draft);
                }
                None => {
                    erase(&path);
                }
            }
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
    /// waiting for the next time and is told.
    async fn write(&mut self, tell: &impl Fn(News)) {
        let Some(open) = &mut self.open else { return };
        open.due = None;
        if open.waiting.is_empty() {
            return;
        }
        let folder = self.root.join(hash(&["origin", &open.origin]));
        open.waiting.retain(|place, draft| {
            draft.is_some() || !erase(&folder.join(file_name(&open.user, place)))
        });
        if open.waiting.values().all(Option::is_none) || matches!(open.lock, Lock::Memory) {
            return;
        }
        let item = item(&open.origin);
        if matches!(open.lock, Lock::New) {
            open.lock = match new_key(self.store.as_deref(), &item).await {
                Some(key) => Lock::Key(key),
                None => {
                    for (place, draft) in &open.waiting {
                        if draft.is_some() {
                            tell(News::Unsaved(place.clone()))
                        }
                    }
                    Lock::Memory
                }
            };
        }
        let Lock::Key(key) = &open.lock else { return };
        open.waiting.retain(|place, draft| {
            let Some(draft) = draft else { return true };
            let name = file_name(&open.user, place);
            let kept = seal(key, &item, &name, place, draft)
                .filter(|bytes| bytes.len() as u64 <= RECORD)
                .is_some_and(|bytes| locker::store_file(&folder.join(&name), &bytes).is_ok());
            if !kept {
                tell(News::Unsaved(place.clone()));
            }
            !kept
        });
    }

    fn lose_server(&mut self, origin: &str, server: &str) {
        let Some(open) = self.open.as_mut().filter(|open| open.origin == origin) else {
            return;
        };
        open.lost.insert(server.into());
        open.waiting
            .retain(|place, _| !matches!(place, Place::Channel { server: s, .. } if s == server));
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
    Some(key)
}

fn aad(item: &str, name: &str) -> String {
    format!("stellarr/drafts/v1|{item}|{name}")
}

fn seal(key: &[u8], item: &str, name: &str, place: &Place, draft: &Draft) -> Option<Vec<u8>> {
    let record = Zeroizing::new(
        serde_json::to_vec(&Record {
            place: Cow::Borrowed(place),
            text: Cow::Borrowed(&draft.text),
            code: draft.code.as_deref().map(Cow::Borrowed),
            at: draft.at.map(|at| at.to_string()),
        })
        .ok()?,
    );
    let sealed = crate::e2ee::seal(key, &record, aad(item, name).as_bytes()).ok()?;
    Some(sealed.to_string().into_bytes())
}

fn unseal(key: &[u8], item: &str, name: &str, bytes: &[u8]) -> Option<(Place, Draft)> {
    let sealed = serde_json::from_slice(bytes).ok()?;
    let plain = crate::e2ee::open(key, &sealed, aad(item, name).as_bytes()).ok()?;
    let record: Record = serde_json::from_slice(&plain).ok()?;
    Some((
        record.place.into_owned(),
        Draft {
            text: Zeroizing::new(record.text.into_owned()),
            code: record.code.map(Cow::into_owned),
            at: record.at.as_deref().and_then(clock::parse),
        },
    ))
}
