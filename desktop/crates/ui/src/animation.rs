//! Finite transitions sampled from the host's monotonic clock.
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
