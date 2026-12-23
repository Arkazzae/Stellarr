//! Lets a new version take the place of the one that is there, and puts the
//! old one back. Both stand on the same disk by then, so that this is a matter
//! of names.
//!
//! An AppImage and a bundle change places in one step, so that whoever starts
//! the app meets one of the two at every moment. A folder on Windows goes entry
//! by entry. Until the executable's turn, which is last, the old one starts and
//! undoes what was begun. It is the program that does all this, and Windows
//! puts no other file over one that runs: it is moved away first, and for the
//! moment until the new one has its name there is none. Should the computer go
//! off right then, the installer or the ZIP has to be unpacked there again.

use crate::{
    Place,
    place::{EXE, Kind, Stage},
};
use std::{
    ffi::OsString,
    fs,
    io::{self, ErrorKind},
    path::Path,
    thread,
    time::{Duration, Instant},
};

/// How long a file that somebody holds is waited for. On Windows a program
/// that is ending or an antivirus keeps one for a moment; elsewhere nobody
/// holds a name.
const PATIENCE: Duration = Duration::from_secs(if cfg!(windows) { 20 } else { 0 });

impl Place {
    /// The version that stands ready takes the app's place.
    pub(crate) fn take(&self, updates: &Path) -> io::Result<()> {
        let stage = self.stage(updates);
        let until = Instant::now() + PATIENCE;
        match self.kind {
            Kind::Installer | Kind::Portable => {
                let taken = take_entries(&stage, &self.app, until);
                if taken.is_err() {
                    let _ = put_back_entries(&stage, &self.app, Instant::now() + PATIENCE);
                }
                taken
            }
            Kind::AppImage => take_file(&stage, &self.app),
            Kind::Mac => {
                remove(&stage.previous)?;
                exchange(&stage.next, &self.app)?;
                fs::rename(&stage.next, &stage.previous).inspect_err(|_| {
                    let _ = exchange(&stage.next, &self.app);
                })
            }
            // The package manager does it.
            Kind::Deb | Kind::Rpm | Kind::Pacman => Ok(()),
        }
    }

    /// The version before stands in the app's place again. It is also right
    /// for a change that was broken off half way.
    pub(crate) fn put_back(&self, updates: &Path) -> io::Result<()> {
        let stage = self.stage(updates);
        match self.kind {
            Kind::Installer | Kind::Portable => {
                put_back_entries(&stage, &self.app, Instant::now() + PATIENCE)
            }
            Kind::AppImage => fs::rename(&stage.previous, &self.app),
            Kind::Mac => exchange(&stage.previous, &self.app),
            Kind::Deb | Kind::Rpm | Kind::Pacman => Err(ErrorKind::Unsupported.into()),
        }
    }

    /// Whether a version before is there to be put back.
    pub(crate) fn can_put_back(&self, updates: &Path) -> bool {
        self.stage(updates).previous.exists()
    }

    /// Removes what is beside the app: a version that stood ready, and the one
    /// before. `false` while somebody still uses it.
    pub(crate) fn clear(&self, updates: &Path) -> bool {
        let stage = self.stage(updates);
        let folder = stage.folder.as_deref();
        let left = folder.map_or(vec![&*stage.next, &*stage.previous], |all| vec![all]);
        left.into_iter().all(|path| remove(path).is_ok())
    }
}

/// Every entry of the new version takes the place of the one of its name in
/// the app's folder, which may hold things of the person's too.
fn take_entries(stage: &Stage, app: &Path, until: Instant) -> io::Result<()> {
    remove(&stage.previous)?;
    fs::create_dir(&stage.previous)?;
    let mut names = names(&stage.next)?;
    // Last, so that the old version starts, and mends this, should the
    // computer go off before.
    names.sort_by_key(|name| name == EXE);
    for name in names {
        let here = app.join(&name);
        if here.symlink_metadata().is_ok() {
            rename(&here, &stage.previous.join(&name), until)?;
        }
        rename(&stage.next.join(&name), &here, until)?;
    }
    Ok(())
}

/// Undoes that, however far it came. What only the new version had stays.
fn put_back_entries(stage: &Stage, app: &Path, until: Instant) -> io::Result<()> {
    let mut names = names(&stage.previous)?;
    names.sort_by_key(|name| name == EXE);
    for name in names {
        let here = app.join(&name);
        let new = stage.next.join(&name);
        if here.symlink_metadata().is_ok() {
            fs::create_dir_all(&stage.next)?;
            remove(&new)?;
            rename(&here, &new, until)?;
        }
        rename(&stage.previous.join(&name), &here, until)?;
    }
    Ok(())
}

fn names(folder: &Path) -> io::Result<Vec<OsString>> {
    fs::read_dir(folder)?
        .map(|entry| Ok(entry?.file_name()))
        .collect()
}

/// The old file gets a second name, and the new one takes the first in one
/// step.
fn take_file(stage: &Stage, app: &Path) -> io::Result<()> {
    fs::set_permissions(&stage.next, fs::metadata(app)?.permissions())?;
    remove(&stage.previous)?;
    if fs::hard_link(app, &stage.previous).is_err() {
        // A disk without second names, such as a memory stick's.
        fs::copy(app, &stage.previous)?;
    }
    fs::rename(&stage.next, app)
}

/// Two bundles change places in one step.
#[cfg(unix)]
fn exchange(a: &Path, b: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(CWD, a, CWD, b, RenameFlags::EXCHANGE)?)
}
#[cfg(not(unix))]
fn exchange(_: &Path, _: &Path) -> io::Result<()> {
    Err(ErrorKind::Unsupported.into())
}

fn rename(from: &Path, to: &Path, until: Instant) -> io::Result<()> {
    loop {
        match fs::rename(from, to) {
            Err(error) if error.kind() != ErrorKind::NotFound && Instant::now() < until => {
                thread::sleep(Duration::from_millis(100));
            }
            done => return done,
        }
    }
}

/// Removes a file or a folder with all in it. None there is as good.
pub(crate) fn remove(path: &Path) -> io::Result<()> {
    let removed = match path.symlink_metadata() {
        Ok(found) if found.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) => Err(error),
    };
    match removed {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    fn place(kind: Kind, app: &Path) -> Place {
        Place {
            kind,
            app: app.to_owned(),
            unpacked: false,
        }
    }

    fn write(folder: &Path, files: &[(&str, &str)]) {
        for (name, text) in files {
            let file = folder.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
    }

    /// Everything under a folder, but what the updates keep there.
    fn all(folder: &Path) -> Vec<(String, String)> {
        let mut found = vec![];
        for name in names(folder).unwrap() {
            let path = folder.join(&name);
            let name = name.into_string().unwrap();
            if path.is_dir() && name != ".update" {
                let inside = all(&path).into_iter();
                found.extend(inside.map(|(file, text)| (format!("{name}/{file}"), text)));
            } else if path.is_file() {
                found.push((name, fs::read_to_string(path).unwrap()));
            }
        }
        found.sort();
        found
    }

    const OLD: [(&str, &str); 4] = [
        (EXE, "old"),
        ("engine/libcef", "old"),
        ("engine/gone", "old"),
        ("holiday.jpg", "the person's"),
    ];
    const NEW: [(&str, &str); 3] = [(EXE, "new"), ("engine/libcef", "new"), ("ADDED.txt", "new")];

    fn portable(folder: &Folder) -> Place {
        let place = place(Kind::Portable, &folder.path("app"));
        write(&place.app, &OLD);
        write(&place.stage(&folder.path("updates")).next, &NEW);
        place
    }

    #[test]
    fn a_folder_gets_the_new_version_and_keeps_what_is_the_persons() {
        let folder = Folder::new();
        let (place, updates) = (portable(&folder), folder.path("updates"));
        let before = all(&place.app);
        place.take(&updates).unwrap();
        let mut new = NEW.to_vec();
        new.push(("holiday.jpg", "the person's"));
        new.sort();
        let new: Vec<_> = new
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        assert_eq!(all(&place.app), new);
        assert!(place.can_put_back(&updates));

        place.put_back(&updates).unwrap();
        let mut back = all(&place.app);
        back.retain(|(name, _)| name != "ADDED.txt");
        assert_eq!(back, before);
        assert!(place.clear(&updates));
        assert!(!place.app.join(".update").exists());
    }

    #[test]
    fn a_change_that_breaks_off_is_undone() {
        let folder = Folder::new();
        let (place, updates) = (portable(&folder), folder.path("updates"));
        let before = all(&place.app);
        let stage = place.stage(&updates);
        // The computer went off after the first entry.
        fs::create_dir(&stage.previous).unwrap();
        fs::rename(place.app.join("engine"), stage.previous.join("engine")).unwrap();
        place.put_back(&updates).unwrap();
        assert_eq!(all(&place.app), before);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_somebody_holds_is_waited_for() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = Folder::new();
        let (place, updates) = (portable(&folder), folder.path("updates"));
        let before = all(&place.app);
        // Nobody else may open it, let alone move it.
        let hold = |path: &Path| fs::OpenOptions::new().read(true).share_mode(0).open(path);
        let held = hold(&place.app.join(EXE)).unwrap();
        let soon = thread::spawn(move || {
            thread::sleep(Duration::from_millis(500));
            drop(held);
        });
        place.take(&updates).unwrap();
        soon.join().unwrap();
        place.put_back(&updates).unwrap();
        fs::remove_file(place.app.join("ADDED.txt")).unwrap();
        assert_eq!(all(&place.app), before);

        // Without an end to it, all is as it was.
        let held = hold(&place.app.join(EXE)).unwrap();
        let stage = place.stage(&updates);
        assert!(take_entries(&stage, &place.app, Instant::now()).is_err());
        put_back_entries(&stage, &place.app, Instant::now()).unwrap();
        drop(held);
        let mut after = all(&place.app);
        after.retain(|(name, _)| name != "ADDED.txt");
        assert_eq!(after, before);
    }

    #[test]
    fn a_file_is_exchanged_and_put_back() {
        let folder = Folder::new();
        let place = place(Kind::AppImage, &folder.path("Stellarr.AppImage"));
        let updates = folder.path("updates");
        let stage = place.stage(&updates);
        fs::write(&place.app, "old").unwrap();
        fs::write(&stage.next, "new").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::Permissions::from_mode(0o750);
            fs::set_permissions(&place.app, mode).unwrap();
        }
        place.take(&updates).unwrap();
        assert_eq!(fs::read_to_string(&place.app).unwrap(), "new");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&place.app).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o750);
        }
        place.put_back(&updates).unwrap();
        assert_eq!(fs::read_to_string(&place.app).unwrap(), "old");
        assert!(!place.can_put_back(&updates));
        // Nothing there to take: the old one stays.
        assert!(place.take(&updates).is_err());
        assert_eq!(fs::read_to_string(&place.app).unwrap(), "old");
        assert!(place.clear(&updates));
        assert_eq!(names(&folder.path("")).unwrap(), ["Stellarr.AppImage"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_bundle_is_exchanged_and_put_back() {
        let folder = Folder::new();
        let place = place(Kind::Mac, &folder.path("Stellarr.app"));
        let updates = folder.path("updates");
        write(&place.app, &[("Contents/a", "old"), ("Contents/b", "old")]);
        write(&place.stage(&updates).next, &[("Contents/a", "new")]);
        let before = all(&place.app);
        place.take(&updates).unwrap();
        let new = ("Contents/a".to_owned(), "new".to_owned());
        assert_eq!(all(&place.app), [new]);
        place.put_back(&updates).unwrap();
        assert_eq!(all(&place.app), before);
        assert!(place.clear(&updates));
        assert_eq!(names(&updates).unwrap().len(), 0);
    }
}
