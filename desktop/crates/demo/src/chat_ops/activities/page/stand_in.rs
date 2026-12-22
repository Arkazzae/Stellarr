//! The stand-in helper for the tests of the players in messages, which see
//! nothing else of how a page runs.
use super::pump::Msg;
use super::*;
use std::path::PathBuf;
use stellarr_engine::Sandbox;
use stellarr_engine::fake::Mode as Fake;

/// How long a stand-in that says nothing may take, and a test waits for one
/// that does, which answers in milliseconds.
const PATIENCE: Duration = Duration::from_millis(300);
const WAIT: Duration = Duration::from_secs(10);

pub(in crate::chat_ops) struct StandIn {
    setup: Arc<Setup>,
    dir: PathBuf,
    /// How long a test waits for what it does.
    wait: Duration,
}

impl StandIn {
    /// The pages of `c` run in the stand-in from now on. The person pinned
    /// every instance's certificate.
    pub(in crate::chat_ops) fn new(c: &mut ChatScene, name: &str) -> StandIn {
        let dir = std::env::temp_dir().join(format!("stellarr-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut setup = Setup::fake(Fake::Normal, &dir, WAIT);
        setup.pinned = Arc::new(|_| Some("PINNED".into()));
        let setup = Arc::new(setup);
        c.activity.pages = Pages {
            setup: Some(setup.clone()),
            wake: Some(Arc::new(|| {})),
        };
        StandIn {
            setup,
            dir,
            wait: WAIT,
        }
    }
    fn with(mut self, c: &mut ChatScene, setup: Setup) -> StandIn {
        self.setup = Arc::new(setup);
        c.activity.pages.setup = Some(self.setup.clone());
        self
    }
    /// The same for a stand-in that never says hello.
    pub(in crate::chat_ops) fn silent(c: &mut ChatScene, name: &str) -> StandIn {
        let own = StandIn::new(c, name);
        let setup = Setup::fake(Fake::Silent, &own.dir, PATIENCE);
        own.with(c, setup)
    }
    /// The same in an AppImage, which only tries the engine's sandbox.
    pub(in crate::chat_ops) fn appimage(c: &mut ChatScene, name: &str, mode: Fake) -> StandIn {
        let own = StandIn::new(c, name);
        let mut setup = Setup::fake(mode, &own.dir, WAIT);
        setup.sandbox = Sandbox::Try;
        own.with(c, setup)
    }
    /// The real engine of the package whose helper `STELLARR_ENGINE_HELPER`
    /// names, with every address on the internet at `port` of this machine.
    #[cfg(target_os = "linux")]
    pub(in crate::chat_ops) fn package(c: &mut ChatScene, name: &str, port: u16) -> StandIn {
        let helper = std::env::var_os("STELLARR_ENGINE_HELPER").expect("STELLARR_ENGINE_HELPER");
        let mut own = StandIn::new(c, name);
        own.wait = Duration::from_secs(45);
        let folder = PathBuf::from(helper);
        let mut setup = Setup::package(folder.parent().unwrap(), &own.dir);
        assert_ne!(setup.sandbox, Sandbox::Off, "a package without its word");
        let mut switches = setup::engine_switches();
        switches.extend([
            format!("host-resolver-rules=MAP * 127.0.0.1:{port}"),
            format!("ip-address-space-overrides=127.0.0.1:{port}=public"),
        ]);
        setup.switches(switches);
        own.with(c, setup)
    }
    pub(in crate::chat_ops) fn started(&self) -> usize {
        self.setup.watch.starts.load(Ordering::SeqCst)
    }
    /// How many were told to close.
    pub(in crate::chat_ops) fn stopped(&self) -> usize {
        self.setup.watch.stops.lock().unwrap().len()
    }
    /// The engine's switches of start `start`, the first of them 1.
    pub(in crate::chat_ops) fn switches(&self, start: usize) -> Vec<String> {
        self.setup.watch.switches.lock().unwrap()[start - 1].clone()
    }
    /// Whether the page of a start was told this, as the stand-in repeats it.
    pub(in crate::chat_ops) fn heard(&self, start: usize, line: &str) -> bool {
        self.setup.watch.said(start, line)
    }
    pub(in crate::chat_ops) fn lines(&self, start: usize) -> Vec<String> {
        self.setup.watch.lines(start)
    }
    /// The page of a start does what `stellarr_engine::fake` knows as `what`.
    pub(in crate::chat_ops) fn does(&self, start: usize, what: &str) {
        let run = self.setup.watch.runs.lock().unwrap()[start - 1].clone();
        let text = format!("fake:{what}");
        let _ = run.tx.send(Msg::Send(ToHelper::Commit { text }));
    }
    /// Takes in what the pages raise, as the app does when woken, until
    /// `done`.
    pub(in crate::chat_ops) fn until(
        &self,
        c: &mut ChatScene,
        what: &str,
        mut done: impl FnMut(&mut ChatScene) -> bool,
    ) {
        let start = Instant::now();
        loop {
            c.receive_activity(0);
            if done(c) {
                return;
            }
            assert!(start.elapsed() < self.wait, "waited for {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
