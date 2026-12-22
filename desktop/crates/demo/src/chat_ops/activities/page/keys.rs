//! The app's keys and text as CEF takes them. CEF wants the Windows virtual
//! key code on every system, and the key's place on the keyboard as the
//! system's own code, from which the page gets `code`: an X11 key code on
//! Linux, the scan code on Windows with 0xe000 for an extended key, as
//! Chromium reads it there, and on macOS the key's USB code (`usb`).
//!
//! A page that has the keyboard gets every key as it is (`raw`): down when
//! it goes down, up when it comes up, with its place from the physical key,
//! so keys held in a game stay held and `code` is right on any layout. What
//! a press types follows as a character (`typed`).
//!
//! Before that, or for keys the app sends itself (Tab), a key goes down and
//! comes up again at once; one that types a character has it in between.
//! Those places are a US keyboard's.
use stellarr_engine::wire::{Key as Press, KeyKind, ToHelper, modifiers};
use stellarr_ui::input::{Cursor, Key, RawKey, modifiers as raw_modifiers};

mod usb;

#[derive(Clone, Copy)]
pub(super) struct Code {
    vk: u8,
    x11: u8,
    scan: u8,
    extended: bool,
}

const fn code(vk: u8, x11: u8, scan: u8, extended: bool) -> Code {
    Code {
        vk,
        x11,
        scan,
        extended,
    }
}

pub(super) const TAB: Code = code(0x09, 23, 0x0f, false);
const ENTER: Code = code(0x0d, 36, 0x1c, false);
const SPACE: Code = code(0x20, 65, 0x39, false);
/// a to z.
const LETTER_X11: [u8; 26] = [
    38, 56, 54, 40, 26, 41, 42, 43, 31, 44, 45, 46, 58, 57, 32, 33, 24, 27, 39, 28, 30, 55, 25, 53,
    29, 52,
];
const LETTER_SCAN: [u8; 26] = [
    0x1e, 0x30, 0x2e, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18, 0x19,
    0x10, 0x13, 0x1f, 0x14, 0x16, 0x2f, 0x11, 0x2d, 0x15, 0x2c,
];

/// The key of a letter or digit, by the character it types unshifted.
fn of(c: char) -> Option<Code> {
    match c {
        'a'..='z' => {
            let i = c as usize - 'a' as usize;
            Some(code(
                c.to_ascii_uppercase() as u8,
                LETTER_X11[i],
                LETTER_SCAN[i],
                false,
            ))
        }
        // 1 to 9 sit before 0 on the keyboard.
        '0'..='9' => {
            let place = (c as u8 - b'0' + 9) % 10;
            Some(code(c as u8, 10 + place, 2 + place, false))
        }
        ' ' => Some(SPACE),
        _ => None,
    }
}

/// The key's own code for this system, the same going down, repeating and
/// coming up; the repeat travels in the modifiers.
fn native(code: Code) -> i32 {
    if cfg!(windows) {
        i32::from(code.scan) | if code.extended { 0xe000 } else { 0 }
    } else if cfg!(target_os = "macos") {
        usb::code(code.x11 - 8)
    } else {
        i32::from(code.x11)
    }
}

/// A press: down, the character it types if any, and up.
pub(super) fn press(code: Code, modifiers: u32, character: Option<u16>) -> Vec<ToHelper> {
    let c = character.unwrap_or(0);
    let key = |kind, value| {
        ToHelper::Key(Press {
            kind,
            code: value,
            native: native(code),
            character: c,
            unmodified: c,
            modifiers,
        })
    };
    let vk = i32::from(code.vk);
    let mut out = vec![key(KeyKind::Down, vk)];
    if character.is_some() {
        out.push(key(KeyKind::Char, i32::from(c)));
    }
    out.push(key(KeyKind::Up, vk));
    out
}

/// The modifier of the platform's shortcuts.
fn command() -> u32 {
    if cfg!(target_os = "macos") {
        modifiers::COMMAND
    } else {
        modifiers::CONTROL
    }
}

/// A key of the app's, with Shift when it extends a selection. None for
/// keys that are the app's own: Esc, and the call's.
pub(super) fn key(key: Key, extend: bool) -> Option<Vec<ToHelper>> {
    let shift = if extend { modifiers::SHIFT } else { 0 };
    // The page has fields of its own, with the system's keys in them.
    let held = shift
        | if matches!(key, Key::Far(_)) {
            command()
        } else {
            0
        };
    let plain = |vk, x11, scan, extended| Some(press(code(vk, x11, scan, extended), held, None));
    let chord = |c: char, more: u32| Some(press(of(c)?, command() | more, None));
    match key.near() {
        Key::Enter => Some(press(ENTER, shift, Some(13))),
        Key::Submit => Some(press(ENTER, command(), None)),
        Key::Backspace => plain(0x08, 22, 0x0e, false),
        Key::Delete => plain(0x2e, 119, 0x53, true),
        Key::Left => plain(0x25, 113, 0x4b, true),
        Key::Up => plain(0x26, 111, 0x48, true),
        Key::Right => plain(0x27, 114, 0x4d, true),
        Key::Down => plain(0x28, 116, 0x50, true),
        Key::Home => plain(0x24, 110, 0x47, true),
        Key::End => plain(0x23, 115, 0x4f, true),
        Key::PageUp => plain(0x21, 112, 0x49, true),
        Key::PageDown => plain(0x22, 117, 0x51, true),
        Key::Menu => plain(0x5d, 135, 0x5d, true),
        Key::SelectAll => chord('a', 0),
        Key::Copy => chord('c', 0),
        Key::Cut => chord('x', 0),
        Key::Undo => chord('z', 0),
        Key::Redo => chord('z', modifiers::SHIFT),
        Key::Find => chord('f', 0),
        Key::Bold => chord('b', 0),
        Key::Italic => chord('i', 0),
        Key::Strike => chord('s', modifiers::SHIFT),
        Key::Code => chord('e', 0),
        Key::Escape
        | Key::Talk(_)
        | Key::VoiceLeave
        | Key::VoiceStopVideo
        | Key::VoicePanel
        | Key::VoiceCommand(_)
        | Key::Far(_) => None,
    }
}

/// Text the app hears. One typed character is a key press, so a page that
/// listens for keys hears it; more at once, or what an input method was
/// composing, goes in whole, as pasted or composed text does.
pub(super) fn text(text: &str, composing: bool) -> Vec<ToHelper> {
    let mut chars = text.chars();
    let (Some(c), None, false) = (chars.next(), chars.next(), composing) else {
        return vec![ToHelper::Commit { text: text.into() }];
    };
    if c == '\n' {
        return press(ENTER, modifiers::SHIFT, Some(13));
    }
    let shift = if c.is_ascii_uppercase() {
        modifiers::SHIFT
    } else {
        0
    };
    if let Some(code) = of(c.to_ascii_lowercase()) {
        return press(code, shift, Some(c as u16));
    }
    let mut units = [0u16; 2];
    c.encode_utf16(&mut units)
        .iter()
        .map(|unit| {
            ToHelper::Key(Press {
                kind: KeyKind::Char,
                code: i32::from(*unit),
                native: 0,
                character: *unit,
                unmodified: *unit,
                modifiers: 0,
            })
        })
        .collect()
}

/// Where a key sits, by the web's `code`: its Windows virtual key code as a
/// US keyboard has it, its Linux input code (the X11 key code less 8), and
/// its scan code, with whether that is an extended one.
const PLACES: &[(&str, u8, u16, u8, bool)] = &[
    ("Escape", 0x1b, 1, 0x01, false),
    ("Digit1", b'1', 2, 0x02, false),
    ("Digit2", b'2', 3, 0x03, false),
    ("Digit3", b'3', 4, 0x04, false),
    ("Digit4", b'4', 5, 0x05, false),
    ("Digit5", b'5', 6, 0x06, false),
    ("Digit6", b'6', 7, 0x07, false),
    ("Digit7", b'7', 8, 0x08, false),
    ("Digit8", b'8', 9, 0x09, false),
    ("Digit9", b'9', 10, 0x0a, false),
    ("Digit0", b'0', 11, 0x0b, false),
    ("Minus", 0xbd, 12, 0x0c, false),
    ("Equal", 0xbb, 13, 0x0d, false),
    ("Backspace", 0x08, 14, 0x0e, false),
    ("Tab", 0x09, 15, 0x0f, false),
    ("KeyQ", b'Q', 16, 0x10, false),
    ("KeyW", b'W', 17, 0x11, false),
    ("KeyE", b'E', 18, 0x12, false),
    ("KeyR", b'R', 19, 0x13, false),
    ("KeyT", b'T', 20, 0x14, false),
    ("KeyY", b'Y', 21, 0x15, false),
    ("KeyU", b'U', 22, 0x16, false),
    ("KeyI", b'I', 23, 0x17, false),
    ("KeyO", b'O', 24, 0x18, false),
    ("KeyP", b'P', 25, 0x19, false),
    ("BracketLeft", 0xdb, 26, 0x1a, false),
    ("BracketRight", 0xdd, 27, 0x1b, false),
    ("Enter", 0x0d, 28, 0x1c, false),
    ("ControlLeft", 0x11, 29, 0x1d, false),
    ("KeyA", b'A', 30, 0x1e, false),
    ("KeyS", b'S', 31, 0x1f, false),
    ("KeyD", b'D', 32, 0x20, false),
    ("KeyF", b'F', 33, 0x21, false),
    ("KeyG", b'G', 34, 0x22, false),
    ("KeyH", b'H', 35, 0x23, false),
    ("KeyJ", b'J', 36, 0x24, false),
    ("KeyK", b'K', 37, 0x25, false),
    ("KeyL", b'L', 38, 0x26, false),
    ("Semicolon", 0xba, 39, 0x27, false),
    ("Quote", 0xde, 40, 0x28, false),
    ("Backquote", 0xc0, 41, 0x29, false),
    ("ShiftLeft", 0x10, 42, 0x2a, false),
    ("Backslash", 0xdc, 43, 0x2b, false),
    ("KeyZ", b'Z', 44, 0x2c, false),
    ("KeyX", b'X', 45, 0x2d, false),
    ("KeyC", b'C', 46, 0x2e, false),
    ("KeyV", b'V', 47, 0x2f, false),
    ("KeyB", b'B', 48, 0x30, false),
    ("KeyN", b'N', 49, 0x31, false),
    ("KeyM", b'M', 50, 0x32, false),
    ("Comma", 0xbc, 51, 0x33, false),
    ("Period", 0xbe, 52, 0x34, false),
    ("Slash", 0xbf, 53, 0x35, false),
    ("ShiftRight", 0x10, 54, 0x36, false),
    ("NumpadMultiply", 0x6a, 55, 0x37, false),
    ("AltLeft", 0x12, 56, 0x38, false),
    ("Space", 0x20, 57, 0x39, false),
    ("CapsLock", 0x14, 58, 0x3a, false),
    ("F1", 0x70, 59, 0x3b, false),
    ("F2", 0x71, 60, 0x3c, false),
    ("F3", 0x72, 61, 0x3d, false),
    ("F4", 0x73, 62, 0x3e, false),
    ("F5", 0x74, 63, 0x3f, false),
    ("F6", 0x75, 64, 0x40, false),
    ("F7", 0x76, 65, 0x41, false),
    ("F8", 0x77, 66, 0x42, false),
    ("F9", 0x78, 67, 0x43, false),
    ("F10", 0x79, 68, 0x44, false),
    ("NumLock", 0x90, 69, 0x45, true),
    ("ScrollLock", 0x91, 70, 0x46, false),
    ("Numpad7", 0x67, 71, 0x47, false),
    ("Numpad8", 0x68, 72, 0x48, false),
    ("Numpad9", 0x69, 73, 0x49, false),
    ("NumpadSubtract", 0x6d, 74, 0x4a, false),
    ("Numpad4", 0x64, 75, 0x4b, false),
    ("Numpad5", 0x65, 76, 0x4c, false),
    ("Numpad6", 0x66, 77, 0x4d, false),
    ("NumpadAdd", 0x6b, 78, 0x4e, false),
    ("Numpad1", 0x61, 79, 0x4f, false),
    ("Numpad2", 0x62, 80, 0x50, false),
    ("Numpad3", 0x63, 81, 0x51, false),
    ("Numpad0", 0x60, 82, 0x52, false),
    ("NumpadDecimal", 0x6e, 83, 0x53, false),
    ("IntlBackslash", 0xe2, 86, 0x56, false),
    ("F11", 0x7a, 87, 0x57, false),
    ("F12", 0x7b, 88, 0x58, false),
    ("IntlRo", 0xc1, 89, 0x73, false),
    ("NumpadEnter", 0x0d, 96, 0x1c, true),
    ("ControlRight", 0x11, 97, 0x1d, true),
    ("NumpadDivide", 0x6f, 98, 0x35, true),
    ("PrintScreen", 0x2c, 99, 0x37, true),
    ("AltRight", 0x12, 100, 0x38, true),
    ("Home", 0x24, 102, 0x47, true),
    ("ArrowUp", 0x26, 103, 0x48, true),
    ("PageUp", 0x21, 104, 0x49, true),
    ("ArrowLeft", 0x25, 105, 0x4b, true),
    ("ArrowRight", 0x27, 106, 0x4d, true),
    ("End", 0x23, 107, 0x4f, true),
    ("ArrowDown", 0x28, 108, 0x50, true),
    ("PageDown", 0x22, 109, 0x51, true),
    ("Insert", 0x2d, 110, 0x52, true),
    ("Delete", 0x2e, 111, 0x53, true),
    ("NumpadEqual", 0xbb, 117, 0x59, false),
    ("Pause", 0x13, 119, 0x45, false),
    ("NumpadComma", 0xc2, 121, 0x7e, false),
    ("IntlYen", 0xdc, 124, 0x7d, false),
    ("MetaLeft", 0x5b, 125, 0x5b, true),
    ("MetaRight", 0x5c, 126, 0x5c, true),
    ("ContextMenu", 0x5d, 127, 0x5d, true),
    ("F13", 0x7c, 183, 0x64, false),
    ("F14", 0x7d, 184, 0x65, false),
    ("F15", 0x7e, 185, 0x66, false),
    ("F16", 0x7f, 186, 0x67, false),
    ("F17", 0x80, 187, 0x68, false),
    ("F18", 0x81, 188, 0x69, false),
    ("F19", 0x82, 189, 0x6a, false),
    ("F20", 0x83, 190, 0x6b, false),
    ("F21", 0x84, 191, 0x6c, false),
    ("F22", 0x85, 192, 0x6d, false),
    ("F23", 0x86, 193, 0x6e, false),
    ("F24", 0x87, 194, 0x76, false),
];

/// The key at a physical place, by the web's `code`.
fn place(code: &str) -> Option<Code> {
    let &(_, vk, input, scan, extended) = PLACES.iter().find(|p| p.0 == code)?;
    Some(Code {
        vk,
        x11: (input + 8).min(255) as u8,
        scan,
        extended,
    })
}

/// The one UTF-16 unit a key types, if it types exactly one.
fn unit(text: &Option<String>) -> u16 {
    let Some(text) = text else {
        return 0;
    };
    let mut units = text.encode_utf16();
    match (units.next(), units.next()) {
        (Some(unit), None) => unit,
        _ => 0,
    }
}

/// A key going down, repeating or coming up, as it is. Letters and digits
/// take their virtual key code from what they type, as Windows gives it
/// for the layout; every other key from its place. None for a key the
/// engine has no place for.
pub(super) fn raw(raw: &RawKey) -> Option<ToHelper> {
    let mut code = place(&raw.code)?;
    if raw.code.starts_with("Key") || raw.code.starts_with("Digit") {
        let typed = raw.key.as_deref().and_then(|k| {
            let mut chars = k.chars();
            chars.next().filter(|_| chars.next().is_none())
        });
        if let Some(c) = typed.filter(char::is_ascii_alphanumeric) {
            code.vk = c.to_ascii_uppercase() as u8;
        }
    }
    let bits = raw.modifiers;
    let mut flags = [
        (raw_modifiers::SHIFT, modifiers::SHIFT),
        (raw_modifiers::CONTROL, modifiers::CONTROL),
        (raw_modifiers::ALT, modifiers::ALT),
        (raw_modifiers::META, modifiers::COMMAND),
    ]
    .iter()
    .filter(|(bit, _)| bits & bit != 0)
    .fold(0, |all, (_, flag)| all | flag);
    if raw.code.ends_with("Left") && !raw.code.starts_with("Arrow") {
        flags |= modifiers::IS_LEFT;
    }
    if raw.code.ends_with("Right") && !raw.code.starts_with("Arrow") {
        flags |= modifiers::IS_RIGHT;
    }
    if raw.code.starts_with("Numpad") {
        flags |= modifiers::IS_KEY_PAD;
    }
    if raw.down && raw.repeat {
        flags |= modifiers::IS_REPEAT;
    }
    let c = unit(&raw.key);
    Some(ToHelper::Key(Press {
        kind: if raw.down { KeyKind::Down } else { KeyKind::Up },
        code: i32::from(code.vk),
        native: native(code),
        character: c,
        unmodified: c,
        modifiers: flags,
    }))
}

/// What a press typed, after its raw key went down: the character alone,
/// with Enter's for a new line. Text of more than one character, or what an
/// input method was composing, goes in whole.
pub(super) fn typed(text: &str, composing: bool) -> Vec<ToHelper> {
    let mut chars = text.chars();
    let (Some(c), None, false) = (chars.next(), chars.next(), composing) else {
        return vec![ToHelper::Commit { text: text.into() }];
    };
    if c == '\n' {
        return vec![character(13, modifiers::SHIFT)];
    }
    let mut units = [0u16; 2];
    c.encode_utf16(&mut units)
        .iter()
        .map(|unit| character(*unit, 0))
        .collect()
}

/// One UTF-16 unit typed.
pub(super) fn character(unit: u16, modifiers: u32) -> ToHelper {
    ToHelper::Key(Press {
        kind: KeyKind::Char,
        code: i32::from(unit),
        native: 0,
        character: unit,
        unmodified: unit,
        modifiers,
    })
}

/// The app's cursor for CEF's: a hand over links and buttons, a beam over
/// text; the arrow for everything else.
pub(super) fn cursor(kind: u32) -> Cursor {
    match kind {
        2 => Cursor::Pointer,
        3 | 30 => Cursor::Text,
        _ => Cursor::Default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(out: &[ToHelper]) -> Vec<(KeyKind, i32, u16, u32)> {
        out.iter()
            .map(|m| match m {
                ToHelper::Key(k) => (k.kind, k.code, k.character, k.modifiers),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn keys_go_down_type_and_come_up() {
        use KeyKind::*;
        assert_eq!(
            kinds(&text("a", false)),
            [(Down, 0x41, 97, 0), (Char, 97, 97, 0), (Up, 0x41, 97, 0)]
        );
        let shift = modifiers::SHIFT;
        assert_eq!(
            kinds(&text("W", false)),
            [
                (Down, 0x57, 87, shift),
                (Char, 87, 87, shift),
                (Up, 0x57, 87, shift)
            ]
        );
        assert_eq!(kinds(&text("7", false))[0], (Down, 0x37, 55, 0));
        assert_eq!(kinds(&text("ż", false)), [(Char, 0x17c, 0x17c, 0)]);
        assert_eq!(kinds(&text("😀", false)).len(), 2);
        assert!(matches!(&text("ab", false)[..], [ToHelper::Commit { text }] if text == "ab"));
        assert!(matches!(&text("a", true)[..], [ToHelper::Commit { text }] if text == "a"));
        assert_eq!(
            kinds(&key(Key::Left, true).unwrap()),
            [(Down, 0x25, 0, shift), (Up, 0x25, 0, shift)]
        );
        assert_eq!(
            kinds(&key(Key::Enter, false).unwrap())[1],
            (Char, 13, 13, 0)
        );
        assert!(key(Key::Escape, false).is_none() && key(Key::Talk(true), false).is_none());
        // Where a key sits: `a` and `1` as X11 and Windows know them.
        let a = of('a').unwrap();
        let one = of('1').unwrap();
        let zero = of('0').unwrap();
        assert_eq!((a.x11, a.scan, one.x11, one.scan), (38, 0x1e, 10, 0x02));
        assert_eq!((zero.x11, zero.scan), (19, 0x0b));
    }

    fn key_of(code: &str, key: Option<&str>, down: bool, repeat: bool, bits: u8) -> Press {
        let k = RawKey {
            code: code.into(),
            key: key.map(String::from),
            down,
            repeat,
            modifiers: bits,
        };
        match raw(&k) {
            Some(ToHelper::Key(k)) => k,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn raw_keys_keep_their_place_on_any_layout() {
        use KeyKind::*;
        // W held: down, the system's repeat, up.
        let w = key_of("KeyW", Some("w"), true, false, 0);
        assert_eq!(
            (w.kind, w.code, w.character, w.modifiers),
            (Down, 0x57, 119, 0)
        );
        let again = key_of("KeyW", Some("w"), true, true, 0);
        assert_eq!(again.modifiers, modifiers::IS_REPEAT);
        let up = key_of("KeyW", Some("w"), false, false, 0);
        assert_eq!((up.kind, up.modifiers), (Up, 0));
        if cfg!(target_os = "linux") {
            assert_eq!((w.native, up.native), (25, 25));
        }
        if cfg!(windows) {
            assert_eq!((w.native, again.native, up.native), (0x11, 0x11, 0x11));
        }
        if cfg!(target_os = "macos") {
            assert_eq!((w.native, up.native), (0x07_001a, 0x07_001a));
        }
        // AZERTY: `a` on Q's place is the A key there, at Q's place.
        let a = key_of("KeyQ", Some("a"), true, false, 0);
        assert_eq!(a.code, 0x41);
        if cfg!(target_os = "linux") {
            assert_eq!(a.native, 24);
        }
        if cfg!(windows) {
            assert_eq!(a.native, 0x10);
        }
        // Keys the same scan code names twice, told apart as extended, and
        // the right-hand modifiers, as Chromium reads them on Windows; and
        // each by its USB code.
        for (place, x11, scan, usb) in [
            ("ArrowDown", 116, 0xe050, 0x51),
            ("Numpad2", 88, 0x50, 0x5a),
            ("ShiftRight", 62, 0x36, 0xe5),
            ("ControlRight", 105, 0xe01d, 0xe4),
            ("AltRight", 108, 0xe038, 0xe6),
            ("NumpadEnter", 104, 0xe01c, 0x58),
            ("NumLock", 77, 0xe045, 0x53),
            ("Pause", 127, 0x45, 0x48),
            ("PrintScreen", 107, 0xe037, 0x46),
        ] {
            let key = key_of(place, None, true, false, 0);
            let usb = 0x07_0000 | usb;
            let own = if cfg!(windows) {
                scan
            } else if cfg!(target_os = "macos") {
                usb
            } else {
                x11
            };
            assert_eq!(key.native, own, "{place}");
            assert_eq!(usb::code((x11 - 8) as u8), usb, "{place}");
        }
        assert!(PLACES.iter().all(|p| usb::code(p.2 as u8) != 0));
        // A letter of another alphabet keeps the place's key code; a Polish
        // letter from AltGr carries its character.
        assert_eq!(key_of("KeyA", Some("ф"), true, false, 0).code, 0x41);
        let ogonek = key_of(
            "KeyA",
            Some("ą"),
            true,
            false,
            raw_modifiers::CONTROL | raw_modifiers::ALT,
        );
        assert_eq!((ogonek.code, ogonek.character), (0x41, 0x105));
        assert_eq!(ogonek.modifiers, modifiers::CONTROL | modifiers::ALT);
        // Sides and the number pad.
        let shift = key_of("ShiftRight", None, true, false, raw_modifiers::SHIFT);
        assert_eq!(shift.code, 0x10);
        assert_eq!(shift.modifiers, modifiers::SHIFT | modifiers::IS_RIGHT);
        assert_eq!(key_of("ArrowLeft", None, true, false, 0).modifiers, 0);
        assert_eq!(
            key_of("Numpad4", Some("4"), true, false, 0).modifiers,
            modifiers::IS_KEY_PAD
        );
        assert_eq!(key_of("Space", Some(" "), true, false, 0).code, 0x20);
        assert_eq!(
            key_of("KeyS", Some("s"), true, false, raw_modifiers::META).modifiers,
            modifiers::COMMAND
        );
        assert!(
            raw(&RawKey {
                code: "Unidentified".into(),
                key: None,
                down: true,
                repeat: false,
                modifiers: 0,
            })
            .is_none()
        );
    }

    #[test]
    fn what_a_raw_key_types_follows_it() {
        use KeyKind::*;
        assert_eq!(kinds(&typed("a", false)), [(Char, 97, 97, 0)]);
        assert_eq!(
            kinds(&typed("\n", false)),
            [(Char, 13, 13, modifiers::SHIFT)]
        );
        assert_eq!(kinds(&typed("😀", false)).len(), 2);
        assert!(matches!(&typed("ab", false)[..], [ToHelper::Commit { text }] if text == "ab"));
        assert!(matches!(&typed("ą", true)[..], [ToHelper::Commit { text }] if text == "ą"));
    }
}
