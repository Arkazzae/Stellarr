//! How the pictures this side sends share its uplink.
//!
//! For the web client the browser does this inside libwebrtc: its estimate
//! of the uplink is shared among the senders, each sender's share goes to
//! its encodings lowest first, and an encoding left short of its minimum is
//! switched off. Here str0m estimates the uplink, and this turns each
//! estimate into a [`Limit`] for every layer of the camera and the screen.
//!
//! The numbers are libwebrtc's where the web leaves them to it:
//! - a layer's minimum and target rate by its height, from the simulcast
//!   table (simulcast.cc), capped at the preset's rate as Chrome caps them
//!   at the web's `maxBitrate`;
//! - main comes back only with 1.2 times its minimum for a camera and 1.35
//!   for a screen, libwebrtc's hysteresis for simulcast layers;
//! - a camera keeps its frame rate and gives up size, as the web's
//!   `maintain-framerate` asks, at the rates libwebrtc wants before it
//!   starts VP8 at a size; a screen keeps its size and drops frames, as
//!   `maintain-resolution` asks. Both are encoded at the rate they are
//!   given, since an encoder keeps its bits per second whatever it is fed.
//!
//! The timing is the media server's for the pictures it forwards
//! (core/downlink.rs): a layer gives way after two seconds over its share,
//! or 300 ms far over it, and takes more after four seconds of room. Every
//! change restarts an encoder, so a passing dip changes nothing.
use super::Source;
use super::capture::{Layer, Limit, Plan};
use super::profile::Profile;
use std::time::{Duration, Instant};

/// What the uplink is taken to carry before str0m has measured it, as the
/// media server takes a downlink.
pub const INITIAL_ESTIMATE: u64 = 1_000_000;
/// Left for the voice, and for a shared screen's sound while one is shared.
const VOICE: u64 = 64_000;
const SHARED_SOUND: u64 = 128_000;
/// The estimate counts once it has moved this far from the first guess, a
/// second on; a capture gets that second too, to show what it needs.
const MOVED: f64 = 0.05;
const SETTLE: Duration = Duration::from_secs(1);
/// A layer this far over its share for this long gives way.
const KEEP_TOLERANCE: f64 = 1.1;
const OVER_GRACE: Duration = Duration::from_secs(2);
/// And this far over, at once.
const DEEP_DROP: f64 = 1.5;
const DEEP_GRACE: Duration = Duration::from_millis(300);
/// What a layer takes of its share, 0.85, so it does not sit on the edge.
const HEADROOM: (u64, u64) = (17, 20);
/// Room that lasts this long gives a layer more.
const RESUME_AFTER: Duration = Duration::from_secs(4);
/// More is taken only when it is this much more, or the whole preset: each
/// change costs a key frame.
const UP_STEP: f64 = 1.2;
/// Rates are set in steps of this, and never below it.
const STEP: u64 = 50_000;
/// libwebrtc's hysteresis before a simulcast layer comes back.
const CAMERA_HYSTERESIS: f64 = 1.2;
const SCREEN_HYSTERESIS: f64 = 1.35;

/// libwebrtc's simulcast table (kSimulcastFormats) by picture height: the
/// target and minimum rate of a layer that tall, in bits per second.
const LAYER_RATES: [(u32, u64, u64); 6] = [
    (1080, 4_000_000, 800_000),
    (720, 2_500_000, 600_000),
    (540, 1_200_000, 350_000),
    (360, 500_000, 150_000),
    (270, 350_000, 150_000),
    (0, 150_000, 30_000),
];
/// The heights a camera steps through, with the rate libwebrtc wants before
/// it starts VP8 at each (its default singlecast limits). Its table ends at
/// 720 lines; 1080 extends it by the pixels to the power 0.75.
const SIZES: [(u32, u64); 6] = [
    (1080, 1_600_000),
    (720, 900_000),
    (540, 500_000),
    (360, 300_000),
    (270, 200_000),
    (180, 0),
];
/// The frame rates a screen steps through.
const FRAME_RATES: [u32; 5] = [60, 30, 15, 10, 5];

/// One layer's rates: what its preset allows and what it needs.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rates {
    full: u64,
    target: u64,
    min: u64,
}
impl Rates {
    fn of(profile: Profile) -> Self {
        let full = u64::from(profile.bitrate);
        let &(_, target, min) = LAYER_RATES
            .iter()
            .find(|(height, ..)| *height <= profile.height)
            .unwrap_or(&LAYER_RATES[LAYER_RATES.len() - 1]);
        Self {
            full,
            target: target.min(full),
            min: min.min(full),
        }
    }
}

/// A clock that runs while its condition holds.
#[derive(Clone, Copy, Debug, Default)]
struct Since(Option<Instant>);
impl Since {
    /// Whether `condition` has held for `long` by `now`.
    fn held(&mut self, condition: bool, now: Instant, long: Duration) -> bool {
        if !condition {
            self.0 = None;
            return false;
        }
        now.saturating_duration_since(*self.0.get_or_insert(now)) >= long
    }
}

/// The rate one layer's encoder is given, following the share it gets.
#[derive(Clone, Debug)]
struct Gear {
    profile: Profile,
    rate: u64,
    over: Since,
    deep: Since,
    room: Since,
}
impl Gear {
    fn new(profile: Profile) -> Self {
        Self {
            profile,
            rate: u64::from(profile.bitrate),
            over: Since::default(),
            deep: Since::default(),
            room: Since::default(),
        }
    }
    fn full(&self) -> u64 {
        u64::from(self.profile.bitrate)
    }
    /// The rate for a share, with headroom, in steps.
    fn fit(&self, share: u64) -> u64 {
        let rate = share * HEADROOM.0 / HEADROOM.1 / STEP * STEP;
        rate.max(STEP).min(self.full())
    }
    /// Starts again at the rate a share gives.
    fn place(&mut self, share: u64) {
        self.rate = self.fit(share);
        self.over = Since::default();
        self.deep = Since::default();
        self.room = Since::default();
    }
    /// Follows a share: less soon after it is over, more after lasting room.
    fn follow(&mut self, now: Instant, share: u64) {
        let (rate, share_f) = (self.rate as f64, share as f64);
        let deep = self.deep.held(rate > share_f * DEEP_DROP, now, DEEP_GRACE);
        let over = self
            .over
            .held(rate > share_f * KEEP_TOLERANCE, now, OVER_GRACE);
        let next = self.fit(share);
        let more = next > self.rate && (next as f64 >= rate * UP_STEP || next == self.full());
        if deep || over || self.room.held(more, now, RESUME_AFTER) {
            self.place(share);
        }
    }
    /// What the capture is held to at the rate given.
    fn limit(&self, source: Source) -> Limit {
        limit(source, self.profile, self.rate)
    }
}

/// What a layer of `profile` is held to at `rate`: a camera gives up size,
/// a screen frames, and both are encoded at the rate.
fn limit(source: Source, profile: Profile, rate: u64) -> Limit {
    if rate >= u64::from(profile.bitrate) {
        return Limit::default();
    }
    let max_bitrate = u32::try_from(rate).ok();
    match source {
        Source::Camera => {
            let height = SIZES
                .iter()
                .find(|(height, need)| *height <= profile.height && *need <= rate)
                .map_or(SIZES[SIZES.len() - 1].0, |(height, _)| *height);
            Limit {
                max_height: (height < profile.height).then_some(height),
                max_bitrate,
                ..Limit::default()
            }
        }
        Source::Screen => {
            let fair = u64::from(profile.fps) * rate / u64::from(profile.bitrate).max(1);
            let fps = FRAME_RATES
                .iter()
                .copied()
                .find(|f| u64::from(*f) <= fair)
                .unwrap_or(FRAME_RATES[FRAME_RATES.len() - 1])
                .min(profile.fps);
            Limit {
                max_fps: (fps < profile.fps).then_some(fps),
                max_bitrate,
                ..Limit::default()
            }
        }
    }
}

/// One capture that sends, and what its layers are held to.
#[derive(Debug)]
struct Sender {
    id: usize,
    plan: Plan,
    since: Instant,
    main: Gear,
    thumb: Option<Gear>,
    /// Main is sent; it is only ever off beside a thumb.
    main_on: bool,
    short: Since,
    far_short: Since,
    fits: Since,
    /// What each layer was last held to: main, then thumb.
    held: [Limit; 2],
}
impl Sender {
    fn new(id: usize, plan: &Plan, now: Instant) -> Self {
        Self {
            id,
            plan: plan.clone(),
            since: now,
            main: Gear::new(plan.main),
            thumb: plan.thumb.map(Gear::new),
            main_on: true,
            short: Since::default(),
            far_short: Since::default(),
            fits: Since::default(),
            held: [Limit::default(); 2],
        }
    }
    /// The most the sender could use: every layer at its preset.
    fn full(&self) -> u64 {
        self.main.full() + self.thumb.as_ref().map_or(0, Gear::full)
    }
    /// Follows a share of the uplink; the layers whose limit changed.
    fn follow(&mut self, source: Source, now: Instant, share: u64) -> Vec<(Layer, Limit)> {
        if now.saturating_duration_since(self.since) >= SETTLE {
            match &mut self.thumb {
                // One layer gives up size or frames, and is never off.
                None => self.main.follow(now, share),
                // The thumb first, at its preset; main from what is left.
                Some(thumb) => {
                    let left = share.saturating_sub(thumb.full());
                    thumb.follow(now, share.min(thumb.full()));
                    let main = Rates::of(self.plan.main);
                    if self.main_on {
                        let short = self.short.held(left < main.min, now, OVER_GRACE);
                        let far = self.far_short.held(
                            left as f64 * DEEP_DROP < main.min as f64,
                            now,
                            DEEP_GRACE,
                        );
                        if short || far {
                            self.main_on = false;
                            self.short = Since::default();
                            self.far_short = Since::default();
                        } else {
                            self.main.follow(now, left);
                        }
                    } else {
                        let hysteresis = match source {
                            Source::Camera => CAMERA_HYSTERESIS,
                            Source::Screen => SCREEN_HYSTERESIS,
                        };
                        let back = (main.min as f64 * hysteresis).min(main.target as f64);
                        if self.fits.held(left as f64 >= back, now, RESUME_AFTER) {
                            self.main_on = true;
                            self.fits = Since::default();
                            self.main.place(left);
                        }
                    }
                }
            }
        }
        let main = if self.main_on {
            self.main.limit(source)
        } else {
            Limit {
                paused: true,
                ..self.held[0]
            }
        };
        let mut changes = Vec::new();
        if main != self.held[0] {
            self.held[0] = main;
            changes.push((Layer::Main, main));
        }
        if let Some(thumb) = self.thumb.as_ref().map(|t| t.limit(source))
            && thumb != self.held[1]
        {
            self.held[1] = thumb;
            changes.push((Layer::Thumb, thumb));
        }
        changes
    }
}

/// Shares `available` among senders that can each use at most `caps`,
/// evenly, the share one cannot use going to the others.
fn shares(available: u64, caps: &[u64]) -> Vec<u64> {
    let mut given = vec![0; caps.len()];
    let mut open: Vec<usize> = (0..caps.len()).filter(|i| caps[*i] > 0).collect();
    let mut left = available;
    while !open.is_empty() {
        let each = left / open.len() as u64;
        let mut next = Vec::new();
        for &i in &open {
            let take = each.min(caps[i] - given[i]);
            given[i] += take;
            left -= take;
            if given[i] < caps[i] {
                next.push(i);
            }
        }
        if next.len() == open.len() {
            break;
        }
        open = next;
    }
    given
}

/// A capture that sends: an id that changes with each new capture, and what
/// it sends.
pub struct Sending<'a> {
    pub id: usize,
    pub plan: &'a Plan,
}

/// Turns the uplink's estimates into limits for the layers sent.
#[derive(Debug, Default)]
pub struct Allocator {
    /// The latest estimate, in bits per second.
    estimate: Option<u64>,
    /// When the estimate first moved off the first guess.
    moved: Option<Instant>,
    /// str0m cannot probe: the estimate stands still, and so do the layers.
    stale: bool,
    senders: [Option<Sender>; 2],
    /// What str0m was last asked to probe toward.
    asked: Option<(u64, u64)>,
}
impl Allocator {
    /// A new estimate from str0m.
    pub fn estimate(&mut self, now: Instant, bps: u64, can_probe: bool) {
        self.stale = !can_probe;
        let first = INITIAL_ESTIMATE as f64;
        if self.moved.is_none() && (bps as f64 - first).abs() > first * MOVED {
            self.moved = Some(now);
        }
        self.estimate = Some(bps);
    }

    /// The estimate, once it is measured and while it moves.
    fn measured(&self, now: Instant) -> Option<u64> {
        let moved = self.moved?;
        if self.stale || now.saturating_duration_since(moved) < SETTLE {
            return None;
        }
        self.estimate
    }

    fn audio(&self) -> u64 {
        VOICE
            + if self.senders[1].is_some() {
                SHARED_SOUND
            } else {
                0
            }
    }

    /// What each layer of the camera (first) and the screen is held to now:
    /// only the limits that changed since the last call. A capture with a
    /// new id or plan starts unlimited, and is told again.
    pub fn update(
        &mut self,
        now: Instant,
        sending: [Option<Sending>; 2],
    ) -> Vec<(Source, Layer, Limit)> {
        for (slot, sending) in self.senders.iter_mut().zip(&sending) {
            match sending {
                None => *slot = None,
                Some(s)
                    if slot
                        .as_ref()
                        .is_none_or(|x| x.id != s.id || x.plan != *s.plan) =>
                {
                    *slot = Some(Sender::new(s.id, s.plan, now))
                }
                Some(_) => {}
            }
        }
        let Some(estimate) = self.measured(now) else {
            return Vec::new();
        };
        // A sender can use its presets with their headroom, no more.
        let caps: Vec<u64> = self
            .senders
            .iter()
            .map(|s| {
                s.as_ref()
                    .map_or(0, |s| (s.full() * HEADROOM.1).div_ceil(HEADROOM.0))
            })
            .collect();
        let shares = shares(estimate.saturating_sub(self.audio()), &caps);
        let mut changes = Vec::new();
        for ((source, sender), share) in [Source::Camera, Source::Screen]
            .into_iter()
            .zip(&mut self.senders)
            .zip(shares)
        {
            if let Some(sender) = sender {
                let follow = sender.follow(source, now, share);
                changes.extend(
                    follow
                        .into_iter()
                        .map(|(layer, limit)| (source, layer, limit)),
                );
            }
        }
        changes
    }

    /// What str0m is to probe toward, when that changed, as (minimum,
    /// desired): every layer at its preset and the sound beside it, as the
    /// media server asks for what its receivers want, and no padding.
    pub fn probe(&mut self) -> Option<(u64, u64)> {
        let full: u64 = self.senders.iter().flatten().map(Sender::full).sum();
        let desired = if full == 0 { 0 } else { full + self.audio() };
        let rates = (0, desired);
        (self.asked != Some(rates)).then(|| {
            self.asked = Some(rates);
            rates
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::video::profile;

    fn plan(source: Source, simulcast: bool) -> Plan {
        Plan {
            main: profile::preset(source, 0),
            thumb: simulcast.then(|| profile::thumb(source)),
            codec: profile::codec(source, false),
        }
    }

    /// The allocator ticked every 20 ms through steps of a held estimate,
    /// with every limit it set and when.
    struct Run {
        allocator: Allocator,
        start: Instant,
        at: Duration,
        plans: [Option<Plan>; 2],
        ids: [usize; 2],
        limits: Vec<(Duration, Source, Layer, Limit)>,
    }
    impl Run {
        fn new(camera: Option<Plan>, screen: Option<Plan>) -> Self {
            Self {
                allocator: Allocator::default(),
                start: Instant::now(),
                at: Duration::ZERO,
                plans: [camera, screen],
                ids: [1, 2],
                limits: Vec::new(),
            }
        }
        fn now(&self) -> Instant {
            self.start + self.at
        }
        fn hold(&mut self, seconds: f64, estimate: u64) -> &mut Self {
            let until = self.at + Duration::from_secs_f64(seconds);
            while self.at < until {
                let now = self.now();
                self.allocator.estimate(now, estimate, true);
                let [camera, screen] = &self.plans;
                let sending = [
                    camera.as_ref().map(|plan| Sending {
                        id: self.ids[0],
                        plan,
                    }),
                    screen.as_ref().map(|plan| Sending {
                        id: self.ids[1],
                        plan,
                    }),
                ];
                for (source, layer, limit) in self.allocator.update(now, sending) {
                    self.limits.push((self.at, source, layer, limit));
                }
                self.at += Duration::from_millis(20);
            }
            self
        }
        /// A layer's last limit; unlimited when none was set.
        fn last(&self, source: Source, layer: Layer) -> Limit {
            self.limits
                .iter()
                .rev()
                .find(|(_, s, l, _)| *s == source && *l == layer)
                .map_or(Limit::default(), |(.., limit)| *limit)
        }
        fn changes(&self, source: Source, layer: Layer) -> usize {
            self.limits
                .iter()
                .filter(|(_, s, l, _)| *s == source && *l == layer)
                .count()
        }
    }

    #[test]
    fn nothing_is_limited_before_the_estimate_is_measured() {
        let mut run = Run::new(Some(plan(Source::Camera, true)), None);
        // The first guess measures nothing, however long it stands.
        run.hold(10.0, INITIAL_ESTIMATE);
        assert!(run.limits.is_empty());
        // A measured estimate counts a second after it moved.
        run.hold(0.9, 100_000);
        assert!(run.limits.is_empty());
        run.hold(3.0, 100_000);
        assert!(run.last(Source::Camera, Layer::Main).paused);
        // The thumb goes down to the lowest rate and keeps its size.
        assert_eq!(
            run.last(Source::Camera, Layer::Thumb),
            Limit {
                max_bitrate: Some(50_000),
                ..Limit::default()
            }
        );
    }

    #[test]
    fn a_camera_pauses_main_on_a_low_estimate_and_brings_it_back() {
        let mut run = Run::new(Some(plan(Source::Camera, true)), None);
        run.hold(3.0, 5_000_000);
        assert!(run.limits.is_empty(), "a wide uplink keeps both presets");
        // 400 kbps less the voice and the thumb's 200 leaves 136, far short
        // of main's 600 minimum: main goes within 300 ms.
        run.hold(0.28, 400_000);
        assert!(!run.last(Source::Camera, Layer::Main).paused);
        run.hold(0.1, 400_000);
        assert!(run.last(Source::Camera, Layer::Main).paused);
        assert_eq!(run.last(Source::Camera, Layer::Thumb), Limit::default());
        // 900 kbps leaves 636: over the minimum but short of 1.2 times it,
        // so main stays off however long.
        run.hold(20.0, 900_000);
        assert!(run.last(Source::Camera, Layer::Main).paused);
        // 1 Mbps leaves 736: main comes back after four seconds, at what
        // fits, in a smaller picture.
        run.hold(3.9, 1_000_000);
        assert!(run.last(Source::Camera, Layer::Main).paused);
        run.hold(0.2, 1_000_000);
        assert_eq!(
            run.last(Source::Camera, Layer::Main),
            Limit {
                paused: false,
                max_height: Some(540),
                max_fps: None,
                max_bitrate: Some(600_000),
            }
        );
        // A wide uplink brings the whole preset back in one step.
        let changes = run.changes(Source::Camera, Layer::Main);
        run.hold(5.0, 5_000_000);
        assert_eq!(run.last(Source::Camera, Layer::Main), Limit::default());
        assert_eq!(run.changes(Source::Camera, Layer::Main), changes + 1);
    }

    #[test]
    fn main_that_only_just_fits_stays_and_does_not_flap() {
        let mut run = Run::new(Some(plan(Source::Camera, true)), None);
        run.hold(3.0, 5_000_000);
        // 900 kbps leaves 636 for main: on, at 500 kbps and 540 lines.
        run.hold(3.0, 900_000);
        let main = run.last(Source::Camera, Layer::Main);
        assert!(!main.paused);
        assert_eq!(main.max_bitrate, Some(500_000));
        assert_eq!(main.max_height, Some(540));
        let changes = run.changes(Source::Camera, Layer::Main);
        // The estimate wobbles around it by 5 % either way: nothing moves.
        for _ in 0..30 {
            run.hold(0.5, 860_000).hold(0.5, 950_000);
        }
        assert_eq!(run.changes(Source::Camera, Layer::Main), changes);
    }

    #[test]
    fn a_passing_dip_changes_nothing() {
        let mut run = Run::new(Some(plan(Source::Camera, true)), None);
        run.hold(3.0, 5_000_000);
        // A deep one shorter than 300 ms, a shallow one shorter than 2 s.
        run.hold(0.2, 300_000).hold(5.0, 5_000_000);
        run.hold(1.5, 1_400_000).hold(5.0, 5_000_000);
        assert!(run.limits.is_empty(), "{:?}", run.limits);
    }

    #[test]
    fn one_layer_gives_up_size_and_is_never_paused() {
        let mut run = Run::new(Some(plan(Source::Camera, false)), None);
        run.hold(3.0, 5_000_000);
        run.hold(3.0, 200_000);
        let main = run.last(Source::Camera, Layer::Main);
        assert!(!main.paused);
        assert_eq!(
            (main.max_bitrate, main.max_height),
            (Some(100_000), Some(180))
        );
        assert_eq!(run.changes(Source::Camera, Layer::Thumb), 0);
        // Room gives more after four seconds of it.
        run.hold(4.5, 700_000);
        let main = run.last(Source::Camera, Layer::Main);
        assert_eq!(
            (main.max_bitrate, main.max_height),
            (Some(500_000), Some(540))
        );
        run.hold(4.5, 5_000_000);
        assert_eq!(run.last(Source::Camera, Layer::Main), Limit::default());
    }

    #[test]
    fn a_screen_keeps_its_size_and_drops_frames() {
        let mut run = Run::new(None, Some(plan(Source::Screen, false)));
        run.hold(3.0, 10_000_000);
        assert!(run.limits.is_empty());
        // 1.5 Mbps less both sounds leaves 1.308: 1.1 of the 2.5 preset,
        // 13 frames of its 30, so 10, at the full height.
        run.hold(3.0, 1_500_000);
        assert_eq!(
            run.last(Source::Screen, Layer::Main),
            Limit {
                paused: false,
                max_height: None,
                max_fps: Some(10),
                max_bitrate: Some(1_100_000),
            }
        );
    }

    #[test]
    fn a_screen_beside_a_camera_shares_the_uplink() {
        let camera = plan(Source::Camera, true);
        let mut run = Run::new(Some(camera), Some(plan(Source::Screen, true)));
        run.hold(3.0, 20_000_000);
        assert!(run.limits.is_empty());
        // 2.6 Mbps less both sounds is 1.204 each. The camera keeps main at
        // a lower rate; the screen's main needs 800 beside its 500 thumb
        // and gives way.
        run.hold(3.0, 2_600_000);
        let camera = run.last(Source::Camera, Layer::Main);
        assert!(!camera.paused);
        assert_eq!(camera.max_bitrate, Some(850_000));
        assert!(run.last(Source::Screen, Layer::Main).paused);
        assert_eq!(run.last(Source::Screen, Layer::Thumb), Limit::default());
    }

    #[test]
    fn a_stale_estimate_holds_every_layer() {
        let mut run = Run::new(Some(plan(Source::Camera, true)), None);
        run.hold(3.0, 5_000_000);
        let now = run.now();
        run.allocator.estimate(now, 100_000, false);
        let plan = run.plans[0].clone().unwrap();
        for n in 0..500 {
            let now = now + Duration::from_millis(20 * n);
            let sending = [Some(Sending { id: 1, plan: &plan }), None];
            assert!(run.allocator.update(now, sending).is_empty());
        }
    }

    #[test]
    fn a_new_capture_starts_unlimited_and_is_told_again() {
        let mut run = Run::new(Some(plan(Source::Camera, true)), None);
        run.hold(3.0, 5_000_000).hold(3.0, 400_000);
        assert!(run.last(Source::Camera, Layer::Main).paused);
        let changes = run.changes(Source::Camera, Layer::Main);
        // Another capture with the same plan is held again once it has had
        // its second.
        run.ids[0] = 7;
        run.hold(1.0, 400_000);
        assert_eq!(run.changes(Source::Camera, Layer::Main), changes);
        run.hold(0.4, 400_000);
        assert!(run.last(Source::Camera, Layer::Main).paused);
        assert_eq!(run.changes(Source::Camera, Layer::Main), changes + 1);
    }

    #[test]
    fn str0m_probes_toward_every_layer_at_its_preset() {
        let mut allocator = Allocator::default();
        let now = Instant::now();
        assert_eq!(allocator.probe(), Some((0, 0)));
        assert_eq!(allocator.probe(), None);
        let camera = plan(Source::Camera, true);
        allocator.update(
            now,
            [
                Some(Sending {
                    id: 1,
                    plan: &camera,
                }),
                None,
            ],
        );
        assert_eq!(allocator.probe(), Some((0, 1_500_000 + 200_000 + VOICE)));
        let screen = plan(Source::Screen, false);
        let both = [
            Some(Sending {
                id: 1,
                plan: &camera,
            }),
            Some(Sending {
                id: 2,
                plan: &screen,
            }),
        ];
        allocator.update(now, both);
        let desired = 1_700_000 + 2_500_000 + VOICE + SHARED_SOUND;
        assert_eq!(allocator.probe(), Some((0, desired)));
        assert_eq!(allocator.probe(), None);
    }

    #[test]
    fn shares_are_even_and_what_one_cannot_use_goes_to_the_other() {
        assert_eq!(shares(1_000, &[2_000, 2_000]), [500, 500]);
        assert_eq!(shares(1_000, &[200, 2_000]), [200, 800]);
        assert_eq!(shares(1_000, &[0, 2_000]), [0, 1_000]);
        assert_eq!(shares(5_000, &[200, 2_000]), [200, 2_000]);
        assert_eq!(shares(0, &[200, 2_000]), [0, 0]);
    }

    #[test]
    fn layer_rates_follow_libwebrtc_capped_at_the_preset() {
        // Balanced camera: 720 lines, capped at its 1.5 Mbps.
        let main = Rates::of(profile::preset(Source::Camera, 0));
        let rates = |full, target, min| Rates { full, target, min };
        assert_eq!(main, rates(1_500_000, 1_500_000, 600_000));
        assert_eq!(
            Rates::of(profile::thumb(Source::Camera)),
            rates(200_000, 150_000, 30_000)
        );
        // Economy, 480 lines, takes the 360 row; the screen's low layer
        // is capped at its own 500 kbps.
        assert_eq!(Rates::of(profile::preset(Source::Camera, 1)).min, 150_000);
        assert_eq!(
            Rates::of(profile::thumb(Source::Screen)),
            rates(500_000, 500_000, 500_000)
        );
    }
}
