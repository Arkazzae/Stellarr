//! The app's log, for the person who reports a problem: what the app did
//! and why it stopped. It never holds what anyone wrote, whose anything is,
//! or an address with a token in it, so callers pass fixed sentences with
//! codes and numbers, and [scrub] looks again. A thread of its own writes the
//! lines, each as it comes: whoever has something to say, a call's thread
//! among them, only leaves it in a queue and never waits for the disk.
mod limit;
mod report;
mod scrub;

use limit::{Admit, Limits};
pub use report::save;
pub use scrub::{SERVER, hide, place, scrub};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel},
    },
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Past this size the log is moved aside and a new one begun, so the two
/// files together never pass twice this.
const CAP: u64 = 1 << 20;
const NAME: &str = "stellarr.log";
const OLD: &str = "stellarr.old.log";

/// How many lines wait for the disk before more are only counted.
const QUEUE: usize = 512;
/// How often the thread looks whether a count of what repeats is due.
const LOOK: Duration = Duration::from_secs(5);
/// How long an app about to end, or to copy its log, waits for the lines
/// still in the queue.
const PATIENCE: Duration = Duration::from_millis(500);

static LOG: Mutex<Option<Log>> = Mutex::new(None);
static LIMITS: Mutex<Limits> = Mutex::new(Limits::new());

/// What stays true until it changes, so that a log that was begun anew says
/// it again and a copy of the log names it at its top.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fact {
    Graphics,
    Display,
    Engine,
    Sound,
    Server,
}

impl Fact {
    const ALL: [Fact; 5] = [
        Fact::Graphics,
        Fact::Display,
        Fact::Engine,
        Fact::Sound,
        Fact::Server,
    ];
    fn label(self) -> &'static str {
        match self {
            Fact::Graphics => "graphics",
            Fact::Display => "display",
            Fact::Engine => "activity engine",
            Fact::Sound => "sound goes through",
            Fact::Server => "server version",
        }
    }
}

enum Order {
    Line(SystemTime, String),
    Fact(SystemTime, Fact, String),
    /// Something repeats, so a count will be due.
    Counting,
    /// Answered once everything before it is on the disk.
    Flush(SyncSender<()>),
}

/// The log every line goes to, and the thread that writes it.
struct Log {
    orders: SyncSender<Order>,
    lost: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
    path: PathBuf,
}

impl Drop for Log {
    fn drop(&mut self) {
        // The thread ends with the queue, and closes the file.
        self.orders = sync_channel(0).0;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Where the log lives on `os`: the local app data on Windows, the person's
/// logs on macOS, which its Console shows, the XDG state directory
/// elsewhere. `var` reads the environment.
pub fn directory(os: &str, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let absolute = |name| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let home = |path| absolute("HOME").map(|home| home.join(path));
    match os {
        "windows" => absolute("LOCALAPPDATA").map(|p| p.join("stellarr").join("logs")),
        "macos" => home("Library/Logs").map(|p| p.join("stellarr")),
        _ => absolute("XDG_STATE_HOME")
            .or_else(|| home(".local/state"))
            .map(|p| p.join("stellarr")),
    }
}

struct Journal {
    dir: PathBuf,
    file: fs::File,
    written: u64,
    facts: BTreeMap<Fact, String>,
}

impl Journal {
    /// Opens the log in `dir`, moving a full one aside first.
    fn open(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let path = dir.join(NAME);
        if fs::metadata(&path).is_ok_and(|m| m.len() >= CAP) {
            fs::rename(&path, dir.join(OLD))?;
        }
        let file = append(&path)?;
        let written = file.metadata()?.len();
        Ok(Self {
            dir: dir.to_owned(),
            file,
            written,
            facts: BTreeMap::new(),
        })
    }

    fn path(&self) -> PathBuf {
        self.dir.join(NAME)
    }

    /// Writes one line with the time in UTC, less what [scrub] takes out.
    fn line(&mut self, at: SystemTime, text: &str) {
        let line = written(at, text);
        if self.written + line.len() as u64 > CAP
            && fs::rename(self.path(), self.dir.join(OLD)).is_ok()
            && let Ok(file) = append(&self.path())
        {
            self.file = file;
            self.written = 0;
            for (fact, told) in &self.facts {
                let line = written(at, &format!("{}: {told}", fact.label()));
                if self.file.write_all(line.as_bytes()).is_ok() {
                    self.written += line.len() as u64;
                }
            }
        }
        if self.file.write_all(line.as_bytes()).is_ok() {
            self.written += line.len() as u64;
        }
    }

    /// Writes what is true from now on, if it was not before.
    fn fact(&mut self, at: SystemTime, fact: Fact, told: String) {
        if self.facts.get(&fact) != Some(&told) {
            self.line(at, &format!("{}: {told}", fact.label()));
            self.facts.insert(fact, told);
        }
    }

    /// Writes what comes through the queue until nobody can add to it.
    fn keep(mut self, orders: &Receiver<Order>, lost: &AtomicU64) {
        let mut counting = false;
        loop {
            let order = match counting {
                true => orders.recv_timeout(LOOK),
                false => orders.recv().map_err(RecvTimeoutError::from),
            };
            let now = SystemTime::now();
            match order {
                Ok(Order::Line(at, text)) => self.line(at, &text),
                Ok(Order::Fact(at, fact, told)) => self.fact(at, fact, told),
                Ok(Order::Counting) => counting = true,
                Ok(Order::Flush(done)) => {
                    for told in limits().settle(Instant::now()) {
                        self.line(now, &told);
                    }
                    let _ = done.try_send(());
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if counting {
                let (told, more) = limits().due(Instant::now());
                told.iter().for_each(|told| self.line(now, told));
                counting = more;
            }
            match lost.swap(0, Ordering::Relaxed) {
                0 => {}
                n => self.line(now, &format!("{n} lines left out: too many at once")),
            }
        }
    }
}

/// A line of the log as it stands in the file.
fn written(at: SystemTime, text: &str) -> String {
    // One line, whatever an error's text brings.
    let text = scrub(text.trim_end()).replace(['\n', '\r'], " ");
    format!("{} {text}\n", stamp(at))
}

fn limits() -> MutexGuard<'static, Limits> {
    LIMITS.lock().unwrap_or_else(|e| e.into_inner())
}

fn append(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

fn home() -> Option<PathBuf> {
    directory(std::env::consts::OS, |name| std::env::var_os(name))
}

/// Opens this user's log and notes the start of the app's `version`. Without
/// a place for it the app runs on and writes to the standard error alone.
pub fn start(version: &str) -> Option<PathBuf> {
    open_at(&home()?, version)
}

/// Makes the log in `dir` the one every line goes to.
pub fn open_at(dir: &Path, version: &str) -> Option<PathBuf> {
    let mut journal = Journal::open(dir).ok()?;
    let start = format!("start {}", report::app(version));
    journal.line(SystemTime::now(), &start);
    let path = journal.path();
    let (orders, queue) = sync_channel(QUEUE);
    let lost = Arc::<AtomicU64>::default();
    let thread = std::thread::Builder::new().name("log".into()).spawn({
        let lost = lost.clone();
        move || journal.keep(&queue, &lost)
    });
    let log = Log {
        orders,
        lost,
        thread: Some(thread.ok()?),
        path: path.clone(),
    };
    // The one before it, a test's, ends outside the lock.
    let before = current().replace(log);
    drop(before);
    Some(path)
}

fn current() -> MutexGuard<'static, Option<Log>> {
    LOG.lock().unwrap_or_else(|e| e.into_inner())
}

/// Leaves an order for the thread, and goes on if there is no room for it.
fn post(order: Order) {
    if let Some(log) = &*current()
        && let Err(TrySendError::Full(_)) = log.orders.try_send(order)
    {
        log.lost.fetch_add(1, Ordering::Relaxed);
    }
}

/// Writes a line to the log and to the standard error.
pub fn write(text: &str) {
    eprintln!("{}", scrub(text));
    note(text)
}

/// Writes a line to the log alone, for what already went to the standard
/// error another way.
pub fn note(text: impl Into<String>) {
    post(Order::Line(SystemTime::now(), text.into()))
}

/// Writes a line of a kind that may repeat, such as what a page or the
/// network brings about: past a few in a minute they are counted, and the
/// log gets the count under the kind's `name`.
pub fn tell(name: &'static str, text: impl Into<String>) {
    let admitted = limits().admit(name, Instant::now());
    match admitted {
        Admit::Write(count) => {
            if let Some(count) = count {
                note(count)
            }
            note(text)
        }
        Admit::Count(true) => post(Order::Counting),
        Admit::Count(false) => {}
    }
}

/// As [tell], and to the standard error, every time.
pub fn warn(name: &'static str, text: &str) {
    eprintln!("{}", scrub(text));
    tell(name, text)
}

/// Writes what is true from now on, unless the log has it already.
pub fn fact(fact: Fact, told: impl Into<String>) {
    post(Order::Fact(SystemTime::now(), fact, told.into()))
}

/// Waits a moment until everything said so far is on the disk, for an app
/// that is about to end.
pub fn flush() {
    let orders = current().as_ref().map(|log| log.orders.clone());
    let Some(orders) = orders else {
        return;
    };
    let end = Instant::now() + PATIENCE;
    let (done, wait) = sync_channel(1);
    let mut order = Order::Flush(done);
    while let Err(TrySendError::Full(back)) = orders.try_send(order) {
        if Instant::now() >= end {
            return;
        }
        order = back;
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = wait.recv_timeout(end.saturating_duration_since(Instant::now()));
}

/// Closes the log, so a test can remove its directory.
pub fn close() {
    let log = current().take();
    drop(log)
}

/// `2026-12-21T09:30:00Z`.
fn stamp(at: SystemTime) -> String {
    let secs = at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("stellarr-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn the_log_lives_where_each_system_keeps_logs() {
        let env = |pairs: &'static [(&str, &str)]| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| OsString::from(v))
            }
        };
        // Absolute as this machine reads paths, as the real values would be.
        const LOCAL: &str = if cfg!(windows) {
            r"C:\Users\ola\AppData\Local"
        } else {
            "/c/Users/ola/AppData/Local"
        };
        const HOME: &str = if cfg!(windows) {
            r"C:\home\ola"
        } else {
            "/home/ola"
        };
        const STATE: &str = if cfg!(windows) {
            r"C:\home\ola\.state"
        } else {
            "/home/ola/.state"
        };
        assert_eq!(
            directory("windows", env(&[("LOCALAPPDATA", LOCAL)])),
            Some(PathBuf::from(LOCAL).join("stellarr").join("logs"))
        );
        assert_eq!(
            directory("windows", env(&[("LOCALAPPDATA", "Local")])),
            None
        );
        assert_eq!(
            directory("linux", env(&[("XDG_STATE_HOME", STATE), ("HOME", HOME)])),
            Some(PathBuf::from(STATE).join("stellarr"))
        );
        // A relative XDG value is ignored, as the specification asks.
        assert_eq!(
            directory("linux", env(&[("XDG_STATE_HOME", "state"), ("HOME", HOME)])),
            Some(
                PathBuf::from(HOME)
                    .join(".local")
                    .join("state")
                    .join("stellarr")
            )
        );
        assert_eq!(directory("linux", env(&[])), None);
        assert_eq!(
            directory("macos", env(&[("XDG_STATE_HOME", STATE), ("HOME", HOME)])),
            Some(PathBuf::from(HOME).join("Library/Logs").join("stellarr"))
        );
    }

    #[test]
    fn a_full_log_moves_aside_and_two_files_stay_under_the_cap() {
        let dir = scratch("journal");
        let mut journal = Journal::open(&dir).unwrap();
        let at = UNIX_EPOCH;
        journal.fact(at, Fact::Server, "0.7.0".into());
        let line = "x".repeat(1000);
        for _ in 0..2200 {
            journal.line(at, &line);
            journal.fact(at, Fact::Server, "0.7.0".into());
        }
        let now = fs::metadata(dir.join(NAME)).unwrap().len();
        let old = fs::metadata(dir.join(OLD)).unwrap().len();
        assert!(now <= CAP && old <= CAP, "{now} {old}");
        // What still holds is said again in a log begun anew, and only there.
        let told = |name| fs::read_to_string(dir.join(name)).unwrap();
        for name in [NAME, OLD] {
            assert_eq!(told(name).matches("server version: 0.7.0").count(), 1);
        }
        drop(journal);
        // A full log found at start is moved aside too.
        fs::write(dir.join(NAME), vec![b'x'; CAP as usize]).unwrap();
        let journal = Journal::open(&dir).unwrap();
        assert_eq!(journal.written, 0);
        fs::remove_dir_all(dir).unwrap();
    }

    /// The one test of this crate that opens the log all lines go to.
    #[test]
    fn lines_go_through_the_queue_scrubbed_counted_and_in_order() {
        let dir = scratch("queue");
        let log = open_at(&dir, "0.0.0").unwrap();
        note("first: https://chat.example.org/callback?code=s3cr3t#state=s3cr3t\nstill first");
        fact(Fact::Display, "scale 1.5");
        fact(Fact::Display, "scale 1.5");
        for n in 0..8 {
            tell("a test's failures", format!("failure {n}"));
        }
        note("last");
        flush();
        let written = fs::read_to_string(&log).unwrap();
        // The other tests of this process may write meanwhile.
        let ours = ["start ", "first", "display", "failure", "last", "a test's"];
        let told: Vec<&str> = written
            .lines()
            .map(|line| line.split_once(' ').unwrap().1)
            .filter(|line| ours.iter().any(|begins| line.starts_with(begins)))
            .collect();
        assert!(told[0].starts_with("start stellarr-desktop 0.0.0 ("));
        assert_eq!(told[1], "first: the server/… still first");
        assert_eq!(told[2], "display: scale 1.5");
        assert_eq!(told[3..8], [0, 1, 2, 3, 4].map(|n| format!("failure {n}")));
        assert_eq!(told[8], "last");
        assert!(told[9].starts_with("a test's failures: 3 more in "));
        assert_eq!(told.len(), 10, "{written}");
        close();
        // Closed, the log takes nothing more and nobody waits for it.
        note("after");
        flush();
        assert!(!fs::read_to_string(&log).unwrap().contains("after"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn lines_carry_the_time_in_utc() {
        assert_eq!(stamp(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        let at = UNIX_EPOCH + Duration::from_secs(1_798_191_045);
        assert_eq!(stamp(at), "2026-12-25T09:30:45Z");
        let leap = UNIX_EPOCH + Duration::from_secs(1_709_164_800);
        assert_eq!(stamp(leap), "2024-02-29T00:00:00Z");
    }
}
