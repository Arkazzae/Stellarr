use stellarr_demo::{Event, Key};
use winit::{
    event::{Ime, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::{Key as WKey, ModifiersState, NamedKey},
};

#[derive(Default)]
pub struct Input {
    modifiers: ModifiersState,
    remainder: f64,
    composing: bool,
}

fn voice_shortcut(key: &WKey, mods: ModifiersState) -> Option<Key> {
    let command = if cfg!(target_os = "macos") {
        mods.super_key()
    } else {
        mods.control_key()
    };
    if !command || !mods.shift_key() || mods.alt_key() {
        return None;
    }
    let WKey::Character(letter) = key else {
        return None;
    };
    match letter.to_ascii_lowercase().as_str() {
        "m" => Some(Key::VoiceMute),
        "d" => Some(Key::VoiceDeafen),
        "l" => Some(Key::VoiceLeave),
        "x" => Some(Key::VoiceStopVideo),
        "u" => Some(Key::VoicePanel),
        _ => None,
    }
}

impl Input {
    pub fn translate(&mut self, event: WindowEvent, scale: f64) -> Option<Event> {
        Some(match event {
            WindowEvent::DroppedFile(path) => Event::Drop(path),
            WindowEvent::Focused(false) => {
                *self = Self::default();
                Event::Blur
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = position.to_logical::<f64>(scale);
                Event::Move(p.x.floor() as i32, p.y.floor() as i32)
            }
            WindowEvent::CursorLeft { .. } => Event::Leave,
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                if state.is_pressed() {
                    Event::Down
                } else {
                    Event::Up
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.remainder -= match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y) * 42.,
                    MouseScrollDelta::PixelDelta(p) => p.y / scale,
                };
                let delta = self.remainder as i64;
                self.remainder -= delta as f64;
                if delta == 0 {
                    return None;
                }
                Event::Scroll(delta)
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.modifiers = mods.state();
                return None;
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) => {
                self.composing = !text.is_empty();
                Event::Preedit(text)
            }
            WindowEvent::Ime(Ime::Disabled) => {
                self.composing = false;
                Event::Preedit(String::new())
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                self.composing = false;
                Event::Text(text)
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } if event.physical_key == winit::keyboard::KeyCode::F8 => {
                let pressed = event.state.is_pressed();
                if pressed
                    && (is_synthetic
                        || event.repeat
                        || !self.modifiers.is_empty()
                        || self.composing)
                {
                    return None;
                }
                Event::Key(Key::Talk(pressed))
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state.is_pressed() => {
                if let Some(key) = voice_shortcut(&event.logical_key, self.modifiers) {
                    return (!event.repeat).then_some(Event::Key(key));
                }
                if self.composing {
                    return None;
                }
                use NamedKey::*;
                let movement = |key| {
                    if self.modifiers.shift_key() {
                        Event::Extend(key)
                    } else {
                        Event::Key(key)
                    }
                };
                let command = if cfg!(target_os = "macos") {
                    self.modifiers.super_key()
                } else {
                    self.modifiers.control_key()
                };
                match event.logical_key {
                    WKey::Character(ref key)
                        if command
                            && !self.modifiers.alt_key()
                            && !key.eq_ignore_ascii_case("v") =>
                    {
                        Event::Key(match key.to_ascii_lowercase().as_str() {
                            "a" => Key::SelectAll,
                            "c" => Key::Copy,
                            "x" => Key::Cut,
                            "b" => Key::Bold,
                            "i" => Key::Italic,
                            "s" if self.modifiers.shift_key() => Key::Strike,
                            "e" => Key::Code,
                            _ => return None,
                        })
                    }
                    WKey::Named(Enter) if command && !self.modifiers.alt_key() => {
                        Event::Key(Key::Submit)
                    }
                    WKey::Named(Enter) if self.modifiers.shift_key() => Event::Text("\n".into()),
                    WKey::Named(ArrowLeft) if command => movement(Key::Home),
                    WKey::Named(ArrowRight) if command => movement(Key::End),
                    WKey::Character(ref key)
                        if key.eq_ignore_ascii_case("v")
                            && !event.repeat
                            && !self.modifiers.alt_key()
                            && (if cfg!(target_os = "macos") {
                                self.modifiers.super_key()
                            } else {
                                self.modifiers.control_key()
                            }) =>
                    {
                        let text = arboard::Clipboard::new().ok()?.get_text().ok()?;
                        if text.len() > 300_000 {
                            return None;
                        }
                        Event::Text(text)
                    }
                    WKey::Named(Tab) => Event::Tab {
                        reverse: self.modifiers.shift_key(),
                    },
                    WKey::Named(Enter) => Event::Key(Key::Enter),
                    WKey::Named(Backspace) => Event::Key(Key::Backspace),
                    WKey::Named(Delete) => Event::Key(Key::Delete),
                    WKey::Named(ArrowLeft) => movement(Key::Left),
                    WKey::Named(ArrowRight) => movement(Key::Right),
                    WKey::Named(ArrowUp) => movement(Key::Up),
                    WKey::Named(ArrowDown) => movement(Key::Down),
                    WKey::Named(Home) => movement(Key::Home),
                    WKey::Named(End) => movement(Key::End),
                    WKey::Named(PageUp) => Event::Key(Key::PageUp),
                    WKey::Named(PageDown) => Event::Key(Key::PageDown),
                    WKey::Named(Escape) => Event::Key(Key::Escape),
                    _ if !self.modifiers.super_key()
                        && (!self.modifiers.control_key() || self.modifiers.alt_key()) =>
                    {
                        let text = event.text?;
                        if text.chars().any(char::is_control) {
                            return None;
                        }
                        Event::Text(text.to_string())
                    }
                    _ => return None,
                }
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::{
        dpi::PhysicalPosition,
        event::{DeviceId, TouchPhase},
    };

    #[test]
    fn hidpi_motion_and_fractional_scroll_use_logical_pixels() {
        let mut input = Input::default();
        let device_id = DeviceId::dummy();
        let motion = WindowEvent::CursorMoved {
            device_id,
            position: PhysicalPosition::new(23.5, 20.),
        };
        assert!(matches!(
            input.translate(motion, 2.),
            Some(Event::Move(11, 10))
        ));
        let wheel = WindowEvent::MouseWheel {
            device_id,
            delta: MouseScrollDelta::PixelDelta(PhysicalPosition::new(0., 1.)),
            phase: TouchPhase::Moved,
        };
        assert!(input.translate(wheel.clone(), 2.).is_none());
        assert!(matches!(
            input.translate(wheel, 2.),
            Some(Event::Scroll(-1))
        ));
    }

    #[test]
    fn ime_composition_clears_on_focus_loss() {
        let mut input = Input::default();
        let preedit = WindowEvent::Ime(Ime::Preedit("ź".into(), None));
        assert!(matches!(
            input.translate(preedit, 1.),
            Some(Event::Preedit(_))
        ));
        assert!(input.composing);
        assert!(matches!(
            input.translate(WindowEvent::Focused(false), 1.),
            Some(Event::Blur)
        ));
        assert!(!input.composing);
    }
}

#[test]
fn shortcuts_require_command_and_shift() {
    let cmd = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    for (letter, key) in [
        ("M", Key::VoiceMute),
        ("d", Key::VoiceDeafen),
        ("L", Key::VoiceLeave),
        ("X", Key::VoiceStopVideo),
        ("U", Key::VoicePanel),
    ] {
        let k = WKey::Character(letter.into());
        assert_eq!(voice_shortcut(&k, cmd | ModifiersState::SHIFT), Some(key));
        assert_eq!(voice_shortcut(&k, cmd), None);
        assert_eq!(voice_shortcut(&k, ModifiersState::SHIFT), None);
    }
}
