//! Call shortcuts as the web's `keybinds.ts`: physical `KeyboardEvent.code`
//! chords, the same reserved keys, the same stored shape on the account.
//! The talk key is held rather than pressed and may be a plain key; in a text
//! field such a key types as before (see the app's input router).
use super::*;
use serde::Serialize;

const FIELDS: [&str; 5] = [
    "toggleMute",
    "toggleDeafen",
    "toggleCamera",
    "disconnect",
    "pushToTalk",
];
/// The index of the held action, the talk key.
pub const TALK: usize = 4;

/// Keys that only describe a chord and cannot be its main key.
const MODIFIER_CODES: [&str; 8] = [
    "AltLeft",
    "AltRight",
    "ControlLeft",
    "ControlRight",
    "MetaLeft",
    "MetaRight",
    "ShiftLeft",
    "ShiftRight",
];
/// With Ctrl or Meta these belong to the app or the system (zoom, find, …).
const RESERVED_COMMAND_CODES: [&str; 13] = [
    "Digit0", "Equal", "KeyF", "KeyK", "KeyL", "KeyN", "KeyO", "KeyP", "KeyR", "KeyS", "KeyT",
    "KeyW", "Minus",
];
/// Ctrl or Meta with Shift opens developer tools and inspectors.
const RESERVED_SHIFT_COMMAND_CODES: [&str; 3] = ["KeyC", "KeyD", "KeyI"];
/// Keys the talk key may not be without Ctrl, Alt or Meta: held, each would
/// stop moving the focus, pressing the focused control, closing or scrolling.
const RESERVED_PLAIN_TALK_CODES: [&str; 13] = [
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "ArrowUp",
    "End",
    "Enter",
    "Escape",
    "Home",
    "NumpadEnter",
    "PageDown",
    "PageUp",
    "Space",
    "Tab",
];
/// Keys that cannot be the talk key at all: their press does not reliably
/// come with its release.
const RESERVED_TALK_CODES: [&str; 5] = [
    "CapsLock",
    "ContextMenu",
    "NumLock",
    "PrintScreen",
    "ScrollLock",
];

/// Why a chord cannot be given to an action, as the web's recording errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NeedsModifier,
    Reserved,
    /// Already the chord of this other action.
    Conflict(usize),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Chord {
    pub code: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}
fn function_key(code: &str) -> bool {
    code.strip_prefix('F')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=24).contains(&n) && code == format!("F{n}"))
}
fn key_label(code: &str) -> String {
    if let Some(c) = code
        .strip_prefix("Key")
        .or_else(|| code.strip_prefix("Digit"))
        .filter(|c| c.len() == 1)
    {
        return c.into();
    }
    if let Some(rest) = code.strip_prefix("Numpad") {
        return format!("Num {rest}");
    }
    match code {
        "ArrowDown" => "↓",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "ArrowUp" => "↑",
        "Backquote" => "`",
        "Backslash" => "\\",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Comma" => ",",
        "Equal" => "=",
        "Minus" => "-",
        "PageDown" => "Page Down",
        "PageUp" => "Page Up",
        "Period" => ".",
        "Quote" => "'",
        "Semicolon" => ";",
        "Slash" => "/",
        other => other,
    }
    .into()
}
impl Chord {
    /// The chord as a keyboard legend shows it: Ctrl, Alt, Shift, Meta, key.
    pub fn label(&self) -> String {
        let mut parts: Vec<String> = [
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
            (self.meta, "Meta"),
        ]
        .into_iter()
        .filter(|(held, _)| *held)
        .map(|(_, name)| name.into())
        .collect();
        parts.push(key_label(&self.code));
        parts.join("+")
    }
    /// Without Ctrl, Alt or Meta: a key a text field keeps for itself.
    pub fn single(&self) -> bool {
        !self.ctrl && !self.alt && !self.meta
    }
    /// A key that writes in other programs: held there to talk, it would
    /// fill what the person has open with its letter.
    pub fn writes(&self) -> bool {
        const SIGNS: [&str; 11] = [
            "Backquote",
            "Backslash",
            "BracketLeft",
            "BracketRight",
            "Comma",
            "Equal",
            "Minus",
            "Period",
            "Quote",
            "Semicolon",
            "Slash",
        ];
        let kind = ["Key", "Digit", "Numpad", "Intl"];
        let code = self.code.as_str();
        self.single() && (SIGNS.contains(&code) || kind.iter().any(|k| code.starts_with(k)))
    }
    /// A chord that types: a single key that is not a function key.
    fn plain(&self) -> bool {
        self.single() && !function_key(&self.code)
    }
    /// Whether `code` is one of the modifiers this chord is held with.
    pub fn held_with(&self, code: &str) -> bool {
        [
            (self.ctrl, "Control"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
            (self.meta, "Meta"),
        ]
        .into_iter()
        .any(|(held, name)| {
            held && code
                .strip_prefix(name)
                .is_some_and(|side| matches!(side, "Left" | "Right"))
        })
    }
    /// Whether the chord may be bound to action `i`, as `validateKeyChord`.
    pub fn check(&self, i: usize) -> Result<(), Refusal> {
        let code = self.code.as_str();
        // Never a press of its own on the web; refused so storage cannot make one.
        if code.is_empty() || MODIFIER_CODES.contains(&code) {
            return Err(Refusal::Reserved);
        }
        let command = self.ctrl || self.meta;
        if i == TALK {
            if RESERVED_TALK_CODES.contains(&code)
                || !command && !self.alt && RESERVED_PLAIN_TALK_CODES.contains(&code)
            {
                return Err(Refusal::Reserved);
            }
        } else if self.plain() {
            return Err(Refusal::NeedsModifier);
        }
        if command
            && !self.alt
            && (RESERVED_COMMAND_CODES.contains(&code)
                || self.shift && RESERVED_SHIFT_COMMAND_CODES.contains(&code))
        {
            return Err(Refusal::Reserved);
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bindings(pub [Option<Chord>; 5]);
fn ctrl_shift(code: &str) -> Option<Chord> {
    Some(Chord {
        code: code.into(),
        ctrl: true,
        alt: false,
        shift: true,
        meta: false,
    })
}
impl Default for Bindings {
    /// The web's defaults. The talk key stays unbound until the person picks
    /// one: any key chosen for them would be one they also need elsewhere.
    fn default() -> Self {
        Self([
            ctrl_shift("KeyM"),
            ctrl_shift("KeyE"),
            None,
            ctrl_shift("KeyH"),
            None,
        ])
    }
}
impl Bindings {
    pub fn talk(&self) -> Option<&Chord> {
        self.0[TALK].as_ref()
    }
    /// The action a pressed chord fires, if any.
    pub fn action(&self, c: &Chord) -> Option<usize> {
        self.0.iter().position(|k| k.as_ref() == Some(c))
    }
    /// Why `key` cannot go to action `i`, or nothing when it can.
    pub fn refusal(&self, i: usize, key: &Chord) -> Option<Refusal> {
        if let Err(r) = key.check(i) {
            return Some(r);
        }
        (0..FIELDS.len())
            .find(|&n| n != i && self.0[n].as_ref() == Some(key))
            .map(Refusal::Conflict)
    }
    /// Binds or, with nothing, clears action `i`.
    pub fn assign(&mut self, i: usize, key: Option<Chord>) -> Result<(), Refusal> {
        if i >= FIELDS.len() {
            return Err(Refusal::Reserved);
        }
        if let Some(r) = key.as_ref().and_then(|k| self.refusal(i, k)) {
            return Err(r);
        }
        self.0[i] = key;
        Ok(())
    }
    /// Restores bindings from the account as `parseKeybindings`: a cleared
    /// action stays cleared, an unusable or missing one takes its default,
    /// and no two actions ever share a chord.
    pub(crate) fn parse(section: &Value) -> Self {
        let defaults = Self::default();
        if section["version"] != 1 || !section["bindings"].is_object() {
            return defaults;
        }
        let mut out = Self([const { None }; 5]);
        let mut taken: Vec<Chord> = vec![];
        for (i, name) in FIELDS.iter().enumerate() {
            let candidate = match section["bindings"].get(*name) {
                Some(Value::Null) => None,
                stored => stored
                    .and_then(|v| serde_json::from_value::<Chord>(v.clone()).ok())
                    .filter(|c| c.check(i).is_ok())
                    .or_else(|| defaults.0[i].clone()),
            };
            out.0[i] = candidate.filter(|c| !taken.contains(c));
            if let Some(c) = &out.0[i] {
                taken.push(c.clone())
            }
        }
        out
    }
    pub(crate) fn wire(&self) -> ResultWire<Value> {
        let mut bindings = json!({});
        for (i, name) in FIELDS.iter().enumerate() {
            bindings[*name] = json!(self.0[i])
        }
        let value = json!({"version":1,"bindings":bindings});
        if Self::parse(&value) != *self {
            return Err(INVALID);
        }
        Ok(value)
    }
}
#[cfg(test)]
fn chord(code: &str, ctrl: bool, alt: bool, shift: bool, meta: bool) -> Chord {
    Chord {
        code: code.into(),
        ctrl,
        alt,
        shift,
        meta,
    }
}
#[test]
fn shortcuts_follow_the_web_rules() {
    let mut b = Bindings::default();
    assert!(b.talk().is_none());
    let mute = b.0[0].clone().unwrap();
    assert_eq!(b.assign(2, Some(mute)), Err(Refusal::Conflict(0)));
    // Pressed actions need Ctrl, Alt or Meta; a function key alone will do.
    let plain = chord("KeyV", false, false, true, false);
    assert_eq!(
        b.assign(0, Some(plain.clone())),
        Err(Refusal::NeedsModifier)
    );
    b.assign(2, Some(chord("F9", false, false, false, false)))
        .unwrap();
    // The talk key may be a plain key, but not one that moves, presses or scrolls.
    b.assign(TALK, Some(plain)).unwrap();
    for code in ["Space", "Tab", "Enter", "ArrowUp", "PageDown"] {
        let key = chord(code, false, false, false, false);
        assert_eq!(b.assign(TALK, Some(key)), Err(Refusal::Reserved));
        b.assign(TALK, Some(chord(code, true, false, false, false)))
            .unwrap();
    }
    assert_eq!(
        b.assign(TALK, Some(chord("CapsLock", true, false, false, false))),
        Err(Refusal::Reserved)
    );
    assert_eq!(
        b.assign(TALK, Some(chord("ShiftLeft", false, false, true, false))),
        Err(Refusal::Reserved)
    );
    // The same reserved commands as the web, and nothing more.
    for (code, shift) in [("KeyW", false), ("Equal", false), ("KeyI", true)] {
        let key = chord(code, true, false, shift, false);
        assert_eq!(b.assign(0, Some(key)), Err(Refusal::Reserved));
    }
    for key in [
        chord("KeyW", true, true, false, false),
        chord("KeyC", true, false, false, false),
        chord("KeyU", true, false, true, false),
    ] {
        b.assign(1, Some(key)).unwrap();
    }
    b.assign(TALK, None).unwrap();
    assert_eq!(Bindings::parse(&b.wire().unwrap()), b);
}
#[test]
fn stored_bindings_keep_working_and_fall_back_per_action() {
    // What the native client saved before: a plain F8 talk key and others.
    let stored = json!({"version":1,"bindings":{
        "toggleMute":{"code":"KeyM","ctrl":true,"alt":false,"shift":true,"meta":false},
        "toggleDeafen":null,
        "toggleCamera":{"code":"KeyQ","ctrl":false,"alt":true,"shift":false,"meta":false},
        "disconnect":{"code":"Space","ctrl":true,"alt":false,"shift":false,"meta":false},
        "pushToTalk":{"code":"F8","ctrl":false,"alt":false,"shift":false,"meta":false}
    }});
    let b = Bindings::parse(&stored);
    assert_eq!(b.0[0], ctrl_shift("KeyM"));
    assert_eq!(b.0[1], None);
    assert_eq!(b.0[2], Some(chord("KeyQ", false, true, false, false)));
    assert_eq!(b.0[3], Some(chord("Space", true, false, false, false)));
    assert_eq!(b.talk(), Some(&chord("F8", false, false, false, false)));
    assert_eq!(Bindings::parse(&b.wire().unwrap()), b);
    // Unusable or missing takes the default; a duplicate of an earlier action is cleared.
    let b = Bindings::parse(&json!({"version":1,"bindings":{
        "toggleMute":{"code":"KeyM"},
        "toggleDeafen":{"code":"KeyM","ctrl":true,"alt":false,"shift":true,"meta":false},
        "disconnect":{"code":"KeyX","ctrl":false,"alt":false,"shift":false,"meta":false}
    }}));
    assert_eq!(
        b,
        Bindings([ctrl_shift("KeyM"), None, None, ctrl_shift("KeyH"), None])
    );
    assert_eq!(Bindings::parse(&json!({"version":2})), Bindings::default());
}
#[test]
fn chords_read_and_release_as_on_the_web() {
    let key = chord("ArrowUp", true, true, true, true);
    assert_eq!(key.label(), "Ctrl+Alt+Shift+Meta+↑");
    assert_eq!(
        chord("Numpad4", false, false, false, false).label(),
        "Num 4"
    );
    assert_eq!(chord("KeyV", false, false, false, false).label(), "V");
    let talk = chord("KeyV", false, true, false, false);
    assert!(talk.held_with("AltRight") && !talk.held_with("ShiftLeft"));
    assert!(!talk.single() && chord("F8", false, false, true, false).single());
    let single = |code| chord(code, false, false, false, false);
    assert!(
        ["KeyV", "Numpad4", "Slash", "IntlBackslash"]
            .map(single)
            .iter()
            .all(Chord::writes)
    );
    assert!(
        !talk.writes()
            && !["F8", "Pause", "Insert"]
                .map(single)
                .iter()
                .any(Chord::writes)
    );
}
