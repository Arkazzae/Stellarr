//! Your own activity in the rail's footer, as the web's `RailActivityDock`:
//! over the call's dock, its mark, its name and where it is, in its window,
//! enlarged in the room or in the background. The whole row shows the
//! window, or minimises it while it shows; the quiet cross beside it closes
//! the activity. A call's activity has no row: the call's dock leads to it.
//! The messages rail has the row too; an activity never shows over that
//! side, so there it is in the background and the row leads back to it.
use super::window::Target;
use super::*;
use crate::shell::{ellipsize, fade};
use stellarr_ui::text::centred;

/// The row: its line, 8 px, the 30 px its button keeps, 8 px.
const ROW: u32 = 47;

impl ChatScene {
    /// Your own activity, while it runs.
    fn own_activity(&self) -> Option<&Session> {
        self.activity.session.as_deref().filter(|s| !s.voice())
    }
    /// The row's height at a window width, while the rail is on screen:
    /// the messages rail's with `dm`, else the server rail's.
    pub(crate) fn rail_activity_height_at(&self, w: u32, dm: bool) -> u32 {
        if self.activity.rail_row && self.footer_shown_at(w, dm) {
            ROW
        } else {
            0
        }
    }
    /// The row's button and the cross beside it, between the rail's list
    /// and the call's dock, as the web's `.rail-activity` lays them out.
    fn rail_activity_parts(&self) -> Option<(Rect, Rect)> {
        self.own_activity()?;
        let h = self.rail_activity_height_at(self.geometry.w, self.social.open);
        let (x, span) = self.footer_span(self.social.open);
        if h == 0 || span < 80 {
            return None;
        }
        let top = self.footer_top();
        let end = x + span as i32;
        let close = Rect::new(end - 12 - 28, top + 10, 28, 28);
        let main = Rect::new(x + 6, top + 7, (close.x - 4 - x - 6) as u32, 34);
        Some((main, close))
    }
    pub(crate) fn rail_activity_controls(&self, list: &mut Vec<(Control, Rect)>) {
        if let Some((main, close)) = self.rail_activity_parts() {
            list.push((Control::RailActivity, main));
            list.push((Control::RailActivityClose, close));
        }
    }
    /// Where the activity is, in the web's words, and whether it shows in
    /// its window. Below 768 px a window fills the room, as on the web. The
    /// messages side covers it wherever it is.
    fn rail_activity_place(&self, s: &Session) -> (&'static str, bool) {
        if self.social.open {
            return (web!("activities.dock.background"), false);
        }
        let mode = if s.mode == Mode::Full {
            s.before
        } else {
            s.mode
        };
        match mode {
            Mode::Hidden => (web!("activities.dock.background"), false),
            Mode::Window if self.geometry.w >= 768 => (web!("activities.dock.window"), true),
            _ => (web!("activities.dock.enlarged"), false),
        }
    }
    /// For a screen reader: the row's name, which is what it shows, as the
    /// web's button is named by its words; what pressing it does, the web's
    /// title; and the cross's name.
    pub(crate) fn rail_activity_words(&self) -> Option<(String, String, String)> {
        let s = self.own_activity()?;
        let title = super::access::public(&s.handle.title);
        let (place, windowed) = self.rail_activity_place(s);
        let action = if windowed {
            tr_fmt!("Zminimalizuj {}", "Minimise {}", "{} minimieren", title)
        } else {
            tr_fmt!("Wróć do {}", "Back to {}", "Zurück zu {}", title)
        };
        let close = tr_fmt!("Zamknij {}", "Close {}", "{} schließen", title);
        Some((format!("{title}, {place}"), action, close))
    }
    /// The row pressed: the window shows, or goes while it shows. Where the
    /// rail is a drawer the activity fills the room and the drawer gives
    /// way, as the web's `showActivityWindow` does. The keyboard stays on
    /// the row. On the messages side the row leads back to the server side,
    /// where the activity shows in its window or the room as it was, and
    /// from the background as the row would show it there.
    pub(crate) fn rail_activity_press(&mut self) {
        let Some(s) = self.own_activity() else {
            return;
        };
        if self.social.open {
            let hidden = s.mode == Mode::Hidden;
            // A draft in the open conversation keeps you there.
            if !self.dm_activity_press() {
                return;
            }
            self.shell.drawer = false;
            if hidden {
                self.session_fire(Target::Show, self.activity.clock);
            }
            if self.geometry.w >= 768 {
                self.focus.focused = Some(Control::RailActivity);
            }
            return;
        }
        let (_, windowed) = self.rail_activity_place(s);
        let now = self.activity.clock;
        self.session_fire(
            if windowed {
                Target::Minimize
            } else {
                Target::Show
            },
            now,
        );
        if !windowed {
            self.shell.drawer = false;
        }
    }
    /// The cross pressed: the activity closes.
    pub(crate) fn rail_activity_close(&mut self) {
        if self.own_activity().is_some() {
            self.session_fire(Target::Close, self.activity.clock);
        }
    }
    /// The rail keeps room for the row while your own activity runs, and
    /// gives it back when it ends, whatever ended it.
    pub(super) fn follow_rail_row(&mut self) {
        let row = self.own_activity().is_some();
        if row == self.activity.rail_row {
            return;
        }
        self.activity.rail_row = row;
        self.relayout();
        self.clamp_rail_scroll();
    }
    pub(crate) fn paint_rail_activity(&self, s: &mut Surface) {
        let (Some(session), Some((main, close))) =
            (self.own_activity(), self.rail_activity_parts())
        else {
            return;
        };
        let (x, span) = self.footer_span(self.social.open);
        s.fill(Rect::new(x, self.footer_top(), span, 1), LINE);
        let row = Control::RailActivity;
        self.rail_wash(s, main, 10, OVER, self.rail_hover(row));
        let mid = main.y + main.height as i32 / 2;
        let x = main.x + 6;
        self.activity_mark(
            s,
            &session.handle.install,
            &session.handle.title,
            x,
            mid - 11,
            22,
        );
        let end = main.x + main.width as i32 - 6;
        let (place, _) = self.rail_activity_place(session);
        let pw = width(place, 12) as i32;
        let y = main.y + centred(12, main.height);
        view::label(s, end - pw, y, end, place, 12, DIM);
        let from = x + 22 + 8;
        let name = ellipsize(
            &session.handle.title,
            13,
            (end - pw - 8 - from).max(0) as u32,
        );
        let y = main.y + centred(13, main.height);
        view::label(s, from, y, end - pw - 8, &name, 13, INK);
        // The cross shows with the pointer on the row or the keyboard in
        // it, and always on a touch screen, as the web's.
        let cross = Control::RailActivityClose;
        let focused = matches!(self.shell_focus(), Some(c) if c == row || c == cross);
        let shown = if self.shell.coarse || focused {
            255
        } else {
            self.rail_row(row)
        };
        if shown > 0 {
            let hot = self.rail_hover(cross);
            self.rail_wash(s, close, 6, OVER, hot.min(shown));
            let color = fade(self.rail_lit(DIM, INK, hot), shown);
            icon(s, "x", close.x + 7, close.y + 7, 14, color);
        }
        self.rail_focus(s, row, main);
        self.rail_focus(s, cross, close);
    }
}

#[cfg(test)]
impl ChatScene {
    /// Your own activity running, as after a launch from the picker, for
    /// tests on other sides of the app. Keep what it returns: the channel
    /// the activity hears on.
    pub(crate) fn run_own_activity(&mut self, title: &str) -> Box<dyn std::any::Any> {
        let (handle, rx) = Handle::fixture("room-1", "4f1b2a9e-3c8d-4b7a-9e2f-1a2b3c4d5e6f", title);
        let state = State {
            presence: Presence::default(),
            content: Content::Quiz(Default::default()),
            phase: Phase::Ready,
        };
        let view = View::Playing(PERSONAL.into(), handle, Box::new(state));
        self.chat_result(7, ResultView::Activity(Box::new(view)));
        Box::new(rx)
    }
}
