//! Whether the dock over a full-screen activity always comes up at the
//! bottom edge, whatever the activity asks. It is the player's answer and
//! stays on this computer, as the web client keeps it in the browser;
//! absent means an activity may keep the edge for itself.
use std::path::{Path, PathBuf};

/// Where the answer is kept, beside the voice settings.
pub fn location() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    }?;
    base.is_absolute()
        .then(|| base.join("stellarr/activity-dock-v1.json"))
}

/// The kept answer; anything unreadable counts as no answer.
pub fn always(path: &Path) -> bool {
    let small = std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= 64);
    small
        && std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .is_some_and(|v| v["always"] == true)
}

/// Keeps the answer; taking it back removes the file.
pub fn keep(path: &Path, always: bool) -> std::io::Result<()> {
    if !always {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        };
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, br#"{"always":true}"#)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_is_kept_and_taken_back() {
        let dir = std::env::temp_dir().join(format!("stellarr-dock-{}", crate::new_message_id()));
        let path = dir.join("stellarr/activity-dock-v1.json");
        assert!(!always(&path));
        keep(&path, true).unwrap();
        assert!(always(&path));
        keep(&path, false).unwrap();
        assert!(!always(&path) && !path.exists());
        // Taking back an answer never given is no error.
        keep(&path, false).unwrap();
        // Anything else in the file is no answer.
        std::fs::write(&path, br#"{"always":"yes"}"#).unwrap();
        assert!(!always(&path));
        std::fs::write(&path, vec![b' '; 65]).unwrap();
        assert!(!always(&path));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
