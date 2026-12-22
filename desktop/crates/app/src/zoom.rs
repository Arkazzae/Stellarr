//! How large everything in the window is, over the screen's own scale: Ctrl
//! with +, − and 0 or with the wheel, in Chrome's steps.
use winit::{
    event::MouseScrollDelta,
    keyboard::{Key, ModifiersState},
};

const STEPS: [u32; 17] = [
    25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400, 500,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zoom {
    /// This many steps larger, or smaller.
    By(i32),
    Reset,
}
impl Zoom {
    /// What a key asks for.
    pub fn key(key: &Key, code: &str, m: ModifiersState) -> Option<Self> {
        let command = if cfg!(target_os = "macos") {
            ModifiersState::SUPER
        } else {
            ModifiersState::CONTROL
        };
        if m & !ModifiersState::SHIFT != command {
            return None;
        }
        let typed = match key {
            Key::Character(c) => c.as_str(),
            _ => "",
        };
        Some(match (typed, code) {
            ("+" | "=", _) | (_, "NumpadAdd") => Self::By(1),
            ("-" | "_", _) | (_, "NumpadSubtract") => Self::By(-1),
            (_, "Digit0" | "Numpad0") if m == command => Self::Reset,
            _ => return None,
        })
    }
    /// The size in percent this makes of `now`.
    pub fn of(self, now: u32) -> u32 {
        let Self::By(by) = self else { return 100 };
        // Between two steps the first one leads to its nearer side.
        let below = STEPS.partition_point(|s| *s < now) as i32;
        let between = i32::from(by > 0 && !STEPS.contains(&now));
        STEPS[(below + by - between).clamp(0, STEPS.len() as i32 - 1) as usize]
    }
}

/// The turns of the wheel that make no whole step yet.
#[derive(Default)]
pub struct Turned(f64);
impl Turned {
    /// A notch is a step, and so is as much of a touchpad.
    pub fn by(&mut self, delta: MouseScrollDelta, scale: f64) -> Option<Zoom> {
        self.0 += match delta {
            MouseScrollDelta::LineDelta(_, y) => f64::from(y),
            MouseScrollDelta::PixelDelta(p) => p.y / scale / 100.,
        };
        let steps = self.0.trunc();
        self.0 -= steps;
        (steps != 0.).then_some(Zoom::By(steps as i32))
    }
}

/// The factor `percent` stands for in a window of this logical size: no more
/// than leaves the view its smallest size, which a browser's page scrolls to.
pub fn factor(percent: u32, (w, h): (f64, f64), smallest: (u32, u32)) -> f64 {
    let most = (w / f64::from(smallest.0)).min(h / f64::from(smallest.1));
    (f64::from(percent.clamp(STEPS[0], STEPS[16])) / 100.).min(most.max(1.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_steps_are_chromes_and_end_at_both_ends() {
        let mut now = 100;
        for want in [110, 125, 150, 175, 200, 250, 300, 400, 500, 500] {
            now = Zoom::By(1).of(now);
            assert_eq!(now, want);
        }
        assert_eq!(Zoom::By(-3).of(100), 75);
        assert_eq!(Zoom::By(-20).of(100), 25);
        assert_eq!(Zoom::Reset.of(300), 100);
        // A file may hold any number.
        assert_eq!((Zoom::By(1).of(105), Zoom::By(-1).of(105)), (110, 100));
        assert_eq!((Zoom::By(1).of(9000), Zoom::By(-1).of(0)), (500, 25));
    }

    #[test]
    fn keys_and_the_wheel_ask_as_in_a_browser() {
        let ctrl = if cfg!(target_os = "macos") {
            ModifiersState::SUPER
        } else {
            ModifiersState::CONTROL
        };
        let key = |typed: &str, code, m| Zoom::key(&Key::Character(typed.into()), code, m);
        let shift = ctrl | ModifiersState::SHIFT;
        assert_eq!(key("=", "Equal", ctrl), Some(Zoom::By(1)));
        assert_eq!(key("+", "Equal", shift), Some(Zoom::By(1)));
        // The German keyboard has its plus elsewhere.
        assert_eq!(key("+", "BracketRight", ctrl), Some(Zoom::By(1)));
        assert_eq!(key("-", "Minus", ctrl), Some(Zoom::By(-1)));
        assert_eq!(key("0", "Digit0", ctrl), Some(Zoom::Reset));
        assert_eq!(key("-", "Minus", ModifiersState::empty()), None);
        assert_eq!(key("-", "Minus", ctrl | ModifiersState::ALT), None);
        assert_eq!(key("v", "KeyV", ctrl), None);

        let mut turned = Turned::default();
        let notch = MouseScrollDelta::LineDelta(0., -1.);
        assert_eq!(turned.by(notch, 1.), Some(Zoom::By(-1)));
        let slide = || MouseScrollDelta::PixelDelta((0., 120.).into());
        assert_eq!(turned.by(slide(), 2.), None);
        assert_eq!(turned.by(slide(), 2.), Some(Zoom::By(1)));
    }

    #[test]
    fn a_small_window_keeps_the_views_smallest_size() {
        let of = |percent, w, h| factor(percent, (w, h), (320, 300));
        assert_eq!(of(150, 1280., 800.), 1.5);
        assert_eq!(of(50, 1280., 800.), 0.5);
        assert_eq!(of(500, 640., 900.), 2.);
        assert_eq!(of(200, 300., 200.), 1.);
    }
}
