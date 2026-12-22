//! Where the app's window was and how large, kept on this device between
//! runs as a browser keeps it. A file that is missing or damaged leaves the
//! first start's window.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    /// Inside its frame, in the screen's scaled pixels.
    pub width: u32,
    pub height: u32,
    /// Its frame's corner in device pixels, where the system tells it:
    /// Wayland does not.
    pub at: Option<(i32, i32)>,
    /// It fills its screen; the rest is where it goes back to.
    pub maximized: bool,
    /// How large everything in it is, in percent.
    pub zoom: u32,
}
impl Default for Place {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 800,
            at: None,
            maximized: false,
            zoom: 100,
        }
    }
}

/// Where it is kept, beside the app's other settings.
pub fn location() -> Option<PathBuf> {
    Some(crate::system::config_dir()?.join("window-v1.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{keep, read};

    #[test]
    fn a_missing_or_damaged_file_is_a_first_start() {
        let dir = std::env::temp_dir().join(format!("stellarr-window-{}", std::process::id()));
        let file = dir.join("window-v1.json");
        assert_eq!(read::<Option<Place>>(&file), None);
        let left = Place {
            width: 900,
            height: 700,
            at: Some((-1200, 40)),
            maximized: true,
            zoom: 125,
        };
        keep(&file, left).unwrap();
        assert_eq!(read::<Option<Place>>(&file), Some(left));
        for damaged in ["", "7", "{\"width\":-1}", "{\"at\":[1e99,0]}"] {
            std::fs::write(&file, damaged).unwrap();
            assert_eq!(read::<Option<Place>>(&file), None, "{damaged}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
