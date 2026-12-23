use crate::{Digest, Reason};
use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
};

/// The app's executable, in every package.
#[cfg(windows)]
pub(crate) const EXE: &str = "stellarr-desktop.exe";
#[cfg(not(windows))]
pub(crate) const EXE: &str = "stellarr-desktop";
/// Where the deb, the rpm and the Arch package put the app.
const INSTALLED: &str = "/usr/lib/stellarr";
/// The program of theirs that installs a new version, as root.
const INSTALL: &str = "/usr/lib/stellarr/stellarr-install-update";
/// What runs it, once the person gave the password.
const PKEXEC: &str = "/usr/bin/pkexec";

/// The packages the app comes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Installer,
    Portable,
    AppImage,
    Deb,
    Rpm,
    Pacman,
    Mac,
}

impl Kind {
    /// Its name in the manifest.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Installer => "windows-x64-installer",
            Kind::Portable => "windows-x64-portable",
            Kind::AppImage => "linux-x64-appimage",
            Kind::Deb => "linux-x64-deb",
            Kind::Rpm => "linux-x64-rpm",
            Kind::Pacman => "linux-x64-pacman",
            Kind::Mac => "macos-arm64",
        }
    }

    /// The kind a package names as `format=` in its file `packaged`.
    pub fn of_packaged(text: &str) -> Option<Kind> {
        let format = text.lines().find_map(|line| line.strip_prefix("format="))?;
        Some(match format.trim_end() {
            "installer" => Kind::Installer,
            "portable" => Kind::Portable,
            "appimage" => Kind::AppImage,
            "deb" => Kind::Deb,
            "rpm" => Kind::Rpm,
            "pacman" => Kind::Pacman,
            "macos" => Kind::Mac,
            _ => return None,
        })
    }

    /// Whether the system's package manager installs it, with the
    /// administrator's password.
    pub fn managed(self) -> bool {
        matches!(self, Kind::Deb | Kind::Rpm | Kind::Pacman)
    }

    /// How much room a package of that size takes besides itself, until the new
    /// version is there.
    pub(crate) fn unpacked(self, size: u64) -> u64 {
        match self {
            Kind::Installer | Kind::Portable | Kind::Mac => size * 3,
            Kind::Deb | Kind::Rpm | Kind::Pacman => size,
            Kind::AppImage => 0,
        }
    }

    /// Whether an ordinary start may take a version that stands ready. Where
    /// the system asks the person something then, only their press does.
    pub fn at_start(self) -> bool {
        matches!(self, Kind::Installer | Kind::Portable | Kind::AppImage)
    }
}

/// The package this copy came in, and where it stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub kind: Kind,
    /// What a new version takes the place of: the app's folder on Windows, the
    /// AppImage's file, the bundle on macOS.
    pub app: PathBuf,
    /// An AppImage that unpacked itself to run, on a system without FUSE.
    pub(crate) unpacked: bool,
}

/// Where the parts of a change of version stand, all on the app's own disk, so
/// that they change places without being copied.
#[derive(Debug, PartialEq)]
pub(crate) struct Stage {
    /// The new version, ready to run.
    pub next: PathBuf,
    /// The one before, until the new one has started.
    pub previous: PathBuf,
    /// A folder that holds both and nothing else.
    pub folder: Option<PathBuf>,
}

impl Place {
    /// Nothing for a build of somebody's own, or a package this one knows
    /// nothing of.
    pub fn of_this_copy() -> Option<Place> {
        // The kinds are of these processors alone.
        let built = cfg!(all(
            target_arch = "x86_64",
            any(windows, target_os = "linux")
        )) || cfg!(all(target_arch = "aarch64", target_os = "macos"));
        let exe = std::env::current_exe().ok().filter(|_| built)?;
        // Not on Windows, where that writes a path in a way few programs read.
        #[cfg(unix)]
        let exe = exe.canonicalize().ok()?;
        Place::at(&exe, |name| std::env::var_os(name))
    }

    fn at(exe: &Path, var: impl Fn(&str) -> Option<OsString>) -> Option<Place> {
        let folder = exe.parent()?;
        // codesign takes everything beside a bundle's executable for code.
        let packaged = [
            folder.join("packaged"),
            folder.join("../Resources/packaged"),
        ];
        let packaged = packaged.iter().find(|file| file.is_file())?;
        if fs::metadata(packaged).ok()?.len() > 4096 {
            return None;
        }
        let kind = Kind::of_packaged(&fs::read_to_string(packaged).ok()?)?;
        let mut unpacked = false;
        let app = match kind {
            Kind::Installer | Kind::Portable => folder.to_owned(),
            Kind::AppImage => {
                // Its runtime says where the file is and where it opened it.
                let inside = PathBuf::from(var("APPDIR")?).canonicalize().ok()?;
                let image = PathBuf::from(var("APPIMAGE")?);
                let known = exe.starts_with(&inside) && image.is_absolute();
                let name = inside.file_name()?.to_string_lossy();
                unpacked = name.starts_with("appimage_extracted_");
                known.then(|| image.canonicalize().ok())??
            }
            Kind::Deb | Kind::Rpm | Kind::Pacman => {
                let own = Path::new(INSTALLED);
                (folder == own).then(|| own.to_owned())?
            }
            Kind::Mac => {
                let bundle = folder.parent()?.parent()?;
                let whole = folder.ends_with("Contents/MacOS");
                let named = bundle.extension().is_some_and(|name| name == "app");
                (whole && named).then(|| bundle.to_owned())?
            }
        };
        Some(Place {
            kind,
            app,
            unpacked,
        })
    }

    /// What would keep a new version from being put here, so that nobody waits
    /// for a download that comes to nothing.
    pub(crate) fn obstacle(&self) -> Option<Reason> {
        let folder = match self.kind {
            // A password would not help where the system is one whole that
            // nobody writes to.
            Kind::Deb | Kind::Rpm | Kind::Pacman if read_only(&self.app) => {
                return Some(Reason::Folder);
            }
            Kind::Deb | Kind::Rpm | Kind::Pacman => {
                let asks = Path::new(INSTALL).is_file() && Path::new(PKEXEC).is_file();
                return (!asks).then_some(Reason::NoPrompt);
            }
            Kind::Installer | Kind::Portable => &self.app,
            Kind::AppImage | Kind::Mac => self.app.parent()?,
        };
        // macOS runs an app opened where it was downloaded from a hidden
        // copy, and one opened in its disk image from there, wherever that is
        // mounted. No file is tried in an image: macOS may ask the person
        // about the app that does.
        let mac = self.kind == Kind::Mac;
        let hidden = |part: std::path::Component| part.as_os_str() == "AppTranslocation";
        if mac && (self.app.components().any(hidden) || read_only(folder)) {
            return Some(Reason::Moved);
        }
        match writable(folder) {
            true => None,
            false if mac && folder.starts_with("/Volumes") => Some(Reason::Moved),
            false => Some(Reason::Folder),
        }
    }

    /// The executable of the app that stands at `app`.
    pub(crate) fn exe(&self, app: &Path) -> PathBuf {
        match self.kind {
            Kind::AppImage => app.to_owned(),
            Kind::Mac => app.join("Contents/MacOS").join(EXE),
            _ => app.join(EXE),
        }
    }

    /// Where a package is written while it comes. `updates` is the app's
    /// folder for that, on this computer and of this person.
    pub(crate) fn part(&self, updates: &Path, digest: Digest) -> PathBuf {
        let digest = &digest.to_string()[..16];
        match self.kind {
            // Beside the one it takes the place of. Others who use the same
            // file have theirs under another name.
            Kind::AppImage => self.beside(&format!("{digest}-{}.part", user())),
            _ => updates.join(format!("{digest}.part")),
        }
    }

    /// The packages that are written there, whole or not.
    pub(crate) fn parts(&self, updates: &Path) -> Vec<PathBuf> {
        let one = Digest::of(b"");
        let part = self.part(updates, one);
        let name = part.file_name().unwrap_or_default().to_string_lossy();
        let around = name.split_once(&one.to_string()[..16]);
        let (start, end) = around.unwrap_or_default();
        let folder = part.parent().unwrap_or(updates);
        let found = fs::read_dir(folder).into_iter().flatten().flatten();
        let ours = found.filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with(start) && name.ends_with(end)
        });
        ours.map(|entry| entry.path()).collect()
    }

    pub(crate) fn stage(&self, updates: &Path) -> Stage {
        let folder = match self.kind {
            Kind::Installer | Kind::Portable => self.app.join(".update"),
            Kind::AppImage => {
                return Stage {
                    next: self.beside("next"),
                    previous: self.beside("previous"),
                    folder: None,
                };
            }
            Kind::Mac if !together(updates, &self.app) => self.beside("update"),
            _ => updates.join("stage"),
        };
        Stage {
            next: folder.join("next"),
            previous: folder.join("previous"),
            folder: Some(folder),
        }
    }

    /// A hidden name beside the app's own: `.Stellarr.AppImage.next`.
    fn beside(&self, end: &str) -> PathBuf {
        let mut name = OsString::from(".");
        name.push(self.app.file_name().unwrap_or_default());
        name.push(format!(".{end}"));
        self.app.with_file_name(name)
    }

    /// The program that installs a package as root, and what starts it.
    pub(crate) fn install(&self) -> [&'static str; 2] {
        [PKEXEC, INSTALL]
    }
}

/// Whether this person can put files in the folder.
fn writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".stellarr-{}.probe", std::process::id()));
    let made = OpenOptions::new().write(true).create_new(true).open(&probe);
    let _ = fs::remove_file(probe);
    made.is_ok()
}

/// Whether the folder is on a disk that not even root writes to.
#[cfg(unix)]
fn read_only(folder: &Path) -> bool {
    let flags = rustix::fs::statvfs(folder).map(|disk| disk.f_flag);
    flags.is_ok_and(|flags| flags.contains(rustix::fs::StatVfsMountFlags::RDONLY))
}
#[cfg(not(unix))]
fn read_only(_: &Path) -> bool {
    false
}

#[cfg(unix)]
fn user() -> u32 {
    rustix::process::getuid().as_raw()
}
#[cfg(not(unix))]
fn user() -> u32 {
    0
}

/// Whether both are on one disk.
#[cfg(unix)]
fn together(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let disk = |path: &Path| {
        path.ancestors()
            .find_map(|at| Some(fs::metadata(at).ok()?.dev()))
    };
    disk(a) == disk(b)
}
#[cfg(not(unix))]
fn together(_: &Path, _: &Path) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    fn package(folder: &Folder, exe: &str, packaged: &str, text: &str) -> PathBuf {
        for file in [exe, packaged] {
            fs::create_dir_all(folder.path(file).parent().unwrap()).unwrap();
        }
        fs::write(folder.path(exe), "").unwrap();
        fs::write(folder.path(packaged), text).unwrap();
        folder.path(exe)
    }

    fn at(exe: &Path) -> Option<Place> {
        Place::at(exe, |_| None)
    }

    #[test]
    fn every_kind_has_a_name_of_its_own() {
        let formats = [
            "installer",
            "portable",
            "appimage",
            "deb",
            "rpm",
            "pacman",
            "macos",
        ];
        let kinds = formats.map(|format| Kind::of_packaged(&format!("format={format}\nsandbox=x")));
        let mut names: Vec<_> = kinds.map(|kind| kind.unwrap().name()).into();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 7);
        for text in ["", "sandbox=try", "format=", "format=snap", "xformat=deb"] {
            assert_eq!(Kind::of_packaged(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_copy_knows_what_it_came_in() {
        let folder = Folder::new();
        let exe = package(
            &folder,
            "app/stellarr-desktop.exe",
            "app/packaged",
            "format=portable\r\n",
        );
        let place = at(&exe).unwrap();
        assert_eq!(
            (place.kind, &place.app),
            (Kind::Portable, &folder.path("app"))
        );
        assert_eq!(place.obstacle(), None);

        let exe = package(
            &folder,
            "Stellarr.app/Contents/MacOS/stellarr-desktop",
            "Stellarr.app/Contents/Resources/packaged",
            "format=macos\n",
        );
        let place = at(&exe).unwrap();
        assert_eq!(
            (place.kind, &place.app),
            (Kind::Mac, &folder.path("Stellarr.app"))
        );
        assert_eq!(
            place.exe(&place.app),
            folder.path("Stellarr.app/Contents/MacOS").join(EXE)
        );

        // A build of somebody's own, and a deb's files unpacked by hand.
        let exe = folder.path("own/stellarr-desktop");
        fs::create_dir(folder.path("own")).unwrap();
        assert_eq!(at(&exe), None);
        let exe = package(
            &folder,
            "deb/stellarr-desktop",
            "deb/packaged",
            "format=deb\n",
        );
        assert_eq!(at(&exe), None);
    }

    #[test]
    fn an_appimage_is_the_file_its_runtime_names() {
        let folder = Folder::new();
        let exe = package(
            &folder,
            "mount/usr/bin/stellarr-desktop",
            "mount/usr/bin/packaged",
            "format=appimage\nsandbox=try\n",
        );
        let image = folder.path("Stellarr.AppImage");
        fs::write(&image, "").unwrap();
        // As `of_this_copy` gives it.
        let exe = exe.canonicalize().unwrap();
        let start = |inside: &str, image: &str| {
            let vars = [("APPDIR", folder.path(inside)), ("APPIMAGE", image.into())];
            Place::at(&exe, move |name| {
                let var = vars.iter().find(|(known, _)| *known == name);
                var.map(|(_, value)| value.clone().into())
            })
        };
        let place = start("mount", image.to_str().unwrap()).unwrap();
        assert_eq!(place.app, image.canonicalize().unwrap());
        let stage = place.stage(&folder.path("updates"));
        assert_eq!(stage.next.file_name().unwrap(), ".Stellarr.AppImage.next");
        assert_eq!(stage.next.parent(), place.app.parent());
        assert!(!place.unpacked);
        // Its own unfinished packages, and nothing else in that folder.
        let part = place.part(&folder.path("updates"), Digest::of(b"a package"));
        assert_eq!(part.parent(), place.app.parent());
        for name in [
            ".other.part",
            "Stellarr.AppImage.part",
            ".Stellarr.AppImage.next",
        ] {
            fs::write(folder.path(name), "").unwrap();
        }
        fs::write(&part, "").unwrap();
        assert_eq!(place.parts(&folder.path("updates")), [part]);
        // Variables another AppImage left to what it started.
        fs::create_dir(folder.path("other")).unwrap();
        assert_eq!(start("other", image.to_str().unwrap()), None);
        assert_eq!(start("mount", "Stellarr.AppImage"), None);
        assert_eq!(at(&exe), None);
    }

    #[test]
    fn a_place_that_cannot_be_changed_is_known_before_a_download() {
        let place = |kind, app: &str| Place {
            kind,
            app: app.into(),
            unpacked: false,
        };
        let hidden = "/private/var/folders/x/T/AppTranslocation/A-B/d/Stellarr.app";
        for (kind, app, reason) in [
            (Kind::Mac, hidden, Reason::Moved),
            (
                Kind::Mac,
                "/Volumes/Stellarr none/Stellarr.app",
                Reason::Moved,
            ),
            (Kind::Mac, "/none/Stellarr.app", Reason::Folder),
            (Kind::AppImage, "/none/Stellarr.AppImage", Reason::Folder),
            (Kind::Portable, "/none", Reason::Folder),
        ] {
            assert_eq!(place(kind, app).obstacle(), Some(reason), "{app}");
        }
        // Not where the packages' own files are missing.
        if !Path::new(INSTALL).exists() {
            assert_eq!(
                place(Kind::Deb, INSTALLED).obstacle(),
                Some(Reason::NoPrompt)
            );
        }
        // The system's own disk is as closed as an image is.
        #[cfg(target_os = "macos")]
        assert_eq!(
            place(Kind::Mac, "/System/Applications/Stellarr.app").obstacle(),
            Some(Reason::Moved)
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let folder = Folder::new();
            let app = folder.path("Stellarr.AppImage");
            let app = place(Kind::AppImage, app.to_str().unwrap());
            assert_eq!(app.obstacle(), None);
            let mode = |mode| fs::Permissions::from_mode(mode);
            fs::set_permissions(folder.path(""), mode(0o500)).unwrap();
            // Root writes everywhere.
            if user() != 0 {
                assert_eq!(app.obstacle(), Some(Reason::Folder));
            }
            fs::set_permissions(folder.path(""), mode(0o700)).unwrap();
        }
    }
}
