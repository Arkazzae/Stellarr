//! Independent opt-in captures and bounded viewers. Only compressed IVF frames cross
//! the codec boundary. Signalling, RTP, subscriptions and display stay native.
use super::*;
pub mod clip;
#[cfg(target_os = "linux")]
mod portal;
pub mod profile;
mod screen;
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
        if !self.system || self.revoked() || guard.codec.is_none() || guard.audio.is_some() {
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
        for mut child in [
            guard.audio.take(),
            guard.producer.take(),
            guard.codec.take(),
        ]
        .into_iter()
        .flatten()
        {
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
fn preset(quality: u8) -> (u32, u32, &'static str, &'static str) {
    match quality {
        1 => (1280, 720, "15", "1600k"),
        2 => (640, 360, "8", "450k"),
        3 => (854, 480, "24", "700k"),
        4 => (1280, 720, "30", "1500k"),
        5 => (1920, 1080, "30", "3000k"),
        6 => (1280, 720, "15", "1000k"),
        7 => (1920, 1080, "30", "2500k"),
        8 => (2560, 1440, "30", "5000k"),
        _ => (960, 540, "12", "900k"),
    }
}
pub(super) struct Capture {
    process: Process,
    screen: Option<Screen>,
    monitor: Option<Decoder>,
    /// The local decoder would not start; a published picture goes on
    /// without its local copy instead of retrying every key frame.
    monitor_failed: bool,
    sound: Option<audio::Share>,
    frames: Receiver<Vec<u8>>,
    deadline: Instant,
}
impl Capture {
    pub fn start(
        source: Source,
        permit: Arc<Permit>,
        routes: &devices::Routes,
    ) -> ResultWire<Self> {
        let quality = if source == Source::Camera {
            routes.quality
        } else if routes.screen_quality >= 3 {
            routes.screen_quality + 3
        } else {
            routes.screen_quality
        };
        if source == Source::Screen && routes.screen.portal() {
            #[cfg(target_os = "linux")]
            return portal::choose(permit, quality);
            #[cfg(not(target_os = "linux"))]
            return Err(ERROR);
        }
        let mut cmd = command()?;
        let selected = routes.selected[2]
            .clone()
            .or_else(|| env::var("STELLARR_CAMERA").ok());
        match source {
            Source::Camera if cfg!(windows) => {
                if let Some(name) = selected {
                    cmd.args(["-f", "dshow", "-i", &format!("video={name}")]);
                } else {
                    cmd.args(["-f", "vfwcap", "-i", "0"]);
                }
            }
            Source::Screen if cfg!(windows) => {
                let input = routes.screen.gdi_input()?;
                cmd.args([
                    "-f",
                    "gdigrab",
                    "-framerate",
                    preset(quality).2,
                    "-i",
                    &input,
                ]);
            }
            Source::Camera if cfg!(target_os = "linux") => {
                let device = selected.unwrap_or_else(|| "/dev/video0".into());
                if !device
                    .strip_prefix("/dev/video")
                    .is_some_and(|n| n.parse::<u32>().is_ok())
                {
                    return Err(ERROR);
                }
                cmd.args(["-f", "v4l2", "-i", &device]);
            }
            Source::Screen if cfg!(target_os = "linux") => {
                if !routes.screen.desktop() || screen::wayland() {
                    return Err(ERROR);
                }
                cmd.args([
                    "-f",
                    "x11grab",
                    "-framerate",
                    preset(quality).2,
                    "-i",
                    &env::var("DISPLAY").map_err(|_| ERROR)?,
                ]);
            }
            _ => return Err(ERROR),
        }
        let mut capture = Self::encode(cmd, permit, quality)?;
        if source == Source::Screen {
            capture.screen = Some(routes.screen.clone());
        }
        Ok(capture)
    }
    fn pipe(permit: Arc<Permit>, seconds: u64) -> (Self, SyncSender<Vec<u8>>) {
        let (tx, frames) = mpsc::sync_channel(2);
        (
            Self {
                process: Process(permit),
                frames,
                deadline: Instant::now() + Duration::from_secs(seconds),
                screen: None,
                monitor: None,
                monitor_failed: false,
                sound: None,
            },
            tx,
        )
    }
    fn encode(cmd: Command, permit: Arc<Permit>, quality: u8) -> ResultWire<Self> {
        let (capture, tx) = Self::pipe(permit.clone(), 8);
        Self::encode_to(cmd, &permit, quality, tx)?;
        Ok(capture)
    }
    fn encode_to(
        mut cmd: Command,
        permit: &Permit,
        quality: u8,
        tx: SyncSender<Vec<u8>>,
    ) -> ResultWire<()> {
        let (width, height, fps, bitrate) = preset(quality);
        let scale = SCALE
            .replace("960", &width.to_string())
            .replace("540", &height.to_string());
        cmd.args([
            "-an",
            "-vf",
            &format!("fps={fps},{scale}"),
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libvpx",
            "-deadline",
            "realtime",
            "-threads",
            "2",
            "-cpu-used",
            "6",
            "-lag-in-frames",
            "0",
            "-b:v",
            bitrate,
            "-g",
            fps,
            "-flush_packets",
            "1",
            "-f",
            "ivf",
            "pipe:1",
        ]);
        let (mut reader, _) = permit.launch(cmd, false)?;
        thread::Builder::new()
            .spawn(move || {
                let mut header = [0; 32];
                if reader.read_exact(&mut header).is_err()
                    || &header[..4] != b"DKIF"
                    || &header[8..12] != b"VP80"
                {
                    return;
                }
                let mut record = [0; 12];
                while reader.read_exact(&mut record).is_ok() {
                    let size = u32::from_le_bytes(record[..4].try_into().unwrap()) as usize;
                    if !(1..=LIMIT).contains(&size) {
                        break;
                    }
                    let mut packet = vec![0; size];
                    if reader.read_exact(&mut packet).is_err() || tx.send(packet).is_err() {
                        break;
                    }
                }
            })
            .map_err(|_| ERROR)?;
        Ok(())
    }
    pub fn sound(&mut self) -> ResultWire<Option<Vec<u8>>> {
        let permit = &self.process.0;
        if !permit.system {
            return Ok(None);
        }
        if self.sound.is_none() {
            self.sound = Some(audio::Share::start(permit.clone())?);
        }
        self.sound.as_mut().ok_or(ERROR)?.packet(permit)
    }
    pub fn preview(&mut self) -> ResultWire<Option<Vec<u8>>> {
        if let Some(decoder) = &mut self.monitor {
            return decoder.picture();
        }
        Ok(None)
    }
    /// Lets the local decoder go; `packet` starts another on a key frame.
    pub fn drop_preview(&mut self) {
        self.monitor = None;
    }
    // A local preview permit can never release a packet to the network.
    // Publishing requires a fresh encoder so that buffered frames stay private.
    pub fn packet(&mut self, monitor: bool) -> ResultWire<Option<Vec<u8>>> {
        if !monitor {
            self.monitor = None;
        }
        if self.process.0.revoked() || self.screen.as_ref().is_some_and(|s| !s.valid()) {
            return Err(ERROR);
        }
        match self.frames.try_recv() {
            Ok(data) => {
                self.deadline = Instant::now() + Duration::from_secs(8);
                if monitor
                    && self.monitor.is_none()
                    && !self.monitor_failed
                    && data.first().is_some_and(|b| b & 1 == 0)
                {
                    match Decoder::start(Codec::Vp8) {
                        Ok(decoder) => self.monitor = Some(decoder),
                        // A preview alone has nothing else to show.
                        Err(error) if self.process.0.local => return Err(error),
                        Err(_) => self.monitor_failed = true,
                    }
                }
                if let Some(decoder) = &self.monitor {
                    decoder.push(Codec::Vp8, &data);
                }
                Ok((!self.process.0.local).then_some(data))
            }
            Err(TryRecvError::Empty) if Instant::now() < self.deadline => Ok(None),
            _ => Err(ERROR),
        }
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

/// Runs where FFmpeg is missing, as on the test machine, so the local
/// decoder cannot start: a published picture goes on without its copy, a
/// preview alone fails.
#[test]
fn a_local_decoder_that_will_not_start_spares_a_published_picture() {
    if command().is_ok() {
        return;
    }
    let key = vec![0x10; 8];
    let (mut published, tx) = Capture::pipe(Arc::new(Permit::publish(false)), 8);
    tx.send(key.clone()).unwrap();
    assert_eq!(published.packet(true), Ok(Some(key.clone())));
    assert!(published.monitor.is_none() && published.monitor_failed);
    tx.send(key.clone()).unwrap();
    assert_eq!(published.packet(true), Ok(Some(key.clone())));
    let (mut preview, tx) = Capture::pipe(Arc::new(Permit::preview()), 8);
    tx.send(key).unwrap();
    assert!(preview.packet(true).is_err());
}

#[test]
#[ignore = "optional system FFmpeg; synthetic frames only"]
fn synthetic_video_round_trip() {
    let mut cmd = command().unwrap();
    cmd.args(["-f", "lavfi", "-i", "color=red:s=320x240:r=12"]);
    let permit = Arc::new(Permit::default());
    let enc = Capture::encode(cmd, permit.clone(), 0).unwrap();
    let start = Instant::now();
    let mut decoded = 0;
    let dec = Decoder::start(Codec::Vp8).unwrap();
    for _ in 0..50 {
        let data = enc.frames.recv_timeout(Duration::from_secs(5)).unwrap();
        dec.push(Codec::Vp8, &data);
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
            permit.stop();
            assert!(permit.children.lock().unwrap().codec.is_none());
            return;
        }
    }
    panic!("no decoded frame")
}

#[cfg(test)]
pub(super) fn keyframe() -> Vec<u8> {
    let mut cmd = command().unwrap();
    cmd.args(["-f", "lavfi", "-i", "testsrc2=s=320x240:r=12"]);
    let enc = Capture::encode(cmd, Default::default(), 0).unwrap();
    enc.frames.recv_timeout(Duration::from_secs(5)).unwrap()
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

#[test]
#[ignore = "optional system FFmpeg, synthetic local-only video"]
fn synthetic_video_preview_never_publishes() {
    let mut cmd = command().unwrap();
    cmd.args(["-f", "lavfi", "-i", "color=red:s=320x240:r=12"]);
    let permit = Arc::new(Permit::preview());
    let mut capture = Capture::encode(cmd, permit.clone(), 2).unwrap();
    let start = Instant::now();
    loop {
        assert!(start.elapsed() < Duration::from_secs(8));
        assert!(capture.packet(true).unwrap().is_none());
        if let Some(frame) = capture.preview().unwrap() {
            let center = 4 * (270 * 960 + 480);
            assert!(frame[center] > 240 && frame[center + 1] < 10);
            permit.stop();
            assert!(capture.packet(true).is_err());
            return;
        }
        thread::sleep(Duration::from_millis(12));
    }
}
