//! Starting the real helper against the engine pack in `STELLARR_ENGINE_DIR`.
//! Extra engine switches for the machine at hand (for example
//! `ozone-platform=headless`) come from `STELLARR_ENGINE_SWITCHES`, separated
//! by `;`; screenshots go to `STELLARR_ENGINE_SHOTS` when it is set.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use stellarr_engine::{Config, Engine, FromHelper, Open, Picture, ToHelper};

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

pub fn workdir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("stellarr-engine-{name}-{}", std::process::id()));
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
    })
}

/// A running helper with the app's copy of its picture and what it said.
pub struct Run {
    pub engine: Engine,
    pub events: Receiver<FromHelper>,
    pub picture: Picture,
    /// Everything but frames, in order.
    pub said: Vec<FromHelper>,
    pub frames: usize,
    pub dir: PathBuf,
    pub log: PathBuf,
}

impl Run {
    pub fn start(name: &str, sandbox: bool, switches: &[String]) -> std::io::Result<Run> {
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
            helper: env!("CARGO_BIN_EXE_stellarr-engine-helper").into(),
            engine: engine_dir(),
            profile: dir.join("profile"),
            runtime: dir.clone(),
            max_width: 2560,
            max_height: 1440,
            sandbox,
            switches: all,
            log: Some(log.clone()),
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

    /// Takes whatever arrives for `time`.
    pub fn idle(&mut self, time: Duration) {
        let _ = self.wait(time, |_| false);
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
