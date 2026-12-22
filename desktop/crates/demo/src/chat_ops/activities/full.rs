//! Full screen, as the web's `ActivityHost` keeps it: the activity alone on
//! the canvas, and at the bottom edge a dock that comes up, stays while it is
//! used and slides away again. An activity that keeps the edge for itself
//! leaves a small handle there instead.
use super::foot::stops;
use super::window::Target;
use super::*;
use crate::shell::fade;
use stellarr_ui::motion::{Calm, FAST, Pose, SLOW, Timing};
use stellarr_ui::paint::Backdrop;

/// `.act-dock`: its height with its border, how far it stands over the bottom
/// edge, and the strip of the edge that brings it up (`.act-wake`).
const DOCK: u32 = 52;
const DOCK_UP: i32 = 14;
pub(super) const WAKE: i32 = 6;
/// Between two buttons with a line between them, and what GIPHY's mark takes
/// more.
const LINE_GAP: i32 = 13;
const MARK_GAP: i32 = 2 + 6 + page::GIPHY.0 as i32 + 6;
/// How long the dock shows on the way in, and how long it stays once nothing
/// of it is in use any more.
const PEEK_MS: u64 = 2500;
const LINGER_MS: u64 = 400;
/// The dock stays until it was used.
pub(super) const STAYS: u64 = u64::MAX;
/// The dock and the handle move as `.act-dock` and `.act-grip` do, and stand
/// still where the system asks for less motion.
const SLIDE: Timing = SLOW.calm(Calm::None);
const LIFT: Timing = FAST.calm(Calm::None);
/// `.act-dock`'s `backdrop-filter`, behind its own colour.
const GLASS: Backdrop = Backdrop {
    blur: 14.,
    saturate: 1.2,
};

impl Session {
    /// The pointer is on the dock or at its edge, its settings are open, or
    /// the keyboard is on one of its buttons.
    fn dock_used(&self) -> bool {
        self.near || self.settings || self.focus.is_some_and(Target::docked)
    }
}

impl ChatScene {
    /// Where the dock shows when it shows: the call's microphone and
    /// headphones, the Stop of each device in use and the settings, then the
    /// way back and out. A line parts the groups, and GIPHY's mark stands before the last while it is owed.
    pub(super) fn dock_on(&self, side: Side) -> (Rect, Vec<(Target, Rect)>) {
        let g = &self.geometry;
        let session = self.activity.sessions.on(side);
        let call = self.voice.is_some() && side == Side::Call;
        let mark = if session.is_some_and(|s| s.body.giphy()) {
            MARK_GAP
        } else {
            0
        };
        let mut buttons = vec![];
        let mut x = 0;
        let mut put = |t: Target, before: i32| {
            x += before;
            buttons.push((t, x));
            x += 40;
        };
        if call {
            put(Target::Mic, 0);
            put(Target::Headphones, 2);
        }
        let mut gap = if call { LINE_GAP } else { 0 };
        for t in session.into_iter().flat_map(stops) {
            put(t, gap);
            gap = 2;
        }
        put(Target::Settings, gap);
        put(Target::Exit, LINE_GAP + mark);
        put(Target::Leave, 2);
        // Its padding of 5 and its border of 1 stand around them.
        let w = x + 12;
        let y = g.h as i32 - DOCK_UP - DOCK as i32;
        let r = Rect::new((g.w as i32 - w) / 2, y, w as u32, DOCK);
        let place = |(t, x)| (t, Rect::new(r.x + 6 + x, r.y + 6, 40, 40));
        (r, buttons.into_iter().map(place).collect())
    }
    /// `.act-grip`: the handle of a held edge, larger under a finger.
    pub(super) fn grip(&self) -> Rect {
        let g = &self.geometry;
        let (w, h) = if self.shell.coarse {
            (64, 28)
        } else {
            (56, 18)
        };
        let y = g.h as i32 - WAKE - h;
        Rect::new((g.w as i32 - w) / 2, y, w as u32, h as u32)
    }
    /// The dock follows what is done with it: it comes up for a moment on the
    /// way in, stays while the pointer, the keyboard or its settings use it,
    /// and drops a moment after. An activity that takes the edge takes it
    /// down at once, unless it is in use, and a finger always finds it.
    pub(super) fn follow_dock(&mut self, side: Side, full: bool) {
        let over = |(x, y): (i32, i32)| self.dock_on(side).0.contains(x, y);
        let over = full && self.pointer.is_some_and(over);
        let (now, touch) = (self.activity.clock, self.shell.coarse);
        let always = self.activity.dock_always;
        let Some(s) = self.activity.sessions.on_mut(side) else {
            return;
        };
        let held = full && s.body.holds_edge() && !always;
        if full != s.full {
            s.full = full;
            s.menu = false;
            s.settings = false;
            s.near = false;
            s.focus = s.focus.filter(|t| *t == Target::Body);
            s.dock = full && !held;
            s.dock_until = if s.dock { now + PEEK_MS } else { 0 };
        }
        if held && !s.held {
            s.near &= over && s.dock;
            if !s.dock_used() {
                s.dock = false;
                s.dock_until = 0;
            }
        }
        s.held = held;
        if !full {
            return;
        }
        if s.dock_used() || (touch && !held) {
            s.dock = true;
            s.dock_until = 0;
        } else if s.dock && s.dock_until == 0 {
            s.dock_until = now + LINGER_MS;
        }
    }
    /// The dock, which slides out of the bottom edge and back, or the handle
    /// at an edge the activity keeps.
    pub(super) fn paint_full_dock(
        &self,
        s: &mut Surface,
        session: &Session,
        hover: Option<Target>,
    ) {
        let tones = &self.appearance.tones;
        let line = fade(WHITE, 26);
        let (r, buttons) = self.dock_on(session.side());
        let up = if session.dock { 1. } else { 0. };
        let up = s.ease_in("activity dock", session.side(), 0., up, SLIDE);
        if up > 0. {
            let away = (DOCK + 24) as f32 * (1. - up);
            s.group(Pose::faded(up).moved(0., away), r, |s| {
                s.shadow_around(r, 18, 14, 40, Color::rgba(0, 0, 0, 128));
                s.backdrop(r, 18, GLASS);
                s.rounded(r, 18, fade(tones.surface_pop, 224));
                s.border(r, 18, 1, line);
                for pair in buttons.windows(2) {
                    let (from, to) = (pair[0].1, pair[1].1);
                    let gap = to.x - from.x - 40;
                    if gap >= LINE_GAP {
                        s.fill(Rect::new(to.x - 7, r.y + 15, 1, 22), line);
                    }
                    if gap > LINE_GAP {
                        let y = r.y + (DOCK - page::GIPHY.1) as i32 / 2;
                        page::paint_giphy(s, from.x + 40 + 2 + 6, y);
                    }
                }
                for (t, b) in buttons {
                    self.paint_activity_button(s, session, t, b, hover == Some(t), false);
                }
            });
        }
        if session.held && !session.dock {
            let r = self.grip();
            let hot = hover == Some(Target::Raise);
            let seen = if hot || self.shell.coarse { 1. } else { 0.7 };
            let seen = s.ease("activity grip", (), seen, LIFT);
            let lift = s.ease("activity grip lift", (), if hot { -2. } else { 0. }, LIFT);
            s.group(Pose::faded(seen).moved(0., lift), r, |s| {
                let radius = 9;
                s.rounded(r, radius, fade(tones.surface_pop, 153));
                s.border(r, radius, 1, fade(WHITE, 36));
                let x = r.x + (r.width as i32 - 14) / 2;
                icon(s, "caretUp", x, r.y + (r.height as i32 - 14) / 2, 14, BODY);
            });
        }
    }
}
