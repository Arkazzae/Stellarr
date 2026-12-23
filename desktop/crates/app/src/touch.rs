//! A finger on the glass, told to the scene as what a pointer does, so that
//! every surface takes it without knowing of it. A tap is a press and a
//! release, and the pointer is gone after it: nothing stays lit. What goes
//! along with a held pointer goes along with a finger, and anything else
//! scrolls with it, and on once it lets go. One that holds still opens the
//! menu a right click does, and lifts what can be dragged on the way there.
//! In a field it takes the word it is on, goes on by words, and has the
//! field's menu once it lets go.
//! The page of an activity gets every finger that lands on it as it is, for
//! gestures of its own; the app only sees the taps, which bring the keyboard.
//!
//! The distances and times are the ones Chrome uses on the web client's
//! systems, ui/events/gesture_detection/gesture_configuration_aura.cc.
use stellarr_demo::{ChatScene, Contact, Event};
use winit::event::{Touch, TouchPhase};

/// `max_touch_move_in_pixels_for_click`: a finger that went further than
/// this is no tap.
const SLOP: f64 = 6.;
/// `LONG_PRESS` of the web client: how long a finger holds still on a row
/// before it lifts; and Chrome's own long press, which opens a menu. Both in
/// milliseconds from its landing.
const LIFT: u64 = 300;
const MENU: u64 = 500;
/// `min_fling_velocity` and `max_fling_velocity`, pixels a second: slower it
/// stops where the finger leaves it.
const FLING: (f64, f64) = (30., 17000.);
/// `VelocityTracker`: how far back the speed is taken from, and after how
/// long without a move the finger has stopped, in milliseconds.
const TRAIL: u64 = 100;
const STOPPED: u64 = 40;

/// What a window shows, as a finger finds it.
pub trait Glass {
    fn send(&mut self, event: Event);
    /// Asks the scene on the glass, which the sign-in form is not.
    fn ask(&mut self, question: &dyn Fn(&ChatScene) -> bool) -> bool;
    /// Whether what lies at a place goes along with a finger whichever way it
    /// moves.
    fn grip(&mut self, x: i32, y: i32) -> bool {
        self.ask(&|chat| chat.grip_under(x, y))
    }
    /// Whether the pointer is over a field with words that two presses in a
    /// row take, on the sign-in form too.
    fn word(&mut self) -> bool;
    /// Opens the menu for the words a finger took.
    fn offer(&mut self);
    /// Gives a finger to the page it lands on, or that has it. False for one
    /// that no page has.
    fn page(&mut self, id: u64, contact: Contact, at: (f64, f64)) -> bool;
}

/// The one finger followed. Another that lands beside it only ends what
/// could have been a tap, as two fingers are none in Chrome.
#[derive(Default)]
pub struct Fingers {
    first: Option<Finger>,
    /// The fingers that pages have: where each landed, and whether it can
    /// still be a tap.
    pages: Vec<(u64, (f64, f64), bool)>,
    /// What the window told last was of a finger.
    told: bool,
}

struct Finger {
    id: u64,
    /// Where it landed, and when.
    from: (f64, f64),
    landed: u64,
    does: Does,
    /// It landed on what still ran on, which stopped: nothing comes of it
    /// but another swipe.
    caught: bool,
    /// When something comes of holding still.
    due: Option<u64>,
    /// Its last heights, and when it was there.
    trail: Vec<(u64, f64)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Does {
    /// Nothing yet: it is where it landed.
    Rest,
    /// Holds what lies under it, which goes along.
    Hold,
    /// Selects in the field it held still in, by words.
    Pick,
    /// Scrolls what it landed on: from this height, this far by now.
    Scroll(f64, i64),
    /// The same to the side, in code whose lines go on there.
    Slide(f64, i64),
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
/// A tap: nothing stays lit after it.
fn press(at: (f64, f64), glass: &mut dyn Glass) {
    for event in [point(at), Event::Down, Event::Up, Event::Leave] {
        glass.send(event)
    }
}

impl Fingers {
    fn down(&self) -> bool {
        self.first.is_some() || !self.pages.is_empty()
    }
    /// Whether what it came down on has to stay under it.
    pub fn busy(&self) -> bool {
        !self.pages.is_empty() || self.first.as_ref().is_some_and(|f| f.does != Does::Over)
    }
    /// Whether it is the finger with this id that is followed.
    pub fn follows(&self, id: u64) -> bool {
        self.first.as_ref().is_some_and(|f| f.id == id)
    }
    /// Where the finger that is followed landed.
    pub fn landed(&self) -> Option<(f64, f64)> {
        self.first.as_ref().map(|f| f.from)
    }
    /// When a finger will have held still for long enough.
    pub fn due(&self) -> Option<u64> {
        self.first.as_ref()?.due
    }
    /// Whether a move of the pointer is a finger's own: X11 takes the pointer
    /// to a finger before it tells of the finger.
    pub fn echo(&mut self) -> bool {
        std::mem::take(&mut self.told) || self.down()
    }

    /// Follows what the window tells of a finger.
    pub fn touch(&mut self, t: &Touch, scale: f64, now: u64, glass: &mut dyn Glass) {
        self.told = true;
        let at = t.location.to_logical::<f64>(scale).into();
        if self.paged(t, at, glass) {
            return;
        }
        match t.phase {
            TouchPhase::Started => self.land(t.id, at, now, glass),
            TouchPhase::Moved => self.slide(t.id, at, now, glass),
            TouchPhase::Ended => self.lift(t.id, now, glass),
            TouchPhase::Cancelled => self.cancel(t.id, glass),
        }
    }

    /// Another finger landed: none that is down is a tap any more.
    fn join(&mut self) {
        if let Some(first) = &mut self.first {
            if first.does == Does::Rest {
                first.does = Does::Over;
            }
            first.due = None;
        }
        for (_, _, tap) in &mut self.pages {
            *tap = false;
        }
    }

    /// A finger on the page of an activity, which has it from its landing on.
    fn paged(&mut self, t: &Touch, at: (f64, f64), glass: &mut dyn Glass) -> bool {
        if t.phase == TouchPhase::Started {
            if !glass.page(t.id, Contact::Lands, at) {
                return false;
            }
            let alone = !self.down();
            self.join();
            self.pages.push((t.id, at, alone));
            return true;
        }
        let Some(index) = self.pages.iter().position(|(id, ..)| *id == t.id) else {
            return false;
        };
        let (_, from, tap) = &mut self.pages[index];
        *tap &= (at.0 - from.0).hypot(at.1 - from.1) <= SLOP;
        let contact = match t.phase {
            TouchPhase::Started | TouchPhase::Moved => Contact::Moves,
            TouchPhase::Ended => Contact::Lifts,
            TouchPhase::Cancelled => Contact::Goes,
        };
        if contact != Contact::Moves {
            let (_, from, tap) = self.pages.remove(index);
            // The page has the keyboard before it hears of the tap.
            if tap && contact == Contact::Lifts {
                press(from, glass)
            }
        }
        glass.page(t.id, contact, at);
        true
    }

    fn land(&mut self, id: u64, at: (f64, f64), now: u64, glass: &mut dyn Glass) {
        if self.down() {
            self.join();
            return;
        }
        let caught = glass.ask(&ChatScene::flung);
        if caught {
            glass.send(Event::Fling {
                at: whole(at),
                velocity: 0.,
            });
        }
        self.first = Some(Finger {
            id,
            from: at,
            landed: now,
            does: Does::Rest,
            caught,
            due: (!caught).then_some(now + LIFT),
            trail: vec![(now, at.1)],
        });
    }

    fn slide(&mut self, id: u64, at: (f64, f64), now: u64, glass: &mut dyn Glass) {
        let Some(finger) = self.first.as_mut().filter(|f| f.id == id) else {
            return;
        };
        if finger.stopped(now) {
            finger.trail.clear();
        }
        finger.trail.retain(|&(then, _)| then + TRAIL >= now);
        finger.trail.push((now, at.1));
        let (dx, dy) = (at.0 - finger.from.0, at.1 - finger.from.1);
        let far = dx.hypot(dy);
        if far > SLOP {
            finger.due = None;
        }
        if finger.does == Does::Rest {
            if far <= SLOP {
                return;
            }
            let sideways = dx.abs() > dy.abs();
            // It scrolls by what it goes past the slop, without a jump.
            finger.does = if take(finger.from, sideways, glass) {
                Does::Hold
            } else if glass.ask(&ChatScene::gallery_open) {
                // Around the picture a wheel makes it larger, a finger nothing.
                Does::Over
            } else if sideways && slides(finger.from, glass) {
                Does::Slide(finger.from.0 + dx * SLOP / far, 0)
            } else {
                Does::Scroll(finger.from.1 + dy * SLOP / far, 0)
            };
        }
        match &mut finger.does {
            Does::Hold | Does::Pick => glass.send(point(at)),
            Does::Scroll(start, gone) => {
                scroll(finger.from, *start - at.1, gone, Event::Scroll, glass)
            }
            Does::Slide(start, gone) => {
                scroll(finger.from, *start - at.0, gone, Event::Aside, glass)
            }
            Does::Rest | Does::Over => {}
        }
    }

    /// What comes of a finger that has held still until `now`.
    pub fn hold(&mut self, now: u64, glass: &mut dyn Glass) {
        let Some(finger) = self.first.as_mut() else {
            return;
        };
        if finger.due.is_none_or(|due| now < due) {
            return;
        }
        if now < finger.landed + MENU {
            finger.due = Some(finger.landed + MENU);
            glass.send(point(finger.from));
            glass.send(Event::Lift);
            if glass.ask(&ChatScene::carries) {
                finger.does = Does::Hold;
            } else {
                glass.send(Event::Leave);
            }
            return;
        }
        // Still there: it wants the menu rather than to carry the row.
        finger.due = None;
        if std::mem::replace(&mut finger.does, Does::Over) == Does::Hold {
            glass.send(Event::Leave);
            glass.send(Event::Up);
        }
        glass.send(point(finger.from));
        if glass.word() {
            finger.does = Does::Pick;
            for press in [Event::Down, Event::Up, Event::Down] {
                glass.send(press);
            }
            return;
        }
        glass.send(Event::Secondary);
        glass.send(Event::Leave);
    }

    fn lift(&mut self, id: u64, now: u64, glass: &mut dyn Glass) {
        let Some(finger) = self.first.take_if(|f| f.id == id) else {
            return;
        };
        match finger.does {
            Does::Rest if !finger.caught => return press(finger.from, glass),
            Does::Hold => {}
            Does::Pick => {
                glass.send(Event::Up);
                glass.offer();
                glass.send(Event::Leave);
                return;
            }
            Does::Scroll(..) => {
                let velocity = if finger.stopped(now) {
                    0.
                } else {
                    -speed(&finger.trail)
                };
                if velocity.abs() >= FLING.0 {
                    glass.send(Event::Fling {
                        at: whole(finger.from),
                        velocity: velocity.clamp(-FLING.1, FLING.1),
                    });
                }
                return;
            }
            Does::Rest | Does::Slide(..) | Does::Over => return,
        }
        glass.send(Event::Up);
        glass.send(Event::Leave);
    }

    /// The system took the finger away: what it held is let go of where it
    /// is, and nothing is pressed.
    fn cancel(&mut self, id: u64, glass: &mut dyn Glass) {
        if let Some(finger) = self.first.take_if(|f| f.id == id)
            && matches!(finger.does, Does::Hold | Does::Pick)
        {
            glass.send(Event::Leave);
            glass.send(Event::Up);
        }
    }
}

impl Finger {
    /// Whether it has been still for so long that it no longer moves.
    fn stopped(&self, now: u64) -> bool {
        let last = self.trail.last();
        last.is_none_or(|&(then, _)| now.saturating_sub(then) >= STOPPED)
    }
}

/// How fast a finger goes at the end of its trail, in pixels a second: the
/// slope there of the parabola that fits it best, as Chrome's
/// `VelocityTracker::LSQ2` has it, or of the line, where that one would turn
/// it back.
fn speed(trail: &[(u64, f64)]) -> f64 {
    let Some(&(end, last)) = trail.last() else {
        return 0.;
    };
    let n = trail.len() as f64;
    // Sums over the trail, its last place being the origin.
    let [mut t1, mut t2, mut t3, mut t4, mut y1, mut ty, mut tty] = [0.; 7];
    for &(then, y) in trail {
        let (t, y) = (then as f64 - end as f64, y - last);
        t1 += t;
        t2 += t * t;
        t3 += t * t * t;
        t4 += t * t * t * t;
        y1 += y;
        ty += t * y;
        tty += t * t * y;
    }
    let (tt, ty) = (t2 - t1 * t1 / n, ty - t1 * y1 / n);
    if tt <= 0. {
        return 0.;
    }
    let line = ty / tt;
    let (ttt, tty, tttt) = (t3 - t1 * t2 / n, tty - t2 * y1 / n, t4 - t2 * t2 / n);
    let spread = tt * tttt - ttt * ttt;
    let curve = (ty * tttt - tty * ttt) / spread;
    let bent = trail.len() > 2 && spread > 1e-6 && curve * line > 0.;
    if bent { curve * 1000. } else { line * 1000. }
}

/// Scrolls what lies at `from`, wherever the finger is by now, `far` from
/// where it was, of which it has `gone` a part. Nothing is lit for it.
fn scroll(
    from: (f64, f64),
    far: f64,
    gone: &mut i64,
    event: fn(i64) -> Event,
    glass: &mut dyn Glass,
) {
    let far = far.round() as i64;
    let by = far - std::mem::replace(gone, far);
    if by != 0 {
        glass.send(point(from));
        glass.send(event(by));
        glass.send(Event::Leave);
    }
}

/// Whether what lies at `from` scrolls to the side.
fn slides(from: (f64, f64), glass: &mut dyn Glass) -> bool {
    glass.send(point(from));
    let slides = glass.ask(&ChatScene::code_slides);
    glass.send(Event::Leave);
    slides
}

/// A finger set out from `from`: true once it holds what lies there. A handle
/// goes along with it whichever way it went, and a slider sideways only, as
/// `touch-action` has them on the web: `none` and `pan-y`.
fn take(from: (f64, f64), sideways: bool, glass: &mut dyn Glass) -> bool {
    let (x, y) = whole(from);
    let grip = glass.grip(x, y);
    if !grip && !sideways {
        return false;
    }
    glass.send(point(from));
    // A press in a field would open it and move its caret.
    if grip || !glass.ask(&ChatScene::field_under) {
        glass.send(Event::Down);
        if grip || glass.ask(&ChatScene::holds_pointer) {
            return true;
        }
    }
    // Away from where it pressed it lets go of nothing.
    glass.send(Event::Leave);
    glass.send(Event::Up);
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_demo::accessibility::Snapshot;
    use winit::{dpi::PhysicalPosition, event::DeviceId};

    /// A scene, what a finger sent it, and from which height on a page is.
    struct Screen(ChatScene, Vec<String>, Option<f64>);
    impl Glass for Screen {
        fn send(&mut self, event: Event) {
            self.1.push(format!("{event:?}"));
            self.0.event(event, 0);
        }
        fn ask(&mut self, question: &dyn Fn(&ChatScene) -> bool) -> bool {
            question(&self.0)
        }
        fn word(&mut self) -> bool {
            self.0.word_under(0)
        }
        fn offer(&mut self) {
            self.1.push("offer".into());
            self.0.offer_picked()
        }
        fn page(&mut self, id: u64, contact: Contact, at: (f64, f64)) -> bool {
            let has = if contact == Contact::Lands {
                self.2.is_some_and(|below| at.1 >= below)
            } else {
                true
            };
            if has {
                self.1.push(format!("{id} {contact:?}"))
            }
            has
        }
    }
    impl Screen {
        fn told(&mut self) -> Vec<String> {
            std::mem::take(&mut self.1)
        }
        /// Follows a finger on a screen of two pixels a point.
        fn follow(&mut self, fingers: &mut Fingers, t: Touch, now: u64) {
            fingers.touch(&t, 2., now, self);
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
        Screen(ChatScene::new(1280, 800, 100), Vec::new(), None)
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
        s.follow(&mut fingers, touch(7, Started, at), 0);
        assert!(fingers.down() && s.told().is_empty());
        // A finger is never quite still.
        s.follow(&mut fingers, touch(7, Moved, (at.0 + 3., at.1 - 4.)), 0);
        assert!(s.told().is_empty() && !s.0.typing());
        s.follow(&mut fingers, touch(7, Ended, (at.0 + 3., at.1 - 4.)), 0);
        let (x, y) = whole(at);
        let there = format!("Move({x}, {y})");
        assert_eq!(s.told(), [there.as_str(), "Down", "Up", "Leave"]);
        assert!(!fingers.down() && s.0.typing());
        assert_eq!(s.0.cursor(), stellarr_demo::Cursor::Default);
    }

    #[test]
    fn a_page_has_the_fingers_that_land_on_it_and_a_tap_brings_the_keyboard() {
        let (mut fingers, mut s) = (Fingers::default(), screen());
        s.2 = Some(400.);
        let there = |x: i32, y: i32| format!("Move({x}, {y})");
        // Held for however long, it opens nothing of the app's.
        s.follow(&mut fingers, touch(1, Started, (600., 500.)), 0);
        assert!(fingers.busy() && fingers.due().is_none());
        s.follow(&mut fingers, touch(1, Moved, (603., 502.)), 900);
        s.follow(&mut fingers, touch(1, Ended, (603., 502.)), 910);
        let tapped = there(600, 500);
        let tap = [
            "1 Lands",
            "1 Moves",
            tapped.as_str(),
            "Down",
            "Up",
            "Leave",
            "1 Lifts",
        ];
        assert_eq!(s.told(), tap);
        assert!(!fingers.busy() && !fingers.down());
        // Off the page it is still the page's, and no tap.
        s.follow(&mut fingers, touch(2, Started, (600., 500.)), 1000);
        s.follow(&mut fingers, touch(2, Moved, (600., 100.)), 1010);
        s.follow(&mut fingers, touch(2, Moved, (600., 500.)), 1020);
        s.follow(&mut fingers, touch(2, Ended, (600., 500.)), 1030);
        assert_eq!(s.told(), ["2 Lands", "2 Moves", "2 Moves", "2 Lifts"]);
        // Two together tap nothing, whichever lifts first.
        s.follow(&mut fingers, touch(3, Started, (600., 500.)), 2000);
        s.follow(&mut fingers, touch(4, Started, (700., 500.)), 2010);
        s.follow(&mut fingers, touch(3, Ended, (600., 500.)), 2020);
        assert!(fingers.busy());
        s.follow(&mut fingers, touch(4, Cancelled, (700., 500.)), 2030);
        assert_eq!(s.told(), ["3 Lands", "4 Lands", "3 Lifts", "4 Goes"]);
        // One beside it on the app's own surface does nothing there, and one
        // that lands on the page ends what the other could have been.
        s.follow(&mut fingers, touch(5, Started, (600., 500.)), 3000);
        s.follow(&mut fingers, touch(6, Started, (600., 100.)), 3010);
        s.follow(&mut fingers, touch(6, Ended, (600., 100.)), 3020);
        s.follow(&mut fingers, touch(5, Ended, (600., 500.)), 3030);
        assert_eq!(s.told(), ["5 Lands", "5 Lifts"]);
        s.follow(&mut fingers, touch(7, Started, (600., 100.)), 4000);
        s.follow(&mut fingers, touch(8, Started, (600., 500.)), 4010);
        s.follow(&mut fingers, touch(7, Ended, (600., 100.)), 4020);
        s.follow(&mut fingers, touch(8, Ended, (600., 500.)), 4030);
        assert_eq!(s.told(), ["8 Lands", "8 Lifts"]);
        assert!(!fingers.down());
    }

    #[test]
    fn a_finger_that_goes_on_or_is_joined_by_another_does_not_tap() {
        let (mut fingers, mut s) = (Fingers::default(), screen());
        let at = s.field();
        for aside in [(0., 40.), (40., 0.)] {
            s.follow(&mut fingers, touch(1, Started, at), 0);
            let to = (at.0 + aside.0, at.1 + aside.1);
            s.follow(&mut fingers, touch(1, Moved, to), 0);
            s.follow(&mut fingers, touch(1, Ended, to), 0);
            assert!(!s.told().iter().any(|event| event == "Down"));
        }
        s.follow(&mut fingers, touch(1, Started, at), 0);
        s.follow(&mut fingers, touch(2, Started, at), 0);
        s.follow(&mut fingers, touch(2, Ended, at), 0);
        s.follow(&mut fingers, touch(1, Ended, at), 0);
        s.follow(&mut fingers, touch(1, Started, at), 0);
        s.follow(&mut fingers, touch(1, Cancelled, at), 0);
        assert!(s.told().is_empty() && !fingers.down() && !s.0.typing());
    }

    #[test]
    fn a_swipe_scrolls_what_it_landed_on_and_runs_on() {
        stellarr_demo::smooth_scrolling(true);
        let (mut fingers, mut s) = (Fingers::default(), screen());
        let (x, y) = (s.field().0, 300.);
        let there = format!("Move({}, 300)", x.floor());
        s.follow(&mut fingers, touch(1, Started, (x, y)), 0);
        // Down the screen, toward older messages, and without the first
        // pixels that could still have been a tap.
        for (now, down) in [(10, 5.), (20, 16.), (30, 26.), (40, 36.)] {
            s.follow(&mut fingers, touch(1, Moved, (x + 40., y + down)), now);
        }
        s.told();
        s.follow(&mut fingers, touch(1, Moved, (x + 60., y + 46.)), 50);
        assert_eq!(s.told(), [there.as_str(), "Scroll(-10)", "Leave"]);
        s.follow(&mut fingers, touch(1, Ended, (x + 60., y + 46.)), 55);
        let told = s.told();
        assert!(told.len() == 1 && told[0].starts_with("Fling"), "{told:?}");
        assert!(s.0.flung() && !s.0.typing());
        // A finger on it stops it, and does nothing else.
        s.follow(&mut fingers, touch(1, Started, (x, y)), 60);
        assert!(!s.0.flung());
        s.told();
        s.follow(&mut fingers, touch(1, Ended, (x, y)), 90);
        assert!(s.told().is_empty() && !fingers.down());
    }

    #[test]
    fn a_swipe_to_the_side_scrolls_code() {
        let (mut fingers, mut s) = (Fingers::default(), screen());
        let field = s.field();
        for event in [point(field), Event::Down, Event::Up] {
            s.send(event);
        }
        let code = format!("```\n{}\n```", "let a = 1; ".repeat(40));
        for event in [Event::Text(code), Event::Key(stellarr_demo::Key::Enter)] {
            s.send(event);
        }
        let x = 400;
        let y = (0..800).find(|&y| {
            s.send(Event::Move(x, y));
            s.0.code_slides()
        });
        let y = y.expect("the code stands in the transcript") + 4;
        s.told();
        let mut swipe = |from: (i32, i32)| {
            let at = (f64::from(from.0), f64::from(from.1));
            s.follow(&mut fingers, touch(1, Started, at), 0);
            for (now, aside) in [(10, 30.), (20, 50.)] {
                s.follow(&mut fingers, touch(1, Moved, (at.0 - aside, at.1)), now);
            }
            s.follow(&mut fingers, touch(1, Ended, (at.0 - 50., at.1)), 25);
            let mut told = s.told();
            told.retain(|event| event.starts_with("Aside") || event.starts_with("Fling"));
            told
        };
        assert_eq!(swipe((x, y)), ["Aside(24)", "Aside(20)"]);
        assert!(swipe((x, 100)).is_empty(), "messages go up and down only");
    }

    #[test]
    fn a_finger_that_holds_still_opens_the_menu_and_does_not_tap() {
        let (mut fingers, mut s) = (Fingers::default(), screen());
        let (x, y) = (s.field().0, 300.);
        let there = format!("Move({}, 300)", x.floor());
        s.follow(&mut fingers, touch(1, Started, (x, y)), 1000);
        assert_eq!(fingers.due(), Some(1300));
        fingers.hold(1299, &mut s);
        assert!(s.told().is_empty());
        // Nothing there can be dragged.
        fingers.hold(1300, &mut s);
        assert_eq!(s.told(), [there.as_str(), "Lift", "Leave"]);
        assert_eq!(fingers.due(), Some(1500));
        s.follow(&mut fingers, touch(1, Moved, (x + 3., y)), 1400);
        fingers.hold(1500, &mut s);
        assert_eq!(s.told(), [there.as_str(), "Secondary", "Leave"]);
        assert!(!fingers.busy() && fingers.due().is_none());
        s.follow(&mut fingers, touch(1, Moved, (x, y + 90.)), 1600);
        s.follow(&mut fingers, touch(1, Ended, (x, y + 90.)), 1610);
        assert!(s.told().is_empty());
        // One that set out, or that another joined, waits for nothing.
        s.follow(&mut fingers, touch(1, Started, (x, y)), 2000);
        s.follow(&mut fingers, touch(1, Moved, (x, y + 9.)), 2010);
        assert!(fingers.due().is_none());
        s.follow(&mut fingers, touch(1, Ended, (x, y + 9.)), 2300);
        s.follow(&mut fingers, touch(1, Started, (x, y)), 3000);
        s.follow(&mut fingers, touch(2, Started, (x, y)), 3010);
        assert!(fingers.due().is_none());
    }

    #[test]
    fn a_finger_held_in_a_field_selects_by_words_and_lifts_to_the_menu() {
        use stellarr_demo::Key;
        let (mut fingers, mut s) = (Fingers::default(), screen());
        let at = s.field();
        // With nothing in it there is only the menu.
        s.follow(&mut fingers, touch(1, Started, at), 0);
        fingers.hold(300, &mut s);
        s.told();
        fingers.hold(500, &mut s);
        assert_eq!(s.told()[1..], ["Secondary", "Leave"]);
        assert!(!fingers.busy());
        s.follow(&mut fingers, touch(1, Ended, at), 510);
        s.send(Event::Key(Key::Escape));
        // Past the last word, so on it.
        s.send(Event::Text("raz dwa trzy".into()));
        s.told();
        s.follow(&mut fingers, touch(1, Started, at), 1000);
        fingers.hold(1300, &mut s);
        s.told();
        fingers.hold(1500, &mut s);
        assert_eq!(s.told()[1..], ["Down", "Up", "Down"]);
        assert!(fingers.busy() && fingers.due().is_none());
        // Back over the others, out of the field and up.
        s.follow(&mut fingers, touch(1, Moved, (300., at.1 - 60.)), 1600);
        s.follow(&mut fingers, touch(1, Ended, (300., at.1 - 60.)), 1610);
        assert_eq!(s.told()[1..], ["Up", "offer", "Leave"]);
        assert!(!fingers.down() && s.0.typing());
        // The menu copies what was taken.
        for key in [Key::Down, Key::Down, Key::Enter] {
            s.send(Event::Key(key));
        }
        let copied = stellarr_demo::Action::Copy("raz dwa trzy".into());
        assert_eq!(s.0.take_action(), Some(copied));
        // Taken away by the system, a finger opens nothing.
        s.follow(&mut fingers, touch(1, Started, at), 3000);
        fingers.hold(3300, &mut s);
        fingers.hold(3500, &mut s);
        s.told();
        s.follow(&mut fingers, touch(1, Cancelled, at), 3600);
        assert_eq!(s.told(), ["Leave", "Up"]);
        assert!(!fingers.down());
    }

    #[test]
    fn a_finger_that_stopped_before_it_lifts_leaves_what_it_scrolled() {
        let (mut fingers, mut s) = (Fingers::default(), screen());
        let (x, y) = (s.field().0, 300.);
        s.follow(&mut fingers, touch(1, Started, (x, y)), 0);
        for step in 1..6 {
            let at = (x, y + 10. * step as f64);
            s.follow(&mut fingers, touch(1, Moved, at), step * 10);
        }
        s.told();
        s.follow(&mut fingers, touch(1, Ended, (x, y + 50.)), 90);
        assert!(s.told().is_empty() && !fingers.down());
    }

    #[test]
    fn the_speed_is_the_one_at_the_end() {
        let trail = |at: fn(f64) -> f64| -> Vec<(u64, f64)> {
            (0..6).map(|i| (i * 10, at((i * 10) as f64))).collect()
        };
        // Even, slowing down, and one that a parabola would turn around.
        assert!((speed(&trail(|t| 300. - 2. * t)) + 2000.).abs() < 1e-6);
        let slowing = trail(|t| 2. * t - t * t / 100.);
        assert!((speed(&slowing) - 1000.).abs() < 1e-6);
        assert!(speed(&trail(|t| 2. * t - t * t / 40.)) > 0.);
        assert_eq!(speed(&[(5, 1.)]), 0.);
        assert_eq!(speed(&[(5, 1.), (5, 9.)]), 0.);
    }

    #[test]
    fn a_pointer_moved_by_a_finger_is_no_mouse() {
        let (mut fingers, mut s) = (Fingers::default(), screen());
        assert!(!fingers.echo());
        s.follow(&mut fingers, touch(1, Started, (5., 5.)), 0);
        assert!(fingers.echo() && fingers.echo());
        s.follow(&mut fingers, touch(1, Ended, (5., 5.)), 0);
        assert!(fingers.echo() && !fingers.echo());
    }
}
