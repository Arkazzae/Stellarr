//! Shows a file the app saved, in the system's file manager.
use std::path::Path;

/// Opens the folder of `file` with the file marked in it, and gives whether
/// anything could be started.
#[cfg(any(windows, target_os = "macos"))]
pub fn show(file: &Path) -> bool {
    use std::process::Command;
    #[cfg(windows)]
    let started = {
        use std::os::windows::process::CommandExt;
        // Explorer reads its own quotes, only around the path; no name on
        // Windows has one in it.
        let marked = format!("/select,\"{}\"", file.display());
        Command::new("explorer").raw_arg(marked).spawn()
    };
    #[cfg(target_os = "macos")]
    let started = Command::new("/usr/bin/open").arg("-R").arg(file).spawn();
    let Ok(mut child) = started else {
        return false;
    };
    // Somebody has to take in that it ended.
    std::thread::spawn(move || child.wait());
    true
}

/// Opens the folder of `file`: file managers on Linux have no command to mark
/// one in it that all of them know.
#[cfg(not(any(windows, target_os = "macos")))]
pub fn show(file: &Path) -> bool {
    let folder = file.parent();
    folder.is_some_and(|folder| open::that_detached(folder).is_ok())
}
