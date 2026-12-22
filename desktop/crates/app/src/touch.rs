//! A finger on the glass, told to the scene as what a pointer does, so that
//! every surface takes it without knowing of it. A tap is a press and a
//! release, and the pointer is gone after it: nothing stays lit. What goes
//! along with a held pointer goes along with a finger.
//!
//! The distances and times are the ones Chrome uses on the web client's
//! systems, ui/events/gesture_detection/gesture_configuration_aura.cc.
use stellarr_demo::{ChatScene, Event};
use winit::event::{Touch, TouchPhase};

/// `max_touch_move_in_pixels_for_click`: a finger that went further than
/// this is no tap.
const SLOP: f64 = 6.;

/// What a window shows, as a finger finds it.
pub trait Glass {
    fn send(&mut self, event: Event);
    /// Asks the scene on the glass, which the sign-in form is not.
    fn ask(&mut self, question: &dyn Fn(&ChatScene) -> bool) -> bool;
}

/// The one finger followed. Another that lands beside it only ends what
/// could have been a tap, as two fingers are none in Chrome.
#[derive(Default)]
pub struct Fingers {
    first: Option<Finger>,
    /// What the window told last was of a finger.
    told: bool,
}

struct Finger {
    id: u64,
    /// Where it landed.
    from: (f64, f64),
    does: Does,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Does {
    /// Nothing yet: it is where it landed.
    Rest,
    /// Holds what lies under it, which goes along.
    Hold,
    /// Nothing more until it lifts.
    Over,
}

fn whole((x, y): (f64, f64)) -> (i32, i32) {
    (x.floor() as i32, y.floor() as i32)
}
fn point(at: (f64, f64)) -> Event {
    let (x, y) = whole(at);
    Event::Move(x, y)
}

impl Fingers {
    pub fn down(&self) -> bool {
        self.first.is_some()
    }
    /// Whether a move of the pointer is a finger's own: X11 takes the pointer
    /// to a finger before it tells of the finger.
    pub fn echo(&mut self) -> bool {
        std::mem::take(&mut self.told) || self.down()
    }

    /// Follows what the window tells of a finger.
    pub fn touch(&mut self, t: &Touch, scale: f64, glass: &mut dyn Glass) {
        self.told = true;
        let at = t.location.to_logical::<f64>(scale).into();
        match t.phase {
            TouchPhase::Started => self.land(t.id, at, glass),
            TouchPhase::Moved => self.slide(t.id, at, glass),
            TouchPhase::Ended => self.lift(t.id, glass),
            TouchPhase::Cancelled => self.cancel(t.id, glass),
        }
    }

    fn land(&mut self, id: u64, at: (f64, f64), glass: &mut dyn Glass) {
        if let Some(first) = &mut self.first {
            if first.does == Does::Rest {
                first.does = Does::Over;
            }
            return;
        }
        let (x, y) = whole(at);
        // The page of an activity has gestures of its own, so it gets the
        // finger as it lands.
        let page = glass.ask(&|chat| chat.page_under(x, y));
        if page {
            glass.send(point(at));
            glass.send(Event::Down);
        }
        let does = if page { Does::Hold } else { Does::Rest };
        self.first = Some(Finger { id, from: at, does });
    }

    fn slide(&mut self, id: u64, at: (f64, f64), glass: &mut dyn Glass) {
        let Some(finger) = self.first.as_mut().filter(|f| f.id == id) else {
            return;
        };
        if finger.does == Does::Rest {
            let (dx, dy) = (at.0 - finger.from.0, at.1 - finger.from.1);
            if dx.hypot(dy) <= SLOP {
                return;
            }
            finger.does = take(finger.from, dx.abs() > dy.abs(), glass);
        }
        if finger.does == Does::Hold {
            glass.send(point(at));
        }
    }

    fn lift(&mut self, id: u64, glass: &mut dyn Glass) {
        let Some(finger) = self.first.take_if(|f| f.id == id) else {
            return;
        };
        match finger.does {
            Does::Rest => {
                glass.send(point(finger.from));
                glass.send(Event::Down);
            }
            Does::Hold => {}
            Does::Over => return,
        }
        glass.send(Event::Up);
        glass.send(Event::Leave);
    }

    /// The system took the finger away: what it held is let go of where it
    /// is, and nothing is pressed.
    fn cancel(&mut self, id: u64, glass: &mut dyn Glass) {
        if let Some(finger) = self.first.take_if(|f| f.id == id)
            && finger.does == Does::Hold
        {
            glass.send(Event::Leave);
            glass.send(Event::Up);
        }
    }
}

/// A finger set out from `from`. A handle goes along with it whichever way
/// it went, and a slider sideways only, as `touch-action` has them on the
/// web: `none` and `pan-y`.
fn take(from: (f64, f64), sideways: bool, glass: &mut dyn Glass) -> Does {
    let (x, y) = whole(from);
    let grip = glass.ask(&|chat| chat.grip_under(x, y));
    if !grip && !sideways {
        return Does::Over;
    }
    glass.send(point(from));
    // A press in a field would open it and move its caret.
    if grip || !glass.ask(&ChatScene::field_under) {
        glass.send(Event::Down);
        if grip || glass.ask(&ChatScene::holds_pointer) {
            return Does::Hold;
        }
    }
    glass.send(Event::Leave);
    Does::Over
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_demo::accessibility::Snapshot;
    use winit::{dpi::PhysicalPosition, event::DeviceId};

    /// A scene, and what a finger sent it.
    struct Screen(ChatScene, Vec<String>);
    impl Glass for Screen {
        fn send(&mut self, event: Event) {
            self.1.push(format!("{event:?}"));
            self.0.event(event, 0);
        }
        fn ask(&mut self, question: &dyn Fn(&ChatScene) -> bool) -> bool {
            question(&self.0)
        }
    }
    impl Screen {
        fn told(&mut self) -> Vec<String> {
            std::mem::take(&mut self.1)
        }
        /// The middle of the message field.
        fn field(&self) -> (f64, f64) {
            let tree = Snapshot::new(1., None, Some(&self.0));
            let field = tree
                .items
                .iter()
                .find(|item| item.node.role() == accesskit::Role::MultilineTextInput);
            let r = field.unwrap().node.bounds().unwrap();
            ((r.x0 + r.x1) / 2., (r.y0 + r.y1) / 2.)
        }
    }
    fn screen() -> Screen {
        Screen(ChatScene::new(1280, 800, 100), Vec::new())
    }
    fn touch(id: u64, phase: TouchPhase, (x, y): (f64, f64)) -> Touch {
        Touch {
            device_id: DeviceId::dummy(),
            phase,
            location: PhysicalPosition::new(x * 2., y * 2.),
            force: None,
            id,
        }
    }
    use TouchPhase::{Cancelled, Ended, Moved, Started};

    #[test]
    fn a_tap_presses_what_lies_there_and_leaves_nothing_lit() {
        let (mut fingers, mut s) = (Fingers::default(), screen());
        let at = s.field();
        fingers.touch(&touch(7, Started, at), 2., &mut s);
        assert!(fingers.down() && s.told().is_empty());
        // A finger is never quite still.
        fingers.touch(&touch(7, Moved, (at.0 + 3., at.1 - 4.)), 2., &mut s);
        assert!(s.told().is_empty() && !s.0.typing());
        fingers.touch(&touch(7, Ended, (at.0 + 3., at.1 - 4.)), 2., &mut s);
        let (x, y) = whole(at);
        let there = format!("Move({x}, {y})");
        assert_eq!(s.told(), [there.as_str(), "Down", "Up", "Leave"]);
        assert!(!fingers.down() && s.0.typing());
        assert_eq!(s.0.cursor(), stellarr_demo::Cursor::Default);
    }

    #[test]
    fn a_finger_that_goes_on_or_is_joined_by_another_does_not_tap() {
        let (mut fingers, mut s) = (Fingers::default(), screen());
        let at = s.field();
        for aside in [(0., 40.), (40., 0.)] {
            fingers.touch(&touch(1, Started, at), 2., &mut s);
            let to = (at.0 + aside.0, at.1 + aside.1);
            fingers.touch(&touch(1, Moved, to), 2., &mut s);
            fingers.touch(&touch(1, Ended, to), 2., &mut s);
            assert!(!s.told().iter().any(|event| event == "Down"));
        }
        fingers.touch(&touch(1, Started, at), 2., &mut s);
        fingers.touch(&touch(2, Started, at), 2., &mut s);
        fingers.touch(&touch(2, Ended, at), 2., &mut s);
        fingers.touch(&touch(1, Ended, at), 2., &mut s);
        fingers.touch(&touch(1, Started, at), 2., &mut s);
        fingers.touch(&touch(1, Cancelled, at), 2., &mut s);
        assert!(s.told().is_empty() && !fingers.down() && !s.0.typing());
    }

    #[test]
    fn a_pointer_moved_by_a_finger_is_no_mouse() {
        let (mut fingers, mut s) = (Fingers::default(), screen());
        assert!(!fingers.echo());
        fingers.touch(&touch(1, Started, (5., 5.)), 1., &mut s);
        assert!(fingers.echo() && fingers.echo());
        fingers.touch(&touch(1, Ended, (5., 5.)), 1., &mut s);
        assert!(fingers.echo() && !fingers.echo());
    }
}
