//! What the operating system knows about the person's computer that the
//! app follows: where settings live, the language of its interface, and
//! whether the app already runs.
use std::path::PathBuf;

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
