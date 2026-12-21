//! Where a download the page starts is saved: the folder the app chose, under
//! a plain name made from the page's, never over a file already there or one
//! still arriving.

use std::path::{Path, PathBuf};

/// The longest name kept, in bytes.
const LONGEST: usize = 120;
/// The longest extension kept apart from the rest when a name is shortened.
const LONGEST_EXTENSION: usize = 16;

/// A file name from the page's suggestion: one name inside the folder, with
/// no separators, control or reserved characters, no leading or trailing
/// dots or spaces, no device name of Windows, and at most `LONGEST` bytes.
pub(crate) fn safe_name(suggested: &str) -> String {
    let cleaned: String = suggested
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut name = cleaned
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_owned();
    if name.len() > LONGEST {
        name = shorten(&name);
    }
    if name.is_empty() {
        return "download".into();
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit();
    if device { format!("_{name}") } else { name }
}

/// The name cut to `LONGEST` bytes on a character boundary, keeping a short
/// extension.
fn shorten(name: &str) -> String {
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && extension.len() <= LONGEST_EXTENSION => {
            (stem, Some(extension))
        }
        _ => (name, None),
    };
    let room = LONGEST - extension.map_or(0, |e| e.len() + 1);
    let mut end = room.min(stem.len());
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    let stem = stem[..end].trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    match extension {
        Some(extension) => format!("{stem}.{extension}"),
        None => stem.to_owned(),
    }
}

/// `name` with ` (n)` before its extension; the first is `name` itself.
fn numbered(name: &str, n: u32) -> String {
    if n <= 1 {
        return name.to_owned();
    }
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => format!("{stem} ({n}).{extension}"),
        _ => format!("{name} ({n})"),
    }
}

/// The first of `name`, `name (2)`, … in `dir` that is neither there (not
/// even as a broken link) nor `busy`, a download still under way.
pub(crate) fn free_path(dir: &Path, name: &str, busy: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    (1..=9999)
        .map(|n| dir.join(numbered(name, n)))
        .find(|path| !busy(path) && std::fs::symlink_metadata(path).is_err())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_names_become_plain_names_in_the_folder() {
        assert_eq!(safe_name("probe.txt"), "probe.txt");
        assert_eq!(safe_name("Zażółć gęślą.pdf"), "Zażółć gęślą.pdf");
        for hostile in [
            "../../etc/passwd",
            "..\\..\\Windows\\win.ini",
            "/abs/path",
            "a\u{7}b\nc\u{0}.txt",
        ] {
            let name = safe_name(hostile);
            assert!(!name.contains(['/', '\\']), "{name}");
            assert!(!name.starts_with('.'), "{name}");
            assert!(!name.chars().any(char::is_control), "{name}");
        }
        assert_eq!(safe_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_name(".bashrc"), "bashrc");
        assert_eq!(safe_name("notes. "), "notes");
        for empty in ["", "...", " . ", "\u{0}"] {
            assert_ne!(safe_name(empty), "", "{empty:?}");
        }
        assert_eq!(safe_name(""), "download");
        assert_eq!(safe_name("CON.txt"), "_CON.txt");
        assert_eq!(safe_name("lpt1"), "_lpt1");
        assert_eq!(safe_name("console.txt"), "console.txt");
        assert_eq!(safe_name("abą.txt"), "abą.txt");
        let long = format!("{}.txt", "ą".repeat(100));
        let name = safe_name(&long);
        assert!(name.len() <= LONGEST && name.ends_with(".txt"), "{name}");
        assert!(safe_name(&"x".repeat(500)).len() <= LONGEST);
    }

    #[test]
    fn a_new_download_never_takes_a_name_in_use() {
        let dir =
            std::env::temp_dir().join(format!("stellarr-engine-downloads-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first = free_path(&dir, "probe.txt", |_| false).unwrap();
        assert_eq!(first, dir.join("probe.txt"));
        std::fs::write(&first, "kept").unwrap();
        let second = free_path(&dir, "probe.txt", |_| false).unwrap();
        assert_eq!(second, dir.join("probe (2).txt"));
        let third = free_path(&dir, "probe.txt", |p| p == second).unwrap();
        assert_eq!(third, dir.join("probe (3).txt"));
        assert_eq!(
            free_path(&dir, "archive", |_| false).unwrap(),
            dir.join("archive")
        );
        assert_eq!(numbered("archive", 2), "archive (2)");
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "kept");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
