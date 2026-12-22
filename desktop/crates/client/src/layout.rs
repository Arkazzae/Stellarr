//! How the person arranged the window's panels on this device, kept between
//! runs as the web keeps `stellarr.layout.*` in the browser. A panel nobody
//! has touched has no choice here and follows the window's width. A file
//! that is missing, too big, a link or damaged counts as no choices.
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};

const BYTES: u64 = 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    /// The members list beside the room, from 1024 px up.
    pub roster: Option<bool>,
    /// The other person's profile beside a private conversation, from
    /// 1024 px up.
    pub dm_profile: Option<bool>,
}

/// Where the choices are kept, beside the app's other settings.
pub fn location() -> Option<PathBuf> {
    Some(crate::system::config_dir()?.join("layout-v1.json"))
}
pub fn read<T: DeserializeOwned + Default>(path: &Path) -> T {
    let small = std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= BYTES);
    small
        .then(|| std::fs::read(path).ok())
        .flatten()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
/// Keeps the choices, whole or not at all.
pub fn keep(path: &Path, choices: impl Serialize) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let next = path.with_extension("json.new");
    std::fs::write(&next, serde_json::to_vec(&choices)?)?;
    std::fs::rename(&next, path)
}
