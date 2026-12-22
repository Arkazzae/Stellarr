//! Motion as the web's CSS has it: transitions that turn round where they
//! are, keyframe animations and loops, overlays that stay until they have
//! left, and what reduced motion does to each.
//!
//! A paint function asks the [Surface](crate::paint::Surface) it draws on,
//! by the name of what moves and the element it belongs to:
//!
//! - `s.ease(name, id, target, FAST)` is `transition`;
//! - `s.play(name, id, &KEYFRAMES)` is `animation`, once or for ever;
//! - `s.group(pose, area, |s| …)` is `opacity` and `transform` on a whole
//!   subtree;
//! - `s.linger(name, id, value, exit)`, or [Held] for what the scene must
//!   own, keeps an overlay for painting until its exit has run.
//!
//! Each window's surface keeps its own state and says when that window
//! needs its next frame, so nothing else is drawn and nothing is once all
//! of it rests. An element the last frame did not draw is new to the next
//! one, as one that joins the document is. A surface without a clock, as
//! tests and pictures use, shows everything at rest.
mod held;
mod store;
mod surface;
pub use held::Held;
pub(crate) use store::{Store, key};

use crate::animation::Bezier;
use crate::paint::Color;

/// A CSS timing function.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    Linear,
    /// `cubic-bezier(x1, y1, x2, y2)`.
    Bezier([f32; 4]),
    /// `steps(n)`: `n` equal steps, each taken at its end.
    Steps(u32),
}

/// `ease`, which CSS uses where a rule names no curve.
pub const EASE: Curve = Curve::Bezier([0.25, 0.1, 0.25, 1.]);
pub const EASE_IN: Curve = Curve::Bezier([0.42, 0., 1., 1.]);
pub const EASE_OUT: Curve = Curve::Bezier([0., 0., 0.58, 1.]);
pub const EASE_IN_OUT: Curve = Curve::Bezier([0.42, 0., 0.58, 1.]);
/// The web's `--ease-standard`.
pub const STANDARD: Curve = Curve::Bezier([0.2, 0., 0., 1.]);

impl Curve {
    /// Progress along the curve at `x`, the share of the time gone.
    pub fn at(self, x: f32) -> f32 {
        let x = x.clamp(0., 1.);
        match self {
            Self::Linear => x,
            Self::Bezier(_) if x == 0. || x == 1. => x,
            Self::Bezier(points) => Bezier::new(points.map(f64::from)).solve(x.into()) as f32,
            Self::Steps(n) => (x * n as f32).floor() / n.max(1) as f32,
        }
    }
}

/// How much of the motion the person asked to do without.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reduce {
    #[default]
    Off,
    /// The system asks for less motion: `prefers-reduced-motion`. The web
    /// then changes only the rules that say so, see [Calm].
    System,
    /// "Ogranicz animacje" in the account settings: every transition and
    /// animation lands at once and no loop runs, whatever its rule says.
    Setting,
}

/// What a rule does under the system's `prefers-reduced-motion`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Calm {
    /// The web has no such rule for it: it moves as ever.
    #[default]
    Same,
    /// `transition: none` or `animation: none`.
    None,
    /// It runs over this many milliseconds instead.
    Slower(u32),
}

/// How a transition runs: `<ms> <curve> <delay>`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    pub ms: u32,
    pub curve: Curve,
    pub delay: i32,
    pub calm: Calm,
}

/// `var(--dur-fast) var(--ease-standard)`.
pub const FAST: Timing = Timing::new(90, STANDARD);
/// `var(--dur-base) var(--ease-standard)`.
pub const BASE: Timing = Timing::new(140, STANDARD);
/// `var(--dur-slow) var(--ease-standard)`.
pub const SLOW: Timing = Timing::new(200, STANDARD);

impl Timing {
    pub const fn new(ms: u32, curve: Curve) -> Self {
        Self {
            ms,
            curve,
            delay: 0,
            calm: Calm::Same,
        }
    }
    /// Starts this much later, or, below zero, that far in.
    pub const fn after(self, delay: i32) -> Self {
        Self { delay, ..self }
    }
    /// What the web's `prefers-reduced-motion` rule makes of it.
    pub const fn calm(self, calm: Calm) -> Self {
        Self { calm, ..self }
    }
    /// The time it takes and its delay with this much motion reduced.
    fn reduced(self, reduce: Reduce) -> (u32, i32) {
        match (reduce, self.calm) {
            (Reduce::Setting, _) | (Reduce::System, Calm::None) => (0, 0),
            (Reduce::System, Calm::Slower(ms)) => (ms, self.delay),
            _ => (self.ms, self.delay),
        }
    }
}

/// An `animation` and its `@keyframes`. The curve runs from each stop to
/// the next, as in CSS, not once over all of them.
#[derive(Clone, Copy, Debug)]
pub struct Keyframes<T: 'static> {
    /// Offsets from 0 to 1 in order, the first 0 and the last 1.
    pub stops: &'static [(f32, T)],
    /// How the element looks without the animation: before its delay is
    /// over, after it has ended and where motion is reduced.
    pub base: T,
    pub ms: u32,
    pub curve: Curve,
    pub delay: i32,
    /// None runs for ever.
    pub count: Option<u32>,
    /// Every other run goes back: `alternate`.
    pub alternate: bool,
    /// `animation-fill-mode: both`: the first stop holds through the delay
    /// and the last one after the end.
    pub both: bool,
    pub calm: Calm,
    /// The least time between two frames of a loop, 0 for every frame the
    /// display shows. Small slow loops look the same at 33.
    pub every: u32,
}

impl<T: Copy + 'static> Keyframes<T> {
    /// `animation: … <ms> <curve>` once, ending at `base`.
    pub const fn new(ms: u32, curve: Curve, base: T, stops: &'static [(f32, T)]) -> Self {
        Self {
            stops,
            base,
            ms,
            curve,
            delay: 0,
            count: Some(1),
            alternate: false,
            both: false,
            calm: Calm::Same,
            every: 0,
        }
    }
    /// `infinite`.
    pub const fn forever(self) -> Self {
        Self {
            count: None,
            ..self
        }
    }
    pub const fn alternate(self) -> Self {
        Self {
            alternate: true,
            ..self
        }
    }
    pub const fn both(self) -> Self {
        Self { both: true, ..self }
    }
    pub const fn after(self, delay: i32) -> Self {
        Self { delay, ..self }
    }
    pub const fn calm(self, calm: Calm) -> Self {
        Self { calm, ..self }
    }
    pub const fn every(self, every: u32) -> Self {
        Self { every, ..self }
    }
}

/// When a value next changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Next {
    Never,
    /// With the display's next frame.
    Frame,
    /// This many milliseconds from now, at the earliest.
    In(u64),
}

impl<T: Animate> Keyframes<T> {
    /// The value `elapsed` milliseconds after the element appeared.
    pub(crate) fn at(&self, elapsed: u64, reduce: Reduce) -> (T, Next) {
        let (ms, count) = match (reduce, self.calm) {
            (Reduce::System, Calm::None) => return (self.base, Next::Never),
            (Reduce::System, Calm::Slower(ms)) => (ms, self.count),
            // One run of no length, which still waits for its delay and
            // holds the end it fills forward.
            (Reduce::Setting, _) => (0, Some(1)),
            _ => (self.ms, self.count),
        };
        let run = elapsed as i64 - i64::from(self.delay);
        if run < 0 {
            let value = if self.both {
                self.stop(0, 0.)
            } else {
                self.base
            };
            return (value, Next::In(run.unsigned_abs()));
        }
        let run = run as u64;
        if ms == 0 || count.is_some_and(|n| run >= u64::from(n) * u64::from(ms)) {
            let last = count.unwrap_or(1).saturating_sub(1);
            let end = if self.both {
                self.stop(last, 1.)
            } else {
                self.base
            };
            return (end, Next::Never);
        }
        let (turn, into) = (run / u64::from(ms), run % u64::from(ms));
        let (turn, x) = (turn as u32, into as f32 / ms as f32);
        let every = u64::from(self.every);
        let next = match self.still(turn, x) {
            Some(rest) => Next::In(((rest * ms as f32).ceil() as u64).max(every).max(1)),
            None if every == 0 => Next::Frame,
            None => Next::In(every),
        };
        (self.stop(turn, x), next)
    }

    /// How much of a run passes, `x` through run number `turn`, before
    /// anything moves; None where it does.
    fn still(&self, turn: u32, x: f32) -> Option<f32> {
        let (x, back) = self.along(turn, x);
        let next = self.stops.partition_point(|(at, _)| *at <= x);
        let (from_at, from) = self.stops.get(next.checked_sub(1)?)?;
        let (to_at, to) = self.stops.get(next)?;
        (from.raw() == to.raw()).then(|| if back { x - from_at } else { to_at - x })
    }

    /// Where in the stops `x` through run number `turn` is, and whether
    /// that run goes back.
    fn along(&self, turn: u32, x: f32) -> (f32, bool) {
        let back = self.alternate && turn % 2 == 1;
        (if back { 1. - x } else { x }, back)
    }

    /// The value at `x` through run number `turn`.
    fn stop(&self, turn: u32, x: f32) -> T {
        let (x, _) = self.along(turn, x);
        let next = self.stops.partition_point(|(at, _)| *at <= x);
        let Some(&(to_at, to)) = self.stops.get(next) else {
            return self.stops.last().map_or(self.base, |(_, v)| *v);
        };
        let Some(&(from_at, from)) = next.checked_sub(1).and_then(|i| self.stops.get(i)) else {
            return to;
        };
        let p = self.curve.at((x - from_at) / (to_at - from_at));
        T::unlane(mix(from.lane(), to.lane(), p))
    }
}

/// The numbers a value moves by, in the space CSS mixes it in.
pub type Lanes = [f32; 6];

fn mix(from: Lanes, to: Lanes, p: f32) -> Lanes {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * p)
}

/// A value that can move: a number, a point, a colour or a [Pose].
pub trait Animate: Copy + 'static {
    /// What tells two targets apart, cheap enough for every frame.
    fn raw(self) -> Lanes;
    /// The numbers it moves by.
    fn lane(self) -> Lanes {
        self.raw()
    }
    fn unlane(lanes: Lanes) -> Self;
    /// The value as it will be painted: a palette role as its colour.
    fn painted(self, _: &crate::paint::Surface) -> Self {
        self
    }
}

impl Animate for f32 {
    fn raw(self) -> Lanes {
        [self, 0., 0., 0., 0., 0.]
    }
    fn unlane(lanes: Lanes) -> Self {
        lanes[0]
    }
}

impl Animate for (f32, f32) {
    fn raw(self) -> Lanes {
        [self.0, self.1, 0., 0., 0., 0.]
    }
    fn unlane(lanes: Lanes) -> Self {
        (lanes[0], lanes[1])
    }
}

/// Colours mix in Oklab with their alpha multiplied in, as the browser
/// mixes the `oklch()` colours every web theme is made of.
impl Animate for Color {
    fn raw(self) -> Lanes {
        [self.r, self.g, self.b, self.a, 0, 0].map(f32::from)
    }
    fn lane(self) -> Lanes {
        let a = f32::from(self.a) / 255.;
        let [l, m, b] = oklab([self.r, self.g, self.b]);
        [l * a, m * a, b * a, a, 0., 0.]
    }
    fn unlane([l, m, b, a, ..]: Lanes) -> Self {
        if a <= 0. {
            return Self::default();
        }
        let [r, g, b] = srgb([l / a, m / a, b / a]);
        Self::rgba(r, g, b, (a.min(1.) * 255.).round() as u8)
    }
    fn painted(self, s: &crate::paint::Surface) -> Self {
        s.resolve(self)
    }
}

fn oklab(rgb: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = rgb.map(|v| {
        let v = f32::from(v) / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn srgb([l, a, b]: [f32; 3]) -> [u8; 3] {
    let cube = |v: f32| v * v * v;
    let x = cube(l + 0.396_337_78 * a + 0.215_803_76 * b);
    let y = cube(l - 0.105_561_346 * a - 0.063_854_17 * b);
    let z = cube(l - 0.089_484_18 * a - 1.291_485_5 * b);
    [
        4.076_741_7 * x - 3.307_711_6 * y + 0.230_969_94 * z,
        -1.268_438 * x + 2.609_757_4 * y - 0.341_319_4 * z,
        -0.004_196_086_3 * x - 0.703_418_6 * y + 1.707_614_7 * z,
    ]
    .map(|v| {
        let v = v.clamp(0., 1.);
        let v = if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1. / 2.4) - 0.055
        };
        (v * 255.).round() as u8
    })
}

/// `opacity` and `transform` of an element with everything in it, about
/// its `transform-origin`. Lengths are logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub opacity: f32,
    pub x: f32,
    pub y: f32,
    pub scale: (f32, f32),
    /// Degrees, clockwise.
    pub turn: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Self::REST
    }
}

impl Pose {
    /// `opacity: 1; transform: none`.
    pub const REST: Self = Self {
        opacity: 1.,
        x: 0.,
        y: 0.,
        scale: (1., 1.),
        turn: 0.,
    };
    /// `opacity`, and no transform.
    pub const fn faded(opacity: f32) -> Self {
        Self {
            opacity,
            ..Self::REST
        }
    }
    /// `translate(x, y)`.
    pub const fn moved(self, x: f32, y: f32) -> Self {
        Self { x, y, ..self }
    }
    /// `scale(by)`.
    pub const fn scaled(self, by: f32) -> Self {
        Self {
            scale: (by, by),
            ..self
        }
    }
    /// `rotate(<turn>deg)`.
    pub const fn turned(self, turn: f32) -> Self {
        Self { turn, ..self }
    }
}

impl Animate for Pose {
    fn raw(self) -> Lanes {
        let Self {
            opacity,
            x,
            y,
            scale,
            turn,
        } = self;
        [opacity, x, y, scale.0, scale.1, turn]
    }
    fn unlane([opacity, x, y, sx, sy, turn]: Lanes) -> Self {
        Self {
            opacity,
            x,
            y,
            scale: (sx, sy),
            turn,
        }
    }
}

#[cfg(test)]
mod tests;
