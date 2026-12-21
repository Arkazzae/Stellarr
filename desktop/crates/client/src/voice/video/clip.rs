//! A video file from a message, read by FFmpeg as the call's pictures are:
//! one process for the pictures and one for the sound, both from the same
//! point of the file. The pictures keep their own clock, started when the
//! first one arrives, and the sound goes out on the clips' route.
use super::command;
use crate::voice::audio::player::{Feed, Route, UNREADABLE};
use std::{
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

type ResultWire<T> = Result<T, &'static str>;

/// Pictures a second. A faster file has frames dropped, a slower one has
/// them repeated, so a picture's time is its number over this.
pub const RATE: f64 = 30.;
/// The largest side of a picture, scaled down by FFmpeg.
pub const SIDE: u32 = 960;
/// How long the first picture may take.
const FIRST: Duration = Duration::from_secs(15);

/// One picture of the file, `at` seconds in.
pub struct Picture {
    pub at: f64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// A file written for FFmpeg to read: readable by this user alone, and
/// removed when the last player reading it goes.
pub struct Spool(PathBuf);
impl Spool {
    /// A new empty file in the temporary directory, open for writing.
    pub fn create() -> std::io::Result<(Self, std::fs::File)> {
        let path = std::env::temp_dir().join(format!("stellarr-clip-{}", crate::new_message_id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(&path)?;
        Ok((Self(path), file))
    }
    /// A file already written, taken over.
    pub fn adopt(path: PathBuf) -> Self {
        Self(path)
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for Spool {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
impl std::fmt::Debug for Spool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Spool")
    }
}

/// A child process killed and reaped when its owner goes.
struct Process(Option<Child>);
impl Drop for Process {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// The time on screen: paused, or running since an instant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    at: f64,
    since: Option<Instant>,
}
impl Clock {
    pub fn new(at: f64) -> Self {
        Self { at, since: None }
    }
    pub fn now(&self) -> f64 {
        self.at + self.since.map_or(0., |s| s.elapsed().as_secs_f64())
    }
    pub fn run(&mut self, running: bool) {
        match (running, self.since) {
            (true, None) => self.since = Some(Instant::now()),
            (false, Some(_)) => (self.at, self.since) = (self.now(), None),
            _ => {}
        }
    }
    pub fn running(&self) -> bool {
        self.since.is_some()
    }
}

pub struct Player {
    // The processes go before the file they read.
    _pictures_process: Process,
    pictures: Receiver<Picture>,
    sound: Option<Feed>,
    sound_done: bool,
    /// Kept until the processes are gone.
    _file: Arc<Spool>,
    clock: Clock,
    paused: bool,
    /// The next picture, read early and held until its time.
    next: Option<Picture>,
    shown: usize,
    pictures_done: bool,
    started: Instant,
    duration: Arc<Mutex<Option<f64>>>,
}

impl Player {
    /// Starts reading `file` at `from` seconds. Its sound goes out on
    /// `route` at `level`; without a route the video plays silently.
    pub fn start(
        file: Arc<Spool>,
        from: f64,
        route: Option<Route>,
        level: f32,
    ) -> ResultWire<Self> {
        let path = file.path().to_path_buf();
        let from = from.max(0.);
        let start = format!("{from:.3}");
        let mut cmd = command()?;
        cmd.stderr(Stdio::piped()).args([
            // Info for the length line, which the error level leaves out.
            "-loglevel",
            "info",
            "-nostats",
            "-max_alloc",
            "67108864",
            "-max_pixels",
            "8847360",
            "-threads",
            "2",
            "-ss",
            &start,
            "-i",
        ]);
        cmd.arg(&path).args([
            "-map",
            "0:v:0",
            "-an",
            "-sn",
            "-dn",
            "-vf",
            &format!(
                "fps={RATE},scale=w='min({SIDE},iw)':h='min({SIDE},ih)':force_original_aspect_ratio=decrease"
            ),
            "-pix_fmt",
            "rgba",
            "-c:v",
            "pam",
            "-f",
            "image2pipe",
            "pipe:1",
        ]);
        let mut child = cmd.spawn().map_err(|_| super::ERROR)?;
        let stdout = child.stdout.take().ok_or(super::ERROR)?;
        let stderr = child.stderr.take().ok_or(super::ERROR)?;
        let process = Process(Some(child));
        let duration = Arc::new(Mutex::new(None));
        let found = duration.clone();
        thread::Builder::new()
            .name("media-video-log".into())
            .spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    if let Some(seconds) = length(&line) {
                        found.lock().unwrap().get_or_insert(seconds);
                    }
                }
            })
            .map_err(|_| super::ERROR)?;
        let (tx, pictures) = mpsc::sync_channel(3);
        thread::Builder::new()
            .name("media-video".into())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut n = 0usize;
                while let Ok(Some((width, height, rgba))) = read_pam(&mut reader) {
                    let at = from + n as f64 / RATE;
                    n += 1;
                    if tx
                        .send(Picture {
                            at,
                            width,
                            height,
                            rgba,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .map_err(|_| super::ERROR)?;
        let sound = match route {
            Some(route) => Some(Feed::start(route, from, level, move |feed| {
                sound(&path, &start, feed)
            })?),
            None => None,
        };
        Ok(Self {
            _pictures_process: process,
            pictures,
            sound_done: sound.is_none(),
            sound,
            _file: file,
            clock: Clock::new(from),
            paused: false,
            next: None,
            shown: 0,
            pictures_done: false,
            started: Instant::now(),
            duration,
        })
    }
    pub fn position(&self) -> f64 {
        self.clock.now()
    }
    pub fn pause(&mut self, paused: bool) {
        self.paused = paused;
        if let Some(sound) = &self.sound {
            sound.pause(paused)
        }
        // The clock waits for the first picture before it runs.
        if paused || self.shown > 0 {
            self.clock.run(!paused)
        }
    }
    pub fn level(&self, level: f32) {
        if let Some(sound) = &self.sound {
            sound.level(level)
        }
    }
    /// The length FFmpeg read from the file, once it has.
    pub fn duration(&self) -> Option<f64> {
        *self.duration.lock().unwrap()
    }
    /// The newest picture due by now, when there is a new one. A paused
    /// player still shows the first picture after a seek.
    pub fn picture(&mut self) -> Option<Picture> {
        let mut due = None;
        loop {
            if self.next.is_none() {
                match self.pictures.try_recv() {
                    Ok(p) => self.next = Some(p),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.pictures_done = true;
                        break;
                    }
                }
            }
            let first = self.shown == 0 && due.is_none();
            let Some(p) = self.next.take_if(|p| first || p.at <= self.clock.now()) else {
                break;
            };
            if first && !self.paused {
                self.clock = Clock::new(p.at);
                self.clock.run(true);
            }
            due = Some(p);
            self.shown += 1;
        }
        due
    }
    /// Ended, or failed: a file that gives no picture, a sound route that
    /// fails, or a first picture that never comes.
    pub fn poll(&mut self) -> Option<ResultWire<()>> {
        if let Some(sound) = &mut self.sound
            && !self.sound_done
        {
            match sound.poll() {
                Some(Ok(())) => self.sound_done = true,
                Some(Err(e)) => return Some(Err(e)),
                None => {}
            }
        }
        if self.shown == 0 {
            if self.pictures_done {
                return Some(Err(UNREADABLE));
            }
            if self.started.elapsed() > FIRST {
                return Some(Err(UNREADABLE));
            }
            return None;
        }
        (self.pictures_done && self.next.is_none() && self.sound_done).then_some(Ok(()))
    }
}

/// The sound of the file from `start`, mono at 48 kHz. A file without
/// sound gives none, which is not an error.
fn sound(
    path: &Path,
    start: &str,
    feed: &mut dyn FnMut(&[f32]) -> ResultWire<()>,
) -> ResultWire<()> {
    let mut cmd = command()?;
    cmd.args(["-threads", "1", "-ss", start, "-i"])
        .arg(path)
        .args([
            "-map", "0:a:0?", "-vn", "-sn", "-dn", "-ac", "1", "-ar", "48000", "-f", "f32le",
            "pipe:1",
        ]);
    let mut child = cmd.spawn().map_err(|_| super::ERROR)?;
    let mut out = child.stdout.take().ok_or(super::ERROR)?;
    let _process = Process(Some(child));
    let mut bytes = vec![0u8; 4 * crate::voice::audio::N];
    let mut samples = Vec::with_capacity(crate::voice::audio::N);
    loop {
        let mut filled = 0;
        while filled < bytes.len() {
            match out.read(&mut bytes[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return Err(UNREADABLE),
            }
        }
        samples.clear();
        samples.extend(
            bytes[..filled - filled % 4]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .map(|x| if x.is_finite() { x } else { 0. }),
        );
        if !samples.is_empty() {
            feed(&samples)?;
        }
        if filled < bytes.len() {
            return Ok(());
        }
    }
}

/// `Duration: 00:01:02.50` in FFmpeg's description of its input.
fn length(line: &str) -> Option<f64> {
    let rest = line.trim_start().strip_prefix("Duration: ")?;
    let stamp = rest.split(',').next()?.trim();
    let mut parts = stamp.split(':');
    let (h, m, s) = (parts.next()?, parts.next()?, parts.next()?);
    let seconds =
        h.parse::<f64>().ok()? * 3600. + m.parse::<f64>().ok()? * 60. + s.parse::<f64>().ok()?;
    (parts.next().is_none() && seconds.is_finite() && seconds > 0.).then_some(seconds)
}

/// One picture in the portable arbitrary map format: a short text header
/// and then the pixels, four bytes each. None at the end of the stream.
fn read_pam(reader: &mut impl BufRead) -> std::io::Result<Option<(u32, u32, Vec<u8>)>> {
    let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    let (mut width, mut height, mut depth) = (0u32, 0u32, 0u32);
    let mut line = String::new();
    let mut first = true;
    loop {
        line.clear();
        if reader.by_ref().take(128).read_line(&mut line)? == 0 {
            return if first { Ok(None) } else { Err(bad()) };
        }
        let text = line.trim_end();
        if first {
            if text != "P7" {
                return Err(bad());
            }
            first = false;
            continue;
        }
        let mut words = text.splitn(2, ' ');
        let (key, value) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
        match key {
            "ENDHDR" => break,
            "WIDTH" => width = value.parse().map_err(|_| bad())?,
            "HEIGHT" => height = value.parse().map_err(|_| bad())?,
            "DEPTH" => depth = value.parse().map_err(|_| bad())?,
            "MAXVAL" if value != "255" => return Err(bad()),
            _ => {}
        }
    }
    if depth != 4 || width == 0 || height == 0 || width > 2048 || height > 2048 {
        return Err(bad());
    }
    let mut rgba = vec![0; (4 * width * height) as usize];
    reader.read_exact(&mut rgba)?;
    Ok(Some((width, height, rgba)))
}

/// Where a test's videos come from, when it is given FFmpeg.
pub fn ffmpeg_available() -> bool {
    command().is_ok()
}

/// Writes a short test video to `dir`: moving colour with a tone.
pub fn synthetic(dir: &Path, seconds: u32) -> ResultWire<PathBuf> {
    let path = dir.join(format!("synthetic-{}.mp4", crate::new_message_id()));
    let mut cmd = command()?;
    cmd.args([
        "-f",
        "lavfi",
        "-i",
        &format!("testsrc2=s=320x180:r=24:d={seconds}"),
        "-f",
        "lavfi",
        "-i",
        &format!("sine=frequency=440:duration={seconds}"),
        "-shortest",
        "-pix_fmt",
        "yuv420p",
    ])
    .arg(&path);
    let status = cmd.status().map_err(|_| super::ERROR)?;
    status.success().then_some(path).ok_or(super::ERROR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_read_from_their_headers() {
        let mut bytes =
            b"P7\nWIDTH 2\nHEIGHT 1\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n".to_vec();
        bytes.extend([1, 2, 3, 255, 4, 5, 6, 255]);
        bytes.extend(b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 4\nMAXVAL 255\nENDHDR\n");
        bytes.extend([9, 9, 9, 255]);
        let mut reader = BufReader::new(&bytes[..]);
        let (w, h, rgba) = read_pam(&mut reader).unwrap().unwrap();
        assert_eq!((w, h, rgba.len()), (2, 1, 8));
        assert_eq!(read_pam(&mut reader).unwrap().unwrap().2, [9, 9, 9, 255]);
        assert!(read_pam(&mut reader).unwrap().is_none());
        for broken in [
            &b"P6\n"[..],
            b"P7\nWIDTH 3000\nHEIGHT 1\nDEPTH 4\nMAXVAL 255\nENDHDR\n",
            b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 3\nMAXVAL 255\nENDHDR\n",
            b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 4\nMAXVAL 255\nENDHDR\n\x01",
        ] {
            assert!(read_pam(&mut BufReader::new(broken)).is_err());
        }
    }

    #[test]
    fn the_length_comes_from_the_input_description() {
        assert_eq!(
            length("  Duration: 00:01:02.50, start: 0.000000, bitrate: 1 kb/s"),
            Some(62.5)
        );
        assert_eq!(length("  Duration: N/A, start: 0.000000"), None);
        assert_eq!(length("Stream #0:0: Video: h264"), None);
    }

    #[test]
    fn the_clock_waits_while_paused() {
        let mut clock = Clock::new(3.);
        assert_eq!(clock.now(), 3.);
        clock.run(true);
        std::thread::sleep(Duration::from_millis(20));
        clock.run(false);
        let held = clock.now();
        assert!(held >= 3.02);
        std::thread::sleep(Duration::from_millis(10));
        assert_eq!(clock.now(), held);
        assert!(!clock.running());
    }

    /// Needs FFmpeg, which the test machine lacks; CI has it.
    #[test]
    #[ignore = "optional system FFmpeg; synthetic file only"]
    fn a_synthetic_file_plays_seeks_and_ends() {
        let dir = std::env::temp_dir();
        let path = Arc::new(Spool::adopt(synthetic(&dir, 2).unwrap()));
        let queue = Arc::new(Mutex::new(std::collections::VecDeque::new()));
        let mut player =
            Player::start(path.clone(), 0., Some(Route::Held(queue.clone())), 1.).unwrap();
        let started = Instant::now();
        let mut pictures = 0;
        let ended = loop {
            assert!(started.elapsed() < Duration::from_secs(20), "no end");
            if let Some(p) = player.picture() {
                assert_eq!((p.width, p.height), (320, 180));
                pictures += 1;
            }
            queue.lock().unwrap().clear();
            if let Some(result) = player.poll() {
                break result;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(ended, Ok(()));
        assert!(pictures > 20, "{pictures} pictures");
        assert!((player.duration().unwrap() - 2.).abs() < 0.1);
        let mut late = Player::start(path.clone(), 1.5, None, 1.).unwrap();
        let first = loop {
            if let Some(p) = late.picture() {
                break p;
            }
            assert!(late.poll().is_none());
        };
        assert_eq!(first.at, 1.5);
        let file = path.path().to_path_buf();
        drop((player, late, path));
        assert!(!file.exists(), "the spool goes with its last player");
    }
}
