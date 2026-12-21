//! Finite transitions sampled from the host's monotonic clock.
mod scroll;
pub(crate) use scroll::Bezier;
pub use scroll::{Duration as ScrollDuration, ScrollCurve};
#[derive(Clone, Copy, Default)]
pub struct Fade {
    value: f32,
    start: f32,
    target: f32,
    since: u64,
}

impl Fade {
    /// Set a resting state immediately, e.g. after a layout change.
    pub fn settled(active: bool) -> Self {
        let value = if active { 1.0 } else { 0.0 };
        Self {
            value,
            start: value,
            target: value,
            since: 0,
        }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn set(&mut self, active: bool, now_ms: u64) {
        let target = if active { 1.0 } else { 0.0 };
        if target != self.target {
            self.tick(now_ms);
            self.start = self.value;
            self.since = now_ms;
            self.target = target;
        }
    }

    /// Returns true only while a future frame is needed.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        if self.value == self.target {
            return false;
        }
        let elapsed = now_ms.saturating_sub(self.since);
        if elapsed >= 140 {
            self.value = self.target;
            return false;
        }
        let remaining = 1.0 - elapsed as f32 / 140.0;
        self.value = self.target + (self.start - self.target) * remaining * remaining;
        true
    }
}
#[test]
fn reverses_continuously_then_stops() {
    let mut fade = Fade::default();
    fade.set(true, 100);
    assert!(fade.tick(170));
    fade.set(false, 170);
    assert_eq!(fade.value(), 0.75);
    assert!(!fade.tick(310));
    assert_eq!(fade.value(), 0.);
    assert!(!fade.tick(u64::MAX));
}

/// The web's `--ease-standard`, `cubic-bezier(0.2, 0, 0, 1)`: a quick start
/// that settles softly. Takes and returns progress from 0 to 1.
pub fn standard(progress: f32) -> f32 {
    if progress <= 0.0 {
        return 0.0;
    }
    if progress >= 1.0 {
        return 1.0;
    }
    // x(t) = 0.6 t (1 - t)^2 + t^3 rises monotonically; halve towards it.
    let (mut low, mut high) = (0.0f32, 1.0f32);
    for _ in 0..16 {
        let t = (low + high) / 2.0;
        let x = 0.6 * t * (1.0 - t) * (1.0 - t) + t * t * t;
        if x < progress {
            low = t;
        } else {
            high = t;
        }
    }
    let t = (low + high) / 2.0;
    t * t * (3.0 - 2.0 * t)
}

/// One value easing between closed and open over a set time, as a CSS
/// transition on a single property: a reversal starts from where it is.
#[derive(Clone, Copy, Debug)]
pub struct Eased {
    from: f32,
    target: f32,
    value: f32,
    since: u64,
    ms: u64,
}

impl Eased {
    /// Resting at `open` until the first change.
    pub const fn settled(open: bool, ms: u64) -> Self {
        let value = if open { 1.0 } else { 0.0 };
        Self {
            from: value,
            target: value,
            value,
            since: 0,
            ms,
        }
    }
    pub fn value(&self) -> f32 {
        self.value
    }
    pub fn open(&self) -> bool {
        self.target == 1.0
    }
    pub fn set(&mut self, open: bool, now_ms: u64) {
        let target = if open { 1.0 } else { 0.0 };
        if target != self.target {
            self.tick(now_ms);
            (self.from, self.target, self.since) = (self.value, target, now_ms);
        }
    }
    /// Jumps to the target, for reduced motion.
    pub fn finish(&mut self) {
        (self.from, self.value) = (self.target, self.target);
    }
    /// Returns true only while a future frame is needed.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        if self.value == self.target {
            return false;
        }
        let elapsed = now_ms.saturating_sub(self.since);
        if elapsed >= self.ms {
            self.value = self.target;
            return false;
        }
        let eased = standard(elapsed as f32 / self.ms as f32);
        self.value = self.from + (self.target - self.from) * eased;
        true
    }
}

/// A highlight handed from one key to the next: the new key eases in while
/// the one it left eases out over the same time, as `:hover` transitions do
/// on two neighbouring elements.
#[derive(Clone, Debug)]
pub struct Handoff<K> {
    on: Option<K>,
    off: Option<K>,
    on_from: f32,
    off_from: f32,
    since: u64,
    now: u64,
    ms: u64,
}

impl<K: Clone + PartialEq> Handoff<K> {
    pub const fn new(ms: u64) -> Self {
        Self {
            on: None,
            off: None,
            on_from: 0.0,
            off_from: 0.0,
            since: 0,
            now: 0,
            ms,
        }
    }
    fn progress(&self) -> f32 {
        if self.ms == 0 {
            return 1.0;
        }
        standard(self.now.saturating_sub(self.since) as f32 / self.ms as f32)
    }
    /// How lit `key` is, from 0 to 1.
    pub fn level(&self, key: &K) -> f32 {
        let p = self.progress();
        if self.on.as_ref() == Some(key) {
            self.on_from + (1.0 - self.on_from) * p
        } else if self.off.as_ref() == Some(key) {
            self.off_from * (1.0 - p)
        } else {
            0.0
        }
    }
    /// Follows the lit key at `now_ms`; true while a future frame is needed.
    /// A third key still fading when another change comes goes out at once.
    pub fn follow(&mut self, key: Option<&K>, now_ms: u64) -> bool {
        self.now = self.now.max(now_ms);
        if key != self.on.as_ref() {
            let on_from = key.map_or(0.0, |k| self.level(k));
            let off_from = self.on.as_ref().map_or(0.0, |k| self.level(k));
            self.off = self.on.take();
            self.on = key.cloned();
            (self.on_from, self.off_from, self.since) = (on_from, off_from, self.now);
        }
        self.now < self.since + self.ms
            && (self.on.is_some() && self.on_from < 1.0
                || self.off.is_some() && self.off_from > 0.0)
    }
    /// Jumps to the end of the current change, for reduced motion.
    pub fn finish(&mut self) {
        (self.on_from, self.off_from) = (1.0, 0.0);
    }
}

#[test]
fn standard_easing_matches_the_web_curve() {
    assert_eq!(standard(0.0), 0.0);
    assert_eq!(standard(1.0), 1.0);
    // Points on the curve itself, from its parameter.
    for t in [0.1f32, 0.3, 0.5, 0.78, 0.9] {
        let x = 0.6 * t * (1.0 - t) * (1.0 - t) + t * t * t;
        let y = t * t * (3.0 - 2.0 * t);
        assert!((standard(x) - y).abs() < 0.001, "{t}");
    }
    assert!((standard(0.5) - 0.878).abs() < 0.001);
    let mut last = 0.0;
    for i in 1..=20 {
        let v = standard(i as f32 / 20.0);
        assert!(v >= last);
        last = v;
    }
}

#[test]
fn eased_reverses_from_where_it_is() {
    let mut e = Eased::settled(false, 200);
    assert!(!e.tick(0));
    e.set(true, 1000);
    assert!(e.tick(1100));
    let half = e.value();
    assert!(half > 0.5 && half < 1.0);
    e.set(false, 1100);
    assert_eq!(e.value(), half);
    assert!(e.tick(1150));
    assert!(e.value() < half);
    assert!(!e.tick(1300));
    assert_eq!(e.value(), 0.0);
    e.set(true, 2000);
    e.finish();
    assert!(!e.tick(2000));
    assert_eq!(e.value(), 1.0);
}

#[test]
fn handoff_fades_the_old_key_out_while_the_new_one_comes_in() {
    let mut h = Handoff::new(90);
    assert!(!h.follow(None, 0));
    assert!(h.follow(Some(&1), 100));
    assert_eq!(h.level(&1), 0.0);
    assert!(h.follow(Some(&1), 145));
    let rising = h.level(&1);
    assert!(rising > 0.0 && rising < 1.0);
    assert!(h.follow(Some(&2), 145));
    assert_eq!(h.level(&1), rising);
    assert_eq!(h.level(&2), 0.0);
    assert!(h.follow(Some(&2), 200));
    assert!(h.level(&1) < rising && h.level(&2) > 0.0);
    assert!(!h.follow(Some(&2), 235));
    assert_eq!((h.level(&1), h.level(&2)), (0.0, 1.0));
    // Back onto a key that is still lit starts from its level.
    assert!(h.follow(None, 300));
    assert!(h.follow(Some(&2), 330));
    assert!(h.level(&2) > 0.0);
    assert!(!h.follow(Some(&2), 1000));
    assert!(!h.follow(Some(&2), 1001));
    h.follow(None, 2000);
    h.finish();
    assert!(!h.follow(None, 2000));
    assert_eq!(h.level(&2), 0.0);
    // Finishing lands at once even before the clock has run one fade.
    let mut h = Handoff::new(90);
    h.follow(Some(&1), 10);
    h.finish();
    assert_eq!(h.level(&1), 1.0);
    assert!(!h.follow(Some(&1), 10));
}
