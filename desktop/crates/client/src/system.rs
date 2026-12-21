//! What the operating system knows about the person's computer that the
//! app follows: where settings live and the language of its interface.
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
