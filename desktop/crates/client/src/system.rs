//! What the operating system knows about the person's computer that the
//! app follows: where settings and downloads live, the language of its
//! interface, and whether the app already runs.
use std::path::PathBuf;
#[cfg(not(windows))]
use std::{ffi::OsString, path::Path};

/// This app's folder among the person's settings: the roaming app data on
/// Windows, the XDG config directory elsewhere.
pub fn config_dir() -> Option<PathBuf> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let base = if cfg!(windows) {
        absolute("APPDATA")
    } else {
        absolute("XDG_CONFIG_HOME").or_else(|| absolute("HOME").map(|h| h.join(".config")))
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

/// The language of Windows' own interface, as a LANGID.
#[cfg(windows)]
pub fn ui_language() -> u16 {
    // SAFETY: takes nothing and returns a value.
    unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() }
}

/// Claims the one running copy of the app for this person's session:
/// true for the first start. A later start finds the running copy's main
/// window by its class, brings it to the front and gets false. The claim is
/// a named mutex never closed, so it lasts until the process ends.
#[cfg(windows)]
pub fn claim_instance(name: &str, class: &str) -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError},
        System::Threading::CreateMutexW,
        UI::WindowsAndMessaging::{
            FindWindowW, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
        },
    };
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let mutex = wide(&format!("Local\\{name}"));
    // SAFETY: a NUL-terminated name and no security attributes.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, mutex.as_ptr()) };
    // SAFETY: reads this thread's last error, which CreateMutexW just set.
    let taken = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    // Without a mutex to be had, run unguarded rather than not at all.
    if handle.is_null() || !taken {
        return true;
    }
    // SAFETY: a handle CreateMutexW returned and nothing else holds.
    unsafe { CloseHandle(handle) };
    let class = wide(class);
    // The running copy may still be opening its window.
    for _ in 0..20 {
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
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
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
