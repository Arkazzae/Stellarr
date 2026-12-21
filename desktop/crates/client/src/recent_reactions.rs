//! The reactions this device added last, kept between runs as the web keeps
//! `stellarr.emoji.recent` in the browser: one list for each server address,
//! shared by the accounts used there and left by a sign-out. It is a JSON
//! list of reactions, newest first, at most 32, in the folder
//! `recent-reactions` beside the app's other settings. A file that is
//! missing, too big, a link or not such a list counts as no recents, as the
//! web reads unreadable storage, and the next reaction writes a sound list
//! over it. A list that cannot be written still holds until the app quits.
use std::path::{Path, PathBuf};

/// `RECENT_MAX`.
pub const LIMIT: usize = 32;
/// Thirty-two reactions with room to spare; anything bigger is not ours.
const BYTES: u64 = 8 * 1024;
/// The longest reaction kept: a server emoji's code or a family of emoji.
const LONGEST: usize = 64;

/// Where the list of the server at `address` is kept, beside the app's other
/// settings.
pub fn location(address: &str) -> Option<PathBuf> {
    let origin = crate::http::origin(address).ok()?;
    Some(under(&crate::system::config_dir()?, &origin))
}
fn under(settings: &Path, origin: &str) -> PathBuf {
    let name = ring::digest::digest(&ring::digest::SHA256, origin.as_bytes());
    let name = data_encoding::HEXLOWER.encode(&name.as_ref()[..16]);
    settings
        .join("recent-reactions")
        .join(format!("{name}.json"))
}

/// The kept list, newest first; anything unreadable is no list, and entries
/// that are not reactions are left out.
pub fn read(path: &Path) -> Vec<String> {
    let small = std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= BYTES);
    if !small {
        return vec![];
    }
    let Some(list) = std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<serde_json::Value>>(&b).ok())
    else {
        return vec![];
    };
    let mut out: Vec<String> = Vec::with_capacity(LIMIT);
    for e in list.iter().filter_map(serde_json::Value::as_str) {
        let fits = !e.trim().is_empty() && e.len() <= LONGEST;
        if fits && !out.iter().any(|o| o == e) {
            out.push(e.to_owned());
        }
        if out.len() == LIMIT {
            break;
        }
    }
    out
}

/// Keeps the list. It goes to a file beside the old one first, so a run
/// stopped halfway leaves the old list and never half of the new one.
pub fn keep(path: &Path, recent: &[String]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let next = path.with_extension("json.new");
    std::fs::write(&next, serde_json::to_vec(recent)?)?;
    std::fs::rename(&next, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_kept_and_a_damaged_file_is_no_list() {
        let dir = std::env::temp_dir().join(format!("stellarr-recent-{}", crate::new_message_id()));
        let path = under(&dir, "https://chat.example.test");
        assert!(read(&path).is_empty());
        let list = ["👍".to_owned(), ":zaba:".to_owned()];
        keep(&path, &list).unwrap();
        assert_eq!(read(&path), list);
        // Another address has a list of its own.
        assert!(read(&under(&dir, "https://other.example.test")).is_empty());
        assert!(!path.with_extension("json.new").exists());
        // Unreadable storage is no recents, as on the web.
        let damaged: [&[u8]; 4] = [b"{not json", br#"{"zaba":true}"#, b"", &[0xff, 0xfe]];
        for damaged in damaged {
            std::fs::write(&path, damaged).unwrap();
            assert!(read(&path).is_empty());
        }
        // Entries that are not reactions are left out, and repeats too.
        std::fs::write(&path, r#"["zaba", 7, null, "", "  ", "zaba", "oczko"]"#).unwrap();
        assert_eq!(read(&path), ["zaba", "oczko"]);
        let long = format!(r#"["{}", "ok"]"#, "x".repeat(LONGEST + 1));
        std::fs::write(&path, long).unwrap();
        assert_eq!(read(&path), ["ok"]);
        // A file far bigger than any list is not read at all.
        let big = format!(r#"["ok", "{}"]"#, " ".repeat(BYTES as usize));
        std::fs::write(&path, big).unwrap();
        assert!(read(&path).is_empty());
        // At most the web's 32.
        let many: Vec<String> = (0..40).map(|i| format!(":e{i}:")).collect();
        keep(&path, &many).unwrap();
        assert_eq!(read(&path), many[..LIMIT]);
        // A damaged file is written over by the next list.
        std::fs::write(&path, b"{not json").unwrap();
        keep(&path, &list).unwrap();
        assert_eq!(read(&path), list);
        #[cfg(unix)]
        {
            // A link is no file of ours.
            let link = dir.join("link.json");
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(read(&link).is_empty());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
