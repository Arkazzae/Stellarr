//! What the app gives the activity layer for pages, and what it takes in
//! from a running page: the engine and the waker once, what a page raised
//! whenever the app is woken, and a stop at the app's exit.
use super::*;
use window::Target;

impl ChatScene {
    /// Looks for the engine beside the app and keeps how a running page
    /// wakes the app's loop. Until this is called no page runs.
    pub fn activity_pages(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        self.activity.pages = Pages {
            setup: Setup::find().map(Arc::new),
            wake: Some(Arc::new(wake)),
        };
    }
    /// Takes in what the running activity raised since the last call: a
    /// new picture, its focus leaving past an edge, a dock peek, a notice.
    /// True when the screen changed. The app calls it whenever it is woken.
    pub fn receive_activity(&mut self, now: u64) -> bool {
        let Some(s) = self.activity.session.as_mut() else {
            return false;
        };
        let asks = s.body.asks();
        if asks.is_empty() {
            return false;
        }
        let mut redraw = false;
        for ask in asks {
            redraw |= match ask {
                Ask::Redraw => true,
                Ask::Left { next } => self.focus_left(next),
                Ask::Peek => self.peek_dock(now),
                Ask::Notice(text) => {
                    self.activity.say(&text);
                    true
                }
            };
        }
        redraw |= self.hold_dock();
        self.sync_body();
        redraw
    }
    /// Stops what the running activity runs, waiting up to `patience`: for
    /// the app's exit, when a helper left to stop by itself would be cut off.
    pub fn stop_activities(&mut self, patience: Duration) {
        if let Some(s) = self.activity.session.as_mut() {
            s.body.stop(patience)
        }
    }
    /// Waits up to `patience` for the helper of every activity page in the
    /// app to be gone: after a panic, the pages whose scene went with it
    /// are closing. Gives how many ran and how many still run.
    pub fn wait_for_pages(patience: Duration) -> (usize, usize) {
        super::pump::wait_for_pages(patience)
    }
    /// What a card cannot do here, in words; None when it runs.
    pub(in crate::chat_ops::activities) fn unsupported(
        &self,
        entry: &Entry,
    ) -> Option<&'static str> {
        match entry.support() {
            Support::Ready => None,
            Support::Page if self.activity.pages.setup.is_some() => None,
            Support::Device => Some(web!("activities.unsupported.desktop")),
            other => Some(language::worker_message(other.reason())),
        }
    }
    /// The page gave its focus away past its edge: the app's next or
    /// previous stop takes it, never the page again.
    fn focus_left(&mut self, next: bool) -> bool {
        // On the call's stage the stage keeps the order and the keyboard.
        if self.on_stage() {
            return self.slot_left(next);
        }
        let Some(parts) = self.session_parts() else {
            return false;
        };
        let order = self.session_order(&parts);
        let full = self.activity_mode() == Some(Mode::Full);
        let s = self.activity.session.as_mut().unwrap();
        if s.focus != Some(Target::Body) {
            return false;
        }
        if full && !s.dock {
            // Full screen's own stops are on the dock, which comes up.
            s.dock = true;
            s.focus = Some(if next { Target::Exit } else { Target::Leave });
            return true;
        }
        let n = order.len();
        let at = order.iter().position(|t| *t == Target::Body).unwrap_or(0);
        s.focus = (1..n)
            .map(|i| order[if next { (at + i) % n } else { (at + n - i) % n }])
            .find(|t| *t != Target::Body);
        true
    }
    /// The page asked to show the full-screen dock a moment.
    fn peek_dock(&mut self, now: u64) -> bool {
        if self.activity_mode() != Some(Mode::Full) {
            return false;
        }
        let s = self.activity.session.as_mut().unwrap();
        s.dock = true;
        s.dock_until = now + PEEK.as_millis() as u64;
        true
    }
    /// A page that keeps the edge takes the dock down at once, unless the
    /// player is using it, as on the web.
    fn hold_dock(&mut self) -> bool {
        if self.activity.dock_always || self.activity_mode() != Some(Mode::Full) {
            return false;
        }
        let over = self
            .pointer
            .is_some_and(|(x, y)| self.dock_box().0.contains(x, y));
        let s = self.activity.session.as_mut().unwrap();
        if !s.body.holds_edge() {
            return false;
        }
        s.dock_until = 0;
        s.near &= over;
        let dock = s.near || s.focus.is_some_and(Target::docked);
        std::mem::replace(&mut s.dock, dock) != dock
    }
}
