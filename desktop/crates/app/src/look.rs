//! The frames the system draws round the app's windows. They are light or
//! dark as the app is, which may be other than the system is. winit tells
//! how the system looks only as long as a frame follows it, so that is heard
//! of here.
use super::*;
use winit::window::Theme;

#[derive(Default)]
pub struct Look {
    /// What the frames were last asked to be.
    frames: Option<Theme>,
    /// How the system looked when that was last asked.
    system: Option<Theme>,
    #[cfg(windows)]
    watch: Option<windows::Watch>,
}

fn theme(light: bool) -> Theme {
    if light { Theme::Light } else { Theme::Dark }
}

impl Look {
    /// The look of a start, whose window opens in it.
    pub fn new(events: &ActiveEventLoop, wake: &EventLoopProxy<Wake>) -> Self {
        #[cfg(not(windows))]
        let _ = wake;
        let mut look = Self {
            frames: None,
            system: None,
            #[cfg(windows)]
            watch: windows::watch(wake.clone()),
        };
        look.system = look.ask(events);
        look.frames = Some(theme(session::starts_light(look.system_light())));
        look
    }
    /// How the system looks now, where something says it.
    fn ask(&self, events: &ActiveEventLoop) -> Option<Theme> {
        #[cfg(windows)]
        if let Some(system) = self.watch.as_ref().and_then(windows::Watch::theme) {
            return Some(system);
        }
        events.system_theme()
    }
    /// For a window about to open.
    pub fn frame(&self) -> Option<Theme> {
        self.frames
    }
    pub fn system_light(&self) -> bool {
        self.system == Some(Theme::Light)
    }
    /// The frames for an app that is light or not, when they are others now.
    fn turn(&mut self, light: bool) -> Option<Theme> {
        let frames = Some(theme(light));
        (std::mem::replace(&mut self.frames, frames) != frames)
            .then_some(frames)
            .flatten()
    }
    /// Whether the system is light, when it has changed. Where nothing says
    /// how it looks it never does.
    fn heard(&mut self, system: Option<Theme>) -> Option<bool> {
        let system = system.filter(|now| self.system != Some(*now))?;
        self.system = Some(system);
        Some(self.system_light())
    }
}

impl State {
    /// Turns the frames with the app, once per turn.
    pub(super) fn sync_frames(&mut self) {
        if let Some(theme) = self.look.turn(self.scene.pale_frame()) {
            for win in self.windows_mut() {
                win.window.set_theme(Some(theme))
            }
        }
    }
    /// Asks again how the system looks, which the app's theme may follow.
    pub(super) fn follow_scheme(&mut self, events: &ActiveEventLoop) {
        let system = self.look.ask(events);
        if let Some(light) = self.look.heard(system) {
            self.scene.scheme(light);
            self.redraw(Cause::Input);
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::{EventLoopProxy, Theme, Wake, theme};
    use ::windows::{
        Foundation::TypedEventHandler,
        UI::ViewManagement::{UIColorType, UISettings},
        core::IInspectable,
    };

    /// Windows says so for as long as this is kept.
    pub struct Watch {
        settings: UISettings,
    }
    impl Watch {
        /// How apps are to look, which their ground tells. What winit asks
        /// still gives the look before when a change is told.
        pub fn theme(&self) -> Option<Theme> {
            let ground = self.settings.GetColorValue(UIColorType::Background);
            ground.ok().map(|ground| theme(ground.G > 127))
        }
    }

    pub fn watch(wake: EventLoopProxy<Wake>) -> Option<Watch> {
        let settings = UISettings::new().ok()?;
        let changed = TypedEventHandler::<UISettings, IInspectable>::new(move |_, _| {
            let _ = wake.send_event(Wake::Scheme);
            Ok(())
        });
        settings.ColorValuesChanged(&changed).ok()?;
        Some(Watch { settings })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frames_turn_with_the_app_and_only_then() {
        let mut look = Look::default();
        assert_eq!(look.frame(), None);
        assert_eq!(look.turn(false), Some(Theme::Dark));
        assert_eq!(look.turn(false), None);
        assert_eq!(look.turn(true), Some(Theme::Light));
        assert_eq!((look.turn(true), look.frame()), (None, Some(Theme::Light)));
    }

    #[test]
    fn the_systems_look_is_told_once_a_change() {
        let mut look = Look::default();
        // X11 and Wayland do not say it.
        assert_eq!((look.heard(None), look.system_light()), (None, false));
        assert_eq!(look.heard(Some(Theme::Light)), Some(true));
        assert_eq!(look.heard(Some(Theme::Light)), None);
        assert_eq!(look.heard(None), None);
        assert!(look.system_light());
        assert_eq!(look.heard(Some(Theme::Dark)), Some(false));
        // The frames are the app's own and did not turn.
        assert_eq!(look.frame(), None);
    }
}
