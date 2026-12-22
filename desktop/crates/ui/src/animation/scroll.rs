//! Chromium's animated user scroll, cc::ScrollOffsetAnimationCurve, on
//! one axis: a wheel notch or a scrolling key eases in and out, and the
//! next notch while it runs moves the target and keeps the speed. A script's
//! smooth scroll sets off at once and brakes for most of the way.
//!
//! The constants and the retargeting follow
//! cc/animation/scroll_offset_animation_curve.cc and
//! cc/animation/scroll_offset_animation_curve_factory.cc; the curve is
//! solved as ui/gfx/geometry/cubic_bezier.cc solves it.

/// Durations are counted in frames at 60 Hz, as Chromium counts them.
const DURATION_DIVISOR: f64 = 60.0;
/// Keyboard scrolls take nine frames whatever their length.
const CONSTANT_DURATION: f64 = 9.0;
/// A wheel scroll of up to 120 px takes 12 frames, one of 480 px or more
/// six, and the lengths between take a straight line between the two.
const INVERSE_DELTA_RAMP_START_PX: f64 = 120.0;
const INVERSE_DELTA_RAMP_END_PX: f64 = 480.0;
const INVERSE_DELTA_MIN_DURATION: f64 = 6.0;
const INVERSE_DELTA_MAX_DURATION: f64 = 12.0;
const INVERSE_DELTA_SLOPE: f64 = (INVERSE_DELTA_MIN_DURATION - INVERSE_DELTA_MAX_DURATION)
    / (INVERSE_DELTA_RAMP_END_PX - INVERSE_DELTA_RAMP_START_PX);
const INVERSE_DELTA_OFFSET: f64 =
    INVERSE_DELTA_MAX_DURATION - INVERSE_DELTA_RAMP_START_PX * INVERSE_DELTA_SLOPE;
/// A script's scroll takes the square root of its length in frames, up to
/// 90 of them.
const DELTA_BASED_MAX_DURATION: f64 = 90.0;
/// In pixels for distances, in seconds for times and in pixels a second
/// for speeds, as Chromium uses its one epsilon for all three.
const EPSILON: f64 = 0.01;
/// `ease-in-out`, which every user scroll starts with.
const EASE_IN_OUT: [f64; 4] = [0.42, 0.0, 0.58, 1.0];
/// What `GetCubicBezierPointsForProgrammaticScroll` gives a script's scroll.
const SCRIPTED: [f64; 4] = [0.4, 0.0, 0.0, 1.0];

/// How a scroll's length sets its duration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Duration {
    /// A mouse wheel: shorter the further it goes.
    Wheel,
    /// A key: always nine frames.
    Keyboard,
    /// `scrollTo({ behavior: "smooth" })`: longer the further it goes. A
    /// new target starts a new curve from where the last one got to.
    Script,
}

/// One scroll in pixels along an axis, from where it started toward its
/// target, on the host's clock in milliseconds.
#[derive(Clone, Debug)]
pub struct ScrollCurve {
    duration: Duration,
    timing: Bezier,
    initial: f64,
    target: f64,
    /// The clock when the curve began; the times below count from it.
    origin: u64,
    /// When the curve ends and when its last retarget began, in seconds.
    total: f64,
    last_retarget: f64,
}

impl ScrollCurve {
    /// A scroll from `from` to `to` that starts at `now_ms`.
    pub fn new(duration: Duration, from: f64, to: f64, now_ms: u64) -> Self {
        let mut curve = Self {
            duration,
            timing: Bezier::new(match duration {
                Duration::Script => SCRIPTED,
                Duration::Wheel | Duration::Keyboard => EASE_IN_OUT,
            }),
            initial: from,
            target: to,
            origin: now_ms,
            total: 0.0,
            last_retarget: 0.0,
        };
        curve.total = curve.segment(to - from, 0.0);
        curve
    }

    pub fn target(&self) -> f64 {
        self.target
    }

    fn seconds(&self, now_ms: u64) -> f64 {
        now_ms.saturating_sub(self.origin) as f64 / 1000.0
    }

    /// True once the curve has reached its target.
    pub fn done(&self, now_ms: u64) -> bool {
        self.seconds(now_ms) >= self.total
    }

    /// Where the scroll is at `now_ms`.
    pub fn value(&self, now_ms: u64) -> f64 {
        self.value_at(self.seconds(now_ms))
    }

    fn value_at(&self, t: f64) -> f64 {
        let duration = self.total - self.last_retarget;
        let t = t - self.last_retarget;
        if duration <= 0.0 || t >= duration {
            return self.target;
        }
        if t <= 0.0 {
            return self.initial;
        }
        let progress = self.timing.solve(t / duration);
        self.initial + progress * (self.target - self.initial)
    }

    /// The speed at `t` seconds, in pixels a second.
    fn velocity(&self, t: f64) -> f64 {
        let duration = self.total - self.last_retarget;
        let slope = self.timing.slope((t - self.last_retarget) / duration);
        slope * ((self.target - self.initial) / duration)
    }

    fn segment(&self, delta: f64, delayed_by: f64) -> f64 {
        let frames = match self.duration {
            Duration::Keyboard => CONSTANT_DURATION,
            Duration::Wheel => (INVERSE_DELTA_OFFSET + delta.abs() * INVERSE_DELTA_SLOPE)
                .clamp(INVERSE_DELTA_MIN_DURATION, INVERSE_DELTA_MAX_DURATION),
            Duration::Script => delta.abs().sqrt().min(DELTA_BASED_MAX_DURATION),
        };
        (frames / DURATION_DIVISOR - delayed_by).max(0.0)
    }

    /// Chromium's bound on a retarget: two and a half times as long as
    /// the new distance takes at the present speed.
    fn velocity_bound(velocity: f64, delta: f64) -> f64 {
        if delta.abs() < EPSILON {
            return 0.0;
        }
        if velocity.abs() < EPSILON {
            return f64::MAX;
        }
        let bound = delta / velocity * 2.5;
        if bound < 0.0 { f64::MAX } else { bound }
    }

    /// Moves the target to `to` at `now_ms`, from where the scroll is then
    /// and at the speed it has, as another notch of the wheel does.
    pub fn retarget(&mut self, now_ms: u64, to: f64) {
        let t = self.seconds(now_ms);
        let delayed_by = (self.last_retarget - t).max(0.0);
        let t = t.max(self.last_retarget);
        if (self.target - to).abs() < EPSILON {
            self.target = to;
            return;
        }
        let current = self.value_at(t);
        let delta = to - current;
        if delta.abs() < EPSILON {
            (self.last_retarget, self.total, self.target) = (t, t, to);
            return;
        }
        let old = self.total - self.last_retarget;
        if old == 0.0 {
            self.total = self.segment(delta, delayed_by);
            self.target = to;
            return;
        }
        let velocity = self.velocity(t);
        let duration = self
            .segment(delta, delayed_by)
            .min(Self::velocity_bound(velocity, delta));
        if duration < EPSILON {
            self.target = to;
            self.total = t;
            return;
        }
        let slope = (velocity * (duration / delta)).clamp(-1000.0, 1000.0);
        let [x1, _, x2, y2] = EASE_IN_OUT;
        self.timing = Bezier::new([x1, x1 * slope, x2, y2]);
        self.initial = current;
        self.target = to;
        self.total = t + duration;
        self.last_retarget = t;
    }
}

/// What a finger let go of in motion goes on to scroll: Chromium's
/// ui::PhysicsBasedFlingCurve, which it flings with on Windows and Linux.
#[derive(Clone, Debug)]
pub struct FlingCurve {
    timing: Bezier,
    distance: f64,
    seconds: f64,
    origin: u64,
}

/// `kDefaultPhysicalDeceleration` at `kDefaultPixelsPerInch`, in pixels per
/// millisecond squared: how far it goes.
const FLING_DECELERATION: f64 = 2.7559e-5 * 96.0;
/// `kDefaultPixelDeceleration` in pixels per second squared and
/// `kMaxCurveDurationForFling` in seconds: how long it takes.
const FLING_PIXEL_DECELERATION: f64 = 2300.0;
const FLING_MAX_DURATION: f64 = 2.0;
/// `kDefaultBoundsMultiplier`: it goes this many views far at most.
const FLING_VIEWS: f64 = 3.0;

impl FlingCurve {
    /// From `velocity` pixels a second in a window `view` pixels high.
    pub fn new(velocity: f64, view: f64, now_ms: u64) -> Self {
        let speed = velocity.abs();
        let far = (speed / 1000.0).powi(2) / (2.0 * FLING_DECELERATION);
        let far = far.min(view * FLING_VIEWS);
        let seconds = (speed / FLING_PIXEL_DECELERATION).min(FLING_MAX_DURATION);
        // It starts at the finger's speed: the first point rises to meet it,
        // and then moves to the left.
        let [mut x1, mut y1, x2, y2] = [0.2, 1.0, 0.55, 1.0];
        let slope = speed * seconds / far.max(EPSILON);
        if slope * x1 < 1.0 {
            y1 = x1 * slope;
        } else {
            x1 = y1 / slope;
        }
        Self {
            timing: Bezier::new([x1, y1, x2, y2]),
            distance: far.copysign(velocity),
            seconds,
            origin: now_ms,
        }
    }

    fn seconds(&self, now_ms: u64) -> f64 {
        now_ms.saturating_sub(self.origin) as f64 / 1000.0
    }

    pub fn done(&self, now_ms: u64) -> bool {
        self.seconds(now_ms) >= self.seconds
    }

    /// How far it has come at `now_ms`.
    pub fn value(&self, now_ms: u64) -> f64 {
        if self.done(now_ms) {
            return self.distance;
        }
        self.distance * self.timing.solve(self.seconds(now_ms) / self.seconds)
    }
}

/// A cubic Bézier timing curve from (0, 0) to (1, 1), as gfx::CubicBezier
/// keeps it: polynomial coefficients and the slopes past either end.
#[derive(Clone, Debug)]
pub(crate) struct Bezier {
    a: [f64; 2],
    b: [f64; 2],
    c: [f64; 2],
    start_gradient: f64,
    end_gradient: f64,
}

const BEZIER_EPSILON: f64 = 1e-7;
const MAX_NEWTON_ITERATIONS: usize = 4;

impl Bezier {
    pub(crate) fn new([x1, y1, x2, y2]: [f64; 4]) -> Self {
        let coefficients = |p1: f64, p2: f64| {
            let c = 3.0 * p1;
            let b = 3.0 * (p2 - p1) - c;
            (1.0 - c - b, b, c)
        };
        let (ax, bx, cx) = coefficients(x1, x2);
        let (ay, by, cy) = coefficients(y1, y2);
        let start_gradient = if x1 > 0.0 {
            y1 / x1
        } else if y1 == 0.0 && x2 > 0.0 {
            y2 / x2
        } else if y1 == 0.0 && y2 == 0.0 {
            1.0
        } else {
            0.0
        };
        let end_gradient = if x2 < 1.0 {
            (y2 - 1.0) / (x2 - 1.0)
        } else if y2 == 1.0 && x1 < 1.0 {
            (y1 - 1.0) / (x1 - 1.0)
        } else if y2 == 1.0 && y1 == 1.0 {
            1.0
        } else {
            0.0
        };
        Self {
            a: [ax, ay],
            b: [bx, by],
            c: [cx, cy],
            start_gradient,
            end_gradient,
        }
    }

    fn sample(&self, axis: usize, t: f64) -> f64 {
        ((self.a[axis] * t + self.b[axis]) * t + self.c[axis]) * t
    }

    fn derivative(&self, axis: usize, t: f64) -> f64 {
        (3.0 * self.a[axis] * t + 2.0 * self.b[axis]) * t + self.c[axis]
    }

    /// The curve's parameter where its x is `x`: Newton's method first,
    /// halving after it.
    fn solve_x(&self, x: f64) -> f64 {
        let mut t2 = x;
        let mut x2 = 0.0;
        for _ in 0..MAX_NEWTON_ITERATIONS {
            x2 = self.sample(0, t2) - x;
            if x2.abs() < BEZIER_EPSILON {
                return t2;
            }
            let d2 = self.derivative(0, t2);
            if d2.abs() < 1e-6 {
                break;
            }
            t2 -= x2 / d2;
        }
        if x2.abs() < BEZIER_EPSILON {
            return t2;
        }
        let (mut t0, mut t1) = (0.0, 1.0);
        t2 = x;
        while t0 < t1 {
            x2 = self.sample(0, t2);
            if (x2 - x).abs() < BEZIER_EPSILON {
                return t2;
            }
            if x > x2 {
                t0 = t2;
            } else {
                t1 = t2;
            }
            let next = (t1 + t0) * 0.5;
            if next == t2 {
                break;
            }
            t2 = next;
        }
        t2
    }

    /// Progress at `x`, carried on along the end slopes outside 0 to 1.
    pub(crate) fn solve(&self, x: f64) -> f64 {
        if x < 0.0 {
            return self.start_gradient * x;
        }
        if x > 1.0 {
            return 1.0 + self.end_gradient * (x - 1.0);
        }
        self.sample(1, self.solve_x(x))
    }

    /// dy/dx at `x`.
    fn slope(&self, x: f64) -> f64 {
        let t = self.solve_x(x.clamp(0.0, 1.0));
        let (dx, dy) = (self.derivative(0, t), self.derivative(1, t));
        if dx == 0.0 && dy == 0.0 { 0.0 } else { dy / dx }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_durations_follow_the_distance() {
        let ms = |delta: f64| {
            let c = ScrollCurve::new(Duration::Wheel, 0.0, delta, 0);
            (c.total * 1000.0).round()
        };
        // 12 frames up to 120 px, 6 from 480 px, a line between.
        assert_eq!(ms(100.0), 200.0);
        assert_eq!(ms(-120.0), 200.0);
        assert_eq!(ms(300.0), 150.0);
        assert_eq!(ms(480.0), 100.0);
        assert_eq!(ms(4000.0), 100.0);
        let key = ScrollCurve::new(Duration::Keyboard, 0.0, 700.0, 0);
        assert_eq!((key.total * 1000.0).round(), 150.0);
    }

    #[test]
    fn a_scripts_scroll_takes_longer_the_further_it_goes() {
        let ms = |delta: f64| {
            let c = ScrollCurve::new(Duration::Script, 0.0, delta, 0);
            (c.total * 1000.0).round()
        };
        assert_eq!(ms(-900.0), 500.0);
        assert_eq!(ms(8100.0), 1500.0);
        assert_eq!(ms(90_000.0), 1500.0);
        // Most of the way is behind it in the first half of the time.
        let c = ScrollCurve::new(Duration::Script, 0.0, 900.0, 0);
        assert!(c.value(100) < 200.0);
        assert!(c.value(250) > 750.0);
        assert_eq!(c.value(500), 900.0);
    }

    #[test]
    fn the_curve_is_ease_in_out() {
        // cubic-bezier(0.42, 0, 0.58, 1) is symmetric about its middle,
        // and its points come from the curve's own parameter.
        let b = Bezier::new(EASE_IN_OUT);
        assert!((b.solve(0.5) - 0.5).abs() < 1e-6);
        for t in [0.1, 0.25, 0.4, 0.7, 0.9] {
            let x = b.sample(0, t);
            assert!((b.solve(x) - b.sample(1, t)).abs() < 1e-6, "{t}");
            assert!((b.solve(x) + b.solve(1.0 - x) - 1.0).abs() < 1e-6);
        }
        // The curve at a few points, solved to a millionth.
        for (x, y) in [(0.1, 0.019_722), (0.25, 0.129_162), (0.75, 0.870_838)] {
            assert!((b.solve(x) - y).abs() < 1e-6, "{x}");
        }
        // Flat at the ends, steepest in the middle: 1.5 / 0.87 there.
        assert_eq!(b.slope(0.0), 0.0);
        assert!((b.slope(0.5) - 1.5 / 0.87).abs() < 1e-6);
        // Past the ends it carries on along them, flat here.
        assert_eq!(b.solve(-0.5), 0.0);
        assert_eq!(b.solve(1.5), 1.0);
    }

    #[test]
    fn one_notch_eases_to_its_target() {
        let c = ScrollCurve::new(Duration::Wheel, 0.0, 100.0, 1000);
        assert_eq!(c.value(1000), 0.0);
        assert!((c.value(1100) - 50.0).abs() < 1e-4);
        assert!(c.value(1050) < 25.0 && c.value(1150) > 75.0);
        assert!(!c.done(1199) && c.done(1200));
        assert_eq!(c.value(1200), 100.0);
        assert_eq!(c.value(5000), 100.0);
        let mut last = 0.0;
        for t in 1000..=1200 {
            let v = c.value(t);
            assert!(v >= last);
            last = v;
        }
    }

    #[test]
    fn another_notch_keeps_the_speed_and_moves_the_target() {
        let mut c = ScrollCurve::new(Duration::Wheel, 0.0, 100.0, 0);
        let (before, speed) = (c.value(100), c.velocity(0.1));
        c.retarget(100, c.target() + 100.0);
        assert_eq!(c.target(), 200.0);
        // No jump, and the same speed out of the turn.
        assert!((c.value(100) - before).abs() < 1e-9);
        assert!((c.velocity(0.1) - speed).abs() / speed < 1e-3);
        // What is left takes the wheel's duration for its length, unless
        // two and a half times what the speed needs is shorter.
        let left = 200.0 - before;
        let segment = (INVERSE_DELTA_OFFSET + left * INVERSE_DELTA_SLOPE)
            .clamp(INVERSE_DELTA_MIN_DURATION, INVERSE_DELTA_MAX_DURATION)
            / DURATION_DIVISOR;
        let expected = segment.min(left / speed * 2.5);
        assert!((c.total - (0.1 + expected)).abs() < 1e-9);
        assert!(c.done(100 + (expected * 1000.0).ceil() as u64));
        assert_eq!(c.value(1000), 200.0);
        let mut last = before;
        for t in 100..400 {
            let v = c.value(t);
            assert!(v >= last - 1e-9, "{t}");
            last = v;
        }
    }

    #[test]
    fn turning_back_starts_from_the_speed_it_had() {
        let mut c = ScrollCurve::new(Duration::Wheel, 0.0, 120.0, 0);
        let at = c.value(100);
        c.retarget(100, c.target() - 240.0);
        // The speed it had sets no bound against the new direction; the
        // scroll goes on a moment the old way, then turns.
        assert!(c.value(110) > at);
        assert_eq!(c.value(1000), -120.0);
    }

    #[test]
    fn a_fling_starts_at_the_fingers_speed_and_dies_down() {
        // v squared over twice the deceleration, and v over 2300 px/s2.
        let fling = FlingCurve::new(-1150.0, 800.0, 100);
        let far = 1.15f64.powi(2) / (2.0 * 0.0026456640);
        assert_eq!(fling.value(100), 0.0);
        assert!((fling.value(110) / 0.01 + 1150.0).abs() < 60.0);
        assert!(!fling.done(599) && fling.done(600));
        assert!((fling.value(600) + far).abs() < 1e-9);
        let steps: Vec<f64> = (0..50).map(|i| fling.value(100 + i * 10)).collect();
        assert!(steps.windows(3).all(|s| s[1] - s[2] <= s[0] - s[1] + 1e-6));
        // Three views at most, in two seconds.
        let fling = FlingCurve::new(17000.0, 800.0, 0);
        assert_eq!(fling.value(2000), 2400.0);
        assert!(!fling.done(1999));
    }

    #[test]
    fn a_retarget_to_where_it_is_ends_the_scroll() {
        let mut c = ScrollCurve::new(Duration::Wheel, 0.0, 100.0, 0);
        let at = c.value(100);
        c.retarget(100, at);
        assert!(c.done(100));
        assert_eq!(c.value(100), at);
    }
}
