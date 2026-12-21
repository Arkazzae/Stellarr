use std::time::{Duration, Instant};
use stellarr_client::voice::keys::{Bindings, Chord, TALK};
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
    /// The talk key while it is held: its chord, for the release.
    talk: Option<Chord>,
    pad_touch: Option<u64>,
    /// Files the last paste brought, for the scene to take.
    pub pasted: Vec<std::path::PathBuf>,
    /// A picture the last paste brought, as PNG, for the scene to take.
    pub picture: Option<Vec<u8>>,
    drops: Drops,
}

/// Web `DropOverlay` `MAX_FILES`: a drop adds its first five files.
const DROP_FILES: usize = 5;

/// The files of one drop, counted so that only its first five go in. They
/// come one by one in a burst; files held over the window again, or a file
/// a while after the last one, start a new count.
#[derive(Default)]
struct Drops {
    count: usize,
    last: Option<Instant>,
}
impl Drops {
    /// Whether a file dropped `at` is one of its drop's first five.
    fn keep(&mut self, at: Instant) -> bool {
        if self
            .last
            .is_none_or(|last| at.duration_since(last) > Duration::from_secs(1))
        {
            self.count = 0;
        }
        self.last = Some(at);
        self.count += 1;
        self.count <= DROP_FILES
    }
}

/// The web's `KeyboardEvent.code` for a physical key; winit says Super for Meta.
fn web_code(code: winit::keyboard::KeyCode) -> String {
    let name = format!("{code:?}");
    match name.strip_prefix("Super") {
        Some(side) => format!("Meta{side}"),
        None => name,
    }
}
/// Whether this key coming up lets the held talk key go.
fn releases(talk: &Chord, code: &str) -> bool {
    code == talk.code || talk.held_with(code)
}
/// Whether the modifiers now down still include every one the talk key needs.
fn still_held(talk: &Chord, m: ModifiersState) -> bool {
    !(talk.ctrl && !m.control_key()
        || talk.alt && !m.alt_key()
        || talk.shift && !m.shift_key()
        || talk.meta && !m.super_key())
}
fn shortcut(keys: &Bindings, c: &Chord) -> Option<Key> {
    // The bound actions first: a chord the person chose wins over a fixed one.
    if let Some(i) = keys.action(c) {
        return Some(match i {
            3 => Key::VoiceLeave,
            TALK => Key::Talk(true),
            _ => Key::VoiceCommand(i as u8),
        });
    }
    if c.ctrl && c.shift && !c.meta && !c.alt {
        match c.code.as_str() {
            "KeyX" => return Some(Key::VoiceStopVideo),
            "KeyU" => return Some(Key::VoicePanel),
            _ => {}
        }
    }
    None
}
/// What a paste brings besides text.
enum Clip {
    /// Files copied in a file manager: a file list on Windows, file URLs on
    /// macOS, `text/uri-list` on X11 and Wayland.
    Files(Vec<std::path::PathBuf>),
    /// A copied picture, as PNG.
    Picture(Vec<u8>),
}
/// The files on the clipboard, or else a copied picture with no words
/// beside it. Office copies cells and paragraphs with a picture of them,
/// and those still paste as words.
fn clipboard_clip() -> Option<Clip> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    if let Ok(files) = clipboard.get().file_list()
        && !files.is_empty()
    {
        return Some(Clip::Files(files));
    }
    if clipboard
        .get_text()
        .is_ok_and(|text| !text.trim().is_empty())
    {
        return None;
    }
    let image = clipboard.get_image().ok()?;
    let png = stellarr_client::chat_ops::uploads::png(
        u32::try_from(image.width).ok()?,
        u32::try_from(image.height).ok()?,
        &image.bytes,
    )?;
    Some(Clip::Picture(png))
}
impl Input {
    /// Files are held over the window, or taken away: the next drop counts
    /// from its first file.
    pub fn hold_files(&mut self) {
        self.drops = Drops::default();
    }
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
        // Only the chord's own modifiers let the talk key go: one it is held
        // with coming up, or seen gone when its key-up was missed.
        if let WindowEvent::ModifiersChanged(mods) = &event
            && let Some(talk) = &self.talk
        {
            let m = mods.state();
            self.modifiers = m;
            if !still_held(talk, m) {
                self.talk = None;
                return Some(Event::Key(Key::Talk(false)));
            }
            return None;
        }
        if let WindowEvent::KeyboardInput {
            event: key,
            is_synthetic,
            ..
        } = &event
        {
            let code = match key.physical_key {
                winit::keyboard::PhysicalKey::Code(code) => Some(web_code(code)),
                _ => None,
            };
            if !key.state.is_pressed()
                && let (Some(talk), Some(code)) = (&self.talk, &code)
            {
                // Its own key by the code alone, since the modifiers may have
                // changed by then, or a modifier it is held with.
                if releases(talk, code) {
                    self.talk = None;
                    return Some(Event::Key(Key::Talk(false)));
                }
            }
            if key.state.is_pressed()
                && !*is_synthetic
                && !self.composing
                && let Some(chat) = chat
                && let Some(code) = code
            {
                let m = self.modifiers;
                let chord = Chord {
                    code,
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
                // The held talk key repeating: still its own, and nothing new.
                if self.talk.as_ref().is_some_and(|t| t.code == chord.code) {
                    return None;
                }
                if let Some(v) = chat.voice.as_ref()
                    && let Some(action) = shortcut(&v.keys, &chord)
                    && !key.repeat
                {
                    // A talk key that may not act now, or a single key in a text
                    // field, is an ordinary key: typing is never swallowed.
                    if action != Key::Talk(true) {
                        return Some(Event::Key(action));
                    }
                    if v.connected
                        && v.push_to_talk()
                        && !v.deaf
                        && !chat.block_talk()
                        && !(chord.single() && chat.typing())
                    {
                        self.talk = Some(chord);
                        return Some(Event::Key(action));
                    }
                }
                // Files copied in a file manager and copied pictures paste
                // as files, as the web's field takes `clipboardData.files`;
                // anything else pastes as text.
                let command = if cfg!(target_os = "macos") {
                    m.super_key()
                } else {
                    m.control_key()
                };
                if command
                    && !m.alt_key()
                    && !key.repeat
                    && matches!(&key.logical_key, WKey::Character(c) if c.eq_ignore_ascii_case("v"))
                    && chat.pastes_files()
                    && let Some(clip) = clipboard_clip()
                {
                    match clip {
                        Clip::Files(paths) => self.pasted = paths,
                        Clip::Picture(png) => self.picture = Some(png),
                    }
                    return None;
                }
            }
        }
        self.translate(event, scale)
    }
    pub fn translate(&mut self, event: WindowEvent, scale: f64) -> Option<Event> {
        Some(match event {
            WindowEvent::DroppedFile(path) if self.drops.keep(Instant::now()) => Event::Drop(path),
            WindowEvent::DroppedFile(_) => return None,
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
    fn a_drop_takes_its_first_five_files() {
        let mut input = Input::default();
        let dropped = |n: usize| WindowEvent::DroppedFile(format!("{n}.png").into());
        input.hold_files();
        let kept: Vec<_> = (1..=7)
            .filter_map(|n| match input.translate(dropped(n), 1.) {
                Some(Event::Drop(path)) => Some(path),
                _ => None,
            })
            .collect();
        assert_eq!(kept.len(), DROP_FILES);
        assert_eq!(kept[4], std::path::Path::new("5.png"));
        // The next drag starts afresh.
        input.hold_files();
        assert!(matches!(
            input.translate(dropped(8), 1.),
            Some(Event::Drop(_))
        ));
        // A drop no hover announced counts afresh after a pause.
        let mut drops = Drops::default();
        let at = Instant::now();
        assert!((0..DROP_FILES).all(|_| drops.keep(at)));
        assert!(!drops.keep(at));
        assert!(drops.keep(at + Duration::from_secs(2)));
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
    // A chord the person bound wins over the fixed one.
    b.assign(1, Some(c.clone())).unwrap();
    assert_eq!(shortcut(&b, &c), Some(Key::VoiceCommand(1)));
    // No talk key until one is chosen; then a plain key may be it.
    let v = Chord {
        code: "KeyV".into(),
        ctrl: false,
        alt: false,
        shift: false,
        meta: false,
    };
    assert_eq!(shortcut(&b, &v), None);
    b.assign(TALK, Some(v)).unwrap();
    assert_eq!(
        shortcut(&b, b.0[TALK].as_ref().unwrap()),
        Some(Key::Talk(true))
    );
}

#[test]
fn talk_key_lets_go_only_on_its_own_key_and_modifiers() {
    use winit::keyboard::KeyCode;
    let talk = Chord {
        code: "KeyV".into(),
        ctrl: true,
        alt: false,
        shift: false,
        meta: false,
    };
    assert!(releases(&talk, "KeyV") && releases(&talk, "ControlRight"));
    assert!(!releases(&talk, "ShiftLeft") && !releases(&talk, "KeyB"));
    // Shift added or let go while talking changes nothing; Ctrl gone does.
    assert!(still_held(
        &talk,
        ModifiersState::CONTROL | ModifiersState::SHIFT
    ));
    assert!(!still_held(&talk, ModifiersState::SHIFT));
    let plain = Chord {
        ctrl: false,
        ..talk
    };
    assert!(still_held(&plain, ModifiersState::empty()));
    assert_eq!(web_code(KeyCode::SuperLeft), "MetaLeft");
    assert_eq!(web_code(KeyCode::NumpadEnter), "NumpadEnter");
    assert_eq!(web_code(KeyCode::Backquote), "Backquote");
}
