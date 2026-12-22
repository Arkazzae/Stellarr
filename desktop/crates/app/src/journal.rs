//! The app's log, for the person who reports a problem: what the app did
//! and why it stopped. It never holds what anyone wrote, addresses with
//! tokens in them, passwords or keys, so callers pass fixed sentences and
//! error descriptions only. Each line goes to disk as it comes, so a crash
//! leaves everything before it.
use std::{
    borrow::Cow,
    ffi::OsString,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

/// Past this size the log is moved aside and a new one begun, so the two
/// files together never pass twice this.
const CAP: u64 = 1 << 20;
const NAME: &str = "stellarr.log";
const OLD: &str = "stellarr.old.log";

static JOURNAL: Mutex<Option<Journal>> = Mutex::new(None);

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

pub struct Journal {
    dir: PathBuf,
    file: fs::File,
    written: u64,
}

impl Journal {
    /// Opens the log in `dir`, moving a full one aside first.
    pub fn open(dir: &Path) -> io::Result<Self> {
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
        })
    }

    pub fn path(&self) -> PathBuf {
        self.dir.join(NAME)
    }

    /// Writes one line with the time in UTC, its web addresses scrubbed.
    pub fn line(&mut self, text: &str) {
        let line = format!("{} {}\n", stamp(SystemTime::now()), scrub(text.trim_end()));
        if self.written + line.len() as u64 > CAP
            && fs::rename(self.path(), self.dir.join(OLD)).is_ok()
            && let Ok(file) = append(&self.path())
        {
            self.file = file;
            self.written = 0;
        }
        if self.file.write_all(line.as_bytes()).is_ok() {
            self.written += line.len() as u64;
        }
    }
}

fn append(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// Opens this user's log and notes the start. Without a place for it the
/// app runs on and writes to the standard error alone.
pub fn start() -> Option<PathBuf> {
    open_at(&directory(std::env::consts::OS, |name| {
        std::env::var_os(name)
    })?)
}

/// Makes the log in `dir` the one every line goes to.
pub fn open_at(dir: &Path) -> Option<PathBuf> {
    let mut journal = Journal::open(dir).ok()?;
    journal.line(&format!(
        "start stellarr-desktop {} ({} {})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    let path = journal.path();
    *JOURNAL.lock().unwrap_or_else(|e| e.into_inner()) = Some(journal);
    Some(path)
}

/// Writes a line to the log and to the standard error.
pub fn write(text: &str) {
    eprintln!("{}", scrub(text));
    note(text)
}

/// The text with every web address cut to its scheme, host, port and path.
/// An error's text can carry a whole address, and its query, fragment or
/// user part can carry a token: an invite code, a sign-in callback, a
/// signed download.
fn scrub(text: &str) -> Cow<'_, str> {
    const SCHEMES: [&str; 4] = ["https://", "http://", "wss://", "ws://"];
    let lower = text.to_ascii_lowercase();
    let mut out = String::new();
    let mut done = 0;
    while let Some((start, scheme)) = SCHEMES
        .iter()
        .filter_map(|s| lower[done..].find(s).map(|at| (done + at, s.len())))
        .min()
    {
        let from = start + scheme;
        // An address runs to a space or a quote.
        let end = text[from..]
            .find(|c: char| c.is_whitespace() || "\"'<>`".contains(c))
            .map_or(text.len(), |at| from + at);
        let address = &text[from..end];
        let authority = address.find(['/', '?', '#']).unwrap_or(address.len());
        let host = address[..authority].rfind('@').map_or(0, |at| at + 1);
        let cut = address.find(['?', '#']).unwrap_or(address.len());
        // Marks that close the sentence around a cut address stay.
        let dropped = &address[cut..];
        let marks = dropped.len()
            - dropped
                .trim_end_matches([')', ']', ',', '.', ';', ':'])
                .len();
        out.push_str(&text[done..from]);
        out.push_str(&address[host..cut]);
        out.push_str(&dropped[dropped.len() - marks..]);
        done = end;
    }
    if out.is_empty() {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[done..]);
    Cow::Owned(out)
}

/// Writes a line to the log alone, for what already went to the standard
/// error another way.
pub fn note(text: &str) {
    if let Some(journal) = JOURNAL.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        journal.line(text)
    }
}

/// Closes the log, so a test can remove its directory.
#[cfg(test)]
pub fn close() {
    JOURNAL.lock().unwrap_or_else(|e| e.into_inner()).take();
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
        let line = "x".repeat(1000);
        for _ in 0..2200 {
            journal.line(&line);
        }
        let now = fs::metadata(dir.join(NAME)).unwrap().len();
        let old = fs::metadata(dir.join(OLD)).unwrap().len();
        assert!(now <= CAP && old <= CAP, "{now} {old}");
        drop(journal);
        // A full log found at start is moved aside too.
        fs::write(dir.join(NAME), vec![b'x'; CAP as usize]).unwrap();
        let journal = Journal::open(&dir).unwrap();
        assert_eq!(journal.written, 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn addresses_keep_no_query_fragment_or_user() {
        assert_eq!(
            scrub(
                "error sending request for url (https://chat.example.org:8443/api/invites/accept?token=s3cr3t&next=1#code=42)"
            ),
            "error sending request for url (https://chat.example.org:8443/api/invites/accept)"
        );
        assert_eq!(
            scrub("WSS://ola:hasło@hub.example.org/api/ws#token=s3cr3t closed"),
            "WSS://hub.example.org/api/ws closed"
        );
        assert_eq!(
            scrub(r#"url: "http://127.0.0.1:3000/files/a.png?sig=s3cr3t", source: x"#),
            r#"url: "http://127.0.0.1:3000/files/a.png", source: x"#
        );
        assert_eq!(
            scrub("two: ws://h/a?x=s3cr3t, https://h/b."),
            "two: ws://h/a, https://h/b."
        );
        assert!(matches!(
            scrub("no address, nothing to cut"),
            Cow::Borrowed(_)
        ));
        // Every line on its way to the file.
        let dir = scratch("scrub");
        let mut journal = Journal::open(&dir).unwrap();
        journal.line("fatal: https://chat.example.org/callback?code=s3cr3t#state=s3cr3t");
        drop(journal);
        let written = fs::read_to_string(dir.join(NAME)).unwrap();
        assert!(
            written.ends_with(" fatal: https://chat.example.org/callback\n"),
            "{written}"
        );
        assert!(!written.contains("s3cr3t"));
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
