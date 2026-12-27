//! Per-device setting. Only touch an entry pointing at this exact installation.
use super::ResultWire;
const ERROR: &str = "Nie można odczytać lub zmienić autostartu. Sprawdź ustawienia systemu.";

pub(super) async fn change(value: Option<bool>) -> ResultWire<bool> {
    tokio::task::spawn_blocking(move || device(value))
        .await
        .map_err(|_| ERROR)?
}

/// Both the system tray and the Advanced pane use the same OS login item.
/// Serialize their read/modify operations, including when signed out.
pub fn device(value: Option<bool>) -> ResultWire<bool> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().map_err(|_| ERROR)?;
    let on = platform::change(value).map_err(|_| ERROR)?;
    LAST.store(1 + u8::from(on), std::sync::atomic::Ordering::Release);
    Ok(on)
}

static LAST: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The latest successful read, without touching disk on the window thread.
pub fn known() -> Option<bool> {
    match LAST.load(std::sync::atomic::Ordering::Acquire) {
        0 => None,
        n => Some(n == 2),
    }
}

/// The app itself as a login item, which the system's settings list by name.
#[cfg(target_os = "macos")]
mod platform {
    use objc2_foundation::NSBundle;
    use objc2_service_management::{SMAppService, SMAppServiceStatus};

    /// Whether the app will be where it is now at the next login: the disk
    /// image goes, and so does the copy that the system runs an app from
    /// until the person has moved it.
    fn stays(path: &str) -> bool {
        !path.starts_with("/Volumes/") && !path.contains("/AppTranslocation/")
    }

    pub fn change(value: Option<bool>) -> Result<bool, ()> {
        // SAFETY: takes nothing.
        let app = unsafe { SMAppService::mainAppService() };
        // SAFETY: reads the state.
        let on = || unsafe { app.status() } == SMAppServiceStatus::Enabled;
        match (on(), value) {
            (true, Some(false)) => {
                // SAFETY: takes nothing and says what went wrong.
                unsafe { app.unregisterAndReturnError() }.map_err(|_| ())?
            }
            (false, Some(true)) => {
                if !stays(&NSBundle::mainBundle().bundlePath().to_string()) {
                    return Err(());
                }
                // SAFETY: as above.
                unsafe { app.registerAndReturnError() }.map_err(|_| ())?
            }
            (on, _) => return Ok(on),
        }
        // One the person switched off in the system's settings stays off.
        let now = on();
        (Some(now) == value).then_some(now).ok_or(())
    }

    #[test]
    fn an_app_that_is_not_installed_yet_is_no_login_item() {
        assert!(stays("/Applications/Stellarr.app"));
        assert!(!stays("/Volumes/Stellarr/Stellarr.app"));
        let aside = "/private/var/folders/x/y/T/AppTranslocation/1-2/d/Stellarr.app";
        assert!(!stays(aside));
        // The tests run outside a bundle.
        assert_eq!(change(None), Ok(false));
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod platform {
    pub fn change(_: Option<bool>) -> Result<bool, ()> {
        Err(())
    }
}

#[cfg(any(test, target_os = "linux"))]
mod xdg {
    use std::{
        fs,
        io::{ErrorKind, Write},
        path::Path,
    };

    fn entry(path: &Path) -> Result<String, ()> {
        let path = path
            .to_str()
            .filter(|s| s.starts_with('/') && !s.chars().any(char::is_control))
            .ok_or(())?;
        // Desktop Entry string escaping is undone before Exec argument quoting.
        let mut arg = String::new();
        for c in path.chars() {
            match c {
                '%' => arg.push_str("%%"),
                '\\' => arg.push_str(r"\\\\"),
                '"' | '$' | '`' => {
                    arg.push_str(r"\\");
                    arg.push(c)
                }
                _ => arg.push(c),
            }
        }
        Ok(format!(
            "[Desktop Entry]\nType=Application\nName=Stellarr Desktop\nExec=\"{arg}\"\nTerminal=false\n"
        ))
    }

    pub(super) fn set(dir: &Path, exe: &Path, value: Option<bool>) -> Result<bool, ()> {
        let body = entry(exe)?;
        let file = dir.join("stellarr-desktop.desktop");
        let read = || match fs::symlink_metadata(&file) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            Ok(m)
                if m.is_file()
                    && m.len() == body.len() as u64
                    && fs::read(&file).ok().as_deref() == Some(body.as_bytes()) =>
            {
                Ok(true)
            }
            _ => Err(()),
        };
        match (read()?, value) {
            (true, Some(false)) => fs::remove_file(&file).map_err(|_| ())?,
            (false, Some(true)) => {
                fs::create_dir_all(dir).map_err(|_| ())?;
                let mut out = fs::File::create_new(&file).map_err(|_| ())?;
                if out.write_all(body.as_bytes()).is_err() {
                    let _ = fs::remove_file(&file);
                    return Err(());
                }
            }
            (on, _) => return Ok(on),
        }
        read()
    }

    #[cfg(target_os = "linux")]
    pub fn change(value: Option<bool>) -> Result<bool, ()> {
        use std::{env, path::PathBuf};
        let absolute = |key| {
            env::var_os(key)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        };
        let dir = absolute("XDG_CONFIG_HOME")
            .or_else(|| absolute("HOME").map(|p| p.join(".config")))
            .ok_or(())?;
        let exe = if env::var_os("APPDIR").is_some() || env::var_os("APPIMAGE").is_some() {
            absolute("APPIMAGE").filter(|p| p.is_file()).ok_or(())?
        } else {
            env::current_exe().map_err(|_| ())?
        };
        set(&dir.join("autostart"), &exe, value)
    }

    #[test]
    fn private_fixture_preserves_other_entries() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let exe = Path::new("/test/50% $name \".AppImage");
        assert!(
            entry(exe)
                .unwrap()
                .contains(r#"Exec="/test/50%% \\$name \\".AppImage""#)
        );
        assert!(entry(Path::new("/test\nExec=oops")).is_err());
        assert_eq!(set(&dir, exe, None), Ok(false));
        assert_eq!(set(&dir, exe, Some(true)), Ok(true));
        assert!(set(&dir, Path::new("/other"), Some(false)).is_err());
        assert_eq!(set(&dir, exe, None), Ok(true));
        assert_eq!(set(&dir, exe, Some(false)), Ok(false));
        fs::remove_dir(dir).unwrap();
    }
}
#[cfg(target_os = "linux")]
use xdg as platform;

#[cfg(windows)]
mod platform {
    use windows_sys::{
        Win32::{
            Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
            System::Registry::*,
        },
        core::w,
    };
    pub fn change(value: Option<bool>) -> Result<bool, ()> {
        let exe = std::env::current_exe().map_err(|_| ())?;
        let path = exe.to_str().ok_or(())?;
        if path.contains('"') {
            return Err(());
        }
        let data: Vec<_> = format!("\"{path}\"\0").encode_utf16().collect();
        if data.len() > 261 {
            return Err(());
        }
        let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let name = w!("StellarrDesktop");
        let read = || {
            let mut buf = [0u16; 261];
            let mut bytes = std::mem::size_of_val(&buf) as u32;
            // SAFETY: NUL terminated names, writable buffer with byte capacity.
            match unsafe {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    key,
                    name,
                    RRF_RT_REG_SZ,
                    std::ptr::null_mut(),
                    buf.as_mut_ptr().cast(),
                    &mut bytes,
                )
            } {
                ERROR_FILE_NOT_FOUND => Ok(false),
                ERROR_SUCCESS if buf.get(..bytes as usize / 2) == Some(data.as_slice()) => Ok(true),
                _ => Err(()),
            }
        };
        // SAFETY: all strings include their terminators and outlive these calls.
        let code = unsafe {
            match (read()?, value) {
                (true, Some(false)) => RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name),
                (false, Some(true)) => RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key,
                    name,
                    REG_SZ,
                    data.as_ptr().cast(),
                    (data.len() * 2) as u32,
                ),
                (on, _) => return Ok(on),
            }
        };
        if code != ERROR_SUCCESS {
            return Err(());
        }
        read()
    }
}
