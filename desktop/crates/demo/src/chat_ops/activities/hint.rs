//! What a control of an activity says under a pointer at rest: the web's
//! `title` on the picker, the window, the room's bar, the full-screen dock
//! and the rail's row. The call's stage has a hint line of its own.
use super::window::Target as Bar;
use super::*;

impl ChatScene {
    /// The web's `title` under the pointer and what it belongs to.
    pub(crate) fn activity_hint(&self) -> Option<(Rect, String)> {
        let (x, y) = self.pointer?;
        if self.picker_shown() {
            return self.picker_hint((x, y));
        }
        if let Some(row) = self.rail_hint() {
            return Some(row);
        }
        if self.consent_open() || self.end_asked().is_some() || self.under_banner(self.pointer) {
            return None;
        }
        let side = self.front_side()?;
        let s = self.activity.sessions.on(side)?;
        if s.drag.is_some() {
            return None;
        }
        let parts = self.parts_on(side)?;
        if let Some(t) = self.session_hit(&parts, (x, y)) {
            let (_, r) = parts.targets.iter().find(|(k, _)| *k == t)?;
            return Some((*r, self.bar_hint(s, t)?));
        }
        let pill = parts.identity.filter(|r| r.contains(x, y))?;
        if Self::activity_popup(&parts, (x, y)) {
            return None;
        }
        let line = Self::identity_line(s);
        let title = &s.handle.title;
        let words = if line.is_empty() {
            title.clone()
        } else {
            format!("{title} · {line}")
        };
        Some((pill, words))
    }
    fn bar_hint(&self, s: &Session, t: Bar) -> Option<String> {
        let call = self.voice.as_ref();
        let words = match t {
            Bar::Sound if s.muted => web!("activities.gameUnmute"),
            Bar::Sound => web!("activities.gameMute"),
            Bar::Mic if call.is_some_and(|v| v.muted) => web!("voiceBar.unmute"),
            Bar::Mic => web!("voiceBar.mute"),
            Bar::Headphones if call.is_some_and(|v| v.deaf) => web!("shell.unmuteSound"),
            Bar::Headphones => web!("shell.muteSound"),
            Bar::Close => web!("activities.close"),
            Bar::Grab
            | Bar::Minimize
            | Bar::Maximize
            | Bar::Restore
            | Bar::Full
            | Bar::Exit
            | Bar::Leave
            | Bar::More
            | Bar::Raise
            | Bar::Settings
            | Bar::Stop(_) => {
                let title = &s.handle.title;
                return access::bar_label(s, t, title, self.social.open).map(|(_, words)| words);
            }
            _ => return None,
        };
        Some(words.into())
    }
    fn rail_hint(&self) -> Option<(Rect, String)> {
        let over = self.shell_hover()?;
        let (_, action, close) = self.rail_activity_words()?;
        let (row, cross) = self.rail_activity_parts()?;
        match over {
            Control::RailActivity => Some((row, action)),
            Control::RailActivityClose => Some((cross, close)),
            _ => None,
        }
    }
    /// Follows the pointer. True when it came onto one of these controls or
    /// left one.
    pub(crate) fn activity_pointed(&mut self) -> bool {
        let at = self.activity_hint().map(|(r, _)| r);
        std::mem::replace(&mut self.activity.hinted, at) != at
    }
    pub(super) fn paint_activity_hint(&self, s: &mut Surface) {
        if self.focus.pressed.is_some() {
            return;
        }
        let hint = self.activity_hint();
        if let Some((r, words)) = hint.filter(|(r, _)| Some(*r) == self.activity.hinted) {
            self.title_note(s, ("activity", r.x, r.y), r, &words)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{deliver, library, picker_target, scene, session_target, shot};
    use super::*;

    /// The pointer comes to rest in the middle of `r`; what it is told.
    fn rest(c: &mut ChatScene, r: Rect) -> String {
        let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
        assert!(c.event(Event::Move(x, y), 0));
        c.activity_hint()
            .map(|(_, words)| words)
            .unwrap_or_default()
    }

    #[test]
    fn the_windows_controls_say_what_they_do_until_they_are_pressed() {
        let mut c = scene(1280);
        let _on = c.run_own_activity("Orbita");
        let at = |c: &ChatScene, t: Bar| session_target(c, t).unwrap();
        let grab = at(&c, Bar::Grab);
        assert!(rest(&mut c, grab).starts_with("Przesuń Orbita:"));
        let close = at(&c, Bar::Close);
        assert_eq!(rest(&mut c, close), web!("activities.close"));
        let sound = at(&c, Bar::Sound);
        assert_eq!(rest(&mut c, sound), web!("activities.gameMute"));
        // Pressed it is quiet, until it does the other thing and says so.
        c.event(Event::Down, 0);
        assert!(c.title_hushed(web!("activities.gameMute")));
        c.event(Event::Up, 0);
        let (_, words) = c.activity_hint().unwrap();
        assert_eq!(words, web!("activities.gameUnmute"));
        assert!(!c.title_hushed(&words));
        // Carried by its bar, the window is quiet though the bar moves.
        let words = rest(&mut c, grab);
        let (x, y) = (
            grab.x + grab.width as i32 / 2,
            grab.y + grab.height as i32 / 2,
        );
        for event in [Event::Down, Event::Move(x - 20, y - 20), Event::Up] {
            c.event(event, 0);
            assert!(c.title_hushed(&words), "{words}");
        }
        assert_ne!(at(&c, Bar::Grab), grab);
        let close = at(&c, Bar::Close);
        rest(&mut c, close);
        assert!(!c.title_hushed(&words));
        // The window is drawn anew as the pointer leaves it.
        let frame = c.session_parts().unwrap().frame;
        assert!(c.event(Event::Move(frame.x - 4, frame.y + 90), 0));
        assert!(c.activity_hint().is_none());
    }

    #[test]
    fn a_card_says_what_a_press_does_or_why_it_cannot() {
        let mut c = scene(1280);
        c.open_activities(PERSONAL.into(), String::new());
        c.take_action();
        deliver(&mut c, View::Catalogue(PERSONAL.into(), library(None)));
        let card = |c: &ChatScene, i| picker_target(c, picker::Target::Card(i)).unwrap();
        let first = card(&c, 0);
        assert_eq!(rest(&mut c, first), web!("activities.launchSolo"));
        shot(&c, "picker-hint");
        let farm = c.unsupported(&library(None).activities[2]).unwrap();
        let last = card(&c, 2);
        assert_eq!(rest(&mut c, last), farm);
        // Beside the cards nothing is said.
        let sheet = c.picker_layout().sheet;
        c.event(
            Event::Move(sheet.x + sheet.width as i32 / 2, sheet.y + 3),
            0,
        );
        assert!(c.activity_hint().is_none());
    }
}
