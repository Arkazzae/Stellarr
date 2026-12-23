//! From one version to the next, over the end of the one and the start of the
//! other.
//!
//! The program that is replaced does it itself: it lets the new version take
//! its place, starts it, and watches until that one has shown its first frame.
//! A new version that ends before it came so far is taken back, and is not
//! tried again.

use crate::{
    Place, Reason, Source, Version, fetch, log,
    manifest::Package,
    place::Kind,
    run::{launch, spawn},
    state::{Failed, Ready, State, Store, Taken},
};
use std::{
    io,
    path::{Path, PathBuf},
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};

/// What a start is told that has to change the version, once the app that asked
/// for it has ended. A deb or an rpm is replaced by then, so every version has
/// to know this word.
pub const FINISH: &str = "--finish-update";
/// How often a new version may be started without ever showing its window. A
/// computer that goes off during the first start is no fault of the version's.
const STARTS: u32 = 2;
/// How long the start of a new version is watched. One that still runs then
/// and has shown nothing is left alone; its next start counts.
const WATCHED: Duration = Duration::from_secs(120);

/// The updates of this copy, on this computer and for this person.
pub struct Updates {
    /// The version that runs.
    pub(crate) own: Version,
    /// Nothing for a copy that can only say that there is a new version.
    pub(crate) place: Option<Place>,
    /// What they need between starts, in a folder of its own.
    pub(crate) folder: PathBuf,
    pub(crate) store: Store,
    pub(crate) source: Source,
}

/// How a change of version went.
#[derive(Debug, PartialEq)]
pub enum Finished<C> {
    /// Another program is the app now, and this one ends.
    Elsewhere,
    /// Nothing was changed: this program goes on as the app, with its claim.
    Here(C),
    /// The new version does not start here, and the one before could not be
    /// put back. The person needs that one's page.
    Broken { new: Version, before: Version },
}

impl Updates {
    /// `version` is this program's and `data` the app's folder on this
    /// computer.
    pub fn open(version: &str, data: &Path) -> Option<Updates> {
        let source = Source::of_this_build();
        let own = source.version.or(version.parse().ok())?;
        Some(Updates::of(own, Place::of_this_copy(), data, source))
    }

    pub(crate) fn of(own: Version, place: Option<Place>, data: &Path, source: Source) -> Updates {
        let folder = data.join("updates");
        Updates {
            own,
            place,
            store: Store::open(&folder),
            folder,
            source,
        }
    }

    fn change(&self, change: impl FnOnce(&mut State)) -> Result<(), Reason> {
        Ok(self.store.change(change)?)
    }

    /// Looks, before there is a window, whether this start is to change the
    /// version instead of opening one: then [Updates::finish] is next.
    pub fn at_start(&self) -> bool {
        let Some(place) = &self.place else {
            return false;
        };
        let state = self.store.read();
        match state.taken {
            Some(taken) if taken.to == self.own => {
                if taken.starts >= STARTS && place.can_put_back(&self.folder) {
                    return true;
                }
                let _ = self.change(|state| {
                    state.taken = Some(Taken {
                        starts: taken.starts + 1,
                        ..taken
                    });
                });
                return false;
            }
            // The one before runs: the change broke off, or somebody put the
            // old version there again. Only a folder can be half changed.
            Some(taken) => {
                let folder = matches!(place.kind, Kind::Installer | Kind::Portable);
                if taken.from == self.own && folder {
                    let _ = place.put_back(&self.folder);
                }
                self.failed(taken.to, Reason::FellBack);
                return false;
            }
            None => {}
        }
        let Some(ready) = state.ready else {
            return false;
        };
        if ready.version <= self.own || !place.stage(&self.folder).next.exists() {
            let _ = self.change(|state| state.ready = None);
            return false;
        }
        place.kind.at_start()
    }

    /// Starts the program that has [Updates::finish] to do once this one, the
    /// app, has ended.
    pub fn hand_over(&self) -> io::Result<()> {
        let exe = match &self.place {
            // The file this program runs from is gone.
            Some(place) if place.kind.managed() => place.exe(&place.app),
            _ => std::env::current_exe()?,
        };
        spawn(Command::new(exe).arg(FINISH)).map(drop)
    }

    /// Lets the version that stands ready take over, or the one before when
    /// the new one never came up, and stays until that is settled. `claim` is
    /// this program's claim to be the only copy that runs. The new version
    /// needs it; should that one end, `again` takes it once more, or gives
    /// nothing while another copy runs.
    pub fn finish<C>(&self, claim: C, again: impl FnOnce() -> Option<C>) -> Finished<C> {
        let Some(place) = &self.place else {
            return Finished::Here(claim);
        };
        let state = self.store.read();
        if let Some(taken) = &state.taken
            && taken.starts >= STARTS
        {
            return self.fall_back(place, taken, claim);
        }
        let mut taken = state.taken;
        if let Some(ready) = state.ready.filter(|_| !place.kind.managed()) {
            match self.take(place, &ready) {
                Ok(now) => taken = Some(now),
                Err(reason) => {
                    log(&format!(
                        "version {} did not take over: {reason}",
                        ready.version
                    ));
                    self.failed(ready.version, reason);
                    return Finished::Here(claim);
                }
            }
        }
        // Without a change this is an ordinary start.
        let Some(taken) = taken else {
            return Finished::Here(claim);
        };
        drop(claim);
        let child = launch(place);
        if self.comes_up(child.ok()) {
            return Finished::Elsewhere;
        }
        // Another copy that runs by now is of the new version, and settles it.
        match again() {
            Some(claim) if self.store.read().taken.is_some() => {
                self.fall_back(place, &taken, claim)
            }
            _ => Finished::Elsewhere,
        }
    }

    /// The version that stands ready takes the app's place.
    fn take(&self, place: &Place, ready: &Ready) -> Result<Taken, Reason> {
        // A single file is looked at once more: it lay there for a while.
        let next = place.stage(&self.folder).next;
        if next.is_file() {
            let package = Package {
                file: String::new(),
                size: ready.size,
                sha256: ready.sha256,
            };
            fetch::check(&next, &package)?;
        }
        let taken = Taken {
            from: self.own,
            to: ready.version,
            starts: 0,
        };
        // Written down first, or a change that breaks off is not known to be
        // one.
        self.change(|state| {
            state.ready = None;
            state.taken = Some(taken.clone());
        })?;
        place.take(&self.folder)?;
        log(&format!(
            "version {} took over from {}",
            taken.to, taken.from
        ));
        Ok(taken)
    }

    /// Whether the new version showed its first frame, or is still at it when
    /// nobody waits any more.
    fn comes_up(&self, child: Option<Child>) -> bool {
        let Some(mut child) = child else {
            return false;
        };
        let until = Instant::now() + WATCHED;
        loop {
            // Asked before the state is read: one that ends right after its
            // first frame has told so by then.
            let ended = !matches!(child.try_wait(), Ok(None));
            if self.store.read().taken.is_none() || Instant::now() > until {
                return true;
            }
            if ended {
                return false;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn fall_back<C>(&self, place: &Place, taken: &Taken, claim: C) -> Finished<C> {
        let put_back = place.put_back(&self.folder);
        self.failed(taken.to, Reason::FellBack);
        drop(claim);
        let (new, before) = (taken.to, taken.from);
        if put_back.is_ok_and(|()| launch(place).is_ok()) {
            log(&format!("version {new} did not start, {before} is back"));
            return Finished::Elsewhere;
        }
        log(&format!(
            "version {new} did not start, {before} is not back"
        ));
        Finished::Broken { new, before }
    }

    /// Writes down that this version is not for this computer.
    pub(crate) fn failed(&self, version: Version, reason: Reason) {
        let _ = self.change(|state| {
            state.ready = None;
            state.taken = None;
            state.failed = Some(Failed {
                version,
                reason,
                told: false,
            });
        });
    }

    /// Whether this version runs here for the first time and has yet to show
    /// that it can.
    pub fn unproven(&self) -> bool {
        let taken = self.store.read().taken;
        taken.is_some_and(|taken| taken.to == self.own)
    }

    /// This version works here: its first frame is on the screen.
    pub fn begun(&self) {
        if !self.unproven() {
            return;
        }
        let _ = self.change(|state| {
            state.taken = None;
            state.failed = None;
        });
        log(&format!("version {} started", self.own));
        if let Some(place) = &self.place {
            crate::apps::tell(place, self.own);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::{Digest, Keys, Kind, testing::Folder};
    use std::{cell::Cell, fs, os::unix::fs::PermissionsExt};

    const OLD: Version = Version(0, 1, 1);
    const NEW: Version = Version(0, 2, 0);

    /// An AppImage in a folder of a test's own. The versions are scripts that
    /// write down that they were started.
    struct Copy(Folder);

    impl Copy {
        fn new() -> Copy {
            let copy = Copy(Folder::new());
            copy.write("Stellarr.AppImage", "echo old >> $here/started");
            copy
        }

        fn write(&self, name: &str, script: &str) {
            let here = self.0.path("");
            let text = format!("#!/bin/sh\nhere={}\n{script}\n", here.display());
            fs::write(self.0.path(name), text).unwrap();
            let mode = fs::Permissions::from_mode(0o755);
            fs::set_permissions(self.0.path(name), mode).unwrap();
        }

        /// This copy as the program of that version sees it.
        fn of(&self, own: Version) -> Updates {
            let place = Place {
                kind: Kind::AppImage,
                app: self.0.path("Stellarr.AppImage"),
                unpacked: false,
            };
            let source = Source {
                tags: String::new(),
                files: String::new(),
                keys: Keys::default(),
                https: true,
                version: None,
            };
            Updates::of(own, Some(place), &self.0.path(""), source)
        }

        /// The new version stands ready. It is started, and then does this.
        fn ready(&self, then: &str) {
            let script = format!("echo new >> $here/started\n{then}");
            self.write(".Stellarr.AppImage.next", &script);
            let bytes = fs::read(self.0.path(".Stellarr.AppImage.next")).unwrap();
            let ready = Ready {
                version: NEW,
                date: "2026-12-31".into(),
                size: bytes.len() as u64,
                sha256: Digest::of(&bytes),
            };
            let updates = self.of(OLD);
            updates.change(|state| state.ready = Some(ready)).unwrap();
        }

        /// Which versions were started, once there are so many.
        fn started(&self, many: usize) -> Vec<String> {
            let until = Instant::now() + Duration::from_secs(20);
            loop {
                let text = fs::read_to_string(self.0.path("started")).unwrap_or_default();
                if text.lines().count() >= many || Instant::now() > until {
                    return text.lines().map(str::to_owned).collect();
                }
                thread::sleep(Duration::from_millis(10));
            }
        }

        fn app(&self) -> String {
            let text = fs::read_to_string(self.0.path("Stellarr.AppImage")).unwrap();
            let words = text.lines().nth(2).unwrap();
            words.split(' ').nth(1).unwrap().to_owned()
        }
    }

    /// The state after a first frame, as the new version writes it.
    const SHOWN: &str = r#"echo '{"taken":null}' > $here/updates/state.json"#;

    #[test]
    fn a_start_with_a_version_ready_becomes_that_version() {
        let copy = Copy::new();
        assert!(!copy.of(OLD).at_start());
        copy.ready(SHOWN);
        let old = copy.of(OLD);
        assert!(old.at_start());
        let held = Cell::new(false);
        let finished = old.finish((), || {
            held.set(true);
            Some(())
        });
        assert_eq!(finished, Finished::Elsewhere);
        assert!(!held.get(), "the new version's claim was asked for");
        assert_eq!(copy.started(1), ["new"]);
        assert_eq!(copy.app(), "new");
        assert!(!copy.of(NEW).at_start());
    }

    #[test]
    fn a_version_that_ends_before_its_first_frame_is_taken_back_for_good() {
        let copy = Copy::new();
        copy.ready("exit 1");
        assert_eq!(copy.of(OLD).finish((), || Some(())), Finished::Elsewhere);
        assert_eq!(copy.started(2), ["new", "old"]);
        assert_eq!(copy.app(), "old");
        let old = copy.of(OLD);
        assert!(!old.at_start());
        let failed = old.store.read().failed.unwrap();
        assert_eq!(
            (failed.version, failed.reason, failed.told),
            (NEW, Reason::FellBack, false)
        );
    }

    #[test]
    fn a_new_version_nobody_watches_gets_two_starts() {
        let copy = Copy::new();
        copy.ready("");
        // The watcher went with the computer.
        let old = copy.of(OLD);
        let place = old.place.as_ref().unwrap();
        let ready = old.store.read().ready.unwrap();
        old.take(place, &ready).unwrap();
        assert!(!copy.of(NEW).at_start());
        assert!(copy.of(NEW).unproven());
        assert!(!copy.of(NEW).at_start());
        let new = copy.of(NEW);
        assert!(new.at_start());
        assert_eq!(new.finish((), || None), Finished::Elsewhere);
        assert_eq!(copy.started(1), ["old"]);
        assert_eq!(copy.app(), "old");
        assert!(!copy.of(OLD).at_start());
    }

    #[test]
    fn the_first_frame_settles_it() {
        let copy = Copy::new();
        copy.ready("");
        let old = copy.of(OLD);
        let ready = old.store.read().ready.unwrap();
        old.take(old.place.as_ref().unwrap(), &ready).unwrap();
        let new = copy.of(NEW);
        assert!(!new.at_start());
        new.begun();
        assert!(!new.unproven());
        for _ in 0..5 {
            assert!(!copy.of(NEW).at_start());
        }
        assert_eq!(new.store.read().failed, None);
    }

    #[test]
    fn what_cannot_take_over_leaves_the_app_as_it_is() {
        // Something changed the file that stood ready.
        let copy = Copy::new();
        copy.ready("");
        copy.write(".Stellarr.AppImage.next", "echo other >> $here/started");
        assert_eq!(copy.of(OLD).finish(7, || None), Finished::Here(7));
        assert_eq!(copy.app(), "old");
        let failed = copy.of(OLD).store.read().failed.unwrap();
        assert_eq!(failed.reason, Reason::Refused);
        assert!(!copy.of(OLD).at_start());

        // Its folder takes nothing any more. Root writes everywhere.
        if rustix::process::getuid().is_root() {
            return;
        }
        let copy = Copy::new();
        copy.ready("");
        let mode = |mode| fs::set_permissions(copy.0.path(""), fs::Permissions::from_mode(mode));
        mode(0o500).unwrap();
        assert_eq!(copy.of(OLD).finish(7, || None), Finished::Here(7));
        mode(0o700).unwrap();
        assert_eq!(copy.app(), "old");
        assert_eq!(
            copy.of(OLD).store.read().failed.unwrap().reason,
            Reason::Folder
        );
        assert_eq!(copy.started(0), Vec::<String>::new());
    }

    #[test]
    fn another_copy_that_runs_settles_it_itself() {
        let copy = Copy::new();
        copy.ready("exit 0");
        assert_eq!(copy.of(OLD).finish((), || None), Finished::Elsewhere);
        assert_eq!(copy.started(1), ["new"]);
        assert_eq!(copy.app(), "new");
        assert!(copy.of(NEW).unproven());
    }

    #[test]
    fn without_the_version_before_the_person_is_told() {
        let copy = Copy::new();
        copy.ready("rm $here/.Stellarr.AppImage.previous; exit 1");
        let finished = copy.of(OLD).finish((), || Some(()));
        let (new, before) = (NEW, OLD);
        assert_eq!(finished, Finished::Broken { new, before });
    }

    #[test]
    fn an_old_version_put_there_by_hand_is_left_alone() {
        let copy = Copy::new();
        copy.ready("");
        let old = copy.of(OLD);
        let ready = old.store.read().ready.unwrap();
        old.take(old.place.as_ref().unwrap(), &ready).unwrap();
        copy.write("Stellarr.AppImage", "echo old >> $here/started");
        assert!(!copy.of(OLD).at_start());
        assert_eq!(copy.app(), "old");
        assert!(!copy.of(OLD).at_start());
    }

    #[test]
    fn a_version_that_is_there_by_other_ways_is_not_taken_again() {
        let copy = Copy::new();
        copy.ready("");
        assert!(!copy.of(NEW).at_start());
        assert_eq!(copy.of(NEW).store.read().ready, None);
    }
}
