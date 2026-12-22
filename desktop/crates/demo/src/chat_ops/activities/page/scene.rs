//! What the app gives the activity layer for pages, and what it takes in
//! from a running page: the engine and the waker once, what a page raised
//! whenever the app is woken, the keys and the pointer a page holds, and a
//! stop at the app's exit.
use super::*;
use stellarr_client::chat_ops::players;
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
    /// A page for a video's player at `src`, where an engine is installed to
    /// run it and the instance has an origin for the page to stand at.
    pub(in crate::chat_ops) fn player_page(&self, src: &str, title: &str) -> Option<PageBody> {
        let pages = &self.activity.pages;
        pages.setup.as_ref()?;
        let origin = players::home(&self.home)?;
        Some(PageBody::player(origin, src.into(), title.into(), pages))
    }
    /// The display's scale, for a page's picture.
    pub(in crate::chat_ops) fn page_scale(&self) -> f32 {
        self.activity.scale.unwrap_or(1.0)
    }
    /// Takes in what the running activities and the players in messages
    /// raised since the last call: a new picture, its focus leaving past an
    /// edge, a dock peek, a notice, its own full screen, a copy.
    /// True when the screen changed. The app calls it whenever it is woken.
    pub fn receive_activity(&mut self, now: u64) -> bool {
        let played = self.receive_players(now);
        self.receive_sides(now) || played
    }
    fn receive_sides(&mut self, now: u64) -> bool {
        let asks = Side::BOTH.map(|side| {
            let s = self.activity.sessions.on_mut(side);
            s.map_or_else(Vec::new, |s| s.body.asks())
        });
        if asks.iter().all(Vec::is_empty) {
            return false;
        }
        let mut redraw = false;
        for (side, asks) in Side::BOTH.into_iter().zip(asks) {
            for ask in asks {
                redraw |= self.grant(side, ask, now)
            }
        }
        self.one_pointer();
        let was = self.docks_up();
        self.sync_body();
        redraw | (self.docks_up() != was)
    }
    /// Does what one of the activities raised. True when the screen changed.
    fn grant(&mut self, side: Side, ask: Ask, now: u64) -> bool {
        match ask {
            Ask::Redraw => true,
            Ask::Left { next } => self.focus_left(side, next),
            Ask::Peek => self.peek_dock(side, now),
            Ask::Notice(text) => {
                self.activity.say(&text);
                true
            }
            Ask::Full(full) => self.page_full_screen(side, full),
            // The app's loop hands it to the system's clipboard. A request
            // the app has not sent yet keeps its turn.
            Ask::Copy(text) => {
                let free = self.action.is_none();
                if free {
                    self.action = Some(Action::Copy(text));
                }
                free
            }
            // An activity opens no windows.
            Ask::Open(_) => false,
        }
    }
    /// A page has the keyboard and takes keys as they are, so the app's
    /// input sends each key going down and coming up. Asked for every key.
    pub fn wants_raw_keys(&self) -> bool {
        let menu = self.shell.menu.is_some();
        !menu && Side::BOTH.into_iter().any(|side| self.raw_keys_on(side)) || self.player_raw_keys()
    }
    fn raw_keys_on(&self, side: Side) -> bool {
        let running = self.activity.sessions.on(side);
        let Some(s) = running.filter(|s| s.body.raw_keys()) else {
            return false;
        };
        if side == Side::Call && self.on_stage() {
            return self.shell.stage.slot.keys;
        }
        // Not while a card covers it or one of the app's own controls has
        // the keyboard, where Enter and Space are theirs.
        let full = self.mode_on(side) == Some(Mode::Full);
        (s.focused || full)
            && s.focus.is_none_or(|t| t == Target::Body)
            && s.state(self.activity.clock).is_none()
    }
    /// The running page holds the pointer or asks to: the app keeps the
    /// system's pointer hidden in the window and hands on how it moves.
    pub fn pointer_lock(&self) -> bool {
        self.activity.sessions.both().any(|s| s.body.pointer_lock())
    }
    /// Whether the app keeps the pointer for the page: its answer when the
    /// page asked, false when it let go.
    pub fn pointer_held(&mut self, held: bool) {
        let a = &mut self.activity;
        let asks = |s: &&Session| s.body.pointer_lock();
        let one = a.sessions.both().find(asks).map(Session::side);
        a.locked = one.filter(|_| held);
        for s in a.sessions.both_mut() {
            s.body.hold_pointer(a.locked == Some(s.side()))
        }
    }
    /// While one page has the pointer the other's ask for it is refused.
    fn one_pointer(&mut self) {
        let a = &mut self.activity;
        let locks = |s: &&Session| s.body.pointer_lock();
        a.locked = a
            .locked
            .filter(|side| a.sessions.on(*side).filter(locks).is_some());
        let Some(side) = a.locked else { return };
        for s in a.sessions.both_mut().filter(|s| s.side() != side) {
            s.body.hold_pointer(false)
        }
    }
    /// The held pointer moved by this much, in logical pixels.
    pub fn pointer_motion(&mut self, dx: f32, dy: f32) {
        for s in self.activity.sessions.both_mut() {
            s.body.motion(dx, dy)
        }
    }
    /// Esc gives the pointer back before it does anything else, as in a
    /// browser, and the window losing the focus does too. True when Esc
    /// was used so.
    pub(crate) fn pointer_event(&mut self, event: &Event) -> bool {
        let escape = matches!(event, Event::Key(Key::Escape));
        if !(escape || matches!(event, Event::Blur)) || !self.pointer_lock() {
            return false;
        }
        self.pointer_held(false);
        escape
    }
    /// Stops what the running activities and the players in messages run,
    /// waiting up to `patience`: for the app's exit, when a helper left to
    /// stop by itself would be cut off.
    pub fn stop_activities(&mut self, patience: Duration) {
        // Both are told before either is waited for, a little longer than
        // the helpers have.
        let running = self.activity.sessions.both_mut();
        let mut ends: Vec<_> = running.filter_map(|s| s.body.stop(patience)).collect();
        ends.extend(self.stop_players(patience));
        let until = Instant::now() + patience + Duration::from_millis(500);
        for end in ends {
            let _ = end.recv_timeout(until.saturating_duration_since(Instant::now()));
        }
    }
    /// Starts the engine beside the app, has it draw a page of no instance
    /// and closes it: what it is, or why it does not run here. In plain
    /// English, for a terminal.
    pub fn check_engine() -> Result<String, String> {
        Setup::find()
            .ok_or("no activity engine came with this app")?
            .check()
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
    fn focus_left(&mut self, side: Side, next: bool) -> bool {
        // On the call's stage the stage keeps the order and the keyboard.
        if side == Side::Call && self.on_stage() {
            return self.slot_left(next);
        }
        let Some(parts) = self.parts_on(side) else {
            return false;
        };
        let order = self.session_order(side, &parts);
        let running = self.activity.sessions.on_mut(side);
        let Some(s) = running.filter(|s| s.focus == Some(Target::Body)) else {
            return false;
        };
        let n = order.len();
        let at = order.iter().position(|t| *t == Target::Body).unwrap_or(0);
        s.focus = (1..n)
            .map(|i| order[if next { (at + i) % n } else { (at + n - i) % n }])
            .find(|t| *t != Target::Body);
        true
    }
    /// The page asked to show the full-screen dock a moment.
    fn peek_dock(&mut self, side: Side, now: u64) -> bool {
        if self.mode_on(side) != Some(Mode::Full) {
            return false;
        }
        let Some(s) = self.activity.sessions.on_mut(side) else {
            return false;
        };
        s.dock = true;
        s.dock_until = now + PEEK.as_millis() as u64;
        true
    }
    /// The page went into its own full screen, or left the one it asked
    /// for. Only an activity in sight goes in.
    fn page_full_screen(&mut self, side: Side, full: bool) -> bool {
        let mode = self.mode_on(side);
        // Your own in full screen lies over the stage.
        let under = side == Side::Call && self.mode_on(Side::Own) == Some(Mode::Full);
        let unseen = under || mode.is_none_or(|m| m == Mode::Hidden);
        if (mode == Some(Mode::Full)) == full || (full && unseen) {
            return false;
        }
        self.fire_on(side, if full { Target::Full } else { Target::Exit });
        true
    }
}
