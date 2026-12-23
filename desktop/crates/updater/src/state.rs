use crate::{Digest, Reason, Version};
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

/// What this copy remembers of its updates between starts. No path is in it:
/// where things stand is worked out anew each time, so that this file leads
/// nobody anywhere.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct State {
    /// The person's choice whether the app looks by itself.
    pub automatic: bool,
    /// When it last heard which version is the newest, in seconds of the
    /// clock.
    pub looked: Option<u64>,
    /// A new version that stands beside the app, ready to take its place.
    #[serde(deserialize_with = "known")]
    pub ready: Option<Ready>,
    /// A new version that took the app's place and has not started yet.
    #[serde(deserialize_with = "known")]
    pub taken: Option<Taken>,
    /// The last version that did not work out here. It is not tried again.
    #[serde(deserialize_with = "known")]
    pub failed: Option<Failed>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Ready {
    pub version: Version,
    pub date: String,
    pub size: u64,
    pub sha256: Digest,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Taken {
    pub from: Version,
    pub to: Version,
    /// How often it was started so far.
    pub starts: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Failed {
    pub version: Version,
    pub reason: Reason,
    /// Whether the person has been told.
    pub told: bool,
}

/// A part that another version of the app wrote in a way this one does not
/// know is none, and the rest still counts, above all the person's choice.
fn known<'de, D: Deserializer<'de>, T: DeserializeOwned>(from: D) -> Result<Option<T>, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(serde_json::from_value(value).ok())
}

impl Default for State {
    fn default() -> Self {
        State {
            automatic: true,
            looked: None,
            ready: None,
            taken: None,
            failed: None,
        }
    }
}

/// The file the state is in, and what it says. The program that watches a new
/// version start reads it while that version writes it, so it is read anew
/// before every change and changes as a whole.
pub(crate) struct Store {
    file: PathBuf,
    state: Mutex<State>,
}

impl Store {
    pub fn open(updates: &Path) -> Store {
        let store = Store {
            file: updates.join("state.json"),
            state: Mutex::default(),
        };
        store.read();
        store
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the file says now. While there is none to read, what was known
    /// stays: a disk that takes no file must not switch anything back on.
    pub fn read(&self) -> State {
        let mut state = self.lock();
        let text = fs::read(&self.file).unwrap_or_default();
        if let Ok(read) = serde_json::from_slice(&text) {
            *state = read;
        }
        state.clone()
    }

    /// Changes the state. It holds in this process even when it cannot be
    /// written down.
    pub fn change(&self, change: impl FnOnce(&mut State)) -> io::Result<()> {
        self.read();
        let mut state = self.lock();
        change(&mut state);
        let text = serde_json::to_vec_pretty(&*state)?;
        let folder = self.file.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(folder)?;
        let part = self.file.with_extension("part");
        let mut file = File::create(&part)?;
        file.write_all(&text)?;
        file.sync_all()?;
        drop(file);
        fs::rename(part, &self.file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn the_state_outlives_a_start_and_a_broken_file() {
        let folder = Folder::new();
        let updates = folder.path("updates");
        let store = Store::open(&updates);
        assert_eq!(store.read(), State::default());
        assert!(store.read().automatic);
        let failed = Failed {
            version: Version(0, 3, 0),
            reason: Reason::FellBack,
            told: false,
        };
        let change = |state: &mut State| {
            state.automatic = false;
            state.failed = Some(failed.clone());
        };
        store.change(change).unwrap();
        // Another start, or another process that runs beside this one.
        let other = Store::open(&updates);
        assert_eq!(other.read(), store.read());
        assert_eq!(other.read().failed, Some(failed));
        other.change(|state| state.looked = Some(5)).unwrap();
        assert_eq!(store.read().looked, Some(5));
        // What is known stays known.
        fs::write(updates.join("state.json"), "{").unwrap();
        assert!(!store.read().automatic);
        assert_eq!(Store::open(&updates).read(), State::default());
        // What a later version wrote, and what an earlier one did not.
        let later = r#"{"automatic":false,"new":1,"ready":{"version":2},"taken":null}"#;
        fs::write(updates.join("state.json"), later).unwrap();
        let read = Store::open(&updates).read();
        assert!(!read.automatic && read.ready.is_none());
    }

    #[test]
    fn a_choice_holds_where_nothing_can_be_written() {
        let folder = Folder::new();
        // A file stands where the folder has to be.
        fs::write(folder.path("updates"), "").unwrap();
        let store = Store::open(&folder.path("updates"));
        assert!(store.change(|state| state.automatic = false).is_err());
        assert!(!store.read().automatic);
    }
}
