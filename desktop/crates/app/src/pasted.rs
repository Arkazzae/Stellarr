//! Pictures pasted into a private conversation. Its encrypted path sends
//! files from disk, so each picture is written as `image.png`, the name a
//! browser gives a pasted picture, in a folder of this run's own that only
//! this user can read. A picture leaves once a send carrying it is
//! confirmed, and the folder goes with the app. A run that ended without
//! cleaning up leaves its folder unlocked, and the next run removes it.
use std::{
    fs::{self, File},
    io::{self, Write as _},
    path::{Path, PathBuf},
};

const PREFIX: &str = "stellarr-paste-";
const LOCK: &str = "lock";

pub struct Pasted {
    root: PathBuf,
    /// This run's folder, made with the first picture, and its lock, held
    /// while the app runs.
    dir: Option<(PathBuf, File)>,
    next: u64,
}

impl Default for Pasted {
    fn default() -> Self {
        Self::under(std::env::temp_dir())
    }
}

impl Pasted {
    fn under(root: PathBuf) -> Self {
        Self {
            root,
            dir: None,
            next: 0,
        }
    }
    /// Removes the folders of runs that ended without removing their own:
    /// a folder whose lock no running app holds.
    pub fn sweep(&self) {
        let Ok(entries) = fs::read_dir(&self.root) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let ours = self.dir.as_ref().is_some_and(|(dir, _)| *dir == path);
            if ours
                || !entry.file_name().to_string_lossy().starts_with(PREFIX)
                || !entry.file_type().is_ok_and(|t| t.is_dir())
            {
                continue;
            }
            // A folder with no lock was left before its lock was made.
            let free = match File::open(path.join(LOCK)) {
                Ok(lock) => lock.try_lock().is_ok(),
                Err(e) => e.kind() == io::ErrorKind::NotFound,
            };
            if free {
                let _ = fs::remove_dir_all(&path);
            }
        }
    }
    /// A new place for one picture, in a folder of its own so that every
    /// picture keeps the browser's name.
    pub fn slot(&mut self) -> io::Result<PathBuf> {
        if self.dir.is_none() {
            let dir = self
                .root
                .join(format!("{PREFIX}{}", stellarr_client::new_message_id()));
            private_dir(&dir)?;
            let lock = File::create(dir.join(LOCK))?;
            lock.lock()?;
            self.dir = Some((dir, lock));
        }
        let (dir, _) = self.dir.as_ref().unwrap();
        self.next += 1;
        let slot = dir.join(self.next.to_string());
        private_dir(&slot)?;
        Ok(slot.join(stellarr_client::chat_ops::uploads::PICTURE))
    }
    /// Removes the pictures among `paths` that this run wrote.
    pub fn forget(&self, paths: &[PathBuf]) {
        let Some((dir, _)) = &self.dir else { return };
        for path in paths {
            if let Some(slot) = path.parent().filter(|slot| slot.parent() == Some(dir)) {
                let _ = fs::remove_dir_all(slot);
            }
        }
    }
}

impl Drop for Pasted {
    fn drop(&mut self) {
        if let Some((dir, _)) = self.dir.take() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

fn private_dir(path: &Path) -> io::Result<()> {
    let builder = fs::DirBuilder::new();
    // Only Unix takes a mode; elsewhere the builder needs no change.
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    builder.create(path)
}

/// Makes a pasted picture's PNG and writes it to `path`, readable only by
/// this user. Runs away from the window's thread.
pub fn write(path: &Path, width: u32, height: u32, rgba: &[u8]) -> io::Result<()> {
    let png = stellarr_client::chat_ops::uploads::png(width, height, rgba)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(&png)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "stellarr-pastetest-{}",
            stellarr_client::new_message_id()
        ));
        fs::create_dir(&root).unwrap();
        root
    }

    #[test]
    fn pictures_keep_their_name_and_leave_with_the_send_or_the_app() {
        let root = root();
        let mut pasted = Pasted::under(root.clone());
        let first = pasted.slot().unwrap();
        let second = pasted.slot().unwrap();
        assert_ne!(first, second);
        assert_eq!(first.file_name().unwrap(), "image.png");
        write(&first, 1, 1, &[1, 2, 3, 4]).unwrap();
        write(&second, 1, 1, &[5, 6, 7, 8]).unwrap();
        assert!(write(&second, 1, 1, &[5, 6, 7, 8]).is_err());
        assert!(write(&root.join("bad.png"), 2, 2, &[0; 4]).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&first), 0o600);
            assert_eq!(mode(first.parent().unwrap()), 0o700);
            assert_eq!(mode(first.parent().unwrap().parent().unwrap()), 0o700);
        }
        // A confirmed send takes its own pictures and no file of anyone else.
        let elsewhere = root.join("notes.txt");
        fs::write(&elsewhere, "keep").unwrap();
        pasted.forget(&[first.clone(), elsewhere.clone()]);
        assert!(!first.exists() && second.exists() && elsewhere.exists());
        // Another run's sweep leaves a running app's folder alone.
        let dir = second.parent().unwrap().parent().unwrap().to_owned();
        Pasted::under(root.clone()).sweep();
        assert!(second.exists());
        drop(pasted);
        assert!(!dir.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_run_that_ended_without_cleaning_up_is_swept() {
        let root = root();
        let mut ended = Pasted::under(root.clone());
        let left = ended.slot().unwrap();
        write(&left, 1, 1, &[1, 2, 3, 4]).unwrap();
        // The run ends without its cleanup: its lock goes, its folder stays.
        let (dir, lock) = ended.dir.take().unwrap();
        drop((lock, ended));
        let unrelated = root.join("stellarr-other");
        fs::create_dir(&unrelated).unwrap();
        Pasted::under(root.clone()).sweep();
        assert!(!dir.exists() && unrelated.exists());
        fs::remove_dir_all(root).unwrap();
    }
}
