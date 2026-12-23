//! One running copy per person. Starting with the system and then by hand
//! would otherwise sign in twice and ring twice: a second start hands over
//! to the running copy, which comes forward, and exits. A copy that is
//! quitting takes nothing over: the start waits for its end and runs then.
#[cfg(unix)]
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

/// The name both platforms know this app's claim and main window by.
pub const NAME: &str = "online.stellarr.Stellarr";

pub enum Start {
    /// This copy runs. Without a claim (no place for one, or a file system
    /// without locks) it runs unguarded.
    First(Option<Claim>),
    /// Another copy runs and was asked to come forward.
    Second,
}

/// [claim] for the start a quitting copy asked for. Nobody waits for that one
/// in front of the screen, so it is more patient with a slow end; a copy that
/// answers runs, and there is nothing to wait for.
pub fn claim_after() -> Start {
    for _ in 0..5 {
        let begun = std::time::Instant::now();
        match claim() {
            Start::Second if begun.elapsed() >= std::time::Duration::from_secs(9) => {}
            start => return start,
        }
    }
    Start::Second
}

/// The claim and the knock it answers.
#[cfg(unix)]
pub struct Claim {
    lock: std::fs::File,
    listener: Option<std::os::unix::net::UnixListener>,
}

/// How long a start waits for a copy that neither answers nor ends. One that
/// quits has a few seconds of its own to close an activity and the session.
#[cfg(unix)]
const PATIENCE: Duration = Duration::from_secs(10);

#[cfg(unix)]
pub fn claim() -> Start {
    // The runtime directory is private to the person and cleared at logout;
    // without one, the app's own state directory. On macOS that one holds
    // logs, which people clear away, and the settings' folder serves.
    let dir = if cfg!(target_os = "macos") {
        stellarr_client::system::config_dir()
    } else {
        std::env::var_os("XDG_RUNTIME_DIR")
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| crate::journal::directory("linux", |name| std::env::var_os(name)))
    };
    match dir {
        Some(dir) => claim_in(&dir),
        None => Start::First(None),
    }
}

#[cfg(unix)]
fn claim_in(dir: &Path) -> Start {
    use std::{
        fs,
        os::unix::{fs::OpenOptionsExt, net::UnixListener},
    };
    let socket = dir.join(format!("{NAME}.sock"));
    let lock = fs::create_dir_all(dir).and_then(|()| {
        fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .mode(0o600)
            .open(dir.join(format!("{NAME}.lock")))
    });
    let Ok(lock) = lock else {
        return Start::First(None);
    };
    let end = Instant::now() + PATIENCE;
    loop {
        match lock.try_lock() {
            Ok(()) => {
                // A copy that ended leaves its socket.
                let _ = fs::remove_file(&socket);
                let listener = UnixListener::bind(&socket).ok();
                return Start::First(Some(Claim { lock, listener }));
            }
            Err(fs::TryLockError::WouldBlock) => {}
            Err(fs::TryLockError::Error(_)) => return Start::First(None),
        }
        // Without an answer the other copy is quitting, or not yet up.
        if knock(&socket, end) || Instant::now() >= end {
            return Start::Second;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Asks the copy that listens on `socket` to come forward, and tells whether
/// it does.
#[cfg(unix)]
fn knock(socket: &Path, end: Instant) -> bool {
    use std::io::{Read, Write};
    let Ok(mut stream) = std::os::unix::net::UnixStream::connect(socket) else {
        return false;
    };
    let left = end.saturating_duration_since(Instant::now());
    let _ = stream.set_read_timeout(Some(left.max(Duration::from_millis(1))));
    let mut answer = [0; 2];
    stream.write_all(b"raise\n").is_ok()
        && stream.read_exact(&mut answer).is_ok()
        && answer == *b"ok"
}

/// Calls `raise` for every knock on `listener` and answers the ones it takes.
#[cfg(unix)]
fn answer(listener: std::os::unix::net::UnixListener, raise: impl Fn() -> bool + Send + 'static) {
    use std::io::{Read, Write};
    let _ = std::thread::Builder::new()
        .name("stellarr-instance".into())
        .spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                let mut knock = [0; 8];
                if stream
                    .read(&mut knock)
                    .is_ok_and(|n| knock[..n].starts_with(b"raise"))
                    && raise()
                {
                    let _ = stream.write_all(b"ok");
                }
            }
        });
}

/// The claim of a copy that runs. It lasts until the process ends.
#[cfg(unix)]
pub struct Served(Arc<AtomicBool>);

#[cfg(unix)]
impl Served {
    /// This copy is quitting: a start from now on waits for its end.
    pub fn quit(&self) {
        self.0.store(true, Relaxed)
    }
}

#[cfg(unix)]
impl Claim {
    /// Holds the claim until the app exits and calls `raise` whenever a
    /// second start knocks; `raise` tells whether the app comes forward.
    pub fn serve(self, raise: impl Fn() -> bool + Send + 'static) -> Served {
        let Self { lock, listener } = self;
        // The lock is released when the process ends, however it ends.
        std::mem::forget(lock);
        let quitting = Arc::new(AtomicBool::new(false));
        if let Some(listener) = listener {
            let quitting = quitting.clone();
            answer(listener, move || !quitting.load(Relaxed) && raise());
        }
        Served(quitting)
    }
}

/// On Windows the claim is a named mutex held until exit, and a second
/// start brings the running copy's main window, found by its class, to
/// the front itself: only the process the person just started may.
#[cfg(windows)]
pub struct Claim(stellarr_client::system::Instance);

#[cfg(windows)]
pub fn claim() -> Start {
    match stellarr_client::system::claim_instance(NAME, NAME) {
        Some(instance) => Start::First(Some(Claim(instance))),
        None => Start::Second,
    }
}

#[cfg(windows)]
pub struct Served;

#[cfg(windows)]
impl Served {
    /// This copy is quitting: a start from now on waits for its end.
    pub fn quit(&self) {
        stellarr_client::system::leave_instance(NAME)
    }
}

#[cfg(windows)]
impl Claim {
    pub fn serve(self, _: impl Fn() -> bool + Send + 'static) -> Served {
        // The mutex goes when the process ends, however it ends.
        std::mem::forget(self.0);
        Served
    }
}

#[cfg(not(any(unix, windows)))]
pub struct Claim;

#[cfg(not(any(unix, windows)))]
pub fn claim() -> Start {
    Start::First(Some(Claim))
}

#[cfg(not(any(unix, windows)))]
pub struct Served;

#[cfg(not(any(unix, windows)))]
impl Served {
    pub fn quit(&self) {}
}

#[cfg(not(any(unix, windows)))]
impl Claim {
    pub fn serve(self, _: impl Fn() -> bool + Send + 'static) -> Served {
        Served
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, sync::mpsc};

    // Short: a socket's path has to fit in about a hundred bytes.
    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::path::Path::new("/tmp").join(format!("stl-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_second_start_hands_over_and_exits() {
        let dir = scratch("one");
        let Start::First(Some(claim)) = claim_in(&dir) else {
            panic!("the first start claims")
        };
        let (tx, raised) = mpsc::channel();
        claim.serve(move || tx.send(()).is_ok());
        // The first knock is answered: a start that had to wait for more
        // would have knocked again.
        for _ in 0..2 {
            assert!(matches!(claim_in(&dir), Start::Second));
            assert_eq!(raised.try_iter().count(), 1);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_start_while_a_copy_quits_runs_once_it_has_ended() {
        let dir = scratch("quit");
        let Start::First(Some(Claim { lock, listener })) = claim_in(&dir) else {
            panic!("the first start claims")
        };
        // As `serve` leaves it, but with a lock this test can let go of.
        let (asked, knocked) = mpsc::channel();
        answer(listener.unwrap(), move || {
            let _ = asked.send(());
            false
        });
        let quitting = std::thread::spawn(move || {
            // It ends only after the new start has asked it, twice.
            for _ in 0..2 {
                knocked.recv_timeout(Duration::from_secs(60)).unwrap();
            }
            drop(lock);
        });
        let Start::First(Some(claim)) = claim_in(&dir) else {
            panic!("nobody took the start over, and it gave up")
        };
        quitting.join().unwrap();
        // From here on it is the one that answers.
        let served = claim.serve(|| true);
        assert!(matches!(claim_in(&dir), Start::Second));
        served.quit();
        let socket = dir.join(format!("{NAME}.sock"));
        assert!(!knock(&socket, Instant::now() + Duration::from_secs(60)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_copy_that_ended_leaves_no_claim() {
        let dir = scratch("two");
        let Start::First(Some(claim)) = claim_in(&dir) else {
            panic!("the first start claims")
        };
        drop(claim);
        // Its socket is still there, its lock is not: at most a child that
        // another test starts just then still has it, until it runs its own
        // program, and the next start waits that long.
        assert!(dir.join(format!("{NAME}.sock")).exists());
        let Start::First(Some(claim)) = claim_in(&dir) else {
            panic!("the next start claims again")
        };
        assert!(claim.listener.is_some());
        fs::remove_dir_all(dir).unwrap();
    }
}
