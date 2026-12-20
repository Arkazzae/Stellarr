//! Physical web-compatible KeyboardEvent.code chords. Native text editing
//! never uses a plain typing key for capture, even if synced by another device.
use super::*;
use serde::Serialize;

const FIELDS: [&str; 5] = [
    "toggleMute",
    "toggleDeafen",
    "toggleCamera",
    "disconnect",
    "pushToTalk",
];
pub fn labels() -> [&'static str; 5] {
    [
        crate::tr!("Mikrofon", "Microphone", "Mikrofon"),
        crate::tr!("Dźwięk", "Audio", "Ton"),
        crate::tr!(
            "Kamera · podgląd / stop",
            "Camera · preview / stop",
            "Kamera · Vorschau / Stopp"
        ),
        crate::tr!("Rozłącz", "Disconnect", "Auflegen"),
        crate::tr!(
            "Przytrzymaj, aby mówić",
            "Push to talk",
            "Zum Sprechen drücken"
        ),
    ]
}
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Chord {
    pub code: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}
impl Chord {
    pub fn label(&self) -> String {
        let mut names = vec![];
        for (on, label) in [
            (self.ctrl, "Ctrl"),
            (self.meta, "Meta"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
        ] {
            if on {
                names.push(label)
            }
        }
        names.push(
            self.code
                .strip_prefix("Key")
                .or_else(|| self.code.strip_prefix("Digit"))
                .unwrap_or(&self.code),
        );
        names.join("+")
    }
    fn valid(&self) -> bool {
        let key = self.code.as_str();
        let cmd = self.ctrl || self.meta;
        let function = key
            .strip_prefix('F')
            .and_then(|n| n.parse::<u8>().ok())
            .is_some_and(|n| (1..=24).contains(&n) && key == format!("F{n}"));
        let ordinary = key
            .strip_prefix("Key")
            .is_some_and(|s| s.len() == 1 && s.as_bytes()[0].is_ascii_uppercase())
            || key
                .strip_prefix("Digit")
                .is_some_and(|s| s.len() == 1 && s.as_bytes()[0].is_ascii_digit())
            || matches!(
                key,
                "Space" | "ArrowDown" | "ArrowUp" | "ArrowLeft" | "ArrowRight"
            );
        if !function && !(ordinary && (cmd || self.alt)) {
            return false;
        }
        if cmd
            && (self.alt
                || matches!(
                    key,
                    "Digit0"
                        | "KeyF"
                        | "KeyK"
                        | "KeyL"
                        | "KeyN"
                        | "KeyO"
                        | "KeyP"
                        | "KeyR"
                        | "KeyS"
                        | "KeyT"
                        | "KeyW"
                        | "KeyV"
                        | "KeyA"
                        | "KeyB"
                        | "KeyI"
                        | "KeyZ"
                        | "KeyY"
                        | "KeyC"
                        | "KeyX"
                        | "KeyU"
                )
                || self.shift && key == "KeyD")
        {
            return false;
        }
        !(self.alt && key == "F4")
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bindings(pub [Option<Chord>; 5]);
impl Default for Bindings {
    fn default() -> Self {
        Self(
            [Some("KeyM"), Some("KeyE"), None, Some("KeyH"), Some("F8")].map(|s| {
                s.map(|code| Chord {
                    code: code.into(),
                    ctrl: code != "F8",
                    shift: code != "F8",
                    alt: false,
                    meta: false,
                })
            }),
        )
    }
}
impl Bindings {
    pub fn label(&self, i: usize) -> String {
        self.0[i]
            .as_ref()
            .map_or_else(|| crate::tr!("Brak", "None", "Keine").into(), Chord::label)
    }
    pub fn assign(&mut self, i: usize, key: Option<Chord>) -> ResultWire<()> {
        if i >= FIELDS.len() || key.as_ref().is_some_and(|c| !c.valid()) {
            return Err("Użyj klawisza F1–F24 lub niezajętego skrótu z Ctrl albo Alt.");
        }
        if key.is_some() && self.0.iter().enumerate().any(|(n, c)| i != n && c == &key) {
            return Err("Ten skrót ma już przypisaną czynność.");
        }
        self.0[i] = key;
        Ok(())
    }
    pub(crate) fn parse(section: &Value) -> Self {
        if section["version"] != 1 || !section["bindings"].is_object() {
            return Self::default();
        }
        let mut out = Self([const { None }; 5]);
        for (i, name) in FIELDS.iter().enumerate() {
            if let Some(value) = section["bindings"].get(*name)
                && let Ok(key) = serde_json::from_value(value.clone())
            {
                let _ = out.assign(i, key);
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
#[test]
fn shortcuts_reject_typing_conflicts_and_reserved_commands() {
    let mut b = Bindings::default();
    let key = b.0[0].clone().unwrap();
    assert!(b.assign(2, Some(key.clone())).is_err());
    for key in [
        Chord {
            code: "KeyU".into(),
            ..key.clone()
        },
        Chord {
            ctrl: false,
            ..key.clone()
        },
        Chord {
            alt: true,
            ..key.clone()
        },
        Chord {
            code: "CapsLock".into(),
            ..key.clone()
        },
    ] {
        assert!(b.assign(4, Some(key)).is_err())
    }
    b.assign(4, None).unwrap();
    assert_eq!(Bindings::parse(&b.wire().unwrap()), b);
}
