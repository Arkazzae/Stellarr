//! A video file from a message, read by FFmpeg as the call's pictures are:
//! one process for the pictures and one for the sound, both from the same
//! point of the file. The pictures keep their own clock, started when the
//! first one arrives, and the sound goes out on the clips' route.
//!
//! The FFmpeg shipped with the app reads the codecs the web plays. A file
//! it has no decoder for, such as HEVC, is tried with the system's FFmpeg
//! when there is one, and is otherwise offered as a file to download.
pub(crate) mod still;
pub(crate) mod webp;

use super::{command, command_at, input::Input, programs};
use crate::{
    media::incoming::Halt,
    voice::audio::{
        player::{Feed, Route, UNREADABLE},
        sound::{Each, Pair},
    },
};
use std::{
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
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
/// What a video reports when no FFmpeg here decodes it: none knows its
/// codec or its container. It stays a file to download.
pub const UNSUPPORTED: &str = "Ten format wideo nie jest obsługiwany.";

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
    /// A new empty file in the temporary directory, open for writing and
    /// reading back.
    pub fn create() -> std::io::Result<(Self, std::fs::File)> {
        let path = std::env::temp_dir().join(format!("stellarr-clip-{}", crate::new_message_id()));
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true).create_new(true);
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

/// A child process, killed and reaped when its owner goes. A thread may
/// start it later, once it knows how, and does not once the owner went.
struct Process(Arc<Later>);
#[derive(Default)]
struct Later(Mutex<(bool, Option<Child>)>);
type Pipes = (Option<ChildStdin>, ChildStdout, ChildStderr);
impl Process {
    fn of(child: Child) -> Self {
        Self(Arc::new(Later(Mutex::new((false, Some(child))))))
    }
}
impl Later {
    /// None when the owner is gone.
    fn start(&self, mut cmd: Command) -> ResultWire<Option<Pipes>> {
        let mut state = self.0.lock().unwrap();
        let (gone, child) = &mut *state;
        if *gone {
            return Ok(None);
        }
        let child = child.insert(cmd.spawn().map_err(|_| super::ERROR)?);
        Ok(Some((
            child.stdin.take(),
            child.stdout.take().ok_or(super::ERROR)?,
            child.stderr.take().ok_or(super::ERROR)?,
        )))
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        let child = {
            let mut state = self.0.0.lock().unwrap();
            state.0 = true;
            state.1.take()
        };
        if let Some(mut child) = child {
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

/// What FFmpeg said of a file.
#[derive(Default)]
struct Said {
    length: Mutex<Option<f64>>,
    /// It has no decoder for the file, or does not know its container.
    refused: AtomicBool,
    /// The first of the two, which no more of the file would change.
    undecoded: AtomicBool,
}
impl Said {
    fn hear(&self, line: &str) {
        if let Some(seconds) = length(line) {
            self.length.lock().unwrap().get_or_insert(seconds);
        }
        if refusal(line) {
            self.refused.store(true, Ordering::Release);
        }
        if undecoded(line) {
            self.undecoded.store(true, Ordering::Release);
        }
    }
}

/// How far the pictures and the sound of a file still on its way may come
/// apart before one waits for the other.
const APART: f64 = 0.2;

pub struct Player {
    // The process goes before the file it reads.
    _process: Process,
    pictures: Receiver<Picture>,
    sound: Option<Feed>,
    sound_done: bool,
    /// Ends the waits for a file still on its way.
    _halt: Option<Halt>,
    /// Kept until the processes are gone.
    file: Input,
    /// FFmpeg got the file before all of it was here. What it cannot play so
    /// is played once it is whole.
    early: bool,
    clock: Clock,
    paused: bool,
    /// The pictures wait for the network, and the sound with them.
    stalled: bool,
    /// The next picture, read early and held until its time.
    next: Option<Picture>,
    /// When the picture on screen was due, once there is one.
    shown: Option<f64>,
    pictures_done: bool,
    started: Instant,
    said: Arc<Said>,
    /// The FFmpeg reading the file, then those left to try after it.
    programs: Vec<PathBuf>,
    from: f64,
    route: Option<Route>,
    /// The sound's level as `f32` bits, for the next FFmpeg.
    level: AtomicU32,
}

impl Player {
    /// Starts reading `file` at `from` seconds. Its sound goes out on
    /// `route` at `level`; without a route the video plays silently.
    pub fn start(file: Input, from: f64, route: Option<Route>, level: f32) -> ResultWire<Self> {
        Self::launch(file, from.max(0.), route, level, programs())
    }
    /// Starts the first of `programs` on the file; the rest wait in case it
    /// has no decoder for it.
    fn launch(
        file: Input,
        from: f64,
        route: Option<Route>,
        level: f32,
        programs: Vec<PathBuf>,
    ) -> ResultWire<Self> {
        let program = programs.first().ok_or(super::ERROR)?.clone();
        let early = matches!(&file, Input::Coming(file) if !file.whole());
        let (file, halt) = file.player();
        let process = Process(Arc::default());
        let said = Arc::new(Said::default());
        let (tx, pictures) = mpsc::sync_channel(3);
        let (reads, later, hears) = (file.clone(), process.0.clone(), said.clone());
        thread::Builder::new()
            .name("media-video".into())
            // Letting go of `tx` tells the end of the pictures, whatever it
            // came to.
            .spawn(move || {
                let _ = show(&program, reads, from, &later, hears, &tx);
            })
            .map_err(|_| super::ERROR)?;
        let sound = match route.clone() {
            Some(route) => {
                let (programs, file) = (programs.clone(), file.clone());
                let feed = Feed::start(route, from, level, move |feed| {
                    sound(&programs, &file, from, feed).map(drop)
                })?;
                // It is heard from the first picture on.
                feed.pause(true);
                Some(feed)
            }
            None => None,
        };
        Ok(Self {
            _process: process,
            pictures,
            sound_done: sound.is_none(),
            sound,
            _halt: halt,
            file,
            early,
            clock: Clock::new(from),
            paused: false,
            stalled: false,
            next: None,
            shown: None,
            pictures_done: false,
            started: Instant::now(),
            said,
            programs,
            from,
            route,
            level: AtomicU32::new(level.to_bits()),
        })
    }
    pub fn position(&self) -> f64 {
        self.clock.now()
    }
    pub fn pause(&mut self, paused: bool) {
        self.paused = paused;
        self.run();
    }
    /// Lets the clock and the sound go on, from the first picture and while
    /// nothing holds them.
    fn run(&mut self) {
        let runs = self.shown.is_some() && !self.paused && !self.stalled;
        self.clock.run(runs);
        if let Some(sound) = &self.sound {
            sound.pause(!runs)
        }
    }
    pub fn level(&self, level: f32) {
        self.level.store(level.to_bits(), Ordering::Relaxed);
        if let Some(sound) = &self.sound {
            sound.level(level)
        }
    }
    /// Whether it has a sound that goes on.
    pub fn sounds(&self) -> bool {
        self.sound.as_ref().is_some_and(Feed::sounds)
    }
    /// The length FFmpeg read from the file, once it has.
    pub fn duration(&self) -> Option<f64> {
        *self.said.length.lock().unwrap()
    }
    /// Whether it failed for want of the file rather than for what is in it.
    pub(crate) fn lost(&self) -> bool {
        matches!(&self.file, Input::Coming(file) if file.broke().is_some())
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
            let first = self.shown.is_none();
            let Some(p) = self.next.take_if(|p| first || p.at <= self.clock.now()) else {
                break;
            };
            self.shown = Some(p.at);
            if first {
                self.clock = Clock::new(p.at);
                self.run();
            }
            due = Some(p);
        }
        self.keep_together(due.is_some());
        due
    }
    /// Holds the pictures and the sound of a file still on its way to each
    /// other, since each waits for the network by itself. `came` says that
    /// there was a new picture.
    fn keep_together(&mut self, came: bool) {
        let (Input::Coming(file), Some(shown)) = (&self.file, self.shown) else {
            return;
        };
        if self.paused {
            return;
        }
        let dry = !came && self.next.is_none() && !self.pictures_done;
        if self.stalled || dry && file.waits() && self.clock.now() > shown + APART {
            // The clock stands at the picture that is to come.
            self.stalled = dry;
            self.clock = Clock::new(shown + 1. / RATE);
            self.run();
        } else if let Some(sound) = &self.sound
            && !self.sound_done
            && sound.sounds()
            && self.clock.now() > sound.position() + APART
        {
            self.clock = Clock::new(sound.position());
            self.run();
        }
    }
    /// Ended, or failed: a file that gives no picture, a sound route that
    /// fails, or a first picture that never comes. A file this FFmpeg has
    /// no decoder for goes to the next one, from the same point.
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
        // FFmpeg takes the last byte that came for the end of the file.
        let out = self.pictures_done && self.next.is_none();
        if let Input::Coming(file) = &self.file
            && let Some(why) = file.broke()
            && (out || self.sound.is_some() && self.sound_done)
        {
            return Some(Err(why));
        }
        if self.shown.is_some() {
            return (out && self.sound_done).then_some(Ok(()));
        }
        if let Input::Coming(file) = &self.file
            && file.waits()
        {
            self.started = Instant::now();
        }
        let late = self.started.elapsed() > FIRST;
        if !self.pictures_done && !late {
            return None;
        }
        let refused = self.pictures_done && self.said.refused.load(Ordering::Acquire);
        let rest = self.programs.get(1..).unwrap_or_default().to_vec();
        if refused && !rest.is_empty() {
            return self.again(rest, UNSUPPORTED);
        }
        if let Input::Coming(file) = &self.file
            && self.early
            && !self.said.undecoded.load(Ordering::Acquire)
        {
            return if file.whole() {
                self.again(programs(), UNREADABLE)
            } else {
                file.fault().map(Err)
            };
        }
        Some(Err(if refused { UNSUPPORTED } else { UNREADABLE }))
    }
    /// Starts anew from the same point.
    fn again(&mut self, programs: Vec<PathBuf>, otherwise: &'static str) -> Option<ResultWire<()>> {
        let level = f32::from_bits(self.level.load(Ordering::Relaxed));
        let (file, route) = (self.file.clone(), self.route.clone());
        let Ok(mut next) = Self::launch(file, self.from, route, level, programs) else {
            return Some(Err(otherwise));
        };
        next.pause(self.paused);
        *self = next;
        None
    }
}

/// Has `program` read the pictures of `file` from `from` seconds on, and
/// hands them over until nobody takes them.
fn show(
    program: &Path,
    file: Input,
    from: f64,
    process: &Later,
    said: Arc<Said>,
    to: &SyncSender<Picture>,
) -> ResultWire<()> {
    let opened = file.open(Some(from))?;
    // The file on the disk goes with the player, not with this thread.
    drop(file);
    let mut cmd = command_at(program);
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
    ]);
    opened.name(&mut cmd);
    cmd.args([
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
    let Some((stdin, stdout, stderr)) = process.start(cmd)? else {
        return Ok(());
    };
    opened.pour(stdin)?;
    let log = thread::Builder::new()
        .name("media-video-log".into())
        .spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                said.hear(&line);
            }
        })
        .map_err(|_| super::ERROR)?;
    let mut reader = BufReader::new(stdout);
    let mut n = 0usize;
    while let Ok(Some((width, height, rgba))) = read_pam(&mut reader) {
        let at = from + n as f64 / RATE;
        n += 1;
        let picture = Picture {
            at,
            width,
            height,
            rgba,
        };
        if to.send(picture).is_err() {
            break;
        }
    }
    // FFmpeg's last words are read before the end is told, so a refusal is
    // known by then. Closing the pipe first lets an FFmpeg still writing end.
    drop(reader);
    let _ = log.join();
    Ok(())
}

/// The pictures of the video at `path`, [`RATE`] a second and at most `side`
/// px along either edge, over and over until `each` returns false. They come
/// from the first FFmpeg here that reads the file.
pub(crate) fn turns(path: &Path, side: u32, mut each: impl FnMut(u32, u32, Vec<u8>) -> bool) {
    for program in programs() {
        let mut cmd = command_at(&program);
        cmd.args([
            "-max_alloc",
            "67108864",
            "-max_pixels",
            "8847360",
            "-threads",
            "1",
            // A playlist under a video's name opens nothing else.
            "-protocol_whitelist",
            "file,pipe",
            "-stream_loop",
            "-1",
            "-i",
        ]);
        cmd.arg(path).args([
            "-map",
            "0:v:0",
            "-vf",
            &format!(
                "fps={RATE},scale=w='min({side},iw)':h='min({side},ih)':force_original_aspect_ratio=decrease"
            ),
            "-pix_fmt",
            "rgba",
            "-c:v",
            "pam",
            "-f",
            "image2pipe",
            "pipe:1",
        ]);
        let Ok(mut child) = cmd.spawn() else {
            continue;
        };
        let out = child.stdout.take();
        let _process = Process::of(child);
        let Some(mut out) = out.map(BufReader::new) else {
            continue;
        };
        let mut any = false;
        while let Ok(Some((w, h, rgba))) = read_pam(&mut out) {
            if !each(w, h, rgba) {
                return;
            }
            any = true;
        }
        if any {
            return;
        }
    }
}

/// What FFmpeg says of a file about to be uploaded, and of a video its
/// first picture, at most 960 by 540 px.
#[derive(Default)]
pub(crate) struct Description {
    pub seconds: Option<f64>,
    /// As it is meant to be seen, turned if the camera was.
    pub size: Option<(u32, u32)>,
    pub first: Option<(u32, u32, Vec<u8>)>,
}

/// Describes the sound or video at `path`, from the first FFmpeg that reads
/// it. Waits `patience` for each at most.
pub(crate) fn describe(path: &Path, video: bool, patience: Duration) -> Option<Description> {
    programs()
        .iter()
        .find_map(|program| describe_with(program, path, video, patience))
}
fn describe_with(
    program: &Path,
    path: &Path,
    video: bool,
    patience: Duration,
) -> Option<Description> {
    let mut cmd = command_at(program);
    cmd.stderr(Stdio::piped()).args([
        "-loglevel",
        "info",
        "-nostats",
        "-max_alloc",
        "268435456",
        "-threads",
        "2",
        // A playlist under a video's name opens nothing else.
        "-protocol_whitelist",
        "file,pipe",
        "-i",
    ]);
    cmd.arg(path);
    if video {
        cmd.args([
            "-map",
            "0:v:0",
            "-frames:v",
            "1",
            "-vf",
            "scale=w='min(960,iw)':h='min(540,ih)':force_original_aspect_ratio=decrease",
            "-pix_fmt",
            "rgba",
            "-c:v",
            "pam",
            "-f",
            "image2pipe",
            "pipe:1",
        ]);
    } else {
        cmd.args(["-map", "0:a:0", "-t", "0", "-f", "null", "-"]);
    }
    let mut child = cmd.spawn().ok()?;
    let mut stdout = BufReader::new(child.stdout.take()?);
    let stderr = BufReader::new(child.stderr.take()?);
    let process = Process::of(child);
    let (tx, done) = mpsc::channel();
    let log = thread::spawn(move || {
        let (mut seconds, mut size) = (None, None);
        for line in stderr.lines().map_while(Result::ok) {
            seconds = seconds.or_else(|| length(&line));
            size = size.or_else(|| picture_size(&line));
        }
        (seconds, size)
    });
    thread::spawn(move || {
        let first = read_pam(&mut stdout).ok().flatten();
        let _ = std::io::copy(&mut stdout, &mut std::io::sink());
        let (seconds, size) = log.join().unwrap_or_default();
        let _ = tx.send((seconds, size, first));
    });
    let answer = done.recv_timeout(patience);
    // Ends one that took too long, and the threads reading it with it.
    drop(process);
    let (seconds, size, first) = answer.ok()?;
    if video && first.is_none() || seconds.is_none() && first.is_none() {
        return None;
    }
    // The picture comes out upright; the size in the description is the
    // stored one, which lies on its side when the camera did.
    let size = size.map(|(w, h)| match &first {
        Some((fw, fh, _)) if (fw > fh) != (w > h) => (h, w),
        _ => (w, h),
    });
    Some(Description {
        seconds,
        size,
        first,
    })
}

/// `1920x1080` in FFmpeg's description of a video stream.
fn picture_size(line: &str) -> Option<(u32, u32)> {
    let (_, video) = line.split_once(": Video: ")?;
    video.split(", ").find_map(|part| {
        let (w, h) = part.split(' ').next()?.split_once('x')?;
        let side = |v: &str| v.parse().ok().filter(|v| *v > 0);
        Some((side(w)?, side(h)?))
    })
}

/// The sound of a file, or an error when it holds none that an FFmpeg here
/// decodes. One in memory stays there, as a sound out of an encrypted
/// message must. It always starts at the beginning: some of what
/// makes HE-AAC whole may come once, there, and FFmpeg misses it when it is
/// told to start anywhere, the beginning included.
pub(in crate::voice) fn read_sound(file: &Input, each: Each) -> ResultWire<()> {
    let programs = programs();
    if programs.is_empty() {
        return Err(UNREADABLE);
    }
    let heard = sound(&programs, file, 0., &mut |pairs| each(pairs, 48_000))?;
    if heard { Ok(()) } else { Err(UNREADABLE) }
}

/// Takes left and right at 48 kHz, a block at a time.
type Take<'a> = &'a mut dyn FnMut(&[Pair]) -> ResultWire<()>;

/// Any sound as left, right and centre. FFmpeg first mixes more channels
/// down to two at Chrome's levels, each at half power, which for the low
/// frequency one takes asking. Mono goes on the centre alone, since put on
/// both sides FFmpeg would lower it to half power as well.
const SIDES: &str = "aresample=48000:lfe_mix_level=1,\
    aformat=sample_fmts=flt:channel_layouts=mono|stereo,\
    aresample,aformat=channel_layouts=3.0";

/// The sound of the file from `from` seconds on, left and right at 48 kHz,
/// from the first of `programs` that has a decoder for it. True when there
/// was any: a file without sound, or with sound none of them decodes, gives
/// none, which is not an error.
fn sound(programs: &[PathBuf], file: &Input, from: f64, feed: Take) -> ResultWire<bool> {
    for program in programs {
        let opened = file.open((from > 0.).then_some(from))?;
        let mut cmd = command_at(program);
        cmd.stderr(Stdio::piped()).args(["-threads", "1"]);
        opened.name(&mut cmd);
        cmd.args([
            "-map", "0:a:0?", "-vn", "-sn", "-dn", "-af", SIDES, "-f", "f32le", "pipe:1",
        ]);
        let mut child = cmd.spawn().map_err(|_| super::ERROR)?;
        let mut out = child.stdout.take().ok_or(super::ERROR)?;
        let stderr = child.stderr.take().ok_or(super::ERROR)?;
        let stdin = child.stdin.take();
        let process = Process::of(child);
        opened.pour(stdin)?;
        let refused = Arc::new(AtomicBool::new(false));
        let said = refused.clone();
        let log = thread::Builder::new()
            .name("media-sound-log".into())
            .spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    if refusal(&line) {
                        said.store(true, Ordering::Release);
                    }
                }
            })
            .map_err(|_| super::ERROR)?;
        let heard = samples_of(&mut out, feed)?;
        drop((out, process));
        let _ = log.join();
        if heard || !refused.load(Ordering::Acquire) {
            return Ok(heard);
        }
    }
    Ok(false)
}

/// Feeds what `out` gives as 32-bit samples of left, right and centre until
/// it ends; true when there was any.
fn samples_of(out: &mut impl Read, feed: Take) -> ResultWire<bool> {
    const FRAME: usize = 3 * 4;
    let mut bytes = vec![0u8; FRAME * crate::voice::audio::N];
    let mut pairs = Vec::with_capacity(crate::voice::audio::N);
    let mut heard = false;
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
        pairs.clear();
        pairs.extend(bytes[..filled].as_chunks::<FRAME>().0.iter().map(|frame| {
            let [left, right, centre] = [0, 4, 8].map(|at| {
                let x =
                    f32::from_le_bytes([frame[at], frame[at + 1], frame[at + 2], frame[at + 3]]);
                if x.is_finite() { x } else { 0. }
            });
            [left + centre, right + centre]
        }));
        if !pairs.is_empty() {
            heard = true;
            feed(&pairs)?;
        }
        if filled < bytes.len() {
            return Ok(heard);
        }
    }
}

/// FFmpeg saying it has no decoder for a stream of the file, or does not
/// know the file's container, in the words of FFmpeg 6.1 and later and of
/// the releases before.
fn refusal(line: &str) -> bool {
    undecoded(line) || (line.contains("Error opening input") && line.contains("Invalid data found"))
}
/// The first of the two alone.
fn undecoded(line: &str) -> bool {
    line.contains("no decoder found for")
        || (line.contains("Decoder (codec") && line.contains("not found"))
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
    read_pam_of(reader, 2048)
}
/// The same for a picture of at most `side` px along either edge.
fn read_pam_of(
    reader: &mut impl BufRead,
    side: u32,
) -> std::io::Result<Option<(u32, u32, Vec<u8>)>> {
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
    if depth != 4 || width == 0 || height == 0 || width > side || height > side {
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

/// Writes a short test video to `dir`: moving colour with a tone, as VP8
/// and PCM in Matroska, which the FFmpeg shipped with the app can write.
pub fn synthetic(dir: &Path, seconds: u32) -> ResultWire<PathBuf> {
    let path = dir.join(format!("synthetic-{}.mkv", crate::new_message_id()));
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
        "-c:v",
        "libvpx",
        "-deadline",
        "realtime",
        "-cpu-used",
        "8",
        "-b:v",
        "400k",
        "-c:a",
        "pcm_s16le",
    ])
    .arg(&path);
    let status = cmd.status().map_err(|_| super::ERROR)?;
    status.success().then_some(path).ok_or(super::ERROR)
}

/// The tests of whole films, which need FFmpeg.
#[cfg(test)]
mod films;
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
    fn the_size_comes_from_the_stream_description() {
        assert_eq!(
            picture_size(
                "  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), \
                 yuv420p(tv, bt709), 1920x1080 [SAR 1:1 DAR 16:9], 1205 kb/s, 30 fps"
            ),
            Some((1920, 1080))
        );
        let sound = "  Stream #0:1: Audio: pcm_s16le, 44100 Hz, mono, s16, 705 kb/s";
        assert_eq!(picture_size(sound), None);
    }

    /// Needs FFmpeg, which the test machine lacks; CI has it.
    #[test]
    #[ignore = "optional system FFmpeg; synthetic file only"]
    fn a_video_about_to_be_sent_is_described_with_its_first_picture() {
        let dir = std::env::temp_dir();
        let file = Spool::adopt(synthetic(&dir, 2).unwrap());
        let patience = Duration::from_secs(20);
        let d = describe(file.path(), true, patience).unwrap();
        assert_eq!(d.size, Some((320, 180)));
        assert!((d.seconds.unwrap() - 2.).abs() < 0.2, "{:?}", d.seconds);
        let (w, h, rgba) = d.first.unwrap();
        assert_eq!((w, h, rgba.len()), (320, 180, 320 * 180 * 4));
        let sound = describe(file.path(), false, patience).unwrap();
        assert!(sound.seconds.is_some() && sound.first.is_none());
        let words = Spool::create().unwrap().0;
        std::fs::write(words.path(), "nothing to play").unwrap();
        assert!(describe(words.path(), true, patience).is_none());
    }

    /// Needs FFmpeg, which the test machine lacks; CI has it.
    #[test]
    #[ignore = "optional system FFmpeg; synthetic file only"]
    fn a_silent_video_goes_round_until_nobody_looks() {
        let file = Spool::adopt(synthetic(&std::env::temp_dir(), 1).unwrap());
        let (mut seen, mut first) = (0, vec![]);
        turns(file.path(), 160, |w, h, rgba| {
            assert_eq!((w, h, rgba.len()), (160, 90, 160 * 90 * 4));
            if seen == 0 {
                first = rgba;
            }
            seen += 1;
            seen < 45
        });
        assert!(seen == 45 && !first.is_empty(), "one round has 30");
        turns(file.path(), 160, |_, _, rgba| {
            assert!(rgba == first);
            false
        });
    }

    #[test]
    fn ffmpeg_refusing_a_codec_or_container_is_told_from_other_failures() {
        for line in [
            "[vist#0:0/hevc @ 0x55d1] Decoding requested, but no decoder found for: hevc",
            "Decoder (codec hevc) not found for input stream #0:0",
            "[in#0 @ 0x55d1] Error opening input: Invalid data found when processing input",
        ] {
            assert!(refusal(line), "{line}");
        }
        for line in [
            "[in#0 @ 0x55d1] Error opening input: No such file or directory",
            "[mov,mp4,m4a,3gp,3g2,mj2 @ 0x55d1] moov atom not found",
            "Stream map '0:v:0' matches no streams.",
            "  Duration: 00:00:02.00, start: 0.000000, bitrate: 1 kb/s",
        ] {
            assert!(!refusal(line), "{line}");
        }
    }

    /// A stand-in FFmpeg that says `words` on its error output and gives
    /// nothing.
    #[cfg(unix)]
    fn stand_in(words: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!("ffmpeg-{}", crate::new_message_id()));
        std::fs::write(&path, format!("#!/bin/sh\necho '{words}' >&2\nexit 1\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        // A child another test starts meanwhile holds the file open for
        // writing until it runs its own program; the first run waits it out.
        let started = Instant::now();
        while let Err(e) = std::process::Command::new(&path)
            .stderr(Stdio::null())
            .status()
        {
            assert!(e.raw_os_error() == Some(26), "{e}");
            assert!(started.elapsed() < Duration::from_secs(5), "{e}");
            thread::sleep(Duration::from_millis(5));
        }
        path
    }

    #[cfg(unix)]
    fn ending(player: &mut Player) -> ResultWire<()> {
        let started = Instant::now();
        loop {
            assert!(started.elapsed() < Duration::from_secs(20), "no end");
            let _ = player.picture();
            if let Some(result) = player.poll() {
                return result;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_file_no_ffmpeg_here_decodes_is_unsupported_not_unreadable() {
        let refusing =
            stand_in("[vist#0:0/hevc @ 0x1] Decoding requested, but no decoder found for: hevc");
        let broken = stand_in("[mov,mp4,m4a,3gp,3g2,mj2 @ 0x1] moov atom not found");
        let file = Input::File(Arc::new(Spool::create().unwrap().0));
        for (programs, result) in [
            (vec![refusing.clone()], UNSUPPORTED),
            (vec![refusing.clone(), refusing.clone()], UNSUPPORTED),
            (vec![broken.clone()], UNREADABLE),
            // The system's FFmpeg knows the codec, but the file is broken.
            (vec![refusing.clone(), broken.clone()], UNREADABLE),
        ] {
            let mut player = Player::launch(file.clone(), 0., None, 1., programs).unwrap();
            assert_eq!(ending(&mut player), Err(result));
            assert!(player.picture().is_none());
        }
        for program in [refusing, broken] {
            let _ = std::fs::remove_file(program);
        }
    }

    /// Needs FFmpeg, which the test machine lacks; CI has it.
    #[cfg(unix)]
    #[test]
    #[ignore = "optional system FFmpeg; synthetic file only"]
    fn a_file_the_shipped_ffmpeg_refuses_plays_on_the_next() {
        let refusing =
            stand_in("[vist#0:0/hevc @ 0x1] Decoding requested, but no decoder found for: hevc");
        let file = Spool::adopt(synthetic(&std::env::temp_dir(), 1).unwrap());
        let file = Input::File(Arc::new(file));
        let queue: Arc<Mutex<std::collections::VecDeque<Pair>>> = Arc::default();
        let route = Some(Route::Held(queue.clone()));
        let programs = vec![refusing.clone(), programs()[0].clone()];
        let mut player = Player::launch(file, 0., route, 1., programs).unwrap();
        let (mut pictures, mut heard) = (0, 0);
        let started = Instant::now();
        let ended = loop {
            assert!(started.elapsed() < Duration::from_secs(20), "no end");
            pictures += usize::from(player.picture().is_some());
            heard += queue.lock().unwrap().drain(..).count();
            if let Some(result) = player.poll() {
                break result;
            }
            thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(ended, Ok(()));
        assert!(pictures > 10, "{pictures} pictures");
        assert!(heard > 24_000, "{heard} samples");
        let _ = std::fs::remove_file(refusing);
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
        let input = || Input::File(path.clone());
        let queue: Arc<Mutex<std::collections::VecDeque<Pair>>> = Arc::default();
        let mut player = Player::start(input(), 0., Some(Route::Held(queue.clone())), 1.).unwrap();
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
        let mut late = Player::start(input(), 1.5, None, 1.).unwrap();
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
    /// Needs FFmpeg, which the test machine lacks; CI has it.
    #[test]
    #[ignore = "optional system FFmpeg; sound files of tones only"]
    fn ffmpeg_gives_sound_its_sides_and_levels_as_chrome_does() {
        use crate::voice::audio::sound::{
            self,
            tests::{SURROUND, adts, mixed_down, near, tone, tones, wave},
        };
        let through = |bytes: &[u8]| {
            let mut out = Vec::new();
            let read = read_sound(&Input::Memory(bytes.into()), &mut |pairs, hz| {
                assert_eq!(hz, 48_000);
                out.extend_from_slice(pairs);
                Ok(())
            });
            assert_eq!(read, Ok(()));
            out
        };
        let mono = through(&wave(48_000, None, &tones(48_000, 0.4, &[440.])));
        near("mono", tone(&mono, 0, 440.), 0.2);
        near("mono", tone(&mono, 1, 440.), 0.2);
        let stereo = through(&wave(44_100, None, &tones(44_100, 0.4, &[440., 1000.])));
        near("stereo", tone(&stereo, 0, 440.), 0.2);
        near("stereo", tone(&stereo, 0, 1000.), 0.);
        near("stereo", tone(&stereo, 1, 1000.), 0.2);
        let frames = tones(48_000, 0.4, &SURROUND);
        for mask in [0x3f, 0x60f] {
            mixed_down("WAV", &through(&wave(48_000, Some(mask), &frames)));
        }
        // What no decoder here reads whole: AAC with more than two channels
        // and version 2 of HE-AAC, which makes both sides out of one channel.
        let read = |bytes: &[u8], from: f64| {
            let mut out = Vec::new();
            sound::read(sound::Bytes::Here(bytes), from, |pairs| {
                out.extend_from_slice(pairs);
                Ok(())
            })
            .unwrap();
            out
        };
        for (from, frames) in [(0., 28_000..32_000), (0.2, 18_400..22_400)] {
            let he = read(include_bytes!("../audio/sound/stereo-he-aac.m4a"), from);
            assert!(frames.contains(&he.len()), "{}", he.len());
            assert!(tone(&he, 0, 440.) > 0.4 && tone(&he, 1, 440.) < 0.05);
            assert!(tone(&he, 1, 1000.) > 0.2 && tone(&he, 0, 1000.) < 0.05);
        }
        // Without a container nothing says that the encoder led in.
        let raw = adts(include_bytes!("../audio/sound/stereo-he-aac.m4a"), 7, 1);
        let he = read(&raw, 0.);
        assert!((28_000..40_000).contains(&he.len()), "{}", he.len());
        assert!(tone(&he, 0, 440.) > 0.4 && tone(&he, 1, 440.) < 0.05);
        assert!(tone(&he, 1, 1000.) > 0.2 && tone(&he, 0, 1000.) < 0.05);
        let raw = adts(include_bytes!("../audio/sound/surround-aac.m4a"), 3, 6);
        mixed_down("raw AAC", &read(&raw, 0.)[2_112..][..19_000]);
        let from = |seconds| read(include_bytes!("../audio/sound/surround-aac.m4a"), seconds);
        let whole = from(0.);
        assert!((18_700..22_600).contains(&whole.len()), "{}", whole.len());
        mixed_down("AAC", &whole);
        let rest = whole.len() - from(0.25).len();
        assert!((11_000..13_000).contains(&rest), "{rest} skipped");
    }
}
