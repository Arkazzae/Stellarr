//! How each other person sounds to you in calls: their level, and whether
//! their voice runs through a noise gate or a suppressor on this side.
//!
//! As the web's `lib/voice/participantPreferences.ts`: these are the
//! listener's own choices, never sent to the person or the server, kept
//! across restarts per signed-in account, so two accounts on one computer
//! never share their opinion of a third. The file holds the web's versioned
//! shape: only what differs from the defaults, with when it last changed.
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// The web's `MAX_PARTICIPANT_PREFERENCES`: the longest untouched go first.
const LIMIT: usize = 200;
/// Far above two hundred entries, small enough that a damaged file is cheap
/// to refuse.
const MAX_BYTES: u64 = 64 * 1024;

/// How one other person sounds to you.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Preference {
    /// Receiver level, 0 to 200 percent.
    pub volume: u8,
    /// The same person's screen is a separate audio source.
    pub screen_volume: u8,
    /// Their voice is muted between words.
    pub gated: bool,
    /// Their voice runs through a suppressor in front of the gate.
    pub suppressed: bool,
}
impl Default for Preference {
    /// The web's `DEFAULT_PARTICIPANT_PREFERENCE`.
    fn default() -> Self {
        Self {
            volume: 100,
            screen_volume: 100,
            gated: false,
            suppressed: false,
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct People {
    /// Each person's preference that differs from the defaults, with when
    /// it last changed in milliseconds since the epoch.
    entries: HashMap<String, (Preference, u64)>,
    /// The signed-in account's file; none keeps everything in memory.
    file: Option<PathBuf>,
}

impl People {
    /// Switches to the account's own file and reads it. The same file again
    /// keeps what is held.
    pub fn open(&mut self, file: Option<PathBuf>) {
        if file == self.file {
            return;
        }
        self.entries = file.as_deref().and_then(read).unwrap_or_default();
        self.file = file;
    }
    pub fn get(&self, user: &str) -> Preference {
        self.entries
            .get(user)
            .map_or_else(Preference::default, |e| e.0)
    }
    /// Keeps someone's preference at once, as the web writes each change;
    /// whether it changed. A person set back to the defaults has no entry.
    pub fn set(&mut self, user: &str, preference: Preference) -> bool {
        if self.get(user) == preference {
            return false;
        }
        if preference == Preference::default() {
            self.entries.remove(user);
        } else {
            self.entries.insert(user.into(), (preference, now()));
        }
        while self.entries.len() > LIMIT {
            let oldest = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.1)
                .map(|(id, _)| id.clone());
            self.entries.remove(&oldest.unwrap());
        }
        // A full or locked disk must not break the call that set this.
        if let Some(path) = &self.file {
            let _ = super::preferences::replace(path, &bytes(&self.entries));
        }
        true
    }
    /// Everyone with a preference, for the call.
    pub fn all(&self) -> HashMap<String, Preference> {
        self.entries
            .iter()
            .map(|(id, e)| (id.clone(), e.0))
            .collect()
    }
}

/// An account's file name, after its id as the web's keys are.
pub(super) fn file_name(owner: &str) -> Option<String> {
    if owner.is_empty() || owner.len() > 128 {
        return None;
    }
    let mut name = String::new();
    for b in owner.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' {
            name.push(char::from(b));
        } else {
            name.push_str(&format!("%{b:02X}"));
        }
    }
    Some(name + ".json")
}
/// The account's file beside the voice settings.
pub(super) fn location(settings: &Path, owner: &str) -> Option<PathBuf> {
    let name = file_name(owner)?;
    Some(settings.parent()?.join("voice-participants").join(name))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn read(path: &Path) -> Option<HashMap<String, (Preference, u64)>> {
    if !path.is_file() || path.is_symlink() {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let data: Value = serde_json::from_slice(&bytes).ok()?;
    if data.get("version").and_then(Value::as_f64) != Some(1.) {
        return None;
    }
    let entries = data.get("entries")?.as_object()?;
    Some(
        entries
            .iter()
            .filter_map(|(id, value)| Some((id.clone(), entry(value)?)))
            .collect(),
    )
}

/// One stored entry; each missing or malformed field falls back alone, and
/// an entry left at the defaults is none.
fn entry(value: &Value) -> Option<(Preference, u64)> {
    let value = value.as_object()?;
    let base = Preference::default();
    let flag = |key: &str, or: bool| value.get(key).and_then(Value::as_bool).unwrap_or(or);
    let preference = Preference {
        volume: value
            .get("volume")
            .and_then(Value::as_f64)
            .map_or(base.volume, volume),
        screen_volume: value
            .get("screenVolume")
            .and_then(Value::as_f64)
            .map_or(100, volume),
        gated: flag("gated", base.gated),
        suppressed: flag("suppressed", base.suppressed),
    };
    let at = value
        .get("at")
        .and_then(Value::as_f64)
        .filter(|at| at.is_finite())
        .map_or(0, |at| at.max(0.) as u64);
    (preference != base).then_some((preference, at))
}

/// The web's `clampParticipantVolume`.
fn volume(value: f64) -> u8 {
    if value.is_finite() {
        value.round().clamp(0., 200.) as u8
    } else {
        100
    }
}

fn bytes(entries: &HashMap<String, (Preference, u64)>) -> Vec<u8> {
    let entries: Map<String, Value> = entries
        .iter()
        .map(|(id, (p, at))| {
            let mut e = Map::new();
            if p.screen_volume != 100 {
                e.insert("screenVolume".into(), p.screen_volume.into());
            }
            if p.volume != 100 {
                e.insert("volume".into(), p.volume.into());
            }
            if p.gated {
                e.insert("gated".into(), true.into());
            }
            if p.suppressed {
                e.insert("suppressed".into(), true.into());
            }
            e.insert("at".into(), (*at).into());
            (id.clone(), Value::Object(e))
        })
        .collect();
    serde_json::to_vec(&json!({ "version": 1, "entries": entries })).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("stellarr-people-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn gated() -> Preference {
        Preference {
            gated: true,
            ..Default::default()
        }
    }

    #[test]
    fn preferences_start_at_the_webs_defaults_and_drop_back_to_none() {
        let mut people = People::default();
        assert_eq!(
            people.get("mira"),
            Preference {
                volume: 100,
                screen_volume: 100,
                gated: false,
                suppressed: false
            }
        );
        assert!(people.set("mira", gated()));
        assert!(!people.set("mira", gated()));
        assert_eq!(people.all(), HashMap::from([("mira".into(), gated())]));
        assert!(people.set("mira", Preference::default()));
        assert!(people.all().is_empty());
    }

    #[test]
    fn each_account_keeps_its_own_file_in_the_webs_shape() {
        let dir = dir();
        let settings = dir.join("voice-v1.json");
        let ada = location(&settings, "ada/1").unwrap();
        assert_eq!(ada, dir.join("voice-participants").join("ada%2F1.json"));
        let mut people = People::default();
        people.open(Some(ada.clone()));
        let mira = Preference {
            volume: 150,
            screen_volume: 35,
            suppressed: true,
            ..Default::default()
        };
        assert!(people.set("mira", mira));
        assert!(people.set("emil", gated()));
        let kept: Value = serde_json::from_slice(&fs::read(&ada).unwrap()).unwrap();
        assert_eq!(kept["version"], 1);
        let entry = kept["entries"]["mira"].as_object().unwrap();
        assert_eq!(entry["volume"], 150);
        assert_eq!(entry["screenVolume"], 35);
        assert_eq!(entry["suppressed"], true);
        assert!(entry.get("gated").is_none() && entry["at"].as_u64().unwrap() > 0);
        assert_eq!(
            kept["entries"]["emil"].as_object().unwrap().len(),
            2,
            "{kept}"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&ada).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // Read again, and another account starts empty.
        let mut again = People::default();
        again.open(Some(ada.clone()));
        assert_eq!((again.get("mira"), again.get("emil")), (mira, gated()));
        again.open(location(&settings, "bob"));
        assert!(again.all().is_empty());
        again.open(Some(ada));
        assert_eq!(again.all().len(), 2);
        // Without an account nothing is written.
        let mut memory = People::default();
        memory.open(location(&settings, ""));
        assert!(memory.set("mira", gated()));
        assert_eq!(
            fs::read_dir(dir.join("voice-participants"))
                .unwrap()
                .count(),
            1
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_damaged_file_falls_back_field_by_field_or_whole() {
        let dir = dir();
        let path = dir.join("people.json");
        let read_back = |text: &str| {
            fs::write(&path, text).unwrap();
            read(&path)
        };
        let entries = read_back(
            r#"{"version":1,"entries":{
                "a":{"volume":"loud","gated":true,"at":5},
                "b":{"volume":133.6,"gated":"yes","at":"now"},
                "c":{"volume":900,"suppressed":true},
                "d":{"volume":-4},
                "e":{"volume":100,"gated":false},
                "f":[1,2],
                "g":{"suppressed":1}
            }}"#,
        )
        .unwrap();
        assert_eq!(entries["a"], (gated(), 5));
        let volume = |v| Preference {
            volume: v,
            ..Default::default()
        };
        assert_eq!(entries["b"], (volume(134), 0));
        assert_eq!(
            entries["c"].0,
            Preference {
                volume: 200,
                suppressed: true,
                ..Default::default()
            }
        );
        assert_eq!(entries["d"].0, volume(0));
        assert_eq!(entries.len(), 4);
        for bad in [
            r#"{"version":2,"entries":{"a":{"gated":true}}}"#,
            r#"{"entries":{"a":{"gated":true}}}"#,
            r#"{"version":1,"entries":[]}"#,
            "not json",
        ] {
            assert!(read_back(bad).is_none(), "{bad}");
        }
        let huge = format!(
            r#"{{"version":1,"entries":{{"a":{{"gated":true,"pad":"{}"}}}}}}"#,
            "x".repeat(MAX_BYTES as usize)
        );
        assert!(read_back(&huge).is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_longest_untouched_go_past_two_hundred() {
        let dir = dir();
        let path = dir.join("people.json");
        let entries: Map<String, Value> = (1..=LIMIT)
            .map(|i| (format!("p{i}"), json!({ "gated": true, "at": i })))
            .collect();
        fs::write(
            &path,
            json!({ "version": 1, "entries": entries }).to_string(),
        )
        .unwrap();
        let mut people = People::default();
        people.open(Some(path.clone()));
        assert_eq!(people.all().len(), LIMIT);
        assert!(people.set("new", gated()));
        let all = people.all();
        assert_eq!(all.len(), LIMIT);
        assert!(!all.contains_key("p1") && all.contains_key("p2") && all.contains_key("new"));
        let mut again = People::default();
        again.open(Some(path));
        assert_eq!(again.all(), all);
        fs::remove_dir_all(dir).unwrap();
    }
}
