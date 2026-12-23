//! A file on its way from the server, read while it comes, as a browser's
//! player reads one. A task fetches it from the beginning on, and from where
//! a reader waits once that lies past what is coming. What came is kept, a
//! sound's in memory and a video's in a private file of its own, so nothing
//! is asked for twice and in the end all of it is here.
//!
//! A server that gives no parts of files is read from the beginning alone. A
//! connection that breaks is made again for a while, from where it broke.
use super::fetch::{INCOMPLETE, SPOOL};
use crate::{
    NETWORK,
    http::{Api, status},
    voice::clip::Spool,
};
use reqwest::{Response, header};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    ops::Range,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{sync::Notify, time::timeout};

type ResultWire<T> = Result<T, &'static str>;

/// A reader this close ahead of what is coming waits for it. For one further
/// on the file is asked for again, from there.
const NEAR: u64 = 256 * 1024;
/// How much an answer gives the reader it was asked for before another one,
/// far from there, gets its turn.
const TURN: u64 = 256 * 1024;
/// How long the server may send nothing before the connection counts as lost.
const SILENCE: Duration = Duration::from_secs(20);
/// How long a lost connection is tried again without a byte coming.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 60 });
/// How long one answer may take, on whatever line.
const LONGEST: Duration = Duration::from_secs(24 * 60 * 60);

pub struct Incoming {
    size: u64,
    store: Mutex<Store>,
    state: Mutex<State>,
    /// Something came, or nothing more will.
    came: Condvar,
    /// Wakes the task that fetches: a reader waits, or the file is let go.
    bell: Arc<Notify>,
}
enum Store {
    Memory(Vec<u8>),
    /// The file goes after it was closed, which Windows asks for.
    Disk(File, Arc<Spool>),
}
#[derive(Default)]
struct State {
    /// What is here, in order and apart.
    held: Vec<Range<u64>>,
    /// Longest wait first.
    waiting: Vec<Waiting>,
    /// Why nothing comes for now.
    fault: Option<&'static str>,
    /// Nobody fetches it any more.
    left: bool,
}
struct Waiting {
    reader: u64,
    /// The one it reads for.
    player: Arc<Player>,
    at: u64,
}

/// Adds what came to what is here.
fn add(held: &mut Vec<Range<u64>>, mut new: Range<u64>) {
    if new.is_empty() {
        return;
    }
    let first = held.partition_point(|r| r.end < new.start);
    let last = held.partition_point(|r| r.start <= new.end);
    if let Some(touched) = held.get(first..last)
        && let [a, ..] = touched
        && let [.., b] = touched
    {
        new = new.start.min(a.start)..new.end.max(b.end);
    }
    held.splice(first..last, [new]);
}
/// Where what is here from `at` on ends: `at` itself when it is missing.
fn run(held: &[Range<u64>], at: u64) -> u64 {
    let after = held.partition_point(|r| r.end <= at);
    held.get(after)
        .filter(|r| r.start <= at)
        .map_or(at, |r| r.end)
}

/// Where an answer is to begin and which reader asked for it, if one did.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Order {
    at: u64,
    whom: Option<u64>,
}
impl State {
    /// The readers with nothing to read.
    fn starving(&self) -> impl Iterator<Item = &Waiting> {
        self.waiting
            .iter()
            .filter(|w| run(&self.held, w.at) == w.at)
    }
    /// What to fetch next: for the reader served last if it waits, else for
    /// the one that waits longest, else what is missing after `last`.
    fn order(&self, last: Order, size: u64) -> Option<Order> {
        let served = self.starving().find(|w| Some(w.reader) == last.whom);
        if let Some(w) = served.or_else(|| self.starving().next()) {
            return Some(Order {
                at: w.at,
                whom: Some(w.reader),
            });
        }
        let at = [last.at, 0]
            .map(|at| run(&self.held, at))
            .into_iter()
            .find(|at| *at < size)?;
        Some(Order { at, whom: None })
    }
    /// Whether the answer to `order`, which has come to `at`, is to be left
    /// for another one.
    fn leaves(&self, order: Order, at: u64) -> bool {
        let near = at..at.saturating_add(NEAR);
        if self.starving().any(|w| near.contains(&w.at)) {
            return false;
        }
        let long = at.saturating_sub(order.at) >= TURN;
        let turn = |w: &Waiting| long || order.whom.is_none_or(|whom| whom == w.reader);
        self.starving().any(turn) || run(&self.held, at) - at >= NEAR
    }
}

impl Incoming {
    fn new(size: u64, disk: bool) -> io::Result<Self> {
        let store = if disk {
            let (spool, file) = Spool::create()?;
            Store::Disk(file, Arc::new(spool))
        } else {
            let size = usize::try_from(size).map_err(io::Error::other)?;
            Store::Memory(vec![0; size])
        };
        Ok(Self {
            size,
            store: Mutex::new(store),
            state: Mutex::default(),
            came: Condvar::new(),
            bell: Arc::default(),
        })
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
    pub fn size(&self) -> u64 {
        self.size
    }
    /// Whether all of it is here.
    pub fn whole(&self) -> bool {
        run(&self.state().held, 0) == self.size
    }
    /// How much is here in one piece from `at` on.
    pub(crate) fn here(&self, at: u64) -> u64 {
        run(&self.state().held, at) - at
    }
    /// Why nothing comes, when nothing does.
    pub fn fault(&self) -> Option<&'static str> {
        let s = self.state();
        let left = s.left && run(&s.held, 0) < self.size;
        s.fault.or(left.then_some(NETWORK))
    }
    /// Whether what is missing may still come: it does not after an answer
    /// that was not this file, or once nobody fetches it any more.
    pub fn lasts(&self) -> bool {
        let s = self.state();
        run(&s.held, 0) == self.size || !s.left && s.fault.is_none_or(|why| why == NETWORK)
    }
    /// The file on this disk, once all of a video is here.
    pub(crate) fn spool(&self) -> Option<Arc<Spool>> {
        if !self.whole() {
            return None;
        }
        match &*self.store.lock().unwrap() {
            Store::Disk(_, spool) => Some(spool.clone()),
            Store::Memory(_) => None,
        }
    }
    /// Keeps what came. True when some of it is new.
    fn put(&self, at: u64, bytes: &[u8]) -> io::Result<bool> {
        match &mut *self.store.lock().unwrap() {
            Store::Memory(all) => {
                let at = at as usize;
                all.get_mut(at..at + bytes.len())
                    .ok_or(io::ErrorKind::InvalidInput)?
                    .copy_from_slice(bytes);
            }
            Store::Disk(file, _) => {
                file.seek(SeekFrom::Start(at))?;
                file.write_all(bytes)?;
            }
        }
        let end = at + bytes.len() as u64;
        let mut s = self.state();
        let new = run(&s.held, at) < end;
        add(&mut s.held, at..end);
        drop(s);
        self.came.notify_all();
        Ok(new)
    }
    /// Reads what is known to be here.
    fn take(&self, at: u64, out: &mut [u8]) -> io::Result<()> {
        match &mut *self.store.lock().unwrap() {
            Store::Memory(all) => {
                let at = at as usize;
                out.copy_from_slice(&all[at..at + out.len()]);
                Ok(())
            }
            Store::Disk(file, _) => {
                file.seek(SeekFrom::Start(at))?;
                file.read_exact(out)
            }
        }
    }
    fn fails(&self, why: &'static str) {
        self.state().fault = Some(why);
        self.came.notify_all();
    }
    /// After a lost connection somebody wants the file again.
    fn again(&self, s: &mut State) {
        if s.fault == Some(NETWORK) && !s.left {
            s.fault = None;
            self.bell.notify_one();
        }
    }
}
impl Drop for Incoming {
    fn drop(&mut self) {
        self.bell.notify_one();
    }
}

/// What one player has of the file: readers of its own, which all end with
/// its [`Halt`].
#[derive(Clone)]
pub struct Reading {
    file: Arc<Incoming>,
    player: Arc<Player>,
}
#[derive(Default)]
struct Player {
    stopped: AtomicBool,
    /// Why one of its readers got no more.
    broke: OnceLock<&'static str>,
}
impl std::fmt::Debug for Reading {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Reading({} bytes)", self.file.size)
    }
}
impl std::ops::Deref for Reading {
    type Target = Incoming;
    fn deref(&self) -> &Incoming {
        &self.file
    }
}
/// Ends a player's readers, wherever they wait, when it goes.
pub struct Halt(Reading);
impl Drop for Halt {
    fn drop(&mut self) {
        self.0.player.stopped.store(true, Ordering::Release);
        // Under the lock, so that none misses it on its way to waiting.
        drop(self.0.file.state());
        self.0.file.came.notify_all();
    }
}
impl Halt {
    pub fn reading(&self) -> &Reading {
        &self.0
    }
}
impl Reading {
    fn of(file: Arc<Incoming>) -> Self {
        Self {
            file,
            player: Arc::default(),
        }
    }
    /// The same file for one more player.
    pub fn player(&self) -> Halt {
        let next = Self::of(self.file.clone());
        next.file.again(&mut next.file.state());
        Halt(next)
    }
    pub fn stopped(&self) -> bool {
        self.player.stopped.load(Ordering::Acquire)
    }
    /// Why one of its readers ended before the file did.
    pub fn broke(&self) -> Option<&'static str> {
        self.player.broke.get().copied()
    }
    /// Whether one of its readers waits for the network now.
    pub fn waits(&self) -> bool {
        let s = self.state();
        s.starving().any(|w| Arc::ptr_eq(&w.player, &self.player))
    }
    /// A reader of the file from its beginning. Until `patient` is set, what
    /// is not here yet is an error instead of a wait.
    pub(crate) fn reader(&self, patient: Arc<AtomicBool>) -> Reader {
        static READERS: AtomicU64 = AtomicU64::new(0);
        Reader {
            file: self.clone(),
            id: READERS.fetch_add(1, Ordering::Relaxed),
            at: 0,
            patient,
        }
    }
    /// Waits until all of it is here.
    pub(crate) fn all(&self) -> ResultWire<()> {
        let mut s = self.state();
        self.again(&mut s);
        while run(&s.held, 0) < self.size {
            if self.stopped() {
                return Err(NETWORK);
            }
            if let Some(why) = s.fault.or(s.left.then_some(NETWORK)) {
                return Err(why);
            }
            s = self.came.wait(s).unwrap();
        }
        Ok(())
    }
    /// All of it, for a test.
    #[cfg(any(test, feature = "fixtures"))]
    pub(super) fn bytes(&self) -> ResultWire<Vec<u8>> {
        self.all()?;
        let mut bytes = vec![0; self.size as usize];
        self.take(0, &mut bytes).map_err(|_| SPOOL)?;
        Ok(bytes)
    }
}

pub(crate) struct Reader {
    file: Reading,
    id: u64,
    at: u64,
    patient: Arc<AtomicBool>,
}
impl Reader {
    pub fn size(&self) -> u64 {
        self.file.size
    }
    /// How much from here on, up to `most`, once there is any.
    fn wait(&self, most: u64) -> io::Result<u64> {
        let file = &self.file;
        let mut waited = false;
        let mut s = file.state();
        let result = loop {
            if file.stopped() {
                break Err(io::ErrorKind::BrokenPipe.into());
            }
            let here = run(&s.held, self.at) - self.at;
            if here > 0 || most == 0 {
                break Ok(here.min(most));
            }
            if !self.patient.load(Ordering::Acquire) {
                break Err(io::ErrorKind::WouldBlock.into());
            }
            if !waited {
                // A new wish for more has a lost connection tried again.
                file.again(&mut s);
                s.waiting.push(Waiting {
                    reader: self.id,
                    player: file.player.clone(),
                    at: self.at,
                });
                file.bell.notify_one();
                waited = true;
            }
            if let Some(why) = s.fault.or(s.left.then_some(NETWORK)) {
                let _ = file.player.broke.set(why);
                break Err(io::ErrorKind::ConnectionAborted.into());
            }
            s = file.came.wait(s).unwrap();
        };
        if waited {
            s.waiting.retain(|w| w.reader != self.id);
        }
        result
    }
}
impl Read for Reader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let left = self.file.size.saturating_sub(self.at);
        let n = self.wait(left.min(out.len() as u64))? as usize;
        // The place may be past the end of the file, where nothing is.
        if n > 0 {
            self.file.take(self.at, &mut out[..n])?;
            self.at += n as u64;
        }
        Ok(n)
    }
}
impl Seek for Reader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.file.size.checked_add_signed(by),
        };
        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

/// The file's own path on its server, and how to ask for it.
struct Line {
    api: Api,
    url: String,
    size: u64,
}
/// Why there is no answer, and whether to ask again.
struct Refused {
    why: &'static str,
    again: bool,
}
const LOST: Refused = Refused {
    why: NETWORK,
    again: true,
};
/// The file from `at` on.
struct Answer {
    body: Response,
    at: u64,
    /// The server gives parts of files.
    parts: bool,
}
impl Line {
    async fn ask(&self, at: u64) -> Result<Answer, Refused> {
        let request = self.api.client.get(&self.url);
        let request = request
            .header(header::RANGE, format!("bytes={at}-"))
            .timeout(LONGEST);
        let body = match timeout(SILENCE, self.api.session(request).send()).await {
            Ok(Ok(body)) => body,
            _ => return Err(LOST),
        };
        let code = body.status().as_u16();
        let refused = |why| Refused {
            why,
            again: matches!(code, 408 | 429 | 500..=599),
        };
        if code == 416 {
            return Err(refused(INCOMPLETE));
        }
        status(code).map_err(refused)?;
        let parts = code == 206;
        let at = if parts { at } else { 0 };
        let end = body.headers().get(header::CONTENT_RANGE);
        let end = end.and_then(|range| range.to_str().ok());
        let right = match (parts, end.and_then(|range| part(range, self.size))) {
            (true, Some(part)) => {
                part.start == at && body.content_length().is_none_or(|n| n == part.end - at)
            }
            (true, None) => false,
            (false, _) => body.content_length().is_none_or(|n| n == self.size),
        };
        if !right {
            return Err(refused(INCOMPLETE));
        }
        Ok(Answer { body, at, parts })
    }
}
/// `bytes 0-99/200`: the part of a file of `size` bytes an answer holds.
fn part(range: &str, size: u64) -> Option<Range<u64>> {
    let (part, all) = range.trim().strip_prefix("bytes ")?.split_once('/')?;
    let (start, last) = part.split_once('-')?;
    let range = start.parse().ok()?..last.parse::<u64>().ok()?.checked_add(1)?;
    let right = all == "*" || all.parse() == Ok(size);
    (right && range.start < range.end && range.end <= size).then_some(range)
}

/// Asks for the file. Once the server says it has it, it is fetched beside
/// everything else for as long as anyone holds it.
pub(super) async fn begin(api: &Api, id: &str, size: u64, disk: bool) -> ResultWire<Reading> {
    let line = Line {
        api: api.clone(),
        url: format!("{}/assets/{id}", api.origin),
        size,
    };
    let first = line.ask(0).await.map_err(|refused| refused.why)?;
    let file = Arc::new(Incoming::new(size, disk).map_err(|_| SPOOL)?);
    let left = Left(Arc::downgrade(&file));
    tokio::spawn(fetch(line, first, left, file.bell.clone()));
    Ok(Reading::of(file))
}

/// Tells the readers that nobody fetches the file any more, also when the
/// session ends under the task.
struct Left(Weak<Incoming>);
impl Drop for Left {
    fn drop(&mut self) {
        if let Some(file) = self.0.upgrade() {
            file.state().left = true;
            file.came.notify_all();
        }
    }
}

/// How an answer ended.
enum End {
    /// Another place is wanted more, or the file was let go.
    Turned,
    /// It came to its end.
    Out,
    Lost,
    Never(&'static str),
}
/// The answer under way: what was asked for, how far it has come and
/// whether it brought anything new.
struct Course {
    order: Order,
    at: AtomicU64,
    new: AtomicBool,
}

async fn fetch(line: Line, first: Answer, file: Left, bell: Arc<Notify>) {
    let mut parts = first.parts;
    let mut answer = Some(first);
    let mut last = Order { at: 0, whom: None };
    let (mut since, mut tries) = (Instant::now(), 0u32);
    loop {
        let Some(held) = file.0.upgrade() else {
            return;
        };
        let order = match held.state().order(last, line.size) {
            _ if answer.is_some() => last,
            None => return,
            Some(order) if parts => order,
            Some(_) => Order { at: 0, whom: None },
        };
        drop(held);
        let course = Course {
            order,
            at: AtomicU64::new(order.at),
            new: AtomicBool::new(false),
        };
        let mut given = parts;
        let end = tokio::select! {
            end = receive(&line, answer.take(), &file.0, &course, &mut given) => end,
            () = turned(&file.0, &bell, &course), if parts => End::Turned,
        };
        parts = given;
        last = Order {
            at: course.at.load(Ordering::Relaxed),
            ..order
        };
        if course.new.load(Ordering::Relaxed) {
            (since, tries) = (Instant::now(), 0);
        }
        let Some(held) = file.0.upgrade() else {
            return;
        };
        let why = match end {
            End::Turned => continue,
            End::Out if held.whole() => return,
            End::Out if !parts => INCOMPLETE,
            End::Out if course.new.load(Ordering::Relaxed) => continue,
            End::Out | End::Lost if since.elapsed() < PATIENCE => {
                drop(held);
                let pause = Duration::from_millis(250 << tries.min(4));
                tries += 1;
                tokio::time::sleep(pause).await;
                continue;
            }
            End::Out | End::Lost => NETWORK,
            End::Never(why) => why,
        };
        held.fails(why);
        drop(held);
        // Until a reader wants more, or nobody holds the file.
        loop {
            bell.notified().await;
            match file.0.upgrade() {
                None => return,
                Some(held) if held.state().fault.is_none() => break,
                Some(_) => {}
            }
        }
        (since, tries) = (Instant::now(), 0);
    }
}
/// Takes one answer, asked for unless it is here already.
async fn receive(
    line: &Line,
    answer: Option<Answer>,
    file: &Weak<Incoming>,
    course: &Course,
    parts: &mut bool,
) -> End {
    let answer = match answer {
        Some(answer) => Ok(answer),
        None => line.ask(course.order.at).await,
    };
    let Answer {
        mut body, mut at, ..
    } = match answer {
        Ok(answer) => {
            *parts = answer.parts;
            answer
        }
        Err(refused) if refused.again => return End::Lost,
        Err(refused) => return End::Never(refused.why),
    };
    loop {
        course.at.store(at, Ordering::Relaxed);
        let chunk = match timeout(SILENCE, body.chunk()).await {
            Ok(Ok(Some(chunk))) => chunk,
            Ok(Ok(None)) => return End::Out,
            _ => return End::Lost,
        };
        let Some(file) = file.upgrade() else {
            return End::Turned;
        };
        if chunk.len() as u64 > line.size - at {
            return End::Never(INCOMPLETE);
        }
        match file.put(at, &chunk) {
            Ok(new) => course.new.fetch_or(new, Ordering::Relaxed),
            Err(_) => return End::Never(SPOOL),
        };
        at += chunk.len() as u64;
        if *parts && at < line.size && file.state().leaves(course.order, at) {
            course.at.store(at, Ordering::Relaxed);
            return End::Turned;
        }
    }
}
/// Ends when a reader is to be served from elsewhere, or none is left.
async fn turned(file: &Weak<Incoming>, bell: &Notify, course: &Course) {
    loop {
        bell.notified().await;
        let Some(file) = file.upgrade() else {
            return;
        };
        let at = course.at.load(Ordering::Relaxed);
        if file.state().leaves(course.order, at) {
            return;
        }
    }
}

#[cfg(test)]
mod tests;
