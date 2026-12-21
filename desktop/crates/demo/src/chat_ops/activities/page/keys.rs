//! The app's keys and text as CEF takes them. A key goes down and comes up
//! again at once, since the app hears only presses; one that types a
//! character has it in between. CEF wants the Windows virtual key code on
//! every system, and the key's place on the keyboard as the system's own
//! code (an X11 key code on Linux, a scan code with its flags on Windows),
//! from which the page gets `code`. Places are those of a US keyboard.
use stellarr_engine::wire::{Key as Press, KeyKind, ToHelper, modifiers};
use stellarr_ui::input::{Cursor, Key};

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

/// The key's own code for this system, going down or coming up.
fn native(code: Code, up: bool) -> i32 {
    if cfg!(windows) {
        // A WM_KEYDOWN's lParam: one press, the scan code, whether the key
        // is extended, and on release the previous state and transition.
        let mut param = 1 | (u32::from(code.scan) << 16) | (u32::from(code.extended) << 24);
        if up {
            param |= 0xc000_0000;
        }
        param as i32
    } else {
        i32::from(code.x11)
    }
}

/// A press: down, the character it types if any, and up.
pub(super) fn press(code: Code, modifiers: u32, character: Option<u16>) -> Vec<ToHelper> {
    let c = character.unwrap_or(0);
    let key = |kind, value, up| {
        ToHelper::Key(Press {
            kind,
            code: value,
            native: native(code, up),
            character: c,
            unmodified: c,
            modifiers,
        })
    };
    let vk = i32::from(code.vk);
    let mut out = vec![key(KeyKind::Down, vk, false)];
    if character.is_some() {
        out.push(key(KeyKind::Char, i32::from(c), false));
    }
    out.push(key(KeyKind::Up, vk, true));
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
    let plain = |vk, x11, scan, extended| Some(press(code(vk, x11, scan, extended), shift, None));
    let chord = |c: char, more: u32| Some(press(of(c)?, command() | more, None));
    match key {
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
        Key::Find => chord('f', 0),
        Key::Bold => chord('b', 0),
        Key::Italic => chord('i', 0),
        Key::Strike => chord('s', modifiers::SHIFT),
        Key::Code => chord('e', 0),
        Key::Escape
        | Key::Talk(_)
        | Key::VoiceMute
        | Key::VoiceDeafen
        | Key::VoiceLeave
        | Key::VoiceStopVideo
        | Key::VoicePanel
        | Key::VoiceCommand(_) => None,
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
}
