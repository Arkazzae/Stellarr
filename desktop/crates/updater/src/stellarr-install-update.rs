//! Installs a new version of the deb, the rpm or the Arch package, as root:
//!
//!   stellarr-install-update MANIFEST PACKAGE
//!
//! `pkexec` runs it for the app, once an administrator's password was given
//! (packaging/linux/online.stellarr.Stellarr.policy). Whoever calls it says
//! where two files are, and nothing else:
//!
//! - It takes only a package that a manifest names which one of the keys in
//!   this program signed. It looks at copies of its own, in a folder only root
//!   can read, and installs that copy: what happens to the caller's files
//!   meanwhile changes nothing.
//! - It installs only what is newer than the version dpkg, rpm or pacman says
//!   is there. An old version with a known fault does not come back this way.
//! - The programs it starts have fixed paths and an environment of its own.
//! - It says nothing but its exit code, `stellarr_updater::install::Stopped`,
//!   and keeps no log; the package managers keep theirs.
#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    let files: Vec<_> = std::env::args_os().skip(1).collect();
    let done = match &files[..] {
        [manifest, package] if rustix::process::geteuid().is_root() => {
            linux::install(manifest.as_ref(), package.as_ref())
        }
        _ => Err(stellarr_updater::install::Stopped::Usage),
    };
    match done {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(stopped) => (stopped as u8).into(),
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        fs::{self, DirBuilder, File, OpenOptions, TryLockError},
        io::{self, ErrorKind, Read},
        os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        path::Path,
        process::{Command, Stdio},
        thread::sleep,
        time::{Duration, Instant},
    };
    use stellarr_updater::{
        Digest, Kind, Source, Version,
        install::Stopped,
        manifest::{self, Manifest, Package},
    };

    /// Root's alone: nobody else can make anything in `/var/cache`.
    const FOLDER: &str = "/var/cache/stellarr-update";
    /// Says which of the packages is installed; it is part of each.
    const PACKAGED: &str = "/usr/lib/stellarr/packaged";
    const NAME: &str = "stellarr-desktop";
    /// How long another run of the package manager is waited for, in seconds.
    const PATIENCE: u64 = match cfg!(feature = "rehearsal") {
        true => 5,
        false => 120,
    };

    pub fn install(manifest: &Path, package: &Path) -> Result<(), Stopped> {
        // What the caller's side had set does not reach the package manager,
        // and neither does a Ctrl+C in the terminal the app was started from.
        rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o022));
        let _ = rustix::process::setsid();

        let packaged = fs::read_to_string(PACKAGED).map_err(files)?;
        let kind = Kind::of_packaged(&packaged).filter(|kind| kind.managed());
        let kind = kind.ok_or(Stopped::Usage)?;
        // Held until the end.
        let _lock = lock(Path::new(FOLDER))?;

        let mut signed = vec![];
        let mut manifest = open(manifest)?.take(manifest::LARGEST + 1);
        manifest.read_to_end(&mut signed).map_err(files)?;
        let keys = Source::of_this_build().keys();
        let manifest = Manifest::read(&signed, &keys).map_err(|_| Stopped::Refused)?;
        let wanted = manifest.package(kind.name()).ok_or(Stopped::Refused)?;
        if manifest.version <= installed(kind)? {
            return Err(Stopped::Older);
        }
        // apt goes by the end of the name.
        let end = match kind {
            Kind::Deb => "deb",
            Kind::Pacman => "pkg.tar.zst",
            _ => "rpm",
        };
        let own = Path::new(FOLDER).join(format!("update.{end}"));
        let done = copy(package, &own, wanted).and_then(|()| manage(kind, &own));
        let _ = fs::remove_file(own);
        done
    }

    fn files(error: io::Error) -> Stopped {
        match error.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Stopped::Full,
            _ => Stopped::Files,
        }
    }

    /// Makes the folder, or sees that it is as it was made, and holds it
    /// against a second one of this program.
    fn lock(folder: &Path) -> Result<File, Stopped> {
        let made = DirBuilder::new().mode(0o700).create(folder);
        if made.is_err_and(|error| error.kind() != ErrorKind::AlreadyExists) {
            return Err(Stopped::Files);
        }
        let found = folder.symlink_metadata().map_err(files)?;
        let ours = found.uid() == rustix::process::geteuid().as_raw();
        if !found.is_dir() || !ours || found.permissions().mode() & 0o077 != 0 {
            return Err(Stopped::Files);
        }
        let mut lock = OpenOptions::new();
        let lock = lock.create(true).write(true).truncate(false).mode(0o600);
        let lock = lock.open(folder.join("lock")).map_err(files)?;
        match lock.try_lock() {
            Ok(()) => Ok(lock),
            Err(TryLockError::WouldBlock) => Err(Stopped::Busy),
            Err(TryLockError::Error(error)) => Err(files(error)),
        }
    }

    /// Opens a file of the caller's: a file and nothing else, and without
    /// waiting for somebody to write into a pipe.
    fn open(path: &Path) -> Result<File, Stopped> {
        let flags = rustix::fs::OFlags::NONBLOCK | rustix::fs::OFlags::NOCTTY;
        let mut file = OpenOptions::new();
        let file = file.read(true).custom_flags(flags.bits() as i32);
        let file = file.open(path).map_err(files)?;
        match file.metadata().map_err(files)?.is_file() {
            true => Ok(file),
            false => Err(Stopped::Files),
        }
    }

    /// Copies the package to a file of our own, which has to be the one that
    /// was signed.
    fn copy(package: &Path, own: &Path, wanted: &Package) -> Result<(), Stopped> {
        let mut from = open(package)?;
        // One that was broken off left it.
        let _ = fs::remove_file(own);
        let mut to = OpenOptions::new();
        let to = to.write(true).create_new(true).mode(0o600).open(own);
        let mut to = to.map_err(files)?;
        match Digest::copy(&mut from, &mut to, wanted.size) {
            Ok(copied) if copied == (wanted.sha256, wanted.size) => Ok(()),
            Err(error) if error.kind() != ErrorKind::FileTooLarge => Err(files(error)),
            _ => Err(Stopped::Refused),
        }
    }

    /// A program of the system's with nothing of the caller's around it.
    fn program(path: &str) -> Command {
        let mut command = Command::new(path);
        command
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .env("HOME", "/root")
            .env("LC_ALL", "C")
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    /// The version the package manager has installed.
    fn installed(kind: Kind) -> Result<Version, Stopped> {
        let mut ask = match kind {
            Kind::Deb => program("/usr/bin/dpkg-query"),
            Kind::Pacman => program("/usr/bin/pacman"),
            _ => program("/usr/bin/rpm"),
        };
        match kind {
            Kind::Deb => ask.args(["-W", "-f=${db:Status-Status} ${Version}", NAME]),
            Kind::Pacman => ask.args(["-Q", NAME]),
            _ => ask.args(["-q", "--queryformat=installed %{VERSION}", NAME]),
        };
        let said = ask.stdout(Stdio::piped()).output().map_err(files)?;
        let version = String::from_utf8(said.stdout).unwrap_or_default();
        let version = match kind {
            // It says `stellarr-desktop 0.2.0-1`.
            Kind::Pacman => {
                let version = version.split_whitespace().nth(1);
                version.and_then(|version| Some(version.split_once('-')?.0))
            }
            _ => version.strip_prefix("installed "),
        };
        let version = version.and_then(|version| version.parse().ok());
        version.ok_or(Stopped::Manager)
    }

    fn manage(kind: Kind, package: &Path) -> Result<(), Stopped> {
        let mut manager = match kind {
            Kind::Deb => {
                let mut apt = program("/usr/bin/apt-get");
                apt.env("DEBIAN_FRONTEND", "noninteractive");
                // It waits while another one is at work, and takes nothing
                // away for this.
                apt.args([
                    "-o",
                    "DPkg::Lock::Timeout=120",
                    "-y",
                    "--no-remove",
                    "install",
                ]);
                apt
            }
            Kind::Pacman => return pacman(package),
            // Not dnf or zypper, which would leave out the check of every
            // package they bring along with it.
            _ => {
                let mut rpm = program("/usr/bin/rpm");
                // The signature looked at above is on this very file.
                rpm.args(["--upgrade", "--nosignature"]);
                rpm
            }
        };
        let done = manager.arg(package).status();
        match done.is_ok_and(|status| status.success()) {
            true => Ok(()),
            false => Err(Stopped::Manager),
        }
    }

    /// What a program of the system's prints, if it ends well.
    fn says(program: &mut Command) -> Result<String, Stopped> {
        let said = program.stdout(Stdio::piped()).output().map_err(files)?;
        let text = String::from_utf8(said.stdout).ok();
        let text = text.filter(|_| said.status.success());
        text.ok_or(Stopped::Manager)
    }

    /// pacman stops at once while another one is at work, so this waits. And
    /// what our package needs and the system lacks, pacman would fetch as of
    /// the person's last update, or leave the system with a part of the next
    /// one. So it says first what it would install, which has to be ours alone.
    fn pacman(package: &Path) -> Result<(), Stopped> {
        let folder = says(program("/usr/bin/pacman-conf").arg("DBPath"))?;
        let lock = Path::new(folder.trim_end()).join("db.lck");
        let until = Instant::now() + Duration::from_secs(PATIENCE);
        while lock.exists() {
            if Instant::now() > until {
                return Err(Stopped::Busy);
            }
            sleep(Duration::from_millis(500));
        }
        let mut ask = program("/usr/bin/pacman");
        ask.args(["-U", "--print", "--print-format=%n"])
            .arg(package);
        if says(&mut ask)?.trim_end() != NAME {
            return Err(Stopped::Manager);
        }
        let has = || says(program("/usr/bin/pacman").args(["-Q", NAME]));
        let before = has()?;
        let mut pacman = program("/usr/bin/pacman");
        pacman.args(["-U", "--noconfirm"]).arg(package);
        let done = pacman.stderr(Stdio::piped()).output().map_err(files)?;
        // Somebody else was quicker with the lock.
        let said = String::from_utf8_lossy(&done.stderr);
        if said.contains("could not lock database: File exists") {
            return Err(Stopped::Busy);
        }
        // A hook that fails afterwards changes nothing here. pacman ends well
        // when it was interrupted, too, and names the new version when it
        // could not write all of its files: so both have to be right.
        match done.status.success() && has()? != before {
            true => Ok(()),
            false => Err(Stopped::Manager),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::os::unix::fs::symlink;

        /// A folder of a test's own, which goes with it.
        struct Folder(std::path::PathBuf);

        impl Folder {
            fn new(name: &str) -> Folder {
                let name = format!("stellarr-install-{}-{name}", std::process::id());
                let folder = std::env::temp_dir().join(name);
                fs::create_dir(&folder).unwrap();
                Folder(folder)
            }
        }

        impl Drop for Folder {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        #[test]
        fn one_at_a_time_in_a_folder_of_its_own() {
            let folder = Folder::new("lock");
            let own = folder.0.join("own");
            let held = lock(&own).unwrap();
            assert_eq!(own.metadata().unwrap().permissions().mode() & 0o777, 0o700);
            assert_eq!(lock(&own).unwrap_err(), Stopped::Busy);
            drop(held);
            assert!(lock(&own).is_ok());
            // Others can look into it, or it is a link to somewhere else.
            fs::set_permissions(&own, fs::Permissions::from_mode(0o755)).unwrap();
            assert_eq!(lock(&own).unwrap_err(), Stopped::Files);
            fs::set_permissions(&own, fs::Permissions::from_mode(0o700)).unwrap();
            symlink(&own, folder.0.join("link")).unwrap();
            assert_eq!(lock(&folder.0.join("link")).unwrap_err(), Stopped::Files);
            assert_eq!(
                lock(&folder.0.join("none/own")).unwrap_err(),
                Stopped::Files
            );
        }

        #[test]
        fn only_the_signed_bytes_are_copied() {
            let folder = Folder::new("copy");
            let (package, own) = (folder.0.join("package"), folder.0.join("own"));
            let wanted = Package {
                file: "a.deb".into(),
                size: 9,
                sha256: Digest::of(b"a package"),
            };
            let copy = |bytes: &[u8]| {
                fs::write(&package, bytes).unwrap();
                super::copy(&package, &own, &wanted)
            };
            assert_eq!(copy(b"a package"), Ok(()));
            assert_eq!(fs::read(&own).unwrap(), b"a package");
            assert_eq!(own.metadata().unwrap().permissions().mode() & 0o777, 0o600);
            // Again, over what the last one left.
            assert_eq!(copy(b"a package"), Ok(()));
            for wrong in [&b"a packagE"[..], b"a packag", b"a package and more", b""] {
                assert_eq!(copy(wrong), Err(Stopped::Refused));
            }
        }

        #[test]
        fn what_is_no_file_is_not_waited_for() {
            let folder = Folder::new("open");
            let pipe = folder.0.join("pipe");
            let mode = rustix::fs::Mode::from_raw_mode(0o600);
            let kind = rustix::fs::FileType::Fifo;
            rustix::fs::mknodat(rustix::fs::CWD, &pipe, kind, mode, 0).unwrap();
            for path in [
                &*pipe,
                &folder.0,
                Path::new("/dev/zero"),
                &folder.0.join("none"),
            ] {
                assert_eq!(open(path).unwrap_err(), Stopped::Files, "{path:?}");
            }
        }
    }
}
