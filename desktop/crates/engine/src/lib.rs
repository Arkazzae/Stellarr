//! The app's side of the activity engine. A helper process runs the browser
//! engine off screen and shows one activity; this crate starts it, talks to
//! it over a private stream ([`wire`]) and reads the pictures it paints from
//! memory both processes map ([`frames`]). Nothing here loads or links the
//! engine itself, so the app builds and runs without it.
//!
//! The helper never sees the account's session. It relays what the activity
//! asks for as `Bridge` messages; the app answers them with its own signed-in
//! client and sends back `Reply`.

pub mod frames;
pub mod link;
pub mod wire;

use frames::Frames;
use std::io::{self, BufReader, BufWriter, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
pub use wire::{FromHelper, Open, Rect, ToHelper};

/// A random number from the standard library's hasher seed, for names that
/// must not collide.
pub(crate) fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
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
    /// Whether the engine's own sandbox stays on.
    pub sandbox: bool,
    /// Extra engine switches, `name` or `name=value`; for test harnesses.
    pub switches: Vec<String>,
    /// Where the helper's own output goes; discarded when unset.
    pub log: Option<PathBuf>,
    /// How long a started helper may take to say hello before the app stops
    /// it and gives up.
    pub patience: Duration,
}

/// A running helper. Dropping it asks the helper to close, then stops it.
pub struct Engine {
    child: Mutex<Child>,
    writer: Mutex<BufWriter<Box<dyn Write + Send>>>,
    frames: Frames,
}

impl Engine {
    /// Starts the helper and waits for its hello. Messages arrive on the
    /// returned receiver; `wake` runs after each one, for an event loop.
    pub fn spawn(
        config: &Config,
        wake: Option<Box<dyn Fn() + Send>>,
    ) -> io::Result<(Engine, Receiver<FromHelper>)> {
        let mut frames = Frames::create(&config.runtime, config.max_width, config.max_height)?;
        let offer = link::Offer::new()?;
        let mut command = Command::new(&config.helper);
        command
            .arg(format!("--stellarr-engine={}", config.engine.display()))
            .arg(format!("--stellarr-profile={}", config.profile.display()))
            .arg(format!(
                "--stellarr-frames={}",
                frames.path().expect("new file").display()
            ))
            .arg(if config.sandbox {
                "--stellarr-sandbox"
            } else {
                "--stellarr-no-sandbox"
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
        let mut child = command.spawn()?;
        // A helper that fails or goes quiet before its hello is stopped, not
        // left running.
        let (reader, writer, first) =
            match offer.accept().and_then(|link| hello(link, config.patience)) {
                Ok(started) => started,
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error);
                }
            };
        // The helper has the file mapped now; nobody else needs its name.
        frames.unlink()?;
        let (tx, rx) = channel();
        tx.send(first).ok();
        std::thread::Builder::new()
            .name("engine-reader".into())
            .spawn(move || forward(reader, tx, wake))?;
        Ok((
            Engine {
                child: Mutex::new(child),
                writer: Mutex::new(BufWriter::new(writer)),
                frames,
            },
            rx,
        ))
    }

    pub fn send(&self, message: &ToHelper) -> io::Result<()> {
        wire::send(&mut *self.writer.lock().unwrap(), message)
    }

    pub fn frames(&self) -> &Frames {
        &self.frames
    }

    /// The helper's process id, for measurements.
    pub fn pid(&self) -> u32 {
        self.child.lock().unwrap().id()
    }

    /// Asks the helper to close and waits up to `patience` before stopping it.
    pub fn close(&self, patience: Duration) -> Option<std::process::ExitStatus> {
        let _ = self.send(&ToHelper::Close);
        let mut child = self.child.lock().unwrap();
        let start = Instant::now();
        while start.elapsed() < patience {
            if let Ok(Some(status)) = child.try_wait() {
                return Some(status);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = child.kill();
        child.wait().ok()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.close(Duration::from_secs(5));
    }
}

type Reader = BufReader<Box<dyn io::Read + Send>>;

/// Reads the helper's first message on its own thread, so that a helper
/// which opens the stream and then says nothing cannot hold the app for
/// longer than `patience`. The thread ends when the helper is stopped.
fn hello(
    link: link::Link,
    patience: Duration,
) -> io::Result<(Reader, Box<dyn Write + Send>, FromHelper)> {
    let mut reader = BufReader::new(link.reader);
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("engine-hello".into())
        .spawn(move || {
            let first = wire::receive::<FromHelper>(&mut reader);
            let _ = tx.send((first, reader));
        })?;
    let (first, reader) = rx.recv_timeout(patience).map_err(|_| {
        io::Error::new(
            io::ErrorKind::TimedOut,
            "the activity helper did not say hello in time",
        )
    })?;
    let first = first?;
    let greeted =
        matches!(&first, Some(FromHelper::Hello { protocol, .. }) if *protocol == wire::PROTOCOL);
    match first {
        Some(message) if greeted => Ok((reader, link.writer, message)),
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
