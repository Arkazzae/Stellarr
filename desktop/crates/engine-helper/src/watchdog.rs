//! A view whose pictures stop coming although its page still moves.
//!
//! Now and then, right after a page opens, the engine sends one to four
//! pictures of it and then none, while the activity's frame (a process of
//! its own) keeps drawing. Resizing the view there and back brings the
//! pictures back; asking for a repaint gives one stale picture, and hiding
//! and showing the view does nothing.
//!
//! So for a few seconds after the page opens, a frame of it loads or the app
//! resizes the view, a view that painted and then stayed quiet for a second
//! is made a pixel shorter and given its height back, at most twice. The
//! picture of the shorter view never reaches the app. A page that keeps
//! painting is never touched; a still page is resized twice and its scripts
//! see two resize events.

use crate::{browser, note, on_ui, state};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::thread::Thread;
use std::time::{Duration, Instant};

/// How long after an event the view is watched, in milliseconds.
const WINDOW: u64 = 5000;
/// How long a view may go without a picture before it is nudged.
const QUIET: u64 = 1000;
/// Nudges for each event watched.
const NUDGES: u32 = 2;
const TICK: Duration = Duration::from_millis(250);
/// How long the view stays shorter.
const HOLD: Duration = Duration::from_millis(150);

static START: LazyLock<Instant> = LazyLock::new(Instant::now);
/// When the engine last painted the view; zero before its first picture.
static PAINTED: AtomicU64 = AtomicU64::new(0);
static SHORTER: AtomicBool = AtomicBool::new(false);
/// The next picture goes to the app whole: the one before it was held back.
static WHOLE: AtomicBool = AtomicBool::new(false);
static WATCH: Mutex<Watch> = Mutex::new(Watch {
    until: 0,
    left: 0,
    nudged: 0,
});
static WATCHER: OnceLock<Option<Thread>> = OnceLock::new();

struct Watch {
    until: u64,
    left: u32,
    nudged: u64,
}

/// Milliseconds since the helper started, from one.
fn now() -> u64 {
    START.elapsed().as_millis() as u64 + 1
}

/// Watches the view for a while: the page opened, a frame of it loaded or
/// the app resized the view.
pub(crate) fn watch() {
    *WATCH.lock().unwrap() = Watch {
        until: now() + WINDOW,
        left: NUDGES,
        nudged: 0,
    };
    let watcher = WATCHER.get_or_init(|| {
        std::thread::Builder::new()
            .name("engine-watchdog".into())
            .spawn(run)
            .ok()
            .map(|thread| thread.thread().clone())
    });
    if let Some(watcher) = watcher {
        watcher.unpark();
    }
}

/// Notes a picture of the view. False for a picture of the shorter view,
/// which the app is not shown.
pub(crate) fn painted() -> bool {
    PAINTED.store(now(), Ordering::Relaxed);
    if SHORTER.load(Ordering::Relaxed) {
        WHOLE.store(true, Ordering::Relaxed);
        return false;
    }
    true
}

/// Whether this picture must reach the app whole.
pub(crate) fn whole() -> bool {
    WHOLE.swap(false, Ordering::Relaxed)
}

/// The view's height as the engine is to see it, in CSS pixels.
pub(crate) fn height(height: i32) -> i32 {
    if SHORTER.load(Ordering::Relaxed) {
        (height - 1).max(1)
    } else {
        height
    }
}

fn run() {
    loop {
        let now = now();
        let painted = PAINTED.load(Ordering::Relaxed);
        let quiet = now.saturating_sub(painted);
        let due = {
            let mut watch = WATCH.lock().unwrap();
            if watch.left == 0 || painted > watch.until || (painted == 0 && now > watch.until) {
                None
            } else if painted > 0 && quiet >= QUIET && now - watch.nudged >= QUIET {
                watch.left -= 1;
                watch.nudged = now;
                Some(true)
            } else {
                Some(false)
            }
        };
        match due {
            // Nothing to do until the view is watched again.
            None => std::thread::park(),
            Some(false) => std::thread::sleep(TICK),
            Some(true) => {
                note(
                    2,
                    format!("no picture for {quiet} ms; view resized there and back"),
                );
                nudge(true);
                std::thread::sleep(HOLD);
                nudge(false);
            }
        }
    }
}

fn nudge(shorter: bool) {
    // Held while the task is posted, so that none is posted once the
    // browser closed and the engine may be shutting down.
    let browser = state().browser.lock().unwrap();
    if browser.is_none() {
        SHORTER.store(false, Ordering::Relaxed);
        return;
    }
    on_ui(move || {
        SHORTER.store(shorter, Ordering::Relaxed);
        browser::resized();
    });
}
