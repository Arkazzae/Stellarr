//! The activity helper: CEF's browser process running one windowless
//! browser, started and driven by the app over the stream in
//! `stellarr_engine::link`. The same executable runs CEF's own child
//! processes (renderer, GPU, utilities), which CEF starts with `--type=`.
//!
//! The browser shows only the host page, which the helper serves itself at
//! `<instance>/_stellarr/host/` so that the page has the instance's origin and
//! may frame the activity under the instance's own headers. Everything else
//! the page and the activity load comes from the network unchanged. An
//! activity with an origin of its own is let in by its cookie (`apart`). A
//! video provider's player is shown the same way, in a stricter page
//! (`player`).

pub mod cef;

mod apart;
// The signatures are CEF's, argument for argument.
#[allow(clippy::too_many_arguments)]
mod browser;
#[allow(clippy::too_many_arguments)]
mod host;
#[cfg(target_os = "macos")]
mod macos;
mod player;
mod sandbox;
mod watchdog;

use cef::{Ref, Text, call, lib, zeroed};
#[cfg(not(windows))]
use std::ffi::CString;
use std::ffi::{c_char, c_int, c_void};
use std::io::{BufReader, BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use stellarr_engine::frames::{Frames, Publisher};
use stellarr_engine::wire::{self, FromHelper, Open, ToHelper};

pub use stellarr_engine::exit;

/// The view as the app last sized it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct View {
    /// Physical pixels.
    pub width: u32,
    pub height: u32,
    pub scale: f32,
}

impl View {
    /// The view in CSS pixels, at least one by one.
    pub fn logical(self) -> (i32, i32) {
        let side = |v: u32| ((v as f32 / self.scale).round() as i32).max(1);
        (side(self.width), side(self.height))
    }
}

/// What the browser process shares between CEF's threads and the stream.
pub(crate) struct State {
    out: Mutex<BufWriter<Box<dyn Write + Send>>>,
    pub publisher: Mutex<Publisher>,
    pub view: Mutex<View>,
    pub browser: Mutex<Option<Ref<cef::cef_browser_t>>>,
    pub open: Mutex<Option<Open>>,
    pub switches: Vec<String>,
    /// The engine folder, which every child process is told.
    pub engine: PathBuf,
    /// Whether the engine runs in its sandbox, which every child process on
    /// macOS checks for itself.
    pub sandbox: bool,
    pub next_request: AtomicU64,
}

static STATE: OnceLock<State> = OnceLock::new();

pub(crate) fn state() -> &'static State {
    STATE.get().expect("browser process state")
}

/// Sends a message to the app; a closed stream is noticed by the reader.
pub(crate) fn tell(message: FromHelper) {
    if let Some(state) = STATE.get() {
        let _ = wire::send(&mut *state.out.lock().unwrap(), &message);
    }
}

/// An address without what follows its path, where the secrets are.
pub(crate) fn bare(url: &str) -> &str {
    &url[..url.find(['?', '#']).unwrap_or(url.len())]
}

/// What a request that brought nothing is told of: the server's own status, or
/// the engine's reason when there was no answer. One the page or the helper
/// called off is told of by neither.
pub(crate) fn missed(url: &str, status: i32, code: i32) -> Option<FromHelper> {
    let failed = code != 0 && code != cef::ERR_ABORTED;
    (failed || code == 0 && status >= 400).then(|| FromHelper::Missed {
        url: bare(url).into(),
        status,
        code,
    })
}

/// A line of the helper's own for the app's log.
pub(crate) fn note(level: i32, text: String) {
    tell(FromHelper::Console {
        level,
        source: "engine".into(),
        line: 0,
        text,
    });
}

/// The module handle CEF's arguments carry on Windows.
#[cfg(windows)]
pub fn module() -> *mut c_void {
    // SAFETY: the handle of the running executable, never freed.
    unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()) }
}

/// Null: CEF's arguments carry no module handle here.
#[cfg(not(windows))]
pub fn module() -> *mut c_void {
    std::ptr::null_mut()
}

fn value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .find_map(|a| a.strip_prefix(name)?.strip_prefix('='))
}

/// The process's arguments in the form CEF reads them on this platform.
struct MainArgs {
    #[cfg(not(windows))]
    _strings: Vec<CString>,
    #[cfg(not(windows))]
    _pointers: Vec<*mut c_char>,
    raw: cef::cef_main_args_t,
}

impl MainArgs {
    #[cfg(not(windows))]
    fn new(args: &[String], _instance: *mut c_void) -> Self {
        let strings: Vec<CString> = args
            .iter()
            .map(|a| CString::new(a.as_str()).unwrap_or_default())
            .collect();
        let mut pointers: Vec<*mut c_char> =
            strings.iter().map(|s| s.as_ptr().cast_mut()).collect();
        pointers.push(std::ptr::null_mut());
        let raw = cef::cef_main_args_t {
            argc: strings.len() as c_int,
            argv: pointers.as_mut_ptr(),
        };
        Self {
            _strings: strings,
            _pointers: pointers,
            raw,
        }
    }
    #[cfg(windows)]
    fn new(_args: &[String], instance: *mut c_void) -> Self {
        Self {
            raw: cef::cef_main_args_t {
                instance: instance.cast(),
            },
        }
    }
}

/// The app wants an engine without a sandbox, as a build run from its folder
/// may.
const WITHOUT_SANDBOX: &str = "--stellarr-no-sandbox";

fn engine_dir(args: &[String]) -> Option<PathBuf> {
    value(args, "--stellarr-engine")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("STELLARR_ENGINE_DIR").map(PathBuf::from))
}

/// Runs the helper or one of CEF's child processes; returns the exit code.
///
/// # Safety
/// `instance` is null or the module handle of this process (Windows), and
/// `sandbox_info` null or what CEF's bootstrap passed in.
pub unsafe fn run(args: Vec<String>, instance: *mut c_void, sandbox_info: *mut c_void) -> i32 {
    #[cfg(unix)]
    if args.get(1).is_some_and(|a| a == sandbox::PROBE) {
        return sandbox::probe();
    }
    // Chromium itself would stop only later, with the engine loaded and the
    // hello said. Its child processes never get this argument.
    if args.iter().any(|a| a == "--stellarr-sandbox")
        && let Err(why) = sandbox::allowed()
    {
        eprintln!("stellarr-engine-helper: no sandbox here ({why}), so no start");
        return exit::NO_SANDBOX;
    }
    let Some(dir) = engine_dir(&args) else {
        eprintln!(
            "stellarr-engine-helper: no engine folder (--stellarr-engine or STELLARR_ENGINE_DIR)"
        );
        return exit::NO_ENGINE;
    };
    let main_args = MainArgs::new(&args, instance);
    // One of the engine's own processes: its sandbox comes before the engine.
    #[cfg(target_os = "macos")]
    let _sandbox = if value(&args, "--type").is_some() {
        // From the browser process (`browser::before_child_launch`). Chromium's
        // own `--no-sandbox` says no more than that it gave this process none.
        let wanted = !args.iter().any(|a| a == WITHOUT_SANDBOX);
        match macos::Sandbox::enter(&dir, &main_args.raw, wanted) {
            Ok(sandbox) => Some(sandbox),
            Err(message) => {
                eprintln!("stellarr-engine-helper: {message}");
                return exit::NO_SANDBOX;
            }
        }
    } else {
        None
    };
    if let Err(message) = cef::load(&dir) {
        eprintln!("stellarr-engine-helper: {message}");
        return exit::NO_ENGINE;
    }
    let app = browser::app();
    // SAFETY: the library is loaded and its API version set; the app object
    // is ours and CEF takes the reference we hand it.
    let code = unsafe {
        (lib().cef_execute_process)(&main_args.raw, app.clone().into_raw(), sandbox_info)
    };
    if code >= 0 {
        return code;
    }
    browser_process(&args, &dir, &main_args, app, sandbox_info)
}

fn browser_process(
    args: &[String],
    dir: &std::path::Path,
    main_args: &MainArgs,
    app: Ref<cef::cef_app_t>,
    sandbox_info: *mut c_void,
) -> i32 {
    #[cfg(target_os = "macos")]
    if !macos::follow_app() {
        return exit::NO_APP;
    }
    // CEF's child processes find the engine on their command line (see
    // `browser::before_child_launch`), and through the environment those
    // outside a sandbox inherit.
    // SAFETY: no other thread of this process runs yet.
    unsafe { std::env::set_var("STELLARR_ENGINE_DIR", dir) };
    let link = match stellarr_engine::link::connect(args) {
        Ok(link) => link,
        Err(e) => {
            eprintln!("stellarr-engine-helper: no app: {e}");
            return exit::NO_APP;
        }
    };
    let frames = match value(args, "--stellarr-frames").map(|p| Frames::open(p.as_ref())) {
        Some(Ok(frames)) => frames,
        other => {
            eprintln!(
                "stellarr-engine-helper: no picture file: {:?}",
                other.map(|r| r.err())
            );
            return exit::NO_APP;
        }
    };
    let profile = value(args, "--stellarr-profile").map(PathBuf::from);
    let given = |name: &str| args.iter().any(|a| a == name);
    // What the check above gave, not only what the app asked for. The hello
    // comes before the first of the engine's processes; on macOS one of those
    // that finds itself without a sandbox ends (`macos::Sandbox`).
    // On Windows only CEF's bootstrap brings the sandbox: started any other
    // way, the engine runs without one whatever the app asked for.
    let sandbox = (given("--stellarr-sandbox")
        || (given("--stellarr-try-sandbox")
            && sandbox::allowed()
                .inspect_err(|why| {
                    eprintln!("stellarr-engine-helper: no sandbox here ({why}); running without it")
                })
                .is_ok()))
        && (cfg!(not(windows)) || !sandbox_info.is_null());
    let mut out = BufWriter::new(link.writer);
    let _ = wire::send(
        &mut out,
        &FromHelper::Hello {
            protocol: wire::PROTOCOL,
            engine: cef::CEF_VERSION.into(),
            sandbox,
        },
    );
    let mut reader = BufReader::new(link.reader);
    let Ok(Some(ToHelper::Start { apart })) = wire::receive(&mut reader) else {
        eprintln!("stellarr-engine-helper: the app did not say what to start with");
        return exit::NO_APP;
    };
    let switches = switches(
        args.iter()
            .filter_map(|a| a.strip_prefix("--stellarr-switch=")),
        &apart,
    );
    let _ = STATE.set(State {
        out: Mutex::new(out),
        publisher: Mutex::new(Publisher::new(frames)),
        view: Mutex::new(View {
            width: 1280,
            height: 720,
            scale: 1.0,
        }),
        browser: Mutex::new(None),
        open: Mutex::new(None),
        switches,
        engine: dir.to_path_buf(),
        sandbox,
        next_request: AtomicU64::new(1),
    });
    *READER.lock().unwrap() = Some(reader);

    let exe = std::env::current_exe().unwrap_or_default();
    let paths: Vec<Text> = [
        exe.display().to_string(),
        profile
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        dir.display().to_string(),
        dir.join("locales").display().to_string(),
        profile
            .as_ref()
            .map(|p| p.join("engine.log").display().to_string())
            .unwrap_or_default(),
        // On macOS the application the executable is in:
        // `<application>/Contents/MacOS/<executable>`.
        exe.ancestors()
            .nth(3)
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
    ]
    .iter()
    .map(|p| Text::new(p))
    .collect();
    let mut settings: cef::cef_settings_t = zeroed();
    settings.size = std::mem::size_of::<cef::cef_settings_t>();
    settings.no_sandbox = (!sandbox) as c_int;
    // On Windows CEF starts its processes from this executable by itself,
    // and naming one there turns its sandbox off.
    if cfg!(not(windows)) {
        settings.browser_subprocess_path = paths[0].cef();
    }
    // No cache folder: the page's cookies, storage and cache stay in
    // memory. The profile holds only the engine's own files, and the app
    // removes it with the helper.
    settings.root_cache_path = paths[1].cef();
    if cfg!(target_os = "macos") {
        // The framework, which holds the resources and the languages.
        settings.framework_dir_path = paths[2].cef();
        settings.main_bundle_path = paths[5].cef();
    } else {
        settings.resources_dir_path = paths[2].cef();
        settings.locales_dir_path = paths[3].cef();
    }
    settings.log_file = paths[4].cef();
    settings.remote_debugging_port = 0;
    settings.log_severity = cef::LOGSEVERITY_WARNING;
    settings.windowless_rendering_enabled = 1;
    settings.persist_session_cookies = 0;
    settings.background_color = 0xff15_1327;
    #[cfg(target_os = "macos")]
    macos::application();
    // SAFETY: settings point at strings that outlive the call, which copies them.
    let started =
        unsafe { (lib().cef_initialize)(&main_args.raw, &settings, app.into_raw(), sandbox_info) };
    if started == 0 {
        eprintln!(
            "stellarr-engine-helper: the engine did not start (see engine.log in the profile)"
        );
        tell(FromHelper::Closed);
        return exit::NO_START;
    }
    // SAFETY: the engine runs; this thread is its UI thread until quit.
    unsafe {
        (lib().cef_run_message_loop)();
        (lib().cef_shutdown)();
    }
    tell(FromHelper::Closed);
    0
}

/// Switches no helper starts with, whoever asks: the ones that open the
/// engine to another program, drop the sandbox the app asked for, lower
/// the walls between sites and between pages and files, put the page's
/// processes in one, or load extensions.
const REFUSED: [&str; 10] = [
    "remote-debugging",
    "remote-allow-origins",
    "no-sandbox",
    "disable-web-security",
    "allow-file-access",
    "disable-site-isolation",
    "single-process",
    "no-zygote",
    "load-extension",
    "disable-extensions-except",
];

/// What the engine starts with on macOS besides.
const MACOS: [&str; 4] = [
    // It would ask for the person's keychain, to keep a key there for cookies
    // on a disk; the helper's stay in memory.
    "use-mock-keychain",
    // It would ask the person to allow it notices as it starts, and again and
    // again start a process for them that Chromium gives no sandbox. No page
    // may show one.
    "disable-features=SystemNotifications",
    // Nor does a page get a camera or a microphone (`browser::media_access`),
    // but the engine lists them before it says no: made-up ones, so that it
    // never looks at the person's, and not in the process Chromium has for
    // cameras, which has no sandbox either.
    "use-fake-device-for-media-stream",
    "enable-features=RunVideoCaptureServiceInBrowserProcess",
];

/// The engine switches a helper starts with: the app's, less the refused
/// ones, never with extensions, and an activity's own origin in a process of
/// its own, also where it shares a registrable domain with the instance.
fn switches<'a>(given: impl Iterator<Item = &'a str>, apart: &str) -> Vec<String> {
    let refused = |s: &&str| {
        let name = s.split('=').next().unwrap_or_default();
        REFUSED.iter().any(|r| name.starts_with(r))
    };
    let macos: &[&str] = if cfg!(target_os = "macos") {
        &MACOS
    } else {
        &[]
    };
    given
        .filter(|s| !refused(s))
        .chain(["disable-extensions"])
        .chain(macos.iter().copied())
        .map(String::from)
        .chain((!apart.is_empty()).then(|| format!("isolate-origins={apart}")))
        .collect()
}

static READER: Mutex<Option<BufReader<Box<dyn std::io::Read + Send>>>> = Mutex::new(None);

/// How long the engine has to close once the app's stream ended.
const LEAVING: std::time::Duration = std::time::Duration::from_secs(1);

/// Ends this process without running anything more of it: the engine's
/// threads may hold what an orderly exit waits for. The engine's processes
/// notice their browser process went and end too.
fn leave_now() -> ! {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            safe fn _exit(status: c_int) -> !;
        }
        _exit(exit::NO_APP)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        // SAFETY: ends this process, which the pseudo handle always names.
        unsafe { TerminateProcess(GetCurrentProcess(), exit::NO_APP as u32) };
        unreachable!("the process ended")
    }
}

/// Starts reading the app's messages once the engine can take them.
pub(crate) fn start_reading() {
    let Some(mut reader) = READER.lock().unwrap().take() else {
        return;
    };
    let _ = std::thread::Builder::new()
        .name("engine-app".into())
        .spawn(move || {
            loop {
                match wire::receive::<ToHelper>(&mut reader) {
                    Ok(Some(message)) => receive(message),
                    // The app went away: close the browser and leave, at
                    // once if closing takes longer than a moment.
                    _ => {
                        on_ui(browser::close);
                        std::thread::sleep(LEAVING);
                        leave_now();
                    }
                }
            }
        });
}

/// Handles one message from the app, on the stream's thread.
fn receive(message: ToHelper) {
    match message {
        ToHelper::Reply { id, ok, body } => host::reply(id, ok, body),
        ToHelper::Release { slot } => {
            let waiting = state().publisher.lock().unwrap().release(slot);
            if waiting {
                on_ui(browser::invalidate);
            }
        }
        other => on_ui(move || browser::handle(other)),
    }
}

/// Runs `job` on CEF's UI thread.
pub(crate) fn on_ui(job: impl FnOnce() + Send + 'static) {
    let task = browser::task(Box::new(job));
    // SAFETY: the engine runs and takes the task's reference.
    unsafe { (lib().cef_post_task)(cef::TID_UI, task.into_raw()) };
}

/// Hands a JSON message to the host page.
pub(crate) fn push(body: &str) {
    run_script(&format!("window.__stellarrHost?.deliver({body});"));
}

/// Runs a script of the helper's own in the host page.
pub(crate) fn run_script(code: &str) {
    let Some(browser) = state().browser.lock().unwrap().clone() else {
        return;
    };
    let code = Text::new(code);
    let url = Text::new("stellarr:push");
    let browser = browser.ptr();
    // SAFETY: a live browser on the UI thread; the frame reference is ours.
    unsafe {
        let Some(frame) = Ref::adopt(call!(browser.get_main_frame())) else {
            return;
        };
        let frame = frame.ptr();
        call!(frame.execute_java_script(&code.cef(), &url.cef(), 0));
    }
}

/// Windows: CEF's bootstrap executable loads this library and calls one of
/// these with the sandbox it set up and the engine version it was built for.
#[cfg(windows)]
mod bootstrap {
    use super::*;

    fn matches(version: *const cef::cef_version_info_t) -> bool {
        // SAFETY: the bootstrap passes a filled version record or null.
        let Some(v) = (unsafe { version.as_ref() }) else {
            return true;
        };
        let pinned: Vec<i32> = cef::CEF_VERSION
            .split(|c: char| !c.is_ascii_digit())
            .take(3)
            .filter_map(|p| p.parse().ok())
            .collect();
        pinned
            == [
                v.cef_version_major,
                v.cef_version_minor,
                v.cef_version_patch,
            ]
    }

    /// The console variant (`bootstrapc.exe`).
    #[unsafe(no_mangle)]
    pub extern "C" fn RunConsoleMain(
        _argc: c_int,
        _argv: *mut *mut c_char,
        sandbox_info: *mut c_void,
        version: *mut cef::cef_version_info_t,
    ) -> c_int {
        if !matches(version) {
            return exit::NO_ENGINE;
        }
        // SAFETY: as the bootstrap handed them over.
        unsafe { run(arguments(), module(), sandbox_info) }
    }

    /// The windowed variant (`bootstrap.exe`), which shows no console.
    #[unsafe(no_mangle)]
    pub extern "C" fn RunWinMain(
        instance: *mut c_void,
        _command_line: *mut u16,
        _show: c_int,
        sandbox_info: *mut c_void,
        version: *mut cef::cef_version_info_t,
    ) -> c_int {
        if !matches(version) {
            return exit::NO_ENGINE;
        }
        // SAFETY: as the bootstrap handed them over.
        unsafe { run(arguments(), instance, sandbox_info) }
    }
}

/// The process's arguments, any that are not Unicode made lossless enough.
pub fn arguments() -> Vec<String> {
    std::env::args_os()
        .map(|a| a.to_string_lossy().into_owned())
        .collect()
}

pub(crate) fn next_request() -> u64 {
    state().next_request.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_request_that_failed_is_told_without_its_query() {
        let url = "https://planted.example/videoplayback?sig=planted#planted";
        let missed = |status, code| super::missed(url, status, code);
        let told = |status, code| super::FromHelper::Missed {
            url: "https://planted.example/videoplayback".into(),
            status,
            code,
        };
        assert_eq!(missed(200, 0), None);
        assert_eq!(missed(403, 0), Some(told(403, 0)));
        // Reset in the middle of an answer that had begun well.
        assert_eq!(missed(200, -101), Some(told(200, -101)));
        // Called off by the page, or by this helper.
        assert_eq!(missed(0, crate::cef::ERR_ABORTED), None);
        assert_eq!(super::bare("https://a.test"), "https://a.test");
    }

    #[test]
    fn a_helper_refuses_switches_that_open_or_weaken_the_engine() {
        let given = [
            "ozone-platform=headless",
            "remote-debugging-port=9222",
            "remote-debugging-pipe",
            "remote-allow-origins=*",
            "no-sandbox",
            "disable-web-security",
            "allow-file-access-from-files",
            "disable-site-isolation-trials",
            "single-process",
            "load-extension=/tmp/x",
            "disable-gpu-compositing",
        ];
        let mut left = vec![
            "ozone-platform=headless",
            "disable-gpu-compositing",
            "disable-extensions",
        ];
        if cfg!(target_os = "macos") {
            left.extend(super::MACOS);
        }
        assert_eq!(super::switches(given.into_iter(), ""), left);
        let own = "https://a1.act.chat.test";
        assert_eq!(
            super::switches(std::iter::empty(), own).last(),
            Some(&format!("isolate-origins={own}"))
        );
    }
}
