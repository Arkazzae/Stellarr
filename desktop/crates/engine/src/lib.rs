//! The app's side of the activity engine. A helper process runs the browser
//! engine off screen and shows one activity; this crate starts it, talks to
//! it over a private stream ([`wire`]) and reads the pictures it paints from
//! memory both processes map ([`frames`]). Nothing here loads or links the
//! engine itself, so the app builds and runs without it.
//!
//! The helper never sees the account's session. It relays what the activity
//! asks for as `Bridge` messages; the app answers them with its own signed-in
//! client and sends back `Reply`.

#[doc(hidden)]
pub mod fake;
pub mod frames;
pub mod link;
pub mod wire;

use frames::Frames;
use std::io::{self, BufReader, BufWriter, Write};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
pub use wire::{FromHelper, Media, Open, Rect, ToHelper};

/// The helper's exit codes that say why it ended.
pub mod exit {
    pub const NO_ENGINE: i32 = 70;
    pub const NO_APP: i32 = 71;
    pub const NO_START: i32 = 72;
    pub const NO_SANDBOX: i32 = 73;

    /// The code in words, for the app's log.
    pub fn told(code: i32) -> Option<&'static str> {
        Some(match code {
            NO_ENGINE => "no engine beside it",
            NO_APP => "it lost the app",
            NO_START => "the engine did not start",
            NO_SANDBOX => "no sandbox here",
            _ => return None,
        })
    }
}

/// A random number from the standard library's hasher seed, for names that
/// must not collide.
pub(crate) fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
}

/// Whether the engine runs in its own sandbox.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sandbox {
    /// Without it.
    #[default]
    Off,
    /// With it where the system allows it, else without it. On Linux the
    /// helper first checks that the kernel lets it make the namespaces the
    /// sandbox runs in; its hello says what it chose.
    Try,
    /// With it, or the engine does not start: a helper whose hello says it
    /// has none is stopped before it hears of any page.
    On,
}

/// How to start the helper.
#[derive(Clone, Debug)]
pub struct Config {
    /// The helper executable.
    pub helper: PathBuf,
    /// The engine pack: libcef and its resources.
    pub engine: PathBuf,
    /// The browser profile, which the app chooses and may delete.
    pub profile: PathBuf,
    /// A folder only this user enters, for the shared picture file.
    pub runtime: PathBuf,
    /// The largest picture the app accepts, in physical pixels.
    pub max_width: u32,
    pub max_height: u32,
    pub sandbox: Sandbox,
    /// An origin the engine keeps in a process of its own; empty for none.
    pub apart: String,
    /// Extra engine switches, `name` or `name=value`; for test harnesses.
    pub switches: Vec<String>,
    /// Where the helper's own output goes; discarded when unset.
    pub log: Option<PathBuf>,
    /// How long a started helper may take to say hello before the app stops
    /// it and gives up.
    pub patience: Duration,
}

/// How long a dropped engine's helper has to close before it is stopped.
const PATIENCE_ON_DROP: Duration = Duration::from_secs(5);

/// How long a helper that lost its stream has to end by itself, so that its
/// exit code can be told.
const LAST_WORD: Duration = Duration::from_millis(500);

/// How a helper ended, in words where its code is one of [`exit`].
pub fn said(status: ExitStatus) -> String {
    match status.code().and_then(exit::told) {
        Some(told) => format!("{status} ({told})"),
        None => status.to_string(),
    }
}

/// A running helper. Dropping it asks the helper to close and returns at
/// once; a thread of its own stops the helper if it has not closed in five
/// seconds.
pub struct Engine {
    helper: Mutex<Helper>,
    writer: Mutex<BufWriter<Box<dyn Write + Send>>>,
    frames: Frames,
}

/// What shows the activity: the helper process, or the stand-in of [`fake`]
/// on a thread of this process.
enum Helper {
    Process(Child),
    Thread(JoinHandle<io::Result<()>>),
    /// Stopped by `close`.
    Stopped,
}

impl Engine {
    /// Starts the helper and waits for its hello. Messages arrive on the
    /// returned receiver; `wake` runs after each one, for an event loop.
    pub fn spawn(
        config: &Config,
        wake: Option<Box<dyn Fn() + Send>>,
    ) -> io::Result<(Engine, Receiver<FromHelper>)> {
        let frames = Frames::create(&config.runtime, config.max_width, config.max_height)?;
        let offer = link::Offer::new()?;
        let mut command = Command::new(&config.helper);
        command
            .arg(format!("--stellarr-engine={}", config.engine.display()))
            .arg(format!("--stellarr-profile={}", config.profile.display()))
            .arg(format!(
                "--stellarr-frames={}",
                frames.path().expect("new file").display()
            ))
            .arg(match config.sandbox {
                Sandbox::On => "--stellarr-sandbox",
                Sandbox::Try => "--stellarr-try-sandbox",
                Sandbox::Off => "--stellarr-no-sandbox",
            })
            .args(
                config
                    .switches
                    .iter()
                    .map(|s| format!("--stellarr-switch={s}")),
            )
            .stdin(Stdio::null());
        match &config.log {
            Some(path) => {
                let file = std::fs::File::create(path)?;
                command.stdout(file.try_clone()?).stderr(file);
            }
            None => {
                command.stdout(Stdio::null()).stderr(Stdio::null());
            }
        }
        offer.prepare(&mut command);
        let mut child = launch(command)?;
        // A helper that fails or goes quiet before its hello is stopped, not
        // left running.
        let (reader, writer, first) = match offer.accept().and_then(|link| hello(link, config)) {
            Ok(started) => started,
            Err(error) => {
                // One that ended by itself says why with its code.
                let ended = left(&mut child, LAST_WORD);
                let _ = child.kill();
                let _ = child.wait();
                return Err(match ended {
                    Some(status) => io::Error::new(
                        error.kind(),
                        format!("{error}; it ended with {}", said(status)),
                    ),
                    None => error,
                });
            }
        };
        let apart = config.apart.clone();
        let link = (reader, writer, first);
        start(Helper::Process(child), link, apart, frames, wake)
    }

    /// Runs the stand-in helper of [`fake`] on a thread of this process
    /// instead of starting the helper: an in-memory stream, a real picture
    /// file and the same hello rule and `wake` as [`Engine::spawn`]. For
    /// tests of the app's side; no executable and no browser engine are
    /// needed.
    #[doc(hidden)]
    pub fn spawn_fake(
        config: &Config,
        mode: fake::Mode,
        wake: Option<Box<dyn Fn() + Send>>,
    ) -> io::Result<(Engine, Receiver<FromHelper>)> {
        let frames = Frames::create(&config.runtime, config.max_width, config.max_height)?;
        let theirs = Frames::open(frames.path().expect("new file"))?;
        let (ours, link) = link::pair();
        let thread = std::thread::Builder::new()
            .name("engine-fake".into())
            .spawn({
                let sandbox = config.sandbox;
                move || fake::run(link, theirs, mode, sandbox)
            })?;
        let (reader, writer, first) = match hello(ours, config) {
            Ok(started) => started,
            Err(error) => {
                // Our end of the stream is gone, so the stand-in ends now.
                let _ = thread.join();
                return Err(error);
            }
        };
        let apart = config.apart.clone();
        let link = (reader, writer, first);
        start(Helper::Thread(thread), link, apart, frames, wake)
    }

    pub fn send(&self, message: &ToHelper) -> io::Result<()> {
        wire::send(&mut *self.writer.lock().unwrap(), message)
    }

    pub fn frames(&self) -> &Frames {
        &self.frames
    }

    /// The helper's process id while it runs, for measurements; `None` for
    /// the stand-in on a thread and once closed.
    pub fn pid(&self) -> Option<u32> {
        match &*self.helper.lock().unwrap() {
            Helper::Process(child) => Some(child.id()),
            _ => None,
        }
    }

    /// How the helper's process ended, if it did by itself just now.
    pub fn ended(&self) -> Option<ExitStatus> {
        match &mut *self.helper.lock().unwrap() {
            Helper::Process(child) => left(child, LAST_WORD),
            _ => None,
        }
    }

    /// Asks the helper to close and waits up to `patience` before stopping
    /// it. Returns the process's exit status. The stand-in on a thread counts
    /// as a success when it ended by itself in time; otherwise its stream is
    /// cut, which ends it, and the answer is `None`, as it is once closed.
    pub fn close(&self, patience: Duration) -> Option<ExitStatus> {
        let _ = self.send(&ToHelper::Close);
        let helper = std::mem::replace(&mut *self.helper.lock().unwrap(), Helper::Stopped);
        stop(helper, patience, || {
            *self.writer.lock().unwrap() = BufWriter::new(Box::new(io::sink()));
        })
    }
}

/// Starts the helper process. On Linux the helper is told to stop when the
/// thread that started it ends (`PR_SET_PDEATHSIG` follows the thread, not
/// the process), so every helper is started by one thread of this crate that
/// lives as long as the app, whichever thread calls `Engine::spawn`. On
/// Windows the helper joins the app's job, which ends it and every process of
/// the engine when the app ends, also when it crashes or is killed. On macOS
/// the helper itself watches for the app's end.
fn launch(command: Command) -> io::Result<Child> {
    #[cfg(target_os = "linux")]
    {
        type Job = (Command, Sender<io::Result<Child>>);
        static LAUNCHER: Mutex<Option<Sender<Job>>> = Mutex::new(None);
        let gone = || io::Error::other("the helper's launcher is gone");
        let (tx, rx) = channel();
        {
            let mut launcher = LAUNCHER.lock().unwrap();
            if launcher.is_none() {
                let (jobs, queue) = channel::<Job>();
                std::thread::Builder::new()
                    .name("engine-launcher".into())
                    .spawn(move || {
                        for (mut command, reply) in queue {
                            let _ = reply.send(command.spawn());
                        }
                    })?;
                *launcher = Some(jobs);
            }
            let jobs = launcher.as_ref().expect("made above");
            jobs.send((command, tx)).map_err(|_| gone())?;
        }
        rx.recv().map_err(|_| gone())?
    }
    #[cfg(not(target_os = "linux"))]
    {
        let mut command = command;
        let child = command.spawn()?;
        // Without the job a helper still leaves when its stream ends, as it
        // does when the app goes.
        #[cfg(windows)]
        if let Err(error) = job::join(&child) {
            eprintln!("stellarr-engine: the helper runs outside the app's job: {error}");
        }
        Ok(child)
    }
}

/// The processes in the job every helper of this app runs in; for tests.
#[cfg(windows)]
#[doc(hidden)]
pub use job::members as job_members;

/// The job every helper of this app runs in. Only the app holds its handle,
/// open until the app ends, and Windows then stops every process in the job:
/// the helpers and the processes the engine started under them.
#[cfg(windows)]
mod job {
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_BASIC_PROCESS_ID_LIST, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation, QueryInformationJobObject,
        SetInformationJobObject,
    };

    /// The job's handle as a number, or 0 when Windows gave none.
    static JOB: OnceLock<usize> = OnceLock::new();

    fn create() -> usize {
        // SAFETY: an unnamed job with default security, then its limits from
        // a zeroed plain struct; a job without them is closed again.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return 0;
            }
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let set = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if set == 0 {
                CloseHandle(job);
                return 0;
            }
            job as usize
        }
    }

    /// Every process in the job now: the helpers and the processes the
    /// engine started under them, those in the engine's own sandbox jobs
    /// inside this one included.
    pub fn members() -> io::Result<Vec<u32>> {
        let job = JOB.get().copied().unwrap_or(0);
        if job == 0 {
            return Ok(Vec::new());
        }
        // The list's two counts share the first word; the ids follow.
        let mut list = vec![0usize; 1 + 4096];
        // SAFETY: the job stays open for the app's life, and the buffer is
        // ours, aligned for the list and as long as we say.
        let asked = unsafe {
            QueryInformationJobObject(
                job as _,
                JobObjectBasicProcessIdList,
                list.as_mut_ptr().cast(),
                size_of_val(list.as_slice()) as u32,
                std::ptr::null_mut(),
            )
        };
        if asked == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: Windows filled the list's header and this many ids.
        let header = unsafe { &*list.as_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>() };
        let count = header.NumberOfProcessIdsInList as usize;
        Ok(list[1..1 + count].iter().map(|&id| id as u32).collect())
    }

    pub(super) fn join(child: &Child) -> io::Result<()> {
        let job = *JOB.get_or_init(create);
        if job == 0 {
            return Err(io::Error::other("no job for the engine"));
        }
        // SAFETY: the job stays open for the app's life and the child's
        // handle while `child` lives.
        if unsafe { AssignProcessToJobObject(job as _, child.as_raw_handle() as _) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use std::os::windows::io::AsRawHandle;
        use std::process::{Command, Stdio};
        use windows_sys::Win32::System::JobObjects::IsProcessInJob;

        #[test]
        fn a_started_helper_runs_in_the_job_that_ends_with_the_app() {
            let mut command = Command::new("cmd");
            command
                .args(["/c", "ping -n 30 127.0.0.1"])
                .stdout(Stdio::null());
            let mut child = super::super::launch(command).unwrap();
            let job = *super::JOB.get().unwrap();
            let mut inside = 0;
            // SAFETY: both handles are open; the answer is a plain BOOL.
            let asked =
                unsafe { IsProcessInJob(child.as_raw_handle() as _, job as _, &mut inside) };
            let _ = child.kill();
            let _ = child.wait();
            assert!(
                asked != 0 && inside != 0,
                "{}",
                std::io::Error::last_os_error()
            );
        }
    }
}

/// Makes the engine of a helper that said hello, tells it what it starts
/// with and forwards what it says from here on to the returned receiver.
fn start(
    helper: Helper,
    (reader, writer, first): (Reader, Box<dyn Write + Send>, FromHelper),
    apart: String,
    frames: Frames,
    wake: Option<Box<dyn Fn() + Send>>,
) -> io::Result<(Engine, Receiver<FromHelper>)> {
    let mut engine = Engine {
        helper: Mutex::new(helper),
        writer: Mutex::new(BufWriter::new(writer)),
        frames,
    };
    // The helper has the file mapped now; nobody else needs its name.
    engine.frames.unlink()?;
    // One that is gone already is told of by its stream.
    let _ = engine.send(&ToHelper::Start { apart });
    let (tx, rx) = channel();
    tx.send(first).ok();
    std::thread::Builder::new()
        .name("engine-reader".into())
        .spawn(move || forward(reader, tx, wake))?;
    Ok((engine, rx))
}

/// How a process ended by itself within `patience`.
fn left(child: &mut Child, patience: Duration) -> Option<ExitStatus> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(None) if start.elapsed() < patience => {
                std::thread::sleep(Duration::from_millis(20));
            }
            ended => return ended.ok().flatten(),
        }
    }
}

/// Waits up to `patience` for a helper that was asked to close, then stops
/// it: a process is killed, and a thread loses its stream when `cut` runs.
fn stop(helper: Helper, patience: Duration, cut: impl FnOnce()) -> Option<ExitStatus> {
    let start = Instant::now();
    match helper {
        Helper::Process(mut child) => left(&mut child, patience).or_else(|| {
            let _ = child.kill();
            child.wait().ok()
        }),
        Helper::Thread(thread) => {
            while !thread.is_finished() && start.elapsed() < patience {
                std::thread::sleep(Duration::from_millis(20));
            }
            if !thread.is_finished() {
                cut();
                return None;
            }
            match thread.join() {
                Ok(Ok(())) => Some(ExitStatus::default()),
                _ => None,
            }
        }
        Helper::Stopped => None,
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let helper = std::mem::replace(
            self.helper
                .get_mut()
                .unwrap_or_else(PoisonError::into_inner),
            Helper::Stopped,
        );
        if matches!(helper, Helper::Stopped) {
            return;
        }
        let writer = std::mem::replace(
            self.writer
                .get_mut()
                .unwrap_or_else(PoisonError::into_inner),
            BufWriter::new(Box::new(io::sink())),
        );
        // A thread of its own stops the helper; when no thread can be
        // started, this caller stops it at once instead.
        let parts = Arc::new(Mutex::new(Some((helper, writer))));
        let theirs = parts.clone();
        let started = std::thread::Builder::new()
            .name("engine-stop".into())
            .spawn(move || {
                if let Some((helper, writer)) = theirs.lock().unwrap().take() {
                    finish(helper, writer, PATIENCE_ON_DROP);
                }
            });
        if started.is_err()
            && let Some((helper, writer)) = parts.lock().unwrap().take()
        {
            finish(helper, writer, Duration::ZERO);
        }
    }
}

/// Asks a helper to close over its own stream, then stops it as `stop` does;
/// the stream goes with the call.
fn finish(helper: Helper, mut writer: BufWriter<Box<dyn Write + Send>>, patience: Duration) {
    let _ = wire::send(&mut writer, &ToHelper::Close);
    stop(helper, patience, move || drop(writer));
}

type Reader = BufReader<Box<dyn io::Read + Send>>;

/// Reads the helper's first message on its own thread, so that a helper
/// which opens the stream and then says nothing cannot hold the app for
/// longer than its patience. The thread ends when the helper is stopped.
fn hello(
    link: link::Link,
    config: &Config,
) -> io::Result<(Reader, Box<dyn Write + Send>, FromHelper)> {
    let mut reader = BufReader::new(link.reader);
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("engine-hello".into())
        .spawn(move || {
            let first = wire::receive::<FromHelper>(&mut reader);
            let _ = tx.send((first, reader));
        })?;
    let (first, reader) = rx.recv_timeout(config.patience).map_err(|_| {
        io::Error::new(
            io::ErrorKind::TimedOut,
            "the activity helper did not say hello in time",
        )
    })?;
    let first = first?;
    match first {
        Some(FromHelper::Hello {
            protocol: wire::PROTOCOL,
            sandbox: false,
            ..
        }) if config.sandbox == Sandbox::On => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the activity helper has no sandbox",
        )),
        Some(
            message @ FromHelper::Hello {
                protocol: wire::PROTOCOL,
                ..
            },
        ) => Ok((reader, link.writer, message)),
        other => Err(io::Error::other(format!(
            "the activity helper did not start: {other:?}"
        ))),
    }
}

fn forward(mut reader: Reader, tx: Sender<FromHelper>, wake: Option<Box<dyn Fn() + Send>>) {
    loop {
        let message = match wire::receive::<FromHelper>(&mut reader) {
            Ok(Some(message)) => message,
            Ok(None) | Err(_) => FromHelper::Closed,
        };
        let last = message == FromHelper::Closed;
        if tx.send(message).is_err() {
            return;
        }
        if let Some(wake) = &wake {
            wake();
        }
        if last {
            return;
        }
    }
}

/// The activity's picture on the app's side, RGBA and always whole: each
/// frame from the helper changes only its dirty part.
#[derive(Default)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// What changed with the last frame taken.
    pub dirty: Rect,
}

impl Picture {
    /// Copies a `Frame` the helper sent and gives its slot back.
    pub fn take(
        &mut self,
        engine: &Engine,
        slot: u32,
        width: u32,
        height: u32,
        dirty: Rect,
    ) -> io::Result<()> {
        let result = self.apply(engine.frames(), slot, width, height, dirty);
        engine.send(&ToHelper::Release { slot })?;
        result
    }

    /// Copies a frame out of `frames` without giving the slot back.
    pub fn apply(
        &mut self,
        frames: &Frames,
        slot: u32,
        width: u32,
        height: u32,
        dirty: Rect,
    ) -> io::Result<()> {
        let mut dirty = dirty;
        if (width, height) != (self.width, self.height) {
            self.width = width;
            self.height = height;
            self.rgba = vec![0; width as usize * height as usize * 4];
            dirty = Rect::new(0, 0, width, height);
        }
        self.dirty = dirty.clamp(width, height);
        frames.read_rgba(slot, width, height, self.dirty, &mut self.rgba)
    }
}
