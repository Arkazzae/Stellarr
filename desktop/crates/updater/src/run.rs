//! Starts other programs: the system's own, that unpack and check, and the
//! app's executable.

use crate::{
    Place, Version,
    place::{EXE, Kind},
};
use std::{
    io::{self, Read},
    path::Path,
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

/// Runs a program to its end without a window, and gives how it ended and what
/// it said on its standard output. One that takes longer than `patience` is
/// stopped, and gives nothing.
pub(crate) fn run(command: &mut Command, patience: Duration) -> Option<(ExitStatus, String)> {
    run_on(command, Stdio::null(), patience)
}

/// The same for a program that reads something.
pub(crate) fn run_on(
    command: &mut Command,
    input: Stdio,
    patience: Duration,
) -> Option<(ExitStatus, String)> {
    quiet(command);
    let command = command.stdin(input).stderr(Stdio::null());
    let mut child = spawn(command.stdout(Stdio::piped())).ok()?;
    let mut out = child.stdout.take()?;
    // Read as it comes, or a program with much to say waits forever.
    let said = thread::spawn(move || {
        let mut said = vec![];
        let _ = out.read_to_end(&mut said);
        String::from_utf8_lossy(&said).into_owned()
    });
    let status = wait(&mut child, patience)?;
    Some((status, said.join().unwrap_or_default()))
}

/// Starts the program. For the moment another thread takes to start one of its
/// own, that one holds every file this process writes, and a file that is
/// being written does not run.
pub(crate) fn spawn(command: &mut Command) -> io::Result<Child> {
    for _ in 0..100 {
        match command.spawn() {
            Err(error) if error.kind() == io::ErrorKind::ExecutableFileBusy => {
                thread::sleep(Duration::from_millis(20));
            }
            done => return done,
        }
    }
    command.spawn()
}

fn wait(child: &mut Child, patience: Duration) -> Option<ExitStatus> {
    let until = Instant::now() + patience;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < until => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Whether the program ran and said that all went well.
pub(crate) fn succeeds(command: &mut Command, patience: Duration) -> bool {
    run(command, patience).is_some_and(|(status, _)| status.success())
}

/// A console program gets no console window of its own.
#[cfg_attr(not(windows), expect(unused_variables))]
fn quiet(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
}

/// Whether what stands at `app` starts on this system and is that version. It
/// is asked before anything takes the place of a copy that works.
pub(crate) fn says(place: &Place, app: &Path, version: Version) -> bool {
    let mut command = Command::new(place.exe(app));
    tidy(place, &mut command);
    // An antivirus looks through a new program before it runs.
    let said = run(command.arg("--version"), Duration::from_secs(60));
    let name = EXE.trim_end_matches(".exe");
    said.is_some_and(|(status, said)| {
        status.success() && said.trim_end() == format!("{name} {version}")
    })
}

/// Starts the app that stands in its place, on its own.
pub(crate) fn launch(place: &Place) -> io::Result<Child> {
    let mut command = match place.kind {
        // As from the Finder: a program started by another counts as that one
        // when macOS asks who may use the microphone.
        Kind::Mac => {
            let mut open = Command::new("/usr/bin/open");
            open.args(["-W", "-n"]).arg(&place.app);
            open
        }
        _ => Command::new(place.exe(&place.app)),
    };
    tidy(place, &mut command);
    if place.kind == Kind::AppImage {
        leave_mount();
    }
    spawn(command.stdin(Stdio::null()))
}

/// Takes away what an AppImage's runtime told the program that starts this
/// one: it is about another file.
fn tidy(place: &Place, command: &mut Command) {
    if place.kind != Kind::AppImage {
        return;
    }
    for name in ["APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
        command.env_remove(name);
    }
    if place.unpacked {
        command.env("APPIMAGE_EXTRACT_AND_RUN", "1");
    }
}

/// An AppImage stays mounted as long as somebody holds a pipe of its
/// runtime's, which every program it starts inherits. The next version must
/// not hold the last one's.
fn leave_mount() {
    #[cfg(target_os = "linux")]
    for entry in std::fs::read_dir("/proc/self/fd")
        .into_iter()
        .flatten()
        .flatten()
    {
        use std::os::fd::BorrowedFd;
        let number = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse().ok());
        let Some(number) = number.filter(|number: &i32| *number > 2) else {
            continue;
        };
        // SAFETY: the number was open a moment ago. Should another thread have
        // closed it since, the call fails, or marks a file as not inherited,
        // which all of this program's own are anyway.
        let file = unsafe { BorrowedFd::borrow_raw(number) };
        let _ = rustix::io::fcntl_setfd(file, rustix::io::FdFlags::CLOEXEC);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn shell(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn a_program_is_heard_out_and_not_waited_for_forever() {
        let second = Duration::from_secs(20);
        // More than a pipe holds.
        let much = run(&mut shell("head -c 300000 /dev/zero | tr '\\0' x"), second);
        assert_eq!(much.unwrap().1.len(), 300_000);
        assert!(!succeeds(&mut shell("exit 3"), second));
        assert!(!succeeds(&mut Command::new("/none"), second));
        let begun = Instant::now();
        assert!(run(&mut shell("exec sleep 60"), Duration::from_millis(100)).is_none());
        assert!(begun.elapsed() < second);
    }

    #[test]
    fn only_the_version_that_was_promised_will_do() {
        use std::os::unix::fs::PermissionsExt;
        let folder = crate::testing::Folder::new();
        let app = folder.path("Stellarr.AppImage");
        let place = Place {
            kind: Kind::AppImage,
            app: app.clone(),
            unpacked: false,
        };
        let says = |script: &str| {
            std::fs::write(&app, format!("#!/bin/sh\n{script}\n")).unwrap();
            let mode = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(&app, mode).unwrap();
            super::says(&place, &app, Version(0, 2, 0))
        };
        assert!(says("[ $1 = --version ] && echo stellarr-desktop 0.2.0"));
        assert!(!says("echo stellarr-desktop 0.2.1"));
        assert!(!says("echo stellarr-desktop 0.2.0; exit 1"));
        assert!(!says("exit 127"));
    }
}
