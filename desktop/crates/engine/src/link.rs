//! The byte stream between the app and the helper. On Unix it is a socket
//! pair whose second end the helper inherits as a file descriptor, so no
//! path or name exists for anybody else to open. On Windows it is two
//! one-way named pipes, because one synchronous handle cannot read and write
//! at the same time; each accepts a single local client. A helper on a thread
//! of the app's own process (the stand-in of `fake`) gets an in-memory pair.

use std::io::{self, Read, Write};
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender, channel};

pub struct Link {
    pub reader: Box<dyn Read + Send>,
    pub writer: Box<dyn Write + Send>,
}

/// Two ends of a stream inside this process: what one writes, the other
/// reads. Dropping an end's writer ends the other's reading, and writing
/// fails once the other end's reader is gone, as with a socket.
pub fn pair() -> (Link, Link) {
    let (up, from_up) = channel();
    let (down, from_down) = channel();
    (
        Link {
            reader: Box::new(Incoming::new(from_up)),
            writer: Box::new(Outgoing(down)),
        },
        Link {
            reader: Box::new(Incoming::new(from_down)),
            writer: Box::new(Outgoing(up)),
        },
    )
}

struct Incoming {
    chunks: Receiver<Vec<u8>>,
    chunk: Vec<u8>,
    at: usize,
}

impl Incoming {
    fn new(chunks: Receiver<Vec<u8>>) -> Self {
        Self {
            chunks,
            chunk: Vec::new(),
            at: 0,
        }
    }
}

impl Read for Incoming {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        while self.at == self.chunk.len() {
            match self.chunks.recv() {
                Ok(chunk) => {
                    self.chunk = chunk;
                    self.at = 0;
                }
                // The writer is gone: the end of the stream.
                Err(_) => return Ok(0),
            }
        }
        let count = buf.len().min(self.chunk.len() - self.at);
        buf[..count].copy_from_slice(&self.chunk[self.at..self.at + count]);
        self.at += count;
        Ok(count)
    }
}

struct Outgoing(Sender<Vec<u8>>);

impl Write for Outgoing {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !buf.is_empty() {
            self.0
                .send(buf.to_vec())
                .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The app's end before the helper runs.
pub(crate) struct Offer {
    #[cfg(unix)]
    ours: std::os::unix::net::UnixStream,
    #[cfg(unix)]
    theirs: Option<std::os::unix::net::UnixStream>,
    #[cfg(windows)]
    pipes: windows::Pipes,
}

impl Offer {
    pub(crate) fn new() -> io::Result<Self> {
        #[cfg(unix)]
        {
            let (ours, theirs) = std::os::unix::net::UnixStream::pair()?;
            Ok(Self {
                ours,
                theirs: Some(theirs),
            })
        }
        #[cfg(windows)]
        {
            Ok(Self {
                pipes: windows::Pipes::new()?,
            })
        }
    }

    /// Tells the helper's command line where its end is. On Linux the
    /// helper is also told to stop when the thread that starts it ends, which
    /// is why `Engine::spawn` starts it from a thread that never does.
    pub(crate) fn prepare(&self, command: &mut Command) {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            use std::os::unix::process::CommandExt;
            let fd = self.theirs.as_ref().expect("offered once").as_raw_fd();
            command.arg(format!("--stellarr-ipc-fd={fd}"));
            #[cfg(target_os = "linux")]
            let parent = std::process::id();
            // SAFETY: only fcntl, prctl and getppid run between fork and exec,
            // and all three are async-signal-safe.
            unsafe {
                command.pre_exec(move || {
                    if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
                        return Err(io::Error::last_os_error());
                    }
                    // The helper goes with the app, also when the app is
                    // killed or crashes, and does not start at all when the
                    // app went before this point.
                    #[cfg(target_os = "linux")]
                    {
                        let signal = libc::SIGTERM as libc::c_ulong;
                        if libc::prctl(libc::PR_SET_PDEATHSIG, signal) == -1 {
                            return Err(io::Error::last_os_error());
                        }
                        if libc::getppid() as u32 != parent {
                            return Err(io::Error::from_raw_os_error(libc::ESRCH));
                        }
                    }
                    Ok(())
                });
            }
        }
        #[cfg(windows)]
        {
            command.arg(format!("--stellarr-ipc-down={}", self.pipes.down_name));
            command.arg(format!("--stellarr-ipc-up={}", self.pipes.up_name));
        }
    }

    /// The app's end once the helper started.
    pub(crate) fn accept(self) -> io::Result<Link> {
        #[cfg(unix)]
        {
            drop(self.theirs);
            Ok(Link {
                reader: Box::new(self.ours.try_clone()?),
                writer: Box::new(self.ours),
            })
        }
        #[cfg(windows)]
        {
            self.pipes.accept()
        }
    }
}

/// The helper's end, from its command line.
pub fn connect(args: &[String]) -> io::Result<Link> {
    let value = |name: &str| {
        args.iter()
            .find_map(|a| a.strip_prefix(name)?.strip_prefix('='))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("missing {name}")))
    };
    #[cfg(unix)]
    {
        use std::os::fd::FromRawFd;
        let fd: i32 = value("--stellarr-ipc-fd")?
            .parse()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "--stellarr-ipc-fd"))?;
        // SAFETY: fstat only reads the descriptor's state.
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        if fd < 3
            || unsafe { libc::fstat(fd, &mut stat) } != 0
            || stat.st_mode & libc::S_IFMT != libc::S_IFSOCK
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "--stellarr-ipc-fd is not a socket",
            ));
        }
        // SAFETY: the app passed this descriptor for the helper alone to own.
        let stream = unsafe { std::os::unix::net::UnixStream::from_raw_fd(fd) };
        // Processes the engine starts never inherit it.
        // SAFETY: fcntl on a descriptor this process owns.
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
        Ok(Link {
            reader: Box::new(stream.try_clone()?),
            writer: Box::new(stream),
        })
    }
    #[cfg(windows)]
    {
        let down = std::fs::OpenOptions::new()
            .read(true)
            .open(value("--stellarr-ipc-down")?)?;
        let up = std::fs::OpenOptions::new()
            .write(true)
            .open(value("--stellarr-ipc-up")?)?;
        Ok(Link {
            reader: Box::new(down),
            writer: Box::new(up),
        })
    }
}

#[cfg(windows)]
mod windows {
    use super::Link;
    use std::ffi::OsStr;
    use std::fs::File;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{
        ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND, PIPE_ACCESS_OUTBOUND,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
        PIPE_TYPE_BYTE, PIPE_WAIT,
    };

    /// How long the app waits for a helper that never opens its pipes.
    const PATIENCE: Duration = Duration::from_secs(30);

    pub(super) struct Pipes {
        pub(super) down_name: String,
        pub(super) up_name: String,
        down: OwnedHandle,
        up: OwnedHandle,
    }

    fn pipe(name: &str, inbound: bool) -> io::Result<OwnedHandle> {
        let wide: Vec<u16> = OsStr::new(name).encode_wide().chain(Some(0)).collect();
        let access = if inbound {
            PIPE_ACCESS_INBOUND
        } else {
            PIPE_ACCESS_OUTBOUND
        };
        // SAFETY: the name is NUL-terminated and outlives the call.
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                access | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                1 << 16,
                1 << 16,
                0,
                std::ptr::null(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a valid handle this process now owns.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    fn wait(handle: &OwnedHandle) -> io::Result<()> {
        // SAFETY: a pipe handle this process owns, waited on synchronously.
        if unsafe { ConnectNamedPipe(handle.as_raw_handle(), std::ptr::null_mut()) } == 0 {
            // SAFETY: reads this thread's last error.
            let error = unsafe { GetLastError() };
            if error != ERROR_PIPE_CONNECTED {
                return Err(io::Error::from_raw_os_error(error as i32));
            }
        }
        Ok(())
    }

    impl Pipes {
        pub(super) fn new() -> io::Result<Self> {
            let base = format!(
                r"\\.\pipe\stellarr-engine-{}-{:016x}",
                std::process::id(),
                crate::random()
            );
            let down_name = format!("{base}-down");
            let up_name = format!("{base}-up");
            Ok(Self {
                down: pipe(&down_name, false)?,
                up: pipe(&up_name, true)?,
                down_name,
                up_name,
            })
        }

        pub(super) fn accept(self) -> io::Result<Link> {
            // A helper that dies before opening its pipes would leave the
            // waits below blocked; after a while the app opens them itself
            // and reads an empty stream instead.
            let done = Arc::new(AtomicBool::new(false));
            let watch = done.clone();
            let names = (self.down_name.clone(), self.up_name.clone());
            std::thread::spawn(move || {
                let start = Instant::now();
                while !watch.load(Ordering::Acquire) {
                    if start.elapsed() > PATIENCE {
                        let _ = std::fs::OpenOptions::new().read(true).open(&names.0);
                        let _ = std::fs::OpenOptions::new().write(true).open(&names.1);
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            });
            let result = wait(&self.down).and_then(|()| wait(&self.up));
            done.store(true, Ordering::Release);
            result?;
            Ok(Link {
                reader: Box::new(File::from(self.up)),
                writer: Box::new(File::from(self.down)),
            })
        }
    }
}
