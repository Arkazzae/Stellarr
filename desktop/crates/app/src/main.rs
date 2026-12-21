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
use stellarr_demo::{Cursor, Event};
use stellarr_ui::paint::Surface;
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalPosition, LogicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    window::{CursorIcon, Window, WindowAttributes, WindowId},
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

fn cursor_icon(cursor: Cursor) -> CursorIcon {
    match cursor {
        Cursor::Default => CursorIcon::Default,
        Cursor::Pointer => CursorIcon::Pointer,
        Cursor::Text => CursorIcon::Text,
    }
}

struct App {
    wake: EventLoopProxy<crate::Wake>,
    mode: Mode,
    state: Option<State>,
    error: Option<Box<dyn std::error::Error>>,
}

/// One window: its surface, canvas, input and reader tree.
struct Win {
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
    frames: usize,
    times: Vec<[Duration; 4]>,
}

impl Win {
    /// Opens a window. Its reader adapter comes before it shows.
    fn open(
        events: &ActiveEventLoop,
        attributes: WindowAttributes,
        wake: EventLoopProxy<crate::Wake>,
    ) -> Result<Self> {
        let window = Arc::new(events.create_window(attributes.with_visible(false))?);
        let adapter = accesskit_winit::Adapter::with_event_loop_proxy(events, &window, wake);
        window.set_visible(true);
        let gpu = pollster::block_on(gpu::Gpu::new(window.clone()))?;
        Ok(Self {
            adapter,
            access: Default::default(),
            window,
            gpu,
            canvas: Surface::recorder(1280, 800),
            input: Default::default(),
            drawable: false,
            hidden: false,
            full: false,
            ime_allowed: false,
            frames: 0,
            times: Vec::new(),
        })
    }

    fn sync_access(&mut self, scene: &mut Session) {
        let scale = self.window.scale_factor();
        let visible = self.drawable && !self.hidden;
        if let Some(update) = self.access.update(|| scene.snapshot(scale, visible)) {
            self.adapter.update_if_active(|| update);
        }
    }

    fn resize(&mut self, scene: &mut Session) -> Result<()> {
        let size = self.window.inner_size();
        self.drawable = size.width > 0 && size.height > 0;
        if self.drawable {
            let logical = size.to_logical::<u32>(self.window.scale_factor());
            let (w, h) = (logical.width.max(320), logical.height.max(300));
            self.gpu.resize(size, w, h)?;
            if (self.canvas.width(), self.canvas.height()) != (w, h) {
                self.canvas = Surface::recorder(w, h);
                scene.resize(w, h);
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
    scene: Session,
    start: Instant,
}

impl State {
    fn new(
        events: &ActiveEventLoop,
        mode: Mode,
        wake: EventLoopProxy<crate::Wake>,
    ) -> Result<Self> {
        let main = Win::open(
            events,
            Window::default_attributes()
                .with_title("Stellarr")
                .with_active(mode == Mode::Interactive)
                .with_inner_size(LogicalSize::new(1280, 800))
                .with_min_inner_size(LogicalSize::new(320, 300)),
            wake.clone(),
        )?;
        let mut state = Self {
            main,
            scene: Session::new(wake, mode == Mode::Benchmark, mode == Mode::Smoke),
            start: Instant::now(),
        };
        state
            .scene
            .scheme(state.main.window.theme() == Some(winit::window::Theme::Light));
        state.main.resize(&mut state.scene)?;
        Ok(state)
    }

    fn handle(
        &mut self,
        events: &ActiveEventLoop,
        id: WindowId,
        event: WindowEvent,
        mode: Mode,
    ) -> Result<()> {
        if self.main.window.id() != id {
            return Ok(());
        }
        let now = self.start.elapsed().as_millis() as u64;
        let main = &mut self.main;
        main.adapter.process_event(&main.window, &event);
        match event {
            WindowEvent::ThemeChanged(theme) => {
                self.scene.scheme(theme == winit::window::Theme::Light);
                main.window.request_redraw();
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
            WindowEvent::RedrawRequested if main.drawable => self.render(events, mode, now)?,
            _ if mode == Mode::Interactive => {
                if let Some(action) = main.input.route(
                    event,
                    main.window.scale_factor(),
                    self.scene.shortcut_scene(),
                ) {
                    if self.scene.event(action, now) {
                        main.window.request_redraw();
                    }
                    main.window.set_cursor(cursor_icon(self.scene.cursor()));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn sync_stage(&mut self) {
        let Self { main, scene, .. } = self;
        let mut full = false;
        if let Some(chat) = scene.shortcut_scene() {
            chat.stage_visibility(main.hidden || !main.drawable, main.window.scale_factor());
            chat.gif_visibility(!main.hidden && main.drawable && main.window.has_focus());
            full = chat.stage_fullscreen();
        }
        main.fullscreen(full);
    }

    /// Redraws the window when its next change is due, while it has the
    /// focus.
    fn schedule(&mut self, events: &ActiveEventLoop) {
        events.set_control_flow(ControlFlow::Wait);
        let main = &self.main;
        if main.drawable
            && !main.hidden
            && main.window.has_focus()
            && let Some(ms) = self.scene.next_frame()
        {
            let deadline = self.start + Duration::from_millis(ms);
            if deadline <= Instant::now() {
                main.window.request_redraw()
            } else {
                events.set_control_flow(ControlFlow::WaitUntil(deadline))
            }
        }
    }

    fn render(&mut self, events: &ActiveEventLoop, mode: Mode, now: u64) -> Result<()> {
        let Self {
            main: win, scene, ..
        } = self;
        let Some(frame) = win.gpu.acquire()? else {
            win.window.request_redraw();
            return Ok(());
        };
        let started = Instant::now();
        let now = if mode == Mode::Interactive {
            now
        } else {
            win.frames as u64 * 16
        };
        if mode == Mode::Smoke {
            smoke_input(
                scene,
                win.frames,
                win.canvas.width(),
                win.canvas.height(),
                now,
            )?;
        } else if mode == Mode::Benchmark {
            scene.event(Event::Scroll(-17), now);
        }
        scene.rescale(win.window.scale_factor());
        let animating = scene.tick(now);
        win.canvas.reset();
        scene.draw(&mut win.canvas);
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
        if mode == Mode::Smoke {
            let mut reference = Surface::new(win.canvas.width(), win.canvas.height());
            scene.draw(&mut reference);
            win.gpu.verify(&reference)?;
        }
        let mut done = false;
        match mode {
            Mode::Interactive => {
                let caret = scene.ime_position();
                if win.ime_allowed != caret.is_some() {
                    win.ime_allowed = caret.is_some();
                    win.window.set_ime_allowed(win.ime_allowed);
                }
                if let Some((x, y)) = caret {
                    win.window
                        .set_ime_cursor_area(LogicalPosition::new(x, y), LogicalSize::new(1, 1));
                }
                if animating {
                    win.window.request_redraw();
                }
            }
            Mode::Smoke if win.frames == 8 => {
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
                done = win.times.len() == 120;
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
        let main = &mut self.main;
        println!(
            "120 samples after 10 warmups, {}x{} logical, {:?} physical. Wall times exclude acquire and present.",
            main.canvas.width(),
            main.canvas.height(),
            main.window.inner_size()
        );
        for (i, name) in [
            "CPU scene record",
            "upload + instanced UI + blit submit",
            "through submit",
            "queue wait",
        ]
        .iter()
        .enumerate()
        {
            main.times.sort_unstable_by_key(|sample| sample[i]);
            println!(
                "{name}: p50={} p95={} p99={} us",
                main.times[59][i].as_micros(),
                main.times[113][i].as_micros(),
                main.times[118][i].as_micros()
            );
        }
    }

    fn access_event(&mut self, event: accesskit_winit::Event, mode: Mode, now: u64) {
        let Self { main, scene, .. } = self;
        if event.window_id != main.window.id() {
            return;
        }
        if let Some(request) = main.access.event(event.window_event)
            && mode == Mode::Interactive
            && main.drawable
            && !main.hidden
            && main.window.has_focus()
            && let Some(item) = main
                .access
                .resolve(&request, &scene.snapshot(main.window.scale_factor(), true))
            && scene.focus_item(item)
        {
            if request.action == accesskit::Action::Click {
                scene.event(Event::Key(stellarr_demo::Key::Enter), now);
            }
            main.window.request_redraw();
        }
        main.sync_access(scene);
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
                    s.main.window.request_redraw();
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
        if let Some(s) = &mut self.state
            && interactive
        {
            s.scene
                .notifications(&s.main.window, s.main.hidden || !s.main.drawable);
            s.sync_stage();
            s.schedule(events);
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
