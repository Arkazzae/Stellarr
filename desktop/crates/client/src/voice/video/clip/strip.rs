//! The pictures of a film from one second on, as one FFmpeg gives them: each
//! at its own time and as large as it is in the file, unless that is more
//! than its place on the screen has use for.
use super::{
    super::{command_at, input::Input, picture::SIDE},
    Later, Picture, Process, ResultWire, Said,
    raw::{Next, Raw},
};
use crate::media::incoming::Halt;
use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::Stdio,
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

/// Pixels of a picture that are never scaled away, a little over 1920 × 1200:
/// scaling them down to a card costs more than passing them on, and opened
/// over the whole window the film goes on as it is.
pub(super) const AREA: u32 = 2048 * 1152;
/// The least between two pictures, of which a second shows sixty.
const APART: f64 = 1. / 60. - 0.002;

/// Which pictures FFmpeg is asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Ask {
    pub from: f64,
    /// The film's place on the screen in its own pixels, once it is known.
    pub room: (u32, u32),
    /// So many a second and no more, for a machine that is too slow for all.
    pub rate: Option<u32>,
    /// Only the one that is to be seen at this second.
    pub at: Option<f64>,
}
impl Ask {
    /// The film upright and in its proportions. One larger than [`AREA`] is
    /// scaled down to that, or as far as its place on the screen asks for.
    /// Upright pictures go without their last line; see [`Raw`].
    fn filter(self) -> String {
        // The shape of a stored pixel; a file's rounded one says nothing.
        let shape = "if(between(sar,0.99,1.01),1,clip(sar,0.25,4))";
        let wide = format!("iw*max(1,{shape})");
        let tall = format!("ih*max(1,1/{shape})");
        let (w, h) = self.room;
        let scale = format!(
            "min(1,min({SIDE}/max({wide},{tall}),\
             max(sqrt({AREA}/({wide}*{tall})),min({w}/({wide}),{h}/({tall})))))"
        );
        let rate = self.rate.map(|n| format!("fps={n},")).unwrap_or_default();
        format!(
            "{rate}scale=w='max(1,round({scale}*{wide}))':\
             h='max(1,round({scale}*{tall}))':flags=bilinear,setsar=1,\
             crop=w=iw:h='ih-gt(ih,iw)':x=0:y=0:exact=1"
        )
    }
}

/// One picture of the film, `at` seconds in.
pub struct Shot {
    pub at: f64,
    pub picture: Picture,
}

pub(super) struct Strip {
    // The process goes before the file it reads.
    _process: Process,
    shots: Receiver<Shot>,
    /// Ends the waits for a file still on its way.
    _halt: Option<Halt>,
    file: Input,
    pub said: Arc<Said>,
    pub ask: Ask,
    /// The next picture, held until its time.
    pub next: Option<Shot>,
    /// No more pictures come.
    pub done: bool,
    began: Instant,
    /// How long the first picture took.
    pub took: Option<Duration>,
    /// The size of the pictures, once there is one.
    pub size: Option<(u32, u32)>,
    /// The last picture it went past on its way to a later one.
    pub past: Option<Shot>,
    /// The seconds of the first and the last picture and how many there were.
    times: (f64, f64, u32),
}
impl Strip {
    /// Has `program` read the pictures of `file`, which are to be `stream`'s.
    pub fn start(program: &Path, file: Input, ask: Ask, stream: u64) -> ResultWire<Self> {
        let (file, halt) = file.player();
        let process = Process(Arc::default());
        let said = Arc::new(Said::default());
        let (tx, shots) = mpsc::sync_channel(3);
        let (reads, later, hears) = (file.clone(), process.0.clone(), said.clone());
        let program = program.to_owned();
        thread::Builder::new()
            .name("media-video".into())
            // Letting go of `tx` tells the end of the pictures, whatever it
            // came to.
            .spawn(move || {
                let _ = show(&program, reads, ask, stream, &later, hears, &tx);
            })
            .map_err(|_| super::super::ERROR)?;
        Ok(Self {
            _process: process,
            shots,
            _halt: halt,
            file,
            said,
            ask,
            next: None,
            done: false,
            began: Instant::now(),
            took: None,
            size: None,
            past: None,
            times: (0., 0., 0),
        })
    }
    /// Whether the next picture is here.
    pub fn fill(&mut self) -> bool {
        if self.next.is_none() && !self.done {
            match self.shots.try_recv() {
                Ok(shot) => {
                    self.took.get_or_insert(self.began.elapsed());
                    self.size = Some((shot.picture.width(), shot.picture.height()));
                    let (first, _, count) = self.times;
                    let first = if count == 0 { shot.at } else { first };
                    self.times = (first, shot.at, count + 1);
                    self.next = Some(shot);
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.done = true,
            }
        }
        self.next.is_some()
    }
    /// Goes on to the second `now`. True once it is there: what it has next
    /// is for later.
    pub fn reaches(&mut self, now: f64) -> bool {
        while self.fill() {
            match self.next.take_if(|shot| shot.at <= now) {
                Some(shot) => self.past = Some(shot),
                None => return true,
            }
        }
        self.done
    }
    /// All its pictures were taken.
    pub fn over(&self) -> bool {
        self.done && self.next.is_none()
    }
    /// When the last picture is over, once that is known.
    pub fn end(&self) -> Option<f64> {
        self.said.end.get().copied()
    }
    /// The second from which the film goes on in another size, if it does.
    pub fn other(&self) -> Option<f64> {
        self.said.other.get().copied()
    }
    /// How many pictures a second it gave.
    pub fn rate(&self) -> Option<f64> {
        let (first, last, count) = self.times;
        (count > 3 && last > first).then(|| f64::from(count - 1) / (last - first))
    }
    /// How long it has been at work.
    pub fn age(&self) -> Duration {
        self.began.elapsed()
    }
    /// Whether it waits for the network.
    pub fn waits(&self) -> bool {
        matches!(&self.file, Input::Coming(file) if file.waits())
    }
    pub fn broke(&self) -> Option<&'static str> {
        match &self.file {
            Input::Coming(file) => file.broke(),
            _ => None,
        }
    }
}

/// Hands over the pictures of `file` until nobody takes them.
fn show(
    program: &Path,
    file: Input,
    ask: Ask,
    stream: u64,
    process: &Later,
    said: Arc<Said>,
    to: &SyncSender<Shot>,
) -> ResultWire<()> {
    let opened = file.open(Some(ask.from))?;
    // The file on the disk goes with the player, not with this thread.
    drop(file);
    let mut cmd = command_at(program);
    cmd.stderr(Stdio::piped()).args([
        // Info for the lines on the film, which the error level leaves out.
        "-loglevel",
        "info",
        "-nostats",
        "-max_alloc",
        "67108864",
        "-max_pixels",
        "8847360",
        "-threads",
        "2",
        "-filter_threads",
        "2",
    ]);
    if ask.rate.is_some() {
        // Pictures no other one needs are not even unpacked.
        cmd.args(["-skip_frame", "noref"]);
    }
    opened.name(&mut cmd);
    cmd.args([
        "-map",
        "0:v:0",
        "-an",
        "-sn",
        "-dn",
        "-vf",
        &ask.filter(),
        "-pix_fmt",
        "yuv420p",
        "-c:v",
        "rawvideo",
        // Each at its own time, to the millisecond.
        "-enc_time_base",
        "1:1000",
        // One that changes its size on the way is not stretched to the first.
        "-noautoscale",
        "-f",
        "matroska",
        "-write_crc32",
        "0",
        "pipe:1",
    ]);
    let Some((stdin, stdout, stderr)) = process.start(cmd)? else {
        return Ok(());
    };
    opened.pour(stdin)?;
    let hears = said.clone();
    let log = thread::Builder::new()
        .name("media-video-log".into())
        .spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                hears.hear(&line);
            }
            hears.kept.get_or_init(Default::default);
        })
        .map_err(|_| super::super::ERROR)?;
    let mut last = None;
    if let Ok(Some(mut raw)) = Raw::open(BufReader::new(stdout)) {
        let (width, height) = raw.size;
        // FFmpeg said how the film is kept before it gave this.
        let colours = raw.tags.colours(said.kept.wait());
        let mut before = f64::NEG_INFINITY;
        loop {
            let (at, data) = match raw.next() {
                Ok(Next::Picture(at, data)) => (at, data),
                Ok(Next::Other(at)) => {
                    let _ = said.other.set(ask.from + at);
                    break;
                }
                Ok(Next::End) | Err(_) => break,
            };
            if at < before + APART {
                continue;
            }
            before = at;
            let at = ask.from + at;
            let Some(picture) = Picture::new(width, height, data, stream) else {
                break;
            };
            let shot = Shot {
                at,
                picture: picture.read_as(colours),
            };
            match ask.at {
                Some(wanted) if at > wanted => break,
                Some(_) => last = Some(shot),
                None if to.send(shot).is_err() => break,
                None => {}
            }
        }
        let _ = said.end.set(ask.from + raw.end);
        // Closing the pipe lets an FFmpeg still writing end.
    }
    if let Some(shot) = last {
        let _ = to.send(shot);
    }
    // FFmpeg's last words are read before the end is told, so a refusal is
    // known by then.
    let _ = log.join();
    Ok(())
}
