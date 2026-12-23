//! Independent opt-in captures and bounded viewers. Only raw pictures and
//! compressed IVF frames cross the codec boundary. Signalling, RTP,
//! subscriptions and display stay native.
use super::*;
pub(super) mod allocator;
mod capture;
pub mod clip;
mod decode;
#[cfg(any(target_os = "macos", test))]
mod feed;
pub mod input;
#[cfg(target_os = "macos")]
pub(super) mod mac;
#[cfg(target_os = "linux")]
pub(super) mod nodes;
mod pace;
mod picture;
#[cfg(target_os = "linux")]
mod portal;
pub mod profile;
mod screen;
#[cfg(test)]
pub(super) use capture::Limit;
pub(super) use capture::{Capture, Encoded, Layer, Plan};
pub(super) use decode::Viewer;
pub(super) use pace::Reel;
pub use picture::Picture;
pub(super) use screen::Screen;
use std::{
    env,
    io::{Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
};
use str0m::format::Codec;

pub(super) const ERROR: &str = "Wideo niedostępne. Sprawdź FFmpeg, urządzenie i uprawnienia.";
/// The camera went away in a call and no other took its place
/// (voiceClient.cameraLost).
pub(super) const CAMERA_LOST: &str = "Kamera została odłączona i nie znaleziono urządzenia zastępczego. Podłącz kamerę i włącz obraz ponownie.";
/// Neither the chosen camera nor the system's would open
/// (voiceClient.cameraUnavailable).
pub(super) const CAMERA_UNAVAILABLE: &str =
    "Wybrana kamera jest niedostępna albo używa jej inna aplikacja.";
/// The camera opened and gave nothing (voiceClient.cameraNoPicture).
pub(super) const NO_PICTURE: &str =
    "Kamera nie przekazała obrazu. Wybierz inne urządzenie i spróbuj ponownie.";
/// The system keeps the camera from the app. The web's
/// voiceClient.cameraDenied sends the person to the browser's settings, this
/// to the system's.
#[cfg(target_os = "macos")]
const CAMERA_DENIED: &str = "Dostęp do kamery został zablokowany. Zezwól na niego w ustawieniach systemu i spróbuj ponownie.";
const LIMIT: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Camera,
    Screen,
}
impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Self::Camera => "camera",
            Self::Screen => "screen",
        }
    }
    /// The stream its pictures go out as, another each time it is turned on,
    /// as the web's are.
    pub fn stream(self, run: u64) -> String {
        format!("{}-{run}", self.name())
    }
}

/// Every FFmpeg this client may run, best first: the one shipped beside the
/// app, then one named by `STELLARR_FFMPEG`, then the system's. A message's
/// video that the first cannot decode is tried with the next.
fn programs() -> Vec<PathBuf> {
    let mut found = Vec::new();
    if let Ok(app) = env::current_exe()
        && let Some(dir) = app.parent()
    {
        found.push(dir.join(if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        }));
    }
    if let Some(path) = env::var_os("STELLARR_FFMPEG") {
        found.push(PathBuf::from(path));
    }
    if cfg!(windows) {
        if let Some(dir) = env::var_os("ProgramFiles") {
            found.push(PathBuf::from(dir).join(r"ffmpeg\bin\ffmpeg.exe"));
        }
    } else {
        found.extend(
            [
                "/usr/bin/ffmpeg",
                "/usr/local/bin/ffmpeg",
                "/opt/homebrew/bin/ffmpeg",
            ]
            .map(PathBuf::from),
        );
    }
    let mut programs: Vec<PathBuf> = Vec::new();
    for program in found {
        if program.is_absolute() && program.is_file() && !programs.contains(&program) {
            programs.push(program);
        }
    }
    programs
}

/// The FFmpeg tried first, for the top of the log's copy.
pub(crate) fn first_ffmpeg() -> Option<PathBuf> {
    programs().into_iter().next()
}

/// The first FFmpeg of [`programs`].
fn command() -> ResultWire<Command> {
    let none = || crate::journal::tell("FFmpeg", "no FFmpeg was found");
    let program = first_ffmpeg().ok_or(ERROR).inspect_err(|_| none())?;
    Ok(command_at(&program))
}

/// `program` with the options every run here shares: no console window, no
/// report file, no input from the terminal, errors only.
fn command_at(program: &std::path::Path) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.env_remove("FFREPORT")
        .args([
            "-hide_banner",
            "-nostdin",
            "-loglevel",
            "error",
            "-filter_threads",
            "2",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    cmd
}

// A UI stop can close the device even if the network task is stuck in a
// signalling write. A revoked permit can never start another child.
#[derive(Debug, Default)]
pub(super) struct Permit {
    pub local: bool,
    pub system: bool,
    children: Mutex<Children>,
    stopped: watch::Sender<bool>,
}
/// What gives a capture its pictures.
#[derive(Debug)]
enum Producer {
    Program(Child),
    /// A system that hands them over itself.
    #[cfg(any(target_os = "macos", test))]
    System(Arc<feed::Feed>),
}
impl Producer {
    fn end(self) {
        match self {
            Self::Program(mut child) => {
                let _ = child.kill();
                let _ = child.wait();
            }
            #[cfg(any(target_os = "macos", test))]
            Self::System(feed) => feed.end(),
        }
    }
}
#[derive(Debug, Default)]
struct Children {
    producer: Option<Producer>,
    /// A camera opening beside the producer, to take its place.
    beside: Option<Producer>,
    codec: Option<Child>,
    audio: Option<Child>,
    /// A capture's encoders, one a layer, by number.
    encoders: Vec<(u64, Child)>,
    numbered: u64,
}
impl Permit {
    pub fn publish(system: bool) -> Self {
        Self {
            system,
            ..Default::default()
        }
    }
    #[cfg(target_os = "linux")]
    pub fn loopback(&self) -> ResultWire<std::process::ChildStdout> {
        let mut guard = self.children.lock().unwrap();
        if !self.system || self.revoked() || guard.producer.is_none() || guard.audio.is_some() {
            return Err(ERROR);
        }
        use std::{
            fs,
            os::{fd::AsRawFd, unix::fs::MetadataExt},
        };
        let executable = env::current_exe().map_err(|_| ERROR)?;
        let path = executable.with_file_name("stellarr-monitor");
        if !path.is_absolute() || path.is_symlink() || !path.is_file() {
            return Err(ERROR);
        }
        let mut file = fs::File::open(&path).map_err(|_| ERROR)?;
        let meta = file.metadata().map_err(|_| ERROR)?;
        let mut header = [0; 5];
        file.read_exact(&mut header).map_err(|_| ERROR)?;
        if header != *b"\x7fELF\x02"
            || !meta.is_file()
            || meta.mode() & 0o6022 != 0
            || meta.uid() != fs::metadata(&executable).map_err(|_| ERROR)?.uid()
        {
            return Err(ERROR);
        }
        // Pin the verified file through exec, even if a package update races us.
        let mut command = Command::new(format!("/proc/self/fd/{}", file.as_raw_fd()));
        command.env_clear().current_dir("/");
        for key in ["HOME", "XDG_RUNTIME_DIR", "XDG_CONFIG_HOME"] {
            if let Some(value) = env::var_os(key) {
                command.env(key, value);
            }
        }
        let child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| ERROR)?;
        let child = guard.audio.insert(child);
        child
            .stdin
            .as_mut()
            .ok_or(ERROR)?
            .write_all(b"monitor\n")
            .map_err(|_| ERROR)?;
        child.stdout.take().ok_or(ERROR)
    }
    pub fn preview() -> Self {
        Self {
            local: true,
            ..Default::default()
        }
    }
    pub fn stop(&self) {
        let mut guard = self.children.lock().unwrap();
        self.stopped.send_replace(true);
        let encoders = std::mem::take(&mut guard.encoders);
        let others = [guard.audio.take(), guard.codec.take()]
            .into_iter()
            .flatten();
        let others = others.chain(encoders.into_iter().map(|(_, child)| child));
        [guard.producer.take(), guard.beside.take()]
            .into_iter()
            .flatten()
            .chain(others.map(Producer::Program))
            .for_each(Producer::end);
    }
    /// Stops the producer, so another may open the device.
    fn end_producer(&self) {
        let child = self.children.lock().unwrap().producer.take();
        Self::end(child)
    }
    /// Starts a camera beside the producer in use, unless it was given up
    /// meanwhile.
    fn launch_beside(
        &self,
        mut cmd: Command,
        given_up: &AtomicBool,
    ) -> ResultWire<std::process::ChildStdout> {
        let mut guard = self.children.lock().unwrap();
        if self.revoked() || given_up.load(Ordering::Acquire) || guard.beside.is_some() {
            return Err(ERROR);
        }
        let mut child = cmd.spawn().map_err(|_| ERROR)?;
        let stdout = child.stdout.take().unwrap();
        guard.beside = Some(Producer::Program(child));
        Ok(stdout)
    }
    /// Takes the feed of a system that hands pictures over itself as the
    /// producer, or beside it with the flag of that camera, so that whatever
    /// ends those ends it.
    #[cfg(any(target_os = "macos", test))]
    fn hand(&self, feed: &Arc<feed::Feed>, beside: Option<&AtomicBool>) -> ResultWire<()> {
        let mut guard = self.children.lock().unwrap();
        let given_up = beside.is_some_and(|b| b.load(Ordering::Acquire));
        let place = match beside {
            Some(_) => &mut guard.beside,
            None => &mut guard.producer,
        };
        if self.revoked() || given_up || place.is_some() {
            return Err(ERROR);
        }
        *place = Some(Producer::System(feed.clone()));
        Ok(())
    }
    /// Stops the camera opening beside the producer, so that its device is
    /// free. One given up was stopped then, and the child is another's.
    fn end_beside(&self, given_up: &AtomicBool) {
        let child = {
            let mut guard = self.children.lock().unwrap();
            if given_up.load(Ordering::Acquire) {
                return;
            }
            guard.beside.take()
        };
        Self::end(child)
    }
    /// The same for good: it starts nothing any more.
    fn give_up(&self, given_up: &AtomicBool) {
        let child = {
            let mut guard = self.children.lock().unwrap();
            if given_up.swap(true, Ordering::AcqRel) {
                return;
            }
            guard.beside.take()
        };
        Self::end(child)
    }
    /// The camera opened beside the producer takes its place.
    fn adopt(&self) {
        let child = {
            let mut guard = self.children.lock().unwrap();
            let next = guard.beside.take();
            std::mem::replace(&mut guard.producer, next)
        };
        Self::end(child)
    }
    fn end(producer: Option<Producer>) {
        if let Some(producer) = producer {
            producer.end()
        }
    }
    /// Starts an encoder for a capture that publishes; a preview never
    /// encodes. Its number retires it.
    fn launch_encoder(
        &self,
        mut cmd: Command,
    ) -> ResultWire<(u64, std::process::ChildStdout, std::process::ChildStdin)> {
        let mut guard = self.children.lock().unwrap();
        if self.revoked() || self.local {
            return Err(ERROR);
        }
        let mut child = cmd.spawn().map_err(|_| ERROR)?;
        let (Some(stdout), Some(stdin)) = (child.stdout.take(), child.stdin.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ERROR);
        };
        guard.numbered += 1;
        let id = guard.numbered;
        guard.encoders.push((id, child));
        Ok((id, stdout, stdin))
    }
    fn retire(&self, id: u64) {
        let child = {
            let mut guard = self.children.lock().unwrap();
            let at = guard.encoders.iter().position(|(n, _)| *n == id);
            at.map(|at| guard.encoders.swap_remove(at).1)
        };
        Self::end(child.map(Producer::Program))
    }
    pub fn revoked(&self) -> bool {
        *self.stopped.borrow()
    }
    fn launch(
        &self,
        mut cmd: Command,
        producer: bool,
    ) -> ResultWire<(std::process::ChildStdout, Option<std::process::ChildStdin>)> {
        let mut guard = self.children.lock().unwrap();
        if self.revoked() || guard.codec.is_some() || (producer && guard.producer.is_some()) {
            return Err(ERROR);
        }
        let mut child = cmd.spawn().map_err(|_| ERROR)?;
        let stdout = child.stdout.take().unwrap();
        let stdin = child.stdin.take();
        if producer {
            guard.producer = Some(Producer::Program(child));
        } else {
            guard.codec = Some(child);
        }
        Ok((stdout, stdin))
    }
}
struct Process(Arc<Permit>);
impl Drop for Process {
    fn drop(&mut self) {
        self.0.stop();
    }
}
/// Pictures of an FFmpeg test source encoded as VP8 or VP9, in order.
#[cfg(test)]
pub(super) fn encoded(codec: Codec, source: &str, count: usize) -> Vec<Vec<u8>> {
    let encoder = if codec == Codec::Vp9 {
        "libvpx-vp9"
    } else {
        "libvpx"
    };
    let mut cmd = command().unwrap();
    cmd.args(["-f", "lavfi", "-i", source, "-frames:v", &count.to_string()])
        .args(["-c:v", encoder, "-deadline", "realtime", "-cpu-used", "8"])
        .args(["-b:v", "1M", "-f", "ivf", "pipe:1"]);
    let mut child = cmd.spawn().unwrap();
    let out = child.stdout.take().unwrap();
    let mut frames = Vec::new();
    let _ = capture::read_ivf(out, |data, _| {
        frames.push(data);
        frames.len() < count
    });
    let _ = child.kill();
    let _ = child.wait();
    frames
}

#[test]
#[ignore = "optional system FFmpeg; synthetic frames only"]
fn synthetic_video_round_trip() {
    let frames = encoded(Codec::Vp8, "color=red:s=320x240:r=12", 40);
    let start = Instant::now();
    let mut decoded = 0;
    let size = decode::Sizer::default()
        .read(Codec::Vp8, &frames[0])
        .and_then(|h| h.size)
        .unwrap();
    assert_eq!(size, (320, 240));
    let stream = decode::Stream::new(Default::default());
    let mut dec = decode::Decoder::start(Codec::Vp8, size, stream).unwrap();
    for data in &frames {
        assert!(dec.push(data, 0));
        let sent = Instant::now();
        while sent.elapsed() < Duration::from_millis(50) {
            let Some(picture) = dec.picture().unwrap() else {
                thread::sleep(Duration::from_millis(1));
                continue;
            };
            let [y, u, v] = picture.planes();
            let (w, h) = (picture.width() as usize, picture.height() as usize);
            let c = (h / 4) * w.div_ceil(2) + w / 4;
            assert!(y[(h / 2) * w + w / 2].abs_diff(81) < 8 && u[c] < 100 && v[c] > 230);
            decoded += 1;
            break;
        }
        if decoded < 24 {
            continue;
        }
        eprintln!(
            "synthetic VP8 320x240, {decoded} pictures including process startup and pipe transfers in {:?}",
            start.elapsed()
        );
        return;
    }
    panic!("{decoded} decoded pictures")
}

#[cfg(test)]
pub(super) fn keyframe(codec: Codec) -> Vec<u8> {
    encoded(codec, "testsrc2=s=320x240:r=12", 1).remove(0)
}

/// What each camera is opened by.
pub(super) fn cameras() -> Vec<String> {
    #[cfg(target_os = "macos")]
    return mac::camera::names();
    #[cfg(not(target_os = "macos"))]
    listed()
}
#[cfg(target_os = "linux")]
fn listed() -> Vec<String> {
    nodes::all().into_iter().map(|node| node.path).collect()
}
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn listed() -> Vec<String> {
    if !cfg!(windows) {
        return vec![];
    }
    let Ok(mut cmd) = command() else {
        return vec![];
    };
    let Ok(mut child) = cmd
        .args([
            "-loglevel",
            "info",
            "-list_devices",
            "true",
            "-f",
            "dshow",
            "-i",
            "dummy",
        ])
        .stderr(Stdio::piped())
        .spawn()
    else {
        return vec![];
    };
    let stdout = child.stderr.take().unwrap();
    let reader = thread::Builder::new().spawn(move || {
        let mut bytes = vec![];
        let _ = stdout.take(128 * 1024).read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes)
            .lines()
            .filter_map(|line| {
                let video = line.strip_suffix(" (video)")?;
                let (_, name) = video.split_once('"')?;
                Some(name.trim_end_matches('"').to_owned())
            })
            .take(64)
            .collect::<Vec<_>>()
    });
    let started = Instant::now();
    while matches!(child.try_wait(), Ok(None)) && started.elapsed() < Duration::from_secs(3) {
        thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
    reader.ok().and_then(|r| r.join().ok()).unwrap_or_default()
}
