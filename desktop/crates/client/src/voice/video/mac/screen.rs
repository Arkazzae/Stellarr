//! Screens and windows through ScreenCaptureKit, and what the Mac plays.
//! The system lists them, scales and converts them, and gives a picture
//! when something changed. It ends a stream itself when its window or
//! display goes or the person stops it from the menu bar: a stop of ours,
//! not a failure.
use super::*;
use objc2_app_kit::NSScreen;
use objc2_core_graphics::{
    CGDirectDisplayID, CGDisplayBounds, CGDisplayCopyDisplayMode, CGDisplayMode, CGError,
    CGGetActiveDisplayList, CGMainDisplayID, CGPreflightScreenCaptureAccess,
    CGRectMakeWithDictionaryRepresentation, CGRequestScreenCaptureAccess,
    CGWindowListCopyWindowInfo, CGWindowListOption, kCGColorSpaceSRGB,
    kCGDisplayStreamYCbCrMatrix_ITU_R_601_4, kCGNullWindowID, kCGWindowBounds, kCGWindowLayer,
    kCGWindowName, kCGWindowNumber, kCGWindowOwnerName, kCGWindowOwnerPID,
};
use objc2_foundation::ns_string;
use objc2_screen_capture_kit::{
    SCContentFilter, SCFrameStatus, SCShareableContent, SCStream, SCStreamConfiguration,
    SCStreamDelegate, SCStreamFrameInfo, SCStreamFrameInfoContentRect,
    SCStreamFrameInfoContentScale, SCStreamFrameInfoScaleFactor, SCStreamFrameInfoStatus,
    SCStreamOutput, SCStreamOutputType,
};

/// How long the system may take to list what can be shared, and to start.
const ANSWER: Duration = Duration::from_secs(8);
/// The smallest side of a window worth sharing: below it lie the specks
/// some apps keep on the screen.
const SPECK: f64 = 50.;

/// Whether the person lets the app record the screen. Where they were never
/// asked the system asks them now, and what they allow holds only from the
/// app's next start.
pub(in crate::voice) fn allowed() -> bool {
    CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess()
}

/// Opens the system's settings where the person allows it.
pub(in crate::voice) fn open_settings() {
    const PANE: &str =
        "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";
    let _ = thread::Builder::new().spawn(|| {
        let _ = Command::new("/usr/bin/open")
            .arg(PANE)
            .stdin(Stdio::null())
            .status();
    });
}

/// The displays, then the windows from front to back, as the question before
/// a share offers them.
pub(in crate::voice) fn list(into: &mut Vec<Screen>) {
    autoreleasepool(|_| {
        let known = names();
        for (at, id) in displays().into_iter().enumerate() {
            let name = known.iter().find(|(d, _)| *d == id);
            let name = name.map(|(_, name)| name.clone()).unwrap_or_else(|| {
                format!("{} {}", crate::tr!("Ekran", "Screen", "Bildschirm"), at + 1)
            });
            into.push(Screen::Display { id, name });
        }
        windows(into);
    });
}

fn displays() -> Vec<CGDirectDisplayID> {
    let (mut ids, mut count) = ([0; 16], 0);
    // SAFETY: the list has room for as many as it says.
    let told = unsafe { CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) };
    if told != CGError::Success {
        return vec![];
    }
    ids[..ids.len().min(count as usize)].to_vec()
}

/// The displays' names, which only the main thread may ask for.
fn names() -> Vec<(CGDirectDisplayID, String)> {
    let Some(main) = MainThreadMarker::new() else {
        return vec![];
    };
    let named = |screen: Retained<NSScreen>| {
        let id = screen
            .deviceDescription()
            .objectForKey(ns_string!("NSScreenNumber"))?;
        let id = id.downcast::<NSNumber>().ok()?.as_u32();
        Some((id, screen.localizedName().to_string()))
    };
    NSScreen::screens(main).iter().filter_map(named).collect()
}

/// Other apps' windows on the screen, named by the app and their title.
fn windows(into: &mut Vec<Screen>) {
    let which = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(which, kCGNullWindowID) else {
        return;
    };
    // SAFETY: the system describes each window by such a dictionary.
    let list = unsafe { entries(list) };
    into.extend(list.iter().filter_map(|w| window(&w)).take(128));
}

fn window(entry: &Entry) -> Option<Screen> {
    // SAFETY: the keys are constants of Core Graphics.
    let [id, pid, layer, title, app, bounds] = unsafe {
        [
            kCGWindowNumber,
            kCGWindowOwnerPID,
            kCGWindowLayer,
            kCGWindowName,
            kCGWindowOwnerName,
            kCGWindowBounds,
        ]
    }
    .map(named);
    let pid = number(entry, pid)?.as_u32();
    let bounds = entry.objectForKey(bounds)?;
    let bounds = rect(&bounds)?;
    // The first layer holds apps' windows; menus, the Dock and the like lie
    // on others.
    if pid == std::process::id()
        || number(entry, layer)?.as_i32() != 0
        || bounds.size.width < SPECK
        || bounds.size.height < SPECK
    {
        return None;
    }
    let text = |key| {
        let text = entry.objectForKey(key)?.downcast::<NSString>().ok()?;
        plain(&text.to_string())
    };
    let title = match (text(app), text(title)) {
        (Some(app), Some(title)) if app != title => format!("{app} · {title}"),
        (app, title) => title.or(app)?,
    };
    Some(Screen::Window {
        hwnd: number(entry, id)?.as_usize(),
        pid,
        title,
    })
}

/// An app's name or a window's title on one line, without the marks that
/// turn the direction of the text beside it. None when nothing is left.
fn plain(text: &str) -> Option<String> {
    let turns = |c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let shown: String = text
        .chars()
        .filter(|c| !c.is_control() && !turns(*c))
        .take(512)
        .collect();
    let shown = shown.trim();
    (!shown.is_empty()).then(|| shown.to_owned())
}

fn rect(value: &AnyObject) -> Option<CGRect> {
    let entry = value.downcast_ref::<NSDictionary>()?;
    let mut rect = CGRect::default();
    // SAFETY: NSDictionary and CFDictionary are toll-free bridged, and the
    // call checks what the dictionary holds.
    unsafe {
        let entry = &*std::ptr::from_ref(entry).cast::<CFDictionary>();
        CGRectMakeWithDictionaryRepresentation(Some(entry), &mut rect)
    }
    .then_some(rect)
}

/// How many pixels a display shows in one point.
fn density(id: CGDirectDisplayID) -> f64 {
    let pixels = CGDisplayMode::pixel_width(CGDisplayCopyDisplayMode(id).as_deref());
    let points = CGDisplayBounds(id).size.width;
    if pixels == 0 || points <= 0. {
        return 1.;
    }
    pixels as f64 / points
}

/// Pixels of a side, for a size in points.
fn pixels(points: f64, density: f64) -> u32 {
    (points * density).round().clamp(1., 16_384.) as u32
}

type Heard = Box<dyn Fn(&CMSampleBuffer) + Send + Sync>;
struct Ears {
    take: Heard,
    stopped: Box<dyn Fn() + Send + Sync>,
}

define_class!(
    // SAFETY: NSObject asks nothing of a subclass, and this one is not
    // dropped in a way of its own.
    #[unsafe(super(NSObject))]
    #[name = "StellarrScreenStream"]
    #[ivars = Ears]
    struct Handler;

    unsafe impl NSObjectProtocol for Handler {}

    unsafe impl SCStreamOutput for Handler {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn given(&self, _stream: &SCStream, buffer: &CMSampleBuffer, _kind: SCStreamOutputType) {
            (self.ivars().take)(buffer);
        }
    }

    unsafe impl SCStreamDelegate for Handler {
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _stream: &SCStream, _why: &NSError) {
            (self.ivars().stopped)();
        }
    }
);

/// A stream of the system's under way.
struct Stream {
    stream: Retained<SCStream>,
    /// Neither side is told to hold on to it.
    _handler: Retained<Handler>,
}
impl Stream {
    /// Starts one that hands its buffers to `ears` and waits until it runs.
    fn start(
        filter: &SCContentFilter,
        config: &SCStreamConfiguration,
        kind: SCStreamOutputType,
        ears: Ears,
    ) -> ResultWire<Self> {
        let handler = Handler::alloc().set_ivars(ears);
        // SAFETY: NSObject's own initializer.
        let handler: Retained<Handler> = unsafe { msg_send![super(handler), init] };
        // SAFETY: the handler takes the calls of both protocols on any
        // thread, and outlives the stream.
        let stream = unsafe {
            SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                filter,
                config,
                Some(ProtocolObject::from_ref(&*handler)),
            )
        };
        // SAFETY: as above, on a queue of our own.
        unsafe {
            stream.addStreamOutput_type_sampleHandlerQueue_error(
                ProtocolObject::from_ref(&*handler),
                kind,
                Some(&queue("stellarr.screen")),
            )
        }
        .map_err(|_| ERROR)?;
        let this = Self {
            stream,
            _handler: handler,
        };
        let started = answered(|done| {
            // SAFETY: the system copies the block, which may run anywhere.
            unsafe { this.stream.startCaptureWithCompletionHandler(Some(done)) }
        });
        started.map(|()| this).ok_or(ERROR)
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        autoreleasepool(|_| {
            // Waited for, so that the next one does not meet this one.
            answered(|done| {
                // SAFETY: as at the start. One that never ran or has ended
                // answers with an error.
                unsafe { self.stream.stopCaptureWithCompletionHandler(Some(done)) }
            });
        });
    }
}

/// Waits for the system's answer to a call. None for an error, or for none
/// in time.
fn answered(call: impl FnOnce(&block2::DynBlock<dyn Fn(*mut NSError)>)) -> Option<()> {
    let (tx, rx) = mpsc::channel();
    let done = RcBlock::new(move |error: *mut NSError| {
        let _ = tx.send(error.is_null());
    });
    call(&done);
    rx.recv_timeout(ANSWER).ok()?.then_some(())
}

/// What a share shows: a filter for the system, and its size in pixels.
struct Shown {
    filter: Retained<SCContentFilter>,
    size: (u32, u32),
}

/// Finds a screen or window among what the system lets the app share.
fn find(screen: &Screen) -> Option<Shown> {
    struct Passed(Retained<SCShareableContent>);
    // SAFETY: the system makes the list for the one who asked, and it does
    // not change afterwards; only this thread keeps it.
    unsafe impl Send for Passed {}
    let (tx, rx) = mpsc::channel();
    let told = RcBlock::new(move |content: *mut SCShareableContent, _: *mut NSError| {
        // SAFETY: null, or an object the system holds for the call.
        if let Some(content) = unsafe { Retained::retain(content) } {
            let _ = tx.send(Passed(content));
        }
    });
    // SAFETY: the system copies the block, which may run anywhere.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            true, false, &told,
        );
    }
    drop(told);
    let Passed(content) = rx.recv_timeout(ANSWER).ok()?;
    // SAFETY: properties of the list and what is in it, and filters made of
    // them, all on this thread.
    unsafe {
        let displays = content.displays();
        if let Screen::Window { hwnd, pid, .. } = screen {
            let windows = content.windows();
            let window = windows.iter().find(|w| {
                w.windowID() as usize == *hwnd
                    && w.owningApplication()
                        .is_some_and(|app| app.processID() as u32 == *pid)
            })?;
            let frame = window.frame();
            let middle = (
                frame.origin.x + frame.size.width / 2.,
                frame.origin.y + frame.size.height / 2.,
            );
            let under = displays.iter().find(|d| {
                let d = d.frame();
                (d.origin.x..d.origin.x + d.size.width).contains(&middle.0)
                    && (d.origin.y..d.origin.y + d.size.height).contains(&middle.1)
            });
            let density = under.map_or(1., |d| density(d.displayID()));
            return Some(Shown {
                filter: SCContentFilter::initWithDesktopIndependentWindow(
                    SCContentFilter::alloc(),
                    &window,
                ),
                size: (
                    pixels(frame.size.width, density),
                    pixels(frame.size.height, density),
                ),
            });
        }
        let id = match screen {
            Screen::Display { id, .. } => *id,
            _ => CGMainDisplayID(),
        };
        let display = displays.iter().find(|d| d.displayID() == id)?;
        let (frame, density) = (display.frame(), density(id));
        Some(Shown {
            filter: SCContentFilter::initWithDisplay_excludingWindows(
                SCContentFilter::alloc(),
                &display,
                &NSArray::new(),
            ),
            size: (
                pixels(frame.size.width, density),
                pixels(frame.size.height, density),
            ),
        })
    }
}

/// What a stream says of a picture: whether it is a new one, and the size
/// of what it shows, in the pixels it has on its display.
fn about(buffer: &CMSampleBuffer) -> Option<(bool, Option<(u32, u32)>)> {
    // SAFETY: the buffer is the system's, alive for the whole of its call,
    // and its attachments are dictionaries whose keys are strings.
    let entry = unsafe { entries(buffer.sample_attachments_array(false)?) }.firstObject()?;
    let value = |key: &SCStreamFrameInfo| entry.objectForKey(key);
    let real = |key: &SCStreamFrameInfo| Some(value(key)?.downcast::<NSNumber>().ok()?.as_f64());
    // SAFETY: the keys are constants of ScreenCaptureKit.
    unsafe {
        let status = value(SCStreamFrameInfoStatus)?
            .downcast::<NSNumber>()
            .ok()?;
        let whole = SCFrameStatus(status.as_isize()) == SCFrameStatus::Complete;
        let size = || {
            let shown = value(SCStreamFrameInfoContentRect)?;
            let rect = rect(&shown)?;
            let scale = real(SCStreamFrameInfoContentScale).filter(|s| *s > 0.)?;
            let density = real(SCStreamFrameInfoScaleFactor)? / scale;
            let side = |points: f64| (points > 0.).then(|| pixels(points, density));
            Some((side(rect.size.width)?, side(rect.size.height)?))
        };
        Some((whole, size()))
    }
}

/// A shared screen or window. It follows its window's size once that has
/// stood still for a turn, so that a drag does not restart the encoders at
/// every step.
struct Share {
    stream: Stream,
    config: Retained<SCStreamConfiguration>,
    preset: Profile,
    /// The size told by the newest picture, both sides in one.
    natural: Arc<AtomicU64>,
    seen: (u32, u32),
    taken: (u32, u32),
}
// SAFETY: one thread at a time has it. ScreenCaptureKit takes a stream's calls
// on any thread, and references are counted atomically.
unsafe impl Send for Share {}
fn packed((w, h): (u32, u32)) -> u64 {
    u64::from(w) << 32 | u64::from(h)
}
impl Device for Share {
    fn tend(&mut self) -> bool {
        let natural = self.natural.load(Ordering::Acquire);
        let size = fit(self.preset, ((natural >> 32) as u32, natural as u32));
        let still = std::mem::replace(&mut self.seen, size) == size;
        if still && self.taken != size {
            self.taken = size;
            autoreleasepool(|_| {
                resize(&self.config, size);
                // SAFETY: a stream under way takes a new size at any time.
                unsafe {
                    self.stream
                        .stream
                        .updateConfiguration_completionHandler(&self.config, None);
                }
            });
        }
        true
    }
    fn rests(&self) -> bool {
        true
    }
}
fn resize(config: &SCStreamConfiguration, (width, height): (u32, u32)) {
    // SAFETY: plain properties of an object of this thread's.
    unsafe {
        config.setWidth(width as usize);
        config.setHeight(height as usize);
    }
}

/// Shares a screen or window at a preset, with the pointer.
pub(in crate::voice::video) fn open(
    screen: &Screen,
    preset: Profile,
    permit: &Arc<Permit>,
) -> ResultWire<Fed> {
    let feed = Arc::<Feed>::default();
    permit.hand(&feed, None)?;
    let share = autoreleasepool(|_| {
        let shown = find(screen).ok_or(ERROR)?;
        start(&shown, preset, permit, &feed)
    });
    if share.is_err() {
        permit.end_producer();
    }
    Ok(Fed::new(feed, Box::new(share?)))
}

fn start(
    shown: &Shown,
    preset: Profile,
    permit: &Arc<Permit>,
    feed: &Arc<Feed>,
) -> ResultWire<Share> {
    let taken = fit(preset, shown.size);
    // SAFETY: plain properties of a new object; the names are the system's
    // constants.
    let config = unsafe {
        let config = SCStreamConfiguration::new();
        config.setMinimumFrameInterval(frame(preset.fps));
        config.setPixelFormat(NV12);
        config.setColorSpaceName(kCGColorSpaceSRGB);
        // As VP8 and VP9 receivers read the colours.
        config.setColorMatrix(kCGDisplayStreamYCbCrMatrix_ITU_R_601_4);
        config.setShowsCursor(true);
        config
    };
    resize(&config, taken);
    let natural = Arc::new(AtomicU64::new(packed(shown.size)));
    let (told, into) = (natural.clone(), feed.clone());
    let (stops, ended) = (permit.clone(), feed.clone());
    let ears = Ears {
        take: Box::new(move |buffer| {
            into.put(|| {
                let (whole, size) = about(buffer)?;
                if let Some(size) = size.filter(|_| whole) {
                    told.store(packed(size), Ordering::Release);
                }
                whole.then(|| picture(buffer))?
            });
        }),
        stopped: Box::new(move || {
            // One closed to open another was not stopped by anyone.
            if !ended.ended() {
                stops.stop();
            }
        }),
    };
    let stream = Stream::start(&shown.filter, &config, SCStreamOutputType::Screen, ears)?;
    Ok(Share {
        stream,
        config,
        preset,
        natural,
        seen: taken,
        taken,
    })
}

/// Everything the Mac plays but this app, the call with it: left and right
/// at 48 kHz, handed to `take` until dropped.
pub(in crate::voice) struct Sound {
    _stream: Stream,
}
/// The system gives sound in pieces of 20 ms; this has room for a second.
const PIECE: usize = 2 * 48_000 * size_of::<f32>();

/// Listens to it for a share's sound, and stops the share when the system
/// stops listening.
pub(in crate::voice) fn listen(
    permit: &Arc<Permit>,
    take: impl Fn(&mut dyn Iterator<Item = [f32; 2]>) + Send + Sync + 'static,
) -> ResultWire<Sound> {
    autoreleasepool(|_| {
        // Whatever display it is, the sound is the whole system's.
        let shown = find(&Screen::Desktop).ok_or(ERROR)?;
        // SAFETY: plain properties of a new object.
        let config = unsafe {
            let config = SCStreamConfiguration::new();
            config.setCapturesAudio(true);
            config.setSampleRate(48_000);
            config.setChannelCount(2);
            config.setExcludesCurrentProcessAudio(true);
            // Its pictures go nowhere.
            config.setMinimumFrameInterval(frame(1));
            config
        };
        resize(&config, (2, 2));
        let (heard, stops) = (permit.clone(), permit.clone());
        let ears = Ears {
            take: Box::new(move |buffer| {
                if !heard.revoked() {
                    sound(buffer, &take);
                }
            }),
            stopped: Box::new(move || stops.stop()),
        };
        let _stream = Stream::start(&shown.filter, &config, SCStreamOutputType::Audio, ears)?;
        Ok(Sound { _stream })
    })
}

/// Reads a piece of sound: all of the left, then all of the right.
fn sound(buffer: &CMSampleBuffer, take: &impl Fn(&mut dyn Iterator<Item = [f32; 2]>)) {
    // SAFETY: the buffer is the system's, alive for the whole of its call,
    // and as many bytes are copied as it holds and `bytes` has room for.
    let bytes = unsafe {
        let Some(data) = buffer.data_buffer() else {
            return;
        };
        let mut bytes = vec![0u8; data.data_length().min(PIECE)];
        let Some(to) = std::ptr::NonNull::new(bytes.as_mut_ptr().cast()) else {
            return;
        };
        if data.copy_data_bytes(0, bytes.len(), to) != 0 {
            return;
        }
        bytes
    };
    let (samples, _) = bytes.as_chunks::<4>();
    let (left, right) = samples.split_at(samples.len() / 2);
    let sample = |b: &[u8; 4]| f32::from_ne_bytes(*b);
    let mut pairs = left.iter().zip(right).map(|(l, r)| [sample(l), sample(r)]);
    take(&mut pairs);
}

/// The real thing, on a Mac that lets the tests record its screen.
#[cfg(test)]
mod tests {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::atomic::AtomicU32;

    fn preset() -> Profile {
        profile::preset(Source::Screen, 1)
    }
    fn offered(wanted: impl Fn(&Screen) -> bool) -> Option<Screen> {
        assert!(allowed());
        let mut screens = vec![];
        list(&mut screens);
        screens.into_iter().find(wanted)
    }

    #[test]
    fn names_stay_on_one_line_and_keep_their_direction() {
        assert_eq!(plain(" Notes\n\u{202e}2 "), Some("Notes2".into()));
        assert_eq!(plain("\u{2066}\t \u{2069}"), None);
    }

    #[test]
    #[ignore = "records the Mac's screen"]
    fn a_display_is_shown_until_the_stop() {
        let screen = offered(|s| matches!(s, Screen::Display { .. })).unwrap();
        let permit = Arc::new(Permit::publish(false));
        let mut fed = open(&screen, preset(), &permit).unwrap();
        // A still screen gives its last picture again and again.
        for _ in 0..12 {
            let raw = fed.next().unwrap();
            assert!(raw.height <= preset().height && raw.width > raw.height);
            assert_eq!(raw.data.len(), capture::i420_size(raw.width, raw.height));
        }
        permit.stop();
        assert!(fed.next().is_none());
    }

    #[test]
    #[ignore = "opens the calculator and records its window"]
    fn a_window_is_shown_until_it_closes() {
        let app = "/System/Applications/Calculator.app/Contents/MacOS/Calculator";
        let mut app = Command::new(app).spawn().unwrap();
        let due = Instant::now() + Duration::from_secs(30);
        let screen = loop {
            let its = |s: &Screen| matches!(s, Screen::Window { pid, .. } if *pid == app.id());
            if let Some(screen) = offered(its) {
                break screen;
            }
            assert!(Instant::now() < due, "the window never came");
            thread::sleep(Duration::from_millis(200));
        };
        let permit = Arc::new(Permit::publish(false));
        let mut fed = open(&screen, preset(), &permit).unwrap();
        let raw = fed.next().unwrap();
        assert!(raw.width > 100 && raw.height > 100);
        assert!(!permit.revoked());
        app.kill().unwrap();
        app.wait().unwrap();
        // The system ends the stream, which is a stop and not a failure.
        let due = Instant::now() + Duration::from_secs(10);
        while fed.next().is_some() {
            assert!(Instant::now() < due, "the share outlived its window");
        }
        assert!(permit.revoked());
    }

    /// The loudest sample heard while `play` runs, and how many came.
    fn heard<T>(play: impl FnOnce() -> T) -> (f32, u32) {
        let permit = Arc::new(Permit::publish(true));
        let (peak, pairs) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
        let (loudest, count) = (peak.clone(), pairs.clone());
        let sound = listen(&permit, move |given| {
            for [left, right] in given {
                count.fetch_add(1, Ordering::AcqRel);
                // Positive floats order as their bits do.
                let level = left.abs().max(right.abs());
                loudest.fetch_max(level.to_bits(), Ordering::AcqRel);
            }
        })
        .unwrap();
        let played = play();
        thread::sleep(Duration::from_secs(2));
        drop((played, sound));
        let count = pairs.load(Ordering::Acquire);
        thread::sleep(Duration::from_millis(200));
        assert_eq!(pairs.load(Ordering::Acquire), count, "heard after its end");
        (f32::from_bits(peak.load(Ordering::Acquire)), count)
    }

    #[test]
    #[ignore = "plays a tone and listens to what the Mac plays"]
    fn a_share_hears_other_apps_and_not_this_one() {
        let tone = |at: u32| (at as f32 * 0.06).sin() * 0.3;
        // Another program plays it from a file.
        let file = env::temp_dir().join(format!("stellarr-tone-{}.wav", std::process::id()));
        let samples = (0..144_000).flat_map(|at| ((tone(at) * 32_767.) as i16).to_le_bytes());
        let mut wav = b"RIFF\x24\x65\x04\x00WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        wav.extend(48_000u32.to_le_bytes());
        wav.extend(96_000u32.to_le_bytes());
        wav.extend(b"\x02\0\x10\0data\x00\x65\x04\x00");
        wav.extend(samples);
        std::fs::write(&file, wav).unwrap();
        let (peak, pairs) = heard(|| {
            let mut player = Command::new("/usr/bin/afplay");
            player.arg(&file).status().unwrap()
        });
        std::fs::remove_file(&file).unwrap();
        assert!(peak > 0.05, "another app: {peak}");
        assert!(pairs > 48_000, "{pairs} samples");

        // This one plays it as it plays a call.
        let speaker = cpal::default_host().default_output_device().unwrap();
        let config: cpal::StreamConfig = speaker.default_output_config().unwrap().into();
        let channels = usize::from(config.channels);
        let (played, mut at) = (Arc::new(AtomicU32::new(0)), 0);
        let count = played.clone();
        let (peak, pairs) = heard(|| {
            let fill = move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                for frame in out.chunks_mut(channels) {
                    frame.fill(tone(at));
                    at += 1;
                }
                count.store(at, Ordering::Release);
            };
            let stream = speaker.build_output_stream(&config, fill, |_| {}, None);
            let stream = stream.unwrap();
            stream.play().unwrap();
            stream
        });
        assert!(played.load(Ordering::Acquire) > 48_000);
        assert!(peak < 0.001, "this app: {peak}");
        assert!(pairs > 48_000, "{pairs} samples");
    }
}
