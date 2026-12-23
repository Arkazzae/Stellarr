//! Unpacks a new version beside the one that runs, and sees that it starts.

use crate::{
    Place, Reason, Version,
    place::Kind,
    run::{run, run_on, says, succeeds},
    swap::remove,
};
use std::{fs, path::Path, process::Command, time::Duration};
use stellarr_downloads::room;

/// How long the largest package takes to unpack on a slow disk.
const UNPACKING: Duration = Duration::from_secs(600);

impl Place {
    /// Makes a package that was checked ready to take the app's place. The
    /// package itself goes, unless it is what will be installed.
    pub(crate) fn prepare(
        &self,
        updates: &Path,
        package: &Path,
        version: Version,
    ) -> Result<(), Reason> {
        let next = self.stage(updates).next;
        self.clear(updates);
        let prepared = self.unpack(updates, package, &next).and_then(|()| {
            match self.kind.managed() || says(self, &next, version) {
                true => Ok(()),
                false => Err(Reason::Unpack),
            }
        });
        let room = room(next.parent().unwrap_or(updates));
        if prepared.is_err() {
            self.clear(updates);
        }
        let _ = fs::remove_file(package);
        match prepared {
            // The programs that unpack do not say what stopped them.
            Err(Reason::Unpack) if room.is_some_and(|room| room < 1 << 26) => Err(Reason::Space),
            prepared => prepared,
        }
    }

    fn unpack(&self, updates: &Path, package: &Path, next: &Path) -> Result<(), Reason> {
        if let Some(folder) = next.parent() {
            fs::create_dir_all(folder)?;
        }
        match self.kind {
            Kind::Installer => setup(package, next),
            Kind::Portable => {
                fs::create_dir(next)?;
                let system = std::env::var_os("SystemRoot").ok_or(Reason::Unpack)?;
                let mut tar = Command::new(Path::new(&system).join(r"System32\tar.exe"));
                // It knows only the letters of the system's code page, so no
                // folder of the person's is named to it.
                tar.args(["-xf", "-"]).current_dir(next);
                let package = fs::File::open(package)?.into();
                match run_on(&mut tar, package, UNPACKING) {
                    Some((status, _)) if status.success() => Ok(()),
                    _ => Err(Reason::Unpack),
                }
            }
            Kind::AppImage => {
                fs::rename(package, next)?;
                runs(next)
            }
            Kind::Mac => {
                let mount = updates.join("mount");
                remove(&mount)?;
                fs::create_dir(&mount)?;
                let copied = copy_bundle(package, &mount, next);
                let mut detach = Command::new("/usr/bin/hdiutil");
                detach.args(["detach", "-quiet", "-force"]).arg(&mount);
                run(&mut detach, Duration::from_secs(60));
                // Not with all in it, should it still be mounted.
                let _ = fs::remove_dir(&mount);
                copied
            }
            Kind::Deb | Kind::Rpm | Kind::Pacman => Ok(fs::rename(package, next)?),
        }
    }
}

/// The installer unpacks into the folder and touches nothing else.
fn setup(package: &Path, next: &Path) -> Result<(), Reason> {
    // Windows starts only what is called a program.
    let program = package.with_extension("exe");
    fs::rename(package, &program)?;
    let mut setup = Command::new(&program);
    setup.args(["/S", "/PREPARE"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // NSIS takes all after `/D=` for the folder, spaces and all, and no
        // quotes around it.
        setup.raw_arg(format!("/D={}", next.display()));
    }
    #[cfg(not(windows))]
    setup.arg(next);
    let done = works(&mut setup);
    let _ = fs::remove_file(program);
    done
}

/// The disk image's bundle, with its signature looked over once it is copied.
fn copy_bundle(package: &Path, mount: &Path, next: &Path) -> Result<(), Reason> {
    let mut attach = Command::new("/usr/bin/hdiutil");
    attach.args(["attach", "-quiet", "-readonly", "-nobrowse", "-noautoopen"]);
    works(attach.arg("-mountpoint").arg(mount).arg(package))?;
    let bundle = mount.join("Stellarr.app");
    works(Command::new("/usr/bin/ditto").arg(bundle).arg(next))?;
    let mut codesign = Command::new("/usr/bin/codesign");
    works(codesign.args(["--verify", "--deep", "--strict"]).arg(next))
}

fn works(command: &mut Command) -> Result<(), Reason> {
    match succeeds(command, UNPACKING) {
        true => Ok(()),
        false => Err(Reason::Unpack),
    }
}

/// Lets the file be run.
#[cfg_attr(not(unix), expect(unused_variables))]
fn runs(file: &Path) -> Result<(), Reason> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(file, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::Folder;

    fn prepare(folder: &Folder, says: &str) -> Result<(), Reason> {
        let place = Place {
            kind: Kind::AppImage,
            app: folder.path("Stellarr.AppImage"),
            unpacked: false,
        };
        let part = folder.path("part");
        fs::write(&part, format!("#!/bin/sh\necho {says}\n")).unwrap();
        let prepared = place.prepare(&folder.path("updates"), &part, Version(0, 2, 0));
        let next = place.stage(&folder.path("updates")).next;
        assert_eq!(next.exists(), prepared.is_ok());
        assert!(!part.exists());
        prepared
    }

    #[test]
    fn only_what_starts_stands_ready() {
        let folder = Folder::new();
        assert_eq!(prepare(&folder, "stellarr-desktop 0.2.0"), Ok(()));
        // The one that stood ready before does not stay either.
        let broken = prepare(&folder, "cannot open shared object file");
        assert_eq!(broken, Err(Reason::Unpack));
    }
}
