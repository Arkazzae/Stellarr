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
    window::{CursorIcon, Window, WindowId},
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

struct App {
    wake: EventLoopProxy<crate::Wake>,
    mode: Mode,
    state: Option<State>,
    error: Option<Box<dyn std::error::Error>>,
}
struct State {
    adapter: accesskit_winit::Adapter,
    access: accessibility::Bridge,
    window: Arc<Window>,
    gpu: gpu::Gpu,
    scene: Session,
    canvas: Surface,
    input: input::Input,
    start: Instant,
    drawable: bool,
    hidden: bool,
    stage_full: bool,
    ime_allowed: bool,
    frames: usize,
    times: Vec<[Duration; 4]>,
}

impl State {
    fn new(
        events: &ActiveEventLoop,
        mode: Mode,
        wake: EventLoopProxy<crate::Wake>,
    ) -> Result<Self> {
        let window = Arc::new(
            events.create_window(
                Window::default_attributes()
                    .with_visible(false)
                    .with_title("Stellarr")
                    .with_active(mode == Mode::Interactive)
                    .with_inner_size(LogicalSize::new(1280, 800))
                    .with_min_inner_size(LogicalSize::new(320, 300)),
            )?,
        );
        let adapter =
            accesskit_winit::Adapter::with_event_loop_proxy(events, &window, wake.clone());
        window.set_visible(true);
        let gpu = pollster::block_on(gpu::Gpu::new(window.clone()))?;
        let mut state = Self {
            adapter,
            access: Default::default(),
            window,
            gpu,
            scene: Session::new(wake, mode == Mode::Benchmark, mode == Mode::Smoke),
            canvas: Surface::recorder(1280, 800),
            input: Default::default(),
            start: Instant::now(),
            drawable: false,
            hidden: false,
            stage_full: false,
            ime_allowed: false,
            frames: 0,
            times: Vec::new(),
        };
        state
            .scene
            .scheme(state.window.theme() == Some(winit::window::Theme::Light));
        state.resize()?;
        Ok(state)
    }

    fn sync_access(&mut self) {
        if let Some(update) = self.access.update(|| {
            self.scene
                .snapshot(self.window.scale_factor(), self.drawable && !self.hidden)
        }) {
            self.adapter.update_if_active(|| update);
        }
    }

    fn resize(&mut self) -> Result<()> {
        let size = self.window.inner_size();
        self.drawable = size.width > 0 && size.height > 0;
        if self.drawable {
            let logical = size.to_logical::<u32>(self.window.scale_factor());
            let (w, h) = (logical.width.max(320), logical.height.max(300));
            self.gpu.resize(size, w, h)?;
            if (self.canvas.width(), self.canvas.height()) != (w, h) {
                self.canvas = Surface::recorder(w, h);
                self.scene.resize(w, h);
            }
            self.window.request_redraw();
        }
        if !self.drawable {
            self.sync_access();
        }
        Ok(())
    }

    fn handle(&mut self, events: &ActiveEventLoop, event: WindowEvent, mode: Mode) -> Result<()> {
        let now = self.start.elapsed().as_millis() as u64;
        self.adapter.process_event(&self.window, &event);
        match event {
            WindowEvent::ThemeChanged(theme) => {
                self.scene.scheme(theme == winit::window::Theme::Light);
                self.window.request_redraw();
            }
            WindowEvent::Occluded(hidden) => {
                self.hidden = hidden;
                self.sync_access();
                if !hidden {
                    self.window.request_redraw();
                }
            }
            WindowEvent::Focused(true) => self.window.request_redraw(),
            WindowEvent::CloseRequested | WindowEvent::Destroyed => events.exit(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => self.resize()?,
            WindowEvent::RedrawRequested if self.drawable => self.render(events, mode, now)?,
            _ if mode == Mode::Interactive => {
                if let Some(action) = self.input.route(
                    event,
                    self.window.scale_factor(),
                    self.scene.shortcut_scene(),
                ) {
                    if self.scene.event(action, now) {
                        self.window.request_redraw();
                    }
                    self.window.set_cursor(match self.scene.cursor() {
                        Cursor::Default => CursorIcon::Default,
                        Cursor::Pointer => CursorIcon::Pointer,
                        Cursor::Text => CursorIcon::Text,
                    });
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn sync_stage(&mut self) {
        let scene = self.scene.shortcut_scene();
        let full = scene.as_ref().is_some_and(|s| s.stage_fullscreen());
        if let Some(chat) = scene {
            chat.stage_visibility(self.hidden || !self.drawable, self.window.scale_factor());
            chat.gif_visibility(!self.hidden && self.drawable && self.window.has_focus());
        }
        if self.stage_full != full {
            self.stage_full = full;
            self.window
                .set_fullscreen(full.then_some(winit::window::Fullscreen::Borderless(None)));
        }
    }

    fn smoke_input(&mut self, now: u64) -> Result<()> {
        use stellarr_demo::Key;
        let mut send = |event| self.scene.event(event, now);
        match self.frames {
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
                send(Event::Move(
                    self.canvas.width() as i32 / 2,
                    self.canvas.height() as i32 - 50,
                ));
                send(Event::Down);
                send(Event::Up);
            }
            4 => {
                send(Event::Preedit("Cze".into()));
            }
            5 => {
                if !send(Event::Text("Cześć, Łódź!\n東京 🦀 Добрий день".into()))
                {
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

    fn render(&mut self, events: &ActiveEventLoop, mode: Mode, now: u64) -> Result<()> {
        let Some(frame) = self.gpu.acquire()? else {
            self.window.request_redraw();
            return Ok(());
        };
        let started = Instant::now();
        let now = if mode == Mode::Interactive {
            now
        } else {
            self.frames as u64 * 16
        };
        if mode == Mode::Smoke {
            self.smoke_input(now)?;
        } else if mode == Mode::Benchmark {
            self.scene.event(Event::Scroll(-17), now);
        }
        self.scene.rescale(self.window.scale_factor());
        let animating = self.scene.tick(now);
        self.canvas.reset();
        self.scene.draw(&mut self.canvas);
        let drawn = Instant::now();
        self.gpu.submit(&frame, &self.canvas);
        let submitted = Instant::now();
        if mode != Mode::Interactive {
            self.gpu.wait()?;
        }
        let completed = Instant::now();
        self.window.pre_present_notify();
        frame.present();
        self.frames += 1;
        self.sync_access();
        if mode == Mode::Smoke {
            let mut reference = Surface::new(self.canvas.width(), self.canvas.height());
            self.scene.draw(&mut reference);
            self.gpu.verify(&reference)?;
        }
        match mode {
            Mode::Interactive => {
                let caret = self.scene.ime_position();
                if self.ime_allowed != caret.is_some() {
                    self.ime_allowed = caret.is_some();
                    self.window.set_ime_allowed(self.ime_allowed);
                }
                if let Some((x, y)) = caret {
                    self.window
                        .set_ime_cursor_area(LogicalPosition::new(x, y), LogicalSize::new(1, 1));
                }
                if animating {
                    self.window.request_redraw();
                }
            }
            Mode::Smoke if self.frames == 8 => {
                println!("smoke-test OK: {} frames presented", self.frames);
                events.exit();
            }
            Mode::Benchmark if self.frames > 10 => {
                self.times.push([
                    drawn - started,
                    submitted - drawn,
                    submitted - started,
                    completed - submitted,
                ]);
                if self.times.len() == 120 {
                    println!(
                        "120 samples after 10 warmups, {}x{} logical, {:?} physical. Wall times exclude acquire and present.",
                        self.canvas.width(),
                        self.canvas.height(),
                        self.window.inner_size()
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
                        self.times.sort_unstable_by_key(|sample| sample[i]);
                        println!(
                            "{name}: p50={} p95={} p99={} us",
                            self.times[59][i].as_micros(),
                            self.times[113][i].as_micros(),
                            self.times[118][i].as_micros()
                        );
                    }
                    events.exit();
                } else {
                    self.window.request_redraw();
                }
            }
            _ => self.window.request_redraw(),
        }
        Ok(())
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
                    s.window.request_redraw();
                }
            }
            Wake::Accessibility(e) if e.window_id == s.window.id() => {
                if let Some(request) = s.access.event(e.window_event)
                    && self.mode == Mode::Interactive
                    && s.drawable
                    && !s.hidden
                    && s.window.has_focus()
                    && let Some(item) = s
                        .access
                        .resolve(&request, &s.scene.snapshot(s.window.scale_factor(), true))
                    && s.scene.focus_item(item)
                {
                    if request.action == accesskit::Action::Click {
                        s.scene.event(Event::Key(stellarr_demo::Key::Enter), now);
                    }
                    s.window.request_redraw();
                }
                s.sync_access();
            }
            _ => {}
        }
    }
    fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let Some(state) = &mut self.state
            && state.window.id() == id
            && let Err(err) = state.handle(events, event, self.mode)
        {
            self.error = Some(err);
            events.exit();
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if self.mode == Mode::Interactive {
            if let Some(state) = &mut self.state {
                state
                    .scene
                    .notifications(&state.window, state.hidden || !state.drawable);
                state.sync_stage();
            }
            events.set_control_flow(ControlFlow::Wait);
            if let Some(s) = &self.state
                && s.drawable
                && !s.hidden
                && s.window.has_focus()
                && let Some(ms) = s.scene.next_frame()
            {
                let deadline = s.start + Duration::from_millis(ms);
                if deadline <= Instant::now() {
                    s.window.request_redraw()
                } else {
                    events.set_control_flow(ControlFlow::WaitUntil(deadline))
                }
            }
            return;
        }
        if self.mode != Mode::Interactive
            && self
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
    if app.state.as_ref().map_or(0, |s| s.frames) < required {
        return Err("Window closed before all frames were presented".into());
    }
    Ok(())
}
