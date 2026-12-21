//! Where the window of your own activity stands. It stays on this computer,
//! as the web client keeps it in the browser, beside the dock's answer.
use std::path::{Path, PathBuf};

/// The file beside the one that keeps the dock's answer.
pub fn beside(dock: &Path) -> PathBuf {
    dock.with_file_name("activity-window-v1.json")
}

/// The kept box: its left, its top, its width and its height. Anything else
/// in the file counts as none.
pub fn kept(path: &Path) -> Option<[i32; 4]> {
    let small = std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= 256);
    let kept = small.then(|| std::fs::read(path).ok()).flatten()?;
    let [x, y, width, height] = serde_json::from_slice::<[i32; 4]>(&kept).ok()?;
    // Far past any display it is no box of ours.
    let sane = |v: i32| v.abs() <= 1 << 16;
    ([x, y, width, height].into_iter().all(sane) && width > 0 && height > 0)
        .then_some([x, y, width, height])
}

pub fn keep(path: &Path, window: [i32; 4]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::to_vec(&window)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_is_kept_and_nothing_else_is_read_as_one() {
        let dir = std::env::temp_dir().join(format!("stellarr-window-{}", crate::new_message_id()));
        let path = beside(&dir.join("stellarr/activity-dock-v1.json"));
        assert_eq!(kept(&path), None);
        keep(&path, [-4, 8, 820, 560]).unwrap();
        assert_eq!(kept(&path), Some([-4, 8, 820, 560]));
        for other in ["[1,2,3]", "[0,0,0,560]", "[0,0,9999999,560]", "{}"] {
            std::fs::write(&path, other).unwrap();
            assert_eq!(kept(&path), None, "{other}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
