//! Looks for new versions while the app runs, brings them and makes them
//! ready, on a thread of its own.

use crate::{
    Fetcher, Kind, Place, Reason, Release, Updates, Version,
    install::Stopped,
    log,
    run::{run, says},
    state::{Ready, Taken},
};
use reqwest::ClientBuilder;
use std::{
    fs,
    path::Path,
    process::Command,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use stellarr_downloads::room;
use tokio::{
    sync::{mpsc, watch},
    time::{Instant, sleep_until},
};

/// How long after the start the first look is: the app has its own to load
/// first.
const FIRST: Duration = match cfg!(any(test, feature = "rehearsal")) {
    true => Duration::from_millis(500),
    false => Duration::from_secs(30),
};
/// How long after a look the next one is.
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// How long after one that came to nothing.
const AGAIN: Duration = Duration::from_secs(30 * 60);
/// A start does not look again so soon after a look, in seconds.
const RECENT: u64 = 60 * 60;
/// How long a password may be thought about, and a package manager may work.
const INSTALLING: Duration = Duration::from_secs(24 * 60 * 60);

/// A version there is, as it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub version: Version,
    /// The day it came out, as `2026-12-31`.
    pub date: String,
    /// How large its package is. 0 for a copy that brings none.
    pub size: u64,
}

/// How far a new version is.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Nobody has looked since the app started.
    Idle,
    Looking,
    /// None is newer than the one that runs.
    Newest,
    /// There is one, and the person's word brings it.
    Offered(Offer),
    /// There is one, and this copy cannot bring it: the person has to, from
    /// its page. A build of somebody's own has no other reason than that.
    Elsewhere(Offer, Option<Reason>),
    /// So many bytes of it are here. Nothing more comes while it is held.
    Loading {
        offer: Offer,
        have: u64,
        held: bool,
    },
    /// It is being unpacked beside the one that runs.
    Preparing(Offer),
    /// It stands ready: a restart takes it, or the package manager once the
    /// password was given ([Kind::managed]).
    Ready(Offer),
    /// The password is asked for, or the package manager is at work.
    Installing(Offer),
    /// The package manager is done, and a restart opens the new version.
    Installed(Offer),
    /// It came to nothing, and another try may do better.
    Failed(Option<Offer>, Reason),
}

/// What there is to show of the updates.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub own: Version,
    /// Whether the app looks by itself.
    pub automatic: bool,
    /// When it last heard which version is the newest, in seconds of the
    /// clock.
    pub looked: Option<u64>,
    /// Nothing for a build of somebody's own.
    pub kind: Option<Kind>,
    pub step: Step,
    /// A version that was tried and taken back, until the person was told.
    pub taken_back: Option<Version>,
}

/// What the person pressed.
enum Press {
    Look,
    Go,
    Switch,
}

/// The status, and who hears of its changes.
struct Shown {
    status: Mutex<Status>,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Shown {
    fn status(&self) -> MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut Status)) {
        let before = self.status().clone();
        change(&mut self.status());
        if *self.status() != before {
            (self.wake)();
        }
    }

    fn step(&self, step: Step) {
        self.change(|status| status.step = step);
    }
}

/// The updates of an app that runs. The work ends with the process.
pub struct Worker {
    updates: Arc<Updates>,
    shown: Arc<Shown>,
    presses: mpsc::UnboundedSender<Press>,
    hold: watch::Sender<bool>,
}

impl Worker {
    /// `client` brings the authorities to trust and `metered` tells whether
    /// the connection is one the person pays for by its use; both are asked on
    /// the updates' own thread, and not before there is something to look for.
    /// `wake` is called after every change of the [Status].
    ///
    /// A build without keys has nobody to believe, and gives nothing.
    pub fn start(
        updates: Arc<Updates>,
        client: impl Fn() -> ClientBuilder + Send + 'static,
        metered: impl Fn() -> bool + Send + 'static,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Option<Worker> {
        if updates.source.keys.is_empty() {
            return None;
        }
        let shown = Arc::new(Shown {
            status: Mutex::new(updates.status()),
            wake: Box::new(wake),
        });
        let (presses, pressed) = mpsc::unbounded_channel();
        let (hold, held) = watch::channel(false);
        let work = Work {
            client: Box::new(client),
            fetcher: None,
            updates: updates.clone(),
            shown: shown.clone(),
            pressed,
            held,
            metered: Box::new(metered),
            found: None,
        };
        let thread = std::thread::Builder::new().name("stellarr-updates".into());
        thread.spawn(move || work.run()).ok()?;
        Some(Worker {
            updates,
            shown,
            presses,
            hold,
        })
    }

    pub fn status(&self) -> Status {
        self.shown.status().clone()
    }

    /// The person asks whether there is a new version.
    pub fn look(&self) {
        let _ = self.presses.send(Press::Look);
    }

    /// The person wants the version on offer: to have it brought, to have it
    /// installed when it is here and the package manager does that, or to have
    /// another try at what failed.
    pub fn go(&self) {
        let _ = self.presses.send(Press::Go);
    }

    /// Whether the app looks by itself from now on.
    pub fn automatic(&self, on: bool) {
        let _ = self.updates.store.change(|state| state.automatic = on);
        self.shown.change(|status| status.automatic = on);
        let _ = self.presses.send(Press::Switch);
    }

    /// The person has seen that a version was taken back.
    pub fn told(&self) {
        let _ = self.updates.store.change(|state| {
            if let Some(failed) = &mut state.failed {
                failed.told = true;
            }
        });
        self.shown.change(|status| status.taken_back = None);
    }

    /// Nothing is downloaded while this is on, as during a call.
    pub fn hold(&self, on: bool) {
        self.hold
            .send_if_modified(|hold| std::mem::replace(hold, on) != on);
    }
}

impl Updates {
    /// What there is to show at a start.
    fn status(&self) -> Status {
        let state = self.store.read();
        let ready = state.ready.map(|ready| Offer {
            version: ready.version,
            date: ready.date,
            size: ready.size,
        });
        let back =
            |failed: &crate::state::Failed| !failed.told && failed.reason == Reason::FellBack;
        Status {
            own: self.own,
            automatic: state.automatic,
            looked: state.looked,
            kind: self.place.as_ref().map(|place| place.kind),
            step: ready.map_or(Step::Idle, Step::Ready),
            taken_back: state.failed.filter(back).map(|failed| failed.version),
        }
    }
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| now.as_secs())
}

struct Work {
    updates: Arc<Updates>,
    client: Box<dyn Fn() -> ClientBuilder + Send>,
    fetcher: Option<Fetcher>,
    shown: Arc<Shown>,
    pressed: mpsc::UnboundedReceiver<Press>,
    held: watch::Receiver<bool>,
    metered: Box<dyn Fn() -> bool + Send>,
    /// The release the last look found.
    found: Option<Release>,
}

impl Work {
    fn run(mut self) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        if let Ok(runtime) = runtime {
            runtime.block_on(self.work());
        }
    }

    async fn work(&mut self) {
        let mut next = Instant::now() + self.first();
        let mut tidy = Some(Instant::now() + FIRST / 5);
        loop {
            let automatic = self.shown.status().automatic;
            let press = tokio::select! {
                press = self.pressed.recv() => match press {
                    Some(press) => press,
                    None => return,
                },
                _ = sleep_until(tidy.unwrap_or(next)), if tidy.is_some() => {
                    tidy = (!self.tidy()).then(|| Instant::now() + FIRST / 5);
                    continue;
                }
                // The time for a look.
                _ = sleep_until(next), if automatic => {
                    let worked = self.look(false).await;
                    next = Instant::now() + if worked { EVERY } else { AGAIN };
                    continue;
                }
            };
            let worked = match press {
                Press::Look => self.look(true).await,
                Press::Go => self.go().await,
                Press::Switch => continue,
            };
            next = Instant::now() + if worked { EVERY } else { AGAIN };
        }
    }

    /// How long until the first look.
    fn first(&self) -> Duration {
        let looked = self.shown.status().looked;
        // What broke off, as when the app was closed on it, goes on at once.
        let parts = |place: &Place| !place.parts(&self.updates.folder).is_empty();
        let broke_off = self.updates.place.as_ref().is_some_and(parts);
        // A clock that was set back says nothing.
        match looked.and_then(|at| now().checked_sub(at)) {
            Some(ago) if ago < RECENT && !broke_off => {
                EVERY.saturating_sub(Duration::from_secs(ago))
            }
            _ => FIRST,
        }
    }

    /// Removes the version before once this one has settled, and what a change
    /// that came to nothing left. `false` while that has to wait.
    fn tidy(&self) -> bool {
        let state = self.updates.store.read();
        match &self.updates.place {
            Some(_) if state.taken.is_some() => false,
            Some(place) if state.ready.is_none() => place.clear(&self.updates.folder),
            _ => true,
        }
    }

    fn failed(&self, offer: Option<Offer>, reason: Reason) -> bool {
        match &offer {
            Some(offer) => log(&format!("version {}: {reason}", offer.version)),
            None => log(&format!("looking for a version: {reason}")),
        }
        self.shown.step(Step::Failed(offer, reason));
        false
    }

    /// Asks for the newest version, and brings it when nothing speaks against
    /// it. Gives whether that worked out.
    async fn look(&mut self, asked: bool) -> bool {
        let before = self.shown.status().step.clone();
        let here = match &before {
            Step::Ready(offer) | Step::Installed(offer) => Some(offer.version),
            _ => None,
        };
        // What is on the screen changes only for somebody who asked.
        if asked || before == Step::Idle {
            self.shown.step(Step::Looking);
        }
        let kind = self.updates.place.as_ref().map(|place| place.kind.name());
        let found = match self.fetcher() {
            Some(fetcher) => fetcher.newest(self.updates.own, kind).await,
            None => Err(Reason::Network),
        };
        let found = match found {
            Ok(found) => found,
            Err(reason) if here.is_none() => return self.failed(None, reason),
            Err(_) => {
                self.shown.step(before);
                return false;
            }
        };
        let at = now();
        let _ = self.updates.store.change(|state| state.looked = Some(at));
        self.shown.change(|status| status.looked = Some(at));
        let newer = found.filter(|release| here.is_none_or(|here| release.version > here));
        let Some(release) = newer else {
            let none = here.is_none();
            self.shown.step(if none { Step::Newest } else { before });
            return true;
        };
        let offer = offer(&release);
        self.found = Some(release);
        if let Some(reason) = self.obstacle(&offer) {
            let why = reason.map_or("this is no package".into(), |why| why.to_string());
            log(&format!(
                "version {} is out, not for here: {why}",
                offer.version
            ));
            self.shown.step(Step::Elsewhere(offer, reason));
            return true;
        }
        let automatic = self.shown.status().automatic;
        if automatic && !(self.metered)() {
            return self.bring(asked).await;
        }
        self.shown.step(Step::Offered(offer));
        true
    }

    /// The connection to the releases, made for the first look.
    fn fetcher(&mut self) -> Option<Fetcher> {
        if self.fetcher.is_none() {
            self.fetcher = Fetcher::new((self.client)(), self.updates.source.clone());
        }
        self.fetcher.clone()
    }

    /// Why this copy cannot bring that version itself, if it cannot.
    fn obstacle(&self, offer: &Offer) -> Option<Option<Reason>> {
        let Some(place) = &self.updates.place else {
            return Some(None);
        };
        let failed = self.updates.store.read().failed;
        let failed = failed.filter(|failed| failed.version == offer.version);
        let failed = failed.map(|failed| failed.reason);
        failed.or_else(|| place.obstacle()).map(Some)
    }

    async fn go(&mut self) -> bool {
        let step = self.shown.status().step.clone();
        if let Some(ready) = self.updates.store.read().ready {
            return match step {
                Step::Ready(offer) | Step::Failed(Some(offer), _) => self.install(ready, offer),
                _ => true,
            };
        }
        match step {
            Step::Offered(_) | Step::Failed(Some(_), _) => self.bring(true).await,
            Step::Failed(None, _) => self.look(true).await,
            _ => true,
        }
    }

    /// Downloads the release that was found and makes it ready. One the person
    /// did not ask for stops when they switch off that it comes by itself.
    async fn bring(&mut self, asked: bool) -> bool {
        let (Some(place), Some(release)) = (self.updates.place.clone(), self.found.clone()) else {
            return false;
        };
        let offer = offer(&release);
        let (Some(package), Some(fetcher)) = (&release.package, self.fetcher()) else {
            return false;
        };
        let folder = &self.updates.folder;
        if let Err(error) = fs::create_dir_all(folder) {
            return self.failed(Some(offer), error.into());
        }
        // Only the newest version is worth the room.
        let _ = self.updates.store.change(|state| state.ready = None);
        place.clear(folder);
        let part = place.part(folder, package.sha256);
        for other in place.parts(folder) {
            if other != part {
                let _ = fs::remove_file(other);
            }
        }
        let here = part.metadata().map_or(0, |part| part.len());
        let needed = package.size.saturating_sub(here) + place.kind.unpacked(package.size);
        let beside = part.parent().unwrap_or(Path::new("."));
        if room(beside).is_some_and(|room| room < needed) {
            return self.failed(Some(offer), Reason::Space);
        }

        log(&format!("version {} is on its way", offer.version));
        let (shown, mut held, mut hold) = (&self.shown, self.held.clone(), self.held.clone());
        let (mut last, coming) = (None, offer.clone());
        let mut progress = |have: u64| {
            // Whoever watches sees a hundred steps.
            let hundredth = have * 100 / package.size;
            if last.replace(hundredth) != Some(hundredth) {
                let (offer, held) = (coming.clone(), *self.held.borrow());
                shown.step(Step::Loading { offer, have, held });
            }
        };
        let bring = fetcher.package(release.version, package, &part, &mut hold, &mut progress);
        let mut bring = std::pin::pin!(bring);
        let brought = loop {
            tokio::select! {
                brought = &mut bring => break brought,
                Ok(()) = held.changed() => {
                    let now = *held.borrow_and_update();
                    shown.change(|status| {
                        if let Step::Loading { held, .. } = &mut status.step {
                            *held = now;
                        }
                    });
                }
                press = self.pressed.recv() => match press {
                    Some(Press::Switch) if !asked && !shown.status().automatic => {
                        shown.step(Step::Offered(offer));
                        return true;
                    }
                    Some(_) => {}
                    None => return false,
                }
            }
        };
        if let Err(reason) = brought {
            return self.not_brought(offer, reason);
        }
        shown.step(Step::Preparing(offer.clone()));
        let prepared = place.prepare(folder, &part, release.version);
        let prepared = prepared.and_then(|()| {
            let ready = Ready {
                version: release.version,
                date: release.date.clone(),
                size: package.size,
                sha256: package.sha256,
            };
            fs::write(folder.join(MANIFEST), &release.manifest)?;
            Ok(self
                .updates
                .store
                .change(|state| state.ready = Some(ready))?)
        });
        if let Err(reason) = prepared {
            return self.not_brought(offer, reason);
        }
        log(&format!("version {} stands ready", offer.version));
        self.shown.step(Step::Ready(offer));
        true
    }

    /// A package this computer will not take is not brought or put to the
    /// person's password again and again: its page is left to them.
    fn not_brought(&self, offer: Offer, reason: Reason) -> bool {
        if matches!(reason, Reason::Refused | Reason::Unpack | Reason::Manager) {
            log(&format!("version {}: {reason}", offer.version));
            self.updates.failed(offer.version, reason);
            self.shown.step(Step::Elsewhere(offer, Some(reason)));
            return true;
        }
        self.failed(Some(offer), reason)
    }

    /// Has the package manager install the version that stands ready. That
    /// takes until the person has given the password.
    fn install(&mut self, ready: Ready, offer: Offer) -> bool {
        let Some(place) = self
            .updates
            .place
            .as_ref()
            .filter(|place| place.kind.managed())
        else {
            return true;
        };
        self.shown.step(Step::Installing(offer.clone()));
        let folder = &self.updates.folder;
        let [pkexec, program] = place.install();
        let mut install = Command::new(pkexec);
        install.arg(program).arg(folder.join(MANIFEST));
        let ended = run(install.arg(place.stage(folder).next), INSTALLING);
        let code = ended.and_then(|(status, _)| status.code());
        // Somebody else may have installed it meanwhile.
        let done = code == Some(0) || code == Some(Stopped::Older as i32);
        if !done || !says(place, &place.app, ready.version) {
            let reason = match done {
                true => Reason::Manager,
                false => Stopped::reason(code),
            };
            return self.not_brought(offer, reason);
        }
        let taken = Taken {
            from: self.updates.own,
            to: ready.version,
            starts: 0,
        };
        let _ = self.updates.store.change(|state| {
            state.ready = None;
            state.taken = Some(taken);
        });
        place.clear(folder);
        log(&format!("version {} is installed", ready.version));
        self.shown.step(Step::Installed(offer));
        true
    }
}

/// The manifest of the version that stands ready, for the program that
/// installs it.
const MANIFEST: &str = "manifest";

fn offer(release: &Release) -> Offer {
    Offer {
        version: release.version,
        date: release.date.clone(),
        size: release.package.as_ref().map_or(0, |package| package.size),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::{
        Keys, Place, Source,
        manifest::tests::{Signer, body},
        testing::{Folder, Reply, Server},
    };
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

    /// A package: a program that says its version, and the room a real one
    /// takes.
    fn package() -> Vec<u8> {
        let script = "#!/bin/sh\necho stellarr-desktop 0.2.0\nexit\n";
        [script.as_bytes(), &[b'#'; 300_000]].concat()
    }

    fn release(path: &str, from: usize) -> Reply {
        let kind = Kind::AppImage.name();
        match path {
            "/tags" => Reply::Whole(br#"[{"ref":"refs/tags/desktop-v0.2.0"}]"#.into()),
            p if p.ends_with(".json") => {
                let body = body("0.2.0", kind, "Stellarr.AppImage", &package());
                Reply::Whole(Signer::new(1).sign(&body).into())
            }
            _ if from > 0 => Reply::Rest(package(), from),
            _ => Reply::Whole(package()),
        }
    }

    struct Copy {
        folder: Folder,
        server: Server,
    }

    impl Copy {
        fn new(reply: impl Fn(&str, usize) -> Reply + Send + Sync + 'static) -> Copy {
            let copy = Copy {
                folder: Folder::new(),
                server: Server::new(reply),
            };
            fs::write(copy.folder.path("Stellarr.AppImage"), "old").unwrap();
            copy
        }

        fn updates(&self, place: bool) -> Arc<Updates> {
            let place = place.then(|| Place {
                kind: Kind::AppImage,
                app: self.folder.path("Stellarr.AppImage"),
                unpacked: false,
            });
            let source = Source {
                tags: format!("{}/tags", self.server.address),
                files: format!("{}/files", self.server.address),
                keys: Keys::read(&Signer::new(1).public()),
                https: false,
                version: None,
            };
            let own = Version(0, 1, 1);
            Arc::new(Updates::of(own, place, &self.folder.path("data"), source))
        }

        fn start(&self, updates: Arc<Updates>, metered: bool) -> Worker {
            let client = || reqwest::Client::builder().no_proxy();
            Worker::start(updates, client, move || metered, || ()).unwrap()
        }

        /// Waits until that many questions were asked.
        fn asked(&self, many: usize) {
            let until = std::time::Instant::now() + Duration::from_secs(20);
            while self.server.asked().len() < many {
                assert!(std::time::Instant::now() < until, "no more questions");
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        fn packages(&self) -> usize {
            let asked = self.server.asked();
            let packages = asked.iter().filter(|asked| asked.contains(".AppImage"));
            packages.count()
        }
    }

    /// The step once it is one that `done` names.
    fn step(worker: &Worker, done: fn(&Step) -> bool) -> Step {
        let until = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            let step = worker.status().step;
            if done(&step) {
                return step;
            }
            assert!(std::time::Instant::now() < until, "still {step:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn offered() -> Offer {
        Offer {
            version: Version(0, 2, 0),
            date: "2026-12-31".into(),
            size: package().len() as u64,
        }
    }

    fn ready(step: &Step) -> bool {
        matches!(step, Step::Ready(_))
    }

    #[test]
    fn a_new_version_comes_by_itself_and_stands_ready() {
        let copy = Copy::new(release);
        let updates = copy.updates(true);
        let worker = copy.start(updates.clone(), false);
        assert_eq!(step(&worker, ready), Step::Ready(offered()));
        assert!(worker.status().looked.is_some());
        assert!(updates.at_start());
        let place = updates.place.as_ref().unwrap();
        assert_eq!(place.parts(&updates.folder).len(), 0);
        // The next look finds nothing newer, and it still stands there.
        let asked = copy.server.asked().len();
        worker.look();
        copy.asked(asked + 2);
        assert_eq!(step(&worker, ready), Step::Ready(offered()));
        assert_eq!(copy.packages(), 1);
        // A start soon after that asks nobody.
        let asked = copy.server.asked().len();
        let again = copy.start(copy.updates(true), false);
        assert_eq!(again.status().step, Step::Ready(offered()));
        std::thread::sleep(FIRST * 2);
        assert_eq!(copy.server.asked().len(), asked);
    }

    #[test]
    fn switched_off_nobody_is_asked_until_the_person_does() {
        let copy = Copy::new(release);
        let updates = copy.updates(true);
        updates
            .store
            .change(|state| state.automatic = false)
            .unwrap();
        let worker = copy.start(updates, false);
        std::thread::sleep(FIRST * 3);
        assert!(copy.server.asked().is_empty());
        assert_eq!(worker.status().step, Step::Idle);
        worker.look();
        let offer = step(&worker, |step| matches!(step, Step::Offered(_)));
        assert_eq!(offer, Step::Offered(offered()));
        assert_eq!(copy.packages(), 0);
        worker.go();
        step(&worker, ready);
        // Switched on again, also for the next start.
        worker.automatic(true);
        assert!(worker.status().automatic && copy.updates(true).status().automatic);
    }

    #[test]
    fn switching_off_stops_what_came_by_itself() {
        let copy = Copy::new(|path, from| match path.ends_with(".AppImage") {
            true => Reply::Stall(package(), 100_000 * usize::from(from == 0)),
            false => release(path, from),
        });
        let worker = copy.start(copy.updates(true), false);
        step(&worker, |step| {
            matches!(step, Step::Loading { have: 1.., .. })
        });
        worker.hold(true);
        step(&worker, |step| {
            matches!(step, Step::Loading { held: true, .. })
        });
        worker.hold(false);
        step(&worker, |step| {
            matches!(step, Step::Loading { held: false, .. })
        });
        worker.automatic(false);
        let offer = step(&worker, |step| !matches!(step, Step::Loading { .. }));
        assert_eq!(offer, Step::Offered(offered()));
    }

    #[test]
    fn a_connection_paid_by_use_brings_only_what_is_asked_for() {
        let copy = Copy::new(release);
        let worker = copy.start(copy.updates(true), true);
        step(&worker, |step| matches!(step, Step::Offered(_)));
        assert_eq!(copy.packages(), 0);
        worker.go();
        step(&worker, ready);
    }

    #[test]
    fn a_download_that_breaks_off_goes_on_from_there() {
        for pressed in [true, false] {
            let copy = Copy::new(|path, from| match path.ends_with(".AppImage") {
                true if from == 0 => Reply::Cut(package(), 100_000),
                _ => release(path, from),
            });
            let mut worker = copy.start(copy.updates(true), false);
            let failed = step(&worker, |step| matches!(step, Step::Failed(..)));
            assert_eq!(failed, Step::Failed(Some(offered()), Reason::Network));
            // At a press, or with the next start, however soon that is.
            match pressed {
                true => worker.go(),
                false => worker = copy.start(copy.updates(true), false),
            }
            step(&worker, ready);
            assert_eq!(copy.packages(), 2);
        }
    }

    #[test]
    fn a_version_that_failed_here_is_left_to_the_person() {
        let copy = Copy::new(release);
        let updates = copy.updates(true);
        updates.failed(Version(0, 2, 0), Reason::FellBack);
        let worker = copy.start(updates, false);
        assert_eq!(worker.status().taken_back, Some(Version(0, 2, 0)));
        let left = step(&worker, |step| matches!(step, Step::Elsewhere(..)));
        assert_eq!(left, Step::Elsewhere(offered(), Some(Reason::FellBack)));
        worker.go();
        worker.told();
        assert_eq!(copy.packages(), 0);
        // Told once, and left alone for good.
        let again = copy.updates(true);
        assert_eq!(again.status().taken_back, None);
        assert_eq!(again.store.read().failed.unwrap().version, Version(0, 2, 0));
    }

    #[test]
    fn a_package_that_is_broken_is_brought_once() {
        let copy = Copy::new(|path, from| match path.ends_with(".AppImage") {
            true => Reply::Whole(vec![0; package().len()]),
            _ => release(path, from),
        });
        let worker = copy.start(copy.updates(true), false);
        let left = step(&worker, |step| matches!(step, Step::Elsewhere(..)));
        assert_eq!(left, Step::Elsewhere(offered(), Some(Reason::Refused)));
        let asked = copy.server.asked().len();
        worker.look();
        copy.asked(asked + 2);
        step(&worker, |step| matches!(step, Step::Elsewhere(..)));
        assert_eq!(copy.packages(), 1);
    }

    #[test]
    fn a_copy_that_cannot_change_itself_names_the_version() {
        let copy = Copy::new(release);
        let worker = copy.start(copy.updates(false), false);
        let left = step(&worker, |step| matches!(step, Step::Elsewhere(..)));
        let offer = Offer {
            size: 0,
            ..offered()
        };
        assert_eq!(left, Step::Elsewhere(offer, None));
        assert_eq!(copy.packages(), 0);
    }

    #[test]
    fn a_build_without_keys_looks_for_nothing() {
        let copy = Copy::new(release);
        let mut updates = Arc::into_inner(copy.updates(true)).unwrap();
        updates.source.keys = Keys::default();
        let client = || panic!("somebody was to be asked");
        assert!(Worker::start(Arc::new(updates), client, || false, || ()).is_none());
    }

    #[test]
    fn a_look_that_fails_says_why() {
        let quiet = Arc::new(AtomicBool::new(true));
        let off = quiet.clone();
        let copy = Copy::new(move |path, from| match off.load(Relaxed) {
            true => Reply::Status(429),
            false => release(path, from),
        });
        let worker = copy.start(copy.updates(true), false);
        let failed = step(&worker, |step| matches!(step, Step::Failed(..)));
        assert_eq!(failed, Step::Failed(None, Reason::Limited));
        assert_eq!(worker.status().looked, None);
        quiet.store(false, Relaxed);
        worker.go();
        step(&worker, ready);
    }
}
