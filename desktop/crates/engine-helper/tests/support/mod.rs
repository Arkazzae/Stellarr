//! Starting the real helper against the engine pack in `STELLARR_ENGINE_DIR`.
//! The helper is this build's, or the one `STELLARR_ENGINE_HELPER` names, so
//! a package's own helper and pack can be tested. Extra engine switches for
//! the machine at hand (for example `ozone-platform=headless`) come from
//! `STELLARR_ENGINE_SWITCHES`, separated by `;`; screenshots go to
//! `STELLARR_ENGINE_SHOTS` when it is set.
#![allow(dead_code)]

pub mod instance;
pub mod provider;

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use stellarr_engine::wire::{Button, Pointer};
use stellarr_engine::{Config, Engine, FromHelper, Open, Picture, Sandbox, ToHelper};

/// The sandbox the app asks for where no package says otherwise: always on
/// Windows, where CEF's bootstrap brings it, and on macOS; none on Linux.
pub const APP_SANDBOX: Sandbox = if cfg!(any(windows, target_os = "macos")) {
    Sandbox::On
} else {
    Sandbox::Off
};

/// How long an engine may take to close. Half a second does as a rule, and
/// half a minute on a Windows machine busy with all its cores.
pub const CLOSE: Duration = Duration::from_secs(60);

pub fn engine_dir() -> PathBuf {
    std::env::var_os("STELLARR_ENGINE_DIR")
        .expect("set STELLARR_ENGINE_DIR to the unpacked engine pack")
        .into()
}

pub fn shots() -> Option<PathBuf> {
    let dir: PathBuf = std::env::var_os("STELLARR_ENGINE_SHOTS")?.into();
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// The folder `workdir` gives `name` in the process `pid`.
pub fn workdir_of(name: &str, pid: u32) -> PathBuf {
    std::env::temp_dir().join(format!("stellarr-engine-{name}-{pid}"))
}

pub fn workdir(name: &str) -> PathBuf {
    let dir = workdir_of(name, std::process::id());
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn open(origin: &str, src: &str, permissions: &[&str]) -> ToHelper {
    ToHelper::Open(Open {
        origin: origin.into(),
        src: src.into(),
        title: "Test".into(),
        permissions: permissions.iter().map(|p| p.to_string()).collect(),
        embed_hosts: vec![],
        locale: "pl".into(),
        volume: 1.0,
        ..Default::default()
    })
}

/// Performs a bridge call for the host page: `(ok, body)`.
pub type Relay<'a> = Box<dyn FnMut(&str) -> (bool, String) + 'a>;

/// A running helper with the app's copy of its picture and what it said.
pub struct Run<'a> {
    pub engine: Engine,
    pub events: Receiver<FromHelper>,
    pub picture: Picture,
    /// Everything but frames, in order.
    pub said: Vec<FromHelper>,
    pub frames: usize,
    pub dir: PathBuf,
    pub log: PathBuf,
    /// Answers the page's bridge calls; unanswered calls time out.
    pub relay: Option<Relay<'a>>,
}

impl<'a> Run<'a> {
    pub fn start(name: &str, sandbox: Sandbox, switches: &[String]) -> std::io::Result<Run<'a>> {
        Run::start_apart(name, sandbox, switches, "")
    }

    /// The same for an activity with an origin of its own.
    pub fn start_apart(
        name: &str,
        sandbox: Sandbox,
        switches: &[String],
        apart: &str,
    ) -> std::io::Result<Run<'a>> {
        let dir = workdir(name);
        let log = dir.join("helper.log");
        let mut all: Vec<String> = std::env::var("STELLARR_ENGINE_SWITCHES")
            .unwrap_or_default()
            .split(';')
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        all.extend(switches.iter().cloned());
        let config = Config {
            helper: std::env::var_os("STELLARR_ENGINE_HELPER").map_or_else(
                || env!("CARGO_BIN_EXE_stellarr-engine-helper").into(),
                Into::into,
            ),
            engine: engine_dir(),
            profile: dir.join("profile"),
            runtime: dir.clone(),
            max_width: 2560,
            max_height: 1440,
            sandbox,
            apart: apart.into(),
            switches: all,
            log: Some(log.clone()),
            patience: Duration::from_secs(30),
        };
        let (engine, events) = Engine::spawn(&config, None)?;
        Ok(Run {
            engine,
            events,
            picture: Picture::default(),
            said: Vec::new(),
            frames: 0,
            dir,
            log,
            relay: None,
        })
    }

    pub fn send(&self, message: ToHelper) {
        self.engine.send(&message).expect("helper stream");
    }

    /// Waits for a message `wanted` accepts, taking every frame on the way.
    pub fn wait(
        &mut self,
        patience: Duration,
        mut wanted: impl FnMut(&FromHelper) -> bool,
    ) -> Option<FromHelper> {
        let end = Instant::now() + patience;
        loop {
            let left = end.checked_duration_since(Instant::now())?;
            let event = self.events.recv_timeout(left).ok()?;
            if let FromHelper::Frame {
                slot,
                width,
                height,
                dirty,
            } = event
            {
                self.picture
                    .take(&self.engine, slot, width, height, dirty)
                    .expect("frame");
                self.frames += 1;
            } else {
                if let FromHelper::Console { text, source, .. } = &event {
                    eprintln!("[console {source}] {text}");
                }
                if let FromHelper::Bridge { id, body } = &event
                    && let Some(relay) = &mut self.relay
                {
                    let (ok, body) = relay(body);
                    self.send(ToHelper::Reply { id: *id, ok, body });
                }
                self.said.push(event.clone());
            }
            if wanted(&event) {
                return Some(event);
            }
            if event == FromHelper::Closed {
                return None;
            }
        }
    }

    /// Whether the helper said something `wanted` accepts, already or
    /// within `patience`.
    pub fn hears(
        &mut self,
        patience: Duration,
        mut wanted: impl FnMut(&FromHelper) -> bool,
    ) -> bool {
        self.said.iter().any(&mut wanted) || self.wait(patience, wanted).is_some()
    }

    /// Waits until the picture shows exactly this colour; where, as `find`
    /// finds it. The engine drops clicks on a page it has not painted yet,
    /// so a test waits for the page's own colour before its first click.
    pub fn shows(&mut self, rgb: [u8; 3], patience: Duration) -> Option<(u32, u32)> {
        let end = Instant::now() + patience;
        loop {
            if let Some(at) = self.find(rgb) {
                return Some(at);
            }
            let left = end.checked_duration_since(Instant::now())?;
            self.wait(left, |e| matches!(e, FromHelper::Frame { .. }))?;
        }
    }

    /// Takes whatever arrives for `time`.
    pub fn idle(&mut self, time: Duration) {
        let _ = self.wait(time, |_| false);
    }

    /// A left click at a point of the picture, in physical pixels.
    pub fn click(&self, x: i32, y: i32) {
        for event in [
            Pointer::Move,
            Pointer::Down(Button::Left, 1),
            Pointer::Up(Button::Left, 1),
        ] {
            self.send(ToHelper::Pointer {
                x,
                y,
                event,
                modifiers: 0,
            });
        }
    }

    /// The first pixel of exactly this colour, scanning rows from the top.
    pub fn find(&self, rgb: [u8; 3]) -> Option<(u32, u32)> {
        let p = &self.picture;
        p.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .position(|px| px[..3] == rgb)
            .map(|i| (i as u32 % p.width, i as u32 / p.width))
    }

    /// Bridge calls the page made so far whose body contains `needle`.
    pub fn calls(&self, needle: &str) -> usize {
        self.said
            .iter()
            .filter(|e| matches!(e, FromHelper::Bridge { body, .. } if body.contains(needle)))
            .count()
    }

    pub fn helper_log(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }

    pub fn engine_log(&self) -> String {
        std::fs::read_to_string(self.dir.join("profile/engine.log")).unwrap_or_default()
    }

    /// The picture as RGB pixels, for a PPM file.
    pub fn save(&self, path: &Path) {
        let p = &self.picture;
        let mut out = format!("P6\n{} {}\n255\n", p.width, p.height).into_bytes();
        for px in p.rgba.as_chunks::<4>().0 {
            out.extend_from_slice(&px[..3]);
        }
        std::fs::write(path, out).unwrap();
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y * self.picture.width + x) as usize * 4;
        self.picture.rgba[i..i + 4].try_into().unwrap()
    }
}

/// Findings a test's page logged as `probe <what> <json>`, in order: `(what, json)`.
pub fn findings(run: &Run) -> Vec<(String, String)> {
    run.said
        .iter()
        .filter_map(|e| match e {
            FromHelper::Console { text, .. } => {
                let rest = text.strip_prefix("probe ")?;
                let (what, value) = rest.split_once(' ').unwrap_or((rest, ""));
                // "fullscreen exit" and similar keep their second word.
                Some((what.to_owned(), value.trim().to_owned()))
            }
            _ => None,
        })
        .collect()
}

pub fn finding(run: &Run, what: &str) -> Option<String> {
    findings(run)
        .into_iter()
        .rev()
        .find(|(w, _)| w == what)
        .map(|(_, v)| v)
}

/// Waits until the page logged `what`.
pub fn expect(run: &mut Run, what: &str, patience: Duration) -> Option<String> {
    let end = Instant::now() + patience;
    loop {
        if let Some(value) = finding(run, what) {
            return Some(value);
        }
        if Instant::now() > end {
            return None;
        }
        run.idle(Duration::from_millis(50));
    }
}

/// Where a key sits on the keyboard: its X11 keycode, its scan code and its
/// USB code.
#[derive(Clone, Copy)]
pub struct Place {
    pub x11: i32,
    pub scan: u32,
    pub extended: bool,
    pub usb: i32,
}

pub mod place {
    use super::Place;

    const fn at(x11: i32, scan: u32, usb: i32) -> Place {
        Place {
            x11,
            scan,
            extended: false,
            usb: 0x07_0000 | usb,
        }
    }

    const fn arrow(x11: i32, scan: u32, usb: i32) -> Place {
        Place {
            extended: true,
            ..at(x11, scan, usb)
        }
    }

    pub const ESCAPE: Place = at(9, 0x01, 0x29);
    pub const A: Place = at(38, 0x1e, 0x04);
    pub const C: Place = at(54, 0x2e, 0x06);
    pub const H: Place = at(43, 0x23, 0x0b);
    pub const M: Place = at(58, 0x32, 0x10);
    pub const Q: Place = at(24, 0x10, 0x14);
    pub const U: Place = at(30, 0x16, 0x18);
    pub const W: Place = at(25, 0x11, 0x1a);
    pub const X: Place = at(53, 0x2d, 0x1b);
    pub const Z: Place = at(52, 0x2c, 0x1d);
    pub const TAB: Place = at(23, 0x0f, 0x2b);
    pub const ENTER: Place = at(36, 0x1c, 0x28);
    pub const BACKSPACE: Place = at(22, 0x0e, 0x2a);
    pub const DOWN: Place = arrow(116, 0x50, 0x51);
    pub const LEFT: Place = arrow(113, 0x4b, 0x50);
    pub const RIGHT: Place = arrow(114, 0x4d, 0x4f);
}

/// A key's own code as the app sends it on this system, the same going down,
/// repeating and coming up: the X11 keycode, or on Windows the scan code with
/// 0xe000 for an extended key, as Chromium reads it there, or on macOS the
/// USB code.
pub fn native(place: Place) -> i32 {
    if cfg!(windows) {
        (place.scan | if place.extended { 0xe000 } else { 0 }) as i32
    } else if cfg!(target_os = "macos") {
        place.usb
    } else {
        place.x11
    }
}

/// A process of the helper's family: its id and CEF's `--type` (empty for
/// the browser process itself), on macOS with a utility's service.
#[cfg(unix)]
#[derive(Debug)]
pub struct Process {
    pub pid: u32,
    pub kind: String,
}

/// The helper and every process below it that runs.
#[cfg(target_os = "macos")]
pub fn family(root: u32) -> Vec<Process> {
    let out = std::process::Command::new("ps")
        .args(["-axwwo", "pid=,ppid=,stat=,command="])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let rows: Vec<(u32, u32, Vec<&str>)> = text
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let (pid, parent) = (words.next()?.parse().ok()?, words.next()?.parse().ok()?);
            // One that ended and waits to be collected counts as gone.
            (!words.next()?.starts_with('Z')).then(|| (pid, parent, words.collect()))
        })
        .collect();
    let mut members: Vec<Process> = Vec::new();
    let mut next: Vec<u32> = vec![root];
    while let Some(pid) = next.pop() {
        if let Some((_, _, words)) = rows.iter().find(|r| r.0 == pid) {
            let switch = |name: &str| words.iter().find_map(|w| w.strip_prefix(name));
            let kind = [switch("--type="), switch("--utility-sub-type=")];
            let kind: Vec<&str> = kind.into_iter().flatten().collect();
            let kind = kind.join(" ");
            members.push(Process { pid, kind });
            next.extend(rows.iter().filter(|r| r.1 == pid).map(|r| r.0));
        }
    }
    members
}

#[cfg(target_os = "linux")]
fn stat(pid: u32) -> Option<Vec<String>> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name in parentheses may hold spaces; fields follow the last ')'.
    let rest = &text[text.rfind(')')? + 2..];
    Some(rest.split(' ').map(String::from).collect())
}

#[cfg(target_os = "linux")]
/// The helper and every process below it.
pub fn family(root: u32) -> Vec<Process> {
    let mut parents = Vec::new();
    for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        if let Some(fields) = stat(pid) {
            parents.push((pid, fields[1].parse::<u32>().unwrap_or(0)));
        }
    }
    let mut members = vec![root];
    let mut i = 0;
    while i < members.len() {
        let parent = members[i];
        members.extend(
            parents
                .iter()
                .filter(|(_, p)| *p == parent)
                .map(|(c, _)| *c),
        );
        i += 1;
    }
    members
        .into_iter()
        .map(|pid| {
            let line = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
            let kind = String::from_utf8_lossy(&line)
                .split('\0')
                .find_map(|a| a.strip_prefix("--type=").map(String::from))
                .unwrap_or_default();
            // Processes the zygote forks keep its command line; their
            // threads tell them apart.
            let threads = threads(pid);
            let has = |name: &str| threads.iter().any(|t| t == name);
            let kind = if pid == root {
                kind
            } else if has("VizCompositorTh") || has("GpuWatchdog") {
                "gpu".into()
            } else if has("Compositor") {
                "renderer".into()
            } else if kind == "zygote" && threads.len() > 1 {
                "zygote child".into()
            } else {
                kind
            };
            Process { pid, kind }
        })
        .collect()
}

#[cfg(target_os = "linux")]
/// The names of a process's threads, of which the system keeps 15 letters.
pub fn threads(pid: u32) -> Vec<String> {
    std::fs::read_dir(format!("/proc/{pid}/task"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|t| std::fs::read_to_string(t.path().join("comm")).ok())
        .map(|c| c.trim().to_owned())
        .collect()
}

#[cfg(target_os = "linux")]
/// User plus system CPU time of a process, in clock ticks (1/100 s).
pub fn cpu_ticks(pid: u32) -> u64 {
    stat(pid)
        .map(|f| f[11].parse::<u64>().unwrap_or(0) + f[12].parse::<u64>().unwrap_or(0))
        .unwrap_or(0)
}

#[cfg(target_os = "linux")]
/// A `kB` line of `/proc/<pid>/<file>`.
pub fn kilobytes(pid: u32, file: &str, key: &str) -> u64 {
    std::fs::read_to_string(format!("/proc/{pid}/{file}"))
        .unwrap_or_default()
        .lines()
        .find_map(|l| {
            l.strip_prefix(key)?
                .trim()
                .strip_suffix("kB")?
                .trim()
                .parse()
                .ok()
        })
        .unwrap_or(0)
}
