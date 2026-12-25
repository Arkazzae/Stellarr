//! A package page, which the engine renders in a helper process beside the
//! app: what the web client's `ActivityFrame` shows, with the host page
//! framing the activity. The body only shows the helper's picture and
//! passes input on; a pump thread owns the helper (`pump`), and what the
//! page asks of the room goes to the room task through `Caller`, so the
//! account's session never enters the engine. Where no engine is installed
//! a page says it cannot run here.
//!
//! A video provider's player (`PageBody::player`) is such a page too, with
//! no room to ask, no device and no downloads; `chat_ops/players.rs` keeps
//! it in its message's card.
use super::body::{Ask, Body, Dock, Tab};
use super::*;
use devices::Devices;
pub(in crate::chat_ops) use pump::Failure;
use pump::{Note, Run, Size, Waker};
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use stellarr_client::chat_ops::activities::{
    CERTIFICATE, Caller, Device, DockState, Lease, Page, Tile, shell_push, volume_push,
};
use stellarr_client::voice::level::Meter;
use stellarr_client::voice::{Cameras, Picture, Shot, Showcase};
use stellarr_engine::wire::{Button, Pass, Pointer, Touch, modifiers};
use stellarr_engine::{Open, ToHelper};
use stellarr_ui::input::RawKey;
use stellarr_ui::paint::Fit;

#[cfg(test)]
mod device_tests;
mod devices;
#[cfg(test)]
mod keyboard_tests;
mod keys;
mod pump;
#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod real;
mod scene;
mod setup;
#[cfg(test)]
pub(in crate::chat_ops) mod stand_in;
#[cfg(test)]
mod tests;
mod told;

pub(crate) use setup::Setup;

/// The most pixels a picture has; a bigger box gets a smaller picture,
/// stretched. Three quarters of the pictures one frame of the app may
/// draw, so the rest of the screen keeps room for its own. Two pages on
/// the screen share it.
const AREA: f64 = 2048.0 * 1536.0;
/// How long the full-screen dock shows when the page asks to see it, and
/// how long it then waits before it may ask again, as on the web.
const PEEK: Duration = Duration::from_millis(2500);
const PEEK_GAP: Duration = Duration::from_secs(10);
/// Presses this close in time and place count up to a double click.
const CLICK: Duration = Duration::from_millis(500);
const CLICK_PX: i32 = 4;
/// As many fingers as a page can have at once.
const FINGERS: u8 = 10;
/// The box a page starts in when the app has not given it one.
const FIRST: (u32, u32) = (960, 540);
const BACKDROP: Color = rgb(12, 12, 16);
/// The corners of a camera's place, as the web's host rounds them.
const TILE_RADIUS: u32 = 8;
/// What a page copies reaches the system's clipboard, and what a player
/// opens their browser, only this soon after the person last used it.
const COPY_AFTER_INPUT: Duration = Duration::from_secs(5);

/// What a release declares to have every key in full screen.
const KEYBOARD: &str = "input.keyboardLock";

/// Tells the host page to hand the keyboard to the activity's frame.
const KEYS_PUSH: &str = r#"{"keys":true}"#;

/// The system's pointer for the page's `requestPointerLock`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Lock {
    #[default]
    Free,
    /// The page asked; the app has not answered.
    Asked,
    /// The app keeps the pointer and hands its motion on.
    Held,
}

/// What the pages of a scene share: the engine beside the app, if it is
/// installed, and how a page wakes the app's loop.
#[derive(Clone, Default)]
pub(crate) struct Pages {
    pub(super) setup: Option<Arc<Setup>>,
    pub(super) wake: Option<Waker>,
}

/// The pixels a page on this box asks for.
pub(super) fn asked(area: Rect, scale: f32) -> f64 {
    let scale = f64::from(scale);
    f64::from(area.width) * f64::from(area.height) * scale * scale
}
/// The most pixels each of two pages' pictures has, by what they ask for:
/// `AREA` while they fit in it together or one asks for none, else what the
/// other leaves of it, and half at least. Counted in eighths, so that sizing
/// the window of one does not draw the other anew at every step.
pub(super) fn shares([a, b]: [f64; 2]) -> [f64; 2] {
    if a + b <= AREA || a.min(b) <= 0. {
        return [AREA; 2];
    }
    let beside = |other: f64| AREA * (1. - (other / AREA * 8.).ceil().min(4.) / 8.);
    [beside(b), beside(a)]
}

/// The picture the helper paints for a box of logical pixels on a display
/// of this scale: the box at the display's own pixels, so the page is as
/// sharp as the app around it. Past 2048 a side or `AREA` in all the
/// picture is smaller, at a matching scale, and the page's own box stays
/// the same.
pub(super) fn picture_size(width: u32, height: u32, scale: f32) -> Size {
    picture_within(width, height, scale, AREA)
}
/// [picture_size] with at most `area` pixels in all.
fn picture_within(width: u32, height: u32, scale: f32, area: f64) -> Size {
    let (width, height) = (width.max(1), height.max(1));
    let (w, h) = (f64::from(width), f64::from(height));
    let scale = if scale.is_finite() && scale > 0.0 {
        f64::from(scale)
    } else {
        1.0
    };
    let most = f64::from(setup::MOST);
    let k = scale
        .min(most / w)
        .min(most / h)
        .min((area / (w * h)).sqrt());
    // Whole pixels, never past the limits; the scale follows the width.
    let pw = ((w * k + 1e-6).floor() as u32).clamp(1, setup::MOST);
    let k = f64::from(pw) / w;
    let ph = ((h * k + 1e-6).floor() as u32).clamp(1, setup::MOST);
    (pw, ph, k as f32)
}

/// The picture for a box placed at `area`, of at most `share` pixels.
/// Within those it is the size the box's edges snap to on the display, a
/// pixel more than [picture_size] gives at some places, so the picture
/// lands one to one on the display's pixels rather than stretched by a
/// column or a row.
pub(super) fn placed_size(area: Rect, scale: f32, share: f64) -> Size {
    let device = stellarr_ui::paint::device_rect(area, scale);
    let (dw, dh) = (device.width.max(1), device.height.max(1));
    let fits = dw <= setup::MOST && dh <= setup::MOST && f64::from(dw) * f64::from(dh) <= share;
    if !fits || area.width == 0 || area.height == 0 {
        return picture_within(area.width, area.height, scale, share);
    }
    (dw, dh, dw as f32 / area.width as f32)
}

/// Where a place with these edges lies while the page fills `area`.
pub(super) fn tile_box(area: Rect, edges: [f32; 4]) -> Rect {
    let x = |at: f32| area.x + (at * area.width as f32).round() as i32;
    let y = |at: f32| area.y + (at * area.height as f32).round() as i32;
    let [left, top, right, bottom] = edges;
    let (left, top) = (x(left), y(top));
    Rect::new(
        left,
        top,
        (x(right) - left).max(0) as u32,
        (y(bottom) - top).max(0) as u32,
    )
}

/// Why a page does not run in this app.
fn unavailable() -> &'static str {
    language::worker_message(Support::Page.reason())
}

/// A finger on the page: the window's name for it, the number the page's
/// engine has it by, and where the engine was last told it is.
struct Finger {
    id: u64,
    number: u8,
    at: (f32, f32),
}

pub(in crate::chat_ops) struct PageBody {
    page: Page,
    /// It shows a video provider's player and not an activity.
    player: bool,
    title: String,
    caller: Option<Caller>,
    pages: Pages,
    run: Option<Run>,
    /// The picture the helper was last told to paint, the box it is for and
    /// the most pixels it may have.
    size: Size,
    at: Option<(Rect, f32)>,
    share: f64,
    /// The app placed the page, so its helper may start.
    placed: bool,
    /// A reload: the helper starts again with the room's next load.
    waiting: bool,
    shown: bool,
    seen: bool,
    volume: f32,
    dock: Dock,
    /// What the page was last told of the dock and the keyboard.
    pushed: Option<(DockState, bool)>,
    /// The page loaded since its helper started.
    loaded: bool,
    focused: bool,
    composing: bool,
    /// Keys come raw since the page took the keyboard: what a press means
    /// is only what it types.
    raw: bool,
    /// Keys the page was sent down and not yet up.
    down: Vec<RawKey>,
    /// The helper was told the pointer is over the page.
    inside: bool,
    /// The press the page holds, by its click count.
    pressed: Option<u32>,
    /// The last press: when, where on screen and its click count.
    click: Option<(Instant, (i32, i32), u32)>,
    /// Where the helper was last told the pointer is.
    last: (i32, i32),
    /// The pointer is a finger, and the fingers that are on the page.
    finger: bool,
    fingers: Vec<Finger>,
    /// When the page last brought the dock up.
    peeked: Option<Instant>,
    lock: Lock,
    /// The page is in its own full screen; the app was asked to put the
    /// activity in full screen for it, and did.
    page_full: bool,
    asked_full: bool,
    made_full: bool,
    /// When the person last pressed, scrolled or typed in the page.
    used: Option<Instant>,
    asks: Vec<Ask>,
    devices: Devices,
    /// The meter whose level the page hears.
    meter: Option<Arc<Meter>>,
    /// Every place the page has for a camera now, the last one on top.
    tiles: Vec<Tile>,
    /// The pictures for them, and how far your own camera is.
    showcase: Arc<Showcase>,
    /// The seat the cameras of a call's activity come by.
    lease: Option<Lease>,
    me: String,
    /// What the page hears of its camera once the camera is closed.
    parting: Option<String>,
}

impl PageBody {
    pub(super) fn new(page: Page, handle: &Handle, pages: &Pages) -> PageBody {
        PageBody {
            caller: handle.caller(),
            lease: handle.lease(),
            ..Self::bare(page, handle.title.clone(), pages)
        }
    }

    /// The player at `src`, framed by a page at the instance's `origin`.
    pub(in crate::chat_ops) fn player(
        origin: String,
        src: String,
        title: String,
        pages: &Pages,
    ) -> PageBody {
        let page = Page {
            src,
            cookie: None,
            origin,
            permissions: vec![],
            embed_hosts: vec![],
            load: 0,
            files: false,
            gifs: false,
            giphy: false,
        };
        PageBody {
            player: true,
            ..Self::bare(page, title, pages)
        }
    }

    /// A page with nobody to ask.
    fn bare(page: Page, title: String, pages: &Pages) -> PageBody {
        let wake = pages.wake.clone();
        PageBody {
            page,
            player: false,
            title,
            caller: None,
            pages: pages.clone(),
            run: None,
            size: picture_size(FIRST.0, FIRST.1, 1.0),
            at: None,
            share: AREA,
            placed: false,
            waiting: false,
            shown: true,
            seen: true,
            volume: 1.0,
            dock: Dock::default(),
            pushed: None,
            loaded: false,
            focused: false,
            composing: false,
            raw: false,
            down: vec![],
            inside: false,
            pressed: None,
            click: None,
            last: (0, 0),
            finger: false,
            fingers: vec![],
            peeked: None,
            lock: Lock::Free,
            page_full: false,
            asked_full: false,
            made_full: false,
            used: None,
            asks: vec![],
            devices: Devices::default(),
            meter: None,
            tiles: vec![],
            showcase: Showcase::new(move || {
                if let Some(wake) = &wake {
                    wake()
                }
            }),
            lease: None,
            me: String::new(),
            parting: None,
        }
    }

    /// Starts a helper for the page as it is now; one still running goes.
    fn start(&mut self) {
        let Some(setup) = self.pages.setup.clone() else {
            return;
        };
        self.run = None;
        self.let_devices_go();
        self.waiting = false;
        self.loaded = false;
        self.pushed = None;
        self.focused = false;
        self.composing = false;
        self.raw = false;
        self.down.clear();
        self.inside = false;
        self.pressed = None;
        self.fingers.clear();
        self.peeked = None;
        self.lock = Lock::Free;
        self.page_full = false;
        self.asked_full = false;
        self.made_full = false;
        self.used = None;
        let open = Open {
            origin: self.page.origin.clone(),
            src: self.page.src.clone(),
            pass: self.page.cookie.clone().map(|c| {
                Box::new(Pass {
                    name: c.name,
                    value: c.value,
                })
            }),
            title: self.title.clone(),
            permissions: self.page.permissions.clone(),
            embed_hosts: self.page.embed_hosts.clone(),
            locale: stellarr_client::language::current().code().into(),
            volume: self.volume,
            dock: !self.player,
            files: self.page.files,
            gifs: self.page.gifs,
            downloads: String::new(),
            player: self.player,
        };
        self.run = Some(Run::start(
            setup,
            open,
            self.size,
            self.shown,
            self.caller.clone(),
            self.pages.wake.clone(),
        ));
    }

    /// Starts the helper once the page is placed, unless a reload waits for
    /// the room.
    fn want(&mut self) {
        self.placed = true;
        if self.run.is_none() && !self.waiting {
            self.start()
        }
    }

    /// The helper, while it runs and has not failed.
    fn live(&self) -> Option<&Run> {
        self.run
            .as_ref()
            .filter(|r| r.shared.status().failure.is_none())
    }

    fn send(&self, message: ToHelper) {
        if let Some(run) = &self.run {
            run.send(message)
        }
    }

    /// A point on screen as a point of the picture.
    fn point(&self, area: Rect, (x, y): (i32, i32)) -> (i32, i32) {
        let k = self.size.2;
        (
            ((x - area.x) as f32 * k).round() as i32,
            ((y - area.y) as f32 * k).round() as i32,
        )
    }

    /// Every finger still on the page is taken off it.
    fn lose_fingers(&mut self) {
        for finger in std::mem::take(&mut self.fingers) {
            let ((x, y), number) = (finger.at, finger.number);
            self.send(ToHelper::Finger {
                number,
                x,
                y,
                event: Touch::Cancel,
            })
        }
    }

    fn mouse(&mut self, area: Rect, at: (i32, i32), event: Pointer) {
        let (x, y) = self.point(area, at);
        self.last = (x, y);
        let held = matches!(event, Pointer::Down(..) | Pointer::Move) && self.pressed.is_some();
        self.send(ToHelper::Pointer {
            x,
            y,
            event,
            modifiers: if held { modifiers::LEFT_BUTTON } else { 0 },
        });
    }

    fn leave(&mut self) -> bool {
        if self.pressed.is_some() || !std::mem::take(&mut self.inside) {
            return false;
        }
        let (x, y) = self.last;
        self.send(ToHelper::Pointer {
            x,
            y,
            event: Pointer::Leave,
            modifiers: 0,
        });
        true
    }

    /// The click count of a press here: a quick press near the last one
    /// counts on.
    fn count(&mut self, at: (i32, i32)) -> u32 {
        let now = Instant::now();
        let clicks = match self.click {
            Some((then, (x, y), n))
                if now.duration_since(then) < CLICK
                    && (x - at.0).abs() <= CLICK_PX
                    && (y - at.1).abs() <= CLICK_PX =>
            {
                n % 3 + 1
            }
            _ => 1,
        };
        self.click = Some((now, at, clicks));
        clicks
    }

    fn focus(&mut self) {
        if !self.focused {
            self.focused = true;
            self.send(ToHelper::Focus(true));
        }
    }

    /// The keyboard without a press or a Tab, which give it to the page's
    /// frame themselves: the engine's focus alone stops at the host page
    /// around the frame, which hands it on when told. A player's page has no
    /// script to tell; there the helper hands it on with the focus.
    fn enter(&mut self) {
        self.focus();
        if self.loaded {
            self.send(if self.player {
                ToHelper::Focus(true)
            } else {
                ToHelper::Push {
                    body: KEYS_PUSH.into(),
                }
            })
        }
    }

    /// The page holds a press, wherever the pointer went since.
    pub(in crate::chat_ops) fn held(&self) -> bool {
        self.pressed.is_some()
    }

    /// Why the page cannot be used, once it cannot.
    pub(in crate::chat_ops) fn failure(&self) -> Option<Failure> {
        self.run.as_ref()?.shared.status().failure
    }

    /// Runs `draw` with the page's newest picture, if it has painted one:
    /// its width, its height and its pixels.
    pub(in crate::chat_ops) fn with_picture<T>(
        &self,
        draw: impl FnOnce(u32, u32, &[u8]) -> T,
    ) -> Option<T> {
        let shared = &self.run.as_ref()?.shared;
        let picture = shared.picture.lock().unwrap_or_else(|e| e.into_inner());
        (picture.width > 0).then(|| draw(picture.width, picture.height, &picture.rgba))
    }

    /// A key as it is. A key comes up only if it went down here, and with
    /// what it typed going down.
    fn raw_key(&mut self, key: &RawKey) {
        self.raw = true;
        let key = if key.down {
            if !self.down.iter().any(|d| d.code == key.code) {
                self.down.push(key.clone());
            }
            key.clone()
        } else {
            let Some(at) = self.down.iter().position(|d| d.code == key.code) else {
                return;
            };
            RawKey {
                down: false,
                repeat: false,
                ..self.down.remove(at)
            }
        };
        if let Some(message) = keys::raw(&key) {
            self.send(message)
        }
    }

    fn push(&self, body: Option<String>) {
        if let Some(body) = body {
            self.send(ToHelper::Push { body })
        }
    }

    /// Whether the page's package declares a device.
    fn may_use(&self, device: Device) -> bool {
        let declared = |p: &String| p == device.permission();
        self.page.permissions.iter().any(declared)
    }

    /// The page's run ended: it has no device, no question open and no
    /// place for a camera.
    fn let_devices_go(&mut self) {
        self.devices.reset();
        self.hear(None);
        self.tiles.clear();
        self.parting = None;
    }

    /// The newest picture for a place, if there is one, and where it goes.
    fn filled(&self, area: Rect) -> impl Iterator<Item = (Rect, Arc<Picture>)> {
        self.tiles.iter().filter_map(move |t| {
            let picture = if t.user == self.me {
                self.showcase.own()
            } else {
                self.showcase.picture(&t.user)
            };
            Some((tile_box(area, t.edges), picture?))
        })
    }

    /// What the page is to hear of its own camera, by how far it is.
    fn shot(&mut self) -> Option<String> {
        match self.showcase.shot() {
            Shot::Waiting => None,
            Shot::Open => self.devices.came(Device::CameraTile, true),
            Shot::Lost => self.devices.came(Device::CameraTile, false),
        }
    }

    /// The page hears this meter from now on, or none.
    fn hear(&mut self, meter: Option<Arc<Meter>>) {
        let same = match (&self.meter, &meter) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.meter = meter.clone();
        if let Some(run) = &self.run {
            run.meter(meter)
        }
    }

    /// Every key still down comes up and a held pointer goes, before the
    /// page loses the keyboard.
    fn let_go(&mut self) {
        self.hold_pointer(false);
        for key in std::mem::take(&mut self.down) {
            let up = RawKey {
                down: false,
                repeat: false,
                ..key
            };
            if let Some(message) = keys::raw(&up) {
                self.send(message)
            }
        }
        self.raw = false;
    }

    fn keys(&self, keys: Option<Vec<ToHelper>>) -> bool {
        let Some(keys) = keys else {
            return false;
        };
        for key in keys {
            self.send(key)
        }
        true
    }

    /// `Body::input`: an event over the page, or while it has the keyboard.
    pub(in crate::chat_ops) fn feed(
        &mut self,
        area: Rect,
        event: &Event,
        pointer: Option<(i32, i32)>,
    ) -> bool {
        if self.live().is_none() {
            return false;
        }
        let over = pointer.filter(|&(x, y)| area.contains(x, y));
        if matches!(
            event,
            Event::Down
                | Event::Secondary
                | Event::Scroll(_)
                | Event::Raw(_)
                | Event::Text(_)
                | Event::Paste(_)
        ) || matches!(event, Event::Key(_) if self.focused)
        {
            self.used = Some(Instant::now());
        }
        let pointed = matches!(
            event,
            Event::Move(..) | Event::Leave | Event::Down | Event::Up | Event::Secondary
        );
        if self.finger && pointed {
            // The engine makes these of the finger itself.
            if over.is_some() && matches!(event, Event::Down) {
                self.focus()
            }
            return over.is_some();
        }
        match event {
            // A held pointer stays where it was; the page hears `motion`.
            Event::Move(..) | Event::Leave if self.lock == Lock::Held => true,
            Event::Move(..) => {
                // A held press follows the pointer off the page.
                let Some(at) = over.or(pointer.filter(|_| self.pressed.is_some())) else {
                    return self.leave();
                };
                self.inside = true;
                self.mouse(area, at, Pointer::Move);
                true
            }
            Event::Leave => self.leave(),
            Event::Down => {
                let Some(at) = over else {
                    return false;
                };
                let clicks = self.count(at);
                self.pressed = Some(clicks);
                self.focus();
                self.mouse(area, at, Pointer::Down(Button::Left, clicks));
                true
            }
            Event::Up => {
                let Some(clicks) = self.pressed.take() else {
                    return false;
                };
                match pointer {
                    Some(at) => self.mouse(area, at, Pointer::Up(Button::Left, clicks)),
                    None => {
                        let (x, y) = self.last;
                        self.send(ToHelper::Pointer {
                            x,
                            y,
                            event: Pointer::Up(Button::Left, clicks),
                            modifiers: 0,
                        })
                    }
                }
                true
            }
            Event::Secondary => {
                let Some(at) = over else {
                    return false;
                };
                self.focus();
                self.mouse(area, at, Pointer::Down(Button::Right, 1));
                self.mouse(area, at, Pointer::Up(Button::Right, 1));
                true
            }
            Event::Scroll(d) => {
                let Some(at) = over else {
                    return false;
                };
                // The app scrolls down for a positive step, the engine up.
                let (x, y) = self.point(area, at);
                self.send(ToHelper::Wheel {
                    x,
                    y,
                    dx: 0,
                    dy: (-d).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                    modifiers: 0,
                });
                true
            }
            // Keys reach the page only while it has the focus.
            _ if !self.focused => false,
            Event::Raw(key) => {
                self.raw_key(key);
                true
            }
            // A raw key went down already: Enter still types its line, and
            // nothing else a press means goes on.
            Event::Key(Key::Enter) if self.raw => {
                self.send(keys::character(13, 0));
                true
            }
            Event::Key(_) | Event::Extend(_) if self.raw => true,
            Event::Text(text) if self.raw => {
                let composing = std::mem::take(&mut self.composing);
                self.keys(Some(keys::typed(text, composing)))
            }
            Event::Key(key) => self.keys(keys::key(*key, false)),
            Event::Extend(key) => self.keys(keys::key(*key, true)),
            Event::Text(text) => {
                let composing = std::mem::take(&mut self.composing);
                self.keys(Some(keys::text(text, composing)))
            }
            Event::Paste(text) => {
                self.send(ToHelper::Paste { text: text.clone() });
                true
            }
            Event::Preedit(text) if text.is_empty() => {
                if std::mem::take(&mut self.composing) {
                    self.send(ToHelper::CancelComposition)
                }
                true
            }
            Event::Preedit(text) => {
                self.composing = true;
                self.send(ToHelper::Compose {
                    text: text.clone(),
                    cursor: text.encode_utf16().count() as u32,
                });
                true
            }
            _ => false,
        }
    }

    /// Tells the page what the app's dock is and whether every key is its
    /// own, when either changed. The page keeps the edge only in full screen
    /// and only where the player did not want the dock there always.
    fn push_dock(&mut self) {
        let told = self.loaded && !self.player;
        let Some(run) = self.run.as_ref().filter(|_| told) else {
            return;
        };
        let held = run.shared.status().held;
        let d = self.dock;
        let visible = d.full && d.visible;
        let state = DockState {
            fullscreen: d.full,
            visible,
            held: d.full && held && !d.always,
            height: if visible { d.height } else { 0 },
        };
        if self.pushed != Some((state, d.locked)) {
            run.send(ToHelper::Push {
                body: shell_push(state, d.locked),
            });
            self.pushed = Some((state, d.locked));
        }
    }
}

impl Body for PageBody {
    fn update(&mut self, content: Content) {
        let Content::Page(page) = content else {
            return;
        };
        let load = page.load != self.page.load;
        self.page = page;
        // A new load is the room's reload: the page starts again.
        if load {
            self.waiting = false;
            if self.placed {
                self.start()
            }
        }
    }
    fn presence(&mut self, _presence: &Presence) {}
    fn resize(&mut self, area: Rect, scale: f32) {
        self.at = Some((area, scale));
        self.size = placed_size(area, scale, self.share);
        if let Some(run) = &self.run {
            run.resize(self.size)
        }
        self.want()
    }
    fn pictured(&self) -> bool {
        true
    }
    fn share(&mut self, most: f64) {
        let before = std::mem::replace(&mut self.share, most);
        if let Some((area, scale)) = self.at.filter(|_| before != most) {
            self.resize(area, scale)
        }
    }
    fn shown(&mut self, shown: bool) {
        if !shown {
            self.let_go();
            self.lose_fingers();
        }
        self.shown = shown;
        if let Some(run) = &self.run {
            run.show(shown)
        }
        // Hidden from the start, it runs all the same.
        self.want();
        if shown {
            self.asks.push(Ask::Redraw)
        }
    }
    fn seen(&mut self, seen: bool) {
        if std::mem::replace(&mut self.seen, seen) != seen && self.loaded {
            self.send(ToHelper::Seen(seen))
        }
    }
    fn volume(&mut self, level: f32) {
        self.volume = level;
        if self.loaded {
            self.send(ToHelper::Push {
                body: volume_push(level),
            })
        }
    }
    fn ready(&self) -> bool {
        match &self.run {
            _ if self.pages.setup.is_none() => true,
            Some(run) => run.shared.status().ready,
            None => false,
        }
    }
    fn reload(&mut self) {
        // The room loads the page again under a new number, and the helper
        // starts with it.
        if self.pages.setup.is_some() {
            self.run = None;
            self.let_devices_go();
            self.waiting = true;
        }
    }
    fn holds_edge(&self) -> bool {
        let peeking = self.peeked.is_some_and(|t| t.elapsed() < PEEK);
        !peeking && self.run.as_ref().is_some_and(|r| r.shared.status().held)
    }
    fn tab(&mut self, _area: Rect, reverse: bool) -> Tab {
        if self.live().is_none() || !self.ready() {
            return Tab::Left;
        }
        // Where the page's focus goes is known later: a step past its edge
        // comes back as `Ask::Left`.
        self.focus();
        let shift = if reverse { modifiers::SHIFT } else { 0 };
        self.keys(Some(keys::press(keys::TAB, shift, None)));
        Tab::Took
    }
    fn blur(&mut self) {
        self.let_go();
        if std::mem::take(&mut self.composing) {
            self.send(ToHelper::CancelComposition)
        }
        if std::mem::take(&mut self.focused) {
            self.send(ToHelper::Focus(false))
        }
    }
    fn focused(&self) -> bool {
        self.focused
    }
    fn raw_keys(&self) -> bool {
        self.focused && self.live().is_some()
    }
    fn locks_keyboard(&self) -> bool {
        !self.player && self.page.permissions.iter().any(|p| p == KEYBOARD)
    }
    fn take_keys(&mut self) {
        if self.live().is_some() {
            self.enter()
        }
    }
    fn input(
        &mut self,
        area: Rect,
        event: &Event,
        pointer: Option<(i32, i32)>,
        _handle: &Handle,
    ) -> bool {
        self.feed(area, event, pointer)
    }
    fn by_finger(&mut self, finger: bool) {
        if finger && !self.finger {
            // The mouse lets go of what it holds there, and leaves.
            self.feed(Rect::default(), &Event::Up, None);
            self.leave();
        }
        self.finger = finger;
    }
    fn finger(&mut self, area: Rect, id: u64, contact: Contact, at: (f64, f64)) -> bool {
        if self.live().is_none() {
            return false;
        }
        let known = self.fingers.iter().position(|f| f.id == id);
        let index = match (known, contact) {
            (Some(index), _) => index,
            (None, Contact::Lands) => {
                let free = |n: &u8| self.fingers.iter().all(|f| f.number != *n);
                let Some(number) = (0..FINGERS).find(free) else {
                    return false;
                };
                let at = (0.0, 0.0);
                self.fingers.push(Finger { id, number, at });
                self.fingers.len() - 1
            }
            (None, _) => return false,
        };
        if contact != Contact::Moves {
            self.used = Some(Instant::now());
        }
        let k = f64::from(self.size.2);
        let place = |v: f64, from: i32| ((v - f64::from(from)) * k) as f32;
        let (x, y) = (place(at.0, area.x), place(at.1, area.y));
        let finger = &mut self.fingers[index];
        finger.at = (x, y);
        let number = finger.number;
        let event = match contact {
            Contact::Lands => Touch::Down,
            Contact::Moves => Touch::Move,
            Contact::Lifts => Touch::Up,
            Contact::Goes => Touch::Cancel,
        };
        if matches!(contact, Contact::Lifts | Contact::Goes) {
            self.fingers.remove(index);
        }
        self.send(ToHelper::Finger {
            number,
            x,
            y,
            event,
        });
        true
    }
    fn cursor(&self, _area: Rect, _at: (i32, i32)) -> Cursor {
        self.live()
            .map_or(Cursor::Default, |r| keys::cursor(r.shared.status().cursor))
    }
    fn stops(&self, area: Rect) -> Vec<(Rect, String)> {
        match self.pages.setup {
            Some(_) => vec![(area, self.title.clone())],
            None => vec![],
        }
    }
    fn current(&self) -> Option<usize> {
        self.focused.then_some(0)
    }
    fn focus_stop(&mut self, index: usize) -> bool {
        if index != 0 || self.live().is_none() {
            return false;
        }
        self.enter();
        true
    }
    fn reading(&self, area: Rect) -> Vec<(Rect, String)> {
        match self.pages.setup {
            Some(_) => {
                let named = |(r, _)| (r, web!("activities.cameraImage").into());
                self.filled(area).map(named).collect()
            }
            None => vec![(area, unavailable().into())],
        }
    }
    fn paint(&self, s: &mut Surface, area: Rect, _pointer: Option<(i32, i32)>, _focused: bool) {
        let Some(run) = &self.run else {
            if self.pages.setup.is_none() {
                paint_unavailable(s, area)
            }
            return;
        };
        let picture = run.shared.picture.lock().unwrap_or_else(|e| e.into_inner());
        let (w, h, rgba) = (picture.width, picture.height, &picture.rgba);
        if w == 0 {
            return;
        }
        // Made at the display's pixels, the picture lands one to one; the
        // engine rounds its size up, so it may be a pixel larger than the
        // box. A smaller one, past the budget, is stretched over the box.
        let mut device = s.device(area);
        let drawn = if w.abs_diff(device.width) <= 1 && h.abs_diff(device.height) <= 1 {
            (device.width, device.height) = (w, h);
            s.bitmap_at_pixels(area, w, h, rgba)
        } else {
            s.bitmap(area, w, h, rgba, false)
        };
        // A picture past the frame's budget is left out; the backdrop shows.
        if !drawn {
            s.fill(area, BACKDROP)
        }
        // Over the page and under everything of the app, as the web's host
        // lays them over the frame.
        let mut covered = false;
        for (r, picture) in self.filled(area) {
            covered = true;
            crate::shell::video(s, r, &picture, Fit::Cover, TILE_RADIUS)
        }
        // A list the page has open is over them there.
        let list = run.shared.status().list;
        if covered && !list.is_empty() {
            let part = Rect::new(list.x as i32, list.y as i32, list.width, list.height);
            s.bitmap_part(area, device, (w, h), rgba, part);
        }
    }
    fn trouble(&self) -> Option<String> {
        let failure = self.run.as_ref()?.shared.status().failure?;
        Some(
            match failure {
                Failure::Start => tr!(
                    "Nie udało się uruchomić aktywności.",
                    "The activity could not start.",
                    "Die Aktivität konnte nicht gestartet werden."
                ),
                Failure::Stopped => tr!(
                    "Aktywność przestała działać.",
                    "The activity stopped working.",
                    "Die Aktivität funktioniert nicht mehr."
                ),
                // A player's alone: its card says it.
                Failure::Load => web!("attachment.playbackError"),
                Failure::Certificate => language::worker_message(CERTIFICATE),
            }
            .into(),
        )
    }
    fn asks(&mut self) -> Vec<Ask> {
        let mut asks = std::mem::take(&mut self.asks);
        if self.showcase.take_change() {
            let word = self.shot();
            if word.is_some() || (self.shown && !self.tiles.is_empty()) {
                asks.push(Ask::Redraw)
            }
            self.push(word);
        }
        let Some(run) = &self.run else {
            return asks;
        };
        let (notes, tiles, changed, ready, failed) = {
            let mut status = run.shared.status();
            let notes = std::mem::take(&mut status.notes);
            let changed = std::mem::take(&mut status.changed);
            let tiles = status.tiles.take();
            (
                notes,
                tiles,
                changed,
                status.ready,
                status.failure.is_some(),
            )
        };
        if let Some(tiles) = tiles {
            self.tiles = tiles;
            asks.push(Ask::Redraw);
        }
        let fresh = run.shared.fresh.swap(false, Ordering::AcqRel);
        if ready && !self.loaded {
            // What the page was told before it loaded did not reach it.
            self.loaded = true;
            self.pushed = None;
            if !self.player {
                self.send(ToHelper::Push {
                    body: volume_push(self.volume),
                });
            }
            if self.focused {
                self.enter()
            }
            if !self.seen {
                self.send(ToHelper::Seen(false))
            }
        }
        for note in notes {
            match note {
                Note::Left(next) if self.focused => {
                    self.let_go();
                    self.focused = false;
                    self.send(ToHelper::Focus(false));
                    asks.push(Ask::Left { next });
                }
                Note::Left(_) => {}
                Note::Peek => {
                    let due = self.peeked.is_none_or(|t| t.elapsed() >= PEEK_GAP);
                    if self.dock.full && due {
                        self.peeked = Some(Instant::now());
                        asks.push(Ask::Peek);
                    }
                }
                Note::Saved(name) => asks.push(Ask::Notice(tr_fmt!(
                    "Zapisano {} w Pobranych.",
                    "Saved {} to Downloads.",
                    "{} wurde unter Downloads gespeichert.",
                    name
                ))),
                // Only the page with the keyboard, in sight, gets the
                // pointer; asked again while it holds it, it hears so.
                Note::PointerLock(true) if self.focused && self.shown => match self.lock {
                    Lock::Free => self.lock = Lock::Asked,
                    Lock::Asked => {}
                    Lock::Held => self.send(ToHelper::PointerLock(true)),
                },
                Note::PointerLock(true) => self.send(ToHelper::PointerLock(false)),
                Note::PointerLock(false) => self.lock = Lock::Free,
                Note::Fullscreen(true) if !self.shown => self.send(ToHelper::LeaveFullscreen),
                Note::Fullscreen(true) => {
                    self.page_full = true;
                    if !self.dock.full && !self.asked_full {
                        self.asked_full = true;
                        asks.push(Ask::Full(true));
                    }
                }
                // Full screen the person chose stays.
                Note::Fullscreen(false) => {
                    self.page_full = false;
                    self.asked_full = false;
                    if std::mem::take(&mut self.made_full) {
                        asks.push(Ask::Full(false));
                    }
                }
                // The question or the stop is drawn whether the page shows.
                Note::Device(ask, device, id) => {
                    let may = self.may_use(device);
                    let word = self.devices.heard(ask, device, id, may);
                    self.push(word);
                    asks.push(Ask::Redraw);
                }
                Note::Level(opened) => {
                    let word = self.devices.came(Device::MicrophoneLevel, opened);
                    self.push(word);
                    asks.push(Ask::Redraw);
                }
                Note::Copied(text) => {
                    let used = self.used.is_some_and(|t| t.elapsed() < COPY_AFTER_INPUT);
                    if self.focused && used {
                        asks.push(Ask::Copy(text));
                    }
                }
                // One window for one press, as a browser lets a page.
                Note::Popup(url) => {
                    let used = self.used.take();
                    if self.focused && used.is_some_and(|t| t.elapsed() < COPY_AFTER_INPUT) {
                        asks.push(Ask::Open(url));
                    }
                }
            }
        }
        if failed {
            self.let_devices_go();
        }
        // The page's hold may have changed.
        self.push_dock();
        if (fresh || changed) && self.shown {
            asks.push(Ask::Redraw)
        }
        asks
    }
    fn dock(&mut self, dock: Dock) {
        // The first word after the page asked is the app's answer. Out of
        // full screen, or never let in, the page leaves its own.
        if std::mem::take(&mut self.asked_full) && dock.full {
            self.made_full = true;
        } else if !dock.full {
            self.made_full = false;
            if std::mem::take(&mut self.page_full) {
                self.send(ToHelper::LeaveFullscreen)
            }
        }
        self.dock = dock;
        self.push_dock();
    }
    fn pointer_lock(&self) -> bool {
        self.lock != Lock::Free && self.live().is_some()
    }
    fn hold_pointer(&mut self, held: bool) {
        match (self.lock, held) {
            (Lock::Asked, true) => {
                self.lock = Lock::Held;
                self.send(ToHelper::PointerLock(true))
            }
            (Lock::Free, _) | (Lock::Held, true) => {}
            (Lock::Asked | Lock::Held, false) => {
                self.lock = Lock::Free;
                self.send(ToHelper::PointerLock(false))
            }
        }
    }
    fn motion(&mut self, dx: f32, dy: f32) {
        if self.lock == Lock::Held {
            self.send(ToHelper::Motion { dx, dy })
        }
    }
    fn giphy(&self) -> bool {
        self.page.giphy
    }
    fn devices(&self) -> Vec<(Device, bool)> {
        Device::ALL
            .into_iter()
            .filter(|d| self.may_use(*d))
            .map(|d| (d, self.devices.used(d)))
            .collect()
    }
    fn question(&self) -> Option<(Device, u32)> {
        self.devices.question()
    }
    fn answer(&mut self, device: Device, yes: bool) {
        let word = self.devices.answer(device, yes);
        self.push(word)
    }
    fn stop_device(&mut self, device: Device) {
        let word = self.devices.stop(device);
        // Closed first, then the page hears of it: the voice side closes the
        // camera when it is told of `cameras` next.
        if !self.measures() {
            self.hear(None);
        }
        match device {
            Device::CameraTile => self.parting = word,
            Device::MicrophoneLevel => self.push(word),
        }
    }
    fn measures(&self) -> bool {
        self.devices.wants(Device::MicrophoneLevel)
    }
    fn meter(&mut self, meter: Option<Arc<Meter>>) {
        if meter.is_none() && self.measures() {
            let word = self.devices.came(Device::MicrophoneLevel, false);
            self.push(word);
        }
        self.hear(meter)
    }
    fn call_camera(&mut self, on: bool) {
        let word = self.devices.call_camera(on);
        self.push(word)
    }
    fn cameras(&mut self, me: &str) -> Option<Cameras> {
        if self.me != me {
            self.me = me.into();
        }
        if !self.may_use(Device::CameraTile) || self.live().is_none() {
            return None;
        }
        let others = self.tiles.iter().map(|t| &t.user).filter(|u| *u != me);
        let mut watching: Vec<String> = others.cloned().collect();
        watching.sort_unstable();
        watching.dedup();
        Some(Cameras {
            showcase: self.showcase.clone(),
            lease: self.lease.clone(),
            watching,
            sending: self.devices.wants(Device::CameraTile),
        })
    }
    fn filmed(&mut self, heard: bool) {
        let word = self.parting.take();
        self.push(word);
        let word = if heard {
            self.shot()
        } else {
            self.devices.came(Device::CameraTile, false)
        };
        self.push(word)
    }
    fn stop(&mut self, patience: Duration) -> Option<Receiver<()>> {
        self.let_devices_go();
        self.run.take().map(|run| run.stop(patience))
    }
}

/// Where no engine is installed: why, in the middle of the box.
fn paint_unavailable(s: &mut Surface, area: Rect) {
    let text = unavailable();
    let lines: Vec<&str> = wrap(text, 14, 360.min(area.width.saturating_sub(32))).collect();
    let mut y = area.y + (area.height as i32 - lines.len() as i32 * 20) / 2;
    for line in lines {
        let x = area.x + (area.width as i32 - width(line, 14) as i32) / 2;
        draw(s, x, y + 1, line, 14, DIM);
        y += 20;
    }
}

/// GIPHY's mark as the web's bar shows it, in logical pixels.
pub(super) const GIPHY: (u32, u32) = (80, 17);

/// GIPHY's mark at a point, as the web client's bar shows it while an
/// activity shows GIPHY's pictures.
pub(super) fn paint_giphy(s: &mut Surface, x: i32, y: i32) {
    let r = Rect::new(x, y, GIPHY.0, GIPHY.1);
    let mark = stellarr_ui::paint::Picture::fixed(200, 42, stellarr_client::gifs::mark());
    s.kept_bitmap(r, mark, false);
}
