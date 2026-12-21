//! A local, explicit save. Capture permissions, test state, active devices,
//! window titles, call IDs and keys are never serialized.
use super::*;
use serde::Serialize;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    version: u8,
    tuning: audio::Tuning,
    push_to_talk: bool,
    camera_quality: u8,
    screen_quality: u8,
    devices: [Option<String>; 3],
}
pub(super) fn location() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    }?;
    base.is_absolute()
        .then(|| base.join("stellarr/voice-v1.json"))
}
fn load(path: &Path) -> Option<devices::Routes> {
    if !path.is_file() || path.is_symlink() {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(8193)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 8192 {
        return None;
    }
    let data: File = serde_json::from_slice(&bytes).ok()?;
    if data.version != 1
        || !data.tuning.valid()
        || usize::from(data.camera_quality) >= profile::presets(Source::Camera).len()
        || usize::from(data.screen_quality) >= profile::presets(Source::Screen).len()
        || data
            .devices
            .iter()
            .flatten()
            .any(|name| name.is_empty() || name.len() >= 512 || name.chars().any(char::is_control))
    {
        return None;
    }
    Some(devices::Routes {
        selected: data.devices,
        ptt: data.push_to_talk,
        tuning: data.tuning,
        quality: data.camera_quality,
        screen_quality: data.screen_quality,
        ..Default::default()
    })
}
fn store(path: &Path, r: &devices::Routes) -> std::io::Result<()> {
    let data = File {
        version: 1,
        tuning: r.tuning,
        push_to_talk: r.ptt,
        camera_quality: r.quality,
        screen_quality: r.screen_quality,
        devices: r.selected.clone(),
    };
    replace(path, &serde_json::to_vec(&data)?)
}
/// Writes `bytes` readable by this user only, whole or not at all.
pub(super) fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(uuid::Uuid::new_v4().to_string());
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.create_new(true).write(true).open(&tmp)?;
    let result = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    let result = result.and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
impl Controller {
    pub(crate) fn load_voice_settings(&mut self) {
        if let Some(routes) = self.file.as_deref().and_then(load) {
            self.routes = routes;
        }
    }
    pub fn save_voice_settings(&mut self) {
        self.save_notice = if !self.tx.is_closed()
            && self
                .file
                .as_deref()
                .is_some_and(|p| store(p, &self.routes).is_ok())
        {
            crate::tr!("Zapisano lokalnie", "Saved locally", "Lokal gespeichert")
        } else {
            crate::tr!(
                "Zapis niedostępny",
                "Save unavailable",
                "Speichern nicht möglich"
            )
        };
    }
    /// Keeps the quick choices at once, as the web saves every setting:
    /// devices, video presets, Opus profile and noise reduction. Other
    /// tuning stays as last saved until **Zapisz lokalnie**.
    pub fn save_choices(&mut self) {
        if self.tx.is_closed() {
            return;
        }
        if !self
            .file
            .as_deref()
            .is_some_and(|p| keep_choices(p, &self.routes).is_ok())
        {
            self.save_notice = crate::tr!(
                "Zapis niedostępny",
                "Save unavailable",
                "Speichern nicht möglich"
            );
        }
    }
    /// Keeps the call's volume at once, as the web saves it from an
    /// activity's settings. Every other unsaved tuning stays unsaved.
    pub fn save_output_volume(&mut self) {
        if self.tx.is_closed() {
            return;
        }
        if !self
            .file
            .as_deref()
            .is_some_and(|p| keep_output_volume(p, &self.routes).is_ok())
        {
            self.save_notice = crate::tr!(
                "Zapis niedostępny",
                "Save unavailable",
                "Speichern nicht möglich"
            );
        }
    }
    pub fn reset_voice_settings(&mut self) {
        self.stop_probe();
        let epoch = self.routes.input_epoch + 1;
        self.capture(None);
        self.muted = true;
        self.opened_mic = false;
        self.routes = devices::Routes {
            input_epoch: epoch,
            ..Default::default()
        };
        self.save_notice = crate::tr!(
            "Domyślne · zapisz zmiany",
            "Defaults · save changes",
            "Standard · Änderungen speichern"
        );
        self.send();
    }
}
/// The stored settings with the current quick choices written over them.
fn keep_choices(path: &Path, current: &devices::Routes) -> std::io::Result<()> {
    let mut r = load(path).unwrap_or_default();
    r.selected = current.selected.clone();
    (r.quality, r.screen_quality) = (current.quality, current.screen_quality);
    (r.tuning.opus, r.tuning.noise) = (current.tuning.opus, current.tuning.noise);
    store(path, &r)
}
/// The stored settings with only the current call volume written over them.
fn keep_output_volume(path: &Path, current: &devices::Routes) -> std::io::Result<()> {
    let mut r = load(path).unwrap_or_default();
    r.tuning.output_volume = current.tuning.output_volume;
    store(path, &r)
}
#[test]
fn the_call_volume_keeps_other_unsaved_tuning_out() {
    let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let mut saved = devices::Routes::default();
    saved.tuning.input_gain_db = 6;
    saved.quality = 2;
    store(&path, &saved).unwrap();
    let mut now = devices::Routes {
        quality: 1,
        ..Default::default()
    };
    (now.tuning.output_volume, now.tuning.input_gain_db) = (40, -3);
    keep_output_volume(&path, &now).unwrap();
    let r = load(&path).unwrap();
    assert_eq!(
        (r.tuning.output_volume, r.tuning.input_gain_db, r.quality),
        (40, 6, 2)
    );
    fs::remove_file(&path).unwrap();
    keep_output_volume(&path, &now).unwrap();
    assert_eq!(load(&path).unwrap().tuning.input_gain_db, 0);
    fs::remove_file(&path).unwrap();
}
#[test]
fn quick_choices_keep_other_unsaved_tuning_out() {
    let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let mut saved = devices::Routes::default();
    saved.tuning.input_gain_db = 6;
    store(&path, &saved).unwrap();
    let mut now = devices::Routes {
        selected: [Some("USB".into()), None, None],
        quality: 2,
        screen_quality: 3,
        ..Default::default()
    };
    (now.tuning.input_gain_db, now.tuning.noise) = (-3, audio::Noise::Speex);
    keep_choices(&path, &now).unwrap();
    let r = load(&path).unwrap();
    assert_eq!(r.selected[0].as_deref(), Some("USB"));
    assert_eq!(
        (
            r.quality,
            r.screen_quality,
            r.tuning.noise,
            r.tuning.input_gain_db
        ),
        (2, 3, audio::Noise::Speex, 6)
    );
    // The mode is stored under the web's name for it.
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains(r#""noise":"speex""#)
    );
    fs::remove_file(&path).unwrap();
    keep_choices(&path, &now).unwrap();
    assert_eq!(load(&path).unwrap().tuning.input_gain_db, 0);
    fs::remove_file(path).unwrap();
}
#[test]
fn settings_restore_preferences_without_permissions() {
    let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let r = devices::Routes {
        ptt: true,
        monitor: true,
        listen: true,
        quality: 2,
        screen_quality: 3,
        ..Default::default()
    };
    store(&path, &r).unwrap();
    let restored = load(&path).unwrap();
    assert!(
        restored.ptt
            && !restored.monitor
            && !restored.listen
            && restored.screen_quality == 3
            && restored.quality == 2
    );
    // Cameras have no ultra; past the last preset the file is not read.
    for wrong in [
        devices::Routes {
            quality: 3,
            ..r.clone()
        },
        devices::Routes {
            screen_quality: 4,
            ..r.clone()
        },
        devices::Routes { quality: 100, ..r },
    ] {
        store(&path, &wrong).unwrap();
        assert!(load(&path).is_none());
    }
    fs::remove_file(path).unwrap();
}
