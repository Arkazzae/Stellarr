//! Drives the app from its standard input and saves its pictures, so that a
//! script can put any screen beside the web's. Only built with the `shots`
//! feature, which no package turns on.
//!
//! One command a line; each is answered by one line that starts with
//! `shots:`, after the lines it lists, if any. Positions and sizes are in
//! logical pixels:
//!
//! - `size W H`, `scheme light|dark`
//! - `move X Y`, `leave`, `down`, `up`, `click X Y`, `secondary X Y`,
//!   `scroll DELTA`, `wheel DELTA`, `shift on|off` for the presses after it
//! - `touch start|move|end X Y`, a finger on the main window
//! - `pointer coarse|fine`, what the computer's main pointer is
//! - `text WORDS`, `key NAME`, `tab`, `backtab`, `drop PATH`
//! - `hold` stops the scene's clock, `step MS` moves it on, `run` lets it go
//! - `frame` draws a frame now
//! - `tree` lists what a screen reader finds on the main window
//! - `state` says how much each window drew and what was received, whether
//!   anything moves and what is still due
//! - `shot PATH` draws a frame and writes the GPU's picture as raw RGBA
//!
//! The app closes when its standard input does.
use super::*;
use stellarr_demo::Key;
use winit::event::TouchPhase;

#[derive(Default)]
pub struct Control {
    /// Where the scene's clock stands while it is held.
    held: Option<u64>,
    /// How many times the worker had something for the scene.
    pub received: u64,
}

impl Control {
    pub fn held(&self) -> Option<u64> {
        self.held
    }
}

/// Passes each line of the standard input to the window's thread.
pub fn listen(wake: EventLoopProxy<Wake>) {
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(std::result::Result::ok) {
            if wake.send_event(Wake::Shots(line)).is_err() {
                return;
            }
        }
        let _ = wake.send_event(Wake::Shots("quit".into()));
    });
}

fn key(name: &str) -> Option<Key> {
    Some(match name {
        "Submit" => Key::Submit,
        "Enter" => Key::Enter,
        "Escape" => Key::Escape,
        "Find" => Key::Find,
        "SelectAll" => Key::SelectAll,
        "Undo" => Key::Undo,
        "Redo" => Key::Redo,
        "Bold" => Key::Bold,
        "Copy" => Key::Copy,
        "Backspace" => Key::Backspace,
        "Delete" => Key::Delete,
        "Left" => Key::Left,
        "Right" => Key::Right,
        "Up" => Key::Up,
        "Down" => Key::Down,
        "Home" => Key::Home,
        "End" => Key::End,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        "Menu" => Key::Menu,
        _ => return None,
    })
}

fn pair<T: std::str::FromStr>(words: &str) -> Option<(T, T)> {
    let (a, b) = words.split_once(' ')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

impl State {
    /// Carries out one line and answers it.
    pub fn shots(&mut self, events: &ActiveEventLoop, line: &str) {
        match self.shots_command(events, line) {
            Ok(said) => println!("shots: ok {said}"),
            Err(error) => println!("shots: error {error}"),
        }
    }

    fn shots_command(&mut self, events: &ActiveEventLoop, line: &str) -> Result<String> {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let now = self.now();
        // A caret that blinks would make two pictures of a screen differ.
        if let Some(chat) = self.scene.shortcut_scene() {
            chat.steady_caret()
        }
        let wrong = || format!("cannot read `{line}`");
        let mut input = |list: Vec<Event>| {
            for event in list {
                self.scene.event(event, now);
            }
            // While the clock is held, the next frame has the same moment as
            // the last one, and what the input started begins with it.
            self.ticked = None;
            self.redraw(Cause::Input);
            Ok(String::new())
        };
        match word {
            "move" => {
                let (x, y) = pair(rest).ok_or_else(wrong)?;
                input(vec![Event::Move(x, y)])
            }
            "click" => {
                let (x, y) = pair(rest).ok_or_else(wrong)?;
                input(vec![Event::Move(x, y), Event::Down, Event::Up])
            }
            "secondary" => {
                let (x, y) = pair(rest).ok_or_else(wrong)?;
                input(vec![Event::Move(x, y), Event::Secondary])
            }
            "shift" => {
                if let Some(chat) = self.scene.shortcut_scene() {
                    chat.hold_shift(rest == "on");
                }
                Ok(String::new())
            }
            "leave" => input(vec![Event::Leave]),
            "down" => input(vec![Event::Down]),
            "up" => input(vec![Event::Up]),
            "scroll" => input(vec![Event::Scroll(rest.parse()?)]),
            "wheel" => input(vec![Event::Wheel(rest.parse()?)]),
            "touch" => {
                let (phase, at) = rest.split_once(' ').ok_or_else(wrong)?;
                let phase = match phase {
                    "start" => TouchPhase::Started,
                    "move" => TouchPhase::Moved,
                    "end" => TouchPhase::Ended,
                    _ => return Err(wrong().into()),
                };
                let (x, y) = pair::<f64>(at).ok_or_else(wrong)?;
                let touch = Touch {
                    device_id: DeviceId::dummy(),
                    phase,
                    location: LogicalPosition::new(x, y).to_physical(self.main.scale()),
                    force: None,
                    id: 0,
                };
                self.ticked = None;
                self.finger(Role::Main, Some(&touch), now);
                Ok(String::new())
            }
            "pointer" => {
                self.scene.coarse(rest == "coarse");
                self.redraw(Cause::Input);
                Ok(String::new())
            }
            "text" => input(vec![Event::Text(rest.into())]),
            "key" => input(vec![Event::Key(key(rest).ok_or_else(wrong)?)]),
            "tab" => input(vec![Event::Tab { reverse: false }]),
            "backtab" => input(vec![Event::Tab { reverse: true }]),
            "drop" => input(vec![Event::Drop(rest.into())]),
            "size" => {
                let (w, h) = pair::<u32>(rest).ok_or_else(wrong)?;
                let _ = self.main.window.request_inner_size(LogicalSize::new(w, h));
                Ok(String::new())
            }
            "scheme" => {
                self.scene.scheme(rest == "light");
                self.redraw(Cause::Input);
                Ok(String::new())
            }
            "hold" => {
                self.shots.held = Some(now);
                Ok(now.to_string())
            }
            "step" => {
                let at = now + rest.parse::<u64>()?;
                self.shots.held.replace(at).ok_or("the clock runs")?;
                self.redraw(Cause::Input);
                Ok(at.to_string())
            }
            "run" => {
                if let Some(at) = self.shots.held.take() {
                    self.start = Instant::now() - Duration::from_millis(at);
                    self.redraw(Cause::Input);
                }
                Ok(String::new())
            }
            "tree" => {
                let tree = self.scene.snapshot(1., true);
                for item in &tree.items {
                    let r = item.node.bounds().unwrap_or_default();
                    println!(
                        "{:?}\t{}\t{}\t{}\t{}\t{}\t{:?}\t{:?}",
                        item.node.role(),
                        r.x0,
                        r.y0,
                        r.width(),
                        r.height(),
                        if item.focused { "focused" } else { "" },
                        item.node.label().unwrap_or_default(),
                        item.node.value().unwrap_or_default(),
                    );
                }
                Ok(tree.items.len().to_string())
            }
            "state" => Ok(format!(
                "frames={} stage={} received={} animating={} due={} width={} height={} scale={}",
                self.main.frames,
                self.popout.as_ref().map_or(0, |win| win.frames),
                self.shots.received,
                self.ticked.is_some_and(|(_, did)| did.moving)
                    || self.main.canvas.next_frame().is_some_and(|at| at <= now),
                self.scene
                    .next_frame()
                    .into_iter()
                    .chain(self.main.canvas.next_frame())
                    .min()
                    .map_or(-1, |at| at.saturating_sub(now) as i64),
                self.main.canvas.width(),
                self.main.canvas.height(),
                self.main.canvas.scale(),
            )),
            "frame" => self.shots_frame(events, now).map(|()| String::new()),
            "quit" => {
                events.exit();
                Ok(String::new())
            }
            "shot" => {
                self.shots_frame(events, now)?;
                let gpu = self.main.gpu.as_ref().ok_or("no GPU device")?;
                let (width, height, rgba) = gpu.read()?;
                std::fs::write(rest, rgba)?;
                Ok(format!("{width} {height}"))
            }
            _ => Err(wrong().into()),
        }
    }
    /// Draws a frame of the main window, waiting for the surface if it must.
    fn shots_frame(&mut self, events: &ActiveEventLoop, now: u64) -> Result<()> {
        let before = self.main.frames;
        for _ in 0..50 {
            self.render(events, Role::Main, Mode::Interactive, now)?;
            if self.main.frames > before {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }
}
