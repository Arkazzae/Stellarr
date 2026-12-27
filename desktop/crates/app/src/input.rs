use crate::zoom::{Turned, Zoom};
use std::time::{Duration, Instant};
use stellarr_client::{
    system::wheel_notch,
    voice::{
        Controller,
        keys::{Bindings, Chord, TALK},
        outside::Which,
    },
};
use stellarr_demo::{ChatScene, Event, Far, Key};
use stellarr_ui::input::{RawKey, System, modifiers};
use winit::{
    event::{Ime, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::{Key as WKey, ModifiersState, NamedKey, PhysicalKey},
};

/// Who a window's keys are for.
pub enum Hears<'a> {
    App(&'a mut ChatScene),
    /// A page over the app, but for the talk key and the mutes of the call
    /// behind it. In a field of the page a single key types.
    Page {
        keys: &'a Bindings,
        /// The call goes on in push to talk.
        talks: bool,
        typing: bool,
    },
}

#[derive(Default)]
pub struct Input {
    modifiers: ModifiersState,
    remainder: f64,
    /// A wheel's pixels not yet sent, as `remainder` for a touchpad's.
    notches: f64,
    /// Either's pixels to the right.
    aside: f64,
    composing: bool,
    /// The talk key while it is held: its chord, for the release.
    talk: Option<Chord>,
    /// Files the last paste brought, for the scene to take.
    pub pasted: Vec<std::path::PathBuf>,
    /// A picture the last paste brought, for the scene to take.
    pub picture: Option<Picture>,
    drops: Drops,
    /// The last key press was the app's own: a shortcut, the talk key or a
    /// chord being recorded.
    claimed: bool,
    /// Keys sent down raw and not yet up, by code.
    held: Vec<String>,
    /// F11 was pressed: the window is to fill the screen, or to leave it.
    pub full: bool,
    /// How much larger or smaller everything is to be.
    pub zoom: Option<Zoom>,
    turned: Turned,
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

/// A key event as the raw path needs it, taken before the event is used.
struct Press {
    code: Option<String>,
    key: WKey,
    down: bool,
    repeat: bool,
    synthetic: bool,
}

impl Press {
    /// Esc at its own place: one moved to another key stays the app's.
    fn escape(&self) -> bool {
        self.code.as_deref() == Some(ESCAPE) && self.key == WKey::Named(NamedKey::Escape)
    }
}

/// `KeyboardEvent.code` of Esc.
const ESCAPE: &str = "Escape";

/// What a key types with the layout, as the web's `KeyboardEvent.key` has
/// it for keys that type; None for the rest.
fn typed(key: &WKey) -> Option<String> {
    match key {
        WKey::Character(text) => Some(text.to_string()),
        WKey::Named(NamedKey::Space) => Some(" ".into()),
        _ => None,
    }
}

/// Pixels for one of winit's wheel lines, as Chrome turns the same input
/// into pixels: on Windows a line is a notch, three lines of 100/3 px at
/// the system's default (web_input_event_builders_win.cc); on macOS a
/// Cocoa tick of 40 px (kScrollbarPixelsPerCocoaTick); on X11 and Wayland
/// a notch of 120 px (kWheelScrollAmount, and value120 taken as pixels).
const PIXELS_PER_LINE: f64 = if cfg!(windows) {
    100.
} else if cfg!(target_os = "macos") {
    40.
} else {
    120.
};

/// A scroll in pixels, right and down as winit has them.
pub(super) fn across(delta: MouseScrollDelta, scale: f64) -> (f64, f64) {
    match delta {
        MouseScrollDelta::LineDelta(x, y) => {
            let step = |lines: f32| f64::from(lines) * PIXELS_PER_LINE;
            (step(x), step(y))
        }
        MouseScrollDelta::PixelDelta(p) => (p.x / scale, p.y / scale),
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
/// The number the system has for the key of a `KeyboardEvent.code`, where it
/// has one: winit knows the way from the number alone.
pub(super) fn scancode(code: &str) -> Option<u32> {
    use winit::platform::scancode::PhysicalKeyExtScancode;
    let last = if cfg!(windows) {
        0xe0ff
    } else if cfg!(target_os = "macos") {
        0x7f
    } else {
        247
    };
    (0..=last).find(|number| {
        matches!(PhysicalKey::from_scancode(*number), PhysicalKey::Code(key) if web_code(key) == code)
    })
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
/// Whether the key of the system's shortcuts is held.
fn command(m: ModifiersState) -> bool {
    if cfg!(target_os = "macos") {
        m.super_key()
    } else {
        m.control_key()
    }
}
/// Whether a press pastes: Shift with Insert does too, as in Chrome.
fn pastes(key: &WKey, m: ModifiersState) -> bool {
    match key {
        WKey::Character(c) => c.eq_ignore_ascii_case("v") && command(m) && !m.alt_key(),
        WKey::Named(NamedKey::Insert) => m == ModifiersState::SHIFT,
        _ => false,
    }
}
/// What an arrow, Home, End, Backspace, Delete or Insert is with `m` held, and
/// whether it selects: Chrome's table for each system (`editing_behavior.cc`),
/// and on macOS the system's own keys. What a field makes of it is in the
/// demo's `editor`; without one its `near` counts. None: it does nothing.
fn field_key(system: System, key: NamedKey, m: ModifiersState) -> Option<(Key, bool)> {
    use NamedKey::*;
    let (mac, shift) = (system == System::Mac, m.shift_key());
    let held = m - ModifiersState::SHIFT;
    let ctrl = held == ModifiersState::CONTROL;
    let alt = held == ModifiersState::ALT;
    let word = if mac { alt } else { ctrl };
    let line = mac && held == ModifiersState::SUPER;
    let far = |far| Some((Key::Far(far), false));
    let goes = |key| Some((key, shift));
    match key {
        ArrowLeft if word => goes(Key::Far(Far::WordLeft)),
        ArrowRight if word => goes(Key::Far(Far::WordRight)),
        ArrowUp if word => goes(Key::Far(Far::ParagraphUp)),
        ArrowDown if word => goes(Key::Far(Far::ParagraphDown)),
        ArrowLeft if line => goes(Key::Home),
        ArrowRight if line => goes(Key::End),
        ArrowUp if line => goes(Key::Far(Far::Top)),
        ArrowDown if line => goes(Key::Far(Far::Bottom)),
        Home if ctrl && !mac => goes(Key::Far(Far::Top)),
        End if ctrl && !mac => goes(Key::Far(Far::Bottom)),
        ArrowLeft => goes(Key::Left),
        ArrowRight => goes(Key::Right),
        ArrowUp => goes(Key::Up),
        ArrowDown => goes(Key::Down),
        Home => goes(Key::Home),
        End => goes(Key::End),
        Backspace if line => far(Far::EraseLine),
        Backspace if word && shift && !mac => match system {
            System::Linux => far(Far::EraseLine),
            _ => None,
        },
        Backspace if word => far(Far::EraseWord),
        Backspace if alt && system == System::Windows => {
            Some((if shift { Key::Redo } else { Key::Undo }, false))
        }
        Backspace => Some((Key::Backspace, false)),
        Delete if word && shift && !mac => None,
        Delete if word => far(Far::DeleteWord),
        Delete if m == ModifiersState::SHIFT => Some((Key::Cut, false)),
        Delete => Some((Key::Delete, false)),
        Insert if m == ModifiersState::CONTROL => Some((Key::Copy, false)),
        _ => None,
    }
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
/// A copied picture: its width, its height and its pixels of four bytes.
/// It becomes a PNG as it uploads, off the window's thread.
pub type Picture = (u32, u32, Vec<u8>);
/// What a paste brings besides text.
enum Clip {
    /// Files copied in a file manager: a file list on Windows, file URLs on
    /// macOS, `text/uri-list` on X11 and Wayland.
    Files(Vec<std::path::PathBuf>),
    Picture(Picture),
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
    Some(Clip::Picture((
        u32::try_from(image.width).ok()?,
        u32::try_from(image.height).ok()?,
        image.bytes.into_owned(),
    )))
}
/// The words on the clipboard, as if they were typed.
fn clipboard_words() -> Option<Event> {
    let text = arboard::Clipboard::new().ok()?.get_text().ok()?;
    (text.len() <= 300_000).then_some(Event::Text(text))
}
impl Input {
    /// The talk key goes on being held as the window gets the keyboard: its
    /// repeats type nothing, and its release lets it go.
    pub fn hold(&mut self, talk: Chord) {
        self.talk = Some(talk);
    }
    /// The talk key was seen coming up before the window heard of it.
    pub fn let_go(&mut self) {
        self.talk = None;
    }
    /// The window goes, and with it the release of a talk key held there, so
    /// the talk ends now. A page over the app closes the call's own window.
    pub fn gone(&self, call: Option<&mut Controller>) {
        if let (Some(_), Some(call)) = (&self.talk, call) {
            call.stop_talking()
        }
    }
    /// Takes the files or the picture on the clipboard, where the scene's
    /// field has room for them.
    fn takes_clip(&mut self, chat: &ChatScene) -> bool {
        match chat.pastes_files().then(clipboard_clip).flatten() {
            Some(Clip::Files(paths)) => self.pasted = paths,
            Some(Clip::Picture(picture)) => self.picture = Some(picture),
            None => return false,
        }
        true
    }
    /// What Ctrl+V brings, chosen in a menu.
    pub fn paste(&mut self, chat: Option<&ChatScene>) -> Option<Event> {
        if chat.is_some_and(|chat| self.takes_clip(chat)) {
            return None;
        }
        clipboard_words()
    }
    /// Files are held over the window, or taken away: the next drop counts
    /// from its first file.
    pub fn hold_files(&mut self) {
        self.drops = Drops::default();
    }
    /// What the window's event means for the scene, in order. A target
    /// that wants keys as they are (`ChatScene::wants_raw_keys`) also gets
    /// each key going down and coming up as `Event::Raw`, before what the
    /// press means; never Tab, a paste (which comes as `Event::Paste`
    /// alone, whatever is on the clipboard), the call's shortcuts or keys
    /// while an input method composes. Esc goes so only where the scene
    /// wants it (`ChatScene::wants_escape`), and then means nothing else
    /// until it is let go. Every key sent down comes up again, at the latest
    /// when the window loses the focus.
    pub fn route(&mut self, event: WindowEvent, scale: f64, hears: Option<Hears>) -> Vec<Event> {
        let press = match &event {
            WindowEvent::KeyboardInput {
                event: key,
                is_synthetic,
                ..
            } => Some(Press {
                code: match key.physical_key {
                    PhysicalKey::Code(code) => Some(web_code(code)),
                    _ => None,
                },
                key: key.logical_key.clone(),
                down: key.state.is_pressed(),
                repeat: key.repeat,
                synthetic: *is_synthetic,
            }),
            _ => None,
        };
        if matches!(event, WindowEvent::Focused(false)) {
            let mut out = self.release_all();
            out.extend(self.translate(event, scale));
            return out;
        }
        if let WindowEvent::MouseWheel { delta, .. } = event
            && self.modifiers == ModifiersState::CONTROL
        {
            self.zoom = self.turned.by(delta, scale);
            return Vec::new();
        }
        let raw = matches!(&hears, Some(Hears::App(chat)) if chat.wants_raw_keys());
        let wants = press.is_some() && raw;
        let escape = matches!(&hears, Some(Hears::App(chat)) if chat.wants_escape());
        let composing = self.composing;
        self.claimed = false;
        let meaning = self.route_one(event, scale, hears);
        let Some(press) = press else {
            return meaning.into_iter().collect();
        };
        if self.window_key(&press) {
            return Vec::new();
        }
        if self.pastes_into(&press, wants && !composing) {
            let words = match meaning {
                Some(Event::Text(words)) => words,
                _ => String::new(),
            };
            return vec![Event::Paste(words)];
        }
        if let Some(out) = self.escape(&press, escape && !composing) {
            return out;
        }
        let raw = self.raw(&press, wants && !composing);
        raw.into_iter().chain(meaning).collect()
    }

    /// Whether a press is the window's own, as a browser keeps F11 and the
    /// zoom: neither a field nor an activity's page gets it, but a shortcut
    /// of the person's own on it goes first.
    fn window_key(&mut self, press: &Press) -> bool {
        let code = press.code.as_deref().unwrap_or_default();
        if !press.down || press.synthetic || self.claimed || self.composing {
            return false;
        }
        if code == "F11" && self.modifiers.is_empty() {
            self.full |= !press.repeat;
            return true;
        }
        self.zoom = Zoom::key(&press.key, code, self.modifiers);
        self.zoom.is_some()
    }

    /// A desktop without a status area still needs an explicit way to exit.
    /// On macOS Quit belongs to the application menu.
    pub fn quit(&self, event: &WindowEvent) -> bool {
        !cfg!(target_os = "macos")
            && !self.composing
            && self.modifiers == ModifiersState::CONTROL
            && matches!(event, WindowEvent::KeyboardInput { event: key, is_synthetic: false, .. }
                if key.state.is_pressed() && !key.repeat
                    && matches!(&key.logical_key, WKey::Character(letter) if letter.eq_ignore_ascii_case("q")))
    }

    /// Whether Shift is held, with which a press carries a selection on.
    pub fn shift(&self) -> bool {
        self.modifiers.shift_key()
    }

    /// Whether a press pastes into a target that takes keys raw. It is given
    /// the paste as one, which a browser's page hears of too.
    fn pastes_into(&self, press: &Press, wants: bool) -> bool {
        let again = press.repeat || press.synthetic || self.claimed;
        wants && press.down && !again && pastes(&press.key, self.modifiers)
    }

    /// A key as it is, when it goes raw: a press the target wants that is
    /// not the app's, or the release of one that went down raw.
    fn raw(&mut self, press: &Press, wants: bool) -> Option<Event> {
        let code = press.code.clone()?;
        if !press.down {
            let at = self.held.iter().position(|c| *c == code)?;
            self.held.remove(at);
            return Some(self.raw_event(code, &press.key, false, false));
        }
        let paste = pastes(&press.key, self.modifiers);
        let app = matches!(press.key, WKey::Named(NamedKey::Escape | NamedKey::Tab));
        if !wants || press.synthetic || self.claimed || paste || app {
            return None;
        }
        Some(self.raw_down(code, press))
    }

    /// Esc for a scene that wants it raw: the press as it is and no more, and
    /// nothing of one still down after the scene took it back. None where it
    /// means what Esc means.
    fn escape(&mut self, press: &Press, wants: bool) -> Option<Vec<Event>> {
        if !press.down || self.claimed || !press.escape() {
            return None;
        }
        if wants && !press.synthetic {
            return Some(vec![self.raw_down(ESCAPE.into(), press)]);
        }
        self.held.iter().any(|c| c == ESCAPE).then(Vec::new)
    }

    /// A key going down raw, which is to come up again.
    fn raw_down(&mut self, code: String, press: &Press) -> Event {
        if !self.held.contains(&code) {
            self.held.push(code.clone());
        }
        self.raw_event(code, &press.key, true, press.repeat)
    }

    fn raw_event(&self, code: String, key: &WKey, down: bool, repeat: bool) -> Event {
        let m = self.modifiers;
        let bits = [
            (m.shift_key(), modifiers::SHIFT),
            (m.control_key(), modifiers::CONTROL),
            (m.alt_key(), modifiers::ALT),
            (m.super_key(), modifiers::META),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .fold(0, |all, (_, bit)| all | bit);
        Event::Raw(RawKey {
            code,
            key: typed(key),
            down,
            repeat,
            modifiers: bits,
        })
    }

    /// Every key still down raw comes up.
    fn release_all(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.held)
            .into_iter()
            .map(|code| self.raw_event(code, &WKey::Dead(None), false, false))
            .collect()
    }

    fn route_one(&mut self, event: WindowEvent, scale: f64, hears: Option<Hears>) -> Option<Event> {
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
                && let Some(code) = &code
                && self.lets_go(code)
            {
                return Some(Event::Key(Key::Talk(false)));
            }
            if key.state.is_pressed()
                && !*is_synthetic
                && !self.composing
                && let Some(hears) = hears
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
                let chat = match hears {
                    Hears::App(chat) => chat,
                    Hears::Page {
                        keys,
                        talks,
                        typing,
                    } => {
                        if self.talk_repeats(&chord) {
                            return None;
                        }
                        let taken = self.behind_page(keys, talks, typing, &chord, key.repeat);
                        if taken.is_some() {
                            return taken;
                        }
                        // A held Space presses a button once here too.
                        let space = key.logical_key == WKey::Named(NamedKey::Space);
                        if key.repeat && space && !typing {
                            return None;
                        }
                        return self.translate(event, scale);
                    }
                };
                if !key.repeat && chat.record_key(&chord) {
                    self.claimed = true;
                    return Some(Event::Key(Key::Talk(false)));
                }
                if chat.rail_key_focus() && !m.control_key() && !m.alt_key() && !m.super_key() {
                    match key.logical_key {
                        WKey::Named(NamedKey::Space) => {
                            return (!key.repeat).then(|| Event::Text(" ".into()));
                        }
                        WKey::Named(NamedKey::Enter) if key.repeat => return None,
                        WKey::Named(
                            NamedKey::Enter
                            | NamedKey::ArrowUp
                            | NamedKey::ArrowDown
                            | NamedKey::Escape,
                        ) => return self.translate(event, scale),
                        _ => {}
                    }
                }
                if self.talk_repeats(&chord) {
                    return None;
                }
                if let Some(v) = chat.voice.as_ref() {
                    let talks = v.current.is_some()
                        && v.push_to_talk()
                        && !chat.block_talk()
                        && !(chord.single() && chat.typing());
                    let taken = self.call_takes(&v.keys, talks, &chord, key.repeat);
                    if taken.is_some() {
                        return taken;
                    }
                }
                // A held Space presses a button once, as in a browser.
                if key.repeat && key.logical_key == WKey::Named(NamedKey::Space) && !chat.typing() {
                    return None;
                }
                // Files copied in a file manager and copied pictures paste
                // as files, as the web's field takes `clipboardData.files`;
                // anything else pastes as text.
                if pastes(&key.logical_key, m) && !key.repeat && self.takes_clip(chat) {
                    return None;
                }
            }
        }
        self.translate(event, scale)
    }
    /// Whether a key coming up lets the held talk key go: its own by the code
    /// alone, since the modifiers may have changed by then, or a modifier it
    /// is held with. Whoever hears the window's keys by now, the call is told.
    fn lets_go(&mut self, code: &str) -> bool {
        self.talk.take_if(|talk| releases(talk, code)).is_some()
    }
    /// The held talk key repeating: still its own, and nothing new.
    fn talk_repeats(&mut self, chord: &Chord) -> bool {
        let held = self.talk.as_ref().is_some_and(|t| t.code == chord.code);
        self.claimed |= held;
        held
    }
    /// What a press means for the call, if it is one of its shortcuts. A talk
    /// key that may not act now (`talks`) is an ordinary key: typing is never
    /// swallowed.
    fn call_takes(
        &mut self,
        keys: &Bindings,
        talks: bool,
        chord: &Chord,
        repeat: bool,
    ) -> Option<Event> {
        let action = shortcut(keys, chord).filter(|_| !repeat)?;
        if action == Key::Talk(true) {
            if !talks {
                return None;
            }
            self.talk = Some(chord.clone());
        }
        self.claimed = true;
        Some(Event::Key(action))
    }
    /// The same for a call behind a page, which leaves it the talk key and
    /// the two mutes and keeps the rest.
    fn behind_page(
        &mut self,
        keys: &Bindings,
        talks: bool,
        typing: bool,
        chord: &Chord,
        repeat: bool,
    ) -> Option<Event> {
        keys.action(chord).and_then(Which::of)?;
        self.call_takes(keys, talks && !(chord.single() && typing), chord, repeat)
    }
    /// A wheel's notches ease, a touchpad's pixels scroll at once. What goes
    /// to the side more than along goes there alone, as a wheel does while
    /// Shift is held; macOS turns that one itself. A notch goes as far as
    /// `wheel_notch` in the client says.
    fn wheel(
        &mut self,
        delta: MouseScrollDelta,
        scale: f64,
        (lines, characters): (Option<u32>, u32),
    ) -> Option<Event> {
        let notch = matches!(delta, MouseScrollDelta::LineDelta(..));
        let (mut x, mut y) = across(delta, scale);
        if notch {
            x *= f64::from(characters) / 3.;
            y *= f64::from(lines.unwrap_or(3)) / 3.;
        }
        let aside = x.abs() > y.abs() || self.modifiers.shift_key() && x == 0.;
        if notch && !aside && lines.is_none() {
            // Only the scene knows how high its lists are.
            return (y != 0.).then_some(Event::WheelPage(-y / PIXELS_PER_LINE));
        }
        let (left, by) = match (aside, notch) {
            (true, _) => (&mut self.aside, if x == 0. { y } else { x }),
            (_, true) => (&mut self.notches, y),
            _ => (&mut self.remainder, y),
        };
        *left -= by;
        let whole = *left as i64;
        *left -= whole as f64;
        (whole != 0).then_some(match (aside, notch) {
            (true, true) => Event::WheelAside(whole),
            (true, _) => Event::Aside(whole),
            (_, true) => Event::Wheel(whole),
            _ => Event::Scroll(whole),
        })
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
                return self.wheel(delta, scale, wheel_notch());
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
                let command = command(self.modifiers);
                match event.logical_key {
                    ref key if pastes(key, self.modifiers) => {
                        return (!event.repeat).then(clipboard_words).flatten();
                    }
                    WKey::Character(ref key) if command && !self.modifiers.alt_key() => {
                        Event::Key(match key.to_ascii_lowercase().as_str() {
                            "a" => Key::SelectAll,
                            "f" => Key::Find,
                            "c" => Key::Copy,
                            "x" => Key::Cut,
                            "z" if self.modifiers.shift_key() => Key::Redo,
                            "z" => Key::Undo,
                            "y" if cfg!(not(target_os = "macos")) => Key::Redo,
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
                    WKey::Named(ContextMenu) => Event::Key(Key::Menu),
                    WKey::Named(F10) if self.modifiers.shift_key() => Event::Key(Key::Menu),
                    WKey::Named(Tab) => Event::Tab {
                        reverse: self.modifiers.shift_key(),
                    },
                    WKey::Named(Enter) => Event::Key(Key::Enter),
                    WKey::Named(
                        key @ (Backspace | Delete | Insert | ArrowLeft | ArrowRight | ArrowUp
                        | ArrowDown | Home | End),
                    ) => match field_key(System::HERE, key, self.modifiers)? {
                        (key, true) => Event::Extend(key),
                        (key, false) => Event::Key(key),
                    },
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
    fn f11_is_the_windows_unless_a_shortcut_took_it() {
        let press = |down, repeat| Press {
            code: Some("F11".into()),
            key: WKey::Named(NamedKey::F11),
            down,
            repeat,
            synthetic: false,
        };
        let mut input = Input::default();
        assert!(input.window_key(&press(true, false)));
        assert!(std::mem::take(&mut input.full));
        // Held down it asks for nothing more, and no page hears of it.
        assert!(input.window_key(&press(true, true)) && !input.full);
        assert!(!input.window_key(&press(false, false)));
        input.claimed = true;
        assert!(!input.window_key(&press(true, false)));
        input.claimed = false;
        input.modifiers = ModifiersState::SHIFT;
        assert!(!input.window_key(&press(true, false)) && !input.full);
    }

    /// What a key is on Linux, on Windows and on macOS, `+` where it selects.
    #[test]
    fn each_system_has_its_own_keys_in_a_field() {
        use NamedKey::*;
        const NONE: ModifiersState = ModifiersState::empty();
        const SHIFT: ModifiersState = ModifiersState::SHIFT;
        const CTRL: ModifiersState = ModifiersState::CONTROL;
        const ALT: ModifiersState = ModifiersState::ALT;
        const META: ModifiersState = ModifiersState::SUPER;
        let table = [
            (NONE, ArrowLeft, ["Left"; 3]),
            (SHIFT, ArrowRight, ["+Right"; 3]),
            (SHIFT, Home, ["+Home"; 3]),
            (NONE, End, ["End"; 3]),
            (CTRL, ArrowLeft, ["WordLeft", "WordLeft", "Left"]),
            (CTRL, ArrowRight, ["WordRight", "WordRight", "Right"]),
            (
                CTRL | SHIFT,
                ArrowRight,
                ["+WordRight", "+WordRight", "+Right"],
            ),
            (CTRL, ArrowUp, ["ParagraphUp", "ParagraphUp", "Up"]),
            (
                CTRL | SHIFT,
                ArrowDown,
                ["+ParagraphDown", "+ParagraphDown", "+Down"],
            ),
            (CTRL, Home, ["Top", "Top", "Home"]),
            (CTRL | SHIFT, End, ["+Bottom", "+Bottom", "+End"]),
            (NONE, Backspace, ["Backspace"; 3]),
            (SHIFT, Backspace, ["Backspace"; 3]),
            (CTRL, Backspace, ["EraseWord", "EraseWord", "Backspace"]),
            (CTRL | SHIFT, Backspace, ["EraseLine", "", "Backspace"]),
            (CTRL, Delete, ["DeleteWord", "DeleteWord", "Delete"]),
            (CTRL | SHIFT, Delete, ["", "", "Delete"]),
            (SHIFT, Delete, ["Cut"; 3]),
            (CTRL, Insert, ["Copy"; 3]),
            (NONE, Insert, [""; 3]),
            (ALT, Backspace, ["Backspace", "Undo", "EraseWord"]),
            (ALT | SHIFT, Backspace, ["Backspace", "Redo", "EraseWord"]),
            (ALT, ArrowLeft, ["Left", "Left", "WordLeft"]),
            (ALT, Delete, ["Delete", "Delete", "DeleteWord"]),
            (META, ArrowLeft, ["Left", "Left", "Home"]),
            (META | SHIFT, ArrowUp, ["+Up", "+Up", "+Top"]),
            (META, Backspace, ["Backspace", "Backspace", "EraseLine"]),
            // AltGr is both on Windows, and types.
            (CTRL | ALT, ArrowLeft, ["Left"; 3]),
        ];
        let systems = [System::Linux, System::Windows, System::Mac];
        for (held, key, wants) in table {
            for (system, want) in systems.into_iter().zip(wants) {
                let got = match field_key(system, key, held) {
                    Some((Key::Far(far), extends)) => (format!("{far:?}"), extends),
                    Some((key, extends)) => (format!("{key:?}"), extends),
                    None => Default::default(),
                };
                let got = if got.1 { "+" } else { "" }.to_owned() + &got.0;
                assert_eq!(got, want, "{key:?} with {held:?} on {system:?}");
            }
        }
    }

    #[test]
    fn a_notch_goes_as_far_as_windows_is_set_to() {
        let mut input = Input::default();
        let mut turn = |x, y, set| input.wheel(MouseScrollDelta::LineDelta(x, y), 1., set);
        let usual = PIXELS_PER_LINE as i64;
        let six = turn(0., -1., (Some(6), 3));
        assert!(matches!(six, Some(Event::Wheel(by)) if by == 2 * usual));
        let one = turn(0., -1., (Some(1), 3));
        assert!(matches!(one, Some(Event::Wheel(by)) if by == usual / 3));
        assert!(turn(0., -1., (Some(0), 3)).is_none());
        // One screen at a time, but to the side by characters.
        let half = turn(0., 0.5, (None, 3));
        assert!(matches!(half, Some(Event::WheelPage(by)) if by == -0.5));
        let aside = turn(-1., 0., (None, 6));
        assert!(matches!(aside, Some(Event::WheelAside(by)) if by == 2 * usual));
    }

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
        // A wheel's notch is a whole step of pixels whatever the scale.
        let notch = WindowEvent::MouseWheel {
            device_id,
            delta: MouseScrollDelta::LineDelta(0., -1.),
            phase: TouchPhase::Moved,
        };
        let step = PIXELS_PER_LINE as i64;
        assert!(matches!(input.translate(notch, 2.), Some(Event::Wheel(d)) if d == step));
        let half = WindowEvent::MouseWheel {
            device_id,
            delta: MouseScrollDelta::LineDelta(0., 0.5),
            phase: TouchPhase::Moved,
        };
        assert!(matches!(input.translate(half, 1.), Some(Event::Wheel(d)) if d == -step / 2));
        // To the side it goes by itself, and so does a notch under Shift.
        let turn = |x, y| WindowEvent::MouseWheel {
            device_id,
            delta: MouseScrollDelta::LineDelta(x, y),
            phase: TouchPhase::Moved,
        };
        let aside = |event| match event {
            Some(Event::WheelAside(by)) => by,
            _ => 0,
        };
        assert_eq!(aside(input.translate(turn(-1., 0.), 1.)), step);
        assert_eq!(aside(input.translate(turn(0., -1.), 1.)), 0);
        input.modifiers = ModifiersState::SHIFT;
        assert_eq!(aside(input.translate(turn(0., -1.), 1.)), step);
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

    fn press(code: &str, key: WKey, down: bool) -> Press {
        Press {
            code: Some(code.into()),
            key,
            down,
            repeat: false,
            synthetic: false,
        }
    }

    fn raw(event: Option<Event>) -> Option<RawKey> {
        match event {
            Some(Event::Raw(key)) => Some(key),
            None => None,
            other => panic!("not a raw key: {other:?}"),
        }
    }

    #[test]
    fn held_keys_go_raw_and_come_up_once() {
        let mut input = Input::default();
        let w = || WKey::Character("w".into());
        let down = raw(input.raw(&press("KeyW", w(), true), true)).unwrap();
        assert_eq!(
            down,
            RawKey {
                code: "KeyW".into(),
                key: Some("w".into()),
                down: true,
                repeat: false,
                modifiers: 0,
            }
        );
        let again = Press {
            repeat: true,
            ..press("KeyW", w(), true)
        };
        assert!(raw(input.raw(&again, true)).unwrap().repeat);
        assert_eq!(input.held, ["KeyW"]);
        // The release goes raw even when the target no longer wants keys,
        // and only once.
        let up = raw(input.raw(&press("KeyW", w(), false), false)).unwrap();
        assert!(!up.down && up.code == "KeyW");
        assert!(input.raw(&press("KeyW", w(), false), true).is_none());
        // A key that went down elsewhere does not come up raw.
        assert!(input.raw(&press("KeyQ", w(), false), true).is_none());
    }

    #[test]
    fn the_app_keeps_its_own_keys() {
        let mut input = Input::default();
        let a = || WKey::Character("a".into());
        assert!(input.raw(&press("KeyA", a(), true), false).is_none());
        for named in [NamedKey::Escape, NamedKey::Tab] {
            assert!(
                input
                    .raw(&press("Escape", WKey::Named(named), true), true)
                    .is_none()
            );
        }
        let synthetic = Press {
            synthetic: true,
            ..press("KeyA", a(), true)
        };
        assert!(input.raw(&synthetic, true).is_none());
        input.claimed = true;
        assert!(input.raw(&press("KeyA", a(), true), true).is_none());
        input.claimed = false;
        // Paste stays the app's: it hands the page the system's text.
        input.modifiers = if cfg!(target_os = "macos") {
            ModifiersState::SUPER
        } else {
            ModifiersState::CONTROL
        };
        let paste = press("KeyV", WKey::Character("v".into()), true);
        assert!(input.raw(&paste, true).is_none());
        assert!(input.held.is_empty());
        assert!(input.pastes_into(&paste, true) && !input.pastes_into(&paste, false));
        let held = Press {
            repeat: true,
            ..press("KeyV", WKey::Character("v".into()), true)
        };
        assert!(!input.pastes_into(&held, true));
        // Other chords go raw with their modifiers.
        input.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
        let chord = raw(input.raw(&press("KeyS", a(), true), true)).unwrap();
        assert_eq!(chord.modifiers, modifiers::CONTROL | modifiers::SHIFT);
    }

    /// While it is the activity's, a press goes to it alone; held on past
    /// the end of that, it closes nothing until it is pressed anew.
    #[test]
    fn escape_goes_raw_only_where_the_scene_wants_it() {
        let mut input = Input::default();
        let esc = |down, repeat| Press {
            repeat,
            ..press("Escape", WKey::Named(NamedKey::Escape), down)
        };
        let goes = |input: &mut Input, press: &Press, wants| {
            let out = input.escape(press, wants)?;
            Some(out.into_iter().map(|e| raw(Some(e)).unwrap()).collect())
        };
        assert_eq!(goes(&mut input, &esc(true, false), false), None);
        let one: Vec<RawKey> = goes(&mut input, &esc(true, false), true).unwrap();
        assert!(matches!(&one[..], [k] if k.down && !k.repeat && k.code == "Escape"));
        assert!(goes(&mut input, &esc(true, true), true).unwrap()[0].repeat);
        assert_eq!(goes(&mut input, &esc(true, true), false), Some(Vec::new()));
        assert!(!raw(input.raw(&esc(false, false), false)).unwrap().down);
        assert_eq!(goes(&mut input, &esc(true, false), false), None);
        // The call's own key, one the system made up, and Esc on another key.
        input.claimed = true;
        assert_eq!(goes(&mut input, &esc(true, false), true), None);
        input.claimed = false;
        let made = Press {
            synthetic: true,
            ..esc(true, false)
        };
        assert_eq!(goes(&mut input, &made, true), None);
        let moved = press("CapsLock", WKey::Named(NamedKey::Escape), true);
        assert_eq!(goes(&mut input, &moved, true), None);
        assert!(input.held.is_empty());
    }

    #[test]
    fn losing_the_window_lets_every_held_key_go() {
        let mut input = Input::default();
        for code in ["KeyW", "ShiftLeft"] {
            input.raw(&press(code, WKey::Character("w".into()), true), true);
        }
        let out = input.route(WindowEvent::Focused(false), 1., None);
        let ups: Vec<_> = out
            .iter()
            .filter_map(|e| match e {
                Event::Raw(k) if !k.down => Some(k.code.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(ups, ["KeyW", "ShiftLeft"]);
        assert!(matches!(out.last(), Some(Event::Blur)));
        assert!(input.held.is_empty());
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

#[cfg(test)]
fn chord(code: &str, held: bool) -> Chord {
    Chord {
        code: code.into(),
        ctrl: held,
        alt: false,
        shift: held,
        meta: false,
    }
}
#[cfg(test)]
fn key(event: Option<Event>) -> Option<Key> {
    match event {
        Some(Event::Key(key)) => Some(key),
        None => None,
        other => panic!("not a key of the call: {other:?}"),
    }
}

#[test]
fn the_apps_own_window_gives_the_call_every_shortcut_once() {
    let mut keys = Bindings::default();
    keys.assign(TALK, Some(chord("KeyV", false))).unwrap();
    let [mute, deafen] = [0, 1].map(|i| keys.0[i].clone().unwrap());
    let shortcuts = [
        (mute, Key::VoiceCommand(0)),
        (deafen, Key::VoiceCommand(1)),
        (chord("KeyX", true), Key::VoiceStopVideo),
        (chord("KeyU", true), Key::VoicePanel),
    ];
    // A mute asks nothing of whether the talk key may act.
    for talks in [false, true] {
        for (chord, action) in &shortcuts {
            let mut input = Input::default();
            let taken = input.call_takes(&keys, talks, chord, false);
            assert!(key(taken) == Some(*action) && input.claimed && input.talk.is_none());
            let mut input = Input::default();
            assert!(input.call_takes(&keys, talks, chord, true).is_none() && !input.claimed);
        }
    }
    // The talk key where it may not act, or held since before it could, is
    // an ordinary key. Else it is held until it comes up, and repeats nothing.
    let talk = chord("KeyV", false);
    let mut input = Input::default();
    for (talks, repeat) in [(false, false), (true, true)] {
        assert!(input.call_takes(&keys, talks, &talk, repeat).is_none());
        assert!(!input.claimed && input.talk.is_none() && !input.talk_repeats(&talk));
    }
    let taken = input.call_takes(&keys, true, &talk, false);
    assert!(key(taken) == Some(Key::Talk(true)) && std::mem::take(&mut input.claimed));
    assert!(input.talk_repeats(&talk) && input.claimed);
    assert!(!input.lets_go("KeyB") && input.lets_go("KeyV") && !input.lets_go("KeyV"));
    assert!(!input.talk_repeats(&talk));
}

#[test]
fn a_page_over_a_call_leaves_it_the_talk_key_and_the_mutes() {
    let (camera, talk) = (chord("KeyG", true), chord("KeyV", false));
    let mut keys = Bindings::default();
    keys.assign(2, Some(camera.clone())).unwrap();
    keys.assign(TALK, Some(talk.clone())).unwrap();
    let mute = keys.0[0].clone().unwrap();
    let mut input = Input::default();
    for typing in [false, true] {
        let taken = input.behind_page(&keys, false, typing, &mute, false);
        assert_eq!(key(taken), Some(Key::VoiceCommand(0)));
        assert!(std::mem::take(&mut input.claimed));
    }
    // Repeated it mutes no more, and the camera and the keys of the call's
    // room do nothing there.
    let mut left = |chord, repeat| {
        let taken = input.behind_page(&keys, true, false, chord, repeat);
        taken.is_none() && !input.claimed
    };
    assert!(left(&mute, true));
    for other in [&camera, &chord("KeyX", true), &chord("KeyA", false)] {
        assert!(left(other, false));
    }
    // The talk key talks in push to talk alone, and types in a field.
    for (talks, typing) in [(false, false), (true, true)] {
        let taken = input.behind_page(&keys, talks, typing, &talk, false);
        assert!(taken.is_none() && input.talk.is_none());
    }
    let taken = input.behind_page(&keys, true, false, &talk, false);
    assert_eq!(key(taken), Some(Key::Talk(true)));
    assert_eq!(input.talk, Some(talk));
}

/// Held as a page opens over the app, as it goes, or as the call's own window
/// closes under it: the microphone shuts every time.
#[test]
fn a_talk_key_held_as_a_page_comes_or_goes_is_let_go() {
    use stellarr_client::voice::fixture;
    let mut chat = ChatScene::new(1280, 800, 12);
    let mut call = fixture();
    call.select(Some(0));
    call.toggle_talk_mode();
    let talk = chord("KeyV", true);
    call.keys.assign(TALK, Some(talk.clone())).unwrap();
    let keys = call.keys.clone();
    chat.voice = Some(call);
    let held = |chat: &ChatScene| chat.voice.as_ref().unwrap().held;
    let mut now = 1;
    // What the window's keys are for as it goes down, then as it comes up.
    for (down, up) in [(false, true), (true, false), (true, true), (false, false)] {
        // By its own key, by a modifier it is held with, and by the window
        // losing the keyboard.
        for way in 0..3 {
            let mut input = Input::default();
            let mut tell = |chat: &mut ChatScene, page: bool, event: Event| {
                now += 1;
                if page {
                    chat.invite_call_key(&event);
                } else {
                    chat.event(event, now);
                }
            };
            let pressed = match down {
                true => input.behind_page(&keys, true, false, &talk, false),
                false => input.call_takes(&keys, true, &talk, false),
            };
            tell(&mut chat, down, pressed.unwrap());
            assert!(held(&chat));
            // Its repeats go to nobody, in a field of either as well.
            assert!(input.talk_repeats(&talk));
            let hears = match up {
                true => Hears::Page {
                    keys: &keys,
                    talks: true,
                    typing: true,
                },
                false => Hears::App(&mut chat),
            };
            let events = match way {
                0 if input.lets_go("KeyV") => vec![Event::Key(Key::Talk(false))],
                0 => vec![],
                1 => {
                    let none = ModifiersState::empty().into();
                    input.route(WindowEvent::ModifiersChanged(none), 1., Some(hears))
                }
                _ => input.route(WindowEvent::Focused(false), 1., Some(hears)),
            };
            for event in events {
                tell(&mut chat, up, event)
            }
            assert!(!held(&chat), "down {down}, up {up}, way {way}");
            assert!(input.talk.is_none());
        }
    }
    // The call's own window goes before the key comes up.
    let mut input = Input::default();
    let v = chat.voice.as_mut().unwrap();
    v.talk(true);
    // Held elsewhere, the talk is not that window's to end.
    input.gone(Some(&mut *v));
    assert!(v.held);
    input.call_takes(&keys, true, &talk, false);
    input.gone(Some(&mut *v));
    assert!(!v.held);
}
