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
fn location() -> Option<PathBuf> {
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
        || data.camera_quality > 5
        || data.screen_quality > 5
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
    let bytes = serde_json::to_vec(&data)?;
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(uuid::Uuid::new_v4().to_string());
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.create_new(true).write(true).open(&tmp)?;
    let result = f.write_all(&bytes).and_then(|_| f.sync_all());
    drop(f);
    let result = result.and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
impl Controller {
    pub(crate) fn load_voice_settings(&mut self) {
        if let Some(routes) = location().and_then(|p| load(&p)) {
            self.routes = routes;
        }
    }
    pub fn save_voice_settings(&mut self) {
        self.save_notice = if !self.tx.is_closed()
            && location().is_some_and(|p| store(&p, &self.routes).is_ok())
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
#[test]
fn settings_restore_preferences_without_permissions() {
    let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let r = devices::Routes {
        ptt: true,
        monitor: true,
        listen: true,
        quality: 5,
        screen_quality: 4,
        ..Default::default()
    };
    store(&path, &r).unwrap();
    let restored = load(&path).unwrap();
    assert!(
        restored.ptt
            && !restored.monitor
            && !restored.listen
            && restored.screen_quality == 4
            && restored.quality == 5
    );
    store(&path, &devices::Routes { quality: 100, ..r }).unwrap();
    assert!(load(&path).is_none());
    fs::remove_file(path).unwrap();
}
