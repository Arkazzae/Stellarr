//! What the operating system knows about the person's computer that the
//! app follows: where settings and downloads live, the language of its
//! interface, and whether the app already runs.
use std::path::PathBuf;
#[cfg(not(windows))]
use std::{ffi::OsString, path::Path};

/// This app's folder among the person's settings: the roaming app data on
/// Windows, Application Support on macOS, the XDG config directory elsewhere.
pub fn config_dir() -> Option<PathBuf> {
    folder("APPDATA", "XDG_CONFIG_HOME", ".config")
}

/// This app's folder for what belongs to this computer alone: the local app
/// data on Windows, Application Support on macOS, the XDG data directory
/// elsewhere.
pub fn data_dir() -> Option<PathBuf> {
    folder("LOCALAPPDATA", "XDG_DATA_HOME", ".local/share")
}

fn folder(windows: &str, xdg: &str, home: &str) -> Option<PathBuf> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let base = if cfg!(windows) {
        absolute(windows)
    } else if cfg!(target_os = "macos") {
        absolute("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        absolute(xdg).or_else(|| absolute("HOME").map(|h| h.join(home)))
    }?;
    Some(base.join("stellarr"))
}

/// Where saved files go: the Downloads known folder on Windows, wherever
/// the person moved it; the XDG download directory elsewhere, which a
/// Polish desktop names `~/Pobrane`; `Downloads` in the home folder when
/// neither is known.
#[cfg(windows)]
pub fn downloads() -> Option<PathBuf> {
    known_downloads().or_else(|| {
        let home = PathBuf::from(std::env::var_os("USERPROFILE")?);
        home.is_absolute().then(|| home.join("Downloads"))
    })
}

/// Where saved files go: the XDG download directory, which a Polish
/// desktop names `~/Pobrane`, or `Downloads` in the home folder.
#[cfg(not(windows))]
pub fn downloads() -> Option<PathBuf> {
    xdg_downloads(
        |name| std::env::var_os(name),
        |path| {
            std::fs::metadata(path)
                .ok()
                .filter(|file| file.len() <= 64 * 1024)
                .and_then(|_| std::fs::read_to_string(path).ok())
        },
    )
}

/// The XDG download directory: the variable when set, then the line in
/// `user-dirs.dirs`, whose value is absolute or starts with `$HOME`. The
/// home folder itself there means none, as browsers read it.
#[cfg(not(windows))]
fn xdg_downloads(
    var: impl Fn(&str) -> Option<OsString>,
    read: impl Fn(&Path) -> Option<String>,
) -> Option<PathBuf> {
    let absolute = |name: &str| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    if let Some(dir) = absolute("XDG_DOWNLOAD_DIR") {
        return Some(dir);
    }
    let home = absolute("HOME")?;
    let config = absolute("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
    let named = read(&config.join("user-dirs.dirs")).and_then(|text| {
        text.lines().find_map(|line| {
            let value = line
                .trim()
                .strip_prefix("XDG_DOWNLOAD_DIR=")?
                .trim()
                .strip_prefix('"')?
                .strip_suffix('"')?;
            let path = match value.strip_prefix("$HOME") {
                Some("") => home.clone(),
                Some(rest) => home.join(rest.strip_prefix('/')?),
                None => PathBuf::from(value),
            };
            Some(path).filter(|p| p.is_absolute() && *p != home)
        })
    });
    Some(named.unwrap_or_else(|| home.join("Downloads")))
}

#[cfg(windows)]
fn known_downloads() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    };
    let mut path: *mut u16 = std::ptr::null_mut();
    // SAFETY: a known folder's id, no token, and a place for the answer.
    let result = unsafe {
        SHGetKnownFolderPath(
            &FOLDERID_Downloads,
            KF_FLAG_DEFAULT as u32,
            std::ptr::null_mut(),
            &mut path,
        )
    };
    let mut found = None;
    if result == 0 && !path.is_null() {
        let mut len = 0;
        // SAFETY: on success the answer is a NUL-terminated wide string.
        while unsafe { *path.add(len) } != 0 {
            len += 1;
        }
        // SAFETY: the `len` units before the NUL were just read.
        let wide = unsafe { std::slice::from_raw_parts(path, len) };
        found = Some(PathBuf::from(std::ffi::OsString::from_wide(wide)));
    }
    // SAFETY: the string SHGetKnownFolderPath allocated, freed once, as it
    // asks whether or not it succeeded; null is allowed.
    unsafe { CoTaskMemFree(path.cast_const().cast()) };
    found.filter(|p| p.is_absolute())
}

/// The languages the person prefers, best first, each as a language tag.
#[cfg(target_os = "macos")]
pub fn languages() -> Vec<String> {
    objc2_foundation::NSLocale::preferredLanguages()
        .iter()
        .map(|tag| tag.to_string())
        .collect()
}

/// "Reduce motion" in the accessibility settings of macOS.
#[cfg(target_os = "macos")]
pub fn reduced_motion() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// Says what that setting is after each change, for as long as the app runs.
#[cfg(target_os = "macos")]
pub fn watch_motion(told: impl Fn(bool) + 'static) {
    use objc2_app_kit::{NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification};
    let changed = block2::RcBlock::new(
        move |_: std::ptr::NonNull<objc2_foundation::NSNotification>| told(reduced_motion()),
    );
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: a constant of the framework. The system says this on the main
    // thread, where the app calls from, and the centre keeps the block.
    unsafe {
        let name = NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification;
        center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &changed);
    }
}

/// How far a notch of the wheel goes as the person set it: so many lines, or
/// none for one screen at a time, and so many characters to the side. Asked
/// with every notch, as Chrome does, so a change holds from the next one on.
#[cfg(windows)]
pub fn wheel_notch() -> (Option<u32>, u32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETWHEELSCROLLCHARS, SPI_GETWHEELSCROLLLINES, SystemParametersInfoW,
    };
    /// `WHEEL_PAGESCROLL` in winuser.h.
    const SCREEN: u32 = u32::MAX;
    let ask = |what| {
        let mut told = 3u32;
        // SAFETY: each of the two writes one UINT to the place it is given.
        unsafe { SystemParametersInfoW(what, 0, (&raw mut told).cast(), 0) };
        told
    };
    let lines = ask(SPI_GETWHEELSCROLLLINES);
    (
        (lines != SCREEN).then_some(lines),
        ask(SPI_GETWHEELSCROLLCHARS),
    )
}

/// How far a notch of the wheel goes, which only Windows lets a person set
/// for every app: here it is always the usual three.
#[cfg(not(windows))]
pub fn wheel_notch() -> (Option<u32>, u32) {
    (Some(3), 3)
}

/// Whether a finger is the computer's main pointer, which browsers tell
/// pages as `pointer: coarse`. As Chromium decides it: a mouse or a touchpad
/// goes before a touch screen, except on a tablet without its keyboard.
#[cfg(windows)]
pub fn coarse_pointer() -> bool {
    use windows_sys::Win32::{
        Devices::Display::{AR_LAPTOP, AR_NOSENSOR, AR_NOT_SUPPORTED, GetAutoRotationState},
        System::Power::{
            POWER_PLATFORM_ROLE_V2, PlatformRoleMobile, PlatformRoleSlate,
            PowerDeterminePlatformRoleEx,
        },
        UI::WindowsAndMessaging::{
            GetSystemMetrics, NID_EXTERNAL_TOUCH, NID_INTEGRATED_TOUCH, NID_READY,
            SM_CONVERTIBLESLATEMODE, SM_DIGITIZER, SM_MAXIMUMTOUCHES, SM_MOUSEPRESENT,
            SM_SYSTEMDOCKED,
        },
    };
    // SAFETY: takes an index and returns a value.
    let metric = |index| unsafe { GetSystemMetrics(index) };
    let turns = || {
        let mut state = 0;
        // SAFETY: a place for the answer.
        let told = unsafe { GetAutoRotationState(&mut state) } != 0;
        !told || state & (AR_NOT_SUPPORTED | AR_LAPTOP | AR_NOSENSOR) == 0
    };
    let slate = || {
        // SAFETY: takes a version constant and returns a value.
        let role = unsafe { PowerDeterminePlatformRoleEx(POWER_PLATFORM_ROLE_V2) };
        role == PlatformRoleMobile || role == PlatformRoleSlate
    };
    let tablet = metric(SM_MAXIMUMTOUCHES) != 0
        && metric(SM_SYSTEMDOCKED) == 0
        && turns()
        && slate()
        && metric(SM_CONVERTIBLESLATEMODE) == 0;
    let screen = metric(SM_DIGITIZER) as u32;
    let touch =
        screen & NID_READY != 0 && screen & (NID_INTEGRATED_TOUCH | NID_EXTERNAL_TOUCH) != 0;
    tablet || touch && metric(SM_MOUSEPRESENT) == 0
}

/// Whether a finger is the computer's main pointer, which browsers tell
/// pages as `pointer: coarse`. As Chromium decides it: a mouse or a touchpad
/// goes before a touch screen.
#[cfg(not(windows))]
pub fn coarse_pointer() -> bool {
    pointers() == (false, true)
}

/// Whether the computer has a mouse or a touchpad, and whether it has a touch
/// screen.
#[cfg(not(windows))]
pub fn pointers() -> (bool, bool) {
    // The kernel's own list, the same under X11 and Wayland.
    std::fs::read_to_string("/proc/bus/input/devices").map_or((false, false), |list| listed(&list))
}

/// Reads the kernel's list of input devices, a paragraph each: its bits are
/// hexadecimal words, the highest first.
#[cfg(not(windows))]
fn listed(list: &str) -> (bool, bool) {
    // From linux/input-event-codes.h.
    const INPUT_PROP_DIRECT: usize = 1;
    const BTN_LEFT: usize = 0x110;
    const ABS_MT_POSITION_X: usize = 0x35;
    let (mut mouse, mut touch) = (false, false);
    for device in list.split("\n\n") {
        let has = |kind: &str, bit: usize| {
            device
                .lines()
                .find_map(|l| l.strip_prefix("B: ")?.strip_prefix(kind)?.strip_prefix('='))
                .and_then(|words| words.split_whitespace().nth_back(bit / 64))
                .and_then(|word| u64::from_str_radix(word, 16).ok())
                .is_some_and(|word| word >> (bit % 64) & 1 == 1)
        };
        // A touch screen or a pen on one points where it is touched.
        let direct = has("PROP", INPUT_PROP_DIRECT);
        mouse |= !direct && has("KEY", BTN_LEFT);
        touch |= direct && has("ABS", ABS_MT_POSITION_X);
    }
    (mouse, touch)
}

/// Lets a windowless build print to the terminal it was started from, as
/// `--version` does. Output a script redirected stays where it was sent;
/// started any other way, the text goes nowhere.
#[cfg(windows)]
pub fn attach_console() {
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE},
    };
    // SAFETY: reads this process's standard output handle.
    let out = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    if out.is_null() || out == INVALID_HANDLE_VALUE {
        // SAFETY: takes a process id constant; failing leaves output as it was.
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
}

/// What Windows' registry says of its version under `name`, such as
/// `CurrentBuild`.
#[cfg(windows)]
pub(crate) fn windows_version(name: &str) -> Option<String> {
    use windows_sys::Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
    };
    let key = wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let name = wide(name);
    let mut text = [0u16; 128];
    let mut bytes = std::mem::size_of_val(&text) as u32;
    // SAFETY: names are NUL terminated; the capacity is in bytes.
    let read = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    let text = text.get(..bytes as usize / 2)?;
    let end = text.iter().position(|unit| *unit == 0)?;
    (read == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&text[..end]))
}

/// The language of Windows' own interface, as a LANGID.
#[cfg(windows)]
pub fn ui_language() -> u16 {
    // SAFETY: takes nothing and returns a value.
    unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() }
}

/// The claim of the one running copy: a named mutex, there as long as a
/// process holds it. None when there was none to be had, and the app runs
/// unguarded rather than not at all.
#[cfg(windows)]
pub struct Instance {
    _mutex: Option<std::os::windows::io::OwnedHandle>,
}

#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Opens this session's mutex of that name, and tells whether there was one
/// already.
#[cfg(windows)]
fn mutex(name: &str) -> (Option<std::os::windows::io::OwnedHandle>, bool) {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
        System::Threading::CreateMutexW,
    };
    let name = wide(&format!("Local\\{name}"));
    // SAFETY: a NUL-terminated name and no security attributes.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    // SAFETY: reads this thread's last error, which CreateMutexW just set.
    let taken = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    // SAFETY: a handle CreateMutexW returned and nothing else holds.
    let held = (!handle.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(handle) });
    (held, taken)
}

/// The name of the mutex a quitting copy holds beside its claim.
#[cfg(windows)]
fn leaving(name: &str) -> String {
    format!("{name}.leaving")
}

/// How long a start waits for a copy that quits, which has a few seconds of
/// its own to close an activity and the session, or that has no window yet.
#[cfg(windows)]
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);

/// Claims the one running copy of the app for this person's session, for as
/// long as the claim is held. A later start finds the running copy's main
/// window by its class, brings it to the front and gets None. While the
/// running copy quits, a start waits for its end and claims then.
#[cfg(windows)]
pub fn claim_instance(name: &str, class: &str) -> Option<Instance> {
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
    };
    let class = wide(class);
    let end = Instant::now() + PATIENCE;
    loop {
        let (held, taken) = mutex(name);
        if held.is_none() || !taken {
            return Some(Instance { _mutex: held });
        }
        // Held open here, it would outlive the copy that made it.
        drop(held);
        let quitting = mutex(&leaving(name)).1;
        if !quitting {
            // SAFETY: a NUL-terminated class name and no title.
            let window = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
            if !window.is_null() {
                // SAFETY: a window handle FindWindowW returned; a closed one
                // makes these calls fail and nothing more.
                unsafe {
                    if IsIconic(window) != 0 {
                        ShowWindow(window, SW_RESTORE);
                    }
                    SetForegroundWindow(window);
                }
                return None;
            }
        }
        if Instant::now() >= end {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Tells later starts that the copy holding the claim is quitting, until
/// this process ends.
#[cfg(windows)]
pub fn leave_instance(name: &str) {
    std::mem::forget(mutex(&leaving(name)))
}

#[cfg(all(test, windows))]
mod instance_tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow};

    // A window nobody sees, of a class every Windows has.
    const CLASS: &str = "STATIC";

    #[test]
    fn a_start_hands_over_to_a_running_copy_and_waits_for_a_quitting_one() {
        let class = wide(CLASS);
        // SAFETY: a NUL-terminated class name; the rest may be null.
        let window = unsafe {
            let none = std::ptr::null_mut;
            CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                0,
                0,
                0,
                1,
                1,
                none(),
                none(),
                none(),
                std::ptr::null(),
            )
        };
        assert!(!window.is_null());
        let name = format!("online.stellarr.test-{}", std::process::id());
        let first = claim_instance(&name, CLASS).expect("the first start claims");
        // It runs and has its window: a start hands over and waits for
        // nothing, or it would come back only once its patience is over.
        let at = Instant::now();
        assert!(claim_instance(&name, CLASS).is_none());
        assert!(at.elapsed() < PATIENCE);
        // It quits, and its window is there to the end.
        leave_instance(&name);
        let ended = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(first);
        });
        let next = claim_instance(&name, CLASS);
        assert!(next.is_some(), "nobody took the start over, and it gave up");
        ended.join().unwrap();
        // SAFETY: the window this thread made above.
        unsafe { DestroyWindow(window) };
    }
}

// Unix paths: Windows takes its folder from the system instead.
#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    fn env(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
        move |name| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[test]
    fn a_mouse_a_touchpad_and_a_touch_screen_are_told_apart() {
        let keys = "N: Name=\"AT keyboard\"\nB: PROP=0\nB: EV=120013\nB: KEY=402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe\n";
        let screen = "N: Name=\"ELAN Touchscreen\"\nB: PROP=2\nB: EV=1b\nB: KEY=400 0 0 0 0 0\nB: ABS=3273800000000003\n";
        let pad = "N: Name=\"SynPS/2 TouchPad\"\nB: PROP=5\nB: EV=b\nB: KEY=e520 10000 0 0 0 0\nB: ABS=2e0800000000003\n";
        let mouse =
            "N: Name=\"USB Mouse\"\nB: PROP=0\nB: EV=17\nB: KEY=1f0000 0 0 0 0\nB: REL=903\n";
        let list = |devices: &[&str]| listed(&devices.join("\n"));
        assert_eq!(list(&[keys, screen]), (false, true));
        assert_eq!(list(&[keys, screen, pad]), (true, true));
        assert_eq!(list(&[mouse, screen]), (true, true));
        assert_eq!(list(&[keys, mouse]), (true, false));
        assert_eq!(list(&[keys]), (false, false));
        assert_eq!(list(&[]), (false, false));
    }

    #[test]
    fn downloads_follow_the_xdg_directory_and_fall_back_to_the_home_folder() {
        let nothing = |_: &Path| None;
        let home: &'static [(&str, &str)] = &[("HOME", "/home/ola")];
        // Set: the variable wins over the file.
        let dirs = |path: &Path| {
            (path == Path::new("/home/ola/.config/user-dirs.dirs"))
                .then(|| "# written by xdg-user-dirs-update\nXDG_DESKTOP_DIR=\"$HOME/Pulpit\"\nXDG_DOWNLOAD_DIR=\"$HOME/Pobrane\"\n".to_owned())
        };
        assert_eq!(
            xdg_downloads(
                env(&[("HOME", "/home/ola"), ("XDG_DOWNLOAD_DIR", "/data/pobrane")]),
                dirs
            ),
            Some(PathBuf::from("/data/pobrane"))
        );
        // Unset: the user-dirs file, as a Polish desktop writes it.
        assert_eq!(
            xdg_downloads(env(home), dirs),
            Some(PathBuf::from("/home/ola/Pobrane"))
        );
        // Neither: Downloads in the home folder.
        assert_eq!(
            xdg_downloads(env(home), nothing),
            Some(PathBuf::from("/home/ola/Downloads"))
        );
        // The file under XDG_CONFIG_HOME, with an absolute value.
        let moved = |path: &Path| {
            (path == Path::new("/cfg/user-dirs.dirs"))
                .then(|| "XDG_DOWNLOAD_DIR=\"/srv/ola/in\"".to_owned())
        };
        assert_eq!(
            xdg_downloads(
                env(&[("HOME", "/home/ola"), ("XDG_CONFIG_HOME", "/cfg")]),
                moved
            ),
            Some(PathBuf::from("/srv/ola/in"))
        );
        // Relative values count as unset.
        assert_eq!(
            xdg_downloads(
                env(&[("HOME", "/home/ola"), ("XDG_DOWNLOAD_DIR", "pobrane")]),
                nothing
            ),
            Some(PathBuf::from("/home/ola/Downloads"))
        );
        // The home folder itself, a relative value or no line at all name
        // none, so Downloads in the home folder stays.
        for text in [
            "XDG_DOWNLOAD_DIR=\"$HOME\"",
            "XDG_DOWNLOAD_DIR=\"$HOME/\"",
            "XDG_DOWNLOAD_DIR=\"/home/ola\"",
            "XDG_DOWNLOAD_DIR=\"$HOMEPOBRANE\"",
            "XDG_DOWNLOAD_DIR=\"pobrane\"",
            "XDG_MUSIC_DIR=\"$HOME/Muzyka\"",
        ] {
            let said = |_: &Path| Some(text.to_owned());
            assert_eq!(
                xdg_downloads(env(home), said),
                Some(PathBuf::from("/home/ola/Downloads")),
                "{text}"
            );
        }
        // Spaces around the value, as a hand edit leaves them.
        let spaced = |_: &Path| Some("  XDG_DOWNLOAD_DIR= \"$HOME/Pobrane\"  ".to_owned());
        assert_eq!(
            xdg_downloads(env(home), spaced),
            Some(PathBuf::from("/home/ola/Pobrane"))
        );
        assert_eq!(xdg_downloads(env(&[]), nothing), None);
    }
}
