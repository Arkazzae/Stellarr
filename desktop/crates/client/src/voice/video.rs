//! Independent opt-in captures and bounded viewers. Only raw pictures and
//! compressed IVF frames cross the codec boundary. Signalling, RTP,
//! subscriptions and display stay native.
use super::*;
pub(super) mod allocator;
mod capture;
pub mod clip;
mod picture;
#[cfg(target_os = "linux")]
mod portal;
pub mod profile;
mod screen;
pub(super) use capture::{Capture, Encoded, Layer, Plan};
pub use picture::Picture;
pub(super) use screen::Screen;
use std::{
    env,
    io::{Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Mutex,
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread,
};
use str0m::format::Codec;

pub(super) const ERROR: &str = "Wideo niedostępne. Sprawdź FFmpeg, urządzenie i uprawnienia.";
const LIMIT: usize = 2 * 1024 * 1024;
const SCALE: &str = "scale=960:540:force_original_aspect_ratio=decrease:force_divisible_by=2,pad=960:540:(ow-iw)/2:(oh-ih)/2,setsar=1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Camera,
    Screen,
}
impl Source {
    pub fn stream(self) -> &'static str {
        match self {
            Self::Camera => "camera",
            Self::Screen => "screen",
        }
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

/// The first FFmpeg of [`programs`].
fn command() -> ResultWire<Command> {
    let program = programs().into_iter().next().ok_or(ERROR)?;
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
#[derive(Debug, Default)]
struct Children {
    producer: Option<Child>,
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
        for mut child in [
            guard.audio.take(),
            guard.producer.take(),
            guard.codec.take(),
        ]
        .into_iter()
        .flatten()
        .chain(encoders.into_iter().map(|(_, child)| child))
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    /// Stops the producer, so another may open the device.
    fn end_producer(&self) {
        let child = self.children.lock().unwrap().producer.take();
        if let Some(mut child) = child {
            let _ = child.kill();
            let _ = child.wait();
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
        if let Some(mut child) = child {
            let _ = child.kill();
            let _ = child.wait();
        }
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
            guard.producer = Some(child);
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
pub(super) struct Decoder {
    _process: Process,
    codec: Codec,
    input: SyncSender<Vec<u8>>,
    frames: Receiver<Vec<u8>>,
    last: Instant,
}
impl Decoder {
    pub fn start(codec: Codec) -> ResultWire<Self> {
        let fourcc = match codec {
            Codec::Vp8 => b"VP80",
            Codec::Vp9 => b"VP90",
            _ => return Err(ERROR),
        };
        let mut cmd = command()?;
        cmd.stdin(Stdio::piped()).args([
            "-max_alloc",
            "67108864",
            "-max_pixels",
            "8847360",
            "-probesize",
            "32",
            "-analyzeduration",
            "1",
            "-threads",
            "2",
            "-f",
            "ivf",
            "-i",
            "pipe:0",
            "-an",
            "-vf",
            SCALE,
            "-pix_fmt",
            "rgba",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "pipe:1",
        ]);
        let process = Process(Default::default());
        let (mut reader, writer) = process.0.launch(cmd, false)?;
        let mut writer = writer.unwrap();
        let (input, rx) = mpsc::sync_channel::<Vec<u8>>(3);
        let (tx, frames) = mpsc::sync_channel(1);
        thread::Builder::new()
            .spawn(move || -> std::io::Result<()> {
                let mut header = [0; 32];
                header[..8].copy_from_slice(b"DKIF\0\0\x20\0");
                header[8..12].copy_from_slice(fourcc);
                header[12..14].copy_from_slice(&960u16.to_le_bytes());
                header[14..16].copy_from_slice(&540u16.to_le_bytes());
                header[16] = 30;
                header[20] = 1;
                writer.write_all(&header)?;
                for (i, p) in rx.into_iter().enumerate() {
                    writer.write_all(&(p.len() as u32).to_le_bytes())?;
                    writer.write_all(&(i as u64).to_le_bytes())?;
                    writer.write_all(&p)?;
                }
                Ok(())
            })
            .map_err(|_| ERROR)?;
        thread::Builder::new()
            .spawn(move || {
                loop {
                    let mut frame = vec![0; 960 * 540 * 4];
                    if reader.read_exact(&mut frame).is_err() {
                        break;
                    }
                    if matches!(tx.try_send(frame), Err(mpsc::TrySendError::Disconnected(_))) {
                        break;
                    }
                }
            })
            .map_err(|_| ERROR)?;
        Ok(Self {
            _process: process,
            codec,
            input,
            frames,
            last: Instant::now(),
        })
    }
    pub fn push(&self, codec: Codec, data: &[u8]) {
        if codec == self.codec && data.len() <= LIMIT {
            let _ = self.input.try_send(data.to_vec());
        }
    }
    pub fn picture(&mut self) -> ResultWire<Option<Vec<u8>>> {
        match self.frames.try_recv() {
            Ok(frame) => {
                self.last = Instant::now();
                Ok(Some(frame))
            }
            Err(TryRecvError::Empty) if self.last.elapsed() < Duration::from_secs(10) => Ok(None),
            _ => Err(ERROR),
        }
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
    let dec = Decoder::start(Codec::Vp8).unwrap();
    for data in &frames {
        dec.push(Codec::Vp8, data);
        if let Ok(frame) = dec.frames.recv_timeout(Duration::from_millis(50)) {
            let center = 4 * (270 * 960 + 480);
            assert!(frame[center] > 240 && frame[center + 1] < 10);
            decoded += 1;
            if decoded < 24 {
                continue;
            }
            eprintln!(
                "synthetic VP8 960x540, {decoded} frames including process startup and pipe transfers in {:?}",
                start.elapsed()
            );
            return;
        }
    }
    panic!("{decoded} decoded frames")
}

#[cfg(test)]
pub(super) fn keyframe(codec: Codec) -> Vec<u8> {
    encoded(codec, "testsrc2=s=320x240:r=12", 1).remove(0)
}

pub(super) fn cameras() -> Vec<String> {
    if cfg!(target_os = "linux") {
        return std::fs::read_dir("/dev")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let path = entry.path().to_str()?.to_owned();
                path.strip_prefix("/dev/video")?.parse::<u32>().ok()?;
                Some(path)
            })
            .take(64)
            .collect();
    }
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
