//! Keys on macOS. CEF's older call for a key builds an AppKit event there,
//! which loses repeats and takes a key that types nothing for a modifier. The
//! newer one carries what the page gets: the key's place as a USB code, which
//! the app sends as the native one, and its meaning, which is worked out here.
//!
//! What Command does in a text field comes from menus and AppKit's own key
//! bindings on a Mac, and a windowless view has neither. Such a key goes in
//! with the editing command it stands for, as Chromium's own view sends it:
//! the page gets the key first and the field changes unless the page prevents
//! it. Pasting is the app's, as everywhere.

use super::inject;
use crate::cef::{self, call, zeroed};
use serde_json::json;
use stellarr_engine::wire::{Key, KeyKind, modifiers};

/// Sends one key to the page.
///
/// # Safety
/// `host` is a live browser host and this is the UI thread.
pub(super) unsafe fn press(host: *mut cef::cef_browser_host_t, key: &Key) {
    if key.kind == KeyKind::Down
        && let Some((name, command)) = command(key)
    {
        let held = |bit, value| if key.modifiers & bit != 0 { value } else { 0 };
        inject::send(
            None,
            "Input.dispatchKeyEvent",
            json!({
                "type": "rawKeyDown",
                "modifiers": held(modifiers::COMMAND, 4) | held(modifiers::SHIFT, 8),
                "windowsVirtualKeyCode": key.code,
                "code": name,
                "key": name.strip_prefix("Key").map_or(name.into(), str::to_lowercase),
                "autoRepeat": key.modifiers & modifiers::IS_REPEAT != 0,
                "commands": [command],
            }),
        );
        return;
    }
    let mut event: cef::cef_keyboard_input_event_t = zeroed();
    event.size = std::mem::size_of::<cef::cef_keyboard_input_event_t>();
    event.type_ = match key.kind {
        KeyKind::Down => cef::CEF_KEY_EVENT_RAWKEYDOWN,
        KeyKind::Up => cef::CEF_KEY_EVENT_KEYUP,
        KeyKind::Char => cef::CEF_KEY_EVENT_CHAR,
    };
    event.modifiers = key.modifiers;
    event.dom_code = key.native as u32;
    event.dom_key = meaning(key);
    event.windows_key_code = key.code;
    event.text[0] = key.character;
    event.unmodified_text[0] = key.unmodified;
    // SAFETY: by the caller's promise; the event is lent for the call.
    unsafe { call!(host.send_keyboard_event(&event)) };
}

/// The key's name and the editing command Command makes of it.
fn command(key: &Key) -> Option<(&'static str, String)> {
    let held = modifiers::COMMAND | modifiers::CONTROL | modifiers::ALT;
    if key.modifiers & held != modifiers::COMMAND {
        return None;
    }
    let shift = key.modifiers & modifiers::SHIFT != 0;
    let (name, command) = match (key.code, shift) {
        (0x41, false) => ("KeyA", "SelectAll"),
        (0x43, false) => ("KeyC", "Copy"),
        (0x58, false) => ("KeyX", "Cut"),
        (0x5a, false) => ("KeyZ", "Undo"),
        (0x5a, true) => ("KeyZ", "Redo"),
        (0x08, _) => ("Backspace", "DeleteToBeginningOfLine"),
        (0x25, _) => ("ArrowLeft", "MoveToLeftEndOfLine"),
        (0x26, _) => ("ArrowUp", "MoveToBeginningOfDocument"),
        (0x27, _) => ("ArrowRight", "MoveToRightEndOfLine"),
        (0x28, _) => ("ArrowDown", "MoveToEndOfDocument"),
        _ => return None,
    };
    let extends = shift && command.starts_with("Move");
    let end = if extends { "AndModifySelection" } else { "" };
    Some((name, format!("{command}{end}")))
}

/// What a key means, as Chromium counts it: a named key by its virtual key
/// code, else the character it types, else the letter or digit of the code.
fn meaning(key: &Key) -> cef::cef_dom_key_t {
    let character = |unit: u32| cef::CEF_DOM_KEY_UNICODE_FLAG | unit;
    if key.kind == KeyKind::Char {
        return character(key.character.into());
    }
    match key.code {
        0x08 => cef::CEF_DOM_KEY_BACKSPACE,
        0x09 => cef::CEF_DOM_KEY_TAB,
        0x0d => cef::CEF_DOM_KEY_ENTER,
        0x10 => cef::CEF_DOM_KEY_SHIFT,
        0x11 => cef::CEF_DOM_KEY_CONTROL,
        0x12 => cef::CEF_DOM_KEY_ALT,
        0x13 => cef::CEF_DOM_KEY_PAUSE,
        0x14 => cef::CEF_DOM_KEY_CAPS_LOCK,
        0x1b => cef::CEF_DOM_KEY_ESCAPE,
        0x21 => cef::CEF_DOM_KEY_PAGE_UP,
        0x22 => cef::CEF_DOM_KEY_PAGE_DOWN,
        0x23 => cef::CEF_DOM_KEY_END,
        0x24 => cef::CEF_DOM_KEY_HOME,
        0x25 => cef::CEF_DOM_KEY_ARROW_LEFT,
        0x26 => cef::CEF_DOM_KEY_ARROW_UP,
        0x27 => cef::CEF_DOM_KEY_ARROW_RIGHT,
        0x28 => cef::CEF_DOM_KEY_ARROW_DOWN,
        0x2c => cef::CEF_DOM_KEY_PRINT_SCREEN,
        0x2d => cef::CEF_DOM_KEY_INSERT,
        0x2e => cef::CEF_DOM_KEY_DEL,
        0x5b | 0x5c => cef::CEF_DOM_KEY_META,
        0x5d => cef::CEF_DOM_KEY_CONTEXT_MENU,
        0x70..=0x87 => cef::CEF_DOM_KEY_F1 + (key.code - 0x70) as u32,
        0x90 => cef::CEF_DOM_KEY_NUM_LOCK,
        0x91 => cef::CEF_DOM_KEY_SCROLL_LOCK,
        _ if key.character >= 0x20 => character(key.character.into()),
        letter @ 0x41..=0x5a if key.modifiers & modifiers::SHIFT == 0 => {
            character(letter as u32 + 0x20)
        }
        other @ (0x30..=0x39 | 0x41..=0x5a) => character(other as u32),
        _ => cef::CEF_DOM_KEY_NONE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: i32, character: u16, modifiers: u32) -> Key {
        Key {
            kind: KeyKind::Down,
            code,
            native: 0,
            character,
            unmodified: character,
            modifiers,
        }
    }

    #[test]
    fn command_edits_as_a_mac_does() {
        let of = |code, more| command(&key(code, 0, modifiers::COMMAND | more)).map(|c| c.1);
        let shift = modifiers::SHIFT;
        assert_eq!(of(0x41, 0).unwrap(), "SelectAll");
        assert_eq!(of(0x5a, shift).unwrap(), "Redo");
        assert_eq!(of(0x25, 0).unwrap(), "MoveToLeftEndOfLine");
        assert_eq!(
            of(0x28, shift).unwrap(),
            "MoveToEndOfDocumentAndModifySelection"
        );
        assert_eq!(of(0x08, shift).unwrap(), "DeleteToBeginningOfLine");
        // Pasting is the app's, and other keys and chords are the page's.
        assert_eq!(of(0x56, 0), None);
        assert_eq!(of(0x41, modifiers::ALT), None);
        assert_eq!(command(&key(0x41, 97, modifiers::CONTROL)), None);
    }

    #[test]
    fn a_key_means_what_it_types_or_does() {
        let unicode = cef::CEF_DOM_KEY_UNICODE_FLAG;
        assert_eq!(meaning(&key(0x41, 0x105, modifiers::ALT)), unicode | 0x105);
        assert_eq!(meaning(&key(0x41, 0, modifiers::COMMAND)), unicode | 97);
        assert_eq!(meaning(&key(0x41, 0, modifiers::SHIFT)), unicode | 65);
        assert_eq!(meaning(&key(0x0d, 13, 0)), cef::CEF_DOM_KEY_ENTER);
        assert_eq!(meaning(&key(0x7b, 0, 0)), cef::CEF_DOM_KEY_F12);
        assert_eq!(meaning(&key(0xff, 0, 0)), cef::CEF_DOM_KEY_NONE);
    }
}
