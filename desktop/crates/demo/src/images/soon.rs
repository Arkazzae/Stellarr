//! What takes longer to make than a frame may.
use std::cell::{RefCell, RefMut};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use stellarr_ui::paint::Surface;

/// A `T` made on a thread of its own.
pub(crate) struct Soon<T>(RefCell<State<T>>);
enum State<T> {
    Coming(Receiver<Option<T>>),
    Here(Option<T>),
}
impl<T: Send + 'static> Soon<T> {
    pub fn new(make: impl FnOnce() -> Option<T> + Send + 'static) -> Self {
        let (made, coming) = channel();
        std::thread::spawn(move || made.send(make()));
        Self(RefCell::new(State::Coming(coming)))
    }
    /// It, if there is one. While it is made there is none, and the window
    /// looks again in its next frame. A surface without a clock shows
    /// everything as it ends up, so it waits.
    pub fn get(&self, s: &mut Surface) -> Option<RefMut<'_, T>> {
        let mut state = self.0.borrow_mut();
        if let State::Coming(coming) = &*state {
            let made = match s.now() {
                None => coming.recv().ok(),
                Some(now) => match coming.try_recv() {
                    Err(TryRecvError::Empty) => {
                        s.wake(now);
                        return None;
                    }
                    made => made.ok(),
                },
            };
            *state = State::Here(made.flatten());
        }
        RefMut::filter_map(state, |state| match state {
            State::Here(made) => made.as_mut(),
            State::Coming(_) => None,
        })
        .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use stellarr_ui::motion::Reduce;

    #[test]
    fn a_frame_does_not_wait_and_the_next_one_looks_again() {
        let (go, wait) = channel::<()>();
        let soon = Soon::new(move || wait.recv().ok().map(|()| 7));
        let mut s = Surface::recorder(10, 10);
        s.frame(1000, Reduce::Off);
        assert!(soon.get(&mut s).is_none());
        assert_eq!(s.next_frame(), Some(1000));
        go.send(()).unwrap();
        let begun = Instant::now();
        while soon.get(&mut s).is_none() {
            assert!(begun.elapsed() < Duration::from_secs(10));
            std::thread::yield_now();
        }
        // Here for good, and no frame is asked for any more.
        s.frame(2000, Reduce::Off);
        assert_eq!(soon.get(&mut s).as_deref(), Some(&7));
        assert_eq!(s.next_frame(), None);
    }

    #[test]
    fn a_surface_without_a_clock_has_it_at_once() {
        let later = |made| {
            Soon::new(move || {
                std::thread::sleep(Duration::from_millis(20));
                made
            })
        };
        let mut s = Surface::recorder(10, 10);
        assert_eq!(later(Some(7)).get(&mut s).as_deref(), Some(&7));
        assert!(later(None).get(&mut s).is_none());
    }
}
