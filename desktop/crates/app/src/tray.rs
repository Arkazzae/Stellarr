//! The native status item stays alive with the session, including at login.
use super::{Arc, EventLoopProxy, Wake, journal};
use stellarr_client::{chat_ops::admin::startup, language::Locale, tr};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem},
};

pub(super) fn hide(installed: bool, wayland: bool) -> bool {
    cfg!(target_os = "macos") || installed && !wayland
}

pub(super) struct Tray {
    _icon: TrayIcon,
    restore: MenuItem,
    auto: CheckMenuItem,
    quit: MenuItem,
    locale: Locale,
    checked: Option<bool>,
    waiting: bool,
}

fn labels() -> [&'static str; 3] {
    [
        tr!("Przywróć", "Restore", "Wiederherstellen"),
        tr!(
            "Uruchamiaj przy starcie systemu",
            "Open at login",
            "Bei Anmeldung öffnen"
        ),
        tr!("Zakończ", "Quit", "Beenden"),
    ]
}

fn action(id: &str) -> Option<Wake> {
    match id {
        "restore" => Some(Wake::Raise),
        "startup" => Some(Wake::TrayStartup),
        "quit" => Some(Wake::Quit),
        _ => None,
    }
}

impl Tray {
    pub fn install(wake: EventLoopProxy<Wake>) -> Option<Self> {
        let (w, h, bytes) = stellarr_client::mascot::window_icon()?;
        let icon = Icon::from_rgba(bytes, w, h).ok()?;
        let [show, login, exit] = labels();
        let restore = MenuItem::with_id("restore", show, true, None);
        let auto = CheckMenuItem::with_id("startup", login, false, false, None);
        let quit = MenuItem::with_id("quit", exit, true, None);
        let menu = Menu::with_items(&[&restore, &auto, &quit]).ok()?;
        let icon = TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip("Stellarr")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_menu_on_right_click(true)
            .build()
            .inspect_err(|e| journal::write(&format!("System tray unavailable: {e}")))
            .ok()?;
        let click = wake.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                let _ = click.send_event(Wake::Raise);
            }
        }));
        let menu = wake.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event| {
            if let Some(command) = action(&event.id.0) {
                let _ = menu.send_event(command);
            }
        })));
        let mut tray = Self {
            _icon: icon,
            restore,
            auto,
            quit,
            locale: stellarr_client::language::current(),
            checked: None,
            waiting: false,
        };
        tray.request(wake, None);
        Some(tray)
    }

    fn request(&mut self, wake: EventLoopProxy<Wake>, value: Option<bool>) {
        self.auto.set_enabled(false);
        self.waiting = true;
        if std::thread::Builder::new()
            .name("login-item".into())
            .spawn(move || {
                if let Err(e) = startup::device(value) {
                    journal::write(e);
                    if value.is_some() {
                        let _ = startup::device(None);
                        rfd::MessageDialog::new()
                            .set_title("Stellarr")
                            .set_description(e)
                            .set_level(rfd::MessageLevel::Warning)
                            .show();
                    }
                }
                let _ = wake.send_event(Wake::StartupRead);
            })
            .is_err()
        {
            self.complete()
        }
    }

    pub fn toggle(&mut self, wake: EventLoopProxy<Wake>) {
        if !self.waiting {
            self.request(wake, self.checked.map(|on| !on));
        }
    }
    pub fn complete(&mut self) {
        self.waiting = false;
        self.checked = startup::known();
        self.auto.set_checked(self.checked.unwrap_or_default());
        self.auto.set_enabled(self.checked.is_some());
    }
    pub fn sync(&mut self) {
        if !self.waiting && startup::known() != self.checked {
            self.complete();
        }
        let locale = stellarr_client::language::current();
        if locale != self.locale {
            self.locale = locale;
            let [restore, login, quit] = labels();
            self.restore.set_text(restore);
            self.auto.set_text(login);
            self.quit.set_text(quit);
        }
    }
}

#[test]
fn closing_always_leaves_a_way_back_and_only_quit_exits() {
    assert!(hide(true, false));
    assert_eq!(hide(false, false), cfg!(target_os = "macos"));
    assert_eq!(hide(true, true), cfg!(target_os = "macos"));
    assert!(matches!(action("restore"), Some(Wake::Raise)));
    assert!(matches!(action("startup"), Some(Wake::TrayStartup)));
    assert!(matches!(action("quit"), Some(Wake::Quit)));
    assert!(action("close").is_none());
}
