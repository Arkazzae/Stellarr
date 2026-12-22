//! One running copy per person. Starting with the system and then by hand
//! would otherwise sign in twice and ring twice: a second start hands over
//! to the running copy, which comes forward, and exits.

/// The name both platforms know this app's claim and main window by.
pub const NAME: &str = "online.stellarr.Stellarr";

pub enum Start {
    /// This copy runs. Without a claim (no place for one, or a file system
    /// without locks) it runs unguarded.
    First(Option<Claim>),
    /// Another copy runs and was asked to come forward.
    Second,
}

/// The claim and the knock it answers.
#[cfg(unix)]
pub struct Claim {
    lock: std::fs::File,
    listener: Option<std::os::unix::net::UnixListener>,
}

#[cfg(unix)]
pub fn claim() -> Start {
    // The runtime directory is private to the person and cleared at logout;
    // without one, the app's own state directory.
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| crate::journal::directory(false, |name| std::env::var_os(name)));
    match dir {
        Some(dir) => claim_in(&dir),
        None => Start::First(None),
    }
}

#[cfg(unix)]
fn claim_in(dir: &std::path::Path) -> Start {
    use std::{
        fs,
        io::Write,
        os::unix::{
            fs::OpenOptionsExt,
            net::{UnixListener, UnixStream},
        },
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
    match lock.try_lock() {
        Ok(()) => {
            // A copy that ended without cleaning up leaves its socket.
            let _ = fs::remove_file(&socket);
            let listener = UnixListener::bind(&socket).ok();
            Start::First(Some(Claim { lock, listener }))
        }
        Err(fs::TryLockError::WouldBlock) => {
            // The other copy may still be starting: knock for a moment.
            for _ in 0..40 {
                if let Ok(mut stream) = UnixStream::connect(&socket) {
                    let _ = stream.write_all(b"raise\n");
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Start::Second
        }
        Err(fs::TryLockError::Error(_)) => Start::First(None),
    }
}

#[cfg(unix)]
impl Claim {
    /// Holds the claim until the app exits and calls `raise` whenever a
    /// second start knocks.
    pub fn serve(self, raise: impl Fn() + Send + 'static) {
        use std::io::Read;
        let Self { lock, listener } = self;
        // The lock is released when the process ends, however it ends.
        std::mem::forget(lock);
        let Some(listener) = listener else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("stellarr-instance".into())
            .spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(1)));
                    let mut knock = [0; 8];
                    if stream
                        .read(&mut knock)
                        .is_ok_and(|n| knock[..n].starts_with(b"raise"))
                    {
                        raise()
                    }
                }
            });
    }
}

/// On Windows the claim is a named mutex held until exit, and a second
/// start brings the running copy's main window, found by its class, to
/// the front itself: only the process the person just started may.
#[cfg(windows)]
pub struct Claim;

#[cfg(windows)]
pub fn claim() -> Start {
    if stellarr_client::system::claim_instance(NAME, NAME) {
        Start::First(Some(Claim))
    } else {
        Start::Second
    }
}

#[cfg(windows)]
impl Claim {
    pub fn serve(self, _: impl Fn() + Send + 'static) {}
}

#[cfg(not(any(unix, windows)))]
pub struct Claim;

#[cfg(not(any(unix, windows)))]
pub fn claim() -> Start {
    Start::First(Some(Claim))
}

#[cfg(not(any(unix, windows)))]
impl Claim {
    pub fn serve(self, _: impl Fn() + Send + 'static) {}
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::mpsc,
        time::{Duration, Instant},
    };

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
        claim.serve(move || {
            let _ = tx.send(());
        });
        assert!(matches!(claim_in(&dir), Start::Second));
        raised.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(claim_in(&dir), Start::Second));
        raised.recv_timeout(Duration::from_secs(5)).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_copy_that_ended_leaves_no_claim() {
        let dir = scratch("two");
        let Start::First(Some(claim)) = claim_in(&dir) else {
            panic!("the first start claims")
        };
        drop(claim);
        // Its socket is still there, its lock is not.
        assert!(dir.join(format!("{NAME}.sock")).exists());
        // Unless a child holds it: one that another test starts just then has
        // every open file of this process until it runs its own program.
        let end = Instant::now() + Duration::from_secs(60);
        let claim = loop {
            if let Start::First(Some(claim)) = claim_in(&dir) {
                break claim;
            }
            assert!(Instant::now() < end, "the next start claims again");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(claim.listener.is_some());
        fs::remove_dir_all(dir).unwrap();
    }
}
