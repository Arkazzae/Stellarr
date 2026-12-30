//! Where the activity engine is and how a helper starts: the helper beside
//! the app, its engine pack, a folder only this user enters for the shared
//! picture and the browser profiles, the folder downloads are saved in, and
//! the sandbox rule. Finding the engine creates nothing; the folders are
//! made when a helper starts.
use super::pump::origin;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use stellarr_engine::{Config, Engine, FromHelper, Open, Sandbox};

mod check;

/// The largest picture a helper paints, per side.
pub(super) const MOST: u32 = 2048;
/// How long a started helper may take to say hello.
const PATIENCE: Duration = Duration::from_secs(10);
/// The helper, the engine pack and the engine's library in the pack, from
/// the app's folder; on macOS from the bundle's `Contents`, where the engine
/// is an application of its own.
const HELPER: &str = if cfg!(windows) {
    "stellarr-engine-helper.exe"
} else if cfg!(target_os = "macos") {
    "Frameworks/Stellarr Engine.app/Contents/MacOS/stellarr-engine-helper"
} else {
    "stellarr-engine-helper"
};
const PACK: &str = if cfg!(target_os = "macos") {
    "Frameworks/Stellarr Engine.app/Contents/Frameworks/Chromium Embedded Framework.framework"
} else {
    "engine"
};
const LIBRARY: &str = if cfg!(windows) {
    "libcef.dll"
} else if cfg!(target_os = "macos") {
    "Chromium Embedded Framework"
} else {
    "libcef.so"
};

/// Whether the engine's own sandbox runs on Windows and macOS: always,
/// whatever lies beside the app. The helper on Windows is CEF's bootstrap,
/// which sets the sandbox up before it loads the helper's library; a helper
/// started any other way runs without one. On macOS every process of the
/// engine puts itself into its sandbox, or does not start.
#[cfg(any(windows, target_os = "macos"))]
pub(super) fn sandbox() -> bool {
    true
}

/// Whether the engine's own sandbox runs where no package says otherwise:
/// a build run from its folder. The deb and rpm packages ship an AppArmor
/// profile for the helper and require the sandbox in their `packaged` file;
/// the AppImage's tries it.
#[cfg(not(any(windows, target_os = "macos")))]
pub(super) fn sandbox() -> bool {
    false
}

/// Has the engine composite a page on the processor. It then leaves out the
/// whole frame of a page that draws with WebGPU, so an activity gets this only
/// on Linux without [VULKAN], where the engine has no WebGPU to offer and
/// composites so anyway: left to find that out as a page starts, it takes
/// away the WebGL context of a quick one, whose canvas stays blank.
const ON_PROCESSOR: &str = "disable-gpu-compositing";

/// Has the engine on Linux composite with Vulkan, without which it offers no
/// WebGPU where it has no display. WebGL stays on OpenGL: told to draw that
/// with Vulkan too (`use-angle=vulkan`), an engine whose Vulkan does not start
/// has no WebGL left.
const VULKAN: &str = "enable-features=Vulkan";

/// Whether the app draws its own window with Vulkan on a graphics card.
static ON_VULKAN: AtomicBool = AtomicBool::new(false);

pub(super) fn drawn_with_vulkan(on: bool) {
    ON_VULKAN.store(on, Ordering::Relaxed)
}

/// The switch that says what puts a page together. A player draws with no
/// WebGPU.
pub(super) fn composites(player: bool, vulkan: bool) -> Option<&'static str> {
    let linux = cfg!(target_os = "linux");
    match (player, vulkan) {
        (false, true) if linux => Some(VULKAN),
        (false, _) if !linux => None,
        _ => Some(ON_PROCESSOR),
    }
}

/// The engine switches every helper starts with. The helper paints off
/// screen, so on Linux it needs no display (`ozone-platform=headless`); what
/// composites is up to the page ([Setup::switches_for]). WebGL keeps the software
/// renderer for a machine whose GPU does not start
/// (`enable-unsafe-swiftshader`). A page may play at once: the person asked
/// for it with a press the engine never hears of, since it was in the app,
/// where a browser counts it for the page. No switch keeps a page from
/// stopping its pictures right after it opens; the helper's watchdog catches
/// that.
pub(super) fn engine_switches() -> Vec<String> {
    let switches = [
        "enable-unsafe-swiftshader",
        "autoplay-policy=no-user-gesture-required",
    ];
    #[allow(unused_mut)]
    let mut switches = switches.map(String::from).to_vec();
    #[cfg(target_os = "linux")]
    {
        switches.push("ozone-platform=headless".into());
        let (mouse, touch) = stellarr_client::system::pointers();
        switches.push(pointers(mouse, touch));
    }
    switches
}

/// Without a display the engine finds neither a mouse nor a touch screen, so
/// the app tells it what the computer has, which pages ask with
/// `(hover: hover)`, `(pointer: coarse)` and `navigator.maxTouchPoints`. In
/// Chromium's numbers, a mouse before a touch screen as it has them; where
/// neither is known, there is a mouse.
#[cfg(any(target_os = "linux", test))]
pub(super) fn pointers(mouse: bool, touch: bool) -> String {
    let mouse = mouse || !touch;
    let (fine, coarse) = (4, 2);
    let main = if mouse { fine } else { coarse };
    let all = main | if touch { coarse } else { 0 };
    let hover = if mouse { 2 } else { 1 };
    let points = if touch { 10 } else { 0 };
    format!(
        "blink-settings=availablePointerTypes={all},primaryPointerType={main},availableHoverTypes={hover},primaryHoverType={hover},maxTouchPoints={points}"
    )
}

/// What a video provider's player adds: its peer connections stay out of the
/// person's own network as its other requests do.
const PLAYER_SWITCH: &str = "enable-features=LocalNetworkAccessChecksWebRTC";

/// What a package says of itself in `packaged` beside the app: `key=value`
/// lines, of which the app reads `sandbox`: `required` (deb, rpm and Arch
/// package) or `try` (the AppImage, which runs on systems that refuse it).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Packaged {
    pub sandbox: Sandbox,
}

impl Packaged {
    /// The `packaged` file in the app's folder, if there is one.
    fn beside(dir: &Path) -> Option<Packaged> {
        let file = dir.join("packaged");
        if std::fs::metadata(&file).ok()?.len() > 4096 {
            return None;
        }
        Some(Packaged::read(&std::fs::read_to_string(file).ok()?))
    }

    pub(super) fn read(text: &str) -> Packaged {
        let value = |key: &str| {
            text.lines()
                .find_map(|line| line.trim().strip_prefix(key)?.strip_prefix('='))
                .map(str::trim)
        };
        Packaged {
            sandbox: match value("sandbox") {
                Some("required") => Sandbox::On,
                Some("try") => Sandbox::Try,
                _ => Sandbox::Off,
            },
        }
    }
}

/// The key of the certificate the person pinned for an instance, as the
/// engine takes it (`stellarr_client::trust::pinned_key`); `None` when an
/// authority vouches for the instance.
pub(super) type PinnedKey = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// What starting a helper takes. Shared by every page of a scene; a private
/// folder it made for itself goes with it.
pub(crate) struct Setup {
    helper: PathBuf,
    engine: PathBuf,
    /// The user's runtime folder; without one a private folder is made in
    /// the temporary folder.
    base: Option<PathBuf>,
    runtime: OnceLock<Option<Runtime>>,
    downloads: Option<PathBuf>,
    pub(super) sandbox: Sandbox,
    switches: Vec<String>,
    pub(super) pinned: PinnedKey,
    patience: Duration,
    /// The helper's own output, kept only by tests: it may name the page.
    #[cfg(test)]
    pub(super) log: Option<PathBuf>,
    /// Starts the stand-in of `stellarr_engine::fake` instead of the helper.
    #[cfg(test)]
    pub(super) fake: Option<std::sync::Arc<std::sync::Mutex<stellarr_engine::fake::Mode>>>,
    #[cfg(test)]
    pub(super) watch: std::sync::Arc<Watch>,
}

struct Runtime {
    path: PathBuf,
    /// Made for this app alone, and removed with the setup.
    own: bool,
}

/// What `find` reads from the process: the app's folder and the variables
/// that matter, each an absolute path, and the downloads folder.
#[derive(Default)]
pub(super) struct Lookup {
    pub exe: Option<PathBuf>,
    pub helper: Option<PathBuf>,
    pub engine: Option<PathBuf>,
    pub runtime: Option<PathBuf>,
    pub downloads: Option<PathBuf>,
    /// The package's own word, from beside the app.
    pub packaged: Option<Packaged>,
}

impl Setup {
    /// The engine beside the app, if it is installed: the helper from
    /// `STELLARR_ENGINE_HELPER`, else next to the app's executable, and the
    /// engine pack from `STELLARR_ENGINE_DIR`, else `engine` next to it,
    /// holding libcef; on macOS both in the app's bundle. An installed
    /// package takes only its own.
    pub(crate) fn find() -> Option<Setup> {
        let var = |name: &str| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        };
        let exe = std::env::current_exe().ok();
        let exe = exe.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        Setup::at(Lookup {
            packaged: exe.as_deref().and_then(Packaged::beside),
            exe,
            helper: var("STELLARR_ENGINE_HELPER"),
            engine: var("STELLARR_ENGINE_DIR"),
            runtime: var("XDG_RUNTIME_DIR"),
            // The app's own: a page saves where the message menu does.
            downloads: stellarr_client::system::downloads(),
        })
    }

    pub(super) fn at(lookup: Lookup) -> Option<Setup> {
        // A package's AppArmor profile is for the helper at its real path:
        // no variable moves the helper or the pack of an installed package.
        let (helper, engine) = match lookup.packaged {
            Some(_) => (None, None),
            None => (lookup.helper, lookup.engine),
        };
        let home = match lookup.exe.as_deref() {
            Some(exe) if cfg!(target_os = "macos") => exe.parent(),
            exe => exe,
        };
        let helper = helper.or_else(|| home.map(|d| d.join(HELPER)))?;
        let engine = engine.or_else(|| home.map(|d| d.join(PACK)))?;
        if !helper.is_file() || !engine.join(LIBRARY).is_file() {
            return None;
        }
        Some(Setup {
            helper,
            engine,
            base: lookup.runtime.map(|r| r.join("stellarr")),
            runtime: OnceLock::new(),
            downloads: lookup.downloads,
            sandbox: match lookup.packaged {
                _ if sandbox() => Sandbox::On,
                Some(packaged) => packaged.sandbox,
                None => Sandbox::Off,
            },
            switches: engine_switches(),
            pinned: Arc::new(stellarr_client::trust::pinned_key),
            patience: PATIENCE,
            #[cfg(test)]
            log: None,
            #[cfg(test)]
            fake: None,
            #[cfg(test)]
            watch: Default::default(),
        })
    }

    /// The folder for the shared picture and the profiles, made on first use.
    fn runtime(&self) -> io::Result<&Path> {
        self.runtime
            .get_or_init(|| make_runtime(self.base.as_deref()))
            .as_ref()
            .map(|r| r.path.as_path())
            .ok_or_else(|| io::Error::other("no private folder for the activity engine"))
    }

    /// A browser profile for one helper start, fresh each time. What a page
    /// may keep, it keeps in the room; an activity with an origin of its own
    /// has the browser's storage too, which goes with the helper.
    pub(super) fn profile(&self) -> io::Result<PathBuf> {
        Ok(self
            .runtime()?
            .join(format!("profile-{}-{:016x}", std::process::id(), random())))
    }

    /// The downloads folder, made if missing; None refuses downloads.
    pub(super) fn downloads(&self) -> Option<&Path> {
        let dir = self.downloads.as_deref()?;
        std::fs::create_dir_all(dir).ok()?;
        Some(dir)
    }

    /// The engine's switches for a page of the instance at its origin. The
    /// engine refuses a certificate no authority vouches for, and with it
    /// every frame and file from that address, so an instance the person
    /// pinned gets its key accepted. Only the instance the page opens:
    /// another one the person pinned stays refused in this helper. A player
    /// loads nothing from the instance, nor does an activity with an origin
    /// of its own, whose certificate has to be one a browser takes: no key is
    /// accepted for either.
    pub(super) fn switches_for(&self, open: &Open) -> Vec<String> {
        let mut switches = self.switches.clone();
        let vulkan = ON_VULKAN.load(Ordering::Relaxed);
        switches.extend(composites(open.player, vulkan).map(String::from));
        if open.player {
            switches.push(PLAYER_SWITCH.into());
        } else if open.pass.is_none()
            && let Some(key) = (self.pinned)(&open.origin)
        {
            switches.push(format!("ignore-certificate-errors-spki-list={key}"));
        }
        switches
    }

    /// The sandbox a page runs in. An activity comes from the person's own
    /// instance, and the AppImage runs it without one where the system
    /// refuses it. A player shows the open internet, advertisements and all:
    /// there it does not start, and the browser takes the video.
    fn sandbox_for(&self, open: &Open) -> Sandbox {
        match self.sandbox {
            Sandbox::Try if open.player => Sandbox::On,
            sandbox => sandbox,
        }
    }

    /// Starts a helper for the page `open` names, with `profile`; `wake`
    /// runs after each message.
    pub(super) fn spawn(
        &self,
        profile: &Path,
        open: &Open,
        wake: Box<dyn Fn() + Send>,
    ) -> io::Result<(Engine, Receiver<FromHelper>)> {
        let switches = self.switches_for(open);
        #[cfg(test)]
        self.watch.switches.lock().unwrap().push(switches.clone());
        let config = Config {
            helper: self.helper.clone(),
            engine: self.engine.clone(),
            profile: profile.to_path_buf(),
            runtime: self.runtime()?.to_path_buf(),
            max_width: MOST,
            max_height: MOST,
            sandbox: self.sandbox_for(open),
            apart: match open.pass {
                Some(_) => origin(&open.src).into(),
                None => String::new(),
            },
            switches,
            #[cfg(test)]
            log: self.log.clone(),
            #[cfg(not(test))]
            log: None,
            patience: self.patience,
        };
        #[cfg(test)]
        if let Some(mode) = &self.fake {
            let mode = *mode.lock().unwrap();
            let started = Engine::spawn_fake(&config, mode, Some(wake));
            if let Err(error) = &started {
                self.watch.refused.lock().unwrap().push(error.kind())
            }
            return started;
        }
        Engine::spawn(&config, Some(wake))
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        if let Some(Some(r)) = self.runtime.get()
            && r.own
        {
            let _ = std::fs::remove_dir_all(&r.path);
        }
    }
}

/// The user's runtime folder's own `stellarr`, or a fresh private folder in
/// the temporary folder.
fn make_runtime(base: Option<&Path>) -> Option<Runtime> {
    if let Some(path) = base {
        private(path, false).ok()?;
        return Some(Runtime {
            path: path.to_path_buf(),
            own: false,
        });
    }
    let path =
        std::env::temp_dir().join(format!("stellarr-{}-{:016x}", std::process::id(), random()));
    private(&path, true).ok()?;
    Some(Runtime { path, own: true })
}

/// Makes a folder only this user enters. `fresh` refuses one already there;
/// otherwise one there must be a folder, and is closed to others.
fn private(path: &Path, fresh: bool) -> io::Result<()> {
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        builder
    };
    #[cfg(not(unix))]
    let builder = std::fs::DirBuilder::new();
    match builder.create(path) {
        Err(e) if !fresh && e.kind() == io::ErrorKind::AlreadyExists => {
            let meta = std::fs::symlink_metadata(path)?;
            if !meta.is_dir() {
                return Err(io::Error::other("not a folder"));
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if meta.permissions().mode() & 0o077 != 0 {
                    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
                }
            }
            Ok(())
        }
        other => other,
    }
}

/// A random number from the standard library's hasher seed, for names that
/// must not collide.
fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
}

/// What tests see of the helpers a setup started.
#[cfg(test)]
#[derive(Default)]
pub(super) struct Watch {
    /// Console lines, each after the number of the start that said it.
    pub console: std::sync::Mutex<Vec<(usize, String)>>,
    pub starts: std::sync::atomic::AtomicUsize,
    /// Why each start of the stand-in failed, in order.
    pub refused: std::sync::Mutex<Vec<io::ErrorKind>>,
    pub frames: std::sync::atomic::AtomicUsize,
    pub audio: std::sync::atomic::AtomicUsize,
    /// How long taking each frame into the picture took.
    pub takes: std::sync::Mutex<Vec<Duration>>,
    pub first: std::sync::Mutex<Option<std::time::Instant>>,
    pub size: std::sync::Mutex<(u32, u32)>,
    pub pid: std::sync::Mutex<Option<u32>>,
    /// How long each start was given to close, in order.
    pub stops: std::sync::Mutex<Vec<Duration>>,
    /// The engine's switches at each start, in order.
    pub switches: std::sync::Mutex<Vec<Vec<String>>>,
    /// What the pages brought to the app's log.
    pub told: std::sync::Mutex<Vec<String>>,
    /// What each start shares with its body, in order.
    pub runs: std::sync::Mutex<Vec<std::sync::Arc<super::pump::Shared>>>,
}

#[cfg(test)]
impl Watch {
    pub(super) fn said(&self, start: usize, text: &str) -> bool {
        let lines = self.console.lock().unwrap();
        lines.iter().any(|(n, t)| *n == start && t == text)
    }
    pub(super) fn lines(&self, start: usize) -> Vec<String> {
        let lines = self.console.lock().unwrap();
        lines
            .iter()
            .filter(|(n, _)| *n == start)
            .map(|(_, t)| t.clone())
            .collect()
    }
}

#[cfg(test)]
impl Setup {
    /// A setup in `dir` for tests: no executable is looked for.
    pub(super) fn testing(
        helper: PathBuf,
        engine: PathBuf,
        dir: &Path,
        patience: Duration,
    ) -> Setup {
        Setup {
            helper,
            engine,
            base: Some(dir.join("runtime")),
            runtime: OnceLock::new(),
            downloads: Some(dir.join("downloads")),
            sandbox: Sandbox::Off,
            switches: engine_switches(),
            pinned: Arc::new(|_: &str| None),
            patience,
            log: None,
            fake: None,
            watch: Default::default(),
        }
    }
    /// The stand-in helper on a thread, in `mode` until the test changes it.
    pub(super) fn fake(mode: stellarr_engine::fake::Mode, dir: &Path, patience: Duration) -> Setup {
        let mut setup = Setup::testing(dir.join("none"), dir.join("none"), dir, patience);
        setup.fake = Some(std::sync::Arc::new(std::sync::Mutex::new(mode)));
        setup
    }
    /// The engine of the package whose app is in `folder`, as that app finds
    /// it.
    #[cfg(target_os = "linux")]
    pub(super) fn package(folder: &Path, dir: &Path) -> Setup {
        Setup::at(Lookup {
            exe: Some(folder.into()),
            runtime: Some(dir.into()),
            packaged: Some(Packaged::beside(folder).expect("a package's word")),
            ..Default::default()
        })
        .expect("a package with the engine")
    }
    /// Only the real engine's tests, on Linux and macOS, pass others.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(super) fn switches(&mut self, switches: Vec<String>) {
        self.switches = switches;
    }
    pub(super) fn sandboxed(&self) -> Sandbox {
        self.sandbox
    }
    pub(super) fn engine(&self) -> &Path {
        &self.engine
    }
}
