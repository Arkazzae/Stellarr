//! How a file from somebody else is saved, whether a message brought it or an
//! activity's page: in the folder the person's downloads go to, as a browser
//! saves it. It keeps the name its sender gave it, made a plain name inside
//! the folder, gets ` (1)` before its extension when that name is taken, never
//! takes another file's place and carries the mark of a file from the
//! internet. Nothing here opens a file.

use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

/// The longest name kept, in bytes: folders take 255, and a number or an
/// engine's ending for a file still arriving has to fit behind it.
const LONGEST: usize = 200;
/// The longest extension kept apart from the rest when a name is shortened.
const LONGEST_EXTENSION: usize = 16;
/// How many files of one name are kept side by side.
const MOST: u32 = 9999;
/// How many files may be on their way into one folder.
const ARRIVING: u32 = 64;

/// Whether `c` has no place in a file's name: what separates folders or means
/// something to a system, control characters, and characters that cannot be
/// seen and could turn the rest of the name around. Chromium's set
/// (`illegal_anywhere_` in `base/i18n/file_util_icu.cc`) has the two joiners as
/// well; they stay here, since scripts and emoji need them.
fn refused(c: char) -> bool {
    c.is_control()
        || r#"<>:"/\|?*"#.contains(c)
        || matches!(c,
            '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

/// A name Windows keeps for a device, or reads settings from in any folder.
fn reserved(name: &str) -> bool {
    let name = name.to_lowercase();
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let port = |start| {
        let mut rest = stem.strip_prefix(start).unwrap_or_default().chars();
        matches!(rest.next(), Some('0'..='9' | '¹' | '²' | '³')) && rest.next().is_none()
    };
    matches!(
        stem,
        "con" | "prn" | "aux" | "nul" | "conin$" | "conout$" | "clock$"
    ) || port("com")
        || port("lpt")
        || matches!(name.as_str(), "desktop.ini" | "thumbs.db")
}

/// Endings whose files Windows acts on as soon as it shows their folder or
/// starts a program beside them, or whose real type it hides. The list is
/// Chromium's `IsShellIntegratedExtension` (`net/base/filename_util_internal.cc`,
/// which names the hole behind each), and as there only Windows saves such a
/// file as `.download`. A `.desktop` file, the shortcut of other systems, keeps
/// its name and is saved without the right to run, as every file here.
fn acts_unopened(extension: &str) -> bool {
    let known = ["lnk", "url", "scf", "local"];
    known.iter().any(|e| extension.eq_ignore_ascii_case(e))
        || extension.starts_with('{') && extension.ends_with('}')
}

/// The name in front of its extension, and the extension: `tar.gz` is one.
fn split(name: &str) -> (&str, Option<&str>) {
    let Some((stem, extension)) = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()) else {
        return (name, None);
    };
    match stem.len().checked_sub(4).filter(|at| *at > 0) {
        Some(at) if stem.as_bytes()[at..].eq_ignore_ascii_case(b".tar") => {
            (&name[..at], Some(&name[at + 1..]))
        }
        _ => (stem, Some(extension)),
    }
}

fn join(stem: &str, extension: Option<&str>) -> String {
    match extension {
        Some(extension) => format!("{stem}.{extension}"),
        None => stem.to_owned(),
    }
}

/// The extension for a file of this type that came without one.
fn extension_of(mime: &str) -> Option<&'static str> {
    Some(match mime.split(';').next()?.trim() {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/avif" => "avif",
        "audio/mpeg" => "mp3",
        "audio/ogg" => "ogg",
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/webm" | "video/webm" => "webm",
        "audio/mp4" => "m4a",
        "video/mp4" => "mp4",
        "application/pdf" => "pdf",
        "application/zip" => "zip",
        _ => return None,
    })
}

fn trimmed(name: &str) -> &str {
    name.trim_matches(|c: char| c == '.' || c.is_whitespace())
}

/// A file name from the one its sender or a page suggests: one name inside
/// the folder, with no separators, control, invisible or reserved characters,
/// no leading or trailing dots or spaces, no name Windows keeps for itself,
/// and at most `LONGEST` bytes. A name without an extension gets the one of
/// its type, `mime`, when that is known.
pub fn safe_name(suggested: &str, mime: &str) -> String {
    let cleaned: String = suggested
        .chars()
        .map(|c| if refused(c) { '_' } else { c })
        .collect();
    let name = match trimmed(&cleaned) {
        "" => "download",
        name => name,
    };
    let (stem, extension) = split(name);
    let extension = match extension {
        Some(e) if cfg!(windows) && acts_unopened(e) => Some("download"),
        Some(e) => Some(e),
        None => extension_of(mime),
    };
    let name = shorten(stem, extension);
    if reserved(&name) {
        format!("_{name}")
    } else {
        name
    }
}

/// The name cut to `LONGEST` bytes on a character boundary, keeping a short
/// extension.
fn shorten(stem: &str, extension: Option<&str>) -> String {
    let name = join(stem, extension);
    if name.len() <= LONGEST {
        return name;
    }
    let cut = |text: &str, room: usize| {
        let end = text.floor_char_boundary(room);
        text[..end]
            .trim_end_matches(|c: char| c == '.' || c.is_whitespace())
            .to_owned()
    };
    match extension.filter(|e| e.len() <= LONGEST_EXTENSION) {
        Some(e) => join(&cut(stem, LONGEST - e.len() - 1), Some(e)),
        None => cut(&name, LONGEST),
    }
}

/// `name` with ` (n)` before its extension; the first is `name` itself.
fn numbered(name: &str, n: u32) -> String {
    if n == 0 {
        return name.to_owned();
    }
    let (stem, extension) = split(name);
    join(&format!("{stem} ({n})"), extension)
}

/// The first of `name`, `name (1)`, … in `dir` that is neither there (not
/// even as a broken link) nor `busy`, a download still under way.
pub fn free_path(dir: &Path, name: &str, busy: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    (0..=MOST)
        .map(|n| dir.join(numbered(name, n)))
        .find(|path| !busy(path) && std::fs::symlink_metadata(path).is_err())
}

/// Makes the first of `names` that is not in `dir` yet, for the person alone
/// and never a program. Only a file made here is written: not one another
/// program makes meanwhile, nor what a link of that name points to.
fn claim(dir: &Path, names: impl Iterator<Item = String>) -> io::Result<(File, PathBuf)> {
    for name in names {
        let path = dir.join(name);
        let mut options = OpenOptions::new();
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        match options.write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((file, path)),
            Err(_) if path.symlink_metadata().is_ok() => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// What a file is called until it is whole. No name [safe_name] gives starts
/// with a dot, so no saved file is ever taken for one of these.
fn arriving(n: u32) -> String {
    format!(".stellarr-{n}.part")
}

/// How many bytes more the person may put on the disk of the folder `dir`,
/// where the system tells it.
pub fn room(dir: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        let disk = rustix::fs::statvfs(dir).ok()?;
        // Some that cannot tell say that they have no size at all.
        (disk.f_blocks > 0).then(|| disk.f_bavail.saturating_mul(disk.f_frsize))
    }
    #[cfg(windows)]
    {
        use std::{os::windows::ffi::OsStrExt, ptr::null_mut};
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        // A folder on another machine has to end with a separator.
        let dir = dir.join("");
        let dir: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
        let mut free = 0;
        // SAFETY: a NUL-terminated name and a place for the answer, both there
        // until it returns; the two answers nobody needs may be null.
        let told = unsafe { GetDiskFreeSpaceExW(dir.as_ptr(), &mut free, null_mut(), null_mut()) };
        (told != 0).then_some(free)
    }
}

/// A file on its way into a folder. It is written beside its place and takes
/// it once it is whole; one that is dropped before leaves nothing.
pub struct Saving {
    name: String,
    /// Locked as long as it is written, which tells it from one that a closed
    /// app left. None once it is in its place.
    part: Option<(File, PathBuf)>,
}
impl Saving {
    /// Starts a file of `size` bytes in `dir`, which is made when it is
    /// missing, to be saved under the `suggested` name or the next free one.
    /// One the disk has no room for is not started.
    pub fn start(dir: &Path, suggested: &str, mime: &str, size: u64) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        if room(dir).is_some_and(|room| room < size) {
            return Err(io::ErrorKind::StorageFull.into());
        }
        let (file, path) = claim(dir, (0..ARRIVING).map(arriving))?;
        // A disk without locks has [tidy] leave the file alone.
        let _ = file.try_lock();
        mark(&path);
        Ok(Self {
            name: safe_name(suggested, mime),
            part: Some((file, path)),
        })
    }
    /// Puts the whole file in its place and returns where that is.
    pub fn finish(mut self) -> io::Result<PathBuf> {
        self.flush()?;
        let Some((_, part)) = &self.part else {
            return Err(io::ErrorKind::NotFound.into());
        };
        // An empty file takes the name first: a rename alone would take the
        // place of whatever has it.
        let dir = part.parent().unwrap_or(Path::new(""));
        let names = (0..=MOST).map(|n| numbered(&self.name, n));
        let (place, path) = claim(dir, names)?;
        drop(place);
        if let Err(e) = std::fs::rename(part, &path) {
            let _ = std::fs::remove_file(&path);
            return Err(e);
        }
        self.part = None;
        Ok(path)
    }
}
impl Write for Saving {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match &mut self.part {
            Some((file, _)) => file.write(bytes),
            None => Err(io::ErrorKind::NotFound.into()),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match &mut self.part {
            Some((file, _)) => file.flush(),
            None => Err(io::ErrorKind::NotFound.into()),
        }
    }
}
impl Drop for Saving {
    fn drop(&mut self) {
        if let Some((file, path)) = self.part.take() {
            drop(file);
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Saves `bytes` in `dir` as [Saving] does.
pub fn save(dir: &Path, suggested: &str, mime: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    let mut saving = Saving::start(dir, suggested, mime, bytes.len() as u64)?;
    saving.write_all(bytes)?;
    saving.finish()
}

/// Removes what an app that was closed left half written in `dir`. A file
/// another copy of the app still writes stays.
pub fn tidy(dir: &Path) {
    for path in (0..ARRIVING).map(|n| dir.join(arriving(n))) {
        // Nothing a link leads to is opened.
        if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
            continue;
        }
        let left = OpenOptions::new().write(true).open(&path);
        if left.is_ok_and(|file| file.try_lock().is_ok()) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Marks a file as one from the internet, as browsers do on Windows and
/// macOS, so the system warns before it runs or opens in full. It says nothing
/// of where the file is from. A mark already there stays, and a disk that
/// keeps none, such as a FAT one, has the file without it. Other systems have
/// no such mark.
#[cfg_attr(not(any(windows, target_os = "macos")), expect(unused_variables))]
pub fn mark(path: &Path) {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        if let Ok(mut mark) = OpenOptions::new().write(true).create_new(true).open(stream) {
            let _ = mark.write_all(b"[ZoneTransfer]\r\nZoneId=3\r\n");
        }
    }
    #[cfg(target_os = "macos")]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        // The flags browsers give a download, when it came and through what.
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let mark = format!("0081;{:08x};Stellarr;", now.map_or(0, |t| t.as_secs()));
        let create = rustix::fs::XattrFlags::CREATE;
        let _ = rustix::fs::setxattr(path, QUARANTINE, mark.as_bytes(), create);
    }
}
#[cfg(target_os = "macos")]
const QUARANTINE: &str = "com.apple.quarantine";

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let name = format!("stellarr-downloads-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }
    fn plain(name: &str) -> String {
        safe_name(name, "")
    }

    #[test]
    fn a_name_stays_as_its_sender_wrote_it() {
        for name in [
            "notatka.txt",
            "Zażółć gęślą jaźń.pdf",
            "archive",
            "a.b.c.tar.gz",
            "Bilans 2026 (kopia).xlsx",
            "写真.jpg",
            "👩‍💻.png",
            "console.txt",
            "com10.log",
            "setup.exe",
        ] {
            assert_eq!(plain(name), name);
        }
    }

    #[test]
    fn a_name_cannot_leave_its_folder_or_hide_what_it_is() {
        for (hostile, safe) in [
            ("../../../evil.sh", "_.._.._evil.sh"),
            ("..\\..\\Windows\\win.ini", "_.._Windows_win.ini"),
            ("/abs/path", "_abs_path"),
            ("C:\\a.txt", "C__a.txt"),
            // A second stream of the file on Windows.
            ("a.txt:Zone.Identifier", "a.txt_Zone.Identifier"),
            ("a\u{7}b\nc\u{0}.txt", "a_b_c_.txt"),
            // Shown as `rachunekexe.pdf` where the turn is followed.
            ("rachunek\u{202e}fdp.exe", "rachunek_fdp.exe"),
            ("a\u{200b}\u{feff}.txt", "a__.txt"),
            (".bashrc", "bashrc"),
            ("..txt", "txt"),
            ("notes. . ", "notes"),
            ("  a.txt\u{a0}", "a.txt"),
            ("CON", "_CON"),
            ("con.txt", "_con.txt"),
            ("Aux .tar.gz", "_Aux .tar.gz"),
            ("lpt1", "_lpt1"),
            ("COM¹.log", "_COM¹.log"),
            ("Desktop.ini", "_Desktop.ini"),
            ("", "download"),
            (" .. ", "download"),
            ("///", "___"),
        ] {
            assert_eq!(plain(hostile), safe, "{hostile:?}");
        }
        // Only Windows acts on a shortcut it was never asked to open.
        let shortcut = if cfg!(windows) { "a.download" } else { "a.LNK" };
        assert_eq!(plain("a.LNK"), shortcut);
    }

    #[test]
    fn a_long_name_is_cut_before_its_extension() {
        for (name, end) in [
            (format!("{}.txt", "ą".repeat(300)), "ą.txt"),
            (format!("{}.tar.gz", "x".repeat(300)), "x.tar.gz"),
            (format!("a.{}", "y".repeat(300)), "y"),
            ("z".repeat(300), "z"),
            (
                format!("{}. {}.txt", "x".repeat(194), "y".repeat(50)),
                "x.txt",
            ),
        ] {
            let name = plain(&name);
            assert!(name.len() <= LONGEST && name.ends_with(end), "{name}");
            // With a number it is still a name a folder takes.
            assert!(numbered(&name, MOST).len() <= 255 - ".crdownload".len());
        }
    }

    #[test]
    fn only_a_name_without_an_extension_gets_its_types() {
        assert_eq!(safe_name("zdjęcie", "image/jpeg"), "zdjęcie.jpg");
        assert_eq!(safe_name("", "audio/webm;codecs=opus"), "download.webm");
        assert_eq!(safe_name("dane", "application/octet-stream"), "dane");
        assert_eq!(safe_name("dane", ""), "dane");
        assert_eq!(safe_name("a.txt", "image/png"), "a.txt");
    }

    #[test]
    fn nothing_is_overwritten_and_the_next_one_gets_a_number() {
        let dir = folder("numbers").join("made");
        let save = |name: &str, data: &str| {
            let path = save(&dir, name, "", data.as_bytes()).unwrap();
            assert_eq!(path.parent(), Some(dir.as_path()));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), data);
            path.file_name().unwrap().to_str().unwrap().to_owned()
        };
        assert_eq!(save("a.txt", "one"), "a.txt");
        assert_eq!(save("a.txt", "two"), "a (1).txt");
        assert_eq!(save("a.txt", "three"), "a (2).txt");
        assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"one");
        assert_eq!(save("b.tar.gz", ""), "b.tar.gz");
        assert_eq!(save("b.tar.gz", ""), "b (1).tar.gz");
        assert_eq!(save("c", ""), "c");
        assert_eq!(save("c", ""), "c (1)");
        // A folder of that name is in the way as well.
        std::fs::create_dir(dir.join("d.txt")).unwrap();
        assert_eq!(save("d.txt", "four"), "d (1).txt");
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, symlink};
            // Neither a script nor a launcher can be started as it lies.
            for name in ["a.txt", "a.sh", "a.desktop", "a.AppImage"] {
                let _ = save(name, "");
                let mode = dir.join(name).metadata().unwrap().mode();
                assert_eq!(mode & 0o7777, 0o600, "{name}");
            }
            // Nor is a link followed, even one that leads nowhere.
            symlink(dir.join("elsewhere"), dir.join("e.txt")).unwrap();
            assert_eq!(save("e.txt", "five"), "e (1).txt");
            assert!(!dir.join("elsewhere").exists());
        }
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    fn inside(dir: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(dir).unwrap();
        let name = |e: io::Result<std::fs::DirEntry>| e.unwrap().file_name();
        let mut names: Vec<_> = entries.map(|e| name(e).into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn a_file_is_in_its_place_only_once_it_is_whole() {
        let dir = folder("whole");
        let mut first = Saving::start(&dir, "a.txt", "", 3).unwrap();
        let mut second = Saving::start(&dir, "a.txt", "", 3).unwrap();
        first.write_all(b"on").unwrap();
        second.write_all(b"two").unwrap();
        assert_eq!(inside(&dir), [".stellarr-0.part", ".stellarr-1.part"]);
        // The one that is whole first has the plain name.
        assert_eq!(second.finish().unwrap(), dir.join("a.txt"));
        first.write_all(b"e").unwrap();
        assert_eq!(first.finish().unwrap(), dir.join("a (1).txt"));
        let broken = Saving::start(&dir, "b.txt", "", 3).unwrap();
        assert_eq!(inside(&dir).len(), 3);
        drop(broken);
        assert_eq!(inside(&dir), ["a (1).txt", "a.txt"]);
        assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"two");
        assert_eq!(std::fs::read(dir.join("a (1).txt")).unwrap(), b"one");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_what_a_closed_app_left_is_tidied_away() {
        let dir = folder("tidy");
        let mut going = Saving::start(&dir, "a.txt", "", 9).unwrap();
        going.write_all(b"half").unwrap();
        for name in [".stellarr-1.part", ".stellarr-x.part", "stellarr-2.part"] {
            std::fs::write(dir.join(name), "left").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink("stellarr-2.part", dir.join(".stellarr-3.part")).unwrap();
        tidy(&dir);
        let mut left = inside(&dir);
        left.retain(|name| name != ".stellarr-3.part");
        let stays = [".stellarr-0.part", ".stellarr-x.part", "stellarr-2.part"];
        assert_eq!(left, stays);
        assert_eq!(std::fs::read(dir.join("stellarr-2.part")).unwrap(), b"left");
        assert_eq!(going.finish().unwrap(), dir.join("a.txt"));
        tidy(&dir.join("nowhere"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_page_gets_the_first_name_not_in_use() {
        let dir = folder("pages");
        std::fs::create_dir_all(&dir).unwrap();
        let first = free_path(&dir, "probe.txt", |_| false).unwrap();
        assert_eq!(first, dir.join("probe.txt"));
        std::fs::write(&first, "kept").unwrap();
        let second = free_path(&dir, "probe.txt", |_| false).unwrap();
        assert_eq!(second, dir.join("probe (1).txt"));
        let third = free_path(&dir, "probe.txt", |p| p == second).unwrap();
        assert_eq!(third, dir.join("probe (2).txt"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_saved_file_is_marked_as_one_from_the_internet() {
        let dir = folder("mark");
        let read = |path: &Path| {
            let mut mark = [0; 64];
            let size = rustix::fs::getxattr(path, QUARANTINE, &mut mark).unwrap();
            String::from_utf8(mark[..size].to_vec()).unwrap()
        };
        let path = save(&dir, "a.txt", "", b"data").unwrap();
        let mark = read(&path);
        assert!(mark.starts_with("0081;") && mark.ends_with(";Stellarr;"));
        assert_eq!(std::fs::read(&path).unwrap(), b"data");
        // A mark already there stays.
        super::mark(&path);
        assert_eq!(read(&path), mark);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_saved_file_is_marked_as_one_from_the_internet() {
        let dir = folder("mark");
        let stream = |path: &Path| {
            let mut stream = path.as_os_str().to_owned();
            stream.push(":Zone.Identifier");
            stream
        };
        let path = save(&dir, "a.txt", "", b"data").unwrap();
        let mark = std::fs::read_to_string(stream(&path)).unwrap();
        assert_eq!(mark, "[ZoneTransfer]\r\nZoneId=3\r\n");
        assert_eq!(std::fs::read(&path).unwrap(), b"data");
        // One a browser's engine left says more and stays.
        std::fs::write(
            stream(&path),
            "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=about:internet\r\n",
        )
        .unwrap();
        super::mark(&path);
        assert!(
            std::fs::read_to_string(stream(&path))
                .unwrap()
                .contains("HostUrl")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
