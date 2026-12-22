//! What a window's elements are in the middle of, by name and element.
use super::{Animate, Curve, Lanes, Next, Reduce, Timing, mix};
use crate::paint::Print;
use std::{
    any::Any,
    collections::HashMap,
    hash::{BuildHasherDefault, DefaultHasher, Hash, Hasher},
    sync::Arc,
};

/// Keys are hashes already.
#[derive(Clone, Default)]
struct Ready(u64);
impl Hasher for Ready {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, _: &[u8]) {
        unreachable!("keys are whole numbers")
    }
    fn write_u64(&mut self, key: u64) {
        self.0 = key;
    }
}

#[derive(Clone)]
enum Track {
    Ease(Ease),
    /// When the element appeared.
    Play(u64),
    /// What it last showed, and since when it has been leaving.
    Linger(Arc<dyn Any + Send + Sync>, Option<u64>),
    /// What it drew last, for its way out.
    Print(Arc<Print>),
}

/// One transition, running or at rest at its target.
#[derive(Clone)]
struct Ease {
    /// The target as it was given, to notice a new one.
    target: Lanes,
    from: Lanes,
    to: Lanes,
    curve: Curve,
    /// Milliseconds on the host's clock. A shortened reversal's are no
    /// whole numbers.
    start: f64,
    ms: f64,
    /// CSS's reversing-adjusted start value and shortening factor: going
    /// back takes as long as was spent coming, not the whole time again.
    back: Lanes,
    shortened: f64,
}

impl Ease {
    fn settled(target: Lanes, to: Lanes) -> Self {
        Self {
            target,
            from: to,
            to,
            curve: Curve::Linear,
            start: 0.,
            ms: 0.,
            back: to,
            shortened: 1.,
        }
    }

    /// Progress at `now`; None once it has ended.
    fn progress(&self, now: u64) -> Option<f32> {
        let gone = now as f64 - self.start;
        (gone < self.ms).then(|| match gone > 0. {
            true => self.curve.at((gone / self.ms) as f32),
            false => 0.,
        })
    }

    /// Turns to a new target, as CSS Transitions starts one while another
    /// may be running.
    fn turn(&mut self, target: Lanes, to: Lanes, timing: Timing, reduce: Reduce, now: u64) {
        let (ms, delay) = timing.reduced(reduce);
        let progress = self.progress(now);
        let current = progress.map_or(self.to, |p| mix(self.from, self.to, p));
        if i64::from(ms) + i64::from(delay) <= 0 || current == to {
            *self = Self::settled(target, to);
            return;
        }
        let (back, shortened) = match progress {
            Some(p) if self.back == to => (
                self.to,
                (f64::from(p) * self.shortened + 1. - self.shortened).clamp(0., 1.),
            ),
            _ => (current, 1.),
        };
        let delay = f64::from(delay);
        let delay = if delay < 0. { delay * shortened } else { delay };
        *self = Self {
            target,
            from: current,
            to,
            curve: timing.curve,
            start: now as f64 + delay,
            ms: f64::from(ms) * shortened,
            back,
            shortened,
        };
    }

    fn next(&self, now: u64) -> Next {
        let gone = now as f64 - self.start;
        if gone >= self.ms {
            Next::Never
        } else if gone < 0. {
            Next::In((-gone).ceil() as u64)
        } else if let Curve::Steps(n) = self.curve {
            let step = self.ms / f64::from(n.max(1));
            Next::In(((gone / step).floor() * step + step - gone).ceil() as u64)
        } else {
            Next::Frame
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Store {
    /// The host's clock for this frame; None shows everything at rest.
    now: Option<u64>,
    reduce: Reduce,
    tracks: HashMap<u64, (u64, Track), BuildHasherDefault<Ready>>,
    /// Counts frames, to tell which elements the last one drew.
    frame: u64,
    due: Option<u64>,
    /// What tells the elements of the place being drawn from another's, and
    /// where that place begins.
    place: u64,
    origin: (i32, i32),
}

pub(crate) fn key(name: &str, id: impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    (name, id).hash(&mut hash);
    hash.finish()
}

impl Store {
    /// Starts a frame at `now`. What the last one did not draw is gone.
    pub(crate) fn frame(&mut self, now: u64, reduce: Reduce) {
        let last = self.frame;
        self.tracks.retain(|_, (seen, _)| *seen == last);
        self.frame += 1;
        self.now = Some(now);
        self.reduce = reduce;
        self.due = None;
        (self.place, self.origin) = Default::default();
    }

    /// The element `id` of `name` in the place being drawn.
    fn key(&self, name: &str, id: impl Hash) -> u64 {
        match self.place {
            0 => key(name, id),
            place => key(name, (place, id)),
        }
    }

    /// Goes into the place `id` that begins at `origin`, and says where the
    /// one around it does, for [Store::leave].
    pub(crate) fn enter(&mut self, id: impl Hash, origin: (i32, i32)) -> (u64, (i32, i32)) {
        let place = self.key("place", id).max(1);
        let around = (self.place, self.origin);
        (self.place, self.origin) = (place, origin);
        around
    }

    pub(crate) fn leave(&mut self, around: (u64, (i32, i32))) {
        (self.place, self.origin) = around;
    }

    pub(crate) fn origin(&self) -> (i32, i32) {
        self.origin
    }

    pub(crate) fn now(&self) -> Option<u64> {
        self.now
    }

    pub(crate) fn due(&self) -> Option<u64> {
        self.due
    }

    /// Asks for a frame at `at` on the host's clock.
    pub(crate) fn wake(&mut self, at: u64) {
        self.due = Some(self.due.map_or(at, |due| due.min(at)));
    }

    fn wake_next(&mut self, now: u64, next: Next) {
        match next {
            Next::Never => {}
            Next::Frame => self.wake(now),
            Next::In(ms) => self.wake(now + ms),
        }
    }

    /// `target`, or the way to it from where the element was. One new to
    /// the window starts at `from`, or rests where none is given.
    pub(crate) fn ease<T: Animate>(
        &mut self,
        (name, id): (&str, impl Hash),
        from: Option<T>,
        target: T,
        timing: Timing,
    ) -> T {
        let Some(now) = self.now else {
            return target;
        };
        let raw = target.raw();
        let key = self.key(name, id);
        let (seen, track) = self.tracks.entry(key).or_insert_with(|| {
            let start = from.unwrap_or(target);
            (0, Track::Ease(Ease::settled(start.raw(), start.lane())))
        });
        *seen = self.frame;
        let Track::Ease(ease) = track else {
            debug_assert!(false, "{name:?} is something else already");
            return target;
        };
        if ease.target != raw {
            ease.turn(raw, target.lane(), timing, self.reduce, now);
        } else if self.reduce == Reduce::Setting {
            ease.ms = 0.;
        }
        let Some(p) = ease.progress(now) else {
            return target;
        };
        let value = T::unlane(mix(ease.from, ease.to, p));
        let next = ease.next(now);
        self.wake_next(now, next);
        value
    }

    /// When the element `id` of `name` appeared: now, if it is new.
    pub(crate) fn since(&mut self, (name, id): (&str, impl Hash)) -> Option<u64> {
        let now = self.now?;
        let key = self.key(name, id);
        let (seen, track) = self.tracks.entry(key).or_insert((0, Track::Play(now)));
        *seen = self.frame;
        let Track::Play(since) = track else {
            debug_assert!(false, "{name:?} is something else already");
            return None;
        };
        Some(*since)
    }

    /// `value` and true while there is one, then the last one and false for
    /// `exit` milliseconds more.
    pub(crate) fn linger<T: Clone + Send + Sync + 'static>(
        &mut self,
        (name, id): (&str, impl Hash),
        value: Option<T>,
        exit: u32,
    ) -> Option<(T, bool)> {
        let Some(now) = self.now else {
            return value.map(|v| (v, true));
        };
        let key = self.key(name, id);
        if let Some(value) = value {
            let track = Track::Linger(Arc::new(value.clone()), None);
            self.tracks.insert(key, (self.frame, track));
            return Some((value, true));
        }
        let (seen, Track::Linger(last, left)) = self.tracks.get_mut(&key)? else {
            debug_assert!(false, "{name:?} is something else already");
            return None;
        };
        let end = *left.get_or_insert(now) + u64::from(exit);
        if now >= end {
            self.tracks.remove(&key);
            return None;
        }
        *seen = self.frame;
        let last = last.downcast_ref::<T>()?.clone();
        self.wake(end);
        Some((last, false))
    }

    /// What the overlay `key` drew last: taken with `make` when it starts to
    /// leave, and kept while it is asked for every frame.
    pub(crate) fn print(
        &mut self,
        key: u64,
        make: impl FnOnce() -> Option<Print>,
    ) -> Option<Arc<Print>> {
        self.now?;
        if let Some((seen, track)) = self.tracks.get_mut(&key) {
            let Track::Print(print) = track else {
                debug_assert!(false, "an overlay's picture is something else already");
                return None;
            };
            *seen = self.frame;
            return Some(print.clone());
        }
        let print = Arc::new(make()?);
        let track = Track::Print(print.clone());
        self.tracks.insert(key, (self.frame, track));
        Some(print)
    }

    pub(crate) fn play<T: Animate>(&mut self, since: u64, frames: &super::Keyframes<T>) -> T {
        let Some(now) = self.now else {
            return frames.base;
        };
        let (value, next) = frames.at(now.saturating_sub(since), self.reduce);
        self.wake_next(now, next);
        value
    }
}
