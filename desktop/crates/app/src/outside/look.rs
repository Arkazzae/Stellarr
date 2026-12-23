//! Looks at the chosen keys, over and over, while the call wants them and no
//! window of ours has the keyboard. Between looks the thread sleeps, and
//! with nothing to look for it sleeps until told. Only a key going down or
//! coming up leaves it.
use super::{By, Tell, Told};
use crate::input;
use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::{Duration, Instant, SystemTime},
};
use stellarr_client::{
    keyboard::{Held, Keyboard},
    voice::keys::{Chord, TALK},
};

/// Between two looks; Windows makes 26 ms of it, at times 36. The call keeps
/// the last 80 ms of the microphone for the moment its key goes down, so
/// nothing said is lost to it. Looking takes 0.3 % of a core on Windows, and
/// 0.7 % on X11 together with its server.
const EVERY: Duration = Duration::from_millis(20);
/// Longer than this between two looks, the app or the computer stood still.
const STILL: Duration = Duration::from_secs(1);
/// So did the computer when its calendar is this far ahead of its clock,
/// which on some systems stops while it sleeps.
const SLEPT: Duration = Duration::from_secs(2);
/// Before a keyboard that did not answer is asked again.
const AGAIN: Duration = Duration::from_secs(1);

/// What to look for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Want {
    pub keys: Vec<(usize, Chord)>,
    /// A window of ours has the keyboard and hears its keys itself.
    pub front: bool,
    /// The talk key is down already.
    pub held: bool,
}

/// Where the keys are looked at.
trait Board {
    fn down(&mut self, keys: &[Option<u32>]) -> Option<Vec<bool>>;
    fn held(&mut self) -> Option<Held>;
}
impl Board for Keyboard {
    fn down(&mut self, keys: &[Option<u32>]) -> Option<Vec<bool>> {
        Keyboard::down(self, keys)
    }
    fn held(&mut self) -> Option<Held> {
        Keyboard::held(self)
    }
}

pub(super) fn start(tell: Tell) -> Option<Sender<Want>> {
    let (orders, wanted) = channel();
    std::thread::Builder::new()
        .name("keys-outside".into())
        .spawn(move || run(&wanted, Keyboard::open, tell))
        .ok()?;
    Some(orders)
}

fn run<B: Board>(wanted: &Receiver<Want>, open: impl Fn() -> Option<B>, tell: Tell) {
    let mut watch = Guard(Watch::default(), tell);
    let mut board: Option<B> = None;
    let mut tried: Option<Instant> = None;
    loop {
        let want = if watch.0.looks() {
            match wanted.recv_timeout(EVERY) {
                Ok(want) => Some(want),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match wanted.recv() {
                Ok(want) => Some(want),
                Err(_) => return,
            }
        };
        if let Some(want) = want {
            let ups = watch.0.want(want);
            watch.say(ups);
            if watch.0.keys.is_empty() {
                // Nobody keeps a way to the keyboard for nothing.
                (board, tried) = (None, None);
            }
        }
        if !watch.0.looks() {
            continue;
        }
        if board.is_none() && tried.is_none_or(|at| at.elapsed() >= AGAIN) {
            (board, tried) = (open(), Some(Instant::now()));
        }
        let now = (Instant::now(), SystemTime::now());
        let (answered, changes) = watch.0.look(board.as_mut(), now);
        watch.say(changes);
        if !answered {
            board = None
        }
    }
}

/// Every key that is down comes up as the thread ends, however it does.
struct Guard(Watch, Tell);
impl Guard {
    fn say(&self, changes: Vec<(usize, bool)>) {
        for (action, down) in changes {
            (self.1)(Told::Key(action, down, By::Looking))
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        let ups = self.0.let_go();
        self.say(ups)
    }
}

/// A shortcut that is looked for.
struct Key {
    action: usize,
    chord: Chord,
    /// The system's number for its key.
    scan: Option<u32>,
    /// Its key was seen up, so that the next time down is a press. One that
    /// was down all along is a key somebody types with, or one that the
    /// system missed coming up.
    ready: bool,
    /// Pressed, and told so.
    down: bool,
}
impl Key {
    /// Whether the modifiers held are its own. A game is played with Shift
    /// or Ctrl held, and the talk key goes with that; the mutes are kept to
    /// their exact shortcut, which another one may contain.
    fn fits(&self, held: Held) -> bool {
        let Chord {
            ctrl,
            alt,
            shift,
            meta,
            ..
        } = self.chord;
        let own = Held {
            ctrl,
            alt,
            shift,
            meta,
        };
        if self.action == TALK {
            self.still(held)
        } else {
            own == held
        }
    }
    /// Whether the modifiers it is held with still are.
    fn still(&self, held: Held) -> bool {
        let own = &self.chord;
        (held.ctrl || !own.ctrl)
            && (held.alt || !own.alt)
            && (held.shift || !own.shift)
            && (held.meta || !own.meta)
    }
}

#[derive(Default)]
struct Watch {
    keys: Vec<Key>,
    front: bool,
    /// When it last looked, by the clock and by the calendar.
    last: Option<(Instant, SystemTime)>,
}
impl Watch {
    /// Whether there is anything to look at. In front only a key that went
    /// down before is, until it comes up.
    fn looks(&self) -> bool {
        if self.front {
            self.keys.iter().any(|key| key.down)
        } else {
            !self.keys.is_empty()
        }
    }
    /// Looks for these from now on. Gives the keys that come up for that.
    fn want(&mut self, want: Want) -> Vec<(usize, bool)> {
        let before = std::mem::take(&mut self.keys);
        for (action, chord) in want.keys {
            let known = before
                .iter()
                .find(|k| k.action == action && k.chord == chord);
            let down = known.is_some_and(|key| key.down) || want.held && action == TALK;
            self.keys.push(Key {
                action,
                scan: input::scancode(&chord.code),
                chord,
                // What went down while nobody looked is not a press.
                ready: known.is_some_and(|key| key.ready) && self.front == want.front,
                down,
            });
        }
        self.front = want.front;
        if !self.looks() {
            self.last = None
        }
        let kept = |action| self.keys.iter().any(|k| k.action == action && k.down);
        let gone = before.into_iter().filter(|k| k.down && !kept(k.action));
        gone.map(|key| (key.action, false)).collect()
    }
    /// One look: whether the keyboard answered, and what changed since the
    /// last one.
    fn look(
        &mut self,
        board: Option<&mut impl Board>,
        now: (Instant, SystemTime),
    ) -> (bool, Vec<(usize, bool)>) {
        let before = self.last.replace(now);
        let mut changes = match before {
            Some(before) if stood_still(before, now) => self.let_go(),
            _ => vec![],
        };
        let answered = board.is_some_and(|board| self.read(board, &mut changes).is_some());
        if !answered {
            changes.extend(self.let_go())
        }
        (answered, changes)
    }
    fn read(&mut self, board: &mut impl Board, changes: &mut Vec<(usize, bool)>) -> Option<()> {
        let scans: Vec<_> = self.keys.iter().map(|key| key.scan).collect();
        let down = board.down(&scans)?;
        // The modifiers matter to a shortcut whose key is down alone.
        let mut held = None;
        for (key, down) in self.keys.iter_mut().zip(down) {
            if !down {
                key.ready = true;
                if std::mem::take(&mut key.down) {
                    changes.push((key.action, false))
                }
                continue;
            }
            let pressed = std::mem::take(&mut key.ready) && !self.front;
            if !pressed && !key.down {
                continue;
            }
            let held = match held {
                Some(held) => held,
                None => *held.insert(board.held()?),
            };
            let now = if key.down {
                key.still(held)
            } else {
                key.fits(held)
            };
            if now != key.down {
                key.down = now;
                changes.push((key.action, now))
            }
        }
        Some(())
    }
    /// Every key comes up, and has to be seen up before it counts again.
    fn let_go(&mut self) -> Vec<(usize, bool)> {
        let mut ups = vec![];
        for key in &mut self.keys {
            key.ready = false;
            if std::mem::take(&mut key.down) {
                ups.push((key.action, false))
            }
        }
        ups
    }
}
/// Whether the computer slept between two moments, or the app was held up:
/// a key may have come up without anybody seeing it.
pub(super) fn stood_still(before: (Instant, SystemTime), now: (Instant, SystemTime)) -> bool {
    let clock = now.0.saturating_duration_since(before.0);
    let calendar = now.1.duration_since(before.1).unwrap_or_default();
    clock > STILL || calendar > clock + SLEPT
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc, sync::Arc, sync::Mutex};

    fn chord(code: &str, ctrl: bool, shift: bool) -> Chord {
        Chord {
            code: code.into(),
            ctrl,
            alt: false,
            shift,
            meta: false,
        }
    }
    fn talk() -> (usize, Chord) {
        (TALK, chord("F8", false, false))
    }
    fn mute() -> (usize, Chord) {
        (0, chord("KeyM", true, true))
    }
    fn outside(keys: &[(usize, Chord)]) -> Want {
        Want {
            keys: keys.to_vec(),
            ..Want::default()
        }
    }

    /// A made-up keyboard, and how often it was asked and about what.
    #[derive(Clone, Default)]
    struct Fake {
        down: Vec<&'static str>,
        held: Held,
        dead: bool,
        asked: Rc<RefCell<Vec<Option<u32>>>>,
        modifiers: Rc<RefCell<usize>>,
    }
    impl Board for Fake {
        fn down(&mut self, keys: &[Option<u32>]) -> Option<Vec<bool>> {
            *self.asked.borrow_mut() = keys.to_vec();
            let down = |scan: &Option<u32>| {
                scan.is_some() && self.down.iter().any(|code| input::scancode(code) == *scan)
            };
            (!self.dead).then(|| keys.iter().map(down).collect())
        }
        fn held(&mut self) -> Option<Held> {
            *self.modifiers.borrow_mut() += 1;
            (!self.dead).then_some(self.held)
        }
    }
    /// A watch with its keyboard, looked at every 20 ms.
    struct Bench {
        watch: Watch,
        board: Fake,
        now: (Instant, SystemTime),
    }
    impl Bench {
        fn new(want: Want) -> Self {
            let mut watch = Watch::default();
            assert_eq!(watch.want(want), []);
            Self {
                watch,
                board: Fake::default(),
                now: (Instant::now(), SystemTime::now()),
            }
        }
        fn press(&mut self, down: &[&'static str], ctrl: bool, shift: bool) -> Vec<(usize, bool)> {
            self.board.down = down.to_vec();
            self.board.held = Held {
                ctrl,
                shift,
                ..Held::default()
            };
            self.look()
        }
        fn look(&mut self) -> Vec<(usize, bool)> {
            self.pass(EVERY, EVERY);
            self.watch.look(Some(&mut self.board), self.now).1
        }
        fn pass(&mut self, clock: Duration, calendar: Duration) {
            self.now = (self.now.0 + clock, self.now.1 + calendar);
        }
    }

    #[test]
    fn a_key_talks_for_as_long_as_it_is_held() {
        let mut b = Bench::new(outside(&[talk()]));
        assert_eq!(b.look(), []);
        assert_eq!(b.press(&["F8"], false, false), [(TALK, true)]);
        assert_eq!(b.look(), []);
        // Shift to run and Ctrl to crouch change nothing.
        assert_eq!(b.press(&["F8"], true, true), []);
        assert_eq!(b.press(&[], true, true), [(TALK, false)]);
        assert_eq!(b.press(&["F8"], true, true), [(TALK, true)]);
        assert_eq!(b.press(&[], false, false), [(TALK, false)]);
    }
    #[test]
    fn only_the_chosen_keys_are_asked_about() {
        let mut b = Bench::new(outside(&[talk(), mute()]));
        assert_eq!(b.press(&["KeyA", "Enter", "Digit5"], false, true), []);
        let chosen = ["F8", "KeyM"].map(input::scancode);
        assert!(chosen.iter().all(Option::is_some));
        assert_eq!(*b.board.asked.borrow(), chosen);
        // Nor are the modifiers, before one of those keys goes down.
        assert_eq!(*b.board.modifiers.borrow(), 0);
    }
    #[test]
    fn a_key_with_a_modifier_comes_up_with_either() {
        let mut b = Bench::new(outside(&[(TALK, chord("Space", true, false))]));
        b.look();
        assert_eq!(b.press(&["Space"], false, false), []);
        // Ctrl after the key: that press was another program's space.
        assert_eq!(b.press(&["Space"], true, false), []);
        b.press(&[], true, false);
        assert_eq!(b.press(&["Space"], true, false), [(TALK, true)]);
        assert_eq!(b.press(&["Space"], false, false), [(TALK, false)]);
        assert_eq!(b.press(&["Space"], true, false), []);
    }
    #[test]
    fn a_mute_takes_its_exact_shortcut_once_a_press() {
        let mut b = Bench::new(outside(&[mute()]));
        b.look();
        assert_eq!(b.press(&["KeyM"], true, true), [(0, true)]);
        assert_eq!(b.look(), []);
        assert_eq!(b.press(&[], true, true), [(0, false)]);
        assert_eq!(b.press(&["KeyM"], true, false), []);
        b.press(&[], true, true);
        b.board.held.alt = true;
        b.board.down = vec!["KeyM"];
        assert_eq!(b.look(), []);
    }
    #[test]
    fn a_key_down_from_before_waits_until_it_was_up() {
        let mut b = Bench::new(outside(&[talk()]));
        assert_eq!(b.press(&["F8"], false, false), []);
        assert_eq!(b.look(), []);
        b.press(&[], false, false);
        assert_eq!(b.press(&["F8"], false, false), [(TALK, true)]);
    }
    #[test]
    fn everything_that_stops_the_looking_lets_the_key_go() {
        let held = || {
            let mut b = Bench::new(outside(&[talk()]));
            b.look();
            assert_eq!(b.press(&["F8"], false, false), [(TALK, true)]);
            b
        };
        let up = [(TALK, false)];
        // No answer, as after the server or the leave is gone.
        let mut b = held();
        b.board.dead = true;
        assert_eq!(b.look(), up);
        b.board.dead = false;
        assert_eq!(b.look(), [], "it has to come up first");
        // Asleep, on a clock that stops for that and on one that goes on.
        for (clock, calendar) in [(0, 3600), (3600, 3600), (2, 2)] {
            let mut b = held();
            b.pass(Duration::from_secs(clock), Duration::from_secs(calendar));
            assert_eq!(b.look(), up);
            assert_eq!(b.look(), []);
        }
        // Both at once.
        let mut b = held();
        b.board.dead = true;
        b.pass(Duration::ZERO, Duration::from_secs(3600));
        assert_eq!(b.look(), up);
        // A calendar set back or a little forward is nobody asleep.
        let mut b = held();
        b.now.1 -= Duration::from_secs(3600);
        assert_eq!(b.look(), []);
        b.now.1 += Duration::from_secs(1);
        assert_eq!(b.look(), []);
        // The call ended, or another key was chosen.
        assert_eq!(held().watch.want(outside(&[])), up);
        let other = outside(&[(TALK, chord("F9", false, false))]);
        assert_eq!(held().watch.want(other), up);
        // Another shortcut beside it changes nothing.
        assert_eq!(held().watch.want(outside(&[mute(), talk()])), []);
    }
    #[test]
    fn nothing_is_looked_at_while_a_window_of_ours_has_the_keyboard() {
        let front = |held| Want {
            front: true,
            held,
            ..outside(&[talk(), mute()])
        };
        let mut b = Bench::new(front(false));
        assert!(!b.watch.looks());
        // Held there as the keyboard goes elsewhere: it goes on being held.
        let away = Want {
            front: false,
            ..front(true)
        };
        assert_eq!(b.watch.want(away), []);
        assert!(b.watch.looks());
        assert_eq!(b.press(&["F8"], false, false), []);
        // And as it comes back, until it is up; no press counts meanwhile.
        assert_eq!(b.watch.want(front(false)), []);
        assert!(b.watch.looks());
        assert_eq!(b.press(&["F8", "KeyM"], true, true), []);
        assert_eq!(b.press(&[], true, true), [(TALK, false)]);
        assert!(!b.watch.looks());
        // Let go of while the keyboard was changing hands.
        b.watch.want(Want {
            front: false,
            ..front(true)
        });
        assert_eq!(b.look(), [(TALK, false)]);
    }
    #[test]
    fn the_thread_lets_the_key_go_as_it_ends_and_opens_a_dead_keyboard_again() {
        /// Answers twice, then never again.
        struct Failing(u32);
        impl Board for Failing {
            fn down(&mut self, keys: &[Option<u32>]) -> Option<Vec<bool>> {
                self.0 += 1;
                (self.0 < 3).then(|| vec![self.0 == 2; keys.len()])
            }
            fn held(&mut self) -> Option<Held> {
                Some(Held::default())
            }
        }
        let (orders, wanted) = channel();
        let (say, said) = channel();
        let opened = Arc::new(Mutex::new(0));
        let count = opened.clone();
        let thread = std::thread::spawn(move || {
            let open = || {
                *count.lock().unwrap() += 1;
                Some(Failing(0))
            };
            run(&wanted, open, Box::new(move |told| drop(say.send(told))))
        });
        orders.send(outside(&[talk()])).unwrap();
        let next = || said.recv_timeout(Duration::from_secs(10)).unwrap();
        for down in [true, false, true, false] {
            assert_eq!(next(), Told::Key(TALK, down, By::Looking));
        }
        assert!(*opened.lock().unwrap() >= 2);
        // Down for the third time, and the app closes.
        assert_eq!(next(), Told::Key(TALK, true, By::Looking));
        drop(orders);
        assert_eq!(next(), Told::Key(TALK, false, By::Looking));
        thread.join().unwrap();
        assert!(said.recv().is_err());
    }
}
