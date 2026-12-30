use super::*;

#[cfg(target_os = "linux")]
pub(super) mod x11;

pub(super) fn wayland() -> bool {
    env::var_os("WAYLAND_DISPLAY").is_some()
        || env::var("XDG_SESSION_TYPE").is_ok_and(|s| s.eq_ignore_ascii_case("wayland"))
}

#[derive(Clone, PartialEq, Eq)]
pub(in crate::voice) enum Screen {
    Desktop,
    Portal,
    /// One of the Mac's displays, by the name the system gives it.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Display {
        id: u32,
        name: String,
    },
    /// The Mac keeps the screen from the app until the person allows it in
    /// its settings; the question before a share leads there.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Kept,
    /// On macOS `hwnd` is the window's number.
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
            Self::Window { hwnd, .. } if *hwnd != 0 && self.valid() => Ok(format!("hwnd={hwnd}")),
            _ => Err(ERROR),
        }
    }
    fn kind(&self) -> &'static str {
        match self {
            Self::Desktop => crate::tr!("Cały pulpit", "Entire desktop", "Gesamter Desktop"),
            Self::Portal => crate::tr!("Wybór systemowy", "System picker", "Systemauswahl"),
            Self::Display { .. } | Self::Kept => crate::tr!("Ekran", "Screen", "Bildschirm"),
            Self::Window { .. } => crate::tr!("Okno", "Window", "Fenster"),
        }
    }
}

impl Controller {
    pub fn prepare_share(&mut self) {
        if self.current.is_none() || self.sharing() {
            return;
        }
        self.screens.clear();
        if self.tx.is_closed() {
            self.screens.extend([Screen::Desktop, Screen::Portal]);
        } else {
            #[cfg(target_os = "macos")]
            if mac::screen::allowed() {
                mac::screen::list(&mut self.screens);
            } else {
                self.screens.push(Screen::Kept);
            }
            #[cfg(not(target_os = "macos"))]
            self.screens.push(Screen::default());
            #[cfg(target_os = "linux")]
            if self.screens[0].desktop() {
                x11::enumerate(&mut self.screens);
                self.screens.push(Screen::Portal);
            }
            #[cfg(windows)]
            windows::enumerate(&mut self.screens);
        }
        self.select_first_share();
    }
    fn select_first_share(&mut self) {
        // Even with permission, macOS can return no displays or windows.
        // Report the failure without reusing a previous source.
        if let Some(first) = self.screens.first() {
            self.routes.screen = first.clone();
        } else {
            self.cancel_share();
            self.problem = Some(problem::Problem::video(Source::Screen, ERROR));
        }
    }
    /// Whether the system itself asks what to share, so that the app has
    /// nothing to ask before it.
    pub fn share_asked_by_system(&self) -> bool {
        self.screens == [Screen::Portal]
    }
    pub fn cancel_share(&mut self) {
        self.screens.clear();
        if self.source() != Some(Source::Screen) {
            self.routes.screen = Screen::default();
        }
    }
    pub fn share_choices(&self) -> usize {
        self.screens.len()
    }
    /// The place of the one picked among those to share.
    pub fn share_picked(&self) -> Option<usize> {
        self.screens.iter().position(|v| v == &self.routes.screen)
    }
    pub fn pick_share(&mut self, i: usize) {
        if !self.sharing()
            && let Some(screen) = self.screens.get(i)
        {
            self.routes.screen = screen.clone();
        }
    }
    /// Whether the system lets the app share what plays.
    pub fn can_share_audio(&self) -> bool {
        self.tx.is_closed()
            || cfg!(any(windows, target_os = "macos"))
            || (cfg!(target_os = "linux")
                && env::current_exe().is_ok_and(|p| p.with_file_name("stellarr-monitor").is_file()))
    }
    /// Whether the next share takes the sound along, which is kept.
    pub fn shares_audio(&self) -> bool {
        self.share_audio && self.can_share_audio()
    }
    /// Whether the share under way has sound.
    pub fn sharing_audio(&self) -> bool {
        self.sharing
            .as_ref()
            .is_some_and(|permit| permit.system && !permit.revoked())
    }
    /// Whether the system keeps the screen from the app, so that all the
    /// question before a share can do is lead to its settings.
    pub fn share_kept(&self) -> bool {
        self.routes.screen == Screen::Kept
    }
    /// Opens the system's settings where the person lets the app record the
    /// screen.
    pub fn open_share_settings(&self) {
        #[cfg(target_os = "macos")]
        if !self.tx.is_closed() {
            mac::screen::open_settings();
        }
    }
    pub fn share_kind(&self) -> &'static str {
        self.routes.screen.kind()
    }
    /// What the question before a share is headed.
    pub fn share_title(&self) -> &'static str {
        if self.share_kept() {
            return crate::tr!(
                "Zezwól na nagrywanie ekranu",
                "Allow screen recording",
                "Bildschirmaufnahme erlauben"
            );
        }
        crate::tr!(
            "Co chcesz udostępnić?",
            "What do you want to share?",
            "Was möchtest du teilen?"
        )
    }
    /// What the screen or window at this place is called; nothing where the
    /// list has no such place.
    pub fn share_name(&self, i: usize) -> &str {
        let Some(screen) = self.screens.get(i) else {
            return "";
        };
        match screen {
            Screen::Desktop => crate::tr!("Wszystkie ekrany", "All screens", "Alle Bildschirme"),
            Screen::Portal => crate::tr!(
                "Wybór w oknie systemu",
                "Choose in system dialog",
                "Im Systemdialog auswählen"
            ),
            Screen::Display { name, .. } => name,
            Screen::Kept => crate::tr!(
                "Prywatność i ochrona w ustawieniach Maca",
                "Privacy & Security in the Mac's settings",
                "Datenschutz & Sicherheit in den Mac-Einstellungen"
            ),
            Screen::Window { title, .. } => title,
        }
    }
}

#[cfg(feature = "fixtures")]
impl Controller {
    /// The question before a share as on a Mac that keeps the screen from
    /// the app.
    pub fn fixture_share_kept(&mut self) {
        self.screens = vec![Screen::Kept];
        self.routes.screen = Screen::Kept;
    }
    /// The question before a share among these windows.
    pub fn fixture_share_windows(&mut self, titles: &[&str]) {
        let window = |(i, title): (usize, &&str)| Screen::Window {
            hwnd: i + 1,
            pid: 1,
            title: title.to_string(),
        };
        self.screens = vec![Screen::Desktop];
        self.screens.extend(titles.iter().enumerate().map(window));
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
#[test]
fn no_sources_to_share_leaves_the_call_running_without_a_share() {
    let mut v = fresh_controller(vec![], HashMap::new()).0;
    v.call("id", "Ada", "peer", false);
    v.routes.screen = Screen::Kept;
    v.select_first_share();
    assert_eq!(v.problem.as_ref().unwrap().kind, problem::Kind::Screen);
    assert_eq!(v.routes.screen, Screen::default());
    assert!(v.current.is_some() && !v.sharing());
    assert_eq!(v.share_choices(), 0);
}
#[test]
fn the_systems_own_question_is_the_only_one_where_it_has_one() {
    let mut v = fresh_controller(vec![], HashMap::new()).0;
    v.screens = vec![Screen::Portal];
    assert!(v.share_asked_by_system());
    v.screens = vec![Screen::Desktop, Screen::Portal];
    assert!(!v.share_asked_by_system());
    v.routes.screen = Screen::Desktop;
    v.pick_share(1);
    assert_eq!(
        (v.share_picked(), v.share_kind()),
        (Some(1), "Wybór systemowy")
    );
    v.pick_share(2);
    assert_eq!(v.share_picked(), Some(1));
}
