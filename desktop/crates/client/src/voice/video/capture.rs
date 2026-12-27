//! A camera or a screen sent as the web sends it.
//!
//! One FFmpeg reads the device and writes raw I420 pictures at the preset's
//! size. The client keeps the newest for the local preview, so a preview
//! needs no decoder, and hands each picture to one encoder per layer. An
//! encoder that falls behind skips pictures instead of queueing them.
//!
//! Each encoder is FFmpeg with libvpx set up as libwebrtc sets it up. It is
//! fed through IVF with the client's own clock: every picture carries the
//! time it was captured, two ticks to the microsecond, so libvpx takes its
//! frame rate from the real gaps. Rate control is constant bitrate, so a
//! picture skipped by the pump does not lower the bitrate: the pictures
//! left get more bits each. A layer sent at a lower rate needs a lower
//! `max_bitrate` too. The odd tick marks a picture that FFmpeg is to encode
//! as a keyframe, so a keyframe asked for by a receiver comes from the
//! running encoder, as in libwebrtc, without restarting rate control.
//!
//! Nothing here blocks the call's tick: listing a camera's modes, starting
//! processes and stopping them happen on the capture's own thread, which
//! takes orders through a channel. Another camera opens on a thread beside
//! it, and the one in use goes on until that one shows something.
use super::profile::{self, Profile};
use super::*;
use std::sync::{Condvar, atomic::AtomicU64};
use tokio::sync::Notify;

/// The encoders' clock: ticks a second.
const CLOCK: u64 = 2_000_000;
/// FFmpeg's test for a picture to encode as a keyframe: an odd tick.
const FORCE: &str = "expr:gte(mod(t*2000000+0.25,2),1)";
/// The shortest time between two keyframes asked of one layer.
const KEY_GAP: Duration = Duration::from_millis(250);
/// How long a camera or screen may take for its first picture, and how
/// long it may go quiet afterwards.
const FIRST: Duration = Duration::from_secs(12);
const STALL: Duration = Duration::from_secs(8);
/// A portal's first picture waits for the person to choose a screen.
#[cfg(target_os = "linux")]
const CHOICE: Duration = Duration::from_secs(110);
/// The largest encoded picture taken from an encoder.
const PACKET: usize = 8 * 1024 * 1024;
/// A preview nobody asked for in this long is no longer kept.
const PREVIEW_IDLE: u64 = 1_000;

/// One of a source's encodings. Without simulcast only the main one is
/// sent; with it, the thumb goes beside it, as the web's `thumb` and
/// `main` encodings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layer {
    Main,
    Thumb,
}
impl Layer {
    /// The web's name for the encoding.
    pub fn rid(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Thumb => "thumb",
        }
    }
    pub fn from_rid(rid: &str) -> Option<Self> {
        match rid {
            "main" => Some(Self::Main),
            "thumb" => Some(Self::Thumb),
            _ => None,
        }
    }
    fn index(self) -> usize {
        self as usize
    }
}

/// An encoded picture of one layer.
#[derive(Clone, Debug, PartialEq)]
pub struct Encoded {
    pub layer: Layer,
    pub codec: Codec,
    pub data: Vec<u8>,
    pub keyframe: bool,
    /// When the picture was captured, in microseconds from the capture's
    /// start; rising for the whole capture, across encoder restarts.
    pub at_us: u64,
    /// Sent as one of several encodings, so it is named by its layer.
    pub simulcast: bool,
}

#[cfg(test)]
impl Encoded {
    /// A picture of the main layer, `ms` into the call.
    pub fn main(codec: Codec, data: Vec<u8>, ms: u64) -> Self {
        Self {
            layer: Layer::Main,
            codec,
            keyframe: keyframe(codec, &data),
            data,
            at_us: ms * 1_000,
            simulcast: false,
        }
    }
}

/// What the bandwidth allows a layer, below its preset.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Limit {
    /// Nothing is encoded; the layer resumes with a keyframe.
    pub paused: bool,
    /// The tallest picture; a change restarts the layer's encoder.
    pub max_height: Option<u32>,
    /// Pictures a second, skipped in the pump. The bitrate stays unless
    /// `max_bitrate` lowers it.
    pub max_fps: Option<u32>,
    /// Bits a second; a change restarts the layer's encoder.
    pub max_bitrate: Option<u32>,
}

/// What a capture sends: the preset, the thumb beside it when simulcast
/// is on, and the codec.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub main: Profile,
    pub thumb: Option<Profile>,
    pub codec: Codec,
}
impl Plan {
    pub fn new(source: Source, routes: &devices::Routes, encrypted: bool, simulcast: bool) -> Self {
        let index = match source {
            Source::Camera => routes.quality,
            Source::Screen => routes.screen_quality,
        };
        let main = profile::preset(source, index);
        // Never more than the main encoding, as the web's encodings.
        let thumb = simulcast.then(|| {
            let thumb = profile::thumb(source);
            Profile {
                fps: thumb.fps.min(main.fps),
                bitrate: thumb.bitrate.min(main.bitrate),
                ..thumb
            }
        });
        Self {
            main,
            thumb,
            codec: profile::codec(source, encrypted),
        }
    }
    fn layer(&self, layer: Layer) -> Option<Profile> {
        match layer {
            Layer::Main => Some(self.main),
            Layer::Thumb => self.thumb,
        }
    }
}

enum Order {
    Key(Option<Layer>),
    Limit(Layer, Limit),
    Plan(Plan),
    Camera(Input),
}

/// What the capture thread tells the capture.
#[derive(Default)]
struct Shared {
    failure: Mutex<Option<&'static str>>,
    /// Pictures read so far.
    pictures: AtomicU64,
    /// When the preview was last asked for, in ms from the start.
    asked: AtomicU64,
    /// The newest picture, as captured, for the local preview.
    preview: Mutex<Option<Arc<Picture>>>,
    /// The camera gave way to the system's, told once; and that one is only
    /// opening, which may take as long as the first did.
    gave_way: AtomicBool,
    opening: AtomicBool,
    /// The camera being read hangs and is to be left for the system's.
    leave: AtomicBool,
    /// What became of another camera asked for, told once.
    changed: Mutex<Option<ResultWire<()>>>,
    /// The generation of each layer's encoder; packets of an older one are
    /// dropped.
    live: [AtomicU64; 2],
    /// Pictures handed to each layer's encoder, which may still skip some
    /// when it falls behind.
    handed: [AtomicU64; 2],
    /// Told of each picture encoded.
    encoded: Notify,
}
impl Shared {
    fn fail(&self, error: &'static str) {
        self.failure.lock().unwrap().get_or_insert(error);
    }
    /// Another camera is on, or why it is not.
    fn change(&self, became: ResultWire<()>) {
        let named = |why: &'static str| {
            if why == ERROR {
                CAMERA_UNAVAILABLE
            } else {
                why
            }
        };
        *self.changed.lock().unwrap() = Some(became.map_err(named));
    }
}

struct Tagged {
    generation: u64,
    encoded: Encoded,
}

pub(in crate::voice) struct Capture {
    process: Process,
    screen: Option<Screen>,
    sound: Option<audio::Share>,
    plan: Plan,
    orders: mpsc::Sender<Order>,
    packets: Receiver<Tagged>,
    shared: Arc<Shared>,
    /// The call's clock, which every capture in it times pictures from.
    epoch: Instant,
    pictures: u64,
    deadline: Instant,
    /// Whether a camera that fails gives way to the system's, whether it
    /// was one the person chose, and whether it was told to since the last
    /// picture.
    gives_way: bool,
    chosen: bool,
    left: bool,
    /// The person's choice of a camera that it follows.
    choice: Option<String>,
}

impl Capture {
    /// Starts capturing at once; the device opens on the capture thread.
    /// A permit for a preview alone starts no encoder, so nothing it shows
    /// can be sent. Pictures are timed from `epoch`, the call's start, so
    /// a camera turned off and on goes on in time.
    pub fn start(
        source: Source,
        permit: Arc<Permit>,
        routes: &devices::Routes,
        plan: Plan,
        epoch: Instant,
    ) -> ResultWire<Self> {
        let input = Input::of(source, routes)?;
        let screen = (source == Source::Screen).then(|| routes.screen.clone());
        Self::with_input(source, permit, screen, input, plan, epoch, false)
    }
    /// The same for a call, whose camera gives way as the web's does
    /// (webrtcLocalVideo.ts): a chosen one that will not open, and any that
    /// goes away in use, is tried once more as the system's camera.
    pub fn in_call(
        source: Source,
        permit: Arc<Permit>,
        routes: &devices::Routes,
        plan: Plan,
        epoch: Instant,
    ) -> ResultWire<Self> {
        if source != Source::Camera {
            return Self::start(source, permit, routes, plan, epoch);
        }
        let input = Input::of(source, routes);
        // A choice that names no camera of this system gives way at once.
        let gave_way = input.is_err();
        let input = input.unwrap_or(Input::Camera(None));
        let mut capture = Self::with_input(source, permit, None, input, plan, epoch, true)?;
        capture.choice.clone_from(&routes.selected[2]);
        if gave_way {
            capture.shared.gave_way.store(true, Ordering::Release);
        }
        Ok(capture)
    }
    fn with_input(
        source: Source,
        permit: Arc<Permit>,
        screen: Option<Screen>,
        input: Input,
        plan: Plan,
        epoch: Instant,
        gives_way: bool,
    ) -> ResultWire<Self> {
        command()?;
        let (orders, inbox) = mpsc::channel();
        let (tx, packets) = mpsc::sync_channel(64);
        let shared = Arc::new(Shared::default());
        let first = match input {
            #[cfg(target_os = "linux")]
            Input::Portal { .. } => CHOICE,
            _ => FIRST,
        };
        let chosen = input.chosen();
        let job = Job {
            source,
            gives_way,
            permit: permit.clone(),
            plan: plan.clone(),
            inbox,
            tx,
            shared: shared.clone(),
            epoch,
            stream: Picture::stream_id(),
        };
        thread::Builder::new()
            .name("video-capture".into())
            .spawn(move || {
                let shared = job.shared.clone();
                if let Err(error) = job.run(input) {
                    let opened = shared.pictures.load(Ordering::Relaxed) > 0;
                    shared.fail(if gives_way && !opened && error == ERROR {
                        CAMERA_UNAVAILABLE
                    } else {
                        error
                    });
                }
            })
            .map_err(|_| ERROR)?;
        Ok(Self {
            process: Process(permit),
            screen,
            sound: None,
            plan,
            orders,
            packets,
            shared,
            epoch,
            pictures: 0,
            deadline: Instant::now() + first,
            gives_way,
            chosen,
            left: false,
            choice: None,
        })
    }
    /// Goes over to the camera chosen now. The one in use goes on until the
    /// other shows something, and stays when that one will not open, as on
    /// the web (webrtcLocalVideo.ts `replace`).
    pub fn choose(&mut self, routes: &devices::Routes) {
        if !self.gives_way || self.choice == routes.selected[2] {
            return;
        }
        self.choice.clone_from(&routes.selected[2]);
        match Input::of(Source::Camera, routes) {
            Ok(input) => {
                let _ = self.orders.send(Order::Camera(input));
            }
            Err(why) => self.shared.change(Err(why)),
        }
    }
    /// What became of another camera asked for since the last call: it is
    /// on, or why it is not.
    pub fn changed(&self) -> Option<ResultWire<()>> {
        self.shared.changed.lock().unwrap().take()
    }
    /// Sends from now on by `plan`. A preset that asks for more than the
    /// pictures are reopens the device; anything else only restarts the
    /// encoders.
    pub fn retune(&mut self, plan: Plan) {
        if plan != self.plan {
            // Listing a camera's modes and opening it again may take longer
            // than a stall.
            if plan.main != self.plan.main {
                self.deadline = self.deadline.max(Instant::now() + FIRST);
            }
            self.plan = plan.clone();
            let _ = self.orders.send(Order::Plan(plan));
        }
    }
    /// What the bandwidth allows `layer` from now on.
    pub fn limit(&mut self, layer: Layer, limit: Limit) {
        let _ = self.orders.send(Order::Limit(layer, limit));
    }
    /// Makes the next picture of `layer`, or of every layer, a keyframe.
    pub fn request_keyframe(&mut self, layer: Option<Layer>) {
        let _ = self.orders.send(Order::Key(layer));
    }
    /// Waits until there is an encoded picture to take.
    pub async fn encoded(&self) {
        self.shared.encoded.notified().await
    }
    /// The encoded pictures so far, never waiting.
    pub fn packets(&mut self) -> Vec<Encoded> {
        let mut out = Vec::new();
        while let Ok(tagged) = self.packets.try_recv() {
            let live = &self.shared.live[tagged.encoded.layer.index()];
            if tagged.generation >= live.load(Ordering::Acquire) {
                out.push(tagged.encoded);
            }
        }
        out
    }
    /// The newest picture captured since the last call, at the capture's
    /// own size. It shares the captured bytes, and is kept only while
    /// previews are asked for.
    pub fn preview(&mut self) -> Option<Arc<Picture>> {
        let now = self.epoch.elapsed().as_millis() as u64;
        self.shared.asked.store(now.max(1), Ordering::Relaxed);
        self.shared.preview.lock().unwrap().take()
    }
    /// Whether the capture was ended from outside: stopped, or ended by the
    /// system, as a closed portal session or a closed shared window are.
    pub fn ended(&self) -> bool {
        self.process.0.revoked() || self.screen.as_ref().is_some_and(|s| !s.valid())
    }
    /// Whether a picture came: the device is open.
    pub fn opened(&self) -> bool {
        self.shared.pictures.load(Ordering::Relaxed) > 0
    }
    /// Whether the camera gave way to the system's since the last call.
    pub fn gave_way(&self) -> bool {
        self.shared.gave_way.swap(false, Ordering::AcqRel)
    }
    /// Why the capture failed, once it has: the device or FFmpeg failed, or
    /// no picture came in time.
    pub fn failure(&mut self) -> Option<&'static str> {
        if let Some(error) = *self.shared.failure.lock().unwrap() {
            return Some(error);
        }
        let pictures = self.shared.pictures.load(Ordering::Relaxed);
        if pictures != self.pictures {
            self.pictures = pictures;
            self.deadline = Instant::now() + STALL;
            self.left = false;
        }
        if self.shared.opening.swap(false, Ordering::AcqRel) {
            self.deadline = Instant::now() + FIRST;
        }
        if Instant::now() <= self.deadline {
            return None;
        }
        // A camera that hangs is left as one that went away; the pictures'
        // reader finds it gone.
        let used = self.pictures > 0;
        if self.gives_way && !self.left && (used || self.chosen) {
            self.left = true;
            self.deadline = Instant::now() + FIRST;
            self.shared.leave.store(true, Ordering::Release);
            self.process.0.end_producer();
            return None;
        }
        Some(match (self.gives_way, used) {
            (true, true) => CAMERA_LOST,
            (true, false) => NO_PICTURE,
            _ => ERROR,
        })
    }
    /// The shared screen's sound, when the share includes it; `sealed` in
    /// an encrypted call, and made for a link that loses `loss` percent.
    pub fn sound(&mut self, sealed: bool, loss: i32) -> ResultWire<Option<Vec<u8>>> {
        let permit = &self.process.0;
        if !permit.system {
            return Ok(None);
        }
        if self.sound.is_none() {
            self.sound = Some(audio::Share::start(permit.clone())?);
        }
        self.sound
            .as_mut()
            .ok_or(ERROR)?
            .packet(permit, sealed, loss)
    }
}

/// Where the pictures come from.
#[derive(Clone)]
enum Input {
    /// A camera by a name it goes by; without one, the system's.
    Camera(Option<String>),
    /// The whole desktop or one window through gdigrab, or an X11 display.
    Screen(String),
    /// A screen or window chosen in the desktop portal.
    #[cfg(target_os = "linux")]
    Portal { window: bool },
    #[cfg(target_os = "linux")]
    XWindow(Screen),
    /// A screen or window the system hands over itself.
    #[cfg(target_os = "macos")]
    Shown(Screen),
    /// Pictures a test hands over as a system would.
    #[cfg(test)]
    Handed(Arc<feed::Feed>),
    /// FFmpeg's test pictures, at their own rate: each source gives way to
    /// the next.
    #[cfg(test)]
    Lavfi(Vec<String>),
}
impl Input {
    /// A camera other than the system's.
    fn chosen(&self) -> bool {
        match self {
            Self::Camera(name) => name.is_some(),
            #[cfg(test)]
            Self::Lavfi(sources) => sources.len() > 1,
            _ => false,
        }
    }
    /// The system's camera in place of this one.
    fn give_way(&mut self) {
        #[cfg(test)]
        if let Self::Lavfi(sources) = self
            && sources.len() > 1
        {
            sources.remove(0);
            return;
        }
        *self = Self::Camera(None);
    }
    fn of(source: Source, routes: &devices::Routes) -> ResultWire<Self> {
        if source == Source::Screen && routes.screen.portal() {
            #[cfg(target_os = "linux")]
            return Ok(Self::Portal {
                window: routes.screen == Screen::PortalWindow,
            });
            #[cfg(not(target_os = "linux"))]
            return Err(ERROR);
        }
        #[cfg(target_os = "macos")]
        if source == Source::Screen {
            return Ok(Self::Shown(routes.screen.clone()));
        }
        let selected = routes.selected[2]
            .clone()
            .or_else(|| env::var("STELLARR_CAMERA").ok());
        #[cfg(test)]
        if let Some(pictures) = selected.as_ref().and_then(|d| d.strip_prefix("lavfi:")) {
            return Ok(Self::Lavfi(vec![pictures.into()]));
        }
        match source {
            Source::Camera if cfg!(any(windows, target_os = "macos", target_os = "linux")) => {
                Ok(Self::Camera(selected))
            }
            Source::Screen if cfg!(windows) => Ok(Self::Screen(routes.screen.gdi_input()?)),
            Source::Screen if cfg!(target_os = "linux") => {
                #[cfg(target_os = "linux")]
                if !screen::wayland() && matches!(routes.screen, Screen::Window { .. }) {
                    return Ok(Self::XWindow(routes.screen.clone()));
                }
                if !routes.screen.desktop() || screen::wayland() {
                    return Err(ERROR);
                }
                Ok(Self::Screen(env::var("DISPLAY").map_err(|_| ERROR)?))
            }
            _ => Err(ERROR),
        }
    }
}

/// Raw I420 pictures from a producer.
struct Frames {
    origin: Origin,
    width: u32,
    height: u32,
    /// The preset the source was opened for.
    main: Profile,
    /// The camera they come from.
    device: Option<Device>,
}
/// A camera as it was opened.
#[derive(Clone)]
struct Device {
    name: String,
    /// What it lists, and the one of those it is in: none when that was left
    /// to its driver, or to the system.
    modes: Vec<profile::Mode>,
    mode: Option<profile::Mode>,
}
enum Origin {
    /// YUV4MPEG2 from FFmpeg, whose header gives the size, or, unframed,
    /// bare pictures of a size known before.
    Pipe {
        reader: std::io::BufReader<std::process::ChildStdout>,
        framed: bool,
    },
    /// A system that hands them over itself, each with its size.
    #[cfg(any(target_os = "macos", test))]
    System(feed::Fed),
}
impl Frames {
    fn y4m(stdout: std::process::ChildStdout, main: Profile) -> ResultWire<Self> {
        let mut reader = std::io::BufReader::with_capacity(1 << 16, stdout);
        let header = line(&mut reader).ok_or(ERROR)?;
        let (width, height) = y4m_size(&header).ok_or(ERROR)?;
        Ok(Self {
            origin: Origin::Pipe {
                reader,
                framed: true,
            },
            width,
            height,
            main,
            device: None,
        })
    }
    #[cfg(target_os = "linux")]
    fn raw(stdout: std::process::ChildStdout, width: u32, height: u32, main: Profile) -> Self {
        Self {
            origin: Origin::Pipe {
                reader: std::io::BufReader::with_capacity(1 << 16, stdout),
                framed: false,
            },
            width,
            height,
            main,
            device: None,
        }
    }
    #[cfg(any(target_os = "macos", test))]
    fn fed(fed: feed::Fed, main: Profile) -> Self {
        Self {
            origin: Origin::System(fed),
            width: 0,
            height: 0,
            main,
            device: None,
        }
    }
    /// Whether a camera's pictures do for the preset `p` as they are, so that
    /// it need not close: they are as large and as many, and the encoders
    /// make them smaller, or it would open in the same mode again.
    fn serve(&self, p: Profile) -> bool {
        let Some(device) = &self.device else {
            return false;
        };
        // The encoders go by the height alone.
        let size = (self.width, self.height);
        if scaled_width(size, height_for(p, Limit::default(), self.height)) > p.width {
            return false;
        }
        let opened = self.main;
        let covers = opened.width >= p.width && opened.height >= p.height && opened.fps >= p.fps;
        let same = |mode: &profile::Mode| {
            profile::choose(&device.modes, p) == Some(mode)
                && (mode.width, mode.height) == size
                && mode.rate(opened) >= mode.rate(p)
        };
        covers || device.mode.as_ref().is_some_and(same)
    }
    fn next(&mut self) -> Option<Arc<[u8]>> {
        let (reader, framed) = match &mut self.origin {
            Origin::Pipe { reader, framed } => (reader, *framed),
            #[cfg(any(target_os = "macos", test))]
            Origin::System(fed) => {
                let raw = fed.next()?;
                (self.width, self.height) = (raw.width, raw.height);
                return Some(raw.data);
            }
        };
        if framed && !line(reader)?.starts_with("FRAME") {
            return None;
        }
        let size = i420_size(self.width, self.height);
        let mut data = Vec::with_capacity(size);
        reader.take(size as u64).read_to_end(&mut data).ok()?;
        (data.len() == size).then(|| data.into())
    }
}

/// The bytes of an I420 picture: the luma plane, then two chroma planes of
/// half each side, rounded up.
pub(in crate::voice) fn i420_size(width: u32, height: u32) -> usize {
    let (w, h) = (width as usize, height as usize);
    w * h + 2 * w.div_ceil(2) * h.div_ceil(2)
}

/// One header line of a YUV4MPEG2 stream, without its end.
fn line(reader: &mut impl std::io::BufRead) -> Option<String> {
    use std::io::BufRead;
    let mut bytes = Vec::new();
    reader.take(256).read_until(b'\n', &mut bytes).ok()?;
    bytes.pop().filter(|b| *b == b'\n')?;
    String::from_utf8(bytes).ok()
}

/// The size in a YUV4MPEG2 header of 8-bit 4:2:0 pictures.
fn y4m_size(header: &str) -> Option<(u32, u32)> {
    let mut words = header.split(' ');
    if words.next()? != "YUV4MPEG2" {
        return None;
    }
    let (mut width, mut height, mut chroma) = (0, 0, "420jpeg");
    for word in words {
        match word.split_at_checked(1)? {
            ("W", v) => width = v.parse().ok()?,
            ("H", v) => height = v.parse().ok()?,
            ("C", v) => chroma = v,
            _ => {}
        }
    }
    let side = 1..=8192;
    // The 8-bit 4:2:0 tags; 420p10 and the like are deeper.
    let eight_bit = matches!(chroma, "420" | "420jpeg" | "420mpeg2" | "420paldv");
    (eight_bit && side.contains(&width) && side.contains(&height)).then_some((width, height))
}

/// The newest picture waiting for an encoder.
#[derive(Default)]
struct Slot {
    next: Mutex<Waiting>,
    ready: Condvar,
}
#[derive(Default)]
struct Waiting {
    /// A picture and its tick.
    picture: Option<(u64, Arc<[u8]>)>,
    closed: bool,
}
impl Slot {
    /// Puts a picture in place of one not yet taken. A keyframe mark on
    /// the one replaced moves to the new one.
    fn put(&self, tick: u64, data: Arc<[u8]>) {
        let mut next = self.next.lock().unwrap();
        let key = next.picture.as_ref().is_some_and(|(t, _)| t & 1 == 1);
        next.picture = Some((tick | u64::from(key), data));
        self.ready.notify_one();
    }
    fn take(&self) -> Option<(u64, Arc<[u8]>)> {
        let mut next = self.next.lock().unwrap();
        loop {
            if next.closed {
                return None;
            }
            if let Some(picture) = next.picture.take() {
                return Some(picture);
            }
            next = self.ready.wait(next).unwrap();
        }
    }
    fn close(&self) {
        self.next.lock().unwrap().closed = true;
        self.ready.notify_all();
    }
}

/// One layer's FFmpeg encoder.
struct Encoder {
    id: u64,
    slot: Arc<Slot>,
    /// The size of the pictures fed to it, and what it was set up with.
    input: (u32, u32),
    profile: Profile,
    height: u32,
    codec: Codec,
    simulcast: bool,
    /// Ask for a keyframe at the next picture.
    key: bool,
    last_key: Option<Instant>,
    due: Instant,
}

impl Drop for Encoder {
    fn drop(&mut self) {
        self.slot.close();
    }
}

/// A camera that opened beside the one in use, with its first picture;
/// nothing when it is the one in use.
type Opened = Option<(Frames, Arc<[u8]>)>;

/// Another camera on its way, while the one in use goes on.
struct Swap {
    input: Input,
    given_up: Arc<AtomicBool>,
    since: Instant,
    opened: Receiver<ResultWire<Opened>>,
}
impl Swap {
    /// What became of it, once that is known.
    fn poll(&self) -> Option<ResultWire<Opened>> {
        use mpsc::TryRecvError::{Disconnected, Empty};
        match self.opened.try_recv() {
            Ok(opened) => Some(opened),
            Err(Empty) if self.since.elapsed() < FIRST => None,
            Err(Empty) => Some(Err(NO_PICTURE)),
            Err(Disconnected) => Some(Err(ERROR)),
        }
    }
    /// The same, waiting for it.
    fn wait(&self) -> ResultWire<Opened> {
        let left = FIRST.saturating_sub(self.since.elapsed());
        self.opened.recv_timeout(left).unwrap_or(Err(NO_PICTURE))
    }
}

struct Job {
    source: Source,
    gives_way: bool,
    permit: Arc<Permit>,
    plan: Plan,
    inbox: Receiver<Order>,
    tx: SyncSender<Tagged>,
    shared: Arc<Shared>,
    epoch: Instant,
    /// The preview's pictures, one stream for the capture.
    stream: u64,
}

/// Opens what a capture reads: its source or, with the flag that says it
/// was given up, a camera beside the one in use.
struct Opener {
    permit: Arc<Permit>,
    shared: Arc<Shared>,
    beside: Option<Arc<AtomicBool>>,
}
impl Opener {
    /// Whether the device is not to be waited for any longer.
    fn left(&self) -> bool {
        let left = self.beside.as_deref().unwrap_or(&self.shared.leave);
        left.load(Ordering::Acquire)
    }
    fn launch(&self, cmd: Command) -> ResultWire<std::process::ChildStdout> {
        match &self.beside {
            Some(given_up) => self.permit.launch_beside(cmd, given_up),
            None => self.permit.launch(cmd, true).map(|(stdout, _)| stdout),
        }
    }
    #[cfg(any(target_os = "macos", test))]
    fn hand(&self, feed: &Arc<feed::Feed>) -> ResultWire<()> {
        self.permit.hand(feed, self.beside.as_deref())
    }
    fn end(&self) {
        match &self.beside {
            Some(given_up) => self.permit.end_beside(given_up),
            None => self.permit.end_producer(),
        }
    }

    /// Opens the device for the preset `p` and reads the first header.
    fn open(&self, input: &Input, p: Profile) -> ResultWire<Frames> {
        if self.permit.revoked() {
            return Err("");
        }
        match input {
            #[cfg(target_os = "linux")]
            Input::XWindow(screen) => {
                if self.permit.system || screen::wayland() {
                    return Err(ERROR);
                }
                let mut cmd = command()?;
                screen::x11::capture(screen, &mut cmd, p.fps)?;
                self.produce(cmd, p)
            }
            #[cfg(target_os = "linux")]
            Input::Portal { window } => {
                let (stdout, width, height) = portal::open(self.permit.clone(), p, *window)?;
                Ok(Frames::raw(stdout, width, height, p))
            }
            #[cfg(target_os = "macos")]
            Input::Shown(screen) => {
                mac::screen::open(screen, p, &self.permit).map(|fed| Frames::fed(fed, p))
            }
            #[cfg(test)]
            Input::Handed(feed) => {
                self.hand(feed)?;
                Ok(Frames::fed(feed::Fed::handed(feed.clone()), p))
            }
            #[cfg(test)]
            Input::Lavfi(spec) => {
                let mut cmd = command()?;
                cmd.args(["-re", "-f", "lavfi", "-i", &spec[0]]);
                let mut frames = self.produce(cmd, p)?;
                frames.device = Some(Device {
                    name: spec[0].clone(),
                    modes: vec![],
                    mode: None,
                });
                Ok(frames)
            }
            Input::Screen(input) => {
                let mut cmd = command()?;
                let fps = p.fps.to_string();
                if cfg!(windows) {
                    cmd.args(["-f", "gdigrab", "-framerate", &fps, "-i", input]);
                } else {
                    cmd.args(["-f", "x11grab", "-framerate", &fps, "-i", input]);
                }
                self.produce(cmd, p)
            }
            Input::Camera(name) => {
                let (name, modes) = find(name.as_deref(), None).ok_or(ERROR)?;
                self.camera(&name, &modes, p)
            }
        }
    }

    /// Opens another camera than the one in use, `used`, and waits for its
    /// first picture. One device is never opened twice: when it is the one
    /// in use, that one goes on as it is.
    fn beside(&self, input: &Input, used: Option<&str>, p: Profile) -> ResultWire<Opened> {
        let mut frames = match input {
            Input::Camera(name) => {
                let (name, modes) = find(name.as_deref(), used).ok_or(ERROR)?;
                if used == Some(name.as_str()) {
                    return Ok(None);
                }
                self.camera(&name, &modes, p)?
            }
            #[cfg(test)]
            Input::Lavfi(spec) if used == Some(spec[0].as_str()) => return Ok(None),
            input => self.open(input, p)?,
        };
        let first = frames.next().ok_or(ERROR)?;
        Ok(Some((frames, first)))
    }

    /// The system hands the camera's pictures over itself, and chooses among
    /// its modes as it opens.
    #[cfg(target_os = "macos")]
    fn camera(&self, name: &str, _: &[profile::Mode], p: Profile) -> ResultWire<Frames> {
        let wanted = || !self.left() && !self.permit.revoked();
        if !permission::allowed(&permission::CAMERA, wanted) {
            return Err(CAMERA_DENIED);
        }
        let feed = Arc::default();
        self.hand(&feed)?;
        let camera = mac::camera::open(name, p, feed).inspect_err(|_| self.end())?;
        let mut frames = Frames::fed(camera, p);
        frames.device = Some(Device {
            name: name.to_owned(),
            modes: vec![],
            mode: None,
        });
        Ok(frames)
    }

    #[cfg(not(target_os = "macos"))]
    fn camera(&self, name: &str, modes: &[profile::Mode], p: Profile) -> ResultWire<Frames> {
        let mut opened = None;
        let mut mode = profile::choose(modes, p);
        if !self.left() && mode.is_some() {
            opened = self.produce(camera(name, mode, p)?, p).ok();
            if opened.is_none() {
                self.end();
            }
        }
        let mut frames = match opened {
            Some(frames) => frames,
            None if self.left() => return Err(ERROR),
            // A mode the driver lists but will not open: its default.
            None => {
                mode = None;
                self.produce(camera(name, None, p)?, p)?
            }
        };
        frames.device = Some(Device {
            name: name.to_owned(),
            modes: modes.to_vec(),
            mode: mode.cloned(),
        });
        Ok(frames)
    }

    /// Starts the source at the preset's size, as YUV4MPEG2 on its output.
    /// Pictures keep the source's pace, never repeated; the device is
    /// opened at no more than the preset's rate, and the pump thins a
    /// faster one.
    fn produce(&self, mut cmd: Command, p: Profile) -> ResultWire<Frames> {
        cmd.args([
            "-an",
            "-sn",
            "-vf",
            &p.scale(),
            "-fps_mode",
            "vfr",
            "-pix_fmt",
            "yuv420p",
            "-f",
            "yuv4mpegpipe",
            "-flush_packets",
            "1",
            "pipe:1",
        ]);
        Frames::y4m(self.launch(cmd)?, p)
    }
}

/// What opens the camera a choice stands for, or the system's; its modes are
/// for AVFoundation to know.
#[cfg(target_os = "macos")]
fn find(name: Option<&str>, _used: Option<&str>) -> Option<(String, Vec<profile::Mode>)> {
    let path = match name {
        Some(name) => chosen(&cameras(), name).map(|c| c.path.clone()),
        None => mac::camera::preferred(),
    };
    Some((path?, vec![]))
}

/// What opens the camera a choice stands for, or the system's, with the modes
/// it lists. The one in use, `used`, is not asked for them.
#[cfg(not(target_os = "macos"))]
fn find(name: Option<&str>, used: Option<&str>) -> Option<(String, Vec<profile::Mode>)> {
    let Some(name) = name else {
        let listed = cameras().into_iter().map(|c| c.path).collect();
        return system_camera(listed, used, modes);
    };
    let known = |path: &str| {
        let modes = (used != Some(path)).then(|| modes(path));
        (path.to_owned(), modes.unwrap_or_default())
    };
    // DirectShow takes a while to list its cameras, and most are still where
    // they were chosen.
    #[cfg(windows)]
    if let Some(place) = plugged::place(name) {
        let found = known(place);
        if used == Some(place) || !found.1.is_empty() {
            return Some(found);
        }
    }
    chosen(&cameras(), name).map(|c| known(&c.path))
}

impl Job {
    fn run(mut self, mut input: Input) -> ResultWire<()> {
        // The system asks the person before the first camera, and its
        // question may be up for longer than a camera takes to open.
        #[cfg(target_os = "macos")]
        if let Input::Camera(_) = input
            && !permission::allowed(&permission::CAMERA, || {
                self.shared.opening.store(true, Ordering::Release);
                !self.permit.revoked()
            })
        {
            return match self.permit.revoked() {
                true => Ok(()),
                false => Err(CAMERA_DENIED),
            };
        }
        let mut encoders: [Option<Encoder>; 2] = [None, None];
        let mut limits = [Limit::default(); 2];
        let mut generation = 0;
        let mut last_tick = 0;
        let cores = thread::available_parallelism().map_or(2, |n| n.get());
        #[cfg(target_os = "linux")]
        let fixed = matches!(input, Input::Portal { .. });
        #[cfg(not(target_os = "linux"))]
        let fixed = false;
        let mut frames = match self.open(&input) {
            Err(_) if self.gives_way && input.chosen() => self.instead(&mut input)?,
            frames => frames?,
        };
        // Whether the camera being read has given a picture.
        let mut works = false;
        // Another camera on its way, and the first picture of one that came.
        let mut swap: Option<Swap> = None;
        let mut first: Option<Arc<[u8]>> = None;
        // The preset the camera would not open for.
        let mut refused = None;
        loop {
            while let Ok(order) = self.inbox.try_recv() {
                match order {
                    Order::Key(layer) => {
                        for (i, encoder) in encoders.iter_mut().enumerate() {
                            if let Some(e) = encoder
                                && layer.is_none_or(|l| l.index() == i)
                            {
                                e.key = true;
                            }
                        }
                    }
                    Order::Limit(layer, limit) => {
                        let i = layer.index();
                        // A layer that resumes starts on a keyframe.
                        if limits[i].paused
                            && !limit.paused
                            && let Some(e) = &mut encoders[i]
                        {
                            e.key = true;
                        }
                        limits[i] = limit;
                    }
                    Order::Plan(plan) => self.plan = plan,
                    Order::Camera(input) => {
                        if let Some(old) = swap.take() {
                            self.permit.give_up(&old.given_up);
                        }
                        let used = frames.device.as_ref().map(|d| d.name.clone());
                        swap = Some(self.swap(input, used));
                    }
                }
            }
            if let Some(opened) = swap.as_ref().and_then(Swap::poll)
                && let Some(next) = swap.take()
            {
                match opened {
                    Ok(other) => {
                        input = next.input;
                        if let Some((camera, picture)) = other {
                            self.permit.adopt();
                            (frames, first) = (camera, Some(picture));
                        }
                        self.shared.change(Ok(()));
                    }
                    Err(why) => {
                        self.permit.give_up(&next.given_up);
                        self.shared.change(Err(why));
                    }
                }
            }
            // A portal's pictures keep the box it was opened with; only the
            // encoders follow, as they do where a camera's pictures will do.
            // While another camera is on its way, the new preset waits for
            // whichever stays.
            if frames.main != self.plan.main
                && refused != Some(self.plan.main)
                && !fixed
                && swap.is_none()
                && !frames.serve(self.plan.main)
            {
                first = None;
                self.permit.end_producer();
                self.shared.opening.store(true, Ordering::Release);
                let (device, before) = (frames.device.take(), frames.main);
                // Let go of before it is opened anew.
                drop(frames);
                frames = match self.anew(&input, device, before) {
                    Err(_) if self.gives_way => {
                        works = false;
                        self.instead(&mut input).map_err(|_| self.lost())?
                    }
                    frames => frames?,
                };
                refused = (frames.main != self.plan.main).then_some(self.plan.main);
                if refused.is_some() {
                    self.shared.change(Err(ERROR));
                }
            }
            let Some(data) = first.take().or_else(|| frames.next()) else {
                if self.permit.revoked() {
                    return Ok(());
                }
                if !self.gives_way {
                    return Err(ERROR);
                }
                // One on its way takes the place of the one that went.
                if let Some(next) = swap.take() {
                    self.permit.end_producer();
                    self.shared.leave.store(false, Ordering::Release);
                    self.shared.opening.store(true, Ordering::Release);
                    if let Ok(Some((camera, picture))) = next.wait() {
                        self.permit.adopt();
                        input = next.input;
                        (frames, first) = (camera, Some(picture));
                        self.shared.change(Ok(()));
                        continue;
                    }
                    self.permit.give_up(&next.given_up);
                }
                // The system's camera is not opened again and again when it
                // opens but shows nothing.
                if !works && !input.chosen() {
                    return Err(self.lost());
                }
                for encoder in &mut encoders {
                    self.retire(encoder);
                }
                works = false;
                drop(frames);
                frames = self.instead(&mut input).map_err(|_| self.lost())?;
                continue;
            };
            if self.permit.revoked() {
                return Ok(());
            }
            works = true;
            self.shared.pictures.fetch_add(1, Ordering::Relaxed);
            let at = Instant::now();
            let ms = self.epoch.elapsed().as_millis() as u64;
            let asked = self.shared.asked.load(Ordering::Relaxed);
            if asked > 0 && ms.saturating_sub(asked) < PREVIEW_IDLE {
                let picture = Picture::new(frames.width, frames.height, data.clone(), self.stream);
                *self.shared.preview.lock().unwrap() = picture.map(Arc::new);
            }
            if self.permit.local {
                continue;
            }
            // Two ticks a microsecond, even, and always rising.
            let tick = (self.epoch.elapsed().as_micros() as u64 * 2).max(last_tick + 2) & !1;
            last_tick = tick;
            for layer in [Layer::Main, Layer::Thumb] {
                let i = layer.index();
                let limit = limits[i];
                let Some(profile) = self.plan.layer(layer) else {
                    self.retire(&mut encoders[i]);
                    continue;
                };
                if limit.paused {
                    continue;
                }
                let input = (frames.width, frames.height);
                let height = height_for(profile, limit, frames.height);
                let profile = Profile {
                    bitrate: limit
                        .max_bitrate
                        .map_or(profile.bitrate, |b| b.min(profile.bitrate)),
                    ..profile
                };
                let simulcast = self.plan.thumb.is_some();
                if encoders[i].as_ref().is_some_and(|e| {
                    (e.input, e.height, e.profile, e.codec, e.simulcast)
                        != (input, height, profile, self.plan.codec, simulcast)
                }) {
                    self.retire(&mut encoders[i]);
                }
                if encoders[i].is_none() {
                    generation += 1;
                    let encoder = self.encoder(layer, profile, input, height, generation, cores)?;
                    self.shared.live[i].store(generation, Ordering::Release);
                    encoders[i] = Some(encoder);
                }
                let Some(e) = &mut encoders[i] else { continue };
                let fps = limit.max_fps.map_or(profile.fps, |f| f.min(profile.fps));
                if !admit(&mut e.due, at, fps) {
                    continue;
                }
                let key = e.key && e.last_key.is_none_or(|t| t.elapsed() >= KEY_GAP);
                if key {
                    e.key = false;
                    e.last_key = Some(at);
                }
                // Counted first, so that none is sent before it counts.
                self.shared.handed[i].fetch_add(1, Ordering::Relaxed);
                e.slot.put(tick | u64::from(key), data.clone());
            }
        }
    }

    /// Why no camera is left: the one that worked went away, or none did.
    fn lost(&self) -> &'static str {
        if self.shared.pictures.load(Ordering::Relaxed) > 0 {
            CAMERA_LOST
        } else {
            ERROR
        }
    }

    /// Opens the system's camera in place of the one that will not open or
    /// went away.
    fn instead(&self, input: &mut Input) -> ResultWire<Frames> {
        self.permit.end_producer();
        if self.permit.revoked() {
            return Err("");
        }
        input.give_way();
        self.shared.leave.store(false, Ordering::Release);
        self.shared.opening.store(true, Ordering::Release);
        self.shared.gave_way.store(true, Ordering::Release);
        self.open(input)
    }

    /// Opens another camera on a thread of its own while the one in use,
    /// `used`, goes on.
    fn swap(&self, input: Input, used: Option<String>) -> Swap {
        let given_up = Arc::new(AtomicBool::new(false));
        let opener = self.opener(Some(given_up.clone()));
        let (wanted, main) = (input.clone(), self.plan.main);
        let (tx, opened) = mpsc::channel();
        // Without a thread nobody answers, which reads as one that failed.
        let _ = thread::Builder::new()
            .name("video-camera".into())
            .spawn(move || {
                let _ = tx.send(opener.beside(&wanted, used.as_deref(), main));
            });
        Swap {
            input,
            given_up,
            since: Instant::now(),
            opened,
        }
    }

    fn opener(&self, beside: Option<Arc<AtomicBool>>) -> Opener {
        Opener {
            permit: self.permit.clone(),
            shared: self.shared.clone(),
            beside,
        }
    }

    /// Opens the device for the plan and reads the first header.
    fn open(&self, input: &Input) -> ResultWire<Frames> {
        self.opener(None).open(input, self.plan.main)
    }

    /// Opens the source anew for another preset. What is known of a camera
    /// is not asked for again, as nobody sees a picture meanwhile. One that
    /// does not open for the preset goes on as it did `before`, as the web
    /// keeps the picture there was.
    fn anew(&self, input: &Input, device: Option<Device>, before: Profile) -> ResultWire<Frames> {
        let opener = self.opener(None);
        let open = |p| match (input, &device) {
            (Input::Camera(_), Some(it)) => opener.camera(&it.name, &it.modes, p),
            _ => opener.open(input, p),
        };
        open(self.plan.main).or_else(|error| {
            if device.is_none() || self.permit.revoked() {
                return Err(error);
            }
            self.permit.end_producer();
            open(before)
        })
    }

    /// Starts an encoder for a layer: its writer feeds it pictures from
    /// its slot as IVF, its reader sends what it encodes.
    fn encoder(
        &self,
        layer: Layer,
        profile: Profile,
        input: (u32, u32),
        height: u32,
        generation: u64,
        cores: usize,
    ) -> ResultWire<Encoder> {
        let codec = self.plan.codec;
        let width = scaled_width(input, height);
        let mut cmd = command()?;
        // -copyts keeps the client's ticks, so a restarted encoder goes on
        // in time instead of from zero.
        cmd.stdin(Stdio::piped()).args([
            "-copyts",
            "-probesize",
            "32",
            "-analyzeduration",
            "0",
            "-f",
            "ivf",
            "-i",
            "pipe:0",
            "-an",
            "-fps_mode",
            "passthrough",
        ]);
        if height != input.1 {
            cmd.args(["-vf", &format!("scale={width}:{height}:flags=bicubic")]);
        }
        cmd.args([
            "-pix_fmt",
            "yuv420p",
            "-enc_time_base:v",
            "1:2000000",
            "-force_key_frames",
            FORCE,
        ])
        .args(profile::encoder(
            codec,
            self.source,
            profile,
            width,
            height,
            cores,
        ))
        .args(["-f", "ivf", "-flush_packets", "1", "pipe:1"]);
        crate::voice::told::encodes(self.source, codec, (width, height), profile);
        let (id, stdout, stdin) = self.permit.launch_encoder(cmd)?;
        let slot = Arc::<Slot>::default();
        let feed = slot.clone();
        let (w, h) = input;
        thread::Builder::new()
            .name("video-encode-in".into())
            .spawn(move || feed_ivf(stdin, &feed, w, h))
            .map_err(|_| ERROR)?;
        let tx = self.tx.clone();
        let shared = self.shared.clone();
        let simulcast = self.plan.thumb.is_some();
        thread::Builder::new()
            .name("video-encode-out".into())
            .spawn(move || {
                let _ = read_ivf(stdout, |data, tick| {
                    let encoded = Encoded {
                        layer,
                        codec,
                        keyframe: keyframe(codec, &data),
                        data,
                        at_us: tick / 2,
                        simulcast,
                    };
                    let taken = tx.send(Tagged {
                        generation,
                        encoded,
                    });
                    shared.encoded.notify_one();
                    taken.is_ok()
                });
            })
            .map_err(|_| ERROR)?;
        Ok(Encoder {
            id,
            slot,
            input,
            profile,
            height,
            codec,
            simulcast,
            // The first picture is a keyframe anyway.
            key: false,
            last_key: Some(Instant::now()),
            due: Instant::now(),
        })
    }

    fn retire(&self, encoder: &mut Option<Encoder>) {
        if let Some(e) = encoder.take() {
            // Its writer ends first.
            let id = e.id;
            drop(e);
            self.permit.retire(id);
        }
    }
}

/// Whether a picture captured `at` goes to a layer sent at `fps`, moving
/// `due` on when it does. A picture a little early still counts, so a
/// source at the rate is not halved by jitter, and a faster one is thinned
/// to the rate on average.
fn admit(due: &mut Instant, at: Instant, fps: u32) -> bool {
    let gap = Duration::from_secs(1) / fps.max(1);
    let early = gap / 4;
    if at + early < *due {
        return false;
    }
    *due = (*due + gap).max(at + gap - early);
    true
}

/// The height a layer is encoded at: its preset's cap, the bandwidth's
/// limit, and never taller than the pictures, kept even.
fn height_for(profile: Profile, limit: Limit, input: u32) -> u32 {
    let cap = limit
        .max_height
        .map_or(profile.height, |h| h.min(profile.height));
    if cap >= input {
        input
    } else {
        (cap & !1).max(2)
    }
}

/// The width that keeps the shape at `height`, kept even.
fn scaled_width((width, from): (u32, u32), height: u32) -> u32 {
    if height == from {
        return width;
    }
    let w = (u64::from(width) * u64::from(height) + u64::from(from) / 2) / u64::from(from);
    ((w as u32 + 1) & !1).max(2)
}

/// Writes pictures from `slot` to an encoder as IVF of raw I420, each with
/// its tick, until the slot closes or the encoder goes.
fn feed_ivf(mut stdin: std::process::ChildStdin, slot: &Slot, width: u32, height: u32) {
    let mut header = [0u8; 32];
    header[..4].copy_from_slice(b"DKIF");
    header[6..8].copy_from_slice(&32u16.to_le_bytes());
    header[8..12].copy_from_slice(b"I420");
    header[12..14].copy_from_slice(&(width as u16).to_le_bytes());
    header[14..16].copy_from_slice(&(height as u16).to_le_bytes());
    header[16..20].copy_from_slice(&(CLOCK as u32).to_le_bytes());
    header[20..24].copy_from_slice(&1u32.to_le_bytes());
    if stdin.write_all(&header).is_err() {
        return;
    }
    let mut first = true;
    while let Some((mut tick, data)) = slot.take() {
        // FFmpeg counts a mark's tick from the first picture's, so that
        // one stays even; it is a keyframe anyway.
        if std::mem::take(&mut first) {
            tick &= !1;
        }
        let mut record = [0u8; 12];
        record[..4].copy_from_slice(&(data.len() as u32).to_le_bytes());
        record[4..].copy_from_slice(&tick.to_le_bytes());
        if stdin.write_all(&record).is_err() || stdin.write_all(&data).is_err() {
            return;
        }
    }
}

/// Reads an encoder's IVF and gives each picture with its tick, until it
/// ends, breaks, or `give` says to stop.
pub(super) fn read_ivf(
    mut out: impl Read,
    mut give: impl FnMut(Vec<u8>, u64) -> bool,
) -> std::io::Result<()> {
    let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    let mut header = [0u8; 32];
    out.read_exact(&mut header)?;
    if &header[..4] != b"DKIF" || !matches!(&header[8..12], b"VP80" | b"VP90") {
        return Err(bad());
    }
    let den = u64::from(u32::from_le_bytes(header[16..20].try_into().unwrap()));
    let num = u64::from(u32::from_le_bytes(header[20..24].try_into().unwrap()));
    if den == 0 || num == 0 {
        return Err(bad());
    }
    let mut record = [0u8; 12];
    loop {
        out.read_exact(&mut record)?;
        let size = u32::from_le_bytes(record[..4].try_into().unwrap()) as usize;
        let pts = u64::from_le_bytes(record[4..].try_into().unwrap());
        if !(1..=PACKET).contains(&size) {
            return Err(bad());
        }
        let mut data = vec![0; size];
        out.read_exact(&mut data)?;
        let tick = (u128::from(pts) * u128::from(num) * u128::from(CLOCK) / u128::from(den)) as u64;
        if !give(data, tick) {
            return Ok(());
        }
    }
}

/// Whether an encoded picture is a keyframe: VP8's frame tag, or VP9's
/// uncompressed header for profiles 0 to 2.
pub(in crate::voice) fn keyframe(codec: Codec, data: &[u8]) -> bool {
    let Some(&first) = data.first() else {
        return false;
    };
    match codec {
        Codec::Vp8 => first & 1 == 0,
        // frame_marker, profile_low_bit, profile_high_bit, then
        // show_existing_frame and frame_type, both 0 for a keyframe.
        Codec::Vp9 => {
            first >> 6 == 0b10 && first & 0b0011_0000 != 0b0011_0000 && first & 0b1100 == 0
        }
        _ => false,
    }
}

/// The camera the system would give, with its modes: the first listed that
/// takes pictures at all, which its modes tell.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn system_camera(
    listed: Vec<String>,
    used: Option<&str>,
    modes: impl Fn(&str) -> Vec<profile::Mode>,
) -> Option<(String, Vec<profile::Mode>)> {
    let mut first = None;
    for name in listed {
        if used == Some(name.as_str()) {
            return Some((name, vec![]));
        }
        let modes = modes(&name);
        if !modes.is_empty() {
            return Some((name, modes));
        }
        first.get_or_insert((name, modes));
    }
    first
}

/// The modes a camera lists, read from FFmpeg's description of it.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn modes(name: &str) -> Vec<profile::Mode> {
    let Ok(mut cmd) = command() else {
        return Vec::new();
    };
    cmd.args(["-loglevel", "info"]);
    if cfg!(windows) {
        cmd.args([
            "-f",
            "dshow",
            "-list_options",
            "true",
            "-i",
            &format!("video={name}"),
        ]);
    } else {
        cmd.args(["-f", "v4l2", "-list_formats", "all", "-i", name]);
    }
    let text = described(cmd);
    if cfg!(windows) {
        profile::dshow_modes(&text)
    } else {
        profile::v4l2_modes(&text)
    }
}

/// What FFmpeg prints on its error output within a few seconds.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn described(mut cmd: Command) -> String {
    let Ok(mut child) = cmd.stdout(Stdio::null()).stderr(Stdio::piped()).spawn() else {
        return String::new();
    };
    let Some(stderr) = child.stderr.take() else {
        return String::new();
    };
    let reader = thread::Builder::new().spawn(move || {
        let mut bytes = Vec::new();
        let _ = stderr.take(256 * 1024).read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let started = Instant::now();
    while matches!(child.try_wait(), Ok(None)) && started.elapsed() < Duration::from_secs(5) {
        thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
    reader.ok().and_then(|r| r.join().ok()).unwrap_or_default()
}

/// FFmpeg opening a camera, in `mode` or its driver's default.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn camera(name: &str, mode: Option<&profile::Mode>, p: Profile) -> ResultWire<Command> {
    let mut cmd = command()?;
    let windows = cfg!(windows);
    cmd.args(["-f", if windows { "dshow" } else { "v4l2" }]);
    if let Some(mode) = mode {
        let fps = mode.rate(p);
        match (windows, mode.compressed()) {
            (true, true) => cmd.args(["-vcodec", "mjpeg"]),
            (true, false) => cmd.args(["-pixel_format", &mode.format]),
            (false, _) => cmd.args(["-input_format", &mode.format]),
        };
        cmd.args([
            "-video_size",
            &format!("{}x{}", mode.width, mode.height),
            "-framerate",
            &format!("{fps}"),
        ]);
    }
    if windows {
        cmd.args(["-rtbufsize", "64M", "-i", &format!("video={name}")]);
    } else {
        cmd.args(["-i", name]);
    }
    Ok(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FFmpeg paces a generated source with sleeps, and GitHub's Macs wake it
    /// from them about every tenth of a second: the pictures come in bursts,
    /// of which the pump, as it should, hands on little more than the last.
    /// A camera is not paced like this.
    const BURSTS: bool = cfg!(target_os = "macos");

    #[test]
    fn y4m_headers_give_the_size_of_8_bit_420_only() {
        assert_eq!(
            y4m_size("YUV4MPEG2 W1280 H720 F30:1 Ip A1:1 C420jpeg XYSCSS=420JPEG"),
            Some((1280, 720))
        );
        assert_eq!(y4m_size("YUV4MPEG2 W641 H361 F15:1"), Some((641, 361)));
        for tag in ["420", "420mpeg2", "420paldv"] {
            let header = format!("YUV4MPEG2 W320 H180 C{tag}");
            assert_eq!(y4m_size(&header), Some((320, 180)), "{tag}");
        }
        for bad in [
            "YUV4MPEG2 W1280 H720 C444",
            "YUV4MPEG2 W1280 H720 C420p10",
            "YUV4MPEG2 W0 H720",
            "YUV4MPEG2 W9000 H720",
            "YUV4MPEG W1280 H720",
        ] {
            assert_eq!(y4m_size(bad), None, "{bad}");
        }
    }

    #[test]
    fn layers_scale_by_height_and_keep_their_shape() {
        let p = profile::preset(Source::Screen, 0);
        assert_eq!(height_for(p, Limit::default(), 720), 720);
        assert_eq!(height_for(p, Limit::default(), 1440), 1080);
        let limit = Limit {
            max_height: Some(541),
            ..Limit::default()
        };
        assert_eq!(height_for(p, limit, 1080), 540);
        assert_eq!(scaled_width((1920, 1080), 540), 960);
        assert_eq!(scaled_width((2560, 1080), 720), 1708);
        assert_eq!(scaled_width((1280, 720), 720), 1280);
        let thumb = profile::thumb(Source::Camera);
        assert_eq!(height_for(thumb, Limit::default(), 720), 180);
        assert_eq!(scaled_width((1280, 720), 180), 320);
    }

    #[test]
    fn keyframes_are_told_from_their_first_byte() {
        assert!(keyframe(Codec::Vp8, &[0x10, 0x02]));
        assert!(!keyframe(Codec::Vp8, &[0x11, 0x02]));
        // Profile 0: 10 0 0 0 0 ..; an inter frame sets frame_type.
        assert!(keyframe(Codec::Vp9, &[0b1000_0010]));
        assert!(!keyframe(Codec::Vp9, &[0b1000_0110]));
        // show_existing_frame repeats an old picture.
        assert!(!keyframe(Codec::Vp9, &[0b1000_1000]));
        assert!(!keyframe(Codec::Vp9, &[]));
    }

    #[test]
    fn a_slot_keeps_the_newest_picture_and_its_keyframe_mark() {
        let slot = Slot::default();
        slot.put(10 | 1, Arc::from(&[1u8][..]));
        slot.put(12, Arc::from(&[2u8][..]));
        let (tick, data) = slot.take().unwrap();
        assert_eq!((tick, &data[..]), (13, &[2u8][..]));
        slot.close();
        assert!(slot.take().is_none());
    }

    #[test]
    fn the_pump_keeps_a_layers_rate_through_jitter() {
        // Pictures at `rate` a second for ten seconds, each up to 7 ms
        // early or late, and how many a layer at `fps` takes.
        let taken = |rate: u32, fps: u32| {
            let start = Instant::now() + Duration::from_secs(1);
            let mut due = start;
            let gap = Duration::from_secs(1) / rate;
            (0..rate * 10)
                .filter(|&n| {
                    let at = start + gap * n + Duration::from_millis(7);
                    let at = at - Duration::from_millis([0, 13, 4, 10, 1][n as usize % 5]);
                    admit(&mut due, at, fps)
                })
                .count()
        };
        // A source at the layer's rate keeps every picture.
        assert_eq!(taken(30, 30), 300);
        assert_eq!(taken(15, 15), 150);
        // A faster source is thinned to the rate.
        assert!((147..=151).contains(&taken(30, 15)), "{}", taken(30, 15));
        assert!((295..=301).contains(&taken(60, 30)), "{}", taken(60, 30));
        // A slower one keeps all it gives.
        assert_eq!(taken(24, 30), 240);
    }

    #[test]
    fn ivf_records_come_back_with_their_ticks() {
        let mut ivf = Vec::new();
        ivf.extend(b"DKIF\0\0\x20\0VP80\x40\x01\xb4\0");
        ivf.extend(1_000u32.to_le_bytes());
        ivf.extend(1u32.to_le_bytes());
        ivf.extend([0; 8]);
        for (pts, byte) in [(0u64, 0x10u8), (33, 0x11)] {
            ivf.extend(1u32.to_le_bytes());
            ivf.extend(pts.to_le_bytes());
            ivf.push(byte);
        }
        let mut seen = Vec::new();
        let end = read_ivf(&ivf[..], |data, tick| {
            seen.push((data, tick));
            true
        });
        assert!(end.is_err(), "the stream ends without a record");
        assert_eq!(seen, [(vec![0x10], 0), (vec![0x11], 66_000)]);
    }

    #[test]
    fn rids_are_the_webs() {
        for layer in [Layer::Main, Layer::Thumb] {
            assert_eq!(Layer::from_rid(layer.rid()), Some(layer));
        }
        assert_eq!(Layer::from_rid("high"), None);
    }

    fn bundled() -> bool {
        command().is_ok()
    }

    /// Pictures from FFmpeg's test source, as a camera would give them:
    /// at their rate. Unpaced, the source gave an encoder some 3,000
    /// pictures a second, and libvpx, which keys every 3,000 pictures it
    /// is given, dropped ones too, sent a key no one asked for.
    fn synthetic(job: &Job, size: &str, fps: u32) -> Frames {
        let mut cmd = command().unwrap();
        cmd.args([
            "-re",
            "-f",
            "lavfi",
            "-i",
            &format!("testsrc2=s={size}:r={fps}"),
        ]);
        job.opener(None).produce(cmd, job.plan.main).unwrap()
    }

    fn job(permit: Arc<Permit>, plan: Plan) -> (Job, mpsc::Sender<Order>, Receiver<Tagged>) {
        let (orders, inbox) = mpsc::channel();
        let (tx, packets) = mpsc::sync_channel(64);
        let job = Job {
            source: Source::Camera,
            gives_way: false,
            permit,
            plan,
            inbox,
            tx,
            shared: Arc::default(),
            epoch: Instant::now(),
            stream: 0,
        };
        (job, orders, packets)
    }

    #[test]
    fn a_camera_closes_only_for_a_preset_that_needs_more_of_it() {
        let mode = |width, height, fps| profile::Mode {
            format: "mjpeg".into(),
            width,
            height,
            fps,
        };
        // The sizes of a camera in the mode it opens in for one preset, and
        // whether it goes on for another.
        let goes_on = |modes: &[profile::Mode], from: usize, to: usize| {
            let [from, to] = [from, to].map(|i| profile::CAMERA[i]);
            let mut frames = Frames::fed(feed::Fed::handed(Arc::default()), from);
            let mode = profile::choose(modes, from).cloned();
            let size = mode.as_ref().map_or((640, 480), |m| (m.width, m.height));
            (frames.width, frames.height) = feed::fit(from, size);
            frames.device = Some(Device {
                name: "a".into(),
                modes: modes.to_vec(),
                mode,
            });
            frames.serve(to)
        };
        let (balanced, economy, sharp) = (0, 1, 2);
        let good = [
            mode(640, 480, Some(30.)),
            mode(1280, 720, Some(30.)),
            mode(1920, 1080, Some(30.)),
        ];
        assert!(goes_on(&good, sharp, balanced) && goes_on(&good, balanced, economy));
        assert!(!goes_on(&good, balanced, sharp) && !goes_on(&good, economy, balanced));
        // It has nothing better, unless more pictures a second.
        let small = [mode(640, 480, Some(30.))];
        assert!(goes_on(&small, balanced, sharp) && !goes_on(&small, economy, sharp));
        let slow = [mode(640, 480, Some(15.))];
        assert!(goes_on(&slow, economy, sharp));
        // In the same mode, but its pictures were made smaller.
        let large = [mode(1920, 1080, Some(30.))];
        assert!(!goes_on(&large, balanced, sharp) && goes_on(&large, sharp, economy));
        // One opened as its driver chose is asked again.
        assert!(!goes_on(&[], balanced, sharp) && goes_on(&[], balanced, economy));
        // Pictures wider than the smaller box are taken anew to fit it.
        let wide = [mode(1920, 800, Some(30.))];
        assert!(!goes_on(&wide, sharp, economy));
    }

    #[test]
    fn the_systems_camera_is_the_first_that_takes_pictures() {
        let mode = || {
            let text = "[v4l2 @ 0x5] Compressed: mjpeg : Motion-JPEG : 1280x720\n";
            profile::v4l2_modes(text)
        };
        assert_eq!(mode().len(), 1);
        let listed = |names: &[&str]| names.iter().map(|n| n.to_string()).collect();
        let modes = |name: &str| if name == "b" { mode() } else { vec![] };
        let found = |names: &[&str], used| system_camera(listed(names), used, modes);
        assert_eq!(found(&["a", "b", "c"], None), Some(("b".into(), mode())));
        // One whose modes cannot be read may still open as it is.
        assert_eq!(found(&["a", "c"], None), Some(("a".into(), vec![])));
        assert_eq!(found(&[], None), None);
        // One that is giving pictures takes them, and is not asked.
        assert_eq!(found(&["a", "c"], Some("c")), Some(("c".into(), vec![])));
        assert_eq!(found(&["b", "c"], Some("c")), Some(("b".into(), mode())));
    }

    /// A camera of a call whose sources go one after another; what the call
    /// sees until it fails, and why it does.
    fn swapped(sources: &[&str]) -> (Vec<bool>, u64, &'static str) {
        let permit = Arc::new(Permit::publish(false));
        let plan = Plan {
            main: profile::preset(Source::Camera, 0),
            thumb: None,
            codec: Codec::Vp8,
        };
        let input = Input::Lavfi(sources.iter().map(|s| s.to_string()).collect());
        let epoch = Instant::now();
        let mut capture =
            Capture::with_input(Source::Camera, permit, None, input, plan, epoch, true).unwrap();
        // Whether pictures had come each time it gave way, and all sent.
        let (mut swaps, mut sent) = (vec![], 0);
        loop {
            // Before the pictures: those of the source that took over may
            // have come since the last look too.
            let why = capture.failure();
            if capture.gave_way() {
                swaps.push(sent > 0);
            }
            sent += capture.packets().len() as u64;
            if let Some(why) = why {
                return (swaps, sent, why);
            }
            assert!(epoch.elapsed() < Duration::from_secs(40));
            thread::sleep(Duration::from_millis(20));
        }
    }
    /// Without a camera on the machine, for the last source gives way to it.
    #[test]
    #[ignore = "needs FFmpeg"]
    fn a_calls_camera_gives_way_as_the_webs() {
        if !bundled() || !cameras().is_empty() {
            return;
        }
        let (short, broken) = ("testsrc2=s=320x240:r=24:d=2", "nothing_like_it");
        let few = if BURSTS { 8 } else { 20 };
        // Gone in use: the system's is tried, and there is none.
        assert_eq!(swapped(&[short]).2, CAMERA_LOST);
        // The system's goes on in its place, till it goes too.
        let (swaps, one, why) = swapped(&[short, short]);
        assert_eq!((swaps, why), (vec![true, true], CAMERA_LOST));
        assert!(one > 2 * few, "{one} pictures of two sources");
        // A chosen one that will not open gives way with nothing sent yet.
        let (swaps, sent, _) = swapped(&[broken, short]);
        assert!(swaps == [false, true] && sent > few, "{swaps:?} {sent}");
        // One that opens and ends without a picture gives way once, and the
        // one that takes over is not opened again when it does the same.
        let empty = "testsrc2=s=320x240:r=24:d=1,trim=start=9";
        let (swaps, sent, _) = swapped(&[empty, short]);
        assert!(swaps == [false, true] && sent > few, "{swaps:?} {sent}");
        let (swaps, sent, why) = swapped(&[short, empty]);
        assert_eq!((swaps, why), (vec![true], CAMERA_LOST));
        assert!(sent > few, "{sent}");
        let none = |swaps| (swaps, 0, CAMERA_UNAVAILABLE);
        assert_eq!(swapped(&[empty, empty]), none(vec![false]));
        assert_eq!(swapped(&[empty]), none(vec![]));
        // Neither opens: it never worked, so it is not lost.
        assert_eq!(swapped(&[broken, broken]), none(vec![false]));
        // The system's own that will not open is not tried twice.
        assert_eq!(swapped(&[broken]), none(vec![]));
        // One that opens and gives nothing is not waited for longer than
        // FIRST, and says so.
        let dark = "testsrc2=s=320x240:r=24,trim=start=1000000";
        assert_eq!(swapped(&[dark]), (vec![], 0, NO_PICTURE));
    }

    /// Another camera chosen while one is on: the first goes on until the
    /// other shows something, and stays when it does not.
    #[test]
    #[ignore = "needs FFmpeg"]
    fn another_camera_takes_over_once_it_shows_something() {
        if !bundled() || !cameras().is_empty() {
            return;
        }
        let routes = |source: &str| devices::Routes {
            selected: [None, None, Some(format!("lavfi:{source}"))],
            ..Default::default()
        };
        let camera = |source: &str| {
            let permit = Arc::new(Permit::publish(false));
            let plan = Plan {
                main: profile::preset(Source::Camera, 0),
                thumb: None,
                codec: Codec::Vp8,
            };
            let start = Instant::now();
            Capture::in_call(Source::Camera, permit, &routes(source), plan, start).unwrap()
        };
        // Pictures and what is told, for as long as `on` says; the last one
        // shown and how many were sent.
        fn watch(
            capture: &mut Capture,
            mut on: impl FnMut(u64, Option<&ResultWire<()>>) -> bool,
        ) -> (Arc<Picture>, u64) {
            let since = Instant::now();
            let (mut sent, mut shown, mut done) = (0, None, false);
            loop {
                assert_eq!(capture.failure(), None);
                sent += capture.packets().len() as u64;
                shown = capture.preview().or(shown);
                let told = capture.changed();
                done = done || !on(sent, told.as_ref());
                if done && let Some(picture) = shown.take() {
                    return (picture, sent);
                }
                assert!(since.elapsed() < Duration::from_secs(40));
                thread::sleep(Duration::from_millis(10));
            }
        }
        let red = |picture: &Picture| {
            let [y, _, v] = picture.planes();
            y.iter().all(|y| y.abs_diff(81) < 8) && v.iter().all(|v| *v > 230)
        };
        let flowing = |sent: u64, told: Option<&ResultWire<()>>| {
            assert!(told.is_none(), "{told:?}");
            sent < 12
        };
        let becomes = |wanted: ResultWire<()>| {
            move |_: u64, told: Option<&ResultWire<()>>| {
                assert!(told.is_none_or(|t| *t == wanted), "{told:?}");
                told.is_none()
            }
        };
        let producer = |c: &Capture| match &c.process.0.children.lock().unwrap().producer {
            Some(Producer::Program(child)) => Some(child.id()),
            _ => None,
        };
        let (one, two) = ("testsrc2=s=320x240:r=24", "color=red:s=640x480:r=24");
        let mut capture = camera(one);
        assert!(!red(&watch(&mut capture, flowing).0));
        let first = producer(&capture);
        // One that will not open changes nothing, and neither does the one
        // that is on: its device is not opened again.
        capture.choose(&routes("nothing_like_it"));
        watch(&mut capture, becomes(Err(CAMERA_UNAVAILABLE)));
        capture.choose(&routes(one));
        watch(&mut capture, becomes(Ok(())));
        assert!(!red(&watch(&mut capture, flowing).0) && producer(&capture) == first);
        // One that shows nothing is waited for, and the pictures go on.
        let dark = "testsrc2=s=320x240:r=24,trim=start=1000000";
        capture.choose(&routes(dark));
        let (_, sent) = watch(&mut capture, becomes(Err(NO_PICTURE)));
        assert!(sent > 100, "{sent} pictures beside a dark camera");
        assert!(capture.process.0.children.lock().unwrap().beside.is_none());
        // One chosen while another is on its way takes that one's place.
        capture.choose(&routes(dark));
        watch(&mut capture, flowing);
        let asked = Instant::now();
        capture.choose(&routes(two));
        watch(&mut capture, becomes(Ok(())));
        assert!(asked.elapsed() < FIRST);
        // From then on they are the other's, whose process is the only one.
        assert!(red(&watch(&mut capture, flowing).0));
        assert!(producer(&capture).is_some_and(|p| Some(p) != first));
        assert!(capture.process.0.children.lock().unwrap().beside.is_none());
    }

    /// Needs FFmpeg with libvpx; the bundled one has it.
    #[test]
    #[ignore = "needs FFmpeg"]
    fn an_encoder_sends_the_preset_and_a_keyframe_on_request() {
        if !bundled() {
            return;
        }
        let plan = Plan {
            main: profile::preset(Source::Camera, 1),
            thumb: None,
            codec: Codec::Vp8,
        };
        let permit = Arc::new(Permit::publish(false));
        let (job, _, packets) = job(permit.clone(), plan);
        let mut frames = synthetic(&job, "1280x720", 24);
        assert_eq!((frames.width, frames.height), (854, 480));
        let encoder = job
            .encoder(Layer::Main, job.plan.main, (854, 480), 480, 1, 8)
            .unwrap();
        let started = Instant::now();
        let mut got = Vec::new();
        let mut asked = None;
        while got.len() < 60 {
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "{} packets",
                got.len()
            );
            let data = frames.next().unwrap();
            let n = got.len() as u64;
            let tick = (started.elapsed().as_micros() as u64 * 2) & !1;
            let key = n >= 30 && asked.is_none();
            if key {
                asked = Some(tick / 2);
            }
            encoder.slot.put(tick | u64::from(key), data);
            while let Ok(t) = packets.try_recv() {
                got.push(t.encoded);
            }
        }
        assert!(got[0].keyframe, "the first picture is a keyframe");
        // Only the first and the one asked for: a mark read on the wrong
        // tick would key every picture or none.
        let keys: Vec<u64> = got.iter().filter(|e| e.keyframe).map(|e| e.at_us).collect();
        assert_eq!(keys.len(), 2, "{keys:?}");
        // The slot keeps only the newest picture, and a marked one that is
        // replaced before the encoder takes it hands its mark on. So the
        // key is the first picture encoded at or after the ask: the one
        // asked for, or under load a later one, never an earlier one.
        let asked = asked.unwrap();
        let next = got.iter().map(|e| e.at_us).find(|&at| at >= asked);
        assert_eq!(Some(keys[1]), next, "asked at {asked}");
        assert!(got.windows(2).all(|w| w[0].at_us < w[1].at_us));
        // VP8's keyframe header carries the size.
        let key = &got[0].data;
        assert_eq!(&key[3..6], &[0x9d, 0x01, 0x2a]);
        assert_eq!(u16::from_le_bytes([key[6], key[7]]) & 0x3fff, 854);
        permit.stop();
    }

    /// The size in a VP8 or VP9 keyframe.
    fn size(codec: Codec, key: &[u8]) -> (u32, u32) {
        match codec {
            Codec::Vp8 => (
                u32::from(u16::from_le_bytes([key[6], key[7]]) & 0x3fff),
                u32::from(u16::from_le_bytes([key[8], key[9]]) & 0x3fff),
            ),
            // Profile 0: two bytes of flags, the sync code, then 3 bits of
            // colour space and the range bit, then 16-bit sizes minus one.
            _ => {
                let bits = |from: usize, n: usize| {
                    (from..from + n).fold(0u32, |v, b| {
                        v << 1 | u32::from(key[b / 8] >> (7 - b % 8) & 1)
                    })
                };
                let start = 8 + 24 + 4;
                (bits(start, 16) + 1, bits(start + 16, 16) + 1)
            }
        }
    }

    fn follow(
        capture: &mut Capture,
        until: Duration,
        mut done: impl FnMut(&Encoded) -> bool,
    ) -> Vec<Encoded> {
        let started = Instant::now();
        let mut seen = Vec::new();
        loop {
            assert_eq!(capture.failure(), None);
            assert!(started.elapsed() < until, "{} packets", seen.len());
            for packet in capture.packets() {
                let stop = done(&packet);
                seen.push(packet);
                if stop {
                    return seen;
                }
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// The whole path on FFmpeg's test pictures: two layers at their sizes
    /// and rates, a keyframe on request, a bandwidth step and a new preset.
    #[test]
    #[ignore = "needs FFmpeg"]
    fn a_capture_sends_both_layers_and_follows_requests() {
        if !bundled() {
            return;
        }
        let permit = Arc::new(Permit::publish(false));
        let plan = Plan {
            main: profile::preset(Source::Camera, 0),
            thumb: Some(profile::thumb(Source::Camera)),
            codec: Codec::Vp8,
        };
        let input = Input::Lavfi(vec!["testsrc2=s=1920x1080:r=30".into()]);
        let epoch = Instant::now();
        let mut capture = Capture::with_input(
            Source::Camera,
            permit.clone(),
            None,
            input,
            plan,
            epoch,
            false,
        )
        .unwrap();
        assert!(capture.preview().is_none());
        // Each layer's pictures keep the call's time through restarts.
        let mut times: Vec<(Layer, u64)> = Vec::new();
        let mut timed = |seen: &[Encoded]| {
            times.extend(seen.iter().map(|e| (e.layer, e.at_us)));
            let now = epoch.elapsed().as_micros() as u64;
            let last = seen.last().unwrap().at_us;
            assert!(last <= now && now - last < 1_500_000, "{last} µs at {now}");
        };
        // Three seconds of both layers, and the rate the source kept after
        // the first second, past FFmpeg's initial burst under -re.
        let shared = capture.shared.clone();
        let counts = || {
            let handed = shared.handed[Layer::Main.index()].load(Ordering::Relaxed);
            (shared.pictures.load(Ordering::Relaxed), handed)
        };
        let started = Instant::now();
        let mut mark = None;
        let seen = follow(&mut capture, Duration::from_secs(20), |_| {
            if mark.is_none() && started.elapsed() > Duration::from_secs(1) {
                mark = Some((Instant::now(), counts()));
            }
            started.elapsed() > Duration::from_secs(3)
        });
        let (at, from) = mark.unwrap();
        let (span, to) = (at.elapsed().as_secs_f64(), counts());
        let source = (to.0 - from.0) as f64 / span;
        let handed = (to.1 - from.1) as f64 / span;
        timed(&seen);
        let main: Vec<&Encoded> = seen.iter().filter(|e| e.layer == Layer::Main).collect();
        let thumb: Vec<&Encoded> = seen.iter().filter(|e| e.layer == Layer::Thumb).collect();
        assert!(main[0].keyframe && thumb[0].keyframe);
        for layer in [&main, &thumb] {
            assert_eq!(layer.iter().filter(|e| e.keyframe).count(), 1);
        }
        assert!(main.iter().chain(&thumb).all(|e| e.simulcast));
        assert_eq!(size(Codec::Vp8, &main[0].data), (1280, 720));
        assert_eq!(size(Codec::Vp8, &thumb[0].data), (320, 180));
        let rate = |l: &[&Encoded]| {
            let span = (l[l.len() - 1].at_us - l[0].at_us) as f64 / 1e6;
            (l.len() - 1) as f64 / span
        };
        // Sent and handed are counted alike, from the first picture on: the
        // rates above are those after the first second alone.
        let (sent, given) = (main.len() as u64, to.1);
        let rates = format!(
            "main {:.1} fps, {sent} of {given} handed; thumb {:.1}; after a second source {source:.1}, handed {handed:.1}",
            rate(&main),
            rate(&thumb)
        );
        // The pump hands the main layer every picture of this source; a
        // gate that thinned it would hand about half.
        // the_pump_keeps_a_layers_rate_through_jitter checks the gate
        // exactly. What the encoder sends of them depends on the machine:
        // starved of the processor it skips pictures, as it should, down
        // to 10 of 30 a second on four cores shared with a build. So what is
        // sent is held only to never being more than was handed and to moving
        // at all, and the thumb, cheap to encode, to its 15.
        let (share, slowest) = if BURSTS { (0.2, 5.) } else { (0.85, 12.) };
        assert!(handed > source * share && handed < source * 1.05, "{rates}");
        assert!(rate(&main) > 5. && sent <= given, "{rates}");
        assert!((slowest..17.).contains(&rate(&thumb)), "{rates}");
        let bits = |l: &[&Encoded]| {
            let span = (l[l.len() - 1].at_us - l[0].at_us) as f64 / 1e6;
            l.iter().map(|e| e.data.len() * 8).sum::<usize>() as f64 / span
        };
        eprintln!(
            "{rates}; main {:.0} kb/s, thumb {:.0} kb/s",
            bits(&main) / 1e3,
            bits(&thumb) / 1e3
        );
        assert!(bits(&main) < 1.5e6 * 1.5, "main {}", bits(&main));
        // A keyframe on request comes from the running encoder.
        let picture = capture.preview().or_else(|| {
            thread::sleep(Duration::from_millis(200));
            capture.preview()
        });
        let picture = picture.expect("a preview while asked for");
        assert_eq!((picture.width(), picture.height()), (1280, 720));
        let asked = Instant::now();
        capture.request_keyframe(Some(Layer::Main));
        let seen = follow(&mut capture, Duration::from_secs(2), |e| {
            e.layer == Layer::Main && e.keyframe
        });
        timed(&seen);
        eprintln!("keyframe on request after {:?}", asked.elapsed());
        assert!(
            seen.iter().all(|e| e.layer == Layer::Main || !e.keyframe),
            "the thumb was not asked"
        );
        // A bandwidth step restarts the layer smaller.
        capture.limit(
            Layer::Main,
            Limit {
                max_height: Some(360),
                max_bitrate: Some(400_000),
                ..Limit::default()
            },
        );
        let seen = follow(&mut capture, Duration::from_secs(5), |e| {
            e.layer == Layer::Main && e.keyframe && size(Codec::Vp8, &e.data) == (640, 360)
        });
        timed(&seen);
        // A paused layer sends nothing more.
        capture.limit(
            Layer::Thumb,
            Limit {
                paused: true,
                ..Limit::default()
            },
        );
        thread::sleep(Duration::from_millis(300));
        capture.packets();
        let seen = follow(&mut capture, Duration::from_secs(5), {
            let started = Instant::now();
            move |_| started.elapsed() > Duration::from_secs(1)
        });
        timed(&seen);
        assert!(seen.iter().all(|e| e.layer == Layer::Main));
        // A lower preset, here without simulcast, needs nothing else of the
        // camera, and a higher one opens it anew.
        let producer = || match &permit.children.lock().unwrap().producer {
            Some(Producer::Program(child)) => child.id(),
            _ => panic!("no producer"),
        };
        let first = producer();
        capture.limit(Layer::Main, Limit::default());
        for (preset, wanted, same) in [(1, (854, 480), true), (2, (1920, 1080), false)] {
            capture.retune(Plan {
                main: profile::preset(Source::Camera, preset),
                thumb: None,
                codec: Codec::Vp8,
            });
            let seen = follow(&mut capture, Duration::from_secs(10), |e| {
                e.keyframe && size(Codec::Vp8, &e.data) == wanted
            });
            timed(&seen);
            assert!(!seen.last().unwrap().simulcast);
            assert_eq!(producer() == first, same);
        }
        for layer in [Layer::Main, Layer::Thumb] {
            let mine: Vec<u64> = times.iter().filter(|t| t.0 == layer).map(|t| t.1).collect();
            assert!(mine.windows(2).all(|w| w[0] < w[1]), "{layer:?} {mine:?}");
        }
        permit.stop();
        assert!(capture.ended());
        let started = Instant::now();
        while !permit.children.lock().unwrap().encoders.is_empty() {
            assert!(started.elapsed() < Duration::from_secs(2));
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// VP9 for screens: the same path, with its own keyframe test.
    #[test]
    #[ignore = "needs FFmpeg"]
    fn a_screen_sends_vp9_capped_by_height() {
        if !bundled() {
            return;
        }
        let permit = Arc::new(Permit::publish(false));
        let plan = Plan {
            main: profile::preset(Source::Screen, 1),
            thumb: None,
            codec: profile::codec(Source::Screen, false),
        };
        assert_eq!(plan.codec, Codec::Vp9);
        let input = Input::Lavfi(vec!["testsrc2=s=2560x1080:r=15".into()]);
        let mut capture = Capture::with_input(
            Source::Screen,
            permit.clone(),
            None,
            input,
            plan,
            Instant::now(),
            false,
        )
        .unwrap();
        let seen = follow(&mut capture, Duration::from_secs(20), |e| e.keyframe);
        let key = seen.last().unwrap();
        assert_eq!(key.codec, Codec::Vp9);
        assert_eq!(size(Codec::Vp9, &key.data), (1706, 720));
        capture.request_keyframe(None);
        let seen = follow(&mut capture, Duration::from_secs(3), |e| e.keyframe);
        assert!(seen.len() > 1, "a delta frame before the asked keyframe");
        permit.stop();
    }

    /// How long after it was taken a picture of a screen shared at 60 a
    /// second goes out: taken once it is encoded, and at a tick of 20 ms.
    #[tokio::test]
    #[ignore = "needs FFmpeg"]
    async fn a_picture_goes_out_once_it_is_encoded() {
        if !bundled() {
            return;
        }
        let permit = Arc::new(Permit::publish(false));
        let plan = Plan {
            main: Profile {
                fps: 60,
                ..profile::preset(Source::Screen, 1)
            },
            thumb: None,
            codec: Codec::Vp9,
        };
        let input = Input::Lavfi(vec!["testsrc2=s=1280x720:r=60".into()]);
        let source = Source::Screen;
        let epoch = Instant::now();
        let mut capture =
            Capture::with_input(source, permit.clone(), None, input, plan, epoch, false).unwrap();
        let ms = |t: Duration| t.as_secs_f64() * 1000.;
        let (mut at_once, mut at_tick) = (vec![], vec![]);
        while at_once.len() < 240 && epoch.elapsed() < Duration::from_secs(20) {
            let waited = tokio::time::timeout(Duration::from_secs(5), capture.encoded()).await;
            assert!(waited.is_ok(), "no picture");
            let now = epoch.elapsed();
            for packet in capture.packets() {
                let taken = Duration::from_micros(packet.at_us);
                at_once.push(ms(now - taken));
                at_tick.push((ms(now) / 20.).ceil() * 20. - ms(taken));
            }
        }
        permit.stop();
        let [once, tick] = [at_once, at_tick].map(|mut waits| {
            // The encoder starts with a key frame.
            waits.drain(..60);
            waits.sort_by(f64::total_cmp);
            [50, 95].map(|p| waits[p * (waits.len() - 1) / 100])
        });
        eprintln!(
            "from taken to sent, p50 and p95 in ms: {once:.1?} once encoded, {tick:.1?} at the tick"
        );
        assert!(once[0] <= tick[0], "{once:?} {tick:?}");
    }

    /// ScreenCaptureKit hands its pictures over on a thread of its own,
    /// which may go on for a moment after a stop. Nothing it gives then is
    /// read or sent: the stop comes before a code shows on the screen.
    #[test]
    #[ignore = "needs FFmpeg"]
    fn a_share_sends_nothing_handed_over_after_its_stop() {
        if !bundled() {
            return;
        }
        let permit = Arc::new(Permit::publish(false));
        let plan = Plan {
            main: profile::preset(Source::Screen, 1),
            thumb: None,
            codec: Codec::Vp8,
        };
        let feed = Arc::<feed::Feed>::default();
        let input = Input::Handed(feed.clone());
        let epoch = Instant::now();
        let mut capture = Capture::with_input(
            Source::Screen,
            permit.clone(),
            None,
            input,
            plan,
            epoch,
            false,
        )
        .unwrap();
        let read = Arc::new(AtomicU64::new(0));
        let over = Arc::new(AtomicBool::new(false));
        let system = thread::spawn({
            let (read, over) = (read.clone(), over.clone());
            move || {
                let grey: Arc<[u8]> = vec![128; i420_size(320, 180)].into();
                while !over.load(Ordering::Acquire) {
                    feed.put(|| {
                        read.fetch_add(1, Ordering::AcqRel);
                        Some(feed::Raw {
                            data: grey.clone(),
                            width: 320,
                            height: 180,
                        })
                    });
                    thread::sleep(Duration::from_millis(5));
                }
            }
        });
        let seen = follow(&mut capture, Duration::from_secs(20), |e| e.keyframe);
        assert_eq!(size(Codec::Vp8, &seen.last().unwrap().data), (320, 180));
        permit.stop();
        let (before, stopped) = (read.load(Ordering::Acquire), epoch.elapsed());
        thread::sleep(Duration::from_millis(400));
        over.store(true, Ordering::Release);
        system.join().unwrap();
        assert!(capture.ended() && capture.failure().is_none());
        // One may have been on its way in as the stop came.
        assert!(read.load(Ordering::Acquire) <= before + 1);
        for late in capture.packets() {
            assert!(u128::from(late.at_us) <= stopped.as_micros());
        }
    }

    /// A system that hands its pictures over itself: the camera in use goes on
    /// until the other shows something, one given up is let go of, and a stop
    /// ends both.
    #[test]
    #[ignore = "needs FFmpeg"]
    fn a_camera_of_the_systems_goes_on_until_the_other_shows_something() {
        if !bundled() {
            return;
        }
        let permit = Arc::new(Permit::preview());
        let plan = Plan {
            main: profile::preset(Source::Camera, 0),
            thumb: None,
            codec: Codec::Vp8,
        };
        let [one, dark, two, late] = [(); 4].map(|()| Arc::<feed::Feed>::default());
        let input = Input::Handed(one.clone());
        let start = Instant::now();
        let mut capture = Capture::with_input(
            Source::Camera,
            permit.clone(),
            None,
            input,
            plan,
            start,
            true,
        )
        .unwrap();
        // Hands pictures over from cameras, told apart by their width, until
        // `done`.
        fn until(
            capture: &mut Capture,
            cameras: &[(&feed::Feed, u32)],
            done: impl Fn(&mut Capture) -> bool,
        ) {
            let since = Instant::now();
            while !done(capture) {
                assert_eq!(capture.failure(), None);
                assert!(since.elapsed() < Duration::from_secs(10));
                for (feed, width) in cameras {
                    let data = vec![128; i420_size(*width, 180)].into();
                    let raw = feed::Raw {
                        data,
                        width: *width,
                        height: 180,
                    };
                    feed.put(|| Some(raw));
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
        let shows = |width| move |c: &mut Capture| c.preview().is_some_and(|p| p.width() == width);
        let choose = |c: &Capture, feed: &Arc<feed::Feed>| {
            let order = Order::Camera(Input::Handed(feed.clone()));
            c.orders.send(order).unwrap();
        };
        let beside = |c: &mut Capture| c.process.0.children.lock().unwrap().beside.is_some();
        until(&mut capture, &[(&one, 320)], shows(320));
        // One that shows nothing yet gives way to one chosen after it, and
        // the one in use goes on beside both.
        choose(&capture, &dark);
        until(&mut capture, &[(&one, 320)], beside);
        assert!(!one.ended() && !dark.ended());
        choose(&capture, &two);
        until(&mut capture, &[(&one, 320)], |_| dark.ended());
        assert!(!one.ended() && !two.ended());
        let both = [(&*one, 320), (&*two, 240)];
        until(&mut capture, &both, |c| c.changed() == Some(Ok(())));
        assert!(one.ended() && !two.ended());
        until(&mut capture, &[(&two, 240)], shows(240));
        // A stop ends the one in use and the one on its way.
        choose(&capture, &late);
        until(&mut capture, &[(&two, 240)], beside);
        permit.stop();
        assert!(two.ended() && late.ended());
    }

    /// A preview permit shows pictures and never starts an encoder.
    #[test]
    #[ignore = "needs FFmpeg"]
    fn a_preview_shows_pictures_and_never_encodes() {
        if !bundled() {
            return;
        }
        let permit = Arc::new(Permit::preview());
        let plan = Plan {
            main: profile::preset(Source::Camera, 1),
            thumb: None,
            codec: Codec::Vp8,
        };
        let input = Input::Lavfi(vec!["testsrc2=s=640x360:r=24".into()]);
        let mut capture = Capture::with_input(
            Source::Camera,
            permit.clone(),
            None,
            input,
            plan,
            Instant::now(),
            false,
        )
        .unwrap();
        let started = Instant::now();
        let picture = loop {
            assert!(started.elapsed() < Duration::from_secs(10));
            assert_eq!(capture.failure(), None);
            if let Some(picture) = capture.preview() {
                break picture;
            }
            thread::sleep(Duration::from_millis(20));
        };
        assert_eq!((picture.width(), picture.height()), (640, 360));
        thread::sleep(Duration::from_millis(300));
        assert!(capture.packets().is_empty());
        assert!(permit.children.lock().unwrap().encoders.is_empty());
        permit.stop();
    }
}
