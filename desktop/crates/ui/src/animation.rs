//! Finite transitions sampled from the host's monotonic clock.
mod scroll;
pub(crate) use scroll::Bezier;
pub use scroll::{Duration as ScrollDuration, FlingCurve, ScrollCurve};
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

/// A highlight handed from one key to the next, as `:hover` transitions do
/// on neighbouring elements: the new key eases in while every key left
/// behind eases out in its own time, so a quick sweep leaves a trail.
#[derive(Clone, Debug)]
pub struct Handoff<K> {
    on: Option<K>,
    /// The lit key and those still on their way out.
    keys: Vec<Lit<K>>,
    now: u64,
    ms: u64,
}

#[derive(Clone, Debug)]
struct Lit<K> {
    key: K,
    from: f32,
    to: f32,
    since: u64,
}

impl<K> Lit<K> {
    /// How far the change has come at `now`; None once it has ended. Going
    /// back takes as long as was spent coming, as in CSS, so a change over
    /// part of the way takes that part of `ms`.
    fn progress(&self, now: u64, ms: u64) -> Option<f32> {
        let span = ms as f32 * (self.to - self.from).abs();
        let gone = now.saturating_sub(self.since) as f32;
        (gone < span).then(|| gone / span)
    }
    fn level(&self, now: u64, ms: u64) -> f32 {
        self.progress(now, ms)
            .map_or(self.to, |p| self.from + (self.to - self.from) * standard(p))
    }
}

impl<K: Clone + PartialEq> Handoff<K> {
    pub const fn new(ms: u64) -> Self {
        Self {
            on: None,
            keys: Vec::new(),
            now: 0,
            ms,
        }
    }
    /// How lit `key` is, from 0 to 1.
    pub fn level(&self, key: &K) -> f32 {
        self.keys
            .iter()
            .find(|lit| lit.key == *key)
            .map_or(0.0, |lit| lit.level(self.now, self.ms))
    }
    fn turn(&mut self, key: K, to: f32) {
        let from = self.level(&key);
        self.keys.retain(|lit| lit.key != key);
        self.keys.push(Lit {
            key,
            from,
            to,
            since: self.now,
        });
    }
    /// Follows the lit key at `now_ms`; true while a future frame is needed.
    pub fn follow(&mut self, key: Option<&K>, now_ms: u64) -> bool {
        self.now = self.now.max(now_ms);
        if key != self.on.as_ref() {
            if let Some(left) = self.on.take() {
                self.turn(left, 0.0);
            }
            if let Some(key) = key {
                self.turn(key.clone(), 1.0);
            }
            self.on = key.cloned();
        }
        let (now, ms) = (self.now, self.ms);
        self.keys
            .retain(|lit| lit.to > 0.0 || lit.progress(now, ms).is_some());
        self.keys.iter().any(|lit| lit.progress(now, ms).is_some())
    }
    /// Jumps to the end of every change, for reduced motion.
    pub fn finish(&mut self) {
        self.keys.retain(|lit| lit.to > 0.0);
        for lit in &mut self.keys {
            lit.from = lit.to;
        }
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

#[test]
fn a_quick_sweep_leaves_a_trail() {
    let mut h = Handoff::new(90);
    h.follow(Some(&1), 1000);
    h.follow(Some(&2), 1030);
    h.follow(Some(&3), 1050);
    assert!(h.follow(Some(&3), 1060));
    let trail = [h.level(&1), h.level(&2), h.level(&3)];
    assert!(trail.iter().all(|&l| l > 0.0 && l < 1.0), "{trail:?}");
    // Every key left goes out in its own time and the last one stays.
    assert!(!h.follow(Some(&3), 1140));
    assert_eq!([1, 2, 3].map(|k| h.level(&k)), [0.0, 0.0, 1.0]);
    assert_eq!(h.keys.len(), 1);
}

#[test]
fn a_key_left_half_way_goes_out_in_the_time_it_came() {
    let mut h = Handoff::new(100);
    h.follow(Some(&1), 1000);
    h.follow(None, 1020);
    let reached = h.level(&1);
    assert!(reached > 0.0 && reached < 1.0);
    let back = 1020 + (reached * 100.0).ceil() as u64;
    assert!(h.follow(None, back - 2));
    assert!(h.level(&1) > 0.0);
    assert!(!h.follow(None, back));
    assert_eq!(h.level(&1), 0.0);
}
