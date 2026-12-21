//! "Animation effects" in the Windows settings.
use super::Tell;
use ::windows::{
    Foundation::TypedEventHandler,
    UI::ViewManagement::{UISettings, UISettingsAnimationsEnabledChangedEventArgs as Changed},
    core::Result,
};

pub(super) struct Watch(UISettings);
impl Watch {
    pub(super) fn read(&self) -> Option<bool> {
        Some(calm(self.0.AnimationsEnabled()))
    }
}

pub(super) fn watch(tell: Tell) -> Option<Watch> {
    let settings = UISettings::new().ok()?;
    tell.say(calm(settings.AnimationsEnabled()));
    // Windows 10 before version 2004 has no such event; there the next
    // focus reads the setting again.
    let changed = TypedEventHandler::<UISettings, Changed>::new(move |settings, _| {
        if let Some(settings) = settings {
            tell.say(calm(settings.AnimationsEnabled()));
        }
        Ok(())
    });
    let _ = settings.AnimationsEnabledChanged(&changed);
    Some(Watch(settings))
}

/// Animations switched off ask for less motion. A setting that cannot be
/// read asks for nothing.
fn calm(animations: Result<bool>) -> bool {
    matches!(animations, Ok(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animations_switched_off_ask_for_less_motion() {
        assert!(calm(Ok(false)));
        assert!(!calm(Ok(true)));
        assert!(!calm(Err(::windows::core::Error::empty())));
    }

    #[test]
    fn the_setting_can_be_read() {
        UISettings::new()
            .and_then(|s| s.AnimationsEnabled())
            .expect("Windows says whether it animates");
    }
}
