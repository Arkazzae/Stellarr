use super::*;

pub(super) fn wayland() -> bool {
    env::var_os("WAYLAND_DISPLAY").is_some()
        || env::var("XDG_SESSION_TYPE").is_ok_and(|s| s.eq_ignore_ascii_case("wayland"))
}

#[derive(Clone, PartialEq, Eq)]
pub(in crate::voice) enum Screen {
    Desktop,
    Portal,
    #[cfg(any(windows, test))]
    Window {
        hwnd: usize,
        pid: u32,
        title: String,
    },
}

// Don't log application titles in debug representations of call state.
impl std::fmt::Debug for Screen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.kind())
    }
}
impl Default for Screen {
    fn default() -> Self {
        if cfg!(target_os = "linux") && (wayland() || env::var_os("DISPLAY").is_none()) {
            Self::Portal
        } else {
            Self::Desktop
        }
    }
}

impl Screen {
    pub(super) fn desktop(&self) -> bool {
        self == &Self::Desktop
    }
    pub(super) fn portal(&self) -> bool {
        self == &Self::Portal
    }
    pub(super) fn valid(&self) -> bool {
        #[cfg(windows)]
        if let Self::Window { hwnd, .. } = self {
            return windows::describe(*hwnd as _).as_ref() == Some(self);
        }
        true
    }
    pub(super) fn gdi_input(&self) -> ResultWire<String> {
        match self {
            Self::Desktop => Ok("desktop".into()),
            #[cfg(any(windows, test))]
            Self::Window { hwnd, .. } if *hwnd != 0 && self.valid() => Ok(format!("hwnd={hwnd}")),
            _ => Err(ERROR),
        }
    }
    fn kind(&self) -> &'static str {
        match self {
            Self::Desktop => "Cały pulpit",
            Self::Portal => "Wybór systemowy",
            #[cfg(any(windows, test))]
            Self::Window { .. } => "Okno",
        }
    }
}

impl Controller {
    pub fn prepare_share(&mut self) {
        if !self.connected || self.source().is_some() {
            return;
        }
        self.share_audio = false;
        self.screens.clear();
        if self.tx.is_closed() {
            self.screens.extend([Screen::Desktop, Screen::Portal]);
        } else {
            self.screens.push(Screen::default());
            if cfg!(target_os = "linux") && self.screens[0].desktop() {
                self.screens.push(Screen::Portal);
            }
            #[cfg(windows)]
            windows::enumerate(&mut self.screens);
        }
        self.routes.screen = self.screens[0].clone();
    }
    pub fn cancel_share(&mut self) {
        self.share_audio = false;
        self.screens.clear();
        if self.source() != Some(Source::Screen) {
            self.routes.screen = Screen::default();
        }
    }
    pub fn share_choices(&self) -> usize {
        self.screens.len()
    }
    pub fn cycle_share(&mut self) {
        if self.source().is_some() {
            return;
        }
        if let Some(i) = self.screens.iter().position(|v| v == &self.routes.screen) {
            self.share_audio = false;
            self.routes.screen = self.screens[(i + 1) % self.screens.len()].clone();
        }
    }
    pub fn can_share_audio(&self) -> bool {
        self.source().is_none()
            && !self.screens.is_empty()
            && (self.routes.screen.desktop() || self.routes.screen.portal())
            && (self.tx.is_closed()
                || cfg!(windows)
                || (cfg!(target_os = "linux")
                    && env::current_exe()
                        .is_ok_and(|p| p.with_file_name("stellarr-monitor").is_file())))
    }
    pub fn toggle_share_audio(&mut self) {
        if self.can_share_audio() {
            self.share_audio = !self.share_audio;
        }
    }
    pub fn sharing_audio(&self) -> bool {
        self.share_audio
            || self
                .capture
                .as_ref()
                .is_some_and(|(_, permit)| permit.system && !permit.revoked())
    }
    pub fn share_kind(&self) -> &'static str {
        self.routes.screen.kind()
    }
    pub fn share_warning(&self) -> &'static str {
        match self.routes.screen {
            Screen::Desktop => "Udostępnić cały pulpit?",
            Screen::Portal if self.share_audio => "Wybierz ekran",
            Screen::Portal => "Wybierz ekran lub okno",
            #[cfg(any(windows, test))]
            Screen::Window { .. } => "Udostępnić okno?",
        }
    }
    pub fn share_label(&self) -> String {
        match &self.routes.screen {
            Screen::Desktop => "Wszystkie ekrany".into(),
            Screen::Portal => "Wybór w oknie systemu".into(),
            #[cfg(any(windows, test))]
            Screen::Window { hwnd, title, .. } => format!("#{hwnd:x} · {title}"),
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::{
            EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
        },
    };

    pub(super) fn describe(hwnd: HWND) -> Option<Screen> {
        let mut pid = 0;
        let mut buf = [0u16; 512];
        // SAFETY: user32 validates the opaque HWND. Both output buffers
        // live through the synchronous calls and the length is in WCHARs.
        let len = unsafe {
            if GetWindowThreadProcessId(hwnd, &mut pid) == 0
                || pid == 0
                || pid == std::process::id()
                || IsWindowVisible(hwnd) == 0
            {
                return None;
            }
            GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32)
        };
        if len <= 0 || len as usize >= buf.len() - 1 {
            return None;
        }
        let title = String::from_utf16(&buf[..len as usize]).ok()?;
        if title.trim().is_empty()
            || title.chars().any(|c| {
                c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
        {
            return None;
        }
        Some(Screen::Window {
            hwnd: hwnd as usize,
            pid,
            title,
        })
    }
    pub(super) fn enumerate(out: &mut Vec<Screen>) {
        unsafe extern "system" fn add(hwnd: HWND, data: LPARAM) -> i32 {
            // SAFETY: EnumWindows runs callbacks synchronously on the caller's
            // thread. No other access to out is made during enumeration.
            let list = unsafe { &mut *(data as *mut Vec<Screen>) };
            if let Some(item) = describe(hwnd) {
                list.push(item);
            }
            (list.len() < 129) as i32
        }
        // SAFETY: out outlives this call and its pointer fits in LPARAM.
        unsafe { EnumWindows(Some(add), std::ptr::from_mut(out) as LPARAM) };
    }
}

#[test]
fn no_fallback_or_window_title_in_command() {
    assert!(Screen::Portal.gdi_input().is_err());
    let window = Screen::Window {
        hwnd: 0,
        pid: 1,
        title: "private".into(),
    };
    assert!(window.gdi_input().is_err());
    assert_eq!(format!("{window:?}"), "Okno");
    assert_eq!(Screen::Desktop.gdi_input(), Ok("desktop".into()));
}
