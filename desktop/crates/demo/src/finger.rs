//! What a finger finds at a place, for a window that tells of it as of a
//! pointer and has to know first whether it scrolls there or takes hold.
use super::*;

/// What a window tells of a finger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contact {
    Lands,
    Moves,
    Lifts,
    /// The system took it away.
    Goes,
}

impl ChatScene {
    /// The page of an activity, which takes a finger from its landing on and
    /// has gestures of its own.
    pub fn page_under(&self, x: i32, y: i32) -> bool {
        self.shell.menu.is_none()
            && !self.consent_open()
            && !self.restart_asked()
            && !self.under_banner(Some((x, y)))
            && (self.window_page_at(x, y) || self.stage_page_at(x, y))
    }
    /// Gives a finger to an activity's page it lands on, which has it from
    /// then on wherever it goes. False for one that no page has.
    pub fn page_finger(&mut self, id: u64, contact: Contact, at: (f64, f64)) -> bool {
        let (x, y) = (at.0.floor() as i32, at.1.floor() as i32);
        (contact != Contact::Lands || self.page_under(x, y)) && self.tell_pages(id, contact, at)
    }
    /// A handle goes along with a finger whichever way it moves, the web's
    /// `touch-action: none`: an activity window's bar and corner, the edges
    /// of a sound, a picture made larger.
    pub fn grip_under(&self, x: i32, y: i32) -> bool {
        if self.gallery_open() {
            return self.gallery_grip(x, y);
        }
        self.window_grip_at(x, y) || self.trim_at(x, y)
    }
    /// The press under way took hold of a slider or a handle, which follows
    /// the pointer until it lets go.
    pub fn holds_pointer(&self) -> bool {
        self.shell.menu.as_ref().is_some_and(|m| m.slides())
            || self.share_volume_held()
            || self.dial_held()
            || self.clips.held()
            || self.board_volume_held()
            || self.window_held()
            || self.code_bar_held()
            || self.trim_held()
            || self.gallery_held()
    }
    /// A row is being dragged, in the rail or in the settings.
    pub fn carries(&self) -> bool {
        self.dragging_rail() || self.sheet_carries()
    }
    /// Says which pointer is used now, before what it does.
    pub fn pointed_by_finger(&mut self, finger: bool) {
        self.shell.finger = finger;
        self.pages_by_finger(finger);
    }
    /// Words are typed or selected where the pointer is.
    pub fn field_under(&self) -> bool {
        self.cursor() == Cursor::Text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_persons_volume_holds_what_presses_it_and_their_actions_do_not() {
        let mut scene = crate::roster::tests::people(1440, 900);
        scene.voice.as_mut().unwrap().current = Some(0);
        scene.activate(Control::PersonMore(2));
        let l = scene
            .menu_layout(scene.shell.menu.as_ref().unwrap())
            .unwrap();
        let track = l.track.unwrap();
        let action = l
            .rows
            .iter()
            .find(|(_, slot)| matches!(slot, Some(roster::Slot::Item(_))))
            .unwrap()
            .0;
        for (r, held) in [(track, true), (action, false)] {
            let (x, y) = (r.x + 10, r.y + r.height as i32 / 2);
            scene.event(Event::Move(x, y), 0);
            scene.event(Event::Down, 0);
            assert_eq!(scene.holds_pointer(), held);
            // Taken away, a finger holds nothing and presses nothing.
            scene.event(Event::Leave, 0);
            scene.event(Event::Up, 0);
            assert!(!scene.holds_pointer() && scene.shell.menu.is_some());
        }
    }
}
