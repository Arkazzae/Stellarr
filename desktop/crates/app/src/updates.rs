//! The app's side of its updates: a start that changes the version instead of
//! opening a window, the worker that looks for new versions while the app
//! runs, and the restart the person asked for. The work itself is
//! `stellarr-updater`'s.
use crate::{Wake, fatal, instance, journal};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread,
    time::Duration,
};
use stellarr_client::{system, tr, trust};
use stellarr_demo::UpdatePress;
use stellarr_updater::{Finished, Status, Step, Updates, Worker};
use winit::event_loop::EventLoopProxy;

/// None where this copy runs without one, see [instance::Start].
type Claim = Option<instance::Claim>;

/// This version runs here for the first time and has not shown yet that it
/// can: should it stop, the one before comes back, without a word from here.
static UNPROVEN: AtomicBool = AtomicBool::new(false);

/// How long a new version that shows no window has to run to count as one
/// that works, as when the window opens minimised.
const SETTLED: Duration = Duration::from_secs(20);

pub fn open() -> Option<Arc<Updates>> {
    stellarr_updater::log_to(|text| journal::note(text));
    let data = system::data_dir()?;
    Updates::open(env!("CARGO_PKG_VERSION"), &data).map(Arc::new)
}

/// Changes the version when this start is for that, before anything of this
/// one opens: `finish` is what the app that quits asked for. Gives nothing
/// when another program is the app now.
pub fn settle(updates: &Arc<Updates>, finish: bool, claim: Claim) -> Option<Claim> {
    let mut claim = claim;
    if finish || updates.at_start() {
        let again = || match instance::claim() {
            instance::Start::First(claim) => Some(claim),
            instance::Start::Second => None,
        };
        claim = match updates.finish(claim, again) {
            Finished::Elsewhere => return None,
            Finished::Here(claim) => claim,
            Finished::Broken { new, before } => {
                let page = stellarr_updater::page(before);
                let text = tr!(
                    "Wersja {new} nie uruchamia się na tym komputerze, a wersji {before} nie udało się przywrócić. Pobierz ją z tej strony:",
                    "Version {new} does not start on this computer, and version {before} could not be put back. Get it from this page:",
                    "Version {new} startet auf diesem Computer nicht, und Version {before} ließ sich nicht wiederherstellen. Hier gibt es sie:"
                );
                let text = text.replace("{new}", &new.to_string());
                let text = text.replace("{before}", &before.to_string());
                let _ = open::that_detached(&page);
                fatal::dialog("Stellarr", &format!("{text}\n{page}"));
                return None;
            }
        };
    }
    if updates.unproven() {
        UNPROVEN.store(true, Relaxed);
        let updates = updates.clone();
        let wait = thread::Builder::new().name("new-version".into());
        let _ = wait.spawn(move || {
            thread::sleep(SETTLED);
            begun(&updates)
        });
    }
    Some(claim)
}

/// Whether a version that stops now is put away and the one before comes back.
pub fn unproven() -> bool {
    UNPROVEN.load(Relaxed)
}

/// This version works here.
pub fn begun(updates: &Updates) {
    if UNPROVEN.swap(false, Relaxed) {
        updates.begun()
    }
}

/// The updates while the app runs. Without a worker, as in a build that has
/// nobody's keys to trust, there is nothing to show of them.
#[derive(Default)]
pub struct Running {
    updates: Option<Arc<Updates>>,
    worker: Option<Worker>,
    status: Option<Status>,
    wake: Option<EventLoopProxy<Wake>>,
}

impl Running {
    pub fn start(updates: Arc<Updates>, wake: EventLoopProxy<Wake>) -> Self {
        let waker = std::sync::Mutex::new(wake.clone());
        let changed = move || {
            if let Ok(wake) = waker.lock() {
                let _ = wake.send_event(Wake::Updates);
            }
        };
        // What stands ready from the start is something to press on, too.
        #[cfg(feature = "rehearsal")]
        changed();
        let worker = Worker::start(updates.clone(), trust::web, metered::metered, changed);
        Self {
            status: worker.as_ref().map(Worker::status),
            updates: Some(updates),
            worker,
            wake: Some(wake),
        }
    }
    pub fn status(&self) -> Option<&Status> {
        self.status.as_ref()
    }
    /// The first frame is on the screen.
    pub fn shown(&self) {
        // Writing that down can wait for the disk; the window cannot.
        if let Some(updates) = self.updates.clone().filter(|_| unproven()) {
            thread::spawn(move || begun(&updates));
        }
    }
    /// Takes the worker's news. True when a version was just installed at the
    /// person's word, which was one for the restart too.
    pub fn follow(&mut self) -> bool {
        let Some(worker) = &self.worker else {
            return false;
        };
        let now = worker.status();
        let before = self.status.replace(now);
        #[cfg(feature = "rehearsal")]
        if let Some(press) = self.rehearsed() {
            self.press(press);
            return false;
        }
        let installing = |s: &Status| matches!(s.step, Step::Installing(_));
        let installed = |s: &Status| matches!(s.step, Step::Installed(_));
        before.as_ref().is_some_and(installing) && self.status.as_ref().is_some_and(installed)
    }
    /// Nothing is downloaded during a call.
    pub fn hold(&self, on: bool) {
        if let Some(worker) = &self.worker {
            worker.hold(on)
        }
    }
    pub fn press(&self, press: UpdatePress) {
        let (Some(worker), Some(wake)) = (&self.worker, &self.wake) else {
            return;
        };
        match press {
            UpdatePress::Look => worker.look(),
            UpdatePress::Go => worker.go(),
            UpdatePress::Automatic(on) => worker.automatic(on),
            UpdatePress::Told => worker.told(),
            UpdatePress::Restart => {
                let _ = wake.send_event(Wake::Restart);
            }
        }
    }
    /// What a person would press, when a rehearsal of a release says so. Only
    /// its build knows the variable.
    #[cfg(feature = "rehearsal")]
    fn rehearsed(&self) -> Option<UpdatePress> {
        use stellarr_updater::Kind;
        std::env::var_os("STELLARR_REHEARSAL_PRESS")?;
        let status = self.status.as_ref()?;
        match &status.step {
            Step::Offered(_) => Some(UpdatePress::Go),
            Step::Ready(_) if status.kind.is_some_and(Kind::managed) => Some(UpdatePress::Go),
            Step::Ready(_) | Step::Installed(_) => Some(UpdatePress::Restart),
            _ => None,
        }
    }
}

/// Whether the system says that the connection is paid for by its use. Such a
/// one brings nothing the person did not ask for.
mod metered {
    /// NetworkManager's word, where that runs the connection.
    #[cfg(target_os = "linux")]
    pub fn metered() -> bool {
        const NAME: &str = "org.freedesktop.NetworkManager";
        const PATH: &str = "/org/freedesktop/NetworkManager";
        let ask = async {
            let bus = zbus::connection::Builder::system()?
                .method_timeout(std::time::Duration::from_secs(3))
                .build()
                .await?;
            // Asked first, so that nothing starts a service nobody uses.
            let running = zbus::fdo::DBusProxy::new(&bus).await?;
            if !running.name_has_owner(NAME.try_into()?).await? {
                return Ok(false);
            }
            let manager = zbus::Proxy::new(&bus, NAME, PATH, NAME).await?;
            let metered: u32 = manager.get_property("Metered").await?;
            // Yes, and yes as far as it can guess.
            zbus::Result::Ok(matches!(metered, 1 | 3))
        };
        pollster::block_on(ask).unwrap_or(false)
    }

    #[cfg(windows)]
    pub fn metered() -> bool {
        use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
        let cost = || {
            let connection = NetworkInformation::GetInternetConnectionProfile()?;
            connection.GetConnectionCost()?.NetworkCostType()
        };
        cost().is_ok_and(|cost| cost == NetworkCostType::Fixed || cost == NetworkCostType::Variable)
    }

    /// macOS tells it only to who follows the network all the time.
    #[cfg(not(any(windows, target_os = "linux")))]
    pub fn metered() -> bool {
        false
    }
}
