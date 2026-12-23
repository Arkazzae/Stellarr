//! The one file a person sends: what the app runs on, then the log before
//! this one and this one, looked through once more for what is nobody
//! else's. The app writes it at a press, and `--logs` for an app that does
//! not start, so nothing here needs a window or a graphics card.
use super::{CAP, Fact, NAME, OLD, current, flush, home, scrub, stamp};
use std::{
    env, fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::SystemTime,
};

/// The app and the system it was built for.
pub(super) fn app(version: &str) -> String {
    let (os, arch) = (env::consts::OS, env::consts::ARCH);
    format!("stellarr-desktop {version} ({os} {arch}{})", package())
}

/// Saves the file in the person's downloads folder, and gives where it is.
pub fn save(version: &str) -> io::Result<PathBuf> {
    flush();
    let used = current().as_ref().map(|log| log.path.clone());
    let dir = match used {
        Some(path) => path.parent().map(Path::to_path_buf),
        None => home(),
    };
    let read = |name: &str| {
        let file = dir.as_ref().map(|dir| fs::File::open(dir.join(name)));
        let mut bytes = Vec::new();
        if let Some(Ok(file)) = file {
            // Twice the cap: a line may have gone past it.
            let _ = file.take(2 * CAP).read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let text = compose(&about(version), &read(OLD), &read(NAME));
    let to = crate::system::downloads().ok_or(io::ErrorKind::NotFound)?;
    let name = named(&jiff::Zoned::now());
    stellarr_downloads::save(&to, &name, "text/plain", text.as_bytes())
}

/// `stellarr-logi-2026-12-23-1015.txt`, by the clock on the person's wall.
fn named(now: &jiff::Zoned) -> String {
    format!("stellarr-logi-{}.txt", now.strftime("%Y-%m-%d-%H%M"))
}

/// What the file holds. `about` is asked now, the rest of its top is what
/// the logs last said of it.
fn compose(about: &[(&str, String)], old: &str, log: &str) -> String {
    let mut out = String::from("Stellarr\n");
    let mut row = |label: &str, told: &str| {
        out += &format!("{label}: {}\n", scrub(told));
    };
    row("saved", &stamp(SystemTime::now()));
    for (label, told) in about {
        row(label, told);
    }
    for fact in Fact::ALL {
        match last(fact, log).or_else(|| last(fact, old)) {
            Some((at, told)) => row(&format!("{} (since {at})", fact.label()), told),
            None => row(fact.label(), "not in the log"),
        }
    }
    for (name, text) in [(OLD, old), (NAME, log)] {
        out += &format!("\n== {name} ==\n");
        for line in text.lines() {
            out += &scrub(line);
            out.push('\n');
        }
    }
    out
}

/// The last time a log said this, and what.
fn last(fact: Fact, log: &str) -> Option<(&str, &str)> {
    log.lines().rev().find_map(|line| {
        let (at, text) = line.split_once(' ')?;
        let told = text.strip_prefix(fact.label())?.strip_prefix(": ")?;
        Some((at, told))
    })
}

fn about(version: &str) -> Vec<(&'static str, String)> {
    vec![
        ("app", app(version)),
        ("system", system()),
        ("desktop", desktop()),
        ("sound server", sound()),
        ("FFmpeg", ffmpeg().into()),
    ]
}

/// Which package the app came in, as its `packaged` file says it. Without
/// one it is a build of somebody's own, or a package older than that file.
fn package() -> String {
    let beside = || {
        let exe = env::current_exe().ok()?;
        // In a bundle of macOS' only code may lie beside the executable.
        let near = ["packaged", "../Resources/packaged"];
        let mut near = near.iter().map(|near| exe.with_file_name(near));
        let told = near.find_map(|file| fs::read_to_string(file).ok())?;
        let format = told.lines().find_map(|line| line.strip_prefix("format="))?;
        let known = [
            "appimage",
            "deb",
            "rpm",
            "pacman",
            "installer",
            "portable",
            "macos",
        ];
        let known = known.into_iter().find(|known| *known == format.trim())?;
        Some(format!(", {known}"))
    };
    beside().unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn system() -> String {
    let release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    format!("{}, Linux {}", distribution(&release), kernel.trim())
}

/// The distribution's name for itself.
#[cfg(any(target_os = "linux", test))]
fn distribution(release: &str) -> &str {
    let named = |key: &str| {
        let line = release.lines().find_map(|line| line.strip_prefix(key));
        line.map(|name: &str| name.trim_matches('"'))
    };
    named("PRETTY_NAME=")
        .or_else(|| named("ID="))
        .unwrap_or("a distribution without a name")
}

#[cfg(windows)]
fn system() -> String {
    let read = |name: &str| crate::system::windows_version(name).unwrap_or_default();
    // Windows 11 still calls itself 10 there; its builds begin at 22000.
    format!(
        "{} {}, build {}",
        read("ProductName"),
        read("DisplayVersion"),
        read("CurrentBuild")
    )
}

#[cfg(target_os = "macos")]
fn system() -> String {
    let process = objc2_foundation::NSProcessInfo::processInfo();
    format!("macOS {}", process.operatingSystemVersionString())
}

/// The desktop and how it shows windows, which only Linux has a choice of.
fn desktop() -> String {
    if !cfg!(target_os = "linux") {
        return "the system's".into();
    }
    let told = |name: &str| env::var(name).ok().filter(|value| !value.is_empty());
    let shows = match (told("WAYLAND_DISPLAY"), told("DISPLAY")) {
        (Some(_), Some(_)) => "Wayland with X11",
        (Some(_), None) => "Wayland",
        (None, Some(_)) => "X11",
        (None, None) => "no display",
    };
    let name = told("XDG_CURRENT_DESKTOP").unwrap_or_else(|| "a desktop without a name".into());
    format!("{name}, {shows}")
}

/// What plays the sound, by the sockets a Linux sound server listens on.
fn sound() -> String {
    if !cfg!(target_os = "linux") {
        return "the system's".into();
    }
    let runtime = env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let there = |name: &str| runtime.as_ref().is_some_and(|dir| dir.join(name).exists());
    match (there("pipewire-0"), there("pulse/native")) {
        (true, true) => "PipeWire, also as PulseAudio",
        (true, false) => "PipeWire alone",
        (false, true) => "PulseAudio",
        (false, false) => "none found, so ALSA",
    }
    .into()
}

fn ffmpeg() -> &'static str {
    let beside = env::current_exe().ok();
    let beside = beside.as_deref().and_then(Path::parent);
    match crate::voice::first_ffmpeg() {
        Some(path) if path.parent() == beside => "with the app",
        Some(_) => "the system's",
        None => "none",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_says_what_the_app_runs_on_and_holds_nothing_of_anybodys() {
        let old = "2026-12-22T10:00:00Z start stellarr-desktop 0.1.0 (linux x86_64)\n\
            2026-12-22T10:00:01Z certificate trusted for https://planted.example.org: 0A:1B:2C:3D:4E:5F:60:71:82 (before: none)\n\
            2026-12-22T10:00:02Z graphics: Planet Radeon, Wayland\n\
            2026-12-22T10:00:03Z server version: 0.6.0\n";
        let log = "2026-12-23T10:00:00Z server version: 0.7.0\n\
            2026-12-23T10:00:01Z fatal: /home/planted/x wss://planted.example.org/hubs?key=planted planted@example.org\n";
        let about = [("system", "Fedora in /home/planted".to_owned())];
        let text = compose(&about, old, log);
        assert!(!text.contains("planted"), "{text}");
        // The top names each thing once, as it was last.
        let (top, logs) = text.split_once("\n== stellarr.old.log ==\n").unwrap();
        assert!(top.starts_with("Stellarr\nsaved: 2"));
        assert!(top.contains("\nsystem: Fedora in ~\n"));
        assert!(top.contains("\ngraphics (since 2026-12-22T10:00:02Z): Planet Radeon, Wayland\n"));
        assert!(top.contains("\nserver version (since 2026-12-23T10:00:00Z): 0.7.0"));
        assert!(top.contains("\nactivity engine: not in the log"));
        // The older log comes first.
        let (before, now) = logs.split_once("\n== stellarr.log ==\n").unwrap();
        assert!(before.contains("0.1.0") && before.contains("trusted for the server: …"));
        assert!(now.contains("fatal: ~/x the server/hubs …"));
    }

    #[test]
    fn the_file_is_named_by_the_clock_and_the_system_by_its_own_word() {
        let at: jiff::Zoned = "2026-12-23T01:05:09+01:00[Europe/Warsaw]".parse().unwrap();
        assert_eq!(named(&at), "stellarr-logi-2026-12-23-0105.txt");
        assert_eq!(
            distribution("ID=fedora\nPRETTY_NAME=\"Fedora Linux 43\"\n"),
            "Fedora Linux 43"
        );
        assert_eq!(distribution("ID=arch\n"), "arch");
        // Asked of this computer, each has an answer.
        for (label, told) in super::about("0.0.0") {
            assert!(!told.trim().is_empty(), "{label}");
        }
    }
}
