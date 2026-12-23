//! Pictures received from the others: one FFmpeg decoder per watched track,
//! writing raw I420 at the stream's own size. The size comes from the
//! frames' own headers, VP8 and VP9. A key frame at a new size, a layer
//! switch or a sender's new preset, starts a decoder for that size and the
//! old one goes. With no key frame to start from, the sender is asked for
//! one.
use super::{pace::Pace, *};
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicBool, Ordering},
};
use tokio::sync::Notify;

/// The most pixels a decoder takes, 4096 × 2160, as FFmpeg is told.
const PIXELS: u32 = 4096 * 2160;
/// How long a decoder may go without a picture while frames reach it.
const STALL: Duration = Duration::from_secs(5);
/// Key frame requests go at most this often.
const ASK: Duration = Duration::from_millis(500);
/// After a decoder would not start, the next try.
const RETRY: Duration = Duration::from_secs(10);
/// Frames waiting for a decoder before it counts as stalled.
const QUEUE: usize = 16;

/// What a frame's header says: whether a decoder can start on it, and the
/// size of the picture it makes, when the header gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Header {
    pub key: bool,
    pub size: Option<(u32, u32)>,
}

/// Reads frame sizes from VP8 and VP9 headers. A VP9 frame may take its
/// size from a reference, so the sizes in its eight slots are followed.
#[derive(Debug, Default)]
pub(super) struct Sizer {
    refs: [Option<(u32, u32)>; 8],
}

impl Sizer {
    /// None for a frame whose header cannot be read.
    pub fn read(&mut self, codec: Codec, data: &[u8]) -> Option<Header> {
        match codec {
            Codec::Vp8 => vp8(data),
            Codec::Vp9 => {
                let mut header: Option<Header> = None;
                for frame in superframe(data) {
                    let next = self.vp9(frame)?;
                    header = Some(Header {
                        key: header.map_or(next.key, |h| h.key),
                        size: next.size.or(header.and_then(|h| h.size)),
                    });
                }
                header
            }
            _ => None,
        }
    }

    fn vp9(&mut self, frame: &[u8]) -> Option<Header> {
        let mut b = Bits { data: frame, at: 0 };
        if b.read(2)? != 2 {
            return None;
        }
        let low = b.read(1)?;
        let profile = b.read(1)? << 1 | low;
        if profile == 3 {
            b.read(1)?;
        }
        if b.read(1)? == 1 {
            // Shows a frame decoded before, at that frame's size.
            let slot = b.read(3)? as usize;
            return Some(Header {
                key: false,
                size: self.refs[slot],
            });
        }
        let key = b.read(1)? == 0;
        let shown = b.read(1)? == 1;
        let resilient = b.read(1)? == 1;
        let (size, refresh) = if key {
            sync(&mut b)?;
            color(&mut b, profile)?;
            (size(&mut b)?, 0xff)
        } else {
            let intra = !shown && b.read(1)? == 1;
            if !resilient {
                b.read(2)?;
            }
            if intra {
                sync(&mut b)?;
                if profile > 0 {
                    color(&mut b, profile)?;
                }
                let refresh = b.read(8)?;
                (size(&mut b)?, refresh)
            } else {
                let refresh = b.read(8)?;
                let mut slots = [0; 3];
                for slot in &mut slots {
                    *slot = b.read(3)? as usize;
                    b.read(1)?;
                }
                let mut found = None;
                for slot in slots {
                    if b.read(1)? == 1 {
                        found = Some(self.refs[slot]?);
                        break;
                    }
                }
                (found.map_or_else(|| size(&mut b), Some)?, refresh)
            }
        };
        for (i, slot) in self.refs.iter_mut().enumerate() {
            if refresh >> i & 1 == 1 {
                *slot = Some(size);
            }
        }
        Some(Header {
            key,
            size: Some(size),
        })
    }
}

fn vp8(data: &[u8]) -> Option<Header> {
    if *data.first()? & 1 == 1 {
        return Some(Header {
            key: false,
            size: None,
        });
    }
    let h = data.get(3..10)?;
    if h[..3] != [0x9d, 0x01, 0x2a] {
        return None;
    }
    let side = |a: u8, b: u8| u32::from(u16::from_le_bytes([a, b]) & 0x3fff);
    let size = (side(h[3], h[4]), side(h[5], h[6]));
    (size.0 > 0 && size.1 > 0).then_some(Header {
        key: true,
        size: Some(size),
    })
}

/// The frames of a VP9 packet: a superframe lists them in an index at its end.
fn superframe(data: &[u8]) -> Vec<&[u8]> {
    let Some(&marker) = data.last() else {
        return vec![];
    };
    if marker & 0xe0 != 0xc0 {
        return vec![data];
    }
    let count = usize::from(marker & 7) + 1;
    let bytes = usize::from(marker >> 3 & 3) + 1;
    let index = 2 + bytes * count;
    let Some(end) = data.len().checked_sub(index) else {
        return vec![data];
    };
    if data[end] != marker {
        return vec![data];
    }
    let mut frames = Vec::with_capacity(count);
    let mut at = 0;
    for entry in data[end + 1..data.len() - 1].chunks_exact(bytes) {
        let size = entry.iter().rev().fold(0, |n, &b| n << 8 | usize::from(b));
        let Some(frame) = data.get(at..at + size).filter(|_| at + size <= end) else {
            return vec![];
        };
        if size > 0 {
            frames.push(frame);
        }
        at += size;
    }
    frames
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}
impl Bits<'_> {
    fn read(&mut self, n: u32) -> Option<u32> {
        let mut value = 0;
        for _ in 0..n {
            let byte = *self.data.get(self.at / 8)?;
            value = value << 1 | u32::from(byte >> (7 - self.at % 8) & 1);
            self.at += 1;
        }
        Some(value)
    }
}
fn sync(b: &mut Bits) -> Option<()> {
    (b.read(24)? == 0x49_83_42).then_some(())
}
fn color(b: &mut Bits, profile: u32) -> Option<()> {
    if profile >= 2 {
        b.read(1)?;
    }
    let odd = profile == 1 || profile == 3;
    if b.read(3)? != 7 {
        b.read(if odd { 4 } else { 1 })?;
    } else if odd {
        b.read(1)?;
    }
    Some(())
}
fn size(b: &mut Bits) -> Option<(u32, u32)> {
    Some((b.read(16)? + 1, b.read(16)? + 1))
}

/// One FFmpeg decoder for one codec at one size. Its newest picture waits
/// in a slot of one: a picture not taken in time gives way to the next.
pub(super) struct Decoder {
    /// Ended on a thread of its own when the decoder goes: waiting for
    /// FFmpeg to exit would hold up the call's tick.
    process: Option<Process>,
    pub codec: Codec,
    pub size: (u32, u32),
    input: SyncSender<Vec<u8>>,
    shared: Arc<Shared>,
    /// Since when frames went in with no picture out, if they did.
    waiting: Option<Instant>,
    /// Whether a picture came out yet.
    shown: bool,
}

/// What the decoders of one track share, one after the other.
#[derive(Clone)]
pub(super) struct Stream {
    id: u64,
    /// Told of each picture, and of a decoder's end.
    news: Arc<Notify>,
    pace: Arc<Mutex<Pace>>,
}

impl Stream {
    pub fn new(news: Arc<Notify>) -> Self {
        Self {
            id: Picture::stream_id(),
            news,
            pace: Arc::new(Mutex::new(Pace::new())),
        }
    }
}

struct Shared {
    stream: Stream,
    latest: Mutex<Option<Arc<Picture>>>,
    /// When the frames that went in were taken, by the sender's clock. A
    /// frame that gives no picture leaves the later ones with the time of
    /// the one before, which is as even.
    taken: Mutex<VecDeque<u64>>,
    ended: AtomicBool,
}

impl Shared {
    fn new(stream: Stream) -> Self {
        Self {
            stream,
            latest: Default::default(),
            taken: Default::default(),
            ended: Default::default(),
        }
    }
    fn give(&self, picture: Picture) {
        let came = Instant::now();
        let taken = self.taken.lock().unwrap().pop_front();
        let picture = match taken {
            Some(taken) => picture.at(self.stream.pace.lock().unwrap().due(taken, came)),
            None => picture,
        };
        *self.latest.lock().unwrap() = Some(Arc::new(picture));
        self.stream.news.notify_one();
    }
    fn end(&self) {
        self.ended.store(true, Ordering::Release);
        self.stream.news.notify_one();
    }
}

impl Decoder {
    /// Its pictures are `width` × `height`: a frame of another size is
    /// scaled to it, so the pipe never loses its place.
    pub fn start(codec: Codec, (width, height): (u32, u32), stream: Stream) -> ResultWire<Self> {
        let fourcc = match codec {
            Codec::Vp8 => b"VP80",
            Codec::Vp9 => b"VP90",
            _ => return Err(ERROR),
        };
        if width == 0 || height == 0 || width.saturating_mul(height) > PIXELS {
            return Err(ERROR);
        }
        let mut cmd = command()?;
        cmd.stdin(Stdio::piped()).args([
            "-max_alloc",
            "67108864",
            "-max_pixels",
            &PIXELS.to_string(),
            "-probesize",
            "32",
            "-analyzeduration",
            "1",
            // Slices, not frames: frame threads hold pictures back.
            "-threads",
            "4",
            "-thread_type",
            "slice",
            "-f",
            "ivf",
            "-i",
            "pipe:0",
            "-an",
            "-vf",
            &format!("scale={width}:{height}"),
            "-pix_fmt",
            "yuv420p",
            // No -fps_mode, which FFmpeg before 5.1 refuses: the frames'
            // times go up by one each, so none is repeated or dropped.
            // The raw writer's frame threads keep each picture until the
            // next frame comes, so a still screen would show the one
            // before.
            "-threads",
            "1",
            "-flush_packets",
            "1",
            "-f",
            "rawvideo",
            "pipe:1",
        ]);
        let process = Process(Default::default());
        let permit = process.0.clone();
        let (input, rx) = mpsc::sync_channel::<Vec<u8>>(QUEUE);
        let shared = Arc::new(Shared::new(stream));
        let out = shared.clone();
        // FFmpeg starts on this thread, not on the call's tick, which
        // starting a process could hold up for milliseconds. Frames wait
        // in the queue meanwhile.
        thread::Builder::new()
            .name("stellarr-video-in".into())
            .spawn(move || {
                let started = permit.launch(cmd, false).ok().and_then(|(reader, writer)| {
                    let writer = writer?;
                    let read = out.clone();
                    thread::Builder::new()
                        .name("stellarr-video-out".into())
                        .spawn(move || pictures(reader, &read, (width, height)))
                        .ok()?;
                    Some(writer)
                });
                let Some(writer) = started else {
                    out.end();
                    return;
                };
                drop(out);
                let _ = frames(writer, rx, fourcc, (width, height));
            })
            .map_err(|_| ERROR)?;
        Ok(Self {
            process: Some(process),
            codec,
            size: (width, height),
            input,
            shared,
            waiting: None,
            shown: false,
        })
    }

    /// Takes a frame of a picture taken at `taken` microseconds of the
    /// sender's clock. False when the decoder is gone or does not keep up.
    pub fn push(&mut self, data: &[u8], taken: u64) -> bool {
        let mut times = self.shared.taken.lock().unwrap();
        if times.len() == 2 * QUEUE {
            times.pop_front();
        }
        times.push_back(taken);
        drop(times);
        if self.input.try_send(data.to_vec()).is_err() {
            return false;
        }
        self.waiting.get_or_insert_with(Instant::now);
        true
    }

    /// The newest picture, once. An error once the decoder ended, or when
    /// frames went in for a while and nothing came out.
    pub fn picture(&mut self) -> ResultWire<Option<Arc<Picture>>> {
        if let Some(picture) = self.shared.latest.lock().unwrap().take() {
            self.waiting = None;
            self.shown = true;
            return Ok(Some(picture));
        }
        if self.shared.ended.load(Ordering::Acquire)
            || self.waiting.is_some_and(|since| since.elapsed() > STALL)
        {
            return Err(ERROR);
        }
        Ok(None)
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        if let Some(process) = self.process.take() {
            // Should the thread not start, the process ends here instead.
            let _ = thread::Builder::new()
                .name("stellarr-video-end".into())
                .spawn(move || drop(process));
        }
    }
}

/// Feeds a decoder its frames as IVF, numbered one by one, until the
/// decoder goes or FFmpeg stops reading.
fn frames(
    mut writer: std::process::ChildStdin,
    rx: Receiver<Vec<u8>>,
    fourcc: &[u8; 4],
    (width, height): (u32, u32),
) -> std::io::Result<()> {
    let mut header = [0; 32];
    header[..8].copy_from_slice(b"DKIF\0\0\x20\0");
    header[8..12].copy_from_slice(fourcc);
    header[12..14].copy_from_slice(&(width as u16).to_le_bytes());
    header[14..16].copy_from_slice(&(height as u16).to_le_bytes());
    header[16] = 30;
    header[20] = 1;
    writer.write_all(&header)?;
    for (i, p) in rx.into_iter().enumerate() {
        writer.write_all(&(p.len() as u32).to_le_bytes())?;
        writer.write_all(&(i as u64).to_le_bytes())?;
        writer.write_all(&p)?;
    }
    Ok(())
}

/// Reads a decoder's pictures into its slot of one, while the decoder is
/// there to take them.
fn pictures(mut reader: std::process::ChildStdout, out: &Arc<Shared>, (width, height): (u32, u32)) {
    let bytes = Picture::size(width, height);
    while Arc::strong_count(out) > 1 {
        // Zeroed by the allocator in one go. Filled byte by byte, as an
        // unoptimised build does, a 1080p picture took longer than a frame
        // at 30 fps, and each picture came out a frame late.
        // SAFETY: zero bytes are valid `u8`s.
        let mut data = unsafe { Arc::<[u8]>::new_zeroed_slice(bytes).assume_init() };
        let Some(buffer) = Arc::get_mut(&mut data) else {
            break;
        };
        if reader.read_exact(buffer).is_err() {
            break;
        }
        let Some(picture) = Picture::new(width, height, data, out.stream.id) else {
            break;
        };
        out.give(picture);
    }
    out.end();
}

/// One watched track's pictures: a decoder started on a key frame at the
/// size the frame gives, kept until a key frame at another size or of
/// another codec comes, and the key frames asked of the sender.
pub(in crate::voice) struct Viewer {
    stream: Stream,
    sizer: Sizer,
    decoder: Option<Decoder>,
    /// No decoder starts before then, after one would not.
    retry: Option<Instant>,
    /// When a key frame was last asked for.
    asked: Option<Instant>,
}

impl Viewer {
    /// `news` is told whenever [Self::picture] has something to say.
    pub fn new(news: Arc<Notify>) -> Self {
        Self {
            stream: Stream::new(news),
            sizer: Sizer::default(),
            decoder: None,
            retry: None,
            asked: None,
        }
    }

    /// Takes one received frame of a picture taken at `taken` microseconds
    /// of the sender's clock. True when the sender should be asked for
    /// a key frame: the track starts on another, its decoder failed, or
    /// the picture changed size between key frames.
    pub fn push(&mut self, codec: Codec, data: &[u8], taken: u64) -> bool {
        if data.is_empty() || data.len() > LIMIT {
            return false;
        }
        let header = self.sizer.read(codec, data);
        let size = header.and_then(|h| h.size);
        let key = header.is_some_and(|h| h.key) && size.is_some();
        let fits = |d: &Decoder| d.codec == codec && size.is_none_or(|s| s == d.size);
        if key && self.decoder.as_ref().is_some_and(|d| !fits(d)) {
            self.decoder = None;
        }
        if self.decoder.is_none() {
            if self.retry.is_some_and(|at| Instant::now() < at) {
                return false;
            }
            let Some(size) = size.filter(|_| key) else {
                return self.ask();
            };
            match Decoder::start(codec, size, self.stream.clone()) {
                Ok(decoder) => {
                    self.decoder = Some(decoder);
                    self.retry = None;
                }
                Err(_) => {
                    self.retry = Some(Instant::now() + RETRY);
                    return false;
                }
            }
        }
        let Some(decoder) = self.decoder.as_mut().filter(|d| d.codec == codec) else {
            return self.ask();
        };
        let resized = !fits(decoder);
        if !decoder.push(data, taken) {
            return self.fail() && self.ask();
        }
        resized && self.ask()
    }

    /// The newest picture, once. A decoder that failed goes.
    pub fn picture(&mut self) -> Option<Arc<Picture>> {
        match self.decoder.as_mut()?.picture() {
            Ok(picture) => picture,
            Err(_) => {
                self.fail();
                None
            }
        }
    }

    /// Drops a decoder that failed, and says whether it showed pictures.
    /// One that did starts again on the next key frame. One that never did
    /// would likely fail again, as an FFmpeg that refuses its options does,
    /// so the next waits its time without asking.
    fn fail(&mut self) -> bool {
        let shown = self.decoder.take().is_some_and(|d| d.shown);
        if !shown {
            self.retry = Some(Instant::now() + RETRY);
        }
        shown
    }

    fn ask(&mut self) -> bool {
        let now = Instant::now();
        if self.asked.is_some_and(|at| now.duration_since(at) < ASK) {
            return false;
        }
        self.asked = Some(now);
        true
    }
}

#[cfg(test)]
mod tests;
