//! A surface's clock and what it asks of its elements' motion.
use super::{Animate, Keyframes, Reduce, Timing};
use crate::paint::{Rect, Surface};
use std::hash::Hash;

impl Surface {
    /// Starts a frame at the host's clock, in milliseconds, for everything
    /// that moves. Without a clock a surface shows it all at rest.
    pub fn frame(&mut self, now: u64, reduce: Reduce) {
        self.motion.frame(now, reduce)
    }

    /// Takes over what moves on `other`, for a surface that replaces it or
    /// draws the same moment again.
    pub fn follow(&mut self, other: &Self) {
        self.motion = other.motion.clone()
    }

    /// When what was drawn since [Surface::frame] next changes: at that
    /// frame's own time with the display's next one, later at a time to
    /// wait for, and None once everything rests.
    pub fn next_frame(&self) -> Option<u64> {
        self.motion.due()
    }

    /// The clock of this frame, if the host set one.
    pub fn now(&self) -> Option<u64> {
        self.motion.now()
    }

    /// Asks for a frame at `at` on the host's clock.
    pub fn wake(&mut self, at: u64) {
        self.motion.wake(at)
    }

    /// Draws a place of its own, like one pane of the settings or a dialog,
    /// that begins at `origin`: nothing in it goes on from what moved at the
    /// same spot of another `id`, as an element of the web that was not
    /// there before has nothing to move from. With [Surface::spot] what is
    /// in it stays itself while the place scrolls or its window grows.
    pub fn place<T>(
        &mut self,
        id: impl Hash,
        origin: (i32, i32),
        draw: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let around = self.motion.enter(id, origin);
        let out = draw(self);
        self.motion.leave(around);
        out
    }

    /// Where `r` is in its [place](Surface::place), to tell an element by
    /// that has no name of its own.
    pub fn spot(&self, r: Rect) -> (i32, i32) {
        let (x, y) = self.motion.origin();
        (r.x - x, r.y - y)
    }

    /// CSS `transition` on one property: `target`, or the way there from
    /// where it was. `name` is the property's own in the program, `id` the
    /// element. An element that is new shows its target at once.
    pub fn ease<T: Animate>(&mut self, name: &str, id: impl Hash, target: T, timing: Timing) -> T {
        let target = target.painted(self);
        self.motion.ease((name, id), None, target, timing)
    }

    /// [Surface::ease] for an element that comes in from `from`, as with
    /// `@starting-style`.
    pub fn ease_in<T: Animate>(
        &mut self,
        name: &str,
        id: impl Hash,
        from: T,
        target: T,
        timing: Timing,
    ) -> T {
        let (from, target) = (from.painted(self), target.painted(self));
        self.motion.ease((name, id), Some(from), target, timing)
    }

    /// CSS `animation`, from when the element `id` of `name` is first
    /// drawn. A new `id` plays it again.
    pub fn play<T: Animate>(&mut self, name: &str, id: impl Hash, frames: &Keyframes<T>) -> T {
        match self.motion.since((name, id)) {
            Some(since) => self.motion.play(since, frames),
            None => frames.base,
        }
    }

    /// [Surface::play] from a moment of the host's clock the scene keeps,
    /// for an element that may go undrawn for a while and must not play it
    /// again when it comes back.
    pub fn play_from<T: Animate>(&mut self, since: u64, frames: &Keyframes<T>) -> T {
        self.motion.play(since, frames)
    }

    /// An overlay that has an exit, by what it shows: `value` and true while
    /// it is open, and once that is None what it showed last and false until
    /// `exit` milliseconds are over. Ask every frame, open or not. For
    /// something the scene must own and that is dear to copy, see
    /// [Held](super::Held).
    pub fn linger<T: Clone + Send + Sync + 'static>(
        &mut self,
        name: &str,
        id: impl Hash,
        value: Option<T>,
        exit: u32,
    ) -> Option<(T, bool)> {
        self.motion.linger((name, id), value, exit)
    }
}
