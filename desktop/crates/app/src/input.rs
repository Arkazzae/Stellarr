use stellarr_client::voice::keys::{Bindings, Chord};
use stellarr_demo::{ChatScene, Event, Key};
use winit::{
    event::{Ime, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::{Key as WKey, ModifiersState, NamedKey},
};

#[derive(Default)]
pub struct Input {
    modifiers: ModifiersState,
    remainder: f64,
    composing: bool,
    talk: Option<winit::keyboard::PhysicalKey>,
    pad_touch: Option<u64>,
}

fn shortcut(keys: &Bindings, c: &Chord) -> Option<Key> {
    if c.ctrl && c.shift && !c.meta && !c.alt {
        match c.code.as_str() {
            "KeyX" => return Some(Key::VoiceStopVideo),
            "KeyU" => return Some(Key::VoicePanel),
            _ => {}
        }
    }
    let i = keys.0.iter().position(|k| k.as_ref() == Some(c))?;
    Some(match i {
        3 => Key::VoiceLeave,
        4 => Key::Talk(true),
        _ => Key::VoiceCommand(i as u8),
    })
}
impl Input {
    pub fn route(
        &mut self,
        event: WindowEvent,
        scale: f64,
        chat: Option<&mut ChatScene>,
    ) -> Option<Event> {
        if let WindowEvent::Touch(t) = &event {
            use winit::event::TouchPhase;
            let position = t.location.to_logical::<f64>(scale);
            let accepted = match t.phase {
                TouchPhase::Started if self.pad_touch.is_none() => true,
                _ => self.pad_touch == Some(t.id),
            };
            if !accepted {
                return None;
            }
            if matches!(t.phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                self.pad_touch = None
            }
            let chat = chat?;
            let (x, y) = (position.x.floor() as i32, position.y.floor() as i32);
            if !chat.pad_touch(x, y) && !chat.channel_touch(x, y, t.phase == TouchPhase::Started) {
                return None;
            }
            return match t.phase {
                TouchPhase::Started => {
                    self.pad_touch = Some(t.id);
                    Some(Event::Down)
                }
                TouchPhase::Moved => Some(Event::Move(
                    position.x.floor() as i32,
                    position.y.floor() as i32,
                )),
                TouchPhase::Ended => Some(Event::Up),
                TouchPhase::Cancelled => Some(Event::Leave),
            };
        }
        if matches!(event, WindowEvent::CursorMoved { .. })
            && self.pad_touch.is_none()
            && let Some(chat) = chat
        {
            chat.pointer_coarse(false);
            return self.translate(event, scale);
        }
        if let WindowEvent::ModifiersChanged(mods) = &event
            && self.talk.is_some()
            && self.modifiers != mods.state()
        {
            self.talk = None;
            self.modifiers = mods.state();
            return Some(Event::Key(Key::Talk(false)));
        }
        if let WindowEvent::KeyboardInput {
            event: key,
            is_synthetic,
            ..
        } = &event
        {
            if !key.state.is_pressed() && self.talk == Some(key.physical_key) {
                self.talk = None;
                return Some(Event::Key(Key::Talk(false)));
            }
            if key.state.is_pressed()
                && !*is_synthetic
                && !self.composing
                && let Some(chat) = chat
                && let winit::keyboard::PhysicalKey::Code(code) = key.physical_key
            {
                let m = self.modifiers;
                let chord = Chord {
                    code: format!("{code:?}"),
                    ctrl: m.control_key(),
                    alt: m.alt_key(),
                    shift: m.shift_key(),
                    meta: m.super_key(),
                };
                if !key.repeat && chat.record_key(&chord) {
                    return Some(Event::Key(Key::Talk(false)));
                }
                if chat.rail_key_focus() && !m.control_key() && !m.alt_key() && !m.super_key() {
                    match key.logical_key {
                        WKey::Named(NamedKey::Space) => {
                            return (!key.repeat).then(|| Event::Text(" ".into()));
                        }
                        WKey::Named(NamedKey::Enter | NamedKey::Tab) if key.repeat => return None,
                        WKey::Named(
                            NamedKey::Enter
                            | NamedKey::Tab
                            | NamedKey::ArrowUp
                            | NamedKey::ArrowDown
                            | NamedKey::Escape,
                        ) => return self.translate(event, scale),
                        _ => {}
                    }
                }
                if let Some(v) = chat.voice.as_ref()
                    && let Some(action) = shortcut(&v.keys, &chord)
                {
                    if key.repeat {
                        return None;
                    }
                    if action == Key::Talk(true) {
                        if !v.connected || !v.push_to_talk() || v.deaf || chat.block_talk() {
                            return None;
                        }
                        self.talk = Some(key.physical_key);
                    }
                    return Some(Event::Key(action));
                }
            }
        }
        self.translate(event, scale)
    }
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
            WindowEvent::MouseInput {
                button: MouseButton::Right,
                state,
                ..
            } if state.is_pressed() => Event::Secondary,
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
                is_synthetic: false,
                ..
            } if event.state.is_pressed() => {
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
                            "f" => Key::Find,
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
                    WKey::Named(ContextMenu) => Event::Key(Key::Menu),
                    WKey::Named(F10) if self.modifiers.shift_key() => Event::Key(Key::Menu),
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
    fn secondary_press_opens_menus_and_release_is_ignored() {
        use winit::event::ElementState;
        let mut input = Input::default();
        let press = |state| WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state,
            button: MouseButton::Right,
        };
        assert!(matches!(
            input.translate(press(ElementState::Pressed), 1.),
            Some(Event::Secondary)
        ));
        assert!(input.translate(press(ElementState::Released), 1.).is_none());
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
fn physical_voice_bindings_require_exact_modifiers_and_respect_clears() {
    let mut b = Bindings::default();
    let mut c = b.0[0].clone().unwrap();
    assert_eq!(shortcut(&b, &c), Some(Key::VoiceCommand(0)));
    c.alt = true;
    assert_eq!(shortcut(&b, &c), None);
    c.alt = false;
    b.assign(0, None).unwrap();
    assert_eq!(shortcut(&b, &c), None);
    c.code = "KeyX".into();
    assert_eq!(shortcut(&b, &c), Some(Key::VoiceStopVideo));
    assert_eq!(
        shortcut(&b, b.0[4].as_ref().unwrap()),
        Some(Key::Talk(true))
    );
}
