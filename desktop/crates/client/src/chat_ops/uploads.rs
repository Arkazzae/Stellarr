//! Files queued in the composer. Each one uploads as soon as it is added, as
//! the web's attachment queue does, and the worker runs them side by side.
//! The request body counts the bytes it hands to the connection, so a chip
//! can show how far its file has gone. Dropping a job closes its request.
use super::*;
use crate::voice::memo::Clip;
use bytes::Bytes;
use extras::Held;
use http_body::{Frame, SizeHint};
use std::{
    collections::HashMap,
    future::Future,
    hash::Hash,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    task::{Context, Poll, ready},
};
use tokio::{
    sync::watch,
    task::{AbortHandle, JoinHandle, JoinSet},
};
use zeroize::Zeroizing;

pub(crate) mod extras;

/// How much of a file one frame carries.
const CHUNK: usize = 64 * 1024;

/// The name a browser gives a pasted picture.
pub const PICTURE: &str = "image.png";
/// The name a voice message has on the server.
const VOICE: &str = "voice.ogg";

/// What a chip uploads.
#[derive(Clone, PartialEq, Eq)]
pub enum Source {
    /// A file on this computer, read while it is sent.
    Path(PathBuf),
    /// Bytes with no file behind them.
    Bytes { name: String, data: Arc<[u8]> },
    /// A picture from the clipboard, `width` × `height` pixels of four
    /// bytes. It becomes a PNG named [`PICTURE`] when it is sent, away from
    /// the window's thread.
    Picture {
        width: u32,
        height: u32,
        rgba: Arc<[u8]>,
    },
    /// A draft's file as this device keeps it, opened when it is sent.
    Kept(crate::drafts::Sealed),
    /// A voice message, which the server marks as one.
    Voice(Clip),
}

/// A file waiting in a field, under an id its draft is kept by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub id: String,
    pub source: Source,
}
impl From<Source> for Waiting {
    fn from(source: Source) -> Self {
        Self {
            id: crate::new_message_id(),
            source,
        }
    }
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Path(path) => f.debug_tuple("Path").field(path).finish(),
            Self::Bytes { name, data } => write!(f, "Bytes({name:?}, {} B)", data.len()),
            Self::Picture { width, height, .. } => write!(f, "Picture({width}x{height})"),
            Self::Kept(file) => write!(f, "Kept({} B)", file.size()),
            Self::Voice(clip) => f.debug_tuple("Voice").field(clip).finish(),
        }
    }
}

impl Source {
    /// The name the chip shows and the server keeps.
    pub fn name(&self) -> String {
        match self {
            Self::Path(path) => path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            Self::Bytes { name, .. } => name.clone(),
            Self::Picture { .. } => PICTURE.into(),
            Self::Kept(file) => file.name().into(),
            Self::Voice(_) => VOICE.into(),
        }
    }
    /// The size known before sending: a file's as it is now. A picture has
    /// none until its PNG is made.
    pub fn size(&self) -> u64 {
        match self {
            Self::Path(path) => path.symlink_metadata().map_or(0, |m| m.len()),
            Self::Bytes { data, .. } => data.len() as u64,
            Self::Picture { .. } => 0,
            Self::Kept(file) => file.size(),
            Self::Voice(clip) => clip.size(),
        }
    }
    /// All its bytes, if they can be read and are no more than `limit`, with
    /// room for a seal after them. Blocks.
    pub(crate) fn read(&self, limit: u64) -> Option<Zeroizing<Vec<u8>>> {
        let data = match self {
            Self::Path(path) => {
                let (.., size, file) = open(path.clone()).ok().filter(|f| f.2 <= limit)?;
                let mut data = Zeroizing::new(Vec::with_capacity(size as usize + 16));
                file.take(size + 1).read_to_end(&mut data).ok()?;
                // A file that changed while it was read is not the one added.
                if data.len() as u64 != size {
                    return None;
                }
                data
            }
            Self::Bytes { data, .. } => Zeroizing::new(data.to_vec()),
            Self::Picture {
                width,
                height,
                rgba,
            } => Zeroizing::new(png(*width, *height, rgba)?),
            Self::Kept(file) => file.open()?,
            Self::Voice(clip) => Zeroizing::new(clip.upload().ok()?),
        };
        (data.len() as u64 <= limit).then_some(data)
    }
}

/// A picture from the clipboard as PNG, the type a browser gives a pasted
/// screenshot. `rgba` holds `width` × `height` pixels of four bytes.
pub fn png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    use image::ImageEncoder;
    if width == 0 || height == 0 || rgba.len() != width as usize * height as usize * 4 {
        return None;
    }
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(rgba, width, height, image::ExtendedColorType::Rgba8)
        .ok()?;
    Some(out)
}

/// Why a chip's upload stopped, in the kinds the web's `ApiError` has, so the
/// chip can say what the web says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No answer from the server.
    Network,
    Unauthorized,
    Forbidden,
    NotFound,
    Invalid,
    TooLarge,
    Unsupported,
    RateLimited,
    Server,
    /// An answer this client cannot read.
    Malformed,
    /// The file could not be read here, which the web never meets.
    Unreadable,
}

impl Refusal {
    /// The web's `statusToKind`.
    pub(crate) fn status(code: u16) -> Self {
        match code {
            400 | 422 => Self::Invalid,
            401 => Self::Unauthorized,
            403 => Self::Forbidden,
            404 => Self::NotFound,
            413 => Self::TooLarge,
            415 => Self::Unsupported,
            429 => Self::RateLimited,
            _ => Self::Server,
        }
    }
}

/// A file's bytes in frames of [`CHUNK`], counted into `sent` as the
/// connection takes them. The connection asks for the next frame only when
/// it has room, so the count follows what has gone out.
struct Counted {
    left: u64,
    sent: Arc<AtomicU64>,
    from: Reader,
    brake: Option<Brake>,
}

/// Holds a body back between two frames for as long as it is told to.
struct Brake {
    on: watch::Receiver<bool>,
    /// Ends when it is told no more.
    off: Option<JoinHandle<()>>,
}
impl Brake {
    fn poll_off(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        if self.off.is_none() && *self.on.borrow() {
            let mut on = self.on.clone();
            self.off = Some(tokio::spawn(async move {
                let _ = on.wait_for(|on| !on).await;
            }));
        }
        if let Some(off) = &mut self.off {
            let _ = ready!(Pin::new(off).poll(cx));
            self.off = None;
        }
        Poll::Ready(())
    }
}

enum Reader {
    Memory(Bytes),
    /// The file between reads, which run on the blocking pool.
    Idle(Option<std::fs::File>),
    Reading(JoinHandle<(std::fs::File, std::io::Result<Vec<u8>>)>),
}

fn read_some(file: &mut std::fs::File, want: usize) -> std::io::Result<Vec<u8>> {
    let mut buf = vec![0; want];
    loop {
        match file.read(&mut buf) {
            Ok(n) => {
                buf.truncate(n);
                return Ok(buf);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

impl http_body::Body for Counted {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, std::io::Error>>> {
        let this = self.get_mut();
        loop {
            if this.left == 0 {
                return Poll::Ready(None);
            }
            if let Some(brake) = &mut this.brake {
                ready!(brake.poll_off(cx));
            }
            let chunk = match &mut this.from {
                Reader::Memory(data) => data.split_to(data.len().min(CHUNK)),
                Reader::Idle(file) => {
                    let Some(mut file) = file.take() else {
                        return Poll::Ready(Some(Err(std::io::ErrorKind::BrokenPipe.into())));
                    };
                    let want = this.left.min(CHUNK as u64) as usize;
                    this.from = Reader::Reading(tokio::task::spawn_blocking(move || {
                        let read = read_some(&mut file, want);
                        (file, read)
                    }));
                    continue;
                }
                Reader::Reading(task) => match Pin::new(task).poll(cx) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(Err(_)) => {
                        return Poll::Ready(Some(Err(std::io::ErrorKind::BrokenPipe.into())));
                    }
                    Poll::Ready(Ok((file, read))) => {
                        this.from = Reader::Idle(Some(file));
                        match read {
                            Ok(bytes) => Bytes::from(bytes),
                            Err(e) => return Poll::Ready(Some(Err(e))),
                        }
                    }
                },
            };
            // A file that shrank while it was sent ends the request.
            if chunk.is_empty() {
                return Poll::Ready(Some(Err(std::io::ErrorKind::UnexpectedEof.into())));
            }
            this.left -= chunk.len() as u64;
            this.sent.fetch_add(chunk.len() as u64, Ordering::Relaxed);
            return Poll::Ready(Some(Ok(Frame::data(chunk))));
        }
    }
    fn is_end_stream(&self) -> bool {
        self.left == 0
    }
    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.left)
    }
}

/// Bytes in memory as a request's body, counted into `sent`.
pub(crate) fn counted(data: Bytes, sent: Arc<AtomicU64>) -> reqwest::Body {
    reqwest::Body::wrap(Counted {
        left: data.len() as u64,
        sent,
        from: Reader::Memory(data),
        brake: None,
    })
}

/// Opens a file for sending: its name, type, size and handle. Only a regular
/// file is sent, never a link or a device.
fn open(path: PathBuf) -> std::io::Result<(String, String, u64, std::fs::File)> {
    let invalid = || std::io::Error::from(std::io::ErrorKind::InvalidInput);
    if !path.symlink_metadata()?.is_file() {
        return Err(invalid());
    }
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(invalid)?
        .to_owned();
    let file = std::fs::File::open(&path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(invalid());
    }
    Ok((name, mime_of(&path), meta.len(), file))
}

pub(crate) fn mime_of(path: &Path) -> String {
    mime_guess::from_path(path)
        .first_or_octet_stream()
        .essence_str()
        .to_owned()
}

/// Sends one file to the upload route and checks the answer. The server
/// decides what is too large or of the wrong type, as it does for the web.
/// `sent` counts the bytes the connection took, and `total` says the
/// file's size once it is known: a picture's only after its PNG is made.
pub(crate) async fn send_file(
    api: &Api,
    source: Source,
    sent: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
) -> Result<Attachment, Refusal> {
    send_held(api, source, sent, total, None).await
}
/// The same, with none of the file leaving while `hold` says so.
pub(crate) async fn send_held(
    api: &Api,
    source: Source,
    sent: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    hold: Option<watch::Receiver<bool>>,
) -> Result<Attachment, Refusal> {
    let spoken = match &source {
        Source::Voice(clip) => Some(clip.seconds()),
        _ => None,
    };
    let (name, mime, size, from, held) = match source {
        Source::Path(path) => {
            let held = Held::Disk(path.clone());
            let (name, mime, size, file) = tokio::task::spawn_blocking(move || open(path))
                .await
                .map_err(|_| Refusal::Unreadable)?
                .map_err(|_| Refusal::Unreadable)?;
            (name, mime, size, Reader::Idle(Some(file)), held)
        }
        Source::Bytes { name, data } => {
            let mime = mime_of(Path::new(&name));
            let data = Bytes::from_owner(data);
            let held = Held::Memory(data.clone());
            (name, mime, data.len() as u64, Reader::Memory(data), held)
        }
        Source::Picture {
            width,
            height,
            rgba,
        } => {
            let data = tokio::task::spawn_blocking(move || png(width, height, &rgba))
                .await
                .ok()
                .flatten()
                .ok_or(Refusal::Unreadable)?;
            let data = Bytes::from(data);
            let mime = mime_of(Path::new(PICTURE));
            let held = Held::Memory(data.clone());
            (
                PICTURE.into(),
                mime,
                data.len() as u64,
                Reader::Memory(data),
                held,
            )
        }
        Source::Kept(file) => {
            let name = file.name().to_owned();
            let mut data = tokio::task::spawn_blocking(move || file.open())
                .await
                .ok()
                .flatten()
                .ok_or(Refusal::Unreadable)?;
            let size = data.len() as u64;
            let mime = mime_of(Path::new(&name));
            let data = Bytes::from(std::mem::take(&mut *data));
            let held = Held::Memory(data.clone());
            (name, mime, size, Reader::Memory(data), held)
        }
        Source::Voice(clip) => {
            let data = clip.upload().map_err(|_| Refusal::Unreadable)?;
            let size = data.len() as u64;
            let data = Bytes::from(data);
            // The clip says how long it is by itself.
            let held = Held::Memory(data.clone());
            let from = Reader::Memory(data);
            (VOICE.into(), "audio/ogg".into(), size, from, held)
        }
    };
    total.store(size, Ordering::Relaxed);
    let extras = extras::of(&mime, held).await;
    let body = Counted {
        left: size,
        sent,
        from,
        brake: hold.map(|on| Brake { on, off: None }),
    };
    let part = Part::stream_with_length(reqwest::Body::wrap(body), size)
        .file_name(name)
        .mime_str(&mime)
        .map_err(|_| Refusal::Unreadable)?;
    let mut form = extras.beside(Form::new().part("file", part));
    if let Some(seconds) = spoken {
        form = form
            .text("voiceMessage", "true")
            .text("durationSeconds", seconds.to_string());
    }
    let request = api
        .client
        .post(format!("{}/api/uploads/images", api.origin))
        .multipart(form)
        .timeout(TRANSFER_TIMEOUT);
    let response = api.session(request).send().await.map_err(|e| {
        if e.is_body() {
            Refusal::Unreadable
        } else {
            Refusal::Network
        }
    })?;
    let code = response.status().as_u16();
    if !(200..300).contains(&code) {
        return Err(Refusal::status(code));
    }
    let file: Attachment = crate::http::decode(response).await.map_err(|e| {
        if e == NETWORK {
            Refusal::Network
        } else {
            Refusal::Malformed
        }
    })?;
    if !valid_id(&file.id) || file.size != size || file.is_voice_message != spoken.is_some() {
        return Err(Refusal::Malformed);
    }
    Ok(file)
}

/// One chip's upload in flight.
struct Job {
    /// The channel or the conversation the chip was added in.
    place: String,
    /// Tells a retried chip's new upload from the one it replaced.
    epoch: u64,
    abort: AbortHandle,
    sent: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    told: u64,
}

/// A finished upload: the place the chip was added in, the chip, the bytes
/// counted and what came of it.
pub(crate) type Done<K, T> = (String, K, u64, Result<T, Refusal>);

/// The chips' uploads, each its own task, so one slow file holds up no other
/// and a removed chip closes its request at once. Dropping the set ends
/// every upload, as signing out or leaving the server does.
pub(crate) struct Jobs<K, T> {
    set: JoinSet<(K, u64, Result<T, Refusal>)>,
    running: HashMap<K, Job>,
    epoch: u64,
}
impl<K: 'static, T: 'static> Default for Jobs<K, T> {
    fn default() -> Self {
        Self {
            set: JoinSet::new(),
            running: HashMap::new(),
            epoch: 0,
        }
    }
}

impl Jobs<u64, Attachment> {
    pub(crate) fn start(&mut self, api: Arc<Api>, channel: String, chip: u64, source: Source) {
        let size = source.size();
        self.run(channel, chip, size, |sent, total| async move {
            send_file(&api, source, sent, total).await
        });
    }
}

impl<K: Clone + Eq + Hash + Send + 'static, T: Send + 'static> Jobs<K, T> {
    /// Runs the chip's upload, in place of the one it may have already.
    /// `job` gets the counters of the bytes sent and of the size, which is
    /// `size` until it knows better.
    pub(crate) fn run<F>(
        &mut self,
        place: String,
        chip: K,
        size: u64,
        job: impl FnOnce(Arc<AtomicU64>, Arc<AtomicU64>) -> F,
    ) where
        F: Future<Output = Result<T, Refusal>> + Send + 'static,
    {
        self.cancel(&chip);
        self.epoch += 1;
        let epoch = self.epoch;
        let sent = Arc::new(AtomicU64::new(0));
        let total = Arc::new(AtomicU64::new(size));
        let (job, name) = (job(sent.clone(), total.clone()), chip.clone());
        let abort = self.set.spawn(async move { (name, epoch, job.await) });
        self.running.insert(
            chip,
            Job {
                place,
                epoch,
                abort,
                sent,
                total,
                told: 0,
            },
        );
    }
    pub(crate) fn running(&self, chip: &K) -> bool {
        self.running.contains_key(chip)
    }
    /// Closes the chip's request; its answer, if one still comes, is dropped.
    pub(crate) fn cancel(&mut self, chip: &K) {
        if let Some(job) = self.running.remove(chip) {
            job.abort.abort();
        }
    }
    pub(crate) fn busy(&self) -> bool {
        !self.running.is_empty()
    }
    /// The next upload to finish that is still wanted.
    pub(crate) async fn finished(&mut self) -> Option<Done<K, T>> {
        while let Some(done) = self.set.join_next().await {
            let Ok((chip, epoch, result)) = done else {
                continue;
            };
            if self
                .running
                .get(&chip)
                .is_some_and(|job| job.epoch == epoch)
            {
                let job = self.running.remove(&chip)?;
                return Some((job.place, chip, job.sent.load(Ordering::Relaxed), result));
            }
        }
        None
    }
    /// The chips whose count moved since the last look: place, chip, bytes
    /// sent and the file's size.
    pub(crate) fn progress(&mut self) -> Vec<(String, K, u64, u64)> {
        self.running
            .iter_mut()
            .filter_map(|(chip, job)| {
                let sent = job.sent.load(Ordering::Relaxed);
                (sent != job.told).then(|| {
                    job.told = sent;
                    let total = job.total.load(Ordering::Relaxed);
                    (job.place.clone(), chip.clone(), sent, total.max(sent))
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
