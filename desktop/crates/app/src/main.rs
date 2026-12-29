#![forbid(unsafe_code)]
#![cfg_attr(all(windows, feature = "windows-gui"), windows_subsystem = "windows")]
mod accessibility;
mod beat;
mod blur;
mod calm;
mod carry;
mod dock;
mod drafts;
mod fatal;
mod folder;
mod gpu;
mod input;
mod instance;
mod look;
mod notices;
mod outside;
mod pacing;
mod place;
mod pointer;
mod quads;
mod session;
#[cfg(feature = "shots")]
mod shots;
mod sight;
mod touch;
mod tray;
mod updates;
mod zoom;
use beat::Turn;
use input::Hears;
use session::Session;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use stellarr_client::{awake::Awake, journal};
use stellarr_demo::{
    Advance, ChatScene, Contact, Cursor, Edge, Event, Key, PIP_LEAST, PIP_SIZE, POPOUT_SIZE,
    PipInput, accessibility::Snapshot,
};
use stellarr_ui::paint::Surface;
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalPosition, LogicalSize, PhysicalPosition},
    event::{DeviceEvent, DeviceId, MouseScrollDelta, Touch, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    window::{
        CursorIcon, ResizeDirection, UserAttentionType, Window, WindowAttributes, WindowId,
        WindowLevel,
    },
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Interactive,
    Smoke,
    Benchmark,
    /// The sample chat left alone, drawing on demand as an interactive session
    /// does, while [Probe] counts what it costs.
    Idle,
    /// The sample chat in motion on the same path, while [pacing] times its
    /// frames.
    Pacing,
}

impl Mode {
    /// Draws on demand and keeps time by the clock, as a person sees it.
    fn live(self) -> bool {
        matches!(self, Mode::Interactive | Mode::Idle | Mode::Pacing)
    }
}

/// How long the window is left before [Probe] counts: the first frames and
/// the stage's start are not idle. macOS wakes every app that starts about a
/// hundred times a second for up to 11 s, one with an empty window as well.
const SETTLED: Duration = Duration::from_secs(if cfg!(target_os = "macos") { 15 } else { 3 });

/// What a window costs while nobody touches it: unfocused, then focused,
/// then hidden, each for `STELLARR_IDLE_SECONDS` (20 by default).
struct Probe {
    phase: usize,
    started: Instant,
    seconds: u64,
    wakeups: u64,
    frames: usize,
    /// Frames of the stage's own window, when there is one.
    stage: usize,
    cpu: Option<u64>,
}

impl Probe {
    const PHASES: [&str; 3] = ["unfocused", "focused", "hidden"];

    fn new(frames: usize, stage: usize) -> Self {
        let seconds = std::env::var("STELLARR_IDLE_SECONDS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(20);
        Self {
            phase: 0,
            started: Instant::now(),
            seconds,
            wakeups: 0,
            frames,
            stage,
            cpu: cpu_ms(),
        }
    }

    fn deadline(&self) -> Instant {
        self.started + Duration::from_secs(self.seconds)
    }

    /// Reports the phase that ended and starts the next; false after the last.
    fn advance(&mut self, frames: usize, stage: Option<usize>) -> bool {
        let minutes = self.started.elapsed().as_secs_f64() / 60.;
        let cpu = match (self.cpu, cpu_ms()) {
            (Some(a), Some(b)) => {
                format!("{:.1} ms of CPU a second", (b - a) as f64 / (minutes * 60.))
            }
            _ => "CPU unknown".into(),
        };
        let stage_window = stage.map_or(String::new(), |stage| {
            let drawn = stage.saturating_sub(self.stage) as f64 / minutes;
            format!(" and {drawn:.0} in the stage's window")
        });
        println!(
            "idle {}: {:.0} wakeups a minute, {:.0} frames a minute{stage_window}, {cpu}",
            Self::PHASES[self.phase],
            self.wakeups as f64 / minutes,
            (frames - self.frames) as f64 / minutes,
        );
        self.phase += 1;
        self.started = Instant::now();
        self.wakeups = 0;
        self.frames = frames;
        self.stage = stage.unwrap_or(0);
        self.cpu = cpu_ms();
        self.phase < Self::PHASES.len()
    }
}

/// The process's user and system time so far, where the system says it.
fn cpu_ms() -> Option<u64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    let ticks = fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?;
    // Linux counts in hundredths of a second.
    Some(ticks * 10)
}

enum Wake {
    Client,
    Accessibility(accesskit_winit::Event),
    /// The GPU device was lost; the next turn builds a new one.
    Gpu,
    /// A second start handed over: the main window comes forward.
    Raise,
    TrayStartup,
    StartupRead,
    Quit,
    /// Something changed about a new version of the app.
    Updates,
    /// The person wants the app to start again as its new version.
    Restart,
    /// The system asks for less motion, or no longer does.
    #[cfg_attr(
        not(any(windows, target_os = "linux", target_os = "macos")),
        expect(dead_code)
    )]
    Calm,
    /// The display one of the windows is on refreshed then.
    #[cfg_attr(not(target_os = "macos"), expect(dead_code))]
    Beat(Role, Instant),
    /// The next step of `--pacing`.
    Pace(pacing::Step),
    /// The system may show apps light now, or dark.
    #[cfg(windows)]
    Scheme,
    /// What macOS tells the app itself.
    #[cfg(target_os = "macos")]
    Dock(stellarr_client::dock::Told),
    /// One of the call's keys, heard while another window has the keyboard.
    Outside(outside::Told),
    /// Files held over the main window or dropped on it, on Wayland.
    #[cfg(target_os = "linux")]
    Files(stellarr_client::drops::Told),
    /// A line of the picture harness's script.
    #[cfg(feature = "shots")]
    Shots(String),
}

/// Wakes the loop with [Wake::Gpu] from the thread a GPU callback runs on.
fn gpu_waker(wake: EventLoopProxy<Wake>) -> gpu::Waker {
    let wake = std::sync::Mutex::new(wake);
    Arc::new(move || {
        if let Ok(wake) = wake.lock() {
            let _ = wake.send_event(Wake::Gpu);
        }
    })
}

/// What winit says itself of files dragged over a window on the other
/// systems.
#[cfg(target_os = "linux")]
fn files_told(told: stellarr_client::drops::Told) -> Vec<WindowEvent> {
    use stellarr_client::drops::Told;
    match told {
        // The files are named only once they are dropped.
        Told::Over => vec![WindowEvent::HoveredFile(Default::default())],
        Told::Away => vec![WindowEvent::HoveredFileCancelled],
        // The first of them ends the hover.
        Told::Dropped(files) => files.into_iter().map(WindowEvent::DroppedFile).collect(),
    }
}

/// The address of the window's view, by which the client finds it.
#[cfg(target_os = "macos")]
fn address(window: &Window) -> Option<usize> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::AppKit(handle) => Some(handle.ns_view.as_ptr().addr()),
        _ => None,
    }
}

/// Follows the refreshes of the display a window is on, where the system
/// tells them, and its rate where it does not.
#[cfg_attr(not(target_os = "macos"), expect(unused_variables))]
fn beat(window: &Window, role: Role, wake: EventLoopProxy<Wake>) -> beat::Beat {
    if gpu::server(window) == Some("Wayland") {
        return Default::default();
    }
    #[cfg(target_os = "macos")]
    let listen = address(window)
        .and_then(|view| {
            stellarr_client::display::Link::new(view, move |at| {
                let _ = wake.send_event(Wake::Beat(role, at));
            })
        })
        .map(|link| Box::new(move |on| link.run(on)) as Box<dyn Fn(bool)>);
    #[cfg(not(target_os = "macos"))]
    let listen = None;
    beat::Beat::new(listen, beat::refresh(window))
}

impl From<accesskit_winit::Event> for Wake {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::Accessibility(event)
    }
}

/// What a window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    /// The app, with the call's stage unless it has a window of its own.
    Main,
    /// The call's stage, as the web's `voiceBar.popOut` opens it.
    Popout,
    /// A pinned screen over the other windows.
    Pip,
}

impl Role {
    /// The smallest size, in logical pixels, the window's view lays out at.
    /// A smaller window shows its top left part, see [Win::resize].
    fn floor(self) -> (u32, u32) {
        match self {
            Role::Main | Role::Popout => (320, 300),
            Role::Pip => (1, 1),
        }
    }
}

/// Why windows need drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cause {
    /// New pictures for the stage.
    Pictures,
    /// What only the main window shows: the rooms, their messages and the
    /// rail.
    Room,
    /// Anything else the worker sent.
    Update,
    /// The pointer moved over or left one window.
    Hover(Role),
    /// Any other input, which can change what every window shows.
    Input,
}

/// Which windows to draw: main, the stage's own, picture in picture.
fn redraws(cause: Cause, popped: bool) -> [bool; 3] {
    match cause {
        Cause::Pictures => [!popped, popped, true],
        Cause::Room => [true, false, false],
        Cause::Update => [true, true, false],
        Cause::Hover(role) => [role == Role::Main, role == Role::Popout, role == Role::Pip],
        Cause::Input => [true, true, true],
    }
}

impl Cause {
    /// A cause that draws the windows of both, or more.
    fn and(self, other: Self) -> Self {
        match (self, other) {
            (a, b) if a == b => a,
            (Cause::Room, Cause::Update) | (Cause::Update, Cause::Room) => Cause::Update,
            _ => Cause::Input,
        }
    }
}

/// Both causes, when there are any.
fn both(a: Option<Cause>, b: Option<Cause>) -> Option<Cause> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.and(b)),
        (a, b) => a.or(b),
    }
}

fn cursor_icon(cursor: Cursor) -> CursorIcon {
    match cursor {
        Cursor::Default => CursorIcon::Default,
        Cursor::Pointer => CursorIcon::Pointer,
        Cursor::Text => CursorIcon::Text,
        Cursor::Grab => CursorIcon::Grab,
        Cursor::Grabbing => CursorIcon::Grabbing,
        Cursor::ResizeCorner => CursorIcon::NwseResize,
        Cursor::ResizeHeight => CursorIcon::NsResize,
        Cursor::ZoomIn => CursorIcon::ZoomIn,
    }
}

/// How an edge of the picture-in-picture window resizes it, and its cursor.
fn resize_edge(edge: Edge) -> (ResizeDirection, CursorIcon) {
    match edge {
        Edge::North => (ResizeDirection::North, CursorIcon::NResize),
        Edge::South => (ResizeDirection::South, CursorIcon::SResize),
        Edge::East => (ResizeDirection::East, CursorIcon::EResize),
        Edge::West => (ResizeDirection::West, CursorIcon::WResize),
        Edge::NorthEast => (ResizeDirection::NorthEast, CursorIcon::NeResize),
        Edge::NorthWest => (ResizeDirection::NorthWest, CursorIcon::NwResize),
        Edge::SouthEast => (ResizeDirection::SouthEast, CursorIcon::SeResize),
        Edge::SouthWest => (ResizeDirection::SouthWest, CursorIcon::SwResize),
    }
}

/// Wayland lets no app take the focus; it can only ask for attention.
#[cfg(target_os = "linux")]
fn wayland(events: &ActiveEventLoop) -> bool {
    use winit::platform::wayland::ActiveEventLoopExtWayland;
    events.is_wayland()
}
#[cfg(not(target_os = "linux"))]
fn wayland(_: &ActiveEventLoop) -> bool {
    false
}

/// The stage benchmark: a detached call whose stage `STELLARR_BENCH_STAGE`
/// puts in the main window (`main`), in its own (`popout`) or pinned
/// (`pip`), with its pictures moving every frame.
#[cfg(feature = "stage-bench")]
mod stage_bench {
    use crate::session::Session;
    pub fn setup(scene: &mut Session) -> bool {
        let (out, pin) = match std::env::var("STELLARR_BENCH_STAGE").as_deref() {
            Ok("main") => (false, false),
            Ok("popout") => (true, false),
            Ok("pip") => (false, true),
            _ => return false,
        };
        scene.stage_bench(out, pin);
        true
    }
    pub fn feed(scene: &mut Session, frame: usize) {
        scene.stage_pictures(frame as u64)
    }
    /// How often the idle run's busy server sends an update:
    /// `STELLARR_BENCH_TRAFFIC` milliseconds apart.
    pub fn traffic() -> Option<std::time::Duration> {
        let ms = std::env::var("STELLARR_BENCH_TRAFFIC").ok()?.parse().ok()?;
        (ms > 0).then(|| std::time::Duration::from_millis(ms))
    }
    pub fn update(scene: &mut Session, n: u64) {
        scene.bench_update(n)
    }
}
#[cfg(not(feature = "stage-bench"))]
mod stage_bench {
    use crate::session::Session;
    pub fn setup(_: &mut Session) -> bool {
        false
    }
    pub fn feed(_: &mut Session, _: usize) {}
    pub fn traffic() -> Option<std::time::Duration> {
        None
    }
    pub fn update(_: &mut Session, _: u64) {}
}

struct App {
    wake: EventLoopProxy<crate::Wake>,
    mode: Mode,
    state: Option<State>,
    /// What tells other starts of the app that this copy runs.
    served: Option<instance::Served>,
    error: Option<Box<dyn std::error::Error>>,
    updates: Option<Arc<stellarr_updater::Updates>>,
    /// Another start follows this one's end, see [updates].
    restart: bool,
}

/// One window: its surface, canvas, input and reader tree.
struct Win {
    role: Role,
    adapter: accesskit_winit::Adapter,
    access: accessibility::Bridge,
    window: Arc<Window>,
    /// None while a lost device is being replaced.
    gpu: Option<gpu::Gpu>,
    canvas: Surface,
    input: input::Input,
    fingers: touch::Fingers,
    /// The mouse in the picture in picture, in device pixels.
    mouse: PhysicalPosition<f64>,
    /// What holds the picture in picture where the system does not carry it.
    carried: Option<carry::Carry>,
    drawable: bool,
    hidden: bool,
    sight: sight::Sight,
    /// When its frames are drawn.
    beat: beat::Beat,
    /// After a frame the surface could not give: when to ask again, and
    /// how many times in a row it failed.
    retry: Option<(Instant, u32)>,
    full: bool,
    /// F11 filled the screen, whatever the view asks for besides.
    wide: bool,
    /// When the app last asked the system to fill the screen or to stop.
    turned: Option<Instant>,
    /// How large the view is over the screen's scale, in percent, and what
    /// that comes to in this window.
    percent: u32,
    zoom: f64,
    ime_allowed: bool,
    title: String,
    frames: usize,
    times: Vec<[Duration; 4]>,
    /// Bytes each benchmark frame uploaded, and the pictures it left out.
    uploads: Vec<(u64, usize)>,
    /// How long each resize that laid the view out again took.
    resizes: Vec<Duration>,
}

/// What a window shows, under a finger.
struct Shown<'a> {
    scene: &'a mut Session,
    role: Role,
    now: u64,
    changed: bool,
    /// What a press on the picture in picture took hold of.
    held: Option<PipInput>,
}
impl touch::Glass for Shown<'_> {
    fn send(&mut self, event: Event) {
        self.changed |= match self.role {
            Role::Main => self.scene.event(event, self.now),
            Role::Popout => self.scene.popout_event(event, self.now),
            Role::Pip => {
                let chat = self.scene.shortcut_scene();
                let input = chat.map_or(PipInput::Nothing, |chat| chat.pip_event(event));
                if matches!(input, PipInput::Move | PipInput::Resize(_)) {
                    self.held = Some(input)
                }
                input == PipInput::Redraw
            }
        };
    }
    fn grip(&mut self, x: i32, y: i32) -> bool {
        self.role == Role::Pip || self.ask(&|chat| chat.grip_under(x, y))
    }
    fn ask(&mut self, question: &dyn Fn(&ChatScene) -> bool) -> bool {
        let Some(chat) = self.scene.shortcut_scene() else {
            return false;
        };
        match self.role {
            Role::Main => question(chat),
            Role::Popout => chat.with_popout(|chat| question(chat)).unwrap_or(false),
            Role::Pip => false,
        }
    }
    fn word(&mut self) -> bool {
        self.role != Role::Pip && self.scene.word_under(self.role == Role::Popout, self.now)
    }
    fn offer(&mut self) {
        self.scene.offer_picked(self.role == Role::Popout);
        self.changed = true;
    }
    fn page(&mut self, id: u64, contact: Contact, at: (f64, f64)) -> bool {
        let Some(chat) = self.scene.shortcut_scene() else {
            return false;
        };
        match self.role {
            Role::Main => chat.page_finger(id, contact, at),
            Role::Popout => chat
                .with_popout(|chat| chat.page_finger(id, contact, at))
                .unwrap_or(false),
            Role::Pip => false,
        }
    }
}

/// A panic while a frame is out leaves its swapchain image acquired: wgpu
/// does not give an unpresented frame back while the thread unwinds, and
/// destroying the surface then panics again, which aborts the process
/// before the panic is reported. Unwinding, the window lets its GPU
/// objects go undestroyed instead; the process is ending anyway.
impl Drop for Win {
    fn drop(&mut self) {
        if std::thread::panicking() {
            std::mem::forget(self.gpu.take());
        }
    }
}

impl Win {
    /// Opens a window. Its reader adapter comes before it shows. The main
    /// window makes the device; the others draw with `first`, the main
    /// one's.
    fn open(
        events: &ActiveEventLoop,
        role: Role,
        mut attributes: WindowAttributes,
        title: String,
        wake: EventLoopProxy<crate::Wake>,
        first: Option<&gpu::Gpu>,
        mode: Mode,
    ) -> Result<Self> {
        let maximized = std::mem::take(&mut attributes.maximized);
        let at = attributes.position;
        let window = Arc::new(events.create_window(brand(
            attributes.with_visible(false).with_title(title.as_str()),
        ))?);
        // macOS opens it with its title over that place, so it would be a
        // title higher at every start.
        if let Some(at) = at.filter(|_| cfg!(target_os = "macos")) {
            window.set_outer_position(at);
        }
        let adapter =
            accesskit_winit::Adapter::with_event_loop_proxy(events, &window, wake.clone());
        // Windows shows a window by filling the screen with it; elsewhere the
        // window manager fills it only once it shows.
        if maximized && cfg!(windows) {
            window.set_maximized(true);
        }
        window.set_visible(true);
        if maximized && !cfg!(windows) {
            window.set_maximized(true);
        }
        if role == Role::Main {
            journal::fact(journal::Fact::Display, beat::display(&window));
        }
        // A scripted run draws one frame after another.
        let beat = if mode.live() {
            beat(&window, role, wake.clone())
        } else {
            Default::default()
        };
        let gpu = match (role, first) {
            (Role::Main, _) => pollster::block_on(gpu::Gpu::new(window.clone(), gpu_waker(wake)))?,
            (_, Some(gpu)) => gpu.another(window.clone())?,
            (_, None) => return Err("The GPU is being restored".into()),
        };
        let mut access = accessibility::Bridge::default();
        if role == Role::Pip {
            access.label(Some(title.clone()));
        }
        // The main view starts at the session's size; the others take theirs
        // from the window. The GPU's largest texture bounds its kept pictures.
        let (width, height) = match role {
            Role::Main => (1280, 800),
            _ => (1, 1),
        };
        let canvas = Surface::scaled_recorder(width, height, 1., gpu.largest_texture());
        Ok(Self {
            role,
            adapter,
            access,
            window,
            gpu: Some(gpu),
            canvas,
            input: Default::default(),
            fingers: Default::default(),
            mouse: Default::default(),
            carried: None,
            drawable: false,
            hidden: false,
            retry: None,
            full: false,
            wide: false,
            sight: Default::default(),
            beat,
            turned: None,
            percent: 100,
            zoom: 1.,
            ime_allowed: false,
            title,
            frames: 0,
            times: Vec::new(),
            uploads: Vec::new(),
            resizes: Vec::new(),
        })
    }

    /// Device pixels to one of the view's.
    fn scale(&self) -> f64 {
        self.window.scale_factor() * self.zoom
    }

    /// Whether the system shows it, neither covered nor minimized as far as
    /// it says.
    fn shows(&self) -> bool {
        self.drawable && !self.hidden
    }
    /// The same with what was found where the system does not say.
    fn seen(&self) -> bool {
        self.shows() && !self.sight.covered()
    }

    fn sync_access(&mut self, scene: &mut Session) {
        let scale = self.scale();
        let visible = self.shows();
        let role = self.role;
        if let Some(update) = self.access.update(|| match role {
            Role::Main => scene.snapshot(scale, visible),
            Role::Popout => scene.popout_snapshot(scale, visible),
            Role::Pip => Snapshot::new(scale, None, None),
        }) {
            self.adapter.update_if_active(|| update);
        }
    }

    fn resize(&mut self, scene: &mut Session) -> Result<()> {
        let started = Instant::now();
        let size = self.window.inner_size();
        self.drawable = size.width > 0 && size.height > 0;
        if self.drawable {
            // The view lays out in logical pixels that cover what the GPU
            // shows of the window, and draws at its device pixels, one for
            // one. A window under the view's smallest size, which a tiling
            // window manager may make, shows the top left part undistorted
            // and the pointer still lands where it points.
            let inside: LogicalSize<f64> = size.to_logical(self.window.scale_factor());
            let floor = self.role.floor();
            self.zoom = zoom::factor(self.percent, inside.into(), floor);
            let scale = self.scale();
            let shown = self.gpu.as_ref().map_or(size, |gpu| gpu.fit(size));
            let cover = |device: u32| (f64::from(device) / scale - 1e-6).ceil().max(1.) as u32;
            let (fw, fh) = floor;
            let (w, h) = (cover(shown.width).max(fw), cover(shown.height).max(fh));
            if let Some(gpu) = &mut self.gpu {
                gpu.resize(size);
            }
            let scale = scale as f32;
            if (
                self.canvas.width(),
                self.canvas.height(),
                self.canvas.scale(),
            ) != (w, h, scale)
            {
                let laid_out = (self.canvas.width(), self.canvas.height()) == (w, h);
                if self.canvas.scale() == scale {
                    // The masks stay valid, here and on the GPU.
                    self.canvas.resize_recorder(w, h);
                } else {
                    let largest = self.gpu.as_ref().map_or(8192, gpu::Gpu::largest_texture);
                    let mut canvas = Surface::scaled_recorder(w, h, scale, largest);
                    canvas.follow(&self.canvas);
                    self.canvas = canvas;
                    if let Some(gpu) = &mut self.gpu {
                        gpu.forget_atlas();
                    }
                }
                if !laid_out {
                    match (self.role, scene.shortcut_scene()) {
                        (Role::Main, _) => scene.resize(w, h),
                        (Role::Popout, Some(chat)) => chat.popout_resize(w, h),
                        (Role::Pip, Some(chat)) => chat.pip_resize(w, h),
                        _ => {}
                    }
                }
                if self.resizes.len() < 1024 {
                    self.resizes.push(started.elapsed());
                }
            }
            // Its frame is of the new size, so the display need not stretch
            // the last one.
            self.beat.at_once();
            self.window.request_redraw();
        }
        if !self.drawable {
            self.sync_access(scene);
        }
        Ok(())
    }

    /// The followed finger on the picture in picture, which took hold of
    /// what it `held` just now, goes on with it or lets go.
    fn carry(&mut self, scene: &mut Session, t: &Touch, held: Option<PipInput>, now: u64) {
        let edge = match held {
            Some(PipInput::Resize(edge)) => Some(edge),
            _ => None,
        };
        if held.is_some()
            && let Some((x, y)) = self.fingers.landed()
        {
            let at = LogicalPosition::new(x, y).to_physical(self.scale());
            self.carried = carry::Carry::new(&self.window, edge, at);
        }
        if let Some(carry) = &mut self.carried
            && t.phase != TouchPhase::Cancelled
            && carry.to(&self.window, t.location, now)
            && let Err(err) = self.resize(scene)
        {
            journal::write(&format!("Could not resize the picture in picture: {err}"))
        }
        if !self.fingers.busy() {
            self.carried = None
        }
    }

    fn fullscreen(&mut self, full: bool) {
        let full = full || self.wide;
        if self.full != full {
            self.full = full;
            self.turned = Some(Instant::now());
            self.window
                .set_fullscreen(full.then_some(winit::window::Fullscreen::Borderless(None)));
        }
    }
}

/// Draws what a window shows.
fn paint(role: Role, scene: &mut Session, s: &mut Surface) {
    match (role, scene.shortcut_scene()) {
        (Role::Main, _) => scene.draw(s),
        (Role::Popout, Some(chat)) => chat.draw_popout(s),
        (Role::Pip, Some(chat)) => chat.draw_pip(s),
        _ => {}
    }
}

/// The scene moves on once per moment, whichever window draws first. That
/// one shows what changed; says which others have to, main and stage.
fn tick(
    scene: &mut Session,
    ticked: &mut Option<(u64, Advance)>,
    now: u64,
    role: Role,
) -> [bool; 2] {
    let did = match *ticked {
        // Told already, but what moves goes on from each of its frames.
        Some((at, did)) if at == now => Advance {
            moving: did.moving,
            ..Advance::default()
        },
        _ => {
            let did = scene.advance(now);
            *ticked = Some((now, did));
            did
        }
    };
    others(did, role)
}

/// The windows, main and stage, that lack what the scene did while `role`
/// drew. What still moves is in the main window, which goes on by itself.
fn others(did: Advance, role: Role) -> [bool; 2] {
    [
        did.moving || did.main && role != Role::Main,
        did.stage && role != Role::Popout,
    ]
}

fn smoke_input(scene: &mut Session, frames: usize, w: u32, h: u32, now: u64) -> Result<()> {
    use stellarr_demo::Key;
    if frames == 1 {
        scene.open_sample();
    }
    let mut send = |event| scene.event(event, now);
    match frames {
        0 => {}
        1 => {
            send(Event::Scroll(-117));
        }
        3 => {
            send(Event::Move(w as i32 / 2, h as i32 - 50));
            send(Event::Down);
            send(Event::Up);
        }
        4 => {
            send(Event::Preedit("Cze".into()));
        }
        5 => {
            if !send(Event::Text("Cześć, Łódź!\n東京 🦀 Добрий день".into())) {
                return Err("Smoke test could not focus the composer".into());
            }
        }
        6 => {
            send(Event::Key(Key::Enter));
        }
        _ => {
            send(Event::Scroll(-33));
        }
    }
    Ok(())
}

struct State {
    #[cfg(target_os = "linux")]
    _drops: Option<stellarr_client::drops::Drops>,
    main: Win,
    popout: Option<Win>,
    pip: Option<Win>,
    scene: Session,
    start: Instant,
    /// The latest moment of the scene's clock that was given out.
    given: std::cell::Cell<u64>,
    ticked: Option<(u64, Advance)>,
    stage_bench: bool,
    probe: Option<Probe>,
    pacing: Option<pacing::Pacing>,
    /// The idle run's busy server: how often it sends an update, when the
    /// next is due and how many it has sent.
    traffic: Option<(Duration, Instant, u64)>,
    /// When the next attempt to replace a lost GPU device is due, and how
    /// many have failed so far.
    recovery: Option<(Instant, u32)>,
    /// The window with the keyboard focus, and the one holding the pointer
    /// for an activity page.
    focused: Option<Role>,
    holding: Option<Role>,
    calm: calm::Calm,
    /// Whether a finger was the main pointer when last looked.
    coarse: bool,
    place: place::Keeper,
    shelf: dock::Shelf,
    tray: Option<tray::Tray>,
    look: look::Look,
    /// What keeps the computer and its display on.
    awake: Awake,
    outside: outside::Outside,
    wake: EventLoopProxy<crate::Wake>,
    #[cfg(feature = "shots")]
    shots: shots::Control,
    /// Last, so that it goes last: the event loop is gone before the state
    /// is, and with it the connection to the display unless this keeps it.
    /// The windows do not, and a driver that says goodbye on a closed
    /// connection crashes, as NVIDIA's does on Wayland.
    #[cfg(target_os = "linux")]
    _display: winit::event_loop::OwnedDisplayHandle,
}

impl State {
    fn new(
        events: &ActiveEventLoop,
        mode: Mode,
        wake: EventLoopProxy<crate::Wake>,
    ) -> Result<Self> {
        let attributes = Window::default_attributes()
            .with_active(matches!(mode, Mode::Interactive | Mode::Pacing))
            .with_inner_size(LogicalSize::new(1280, 800))
            .with_min_inner_size(LogicalSize::<u32>::from(place::SMALLEST));
        // A person's window comes back where it was; the scripted runs keep
        // theirs, so they see the same everywhere.
        let (place, attributes) = if mode == Mode::Interactive && !cfg!(feature = "shots") {
            place::Keeper::open(events, attributes)
        } else {
            (Default::default(), attributes)
        };
        let look = look::Look::new(events, &wake);
        let attributes = attributes.with_theme(look.frame());
        // A second start finds the main window by its class.
        #[cfg(windows)]
        let attributes = winit::platform::windows::WindowAttributesExtWindows::with_class_name(
            attributes,
            instance::NAME,
        );
        let main = Win::open(
            events,
            Role::Main,
            attributes,
            "Stellarr".into(),
            wake.clone(),
            None,
            mode,
        )?;
        // A person's session eases a wheel's scroll; the scripted runs keep
        // theirs at once, so their frames stay the same.
        stellarr_demo::smooth_scrolling(matches!(mode, Mode::Interactive | Mode::Pacing));
        let pacing =
            (mode == Mode::Pacing).then(|| pacing::Pacing::new(&main.window, wake.clone()));
        let (w, h) = session::SIZE;
        let measured = matches!(mode, Mode::Benchmark | Mode::Idle);
        let sample = match &pacing {
            Some(pacing) => Some(pacing.rooms().scene(w, h)),
            None => measured.then(|| session::sample(w, h)),
        };
        let mut scene = Session::new(wake.clone(), sample, mode == Mode::Smoke);
        let stage_bench = measured && stage_bench::setup(&mut scene);
        #[cfg(target_os = "linux")]
        let drops = matches!(mode, Mode::Interactive | Mode::Pacing)
            .then(|| {
                let wake = wake.clone();
                stellarr_client::drops::Drops::follow(
                    events.owned_display_handle(),
                    &*main.window,
                    move |told| {
                        let _ = wake.send_event(Wake::Files(told));
                    },
                )
            })
            .flatten();
        let mut state = Self {
            #[cfg(target_os = "linux")]
            _drops: drops,
            main,
            popout: None,
            pip: None,
            scene,
            start: Instant::now(),
            given: Default::default(),
            ticked: None,
            stage_bench,
            probe: None,
            pacing,
            traffic: stage_bench::traffic()
                .filter(|_| mode == Mode::Idle && stage_bench)
                .map(|every| (every, Instant::now() + SETTLED, 0)),
            recovery: None,
            focused: None,
            holding: None,
            // The scripted runs draw the same frames on every system.
            calm: if mode.live() {
                calm::Calm::follow(wake.clone())
            } else {
                Default::default()
            },
            coarse: mode.live() && stellarr_client::system::coarse_pointer(),
            place,
            shelf: Default::default(),
            tray: None,
            look,
            awake: Awake::default(),
            // The keyboard of whoever runs a script is not asked about.
            outside: if cfg!(feature = "shots") {
                outside::Outside::shown()
            } else if mode == Mode::Interactive {
                outside::Outside::start(wake.clone(), wayland(events))
            } else {
                Default::default()
            },
            #[cfg(feature = "shots")]
            shots: Default::default(),
            wake,
            #[cfg(target_os = "linux")]
            _display: events.owned_display_handle(),
        };
        state.scene.coarse(state.coarse);
        state.scene.scheme(state.look.system_light());
        state.main.percent = state.place.zoom();
        state.main.resize(&mut state.scene)?;
        Ok(state)
    }

    /// The scene's clock, in milliseconds.
    fn now(&self) -> u64 {
        #[cfg(feature = "shots")]
        if let Some(at) = self.shots.held() {
            return at;
        }
        self.moment(Instant::now())
    }

    /// The scene's clock at `at`. A refresh is told a little after it was,
    /// so input may have come since; the clock does not go back for it.
    fn moment(&self, at: Instant) -> u64 {
        let ms = at.saturating_duration_since(self.start).as_millis() as u64;
        self.given.set(ms.max(self.given.get()));
        self.given.get()
    }

    fn windows_mut(&mut self) -> impl Iterator<Item = &mut Win> {
        [
            Some(&mut self.main),
            self.popout.as_mut(),
            self.pip.as_mut(),
        ]
        .into_iter()
        .flatten()
    }

    /// Whether a window has no device or a lost one.
    fn gpu_lost(&self) -> bool {
        [Some(&self.main), self.popout.as_ref(), self.pip.as_ref()]
            .into_iter()
            .flatten()
            .any(|w| w.gpu.as_ref().is_none_or(gpu::Gpu::lost))
    }

    /// Replaces a lost device for every window at once, since they share
    /// it. The old surfaces go first: a window takes one swap chain at a
    /// time. Until a new device comes up the windows keep their last
    /// picture, and the attempts space out.
    fn recover(&mut self, wake: &EventLoopProxy<Wake>) {
        if !self.gpu_lost() {
            self.recovery = None;
            return;
        }
        let now = Instant::now();
        if self.recovery.is_some_and(|(at, _)| now < at) {
            return;
        }
        for win in self.windows_mut() {
            win.gpu = None;
        }
        match self.rebuild(wake) {
            Ok(()) => {
                println!("A new GPU device took over");
                self.recovery = None;
                self.redraw(Cause::Input);
            }
            Err(err) => {
                for win in self.windows_mut() {
                    win.gpu = None;
                }
                let tries = self.recovery.map_or(0, |(_, n)| n) + 1;
                let wait = Duration::from_millis(250 << tries.min(4));
                eprintln!("No GPU device yet ({err}); trying again in {wait:?}");
                self.recovery = Some((now + wait, tries));
            }
        }
    }

    fn rebuild(&mut self, wake: &EventLoopProxy<Wake>) -> Result<()> {
        let window = self.main.window.clone();
        let main = pollster::block_on(gpu::Gpu::new(window, gpu_waker(wake.clone())))?;
        for win in [self.popout.as_mut(), self.pip.as_mut()]
            .into_iter()
            .flatten()
        {
            win.gpu = Some(main.another(win.window.clone())?);
        }
        self.main.gpu = Some(main);
        let Self {
            main,
            popout,
            pip,
            scene,
            ..
        } = self;
        for win in [Some(main), popout.as_mut(), pip.as_mut()]
            .into_iter()
            .flatten()
        {
            win.resize(scene)?;
        }
        Ok(())
    }

    fn role(&self, id: WindowId) -> Option<Role> {
        [Some(&self.main), self.popout.as_ref(), self.pip.as_ref()]
            .into_iter()
            .flatten()
            .find(|w| w.window.id() == id)
            .map(|w| w.role)
    }

    fn redraw(&self, cause: Cause) {
        for win in self.showing(cause).flatten() {
            win.window.request_redraw();
        }
    }
    /// The windows that show what `cause` changes.
    fn showing(&self, cause: Cause) -> impl Iterator<Item = Option<&Win>> {
        [Some(&self.main), self.popout.as_ref(), self.pip.as_ref()]
            .into_iter()
            .zip(redraws(cause, self.popout.is_some()))
            .map(|(win, wanted)| win.filter(|_| wanted))
    }

    fn sync_access(&mut self, role: Role) {
        let Self {
            main,
            popout,
            pip,
            scene,
            ..
        } = self;
        let win = match role {
            Role::Main => Some(main),
            Role::Popout => popout.as_mut(),
            Role::Pip => pip.as_mut(),
        };
        if let Some(win) = win {
            win.sync_access(scene)
        }
    }

    fn lose_popout(&mut self) {
        if let Some(win) = self.popout.take() {
            let call = self.scene.any_call().and_then(|chat| chat.voice.as_mut());
            win.input.gone(call)
        }
    }
    /// Closes a window besides the main one; the scene takes back what it
    /// showed.
    fn close(&mut self, role: Role) {
        match role {
            Role::Main => return,
            Role::Popout => {
                self.lose_popout();
                if let Some(chat) = self.scene.shortcut_scene() {
                    chat.popout_closed()
                }
            }
            Role::Pip => {
                self.pip = None;
                if let Some(chat) = self.scene.shortcut_scene() {
                    chat.pip_closed()
                }
            }
        }
        self.redraw(Cause::Input);
    }

    fn handle(
        &mut self,
        events: &ActiveEventLoop,
        id: WindowId,
        event: WindowEvent,
        mode: Mode,
    ) -> Result<()> {
        let Some(role) = self.role(id) else {
            return Ok(());
        };
        if let Some(pacing) = self.pacing.as_mut().filter(|_| role == Role::Main) {
            pacing.told(&event)
        }
        if let WindowEvent::Moved(_) = event
            && let Some(win) = self.win(role)
        {
            win.beat.moved(|| beat::refresh(&win.window))
        }
        match event {
            WindowEvent::Focused(true) => {
                self.focused = Some(role);
                self.outside.refresh();
                self.follow_keys(true);
                self.hand_talk_key(role);
                self.calm.refresh();
                self.sync_coarse();
                self.follow_scheme(events);
                if role == Role::Main {
                    let now = self.now();
                    if let Some(chat) = self.scene.shortcut_scene() {
                        chat.caret_back(now)
                    }
                    self.redraw(Cause::Input);
                }
            }
            WindowEvent::Focused(false) => {
                self.focused = self.focused.filter(|other| *other != role);
                self.follow_keys(true);
            }
            WindowEvent::Moved(_) | WindowEvent::Resized(_) if role == Role::Main => {
                self.place.moved()
            }
            // A held pointer stays where it was for the scene; only its
            // motion counts.
            WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorLeft { .. }
            | WindowEvent::CursorEntered { .. }
                if self.holding == Some(role) =>
            {
                return Ok(());
            }
            WindowEvent::RedrawRequested => return self.frame(events, role, mode),
            _ => {}
        }
        let now = self.now();
        if let (Some(pacing), WindowEvent::MouseWheel { .. }) = (&mut self.pacing, &event) {
            pacing.reported()
        }
        if mode == Mode::Interactive && self.pointed(role, &event, now) {
            return Ok(());
        }
        if role == Role::Main {
            return self.handle_main(events, event, mode, now);
        }
        if let Err(err) = self.handle_other(role, event, mode, now) {
            self.fail(role, &*err);
        }
        Ok(())
    }

    fn fail(&mut self, role: Role, err: &dyn std::error::Error) {
        journal::write(&format!("{role:?} window closed: {err}"));
        self.close(role);
    }

    /// A finger on a window, or the pointer in it, one of which the layout
    /// is for. True when that is all of the event.
    fn pointed(&mut self, role: Role, event: &WindowEvent, now: u64) -> bool {
        match event {
            WindowEvent::Touch(t) => {
                self.finger(role, Some(t), now);
                self.paste_chosen(role, now)
            }
            WindowEvent::CursorMoved { .. } => {
                if self.win(role).is_some_and(|win| win.fingers.echo()) {
                    return true;
                }
                if let Some(chat) = self.scene.shortcut_scene() {
                    chat.pointed_by_finger(false)
                }
                return false;
            }
            _ => return false,
        }
        true
    }

    /// Follows a finger on a window: by what the window told, or by the clock
    /// while it holds still.
    fn finger(&mut self, role: Role, told: Option<&Touch>, now: u64) {
        let Self {
            main,
            popout,
            pip,
            scene,
            ..
        } = self;
        let win = match role {
            Role::Main => Some(main),
            Role::Popout => popout.as_mut(),
            Role::Pip => pip.as_mut(),
        };
        let Some(win) = win else { return };
        if let Some(chat) = scene.shortcut_scene() {
            chat.pointed_by_finger(true)
        }
        let mut shown = Shown {
            scene: &mut *scene,
            role,
            now,
            changed: false,
            held: None,
        };
        let followed = told.filter(|t| win.fingers.follows(t.id));
        match told {
            Some(t) => {
                let scale = win.scale();
                win.fingers.touch(t, scale, now, &mut shown);
            }
            None => win.fingers.hold(now, &mut shown),
        }
        let (changed, busy, held) = (shown.changed, win.fingers.busy(), shown.held);
        if let Some(t) = followed
            && role == Role::Pip
        {
            win.carry(scene, t, held, now)
        }
        if changed {
            self.redraw(Cause::Input);
        }
        // What a finger came down on stays under it until it is done.
        if !busy {
            self.sync_coarse()
        }
    }

    /// Looks again which pointer is the computer's main one: a mouse may
    /// have come or gone, and a tablet its keyboard.
    fn sync_coarse(&mut self) {
        let coarse = stellarr_client::system::coarse_pointer();
        if std::mem::replace(&mut self.coarse, coarse) != coarse && self.scene.coarse(coarse) {
            self.redraw(Cause::Input);
        }
    }

    /// Lets the fingers that held still for long enough do what they hold
    /// for, and tells when the next one will have.
    fn hold_fingers(&mut self) -> Option<u64> {
        let now = self.now();
        let mut next = None;
        // Nothing comes of holding still on the picture in picture.
        for role in [Role::Main, Role::Popout] {
            let due = |s: &mut Self| s.win(role).and_then(|win| win.fingers.due());
            if due(self).is_some_and(|at| at <= now) {
                self.finger(role, None, now);
            }
            next = [next, due(self)].into_iter().flatten().min();
        }
        next
    }

    fn win(&mut self, role: Role) -> Option<&mut Win> {
        match role {
            Role::Main => Some(&mut self.main),
            Role::Popout => self.popout.as_mut(),
            Role::Pip => self.pip.as_mut(),
        }
    }

    fn handle_main(
        &mut self,
        events: &ActiveEventLoop,
        event: WindowEvent,
        mode: Mode,
        now: u64,
    ) -> Result<()> {
        let main = &mut self.main;
        main.adapter.process_event(&main.window, &event);
        match event {
            WindowEvent::Occluded(hidden) => {
                main.hidden = hidden;
                main.sync_access(&mut self.scene);
                if hidden {
                    main.beat.rest();
                    self.scene.hidden(now);
                } else {
                    main.window.request_redraw();
                }
            }
            WindowEvent::Focused(true) => main.window.request_redraw(),
            _ if mode == Mode::Interactive && main.input.quit(&event) => events.exit(),
            WindowEvent::CloseRequested if mode == Mode::Interactive => {
                if tray::hide(self.tray.is_some(), wayland(events)) {
                    self.close_main(events, mode)
                } else {
                    // A compositor without a tray or window hiding must
                    // leave the running call accessible in the task list.
                    main.window.set_minimized(true);
                }
            }
            WindowEvent::CloseRequested | WindowEvent::Destroyed => events.exit(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                main.resize(&mut self.scene)?;
                // Minimized on Windows: no size, and no word of being hidden.
                if !main.drawable {
                    self.scene.hidden(now)
                }
            }
            WindowEvent::HoveredFile(_) | WindowEvent::HoveredFileCancelled
                if mode == Mode::Interactive =>
            {
                main.input.hold_files();
                let over = matches!(event, WindowEvent::HoveredFile(_));
                if let Some(chat) = self.scene.shortcut_scene()
                    && chat.drop_hover(over)
                {
                    self.redraw(Cause::Input);
                }
            }
            _ if mode == Mode::Interactive => {
                self.scene.hold_shift(main.input.shift());
                let actions = main.input.route(event, main.scale(), self.scene.hears());
                let zoom = main.input.zoom.take();
                if std::mem::take(&mut main.input.full) {
                    self.toggle_full(Role::Main);
                }
                if let Some(by) = zoom {
                    self.zoom(by)?;
                }
                self.take_pasted(now);
                for action in actions {
                    if self.muted_already(&action) {
                        continue;
                    }
                    let hover = matches!(action, Event::Move(..) | Event::Leave);
                    if self.scene.event(action, now) {
                        let chat = self.scene.shortcut_scene();
                        let recoloured = chat.is_some_and(stellarr_demo::ChatScene::recoloured);
                        self.redraw(if hover && !recoloured {
                            Cause::Hover(Role::Main)
                        } else {
                            Cause::Input
                        });
                    }
                    self.main
                        .window
                        .set_cursor(cursor_icon(self.scene.cursor()));
                }
                self.paste_chosen(Role::Main, now);
            }
            _ => {}
        }
        Ok(())
    }
    /// Gives a field what the clipboard holds once its menu was told to
    /// paste, whether a mouse, a finger or a reader chose it.
    fn paste_chosen(&mut self, role: Role, now: u64) {
        if !self.scene.takes_paste() {
            return;
        }
        let pasted = if role == Role::Popout {
            // The stage's window has no field to take pasted files.
            let words = self.popout.as_mut().and_then(|win| win.input.paste(None));
            words.is_some_and(|words| self.scene.popout_event(words, now))
        } else {
            let chat = self.scene.shortcut_scene();
            let words = self.main.input.paste(chat.as_deref());
            self.take_pasted(now);
            words.is_some_and(|words| self.scene.event(words, now))
        };
        if pasted {
            self.redraw(Cause::Input);
        }
    }
    /// Pasted files go in one by one, as dropped ones do, and a pasted
    /// picture as one file.
    fn take_pasted(&mut self, now: u64) {
        let mut pasted = false;
        for path in std::mem::take(&mut self.main.input.pasted) {
            pasted |= self.scene.event(Event::Drop(path), now);
        }
        if let Some((width, height, rgba)) = self.main.input.picture.take()
            && let Some(chat) = self.scene.shortcut_scene()
        {
            pasted |= chat.paste_picture(width, height, rgba);
        }
        if pasted {
            self.redraw(Cause::Input);
        }
    }

    fn handle_other(&mut self, role: Role, event: WindowEvent, mode: Mode, now: u64) -> Result<()> {
        let Some(win) = (match role {
            Role::Popout => self.popout.as_mut(),
            _ => self.pip.as_mut(),
        }) else {
            return Ok(());
        };
        win.adapter.process_event(&win.window, &event);
        if let Some(carry) = &mut win.carried {
            carry.hear(&event)
        }
        match event {
            WindowEvent::Occluded(hidden) => {
                win.hidden = hidden;
                win.sync_access(&mut self.scene);
                if hidden {
                    win.beat.rest();
                } else {
                    win.window.request_redraw();
                }
            }
            WindowEvent::Focused(true) => win.window.request_redraw(),
            WindowEvent::CloseRequested | WindowEvent::Destroyed => self.close(role),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                win.resize(&mut self.scene)?
            }
            _ if mode != Mode::Interactive => {}
            _ if role == Role::Popout => {
                let scale = win.scale();
                let input = &mut win.input;
                // The talk key and the call's shortcuts work here as well.
                self.scene.hold_shift(input.shift());
                let actions = self
                    .scene
                    .shortcut_scene()
                    .and_then(|chat| {
                        chat.with_popout(|c| input.route(event, scale, Some(Hears::App(c))))
                    })
                    .unwrap_or_default();
                // The stage's window has no field to take pasted files.
                input.pasted.clear();
                input.picture = None;
                let zoom = input.zoom.take();
                if std::mem::take(&mut input.full) {
                    self.toggle_full(Role::Popout);
                }
                if let Some(by) = zoom {
                    self.zoom(by)?;
                }
                for action in actions {
                    if self.muted_already(&action) {
                        continue;
                    }
                    let hover = matches!(action, Event::Move(..) | Event::Leave);
                    if self.scene.popout_event(action, now) {
                        self.redraw(if hover {
                            Cause::Hover(Role::Popout)
                        } else {
                            Cause::Input
                        });
                    }
                }
                self.paste_chosen(Role::Popout, now);
                if let (Some(chat), Some(win)) = (self.scene.shortcut_scene(), &self.popout) {
                    win.window.set_cursor(cursor_icon(chat.popout_cursor()));
                }
            }
            _ => {
                if let WindowEvent::CursorMoved { position, .. } = event {
                    win.mouse = position;
                    if let Some(carry) = &mut win.carried
                        && carry.to(&win.window, position, now)
                    {
                        win.resize(&mut self.scene)?
                    }
                }
                let Some(action) = win.input.translate(event, win.scale()) else {
                    return Ok(());
                };
                if matches!(action, Event::Up | Event::Blur) {
                    win.carried = None
                }
                let Some(chat) = self.scene.shortcut_scene() else {
                    return Ok(());
                };
                match chat.pip_event(action) {
                    PipInput::Nothing => {}
                    PipInput::Redraw => win.window.request_redraw(),
                    // Where the platform cannot, the window stays put.
                    PipInput::Move => {
                        let _ = win.window.drag_window();
                    }
                    PipInput::Resize(edge) => {
                        let to = resize_edge(edge).0;
                        if win.window.drag_resize_window(to).is_err() {
                            win.carried = carry::Carry::new(&win.window, Some(edge), win.mouse)
                        }
                    }
                }
                win.window.set_cursor(match chat.pip_edge() {
                    Some(edge) => resize_edge(edge).1,
                    None if chat.pip_hot() => CursorIcon::Pointer,
                    None => CursorIcon::Default,
                });
            }
        }
        Ok(())
    }

    /// Whether a window has the keyboard that hears the call's keys itself.
    fn hears_keys(&self) -> bool {
        matches!(self.focused, Some(Role::Main | Role::Popout))
    }
    /// Has the call's keys looked for where no window of ours hears them:
    /// once per turn, and as the keyboard `moves` from a window or to one.
    fn follow_keys(&mut self, moves: bool) {
        let front = self.hears_keys();
        let v = self.scene.any_call().and_then(|chat| chat.voice.as_mut());
        self.outside.follow(v, front, moves)
    }
    /// The talk key held outside goes on being held in the window that got
    /// the keyboard.
    fn hand_talk_key(&mut self, role: Role) {
        let v = self.scene.any_call().and_then(|chat| chat.voice.as_ref());
        let talk = v.and_then(|v| self.outside.handed(v));
        if let (Some(talk), true) = (talk, self.hears_keys())
            && let Some(win) = self.win(role)
        {
            win.input.hold(talk)
        }
    }
    /// One of the call's keys was heard outside the windows, or how they are
    /// heard has changed.
    fn key_outside(&mut self, told: outside::Told) {
        use outside::{By, Told};
        use stellarr_client::voice::keys::TALK;
        self.outside.told(&told);
        let front = self.hears_keys();
        let Some(chat) = self.scene.any_call() else {
            return;
        };
        let redraw = match told {
            Told::Way(_) => true,
            Told::Refused => {
                if let Some(v) = &mut chat.voice {
                    v.outside_refused()
                }
                true
            }
            // The window hears that press as well, or did.
            Told::Key(_, true, By::Looking) if front => false,
            Told::Key(action, true, by) if action != TALK && self.outside.twice(action, by) => {
                false
            }
            Told::Key(action, down, _) => chat.key_outside(action, down),
        };
        if let Told::Key(TALK, false, _) = told {
            for win in self.windows_mut() {
                win.input.let_go()
            }
        }
        if redraw {
            self.redraw(Cause::Input)
        }
    }
    /// Whether a window's event is a mute the desktop told of just before.
    fn muted_already(&mut self, event: &Event) -> bool {
        match event {
            Event::Key(Key::VoiceCommand(n)) => {
                self.outside.twice(usize::from(*n), outside::By::Window)
            }
            _ => false,
        }
    }

    fn window(&self, role: Role) -> Option<&Window> {
        match role {
            Role::Main => Some(&*self.main.window),
            Role::Popout => self.popout.as_ref().map(|w| &*w.window),
            Role::Pip => self.pip.as_ref().map(|w| &*w.window),
        }
    }

    /// Keeps the system's pointer for an activity page that holds it, in
    /// the window with the focus, and tells the page whether it could. Once
    /// per turn.
    fn sync_pointer(&mut self) {
        let want = self
            .scene
            .shortcut_scene()
            .is_some_and(|chat| chat.pointer_lock());
        let target = self.focused.filter(|r| want && *r != Role::Pip);
        if target == self.holding {
            return;
        }
        if let Some(window) = self.holding.take().and_then(|r| self.window(r)) {
            pointer::free(window);
        }
        let held = target.is_some_and(|r| self.window(r).is_some_and(pointer::hold));
        if held {
            self.holding = target;
        }
        if let Some(chat) = self.scene.shortcut_scene() {
            chat.pointer_held(held)
        }
    }

    /// The held pointer moved.
    fn pointer_motion(&mut self, events: &ActiveEventLoop, delta: (f64, f64)) {
        let Some(window) = self.holding.and_then(|r| self.window(r)) else {
            return;
        };
        let (dx, dy) = pointer::motion(delta, window.scale_factor(), wayland(events));
        if let Some(chat) = self.scene.shortcut_scene() {
            chat.pointer_motion(dx, dy)
        }
    }

    /// Opens and closes the windows besides the main one to match what the
    /// scene wants, once per turn.
    fn sync_windows(&mut self, events: &ActiveEventLoop, wake: &EventLoopProxy<Wake>, mode: Mode) {
        let want = self.scene.windows();
        let mut changed = false;
        if want.popout != self.popout.is_some() {
            changed = true;
            self.lose_popout();
            if want.popout {
                let (w, h) = POPOUT_SIZE;
                let attributes = Window::default_attributes()
                    .with_active(mode == Mode::Interactive)
                    .with_theme(self.look.frame())
                    .with_inner_size(LogicalSize::new(w, h))
                    .with_min_inner_size(LogicalSize::new(320, 300));
                // The web's call window keeps the app's title.
                match Win::open(
                    events,
                    Role::Popout,
                    attributes,
                    "Stellarr".into(),
                    wake.clone(),
                    self.main.gpu.as_ref(),
                    mode,
                )
                .and_then(|mut win| {
                    win.percent = self.main.percent;
                    win.resize(&mut self.scene).map(|()| win)
                }) {
                    Ok(win) => self.popout = Some(win),
                    Err(err) => {
                        journal::write(&format!("Could not open the call's window: {err}"));
                        if let Some(chat) = self.scene.shortcut_scene() {
                            chat.popout_closed()
                        }
                    }
                }
            }
        }
        if want.raise
            && let Some(win) = &self.popout
        {
            win.window.set_minimized(false);
            win.window.focus_window();
            if wayland(events) {
                win.window
                    .request_user_attention(Some(UserAttentionType::Informational));
            }
        }
        // Settings asked for in the call's window open in the main one.
        if want.front {
            self.raise(events, mode);
        }
        match want.pip {
            Some(title) if self.pip.is_none() => {
                changed = true;
                let attributes = self.pip_attributes(mode);
                // Only Windows shows a window without the focus; elsewhere
                // the window you were in asks for it back.
                let had = [Some(&self.main), self.popout.as_ref()]
                    .into_iter()
                    .flatten()
                    .find(|w| w.window.has_focus())
                    .map(|w| w.window.clone());
                match Win::open(
                    events,
                    Role::Pip,
                    attributes,
                    title,
                    wake.clone(),
                    self.main.gpu.as_ref(),
                    mode,
                )
                .and_then(|mut win| win.resize(&mut self.scene).map(|()| win))
                {
                    Ok(win) => {
                        self.pip = Some(win);
                        if let Some(window) = had {
                            window.focus_window();
                        }
                    }
                    Err(err) => {
                        journal::write(&format!("Could not open the picture in picture: {err}"));
                        if let Some(chat) = self.scene.shortcut_scene() {
                            chat.pip_closed()
                        }
                    }
                }
            }
            Some(title) => {
                if let Some(win) = self.pip.as_mut().filter(|w| w.title != title) {
                    win.window.set_title(&title);
                    win.access.label(Some(title.clone()));
                    win.title = title;
                    win.sync_access(&mut self.scene);
                }
            }
            None => changed |= self.pip.take().is_some(),
        }
        if changed {
            self.redraw(Cause::Input);
        }
    }

    /// Over the other windows, without taking the focus, bottom right of
    /// the main window's screen, as a browser's picture in picture starts.
    fn pip_attributes(&self, mode: Mode) -> WindowAttributes {
        let (w, h) = PIP_SIZE;
        let attributes = Window::default_attributes()
            .with_decorations(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_active(false)
            .with_theme(self.look.frame())
            .with_inner_size(LogicalSize::new(w, h))
            .with_min_inner_size(LogicalSize::<u32>::from(PIP_LEAST));
        let Some(screen) = self
            .main
            .window
            .current_monitor()
            .filter(|_| mode == Mode::Interactive)
        else {
            return attributes;
        };
        // Clear of a taskbar or a dock.
        let scale = screen.scale_factor();
        let (at, size) = (screen.position(), screen.size());
        let x = at.x + size.width as i32 - (f64::from(w + 24) * scale) as i32;
        let y = at.y + size.height as i32 - (f64::from(h + 72) * scale) as i32;
        attributes.with_position(PhysicalPosition::new(x, y))
    }

    /// Makes everything larger or smaller, in the call's window as well: they
    /// are one page's to a browser. The picture in picture stays as it is.
    fn zoom(&mut self, by: zoom::Zoom) -> Result<()> {
        // A window too small for the whole of it shows less.
        let shown = (self.main.zoom * 100.).round() as u32;
        let percent = by.of(shown.min(self.main.percent));
        self.place.zoomed(percent);
        for win in [Some(&mut self.main), self.popout.as_mut()]
            .into_iter()
            .flatten()
        {
            win.percent = percent;
            win.resize(&mut self.scene)?;
        }
        Ok(())
    }

    /// F11, as in a browser: the window fills the screen, or leaves it along
    /// with the stage or the video that filled it. Escape takes back only
    /// what those asked for.
    fn toggle_full(&mut self, role: Role) {
        let Some(win) = (match role {
            Role::Popout => self.popout.as_mut(),
            _ => Some(&mut self.main),
        }) else {
            return;
        };
        let leaves = win.full;
        win.wide = !leaves;
        if leaves && let Some(chat) = self.scene.shortcut_scene() {
            if role == Role::Popout {
                chat.with_popout(ChatScene::leave_fullscreen);
            } else {
                chat.leave_fullscreen()
            }
        }
        self.redraw(Cause::Input);
    }

    /// On macOS a button in the window's frame and an entry of the menu bar
    /// fill the screen too. What they did counts as F11.
    fn follow_frames(&mut self) {
        // The system takes most of a second over it, and meanwhile the window
        // does not say what was last asked of it.
        let differs = |win: &Win| {
            win.full != win.window.fullscreen().is_some()
                && win
                    .turned
                    .is_none_or(|at| at.elapsed() > Duration::from_secs(1))
        };
        if differs(&self.main) {
            self.toggle_full(Role::Main);
        }
        if self.popout.as_ref().is_some_and(differs) {
            self.toggle_full(Role::Popout);
        }
    }

    fn sync_stage(&mut self) {
        if cfg!(target_os = "macos") {
            self.follow_frames();
        }
        let Self {
            main,
            popout,
            scene,
            ..
        } = self;
        let (mut full, mut popout_full) = (false, false);
        if let Some(chat) = scene.shortcut_scene() {
            chat.stage_visibility(main.hidden || !main.drawable, main.scale());
            chat.gif_visibility(!main.hidden && main.drawable && main.window.has_focus());
            if let Some(win) = popout.as_ref() {
                chat.popout_visibility(win.hidden || !win.drawable, win.scale());
            }
            full = chat.stage_fullscreen() || chat.clip_fullscreen();
            popout_full = chat.popout_fullscreen();
        }
        main.fullscreen(full);
        if let Some(win) = popout {
            win.fullscreen(popout_full);
        }
    }

    /// Keeps the computer and its display on for what goes on now, and tells
    /// the pages whether anybody sees them.
    fn keep_awake(&mut self, events: &ActiveEventLoop) {
        #[cfg(feature = "shots")]
        if self.shots.held().is_some() {
            return;
        }
        let Self {
            main,
            popout,
            scene,
            awake,
            ..
        } = self;
        // Only for a video is it worth a look whether its window is covered.
        let stage = popout.as_ref().is_some_and(Win::shows);
        let matters = scene.awake(main.shows(), stage).display || scene.pages_open();
        let now = Instant::now();
        let mut next = None;
        for win in [Some(&mut *main), popout.as_mut()].into_iter().flatten() {
            if !matters || !win.shows() {
                win.sight = Default::default();
                continue;
            }
            let due = win.sight.look(&win.window, win.frames, now);
            next = due.into_iter().chain(next).min();
        }
        if let Some(chat) = scene.shortcut_scene() {
            chat.window_seen(main.seen())
        }
        let stage = popout.as_ref().is_some_and(Win::seen);
        awake.keep(scene.awake(main.seen(), stage));
        if let Some(at) = next {
            let at = match events.control_flow() {
                ControlFlow::Poll => return,
                ControlFlow::Wait => at,
                ControlFlow::WaitUntil(due) => due.min(at),
            };
            events.set_control_flow(ControlFlow::WaitUntil(at));
        }
    }

    /// Redraws the windows whose next change is due while they show, with
    /// the focus or without: a browser tab in a window behind another one
    /// keeps its clock and its typing line moving.
    fn schedule(&mut self, events: &ActiveEventLoop) {
        events.set_control_flow(ControlFlow::Wait);
        // A held clock moves by the script's steps only.
        #[cfg(feature = "shots")]
        if self.shots.held().is_some() {
            return;
        }
        let held = self.hold_fingers();
        let shown = self.main.drawable && !self.main.hidden;
        let main_due = shown.then(|| self.scene.next_frame()).flatten();
        // Only what a check brings is worth a frame.
        let at = self.now();
        let (fresh, check) = if shown {
            self.scene.recheck(at)
        } else {
            Default::default()
        };
        if fresh {
            self.main.window.request_redraw();
        }
        // A frame that waits for its refresh is asked for already, unless
        // the refresh does not come.
        let now = Instant::now();
        for win in self.windows_mut().filter(|w| w.shows()) {
            if win.beat.late().is_some_and(|at| at <= now) {
                win.beat.missed(now);
                win.window.request_redraw();
            }
        }
        let popout_due = match (&self.popout, self.scene.shortcut_scene()) {
            (Some(win), Some(chat)) if win.drawable && !win.hidden => chat.popout_deadline(),
            _ => None,
        };
        // A picture of the call draws the windows that show it once it is
        // to be seen.
        let picture = (self.scene.shortcut_scene()).and_then(|chat| chat.stage_picture_due());
        let mut next = [check, held]
            .into_iter()
            .flatten()
            .min()
            .map(|ms| self.start + Duration::from_millis(ms));
        // What moves in a window, by what its last frame drew.
        let moving = |win: Option<&Win>| {
            win.filter(|w| w.drawable && !w.hidden && w.retry.is_none())
                .and_then(|w| w.canvas.next_frame())
        };
        let (popout, pip) = (self.popout.as_ref(), self.pip.as_ref());
        if let Some(due) = picture {
            for win in self.showing(Cause::Pictures).flatten() {
                if !win.shows() || win.retry.is_some() || win.beat.waits() {
                    // It looks at this again.
                } else if due <= now {
                    win.window.request_redraw();
                } else {
                    next = Some(next.map_or(due, |n| n.min(due)));
                }
            }
        }
        for (due, win) in [
            (main_due, Some(&self.main)),
            (popout_due, popout),
            (moving(Some(&self.main)), Some(&self.main)),
            (moving(popout), popout),
            (moving(pip), pip),
        ] {
            if let (Some(ms), Some(win)) = (due, win) {
                let deadline = self.start + Duration::from_millis(ms);
                if win.beat.waits() {
                    // The frame it waits for looks at this again.
                } else if deadline <= now {
                    win.window.request_redraw();
                } else {
                    next = Some(next.map_or(deadline, |n| n.min(deadline)));
                }
            }
        }
        for win in [Some(&self.main), self.popout.as_ref(), self.pip.as_ref()]
            .into_iter()
            .flatten()
            .filter(|w| w.drawable && !w.hidden)
        {
            if let Some(at) = win.beat.late() {
                next = Some(next.map_or(at, |n| n.min(at)));
                continue;
            }
            match win.retry {
                Some((at, _)) if at <= now => win.window.request_redraw(),
                Some((at, _)) => next = Some(next.map_or(at, |n| n.min(at))),
                None => {}
            }
        }
        if let Some((at, _)) = self.recovery {
            next = Some(next.map_or(at, |n| n.min(at)));
        }
        if let Some(at) = self.place.due() {
            next = Some(next.map_or(at, |n| n.min(at)));
        }
        // A window that does not show does not follow what plays, whose end
        // lets the computer sleep.
        if !shown && self.scene.heard() {
            let at = now + Duration::from_secs(1);
            next = Some(next.map_or(at, |n| n.min(at)));
        }
        if let Some(deadline) = next {
            events.set_control_flow(ControlFlow::WaitUntil(deadline));
        }
    }

    /// A window is asked for a frame. A covered or minimized one draws
    /// nothing; it draws again when it shows.
    fn frame(&mut self, events: &ActiveEventLoop, role: Role, mode: Mode) -> Result<()> {
        let Some(win) = self.win(role).filter(|win| win.shows()) else {
            return Ok(());
        };
        let at = match win.beat.turn(Instant::now()) {
            Turn::Wait => return Ok(()),
            Turn::Now => None,
            Turn::At(refresh) => Some(refresh),
        };
        match self.render(events, role, mode, at) {
            // A window besides the main one that fails closes alone.
            Err(err) if role != Role::Main => {
                self.fail(role, &*err);
                Ok(())
            }
            drawn => drawn,
        }
    }

    /// Draws a window: as things stand at its display's refresh `at`, or
    /// once it has a picture to draw into.
    fn render(
        &mut self,
        events: &ActiveEventLoop,
        role: Role,
        mode: Mode,
        at: Option<Instant>,
    ) -> Result<()> {
        // The scripted runs draw the same frames whatever they take.
        let scripted = (!mode.live()).then_some(self.main.frames as u64 * 16);
        let stage_bench = self.stage_bench && mode == Mode::Benchmark;
        if role == Role::Main && stage_bench {
            stage_bench::feed(&mut self.scene, self.main.frames);
        }
        // A held clock moves by the script's steps only.
        #[cfg(feature = "shots")]
        let held = self.shots.held();
        #[cfg(not(feature = "shots"))]
        let held = None;
        let Self {
            main,
            popout,
            pip,
            scene,
            ticked,
            calm,
            pacing,
            start,
            given,
            ..
        } = self;
        let mut pacing = pacing.as_mut().filter(|_| role == Role::Main);
        let win = match role {
            Role::Main => main,
            Role::Popout => match popout {
                Some(win) => win,
                None => return Ok(()),
            },
            Role::Pip => match pip {
                Some(win) => win,
                None => return Ok(()),
            },
        };
        let scale = win.scale();
        // A lost device waits for its replacement, which redraws.
        let Some(gpu) = win.gpu.as_mut().filter(|gpu| !gpu.lost()) else {
            return Ok(());
        };
        let asked = Instant::now();
        let frame = match gpu.acquire() {
            gpu::Acquired::Frame(frame) => {
                win.retry = None;
                frame
            }
            // The scripted runs keep going; a person's session waits a
            // little longer after each failure in a row, up to a second.
            gpu::Acquired::Retry if !mode.live() => {
                win.window.request_redraw();
                return Ok(());
            }
            gpu::Acquired::Retry => {
                let tries = win.retry.map_or(0, |(_, n)| n);
                let wait = Duration::from_millis(16 << tries.min(6));
                win.retry = Some((Instant::now() + wait, tries + 1));
                return Ok(());
            }
        };
        let started = Instant::now();
        // The surface may have kept the frame waiting for most of a refresh,
        // by another time for each, so what moves is drawn as it stands now.
        // In step with the display that is the refresh, which is even too,
        // but no earlier than what came in since.
        let now = held.or(scripted).unwrap_or_else(|| {
            let at = at.unwrap_or(started).saturating_duration_since(*start);
            (at.as_millis() as u64).max(given.get())
        });
        given.set(now.max(given.get()));
        let number = pacing.as_ref().map_or(0, |pacing| pacing.number());
        if role == Role::Main {
            if mode == Mode::Smoke {
                // `STELLARR_SMOKE_PANIC=n` panics while frame n is out, so
                // the run shows a panic is reported, not aborted.
                if std::env::var("STELLARR_SMOKE_PANIC").ok() == Some(win.frames.to_string()) {
                    panic!("panicking with frame {} acquired", win.frames);
                }
                smoke_input(
                    scene,
                    win.frames,
                    win.canvas.width(),
                    win.canvas.height(),
                    now,
                )?;
            } else if mode == Mode::Benchmark && !stage_bench {
                scene.event(Event::Scroll(-17), now);
            }
            scene.rescale(scale);
        }
        let reduce = scene.reduced_motion(calm.on());
        let turned = (scene.shortcut_scene())
            .is_some_and(|chat| chat.turn_stage_pictures(at.unwrap_or(started)));
        let behind = tick(scene, ticked, now, role);
        let moved = Instant::now();
        win.canvas.frame(now, reduce);
        win.canvas.draw_frame(|s| paint(role, scene, s));
        let drawn = Instant::now();
        gpu.submit(&frame, &win.canvas);
        let submitted = Instant::now();
        if !mode.live() {
            gpu.wait()?;
        }
        let completed = Instant::now();
        win.window.pre_present_notify();
        frame.present();
        let given = Instant::now();
        win.frames += 1;
        if mode.live() && role == Role::Main && win.frames == 1 {
            gpu.ahead();
            scene.first_frame()
        }
        if gpu.unfinished() {
            win.window.request_redraw();
        }
        let uploaded = gpu.uploaded();
        if mode == Mode::Smoke && role == Role::Main {
            let mut reference =
                Surface::scaled(win.canvas.width(), win.canvas.height(), win.canvas.scale());
            reference.follow(&win.canvas);
            paint(role, scene, &mut reference);
            gpu.verify(&reference)?;
            // `STELLARR_SMOKE_LOSE_GPU=n` loses the device after frame n,
            // as a driver reset would; the frames after it must match too.
            if std::env::var("STELLARR_SMOKE_LOSE_GPU").ok() == Some(win.frames.to_string()) {
                println!("Losing the GPU device after frame {}", win.frames);
                gpu.lose();
            }
        } else if stage_bench && win.frames == 1 {
            // Each window's first picture read back against the CPU's.
            let mut reference =
                Surface::scaled(win.canvas.width(), win.canvas.height(), win.canvas.scale());
            reference.follow(&win.canvas);
            paint(role, scene, &mut reference);
            print!("{role:?} window: ");
            if let Err(err) = gpu.verify(&reference) {
                println!("{err}");
            }
        }
        win.sync_access(scene);
        if let Some(pacing) = &mut pacing {
            let times = pacing::Times {
                asked,
                started,
                moved,
                painted: drawn,
                submitted,
                given,
                done: Instant::now(),
            };
            pacing.frame(
                number,
                *start + Duration::from_millis(now),
                &times,
                uploaded,
                scene.shortcut_scene().map(|chat| chat.scrolled_to()),
            );
            if let Some(room) = scene.shortcut_scene().and_then(|chat| chat.empty_room()) {
                pacing.empty(room)
            }
        }
        let mut done = false;
        match mode {
            Mode::Interactive | Mode::Idle | Mode::Pacing => {
                if role == Role::Main {
                    let caret = scene.ime_position();
                    if win.ime_allowed != caret.is_some() {
                        win.ime_allowed = caret.is_some();
                        win.window.set_ime_allowed(win.ime_allowed);
                    }
                    if let Some((x, y)) = caret {
                        win.window.set_ime_cursor_area(
                            LogicalPosition::new(f64::from(x) * win.zoom, f64::from(y) * win.zoom),
                            LogicalSize::new(1, 1),
                        );
                    }
                }
            }
            Mode::Smoke if role == Role::Main && win.frames == 8 => {
                println!("smoke-test OK: {} frames presented", win.frames);
                events.exit();
            }
            Mode::Benchmark if win.frames > 10 => {
                win.times.push([
                    drawn - started,
                    submitted - drawn,
                    submitted - started,
                    completed - submitted,
                ]);
                win.uploads.push((uploaded, win.canvas.refused_images()));
                // `STELLARR_BENCH_RESIZE=1` moves the right edge 40 px every
                // frame, so each frame follows a resize.
                if role == Role::Main && std::env::var_os("STELLARR_BENCH_RESIZE").is_some() {
                    let width = 1280 - 40 * (win.frames % 2) as u32;
                    let _ = win.window.request_inner_size(LogicalSize::new(width, 800));
                }
                done = role == Role::Main && win.times.len() == 120;
                if !done {
                    win.window.request_redraw();
                }
            }
            _ => win.window.request_redraw(),
        }
        if turned {
            // The other windows that show the call lack them.
            for win in self.showing(Cause::Pictures).flatten() {
                if win.role != role {
                    win.window.request_redraw();
                }
            }
        }
        if mode.live() && held.is_none() {
            for (win, behind) in [Some(&self.main), self.popout.as_ref()]
                .into_iter()
                .zip(behind)
            {
                if let Some(win) = win.filter(|_| behind) {
                    win.window.request_redraw();
                }
            }
        }
        if done {
            self.report();
            events.exit();
        }
        Ok(())
    }

    /// One turn of the idle probe: counts the wakeup, and at the end of a
    /// phase reports it and sets the window up for the next. False when
    /// done.
    fn idle(&mut self, events: &ActiveEventLoop, mode: Mode) -> bool {
        // The benchmark's updates wake the app as the worker's do.
        if let Some((every, due, sent)) = &mut self.traffic {
            if Instant::now() >= *due {
                stage_bench::update(&mut self.scene, *sent);
                *sent += 1;
                *due += *every;
                let _ = self.wake.send_event(Wake::Client);
            }
            let at = match events.control_flow() {
                ControlFlow::WaitUntil(at) => at.min(*due),
                _ => *due,
            };
            events.set_control_flow(ControlFlow::WaitUntil(at));
        }
        let (frames, stage) = (self.main.frames, self.popout.as_ref().map(|w| w.frames));
        let settled = self.start + SETTLED;
        if self.probe.is_none() && Instant::now() < settled {
            let at = match events.control_flow() {
                ControlFlow::WaitUntil(at) => at.min(settled),
                _ => settled,
            };
            events.set_control_flow(ControlFlow::WaitUntil(at));
            return true;
        }
        let probe = self
            .probe
            .get_or_insert_with(|| Probe::new(frames, stage.unwrap_or(0)));
        probe.wakeups += 1;
        let next = if Instant::now() < probe.deadline() {
            None
        } else if probe.advance(frames, stage) {
            Some(Probe::PHASES[probe.phase])
        } else {
            return false;
        };
        match next {
            None => {}
            Some("focused") => self.main.window.focus_window(),
            Some(_) => {
                // As the system says it when the window is covered.
                let id = self.main.window.id();
                if let Err(err) = self.handle(events, id, WindowEvent::Occluded(true), mode) {
                    eprintln!("{err}");
                    return false;
                }
            }
        }
        let deadline = self.probe.as_ref().map(Probe::deadline);
        if let Some(deadline) = deadline {
            let at = match events.control_flow() {
                ControlFlow::WaitUntil(at) => at.min(deadline),
                _ => deadline,
            };
            events.set_control_flow(ControlFlow::WaitUntil(at));
        }
        true
    }

    /// One step of the script of `--pacing`, taken as a person's input is.
    fn pace(&mut self, events: &ActiveEventLoop, step: pacing::Step) -> Result<()> {
        use pacing::Step;
        let id = self.main.window.id();
        let scale = self.main.scale();
        let now = self.now();
        let Some(pacing) = &mut self.pacing else {
            return Ok(());
        };
        let turned = |delta| WindowEvent::MouseWheel {
            device_id: DeviceId::dummy(),
            delta,
            phase: TouchPhase::Moved,
        };
        let event = match step {
            Step::Raise => {
                pacing.raise(&self.main.window);
                return Ok(());
            }
            Step::Part(part) => {
                pacing.begin(part);
                // Over the messages, which a wheel then scrolls.
                let size = self.main.window.inner_size();
                let position = PhysicalPosition::new(size.width / 2, size.height / 2).cast();
                WindowEvent::CursorMoved {
                    device_id: DeviceId::dummy(),
                    position,
                }
            }
            Step::Pixels(by) => turned(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
                0.,
                by * scale,
            ))),
            Step::Notch => {
                let delta = pacing::notch();
                pacing.begun(now, input::across(delta, scale).1);
                turned(delta)
            }
            Step::View(room) => {
                pacing.begun(now, 0.);
                if let Some(chat) = self.scene.shortcut_scene() {
                    chat.turn_view(room)
                }
                self.redraw(Cause::Input);
                return Ok(());
            }
            Step::Room(room) => {
                if let Some(chat) = self.scene.shortcut_scene() {
                    pacing.rooms().fill(room, chat)
                }
                self.redraw(Cause::Input);
                return Ok(());
            }
            Step::Picture(path, picture) => {
                if let Some(chat) = self.scene.shortcut_scene() {
                    chat.still(path, picture)
                }
                self.redraw(Cause::Input);
                return Ok(());
            }
            Step::End => {
                pacing.report(&self.main.window);
                events.exit();
                return Ok(());
            }
        };
        self.handle(events, id, event, Mode::Interactive)
    }

    fn report(&mut self) {
        let main = &self.main;
        println!(
            "120 samples after 10 warmups, {}x{} logical, {:?} physical. Wall times exclude acquire and present.",
            main.canvas.width(),
            main.canvas.height(),
            main.window.inner_size()
        );
        let mut held = Vec::new();
        for win in [
            Some(&mut self.main),
            self.popout.as_mut(),
            self.pip.as_mut(),
        ]
        .into_iter()
        .flatten()
        {
            let prefix = match win.role {
                Role::Main => "",
                Role::Popout => "popout ",
                Role::Pip => "pip ",
            };
            if win.role != Role::Main {
                println!(
                    "{:?} window: {} samples, {}x{} logical",
                    win.role,
                    win.times.len(),
                    win.canvas.width(),
                    win.canvas.height()
                );
            }
            let n = win.times.len();
            if n > 0 {
                let at = |q: usize| (n * q).div_ceil(100) - 1;
                for (i, name) in [
                    "CPU scene record",
                    "upload + instanced UI + blit submit",
                    "through submit",
                    "queue wait",
                ]
                .iter()
                .enumerate()
                {
                    win.times.sort_unstable_by_key(|sample| sample[i]);
                    println!(
                        "{prefix}{name}: p50={} p95={} p99={} us",
                        win.times[at(50)][i].as_micros(),
                        win.times[at(95)][i].as_micros(),
                        win.times[at(99)][i].as_micros()
                    );
                }
            }
            let n = win.resizes.len();
            if n > 1 {
                // The first one is the window opening.
                let resizes = &mut win.resizes[1..];
                resizes.sort_unstable();
                let at = |q: usize| ((n - 1) * q).div_ceil(100) - 1;
                println!(
                    "{prefix}resize, {} samples: p50={} p95={} us",
                    n - 1,
                    resizes[at(50)].as_micros(),
                    resizes[at(95)].as_micros()
                );
            }
            let n = win.uploads.len();
            if n > 0 {
                let at = |q: usize| (n * q).div_ceil(100) - 1;
                let left_out = win.uploads.iter().map(|u| u.1).max().unwrap_or(0);
                win.uploads.sort_unstable();
                println!(
                    "{prefix}uploaded a frame: p50={} p95={} KiB, pictures left out: {left_out}",
                    win.uploads[at(50)].0 / 1024,
                    win.uploads[at(95)].0 / 1024,
                );
            }
            let bytes = win.gpu.as_ref().map_or(0, gpu::Gpu::bytes);
            held.push(format!("{:?} {} KiB", win.role, bytes / 1024));
        }
        println!("GPU memory by window: {}", held.join(", "));
        if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
            for line in status
                .lines()
                .filter(|l| l.starts_with("VmRSS") || l.starts_with("VmHWM"))
            {
                println!("{}", line.split_whitespace().collect::<Vec<_>>().join(" "));
            }
        }
    }

    fn access_event(&mut self, event: accesskit_winit::Event, mode: Mode, now: u64) {
        let Some(role) = self.role(event.window_id) else {
            return;
        };
        let mut acted = false;
        {
            let Self {
                main,
                popout,
                pip,
                scene,
                ..
            } = self;
            let Some(win) = (match role {
                Role::Main => Some(main),
                Role::Popout => popout.as_mut(),
                Role::Pip => pip.as_mut(),
            }) else {
                return;
            };
            let scale = win.scale();
            // The picture in picture has nothing to act on.
            if let Some(request) = win.access.event(event.window_event)
                && role != Role::Pip
                && mode == Mode::Interactive
                && win.drawable
                && !win.hidden
                && win.window.has_focus()
            {
                let current = match role {
                    Role::Main => scene.snapshot(scale, true),
                    _ => scene.popout_snapshot(scale, true),
                };
                if let Some(item) = win.access.resolve(&request, &current)
                    && match role {
                        Role::Main => scene.focus_item(item),
                        _ => scene.popout_focus_item(item),
                    }
                {
                    if request.action == accesskit::Action::Click {
                        let press = item.press();
                        match role {
                            Role::Main => scene.event(press, now),
                            _ => scene.popout_event(press, now),
                        };
                    }
                    acted = true;
                }
            }
        }
        if acted {
            self.redraw(Cause::Input);
            self.paste_chosen(role, now);
        }
        self.sync_access(role);
    }
}

impl ApplicationHandler<Wake> for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        match State::new(events, self.mode, self.wake.clone()) {
            Ok(mut state) => {
                if let Some(updates) = &self.updates {
                    state.scene.follow_updates(updates.clone())
                }
                if !self.mode.live() {
                    events.set_control_flow(ControlFlow::WaitUntil(
                        state.start + Duration::from_secs(60),
                    ));
                }
                if self.mode == Mode::Interactive && !cfg!(feature = "shots") {
                    state.tray = tray::Tray::install(self.wake.clone());
                }
                self.state = Some(state);
                #[cfg(target_os = "macos")]
                if self.mode.live() {
                    let wake = self.wake.clone();
                    stellarr_client::dock::watch(move |told| {
                        let _ = wake.send_event(Wake::Dock(told));
                    });
                }
            }
            Err(err) => {
                self.error = Some(err);
                events.exit();
            }
        }
    }

    fn user_event(&mut self, events: &ActiveEventLoop, event: Wake) {
        let Some(s) = &mut self.state else { return };
        // Before the clock is looked at, which would then be past it.
        if let Wake::Beat(role, at) = event {
            if let Some(win) = s.win(role)
                && win.beat.refreshed(at, Instant::now())
            {
                win.window.request_redraw();
            }
            return;
        }
        let now = s.now();
        match event {
            Wake::Beat(..) => {}
            Wake::Client => {
                #[cfg(feature = "shots")]
                {
                    s.shots.received += 1;
                }
                match s.scene.receive(now) {
                    Some(cause) => s.redraw(cause),
                    // What only a reader is told needs no frame.
                    None => {
                        s.sync_access(Role::Main);
                        s.sync_access(Role::Popout)
                    }
                }
            }
            Wake::Accessibility(e) => s.access_event(e, self.mode, now),
            // The next turn sees the loss and recovers.
            Wake::Gpu => {}
            Wake::Raise => s.raise(events, self.mode),
            Wake::Quit => events.exit(),
            Wake::TrayStartup => {
                if let Some(tray) = &mut s.tray {
                    tray.toggle(self.wake.clone());
                }
            }
            Wake::StartupRead => {
                if let Some(tray) = &mut s.tray {
                    tray.complete();
                }
                if let Some(on) = stellarr_client::chat_ops::admin::startup::known()
                    && let Some(chat) = s.scene.shortcut_scene()
                {
                    chat.startup_changed(on);
                    s.redraw(Cause::Input);
                }
            }
            Wake::Updates => {
                s.scene.updates_changed();
                s.redraw(Cause::Room)
            }
            Wake::Restart => {
                self.restart = true;
                events.exit()
            }
            Wake::Calm => s.redraw(Cause::Input),
            Wake::Pace(step) => {
                let (name, from) = (step.name(), Instant::now());
                if let Err(err) = s.pace(events, step) {
                    self.error = Some(err);
                    events.exit();
                } else if let (Some(name), Some(pacing)) = (name, &mut s.pacing) {
                    pacing.took(name, from.elapsed())
                }
            }
            #[cfg(windows)]
            Wake::Scheme => s.follow_scheme(events),
            #[cfg(target_os = "macos")]
            Wake::Dock(told) => s.told(events, told, self.mode),
            Wake::Outside(told) => s.key_outside(told),
            #[cfg(target_os = "linux")]
            Wake::Files(told) => {
                let id = s.main.window.id();
                for event in files_told(told) {
                    self.window_event(events, id, event)
                }
            }
            #[cfg(feature = "shots")]
            Wake::Shots(line) => s.shots(events, &line),
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        // Someone who starts the app again from here on gets a new copy.
        if let Some(served) = &self.served {
            served.quit()
        }
        // A security key that waits for a touch would blink on for nobody.
        #[cfg(target_os = "macos")]
        stellarr_client::let_security_keys_go(Duration::from_millis(700));
        // An activity's helper closes with the app rather than being cut off.
        if let Some(s) = &mut self.state {
            s.place.settle(&s.main.window, true);
            let now = s.start.elapsed().as_millis() as u64;
            s.scene.close(now, Duration::from_millis(1500));
            s.scene.stop_activities(Duration::from_millis(1500));
        }
    }
    fn device_event(&mut self, events: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        let Some(s) = &mut self.state else { return };
        match event {
            DeviceEvent::MouseMotion { delta } => s.pointer_motion(events, delta),
            DeviceEvent::Added | DeviceEvent::Removed => s.sync_coarse(),
            _ => {}
        }
    }
    fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(state) = &mut self.state else { return };
        let by_hand = |p: &pacing::Pacing| p.part() == Some(pacing::Part::Hand);
        let mode = match self.mode {
            Mode::Pacing if state.pacing.as_ref().is_some_and(by_hand) => Mode::Interactive,
            mode => mode,
        };
        if let Err(err) = state.handle(events, id, event, mode) {
            self.error = Some(err);
            events.exit();
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        #[cfg(target_os = "macos")]
        stellarr_client::menu::sync();
        let interactive = self.mode == Mode::Interactive;
        if let Some(s) = &mut self.state {
            if let Some(tray) = &mut s.tray {
                tray.sync();
            }
            s.scene.keep_drafts();
            s.recover(&self.wake);
            if interactive {
                let now = s.start.elapsed().as_millis() as u64;
                let hidden = s.main.hidden || !s.main.drawable;
                if s.scene.notifications(&s.main.window, hidden, now) {
                    s.front(events, self.mode);
                }
            }
            s.sync_frames();
            s.place.settle(&s.main.window, false);
            s.sync_windows(events, &self.wake, self.mode);
            if interactive {
                s.sync_pointer();
                s.follow_keys(false);
                s.scene.hold_updates();
            }
            if self.mode.live() {
                s.sync_stage();
                s.schedule(events);
                // Last, as what played may have ended just now.
                s.keep_awake(events);
                s.follow_close(events, false, self.mode);
            }
            if self.mode == Mode::Idle && !s.idle(events, self.mode) {
                end(events);
            }
        }
        if self.mode.live() {
            return;
        }
        if let Some((at, _)) = self.state.as_ref().and_then(|s| s.recovery) {
            events.set_control_flow(ControlFlow::WaitUntil(at));
        }
        if self
            .state
            .as_ref()
            .is_some_and(|s| s.start.elapsed() >= Duration::from_secs(60))
        {
            self.error = Some("Timed out waiting for native frames".into());
            end(events);
        }
    }
}

/// Ends the loop from `about_to_wait`. winit on Windows looks whether to end
/// only after the wait that follows, so that wait must not last.
fn end(events: &ActiveEventLoop) {
    events.set_control_flow(ControlFlow::Poll);
    events.exit();
}

/// The mark and the name every window shows the desktop: the Wayland app
/// id and the X11 class are the one a .desktop file names in
/// StartupWMClass, so all windows group under the app's launcher.
fn brand(attributes: WindowAttributes) -> WindowAttributes {
    let icon = stellarr_client::mascot::window_icon()
        .and_then(|(w, h, rgba)| winit::window::Icon::from_rgba(rgba, w, h).ok());
    #[cfg(windows)]
    let attributes = winit::platform::windows::WindowAttributesExtWindows::with_taskbar_icon(
        attributes,
        icon.clone(),
    );
    #[cfg(target_os = "linux")]
    let attributes = winit::platform::wayland::WindowAttributesExtWayland::with_name(
        attributes,
        instance::NAME,
        instance::NAME,
    );
    attributes.with_window_icon(icon)
}

/// What `--version` prints, as command-line tools print theirs.
fn version() -> String {
    format!("stellarr-desktop {}", env!("CARGO_PKG_VERSION"))
}

fn main() -> std::process::ExitCode {
    use std::io::Write;
    // A windowless Windows build answers in the terminal it was started from.
    let answer = || {
        #[cfg(windows)]
        stellarr_client::system::attach_console();
    };
    let mut finish = false;
    let mode = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => Mode::Interactive,
        // From the app itself, as it quits.
        [arg] if arg == stellarr_updater::FINISH => {
            finish = true;
            Mode::Interactive
        }
        [arg] if arg == "--smoke-test" => Mode::Smoke,
        [arg] if arg == "--benchmark" => Mode::Benchmark,
        [arg] if arg == "--idle" => Mode::Idle,
        [arg] if arg == "--pacing" => Mode::Pacing,
        [arg] if arg == "--version" || arg == "-V" => {
            answer();
            let _ = writeln!(std::io::stdout(), "{}", version());
            return std::process::ExitCode::SUCCESS;
        }
        [arg] if arg == "--logs" => {
            answer();
            return match journal::save(env!("CARGO_PKG_VERSION")) {
                Ok(path) => {
                    println!("{}", path.display());
                    std::process::ExitCode::SUCCESS
                }
                Err(why) => {
                    eprintln!("The logs were not saved: {why}");
                    std::process::ExitCode::FAILURE
                }
            };
        }
        [arg] if arg == "--engine-test" => {
            answer();
            return match stellarr_demo::ChatScene::check_engine() {
                Ok(said) => {
                    println!("engine-test OK: {said}");
                    std::process::ExitCode::SUCCESS
                }
                Err(why) => {
                    println!("engine-test failed: {why}");
                    std::process::ExitCode::FAILURE
                }
            };
        }
        _ => {
            answer();
            eprintln!(
                "Usage: stellarr-desktop [--smoke-test | --engine-test | --benchmark | --idle | --pacing | --logs | --version]"
            );
            return std::process::ExitCode::from(2);
        }
    };
    let log = journal::start(env!("CARGO_PKG_VERSION"));
    fatal::install_hook();
    stellarr_demo::describe_app(
        env!("CARGO_PKG_VERSION"),
        log.as_ref().map(|path| path.display().to_string()),
    );
    // Before any window, so a dialog about a failed start speaks it too.
    session::choose_locale();
    let error = match std::panic::catch_unwind(|| run(mode, finish)) {
        Ok(Ok(())) => {
            journal::note("closed");
            journal::flush();
            return std::process::ExitCode::SUCCESS;
        }
        Ok(Err(error)) => {
            let plain = fatal::plain(&*error);
            (error.to_string(), plain)
        }
        // The hook has put the panic in the log already.
        Err(_) => (
            "the window's thread panicked".into(),
            Some(fatal::internal()),
        ),
    };
    settle_pages();
    // Only someone at the screen gets a dialog; a smoke test or a benchmark
    // must not wait on one, nor who puts the version before back.
    fatal::report(&error.0, error.1, log.as_deref(), |title, text| {
        if mode == Mode::Interactive && !updates::unproven() {
            fatal::dialog(title, text)
        }
    });
    std::process::ExitCode::FAILURE
}

/// Waits up to a second for the helpers of the activity pages, which their
/// scene told to close as it went, and notes how that went: a page left
/// running would play on, with sound and network, behind the dialog.
fn settle_pages() {
    let waited = std::panic::catch_unwind(|| {
        stellarr_demo::ChatScene::wait_for_pages(Duration::from_secs(1))
    });
    let line = match waited {
        Ok((0, _)) => return,
        Ok((ran, 0)) => format!("activity pages closed before the dialog: {ran}"),
        Ok((ran, left)) => format!(
            "activity pages closed before the dialog: {} of {ran}; the rest close with the app",
            ran.saturating_sub(left)
        ),
        Err(_) => "activity pages could not be checked before the dialog".into(),
    };
    journal::note(line);
}

/// `finish` is a start that only has to change the version, see [updates].
fn run(mode: Mode, finish: bool) -> Result<()> {
    // One copy per person; tests and benchmarks run beside it.
    let claim = if finish {
        instance::claim_after
    } else {
        instance::claim
    };
    let claim = match (mode == Mode::Interactive).then(claim) {
        Some(instance::Start::Second) => {
            journal::write("Stellarr already runs; it was asked to come forward.");
            return Ok(());
        }
        Some(instance::Start::First(claim)) => claim,
        None => None,
    };
    let own = mode == Mode::Interactive && !cfg!(feature = "shots");
    let updates = own.then(updates::open).flatten();
    let claim = match &updates {
        Some(updates) => match updates::settle(updates, finish, claim) {
            Some(claim) => claim,
            None => return Ok(()),
        },
        None => claim,
    };
    // Only an interactive session keeps encryption keys between sign-ins.
    if matches!(mode, Mode::Interactive) {
        stellarr_client::keep_on_device();
        stellarr_client::chat_ops::saves::tidy();
    }
    if mode.live() {
        stellarr_ui::text::find_fonts()
    }
    let events = EventLoop::<Wake>::with_user_event().build()?;
    events.set_control_flow(ControlFlow::Wait);
    if matches!(mode, Mode::Interactive) {
        let wake = events.create_proxy();
        stellarr_client::drafts::start(move || {
            let _ = wake.send_event(Wake::Client);
        });
    }
    let served = claim.map(|claim| {
        let wake = events.create_proxy();
        claim.serve(move || wake.send_event(Wake::Raise).is_ok())
    });
    #[cfg(feature = "shots")]
    shots::listen(events.create_proxy());
    let mut app = App {
        wake: events.create_proxy(),
        mode,
        state: None,
        served,
        error: None,
        updates,
        restart: false,
    };
    events.run_app(&mut app)?;
    if let Some(error) = app.error {
        return Err(error);
    }
    if let Some(updates) = &app.updates {
        // It ran and closed as it should, with or without a window seen.
        updates::begun(updates);
        if app.restart
            && let Err(why) = updates.hand_over()
        {
            journal::write(&format!("the restart did not begin: {why}"));
        }
    }
    let required = match mode {
        Mode::Interactive | Mode::Idle | Mode::Pacing => 0,
        Mode::Smoke => 8,
        Mode::Benchmark => 130,
    };
    if app.state.as_ref().map_or(0, |s| s.main.frames) < required {
        return Err("Window closed before all frames were presented".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_draw_only_the_windows_showing_them() {
        // The stage in the main window: it and the pinned screen.
        assert_eq!(redraws(Cause::Pictures, false), [true, false, true]);
        // The stage in its own window: the main one waits.
        assert_eq!(redraws(Cause::Pictures, true), [false, true, true]);
        assert_eq!(redraws(Cause::Update, true), [true, true, false]);
        assert_eq!(
            redraws(Cause::Hover(Role::Popout), true),
            [false, true, false]
        );
        assert_eq!(redraws(Cause::Hover(Role::Pip), true), [false, false, true]);
        assert_eq!(redraws(Cause::Input, false), [true, true, true]);
    }

    #[test]
    fn a_tick_draws_only_the_windows_that_lack_what_it_did() {
        let moving = Advance {
            moving: true,
            ..Advance::default()
        };
        let main = Advance {
            main: true,
            ..Advance::default()
        };
        let stage = Advance {
            stage: true,
            ..Advance::default()
        };
        for role in [Role::Main, Role::Popout, Role::Pip] {
            // The stage's window rests while something in the main one moves.
            assert_eq!(others(moving, role), [true, false]);
            assert_eq!(others(Advance::default(), role), [false, false]);
        }
        // The window that drew it has it.
        assert_eq!(others(main, Role::Main), [false, false]);
        assert_eq!(others(main, Role::Popout), [true, false]);
        assert_eq!(others(stage, Role::Main), [false, true]);
        assert_eq!(others(stage, Role::Popout), [false, false]);
    }

    #[test]
    fn what_only_the_room_shows_leaves_the_stage_be() {
        // The stage in its own window and a screen pinned: a message
        // draws the main window alone.
        assert_eq!(redraws(Cause::Room, true), [true, false, false]);
        assert_eq!(redraws(Cause::Room, false), [true, false, false]);
        // Two causes draw every window either draws.
        for popped in [false, true] {
            for a in [Cause::Pictures, Cause::Room, Cause::Update, Cause::Input] {
                for b in [Cause::Pictures, Cause::Room, Cause::Update, Cause::Input] {
                    let (x, y) = (redraws(a, popped), redraws(b, popped));
                    let drawn = redraws(a.and(b), popped);
                    for ((drawn, x), y) in drawn.into_iter().zip(x).zip(y) {
                        assert!(drawn || !(x || y), "{a:?} and {b:?}");
                    }
                }
            }
        }
        assert_eq!(Cause::Room.and(Cause::Update), Cause::Update);
        assert_eq!(both(None, Some(Cause::Room)), Some(Cause::Room));
        assert_eq!(both(None, None), None);
    }

    /// The libraries a 64-bit PE image imports, lower-cased, as its import
    /// directory lists them.
    fn imports(image: &[u8]) -> Vec<String> {
        let u16_at = |at: usize| usize::from(u16::from_le_bytes([image[at], image[at + 1]]));
        let u32_at = |at: usize| {
            u32::from_le_bytes([image[at], image[at + 1], image[at + 2], image[at + 3]]) as usize
        };
        let pe = u32_at(0x3c);
        assert_eq!(&image[pe..pe + 4], b"PE\0\0");
        let optional = pe + 24;
        assert_eq!(u16_at(optional), 0x20b, "a 64-bit image");
        let sections = optional + u16_at(pe + 20);
        // Where an address in the loaded image sits in the file.
        let offset = |rva: usize| {
            (0..u16_at(pe + 6))
                .map(|i| sections + i * 40)
                .find_map(|s| {
                    let (size, start, raw) = (u32_at(s + 8), u32_at(s + 12), u32_at(s + 20));
                    if (start..start + size).contains(&rva) {
                        Some(rva - start + raw)
                    } else {
                        None
                    }
                })
                .expect("an address inside a section")
        };
        // The import directory is the second data directory. Each entry
        // names one library; an empty entry ends the list.
        let mut entry = offset(u32_at(optional + 120));
        let mut names = Vec::new();
        while u32_at(entry + 12) != 0 {
            let name = &image[offset(u32_at(entry + 12))..];
            let end = name
                .iter()
                .position(|&b| b == 0)
                .expect("a terminated name");
            names.push(String::from_utf8_lossy(&name[..end]).to_ascii_lowercase());
            entry += 20;
        }
        names
    }

    #[test]
    fn imports_are_read_from_the_import_directory() {
        let mut image = vec![0u8; 0x400];
        let mut put = |at: usize, bytes: &[u8]| image[at..at + bytes.len()].copy_from_slice(bytes);
        put(0x3c, &0x40u32.to_le_bytes());
        put(0x40, b"PE\0\0");
        // One section, after an optional header of 240 bytes.
        put(0x46, &1u16.to_le_bytes());
        put(0x54, &240u16.to_le_bytes());
        put(0x58, &0x20bu16.to_le_bytes());
        put(0x58 + 120, &0x1000u32.to_le_bytes());
        let section = 0x58 + 240;
        put(section + 8, &0x200u32.to_le_bytes());
        put(section + 12, &0x1000u32.to_le_bytes());
        put(section + 20, &0x200u32.to_le_bytes());
        // Two entries, then the empty one.
        put(0x200 + 12, &0x1100u32.to_le_bytes());
        put(0x200 + 32, &0x1120u32.to_le_bytes());
        put(0x300, b"KERNEL32.dll\0");
        put(0x320, b"VCRUNTIME140.dll\0");
        assert_eq!(imports(&image), ["kernel32.dll", "vcruntime140.dll"]);
    }

    /// `.cargo/config.toml` links the C runtime into the executable, so it
    /// imports no Visual C++ runtime library. This reads the test's own
    /// executable, built with the same setting; the package job checks the
    /// shipped one with dumpbin.
    #[cfg(all(windows, target_env = "msvc"))]
    #[test]
    fn the_c_runtime_is_inside_the_executable() {
        let names = imports(&std::fs::read(std::env::current_exe().unwrap()).unwrap());
        assert!(names.iter().any(|name| name == "kernel32.dll"), "{names:?}");
        let runtime = names
            .iter()
            .any(|name| name.starts_with("vcruntime") || name.starts_with("msvcp"));
        assert!(!runtime, "{names:?}");
    }

    #[test]
    fn every_edge_resizes_its_own_way() {
        let edges = [
            Edge::North,
            Edge::South,
            Edge::East,
            Edge::West,
            Edge::NorthEast,
            Edge::NorthWest,
            Edge::SouthEast,
            Edge::SouthWest,
        ];
        let ways: std::collections::HashSet<_> = edges
            .iter()
            .map(|&e| {
                let (direction, cursor) = resize_edge(e);
                format!("{direction:?} {cursor:?}")
            })
            .collect();
        assert_eq!(ways.len(), edges.len());
        assert_eq!(resize_edge(Edge::SouthEast).0, ResizeDirection::SouthEast);
    }
}
