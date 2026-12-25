//! The keyboard of a full-screen activity whose release declares
//! `input.keyboardLock`, as a browser locks it for the web client: every key
//! is the activity's while it has the screen, Esc too. Holding Esc leaves
//! full screen, whatever has the keyboard there, and a line says so for a
//! moment: on the way in, while Esc is held and after it was pressed over and
//! over. The lock ends with full screen, with the activity and while the
//! window has no keyboard; the call's keys and the system's stay theirs.
use super::window::Target;
use super::*;
use stellarr_ui::motion::{Calm, FAST, Pose, Timing};

/// How long Esc is held to leave, and after how much of it the line shows,
/// both as in Chrome.
pub(super) const HOLD_MS: u64 = 1500;
pub(super) const HINT_MS: u64 = 500;
/// As many presses within this time bring the line back, as in Chrome.
const PRESSES: usize = 3;
const PRESSES_MS: u64 = 1000;
/// How long the line stays.
pub(super) const LINE_MS: u64 = 4000;
/// How far under the upper edge it stands.
const TOP: i32 = 24;
const FADE: Timing = FAST.calm(Calm::None);

/// What the lock keeps while an activity that may have it is in full screen.
#[derive(Default)]
pub(super) struct Keyboard {
    /// Whose activity that is.
    side: Option<Side>,
    /// Since when Esc is down.
    escape: Option<u64>,
    /// When Esc was let go lately before its time.
    presses: Vec<u64>,
    /// Until when the line shows.
    line: u64,
}

impl Keyboard {
    /// When something of it changes by itself after `now`.
    pub(super) fn deadline(&self, now: u64) -> Option<u64> {
        let later = |t: &u64| *t > now;
        let hint = self.escape.map(|t| t + HINT_MS).filter(later);
        let leaves = self.escape.map(|t| t + HOLD_MS);
        let line = Some(self.line).filter(later);
        [hint, leaves, line].into_iter().flatten().min()
    }
}

impl ChatScene {
    /// The activity in full screen that may have every key, once it runs.
    fn keyboard_side(&self) -> Option<Side> {
        let now = self.activity.clock;
        Side::BOTH.into_iter().find(|side| {
            let running = self.activity.sessions.on(*side);
            running.is_some_and(|s| s.body.locks_keyboard() && s.state(now).is_none())
                && self.mode_on(*side) == Some(Mode::Full)
        })
    }
    /// The one that has every key now.
    pub(super) fn keyboard_locked(&self) -> Option<Side> {
        self.keyboard_side().filter(|_| !self.window_away())
    }
    /// Esc goes to a full-screen activity as any key does, and the app takes
    /// it only when it is held. What lies over the activity and waits for an
    /// answer hears Esc itself.
    pub fn wants_escape(&self) -> bool {
        self.keyboard_locked().is_some()
            && !self.consent_open()
            && !self.restart_asked()
            && !self.picker_shown()
            && self.end_asked().is_none()
            && self.ring_held().is_none()
            && self.shell.menu.is_none()
    }
    /// Counts how long Esc is down on its way to the activity. True when it
    /// stops here: one of the dock's controls had the keyboard, and Esc gives
    /// it back to the activity.
    pub(crate) fn escape_event(&mut self, event: &Event, now: u64) -> bool {
        let keyboard = &mut self.activity.keyboard;
        let key = match event {
            Event::Blur => {
                keyboard.escape = None;
                return false;
            }
            Event::Raw(key) if key.code == "Escape" => key,
            _ => return false,
        };
        if !key.down {
            if keyboard.escape.take().is_some() {
                keyboard.presses.retain(|t| now < t + PRESSES_MS);
                keyboard.presses.push(now);
                if keyboard.presses.len() >= PRESSES {
                    keyboard.presses.clear();
                    keyboard.line = now + LINE_MS;
                }
            }
            return false;
        }
        let Some(side) = self.keyboard_locked().filter(|_| !key.repeat) else {
            return false;
        };
        // With another key held it is a shortcut, not the way out.
        if key.modifiers == 0 {
            self.activity.keyboard.escape = Some(now);
        }
        let running = self.activity.sessions.on_mut(side);
        let Some(s) = running.filter(|s| !s.body.focused()) else {
            return false;
        };
        (s.settings, s.menu) = (false, false);
        s.focused = true;
        s.focus = Some(Target::Body);
        s.body.take_keys();
        true
    }
    /// The lock follows what is on the screen: the line shows on the way in.
    pub(super) fn follow_keyboard_lock(&mut self) {
        let side = self.keyboard_side();
        if self.activity.keyboard.side != side {
            let line = side.map_or(0, |_| self.activity.clock + LINE_MS);
            self.activity.keyboard = Keyboard {
                side,
                line,
                ..Default::default()
            };
        }
    }
    /// Esc held long enough leaves full screen and gives the pointer back.
    /// `before` is when this was last asked. True when the screen changed.
    pub(super) fn tick_keyboard_lock(&mut self, before: u64) -> bool {
        let now = self.activity.clock;
        let keyboard = &mut self.activity.keyboard;
        let shown = keyboard.line > before;
        if let (Some(side), Some(since)) = (keyboard.side, keyboard.escape) {
            if now >= since + HOLD_MS {
                keyboard.escape = None;
                self.pointer_held(false);
                self.fire_on(side, Target::Exit);
                return true;
            }
            if now >= since + HINT_MS {
                keyboard.line = keyboard.line.max(since + HINT_MS + LINE_MS);
            }
        }
        (keyboard.line > now) != shown
    }
    /// The line while it shows, and where.
    pub(super) fn keyboard_line(&self) -> Option<(Rect, &'static str)> {
        let keyboard = &self.activity.keyboard;
        keyboard.side?;
        (keyboard.line > self.activity.clock).then(|| self.keyboard_words())
    }
    fn keyboard_words(&self) -> (Rect, &'static str) {
        let words = tr!(
            "Przytrzymaj Esc, aby wyjść z pełnego ekranu",
            "Hold Esc to leave full screen",
            "Esc gedrückt halten, um das Vollbild zu beenden"
        );
        let w = Face::regular(13).width(words) + 32;
        let x = (self.geometry.w as i32 - w as i32) / 2;
        (Rect::new(x, TOP, w, 37), words)
    }
    pub(super) fn paint_keyboard_line(&self, s: &mut Surface) {
        if self.activity.keyboard.side.is_none() {
            return;
        }
        let shown = if self.keyboard_line().is_some() {
            1.
        } else {
            0.
        };
        let shown = s.ease_in("activity keyboard", (), 0., shown, FADE);
        if shown <= 0. {
            return;
        }
        let (r, words) = self.keyboard_words();
        s.group(Pose::faded(shown), r, |s| {
            s.shadow(r, 10, 34, 90, self.appearance.tones.elev_modal);
            s.rounded(r, 10, PANEL);
            let y = LineBox::centred(13, r.y + 8, 21);
            Face::regular(13).draw(s, r.x + 16, y, words, INK);
        });
    }
}
