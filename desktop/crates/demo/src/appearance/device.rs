//! The theme this device keeps, worn where there is no signed-in app yet to
//! have one of its own: by the account screens and the app's outline.
use super::*;
use crate::controls::{Kit, Place};

pub struct DeviceTheme {
    theme: Theme,
    system_light: bool,
    light: bool,
    colors: [Color; 16],
    pub(crate) tones: Tones,
}
impl Default for DeviceTheme {
    fn default() -> Self {
        Self::new(Theme::default())
    }
}
impl DeviceTheme {
    pub fn new(theme: Theme) -> Self {
        let mut look = Self {
            theme,
            system_light: false,
            light: false,
            colors: Default::default(),
            tones: Default::default(),
        };
        look.colour();
        look
    }
    fn wear(&mut self, theme: Theme) {
        self.theme = theme;
        self.colour()
    }
    /// Takes the theme of the app that was on screen. The demo's is nobody's.
    pub fn follow(&mut self, chat: &ChatScene) {
        if chat.live.is_some() {
            self.wear(chat.appearance.current.clone())
        }
    }
    pub fn system_light(&self) -> bool {
        self.system_light
    }
    /// Whether a light frame goes with it.
    pub fn pale_frame(&self) -> bool {
        pale(self.colors[0])
    }
    /// The system's scheme, which a theme may follow.
    pub fn scheme(&mut self, light: bool) {
        self.system_light = light;
        self.colour()
    }
    fn colour(&mut self) {
        let light = if self.theme.system {
            self.system_light
        } else {
            self.theme.light
        };
        self.light = light;
        self.colors = palette(self.theme.clone(), light);
        self.tones = Tones::of(&self.theme, light);
    }
    pub(crate) fn paint(&self, s: &mut Surface, draw: impl FnOnce(&mut Surface)) {
        s.with_palette(self.colors, draw)
    }
    /// The shared controls in this theme, on `ground`.
    pub(crate) fn kit(&self, place: Place, ground: Color) -> Kit<'_> {
        Kit::of(&self.colors, &self.tones, self.light, place, ground)
    }
    /// The app's outline over the whole window.
    pub fn outline(&self, s: &mut Surface, w: u32, h: u32) {
        self.paint(s, |s| crate::outline::draw(s, w, h, &self.tones))
    }
}

#[test]
fn a_kept_theme_colours_the_outline_and_follows_the_system() {
    let ground = |device: &DeviceTheme| {
        let mut s = Surface::new(320, 300);
        device.outline(&mut s, 320, 300);
        s.pixels()[..3].to_vec()
    };
    let mut look = DeviceTheme::default();
    let dark = ground(&look);
    look.wear(Theme {
        system: true,
        ..Theme::default()
    });
    assert_eq!(ground(&look), dark);
    look.scheme(true);
    let light = ground(&look);
    assert!(light[0] > 200 && dark[0] < 50, "{light:?} {dark:?}");
    assert!(look.pale_frame() && !DeviceTheme::default().pale_frame());
    // What was chosen in the app shows after it, but for the demo's.
    let mut chat = ChatScene::new(320, 300, 0);
    chat.choose_theme(Theme::default());
    look.follow(&chat);
    assert_eq!(ground(&look), light);
    let mut chat = super::tests::scene(1280, 800);
    chat.choose_theme(Theme::default());
    look.follow(&chat);
    assert_eq!(ground(&look), dark);
}
