#![forbid(unsafe_code)]
#![cfg_attr(all(windows, feature = "windows-gui"), windows_subsystem = "windows")]
mod accessibility;
mod gpu;
mod input;
mod notices;
mod quads;
mod session;
use session::Session;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use stellarr_demo::{
    Cursor, Edge, Event, PIP_SIZE, POPOUT_SIZE, PipInput, accessibility::Snapshot,
};
use stellarr_ui::paint::Surface;
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalPosition, LogicalSize, PhysicalPosition},
    event::WindowEvent,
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
}

enum Wake {
    Client,
    Accessibility(accesskit_winit::Event),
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
    /// The smallest canvas the window's view lays out at.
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
        Cause::Update => [true, true, false],
        Cause::Hover(role) => [role == Role::Main, role == Role::Popout, role == Role::Pip],
        Cause::Input => [true, true, true],
    }
}

fn cursor_icon(cursor: Cursor) -> CursorIcon {
    match cursor {
        Cursor::Default => CursorIcon::Default,
        Cursor::Pointer => CursorIcon::Pointer,
        Cursor::Text => CursorIcon::Text,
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
}
#[cfg(not(feature = "stage-bench"))]
mod stage_bench {
    use crate::session::Session;
    pub fn setup(_: &mut Session) -> bool {
        false
    }
    pub fn feed(_: &mut Session, _: usize) {}
}

struct App {
    wake: EventLoopProxy<crate::Wake>,
    mode: Mode,
    state: Option<State>,
    error: Option<Box<dyn std::error::Error>>,
}

/// One window: its surface, canvas, input and reader tree.
struct Win {
    role: Role,
    adapter: accesskit_winit::Adapter,
    access: accessibility::Bridge,
    window: Arc<Window>,
    gpu: gpu::Gpu,
    canvas: Surface,
    input: input::Input,
    drawable: bool,
    hidden: bool,
    full: bool,
    ime_allowed: bool,
    title: String,
    frames: usize,
    times: Vec<[Duration; 4]>,
}

impl Win {
    /// Opens a window. Its reader adapter comes before it shows, and a
    /// window after the first draws with the first one's device.
    fn open(
        events: &ActiveEventLoop,
        role: Role,
        attributes: WindowAttributes,
        title: String,
        wake: EventLoopProxy<crate::Wake>,
        first: Option<&gpu::Gpu>,
    ) -> Result<Self> {
        let window = Arc::new(
            events.create_window(attributes.with_visible(false).with_title(title.as_str()))?,
        );
        let adapter = accesskit_winit::Adapter::with_event_loop_proxy(events, &window, wake);
        window.set_visible(true);
        let gpu = match first {
            Some(gpu) => gpu.another(window.clone())?,
            None => pollster::block_on(gpu::Gpu::new(window.clone()))?,
        };
        let mut access = accessibility::Bridge::default();
        if role == Role::Pip {
            access.label(Some(title.clone()));
        }
        // The main view starts at the session's size; the others take theirs
        // from the window.
        let canvas = match role {
            Role::Main => Surface::recorder(1280, 800),
            _ => Surface::recorder(1, 1),
        };
        Ok(Self {
            role,
            adapter,
            access,
            window,
            gpu,
            canvas,
            input: Default::default(),
            drawable: false,
            hidden: false,
            full: false,
            ime_allowed: false,
            title,
            frames: 0,
            times: Vec::new(),
        })
    }

    fn sync_access(&mut self, scene: &mut Session) {
        let scale = self.window.scale_factor();
        let visible = self.drawable && !self.hidden;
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
        let size = self.window.inner_size();
        self.drawable = size.width > 0 && size.height > 0;
        if self.drawable {
            let logical = size.to_logical::<u32>(self.window.scale_factor());
            let (fw, fh) = self.role.floor();
            let (w, h) = (logical.width.max(fw), logical.height.max(fh));
            self.gpu.resize(size, w, h)?;
            if (self.canvas.width(), self.canvas.height()) != (w, h) {
                self.canvas = Surface::recorder(w, h);
                match (self.role, scene.shortcut_scene()) {
                    (Role::Main, _) => scene.resize(w, h),
                    (Role::Popout, Some(chat)) => chat.popout_resize(w, h),
                    (Role::Pip, Some(chat)) => chat.pip_resize(w, h),
                    _ => {}
                }
            }
            self.window.request_redraw();
        }
        if !self.drawable {
            self.sync_access(scene);
        }
        Ok(())
    }

    fn fullscreen(&mut self, full: bool) {
        if self.full != full {
            self.full = full;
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

/// The scene moves on once per moment, whichever window draws first.
fn tick(scene: &mut Session, ticked: &mut Option<(u64, bool)>, now: u64) -> bool {
    match *ticked {
        Some((at, animating)) if at == now => animating,
        _ => {
            let animating = scene.tick(now);
            *ticked = Some((now, animating));
            animating
        }
    }
}

fn smoke_input(scene: &mut Session, frames: usize, w: u32, h: u32, now: u64) -> Result<()> {
    use stellarr_demo::Key;
    let mut send = |event| scene.event(event, now);
    match frames {
        0 => {}
        1 => {
            send(Event::Tab { reverse: true });
            send(Event::Key(Key::Enter));
            send(Event::Scroll(-117));
        }
        2 => {
            send(Event::Tab { reverse: false });
            send(Event::Key(Key::Enter));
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
    main: Win,
    popout: Option<Win>,
    pip: Option<Win>,
    scene: Session,
    start: Instant,
    ticked: Option<(u64, bool)>,
    stage_bench: bool,
}

impl State {
    fn new(
        events: &ActiveEventLoop,
        mode: Mode,
        wake: EventLoopProxy<crate::Wake>,
    ) -> Result<Self> {
        let main = Win::open(
            events,
            Role::Main,
            Window::default_attributes()
                .with_active(mode == Mode::Interactive)
                .with_inner_size(LogicalSize::new(1280, 800))
                .with_min_inner_size(LogicalSize::new(320, 300)),
            "Stellarr".into(),
            wake.clone(),
            None,
        )?;
        let mut scene = Session::new(wake, mode == Mode::Benchmark, mode == Mode::Smoke);
        let stage_bench = mode == Mode::Benchmark && stage_bench::setup(&mut scene);
        let mut state = Self {
            main,
            popout: None,
            pip: None,
            scene,
            start: Instant::now(),
            ticked: None,
            stage_bench,
        };
        state
            .scene
            .scheme(state.main.window.theme() == Some(winit::window::Theme::Light));
        state.main.resize(&mut state.scene)?;
        Ok(state)
    }

    fn role(&self, id: WindowId) -> Option<Role> {
        [Some(&self.main), self.popout.as_ref(), self.pip.as_ref()]
            .into_iter()
            .flatten()
            .find(|w| w.window.id() == id)
            .map(|w| w.role)
    }

    fn redraw(&self, cause: Cause) {
        let popped = self.popout.is_some();
        for (win, wanted) in [Some(&self.main), self.popout.as_ref(), self.pip.as_ref()]
            .into_iter()
            .zip(redraws(cause, popped))
        {
            if let Some(win) = win
                && wanted
            {
                win.window.request_redraw();
            }
        }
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

    /// Closes a window besides the main one; the scene takes back what it
    /// showed.
    fn close(&mut self, role: Role) {
        match role {
            Role::Main => return,
            Role::Popout => {
                self.popout = None;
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
        let now = self.start.elapsed().as_millis() as u64;
        if role == Role::Main {
            return self.handle_main(events, event, mode, now);
        }
        // A window besides the main one that fails closes alone.
        if let Err(err) = self.handle_other(events, role, event, mode, now) {
            eprintln!("{role:?} window closed: {err}");
            self.close(role);
        }
        Ok(())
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
            WindowEvent::ThemeChanged(theme) => {
                self.scene.scheme(theme == winit::window::Theme::Light);
                self.redraw(Cause::Input);
            }
            WindowEvent::Occluded(hidden) => {
                main.hidden = hidden;
                main.sync_access(&mut self.scene);
                if !hidden {
                    main.window.request_redraw();
                }
            }
            WindowEvent::Focused(true) => main.window.request_redraw(),
            WindowEvent::CloseRequested | WindowEvent::Destroyed => events.exit(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                main.resize(&mut self.scene)?
            }
            WindowEvent::RedrawRequested if main.drawable => {
                self.render(events, Role::Main, mode, now)?
            }
            _ if mode == Mode::Interactive => {
                if let Some(action) = main.input.route(
                    event,
                    main.window.scale_factor(),
                    self.scene.shortcut_scene(),
                ) {
                    let hover = matches!(action, Event::Move(..) | Event::Leave);
                    if self.scene.event(action, now) {
                        self.redraw(if hover {
                            Cause::Hover(Role::Main)
                        } else {
                            Cause::Input
                        });
                    }
                    self.main
                        .window
                        .set_cursor(cursor_icon(self.scene.cursor()));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_other(
        &mut self,
        events: &ActiveEventLoop,
        role: Role,
        event: WindowEvent,
        mode: Mode,
        now: u64,
    ) -> Result<()> {
        let Some(win) = (match role {
            Role::Popout => self.popout.as_mut(),
            _ => self.pip.as_mut(),
        }) else {
            return Ok(());
        };
        win.adapter.process_event(&win.window, &event);
        match event {
            WindowEvent::Occluded(hidden) => {
                win.hidden = hidden;
                win.sync_access(&mut self.scene);
                if !hidden {
                    win.window.request_redraw();
                }
            }
            WindowEvent::Focused(true) => win.window.request_redraw(),
            WindowEvent::CloseRequested | WindowEvent::Destroyed => self.close(role),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                win.resize(&mut self.scene)?
            }
            WindowEvent::RedrawRequested if win.drawable => self.render(events, role, mode, now)?,
            _ if mode != Mode::Interactive => {}
            _ if role == Role::Popout => {
                let scale = win.window.scale_factor();
                let input = &mut win.input;
                // The talk key and the call's shortcuts work here as well.
                let Some(action) = self
                    .scene
                    .shortcut_scene()
                    .and_then(|chat| chat.with_popout(|c| input.route(event, scale, Some(c))))
                    .flatten()
                else {
                    return Ok(());
                };
                let hover = matches!(action, Event::Move(..) | Event::Leave);
                if self.scene.popout_event(action, now) {
                    self.redraw(if hover {
                        Cause::Hover(Role::Popout)
                    } else {
                        Cause::Input
                    });
                }
                if let (Some(chat), Some(win)) = (self.scene.shortcut_scene(), &self.popout) {
                    win.window.set_cursor(cursor_icon(chat.popout_cursor()));
                }
            }
            _ => {
                let Some(action) = win.input.translate(event, win.window.scale_factor()) else {
                    return Ok(());
                };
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
                        let _ = win.window.drag_resize_window(resize_edge(edge).0);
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

    /// Opens and closes the windows besides the main one to match what the
    /// scene wants, once per turn.
    fn sync_windows(&mut self, events: &ActiveEventLoop, wake: &EventLoopProxy<Wake>, mode: Mode) {
        let want = self.scene.windows();
        let mut changed = false;
        if want.popout != self.popout.is_some() {
            changed = true;
            self.popout = None;
            if want.popout {
                let (w, h) = POPOUT_SIZE;
                let attributes = Window::default_attributes()
                    .with_active(mode == Mode::Interactive)
                    .with_inner_size(LogicalSize::new(w, h))
                    .with_min_inner_size(LogicalSize::new(320, 300));
                // The web's call window keeps the app's title.
                match Win::open(
                    events,
                    Role::Popout,
                    attributes,
                    "Stellarr".into(),
                    wake.clone(),
                    Some(&self.main.gpu),
                )
                .and_then(|mut win| win.resize(&mut self.scene).map(|()| win))
                {
                    Ok(win) => self.popout = Some(win),
                    Err(err) => {
                        eprintln!("Could not open the call's window: {err}");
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
                    Some(&self.main.gpu),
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
                        eprintln!("Could not open the picture in picture: {err}");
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
            .with_inner_size(LogicalSize::new(w, h))
            .with_min_inner_size(LogicalSize::new(160, 90));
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

    fn sync_stage(&mut self) {
        let Self {
            main,
            popout,
            scene,
            ..
        } = self;
        let (mut full, mut popout_full) = (false, false);
        if let Some(chat) = scene.shortcut_scene() {
            chat.stage_visibility(main.hidden || !main.drawable, main.window.scale_factor());
            chat.gif_visibility(!main.hidden && main.drawable && main.window.has_focus());
            if let Some(win) = popout.as_ref() {
                chat.popout_visibility(win.hidden || !win.drawable, win.window.scale_factor());
            }
            full = chat.stage_fullscreen() || chat.clip_fullscreen();
            popout_full = chat.popout_fullscreen();
        }
        main.fullscreen(full);
        if let Some(win) = popout {
            win.fullscreen(popout_full);
        }
    }

    /// Redraws the windows whose next change is due: the main one while it
    /// has the focus, the stage's own while it shows.
    fn schedule(&mut self, events: &ActiveEventLoop) {
        events.set_control_flow(ControlFlow::Wait);
        let main = &self.main;
        let main_due = (main.drawable && !main.hidden && main.window.has_focus())
            .then(|| self.scene.next_frame())
            .flatten();
        let popout_due = match (&self.popout, self.scene.shortcut_scene()) {
            (Some(win), Some(chat)) if win.drawable && !win.hidden => chat.popout_deadline(),
            _ => None,
        };
        let now = Instant::now();
        let mut next: Option<Instant> = None;
        for (due, win) in [
            (main_due, Some(&self.main)),
            (popout_due, self.popout.as_ref()),
        ] {
            if let (Some(ms), Some(win)) = (due, win) {
                let deadline = self.start + Duration::from_millis(ms);
                if deadline <= now {
                    win.window.request_redraw();
                } else {
                    next = Some(next.map_or(deadline, |n| n.min(deadline)));
                }
            }
        }
        if let Some(deadline) = next {
            events.set_control_flow(ControlFlow::WaitUntil(deadline));
        }
    }

    fn render(&mut self, events: &ActiveEventLoop, role: Role, mode: Mode, now: u64) -> Result<()> {
        let now = if mode == Mode::Interactive {
            now
        } else {
            self.main.frames as u64 * 16
        };
        let stage_bench = self.stage_bench;
        if role == Role::Main && stage_bench {
            stage_bench::feed(&mut self.scene, self.main.frames);
        }
        let Self {
            main,
            popout,
            pip,
            scene,
            ticked,
            ..
        } = self;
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
        let Some(frame) = win.gpu.acquire()? else {
            win.window.request_redraw();
            return Ok(());
        };
        let started = Instant::now();
        if role == Role::Main {
            if mode == Mode::Smoke {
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
            scene.rescale(win.window.scale_factor());
        }
        let animating = tick(scene, ticked, now);
        win.canvas.reset();
        paint(role, scene, &mut win.canvas);
        let drawn = Instant::now();
        win.gpu.submit(&frame, &win.canvas);
        let submitted = Instant::now();
        if mode != Mode::Interactive {
            win.gpu.wait()?;
        }
        let completed = Instant::now();
        win.window.pre_present_notify();
        frame.present();
        win.frames += 1;
        win.sync_access(scene);
        if mode == Mode::Smoke && role == Role::Main {
            let mut reference = Surface::new(win.canvas.width(), win.canvas.height());
            paint(role, scene, &mut reference);
            win.gpu.verify(&reference)?;
        } else if stage_bench && win.frames == 1 {
            // Each window's first picture read back against the CPU's.
            let mut reference = Surface::new(win.canvas.width(), win.canvas.height());
            paint(role, scene, &mut reference);
            print!("{role:?} window: ");
            if let Err(err) = win.gpu.verify(&reference) {
                println!("{err}");
            }
        }
        let mut done = false;
        match mode {
            Mode::Interactive => {
                if role == Role::Main {
                    let caret = scene.ime_position();
                    if win.ime_allowed != caret.is_some() {
                        win.ime_allowed = caret.is_some();
                        win.window.set_ime_allowed(win.ime_allowed);
                    }
                    if let Some((x, y)) = caret {
                        win.window.set_ime_cursor_area(
                            LogicalPosition::new(x, y),
                            LogicalSize::new(1, 1),
                        );
                    }
                }
                if animating {
                    win.window.request_redraw();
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
                done = role == Role::Main && win.times.len() == 120;
                if !done {
                    win.window.request_redraw();
                }
            }
            _ => win.window.request_redraw(),
        }
        if done {
            self.report();
            events.exit();
        }
        Ok(())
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
            held.push(format!("{:?} {} KiB", win.role, win.gpu.bytes() / 1024));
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
            let scale = win.window.scale_factor();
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
                        let enter = Event::Key(stellarr_demo::Key::Enter);
                        match role {
                            Role::Main => scene.event(enter, now),
                            _ => scene.popout_event(enter, now),
                        };
                    }
                    acted = true;
                }
            }
        }
        if acted {
            self.redraw(Cause::Input);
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
            Ok(state) => {
                if self.mode != Mode::Interactive {
                    events.set_control_flow(ControlFlow::WaitUntil(
                        state.start + Duration::from_secs(60),
                    ));
                }
                self.state = Some(state);
            }
            Err(err) => {
                self.error = Some(err);
                events.exit();
            }
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, event: Wake) {
        let Some(s) = &mut self.state else { return };
        let now = s.start.elapsed().as_millis() as u64;
        match event {
            Wake::Client => {
                if s.scene.receive(now) {
                    let cause = if s.scene.take_stage_only() {
                        Cause::Pictures
                    } else {
                        Cause::Update
                    };
                    s.redraw(cause);
                }
            }
            Wake::Accessibility(e) => s.access_event(e, self.mode, now),
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let Some(state) = &mut self.state
            && let Err(err) = state.handle(events, id, event, self.mode)
        {
            self.error = Some(err);
            events.exit();
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let interactive = self.mode == Mode::Interactive;
        if let Some(s) = &mut self.state {
            if interactive {
                s.scene
                    .notifications(&s.main.window, s.main.hidden || !s.main.drawable);
            }
            s.sync_windows(events, &self.wake, self.mode);
            if interactive {
                s.sync_stage();
                s.schedule(events);
            }
        }
        if interactive {
            return;
        }
        if self
            .state
            .as_ref()
            .is_some_and(|s| s.start.elapsed() >= Duration::from_secs(60))
        {
            self.error = Some("Timed out waiting for native frames".into());
            events.exit();
        }
    }
}

fn main() -> Result<()> {
    let mode = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => Mode::Interactive,
        [arg] if arg == "--smoke-test" => Mode::Smoke,
        [arg] if arg == "--benchmark" => Mode::Benchmark,
        _ => return Err("Usage: stellarr-desktop [--smoke-test | --benchmark]".into()),
    };
    // Only an interactive session keeps encryption keys between sign-ins.
    if matches!(mode, Mode::Interactive) {
        stellarr_client::keep_on_device();
    }
    let events = EventLoop::<Wake>::with_user_event().build()?;
    events.set_control_flow(ControlFlow::Wait);
    let mut app = App {
        wake: events.create_proxy(),
        mode,
        state: None,
        error: None,
    };
    events.run_app(&mut app)?;
    if let Some(error) = app.error {
        return Err(error);
    }
    let required = match mode {
        Mode::Interactive => 0,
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
