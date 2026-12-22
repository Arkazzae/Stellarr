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
//! or 300 ms far over it, and takes more after four seconds of room, longer
//! each time that turns out not to last. Every change restarts an encoder,
//! so a passing dip changes nothing.
//!
//! str0m measures the uplink by what gets through and by probing, both of
//! which need help here:
//! - it goes on from the last estimate when a camera is turned on, however
//!   old. So it starts afresh with the first capture, from Chrome's first
//!   guess, and has found the uplink before the first picture is encoded;
//! - its measure of what gets through takes seconds to follow a jump from a
//!   voice to pictures, and any wait on the way then cuts the estimate to
//!   what the voice alone was. So it is told to measure afresh at a jump,
//!   from the estimate it had;
//! - it probes toward the rate asked for whatever the uplink, and a burst at
//!   twice a camera's presets holds up the voice on a weak one. So it is
//!   asked for no more than twice what it has found. And a new start is not
//!   asked to probe at all while its estimate carries every layer: the burst
//!   goes beyond what an uplink with room to spare carries, and str0m took
//!   the queue for the uplink's end and halved the estimate.
use super::Source;
use super::capture::{Layer, Limit, Plan};
use super::profile::Profile;
use crate::voice::audio::SHARED_RATE;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// What the uplink is taken to carry before str0m has measured it, Chrome's
/// first guess.
pub const INITIAL_ESTIMATE: u64 = 300_000;
/// Left beside the voice's own rate for what carries its packets, and the
/// same for a shared screen's sound while one goes out: it takes its rate
/// whatever the link, as Chrome's does.
const CARRIAGE: u64 = 12_000;
const SHARED_SOUND: u64 = SHARED_RATE as u64 + CARRIAGE;
/// The first guess counts as measured when no probe has moved it in this
/// long.
const UNMOVED: Duration = Duration::from_secs(1);
/// A layer this far over its share for this long gives way.
const KEEP_TOLERANCE: f64 = 1.1;
const OVER_GRACE: Duration = Duration::from_secs(2);
/// And this far over, at once.
const DEEP_DROP: f64 = 1.5;
const DEEP_GRACE: Duration = Duration::from_millis(300);
/// What a layer takes of its share, 0.85, so it does not sit on the edge.
const HEADROOM: (u64, u64) = (17, 20);
/// Room that lasts this long gives a layer more; twice as long each time a
/// layer has to give it up again within the window.
const RESUME_AFTER: Duration = Duration::from_secs(4);
const RESUME_AFTER_MAX: Duration = Duration::from_secs(64);
const FLAP_WINDOW: Duration = Duration::from_secs(30);
/// While a capture opens the probes are still finding the uplink: more is
/// taken sooner.
const OPENING: Duration = Duration::from_secs(3);
const RESUME_OPENING: Duration = Duration::from_millis(500);
/// The least picture there is no more than doubles its rate at once, and goes
/// on after this long. The media server knows a viewer's link by what it sends
/// there, and holds back a picture that grows faster: this one has no smaller
/// one to stand in for it.
const STEP_ON: Duration = Duration::from_secs(2);
/// More is taken only when it is this much more, or the whole preset: each
/// change costs a key frame.
const UP_STEP: f64 = 1.2;
/// Rates are set in steps of this, and never below it.
const STEP: u64 = 50_000;
/// libwebrtc's hysteresis before a simulcast layer comes back.
const CAMERA_HYSTERESIS: f64 = 1.2;
const SCREEN_HYSTERESIS: f64 = 1.35;
/// Sending this many times what was sent the second before is a jump, which
/// str0m measures afresh, unless it just started to.
const JUMP: u64 = 5;
const JUMP_OVER: u64 = 2;
const BURST: Duration = Duration::from_millis(300);
const BEFORE: Duration = Duration::from_secs(1);
const AFRESH: Duration = Duration::from_millis(300);
/// A layer that falls to this part of its rate, one in so many, leaves a
/// queue of the pictures before that is long at its new rate.
const CLEAR_UNDER: u64 = 2;
/// How long it then only measures, before it probes for more: its first
/// measure takes half a second.
const QUIET: Duration = Duration::from_millis(600);
/// While a layer is held it is asked to probe this often, twice as long
/// each time that gives no layer more. By itself it probes in the pauses of
/// a sender that uses little of its estimate, and hardly otherwise. And it
/// stops for good when loss passes without moving the estimate: one that
/// stood still since the last look starts again.
const LOOK: Duration = Duration::from_secs(5);
const LOOK_MAX: Duration = Duration::from_secs(60);
/// And this soon after a look that found more, which may not be all: a probe
/// goes to twice the estimate at most.
const LOOK_ON: Duration = Duration::from_secs(1);
/// An estimate that falls under this part of what it was is doubted this
/// long: str0m takes it from what gets through, which is little when little
/// is sent, and a key frame's burst sets it off. The fall is believed when
/// the round trip shows a queue, or when it is one more within the rest.
const FALL: f64 = 0.66;
const DOUBT: Duration = Duration::from_millis(500);
const DOUBT_REST: Duration = Duration::from_secs(5);
/// A round trip this much over its least is a queue; one this near to it is
/// none.
const QUEUE: Duration = Duration::from_millis(60);
const NO_QUEUE: Duration = Duration::from_millis(25);
const ROUND_TRIPS: Duration = Duration::from_secs(30);
/// As much loss is believed too: a link may drop instead of queueing.
const LOSS: f32 = 0.2;
/// What is asked for follows the estimate in steps this wide: each rise is
/// a probe.
const ASK_STEP: f64 = 1.5;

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

/// How long room has to last before more is taken: longer each time what
/// was taken has to be given up again soon after.
#[derive(Clone, Copy, Debug)]
struct Patience {
    room: Since,
    wait: Duration,
    taken: Option<Instant>,
}
impl Default for Patience {
    fn default() -> Self {
        Self {
            room: Since::default(),
            wait: RESUME_AFTER,
            taken: None,
        }
    }
}
impl Patience {
    /// Whether to take more, there being `room` or not. An opening capture
    /// waits less.
    fn take(&mut self, room: bool, now: Instant, opening: bool) -> bool {
        let wait = if opening { RESUME_OPENING } else { self.wait };
        if self
            .taken
            .is_some_and(|at| now.saturating_duration_since(at) >= FLAP_WINDOW)
        {
            (self.taken, self.wait) = (None, RESUME_AFTER);
        }
        let take = self.room.held(room, now, wait);
        if take {
            self.room = Since::default();
            self.taken = (!opening).then_some(now);
        }
        take
    }
    /// What was taken is given up.
    fn give_up(&mut self) {
        self.room = Since::default();
        if self.taken.take().is_some() {
            self.wait = (self.wait * 2).min(RESUME_AFTER_MAX)
        }
    }
}

/// The rate one layer's encoder is given, following the share it gets.
#[derive(Clone, Debug)]
struct Gear {
    profile: Profile,
    rate: u64,
    over: Since,
    deep: Since,
    more: Patience,
}
impl Gear {
    fn new(profile: Profile) -> Self {
        Self {
            profile,
            rate: u64::from(profile.bitrate),
            over: Since::default(),
            deep: Since::default(),
            more: Patience::default(),
        }
    }
    fn full(&self) -> u64 {
        u64::from(self.profile.bitrate)
    }
    /// Encodes another profile, at the rate it was held to if it was.
    fn retune(&mut self, profile: Profile) {
        let held = self.rate < self.full();
        self.profile = profile;
        self.rate = if held {
            self.rate.min(self.full())
        } else {
            self.full()
        };
    }
    /// The rate for a share, with headroom, in steps.
    fn fit(&self, share: u64) -> u64 {
        let rate = share * HEADROOM.0 / HEADROOM.1 / STEP * STEP;
        rate.max(STEP).min(self.full())
    }
    /// Goes to the rate a share gives.
    fn place(&mut self, share: u64) {
        self.rate = self.fit(share);
        self.over = Since::default();
        self.deep = Since::default();
        self.more.room = Since::default();
    }
    /// Follows a share: less soon after it is over, more after lasting room.
    /// The `least` layer goes there in steps.
    fn follow(&mut self, now: Instant, share: u64, opening: bool, grace: Duration, least: bool) {
        let (rate, share_f) = (self.rate as f64, share as f64);
        let deep = self.deep.held(rate > share_f * DEEP_DROP, now, grace);
        let over = self
            .over
            .held(rate > share_f * KEEP_TOLERANCE, now, OVER_GRACE);
        let next = self.fit(share);
        if (deep || over) && next < self.rate {
            self.more.give_up();
            self.place(share);
            return;
        }
        let more = next > self.rate && (next as f64 >= rate * UP_STEP || next == self.full());
        if self.more.take(more, now, opening) {
            let most = self.rate * 2;
            self.place(share);
            if least && !opening && self.rate > most {
                // The rest soon after.
                self.rate = most;
                self.more.room.0 = now.checked_sub(self.more.wait - STEP_ON);
            }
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
    /// When it was first given a share.
    since: Option<Instant>,
    main: Gear,
    thumb: Option<Gear>,
    /// Main is sent; it is only ever off beside a thumb.
    main_on: bool,
    short: Since,
    far_short: Since,
    back: Patience,
    /// What each layer was last held to: main, then thumb.
    held: [Limit; 2],
}
impl Sender {
    fn new(id: usize, plan: &Plan) -> Self {
        Self {
            id,
            plan: plan.clone(),
            since: None,
            main: Gear::new(plan.main),
            thumb: plan.thumb.map(Gear::new),
            main_on: true,
            short: Since::default(),
            far_short: Since::default(),
            back: Patience::default(),
            held: [Limit::default(); 2],
        }
    }
    /// The same capture sends by another plan. The uplink is as it was, so
    /// a layer that was held stays held; one at its preset takes the new.
    fn replan(&mut self, plan: &Plan) {
        self.plan = plan.clone();
        self.main.retune(plan.main);
        match (&mut self.thumb, plan.thumb) {
            (Some(thumb), Some(profile)) => thumb.retune(profile),
            (thumb, Some(profile)) => *thumb = Some(Gear::new(profile)),
            // The one layer left is never off: it goes on at the thumb's rate.
            (thumb, None) => {
                if let Some(thumb) = thumb.take()
                    && !self.main_on
                {
                    self.main.rate = thumb.rate.min(self.main.full());
                    self.main_on = true;
                }
            }
        }
    }
    /// The most the sender could use: every layer at its preset.
    fn full(&self) -> u64 {
        self.main.full() + self.thumb.as_ref().map_or(0, Gear::full)
    }
    /// What it sends now.
    fn rate(&self) -> u64 {
        let main = if self.main_on { self.main.rate } else { 0 };
        main + self.thumb.as_ref().map_or(0, |thumb| thumb.rate)
    }
    /// Follows a share of the uplink. The first is taken as it is: the
    /// encoders have hardly started.
    fn follow(&mut self, source: Source, now: Instant, share: u64, grace: Duration) {
        let first = self.since.is_none();
        let since = *self.since.get_or_insert(now);
        let opening = now.saturating_duration_since(since) < OPENING;
        let Some(thumb) = &mut self.thumb else {
            // One layer gives up size or frames, and is never off.
            if first {
                self.main.place(share)
            } else {
                self.main.follow(now, share, opening, grace, true)
            }
            return;
        };
        // The thumb first, at its preset; main from what is left.
        let left = share.saturating_sub(thumb.full());
        let main = Rates::of(self.plan.main);
        if first {
            thumb.place(share);
            self.main.place(left);
            self.main_on = left >= main.min;
            return;
        }
        thumb.follow(now, share, opening, grace, true);
        if self.main_on {
            let short = self.short.held(left < main.min, now, OVER_GRACE);
            let far = (left as f64) * DEEP_DROP < main.min as f64;
            let far = self.far_short.held(far, now, grace);
            if short || far {
                self.main_on = false;
                self.short = Since::default();
                self.far_short = Since::default();
                self.back.give_up();
            } else {
                self.main.follow(now, left, opening, grace, false);
            }
        } else {
            let hysteresis = match source {
                Source::Camera => CAMERA_HYSTERESIS,
                Source::Screen => SCREEN_HYSTERESIS,
            };
            let needs = (main.min as f64 * hysteresis).min(main.target as f64);
            if self.back.take(left as f64 >= needs, now, opening) {
                self.main_on = true;
                self.main.place(left);
            }
        }
    }
    /// The layers whose limit changed since they were last told.
    fn changes(&mut self, source: Source) -> Vec<Change> {
        let mut changes = Vec::new();
        let mut hold = |held: &mut Limit, layer, gear: &Gear, on: bool| {
            let limit = if on {
                gear.limit(source)
            } else {
                Limit {
                    paused: true,
                    ..*held
                }
            };
            if limit == *held {
                return;
            }
            let rate = |l: &Limit| l.max_bitrate.map_or(gear.full(), u64::from);
            changes.push(Change {
                source,
                layer,
                limit,
                clear: limit.paused || rate(&limit) * CLEAR_UNDER <= rate(held),
            });
            *held = limit;
        };
        let [main, thumb] = &mut self.held;
        hold(main, Layer::Main, &self.main, self.main_on);
        if let Some(gear) = &self.thumb {
            hold(thumb, Layer::Thumb, gear, true)
        }
        changes
    }
}

/// What one layer is held to from now on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub source: Source,
    pub layer: Layer,
    pub limit: Limit,
    /// What it still has queued is not to be sent: it would hold up the
    /// rest, and a key frame replaces it.
    pub clear: bool,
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
    /// The system's sound goes out beside it.
    pub sound: bool,
}

/// What str0m's estimator is told.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    /// To forget what it measured and start from this rate.
    Restart(u64),
    /// To probe toward this rate, or not at all at 0.
    Desire(u64),
}

/// The next look for a held layer.
#[derive(Clone, Copy, Debug)]
struct Look {
    at: Instant,
    /// How long it was waited for; the one after waits twice as long.
    wait: Duration,
    /// What was sent, and the estimate, at the look before.
    sent: u64,
    found: u64,
}

/// Turns the uplink's estimates into limits for the layers sent.
#[derive(Debug, Default)]
pub struct Allocator {
    /// The latest estimate, in bits per second, once the uplink is measured.
    estimate: Option<u64>,
    /// When it last was another.
    moved: Option<Instant>,
    /// str0m can probe; while it cannot the estimate stands still, and so
    /// do the layers.
    ready: bool,
    /// Since when the uplink is measured for the captures that send.
    opened: Option<Instant>,
    senders: [Option<Sender>; 2],
    /// The most the voice sends now, and whether a screen's sound goes out.
    voice: u64,
    shared: bool,
    /// What str0m was last asked to probe toward.
    asked: u64,
    /// When it was last told to measure afresh, and until when it is not to
    /// probe.
    restarted: Option<Instant>,
    quiet: Option<Instant>,
    /// Bytes of pictures sent in the last while.
    sent: VecDeque<(Instant, usize)>,
    /// A fall not believed yet: since when, and the estimate before it.
    doubt: Option<(Instant, u64)>,
    /// The last fall that was not believed.
    doubted: Option<Instant>,
    /// A fall just believed: what is far over its share goes at once.
    believed: bool,
    /// The rate str0m is to start again from.
    restart: Option<u64>,
    look: Option<Look>,
    round_trips: VecDeque<(Instant, Duration)>,
}
impl Allocator {
    /// A new connection, whose uplink is yet to be measured. The captures
    /// go on into it, held as they were until then.
    pub fn renew(&mut self) {
        *self = Self {
            senders: std::mem::take(&mut self.senders),
            voice: self.voice,
            shared: self.shared,
            ..Self::default()
        };
        for sender in self.senders.iter_mut().flatten() {
            sender.since = None
        }
    }

    /// The most the voice sends from now on: that much is not the pictures'.
    pub fn voice(&mut self, rate: u64) {
        self.voice = rate
    }

    /// Whether str0m can measure the uplink.
    pub fn ready(&mut self, can_probe: bool) {
        self.ready = can_probe
    }

    /// The latest estimate from str0m, with the round trip and the part of
    /// packets lost.
    pub fn estimate(&mut self, now: Instant, bps: u64, rtt: Option<Duration>, loss: f32) {
        let Some(opened) = self.opened else { return };
        self.round_trips.extend(rtt.map(|rtt| (now, rtt)));
        while self
            .round_trips
            .front()
            .is_some_and(|r| now.saturating_duration_since(r.0) > ROUND_TRIPS)
        {
            self.round_trips.pop_front();
        }
        let least = self.round_trips.iter().map(|r| r.1).min();
        let queue = rtt
            .unwrap_or_default()
            .saturating_sub(least.unwrap_or_default());
        let last = match self.estimate {
            Some(last) => last,
            None if bps == INITIAL_ESTIMATE && now.saturating_duration_since(opened) < UNMOVED => {
                return;
            }
            None => bps,
        };
        if self.estimate != Some(bps) {
            (self.estimate, self.moved) = (Some(bps), Some(now))
        }
        let rested = self
            .doubted
            .is_none_or(|at| now.saturating_duration_since(at) >= DOUBT_REST);
        match self.doubt {
            None if (bps as f64) < last as f64 * FALL && rested => {
                self.doubt = Some((now, last));
            }
            Some((_, before)) if bps as f64 >= before as f64 * FALL => self.doubt = None,
            Some(_) if queue >= QUEUE || loss >= LOSS => {
                (self.doubt, self.believed) = (None, true);
            }
            Some((since, before)) if now.saturating_duration_since(since) >= DOUBT => {
                self.doubt = None;
                if queue <= NO_QUEUE {
                    let (part, whole) = HEADROOM;
                    self.restart = Some(before * part / whole);
                    (self.estimate, self.doubted) = (self.restart, Some(now));
                } else {
                    self.believed = true
                }
            }
            _ => {}
        }
    }

    /// Pictures of `bytes` are about to be sent. When that is a jump from
    /// what was sent before, str0m measures afresh from the rate returned.
    pub fn sending(&mut self, now: Instant, bytes: usize) -> Option<u64> {
        self.sent.push_back((now, bytes));
        while self
            .sent
            .front()
            .is_some_and(|s| now.saturating_duration_since(s.0) >= BURST + BEFORE)
        {
            self.sent.pop_front();
        }
        let (mut burst, mut before) = (0, 0);
        for (at, bytes) in &self.sent {
            if now.saturating_duration_since(*at) < BURST {
                burst += bytes
            } else {
                before += bytes
            }
        }
        let rate = |bytes: usize, over: Duration| bytes as u64 * 8_000 / over.as_millis() as u64;
        let (burst, before) = (rate(burst, BURST), rate(before, BEFORE));
        let estimate = self
            .estimate
            .filter(|_| self.ready && self.doubt.is_none())?;
        let recent = self
            .restarted
            .is_some_and(|at| now.saturating_duration_since(at) < AFRESH);
        if recent || (burst + self.audio()) * JUMP_OVER < (before + self.audio()) * JUMP {
            return None;
        }
        self.afresh(now);
        Some(estimate)
    }
    /// str0m starts again, and only measures for a while.
    fn afresh(&mut self, now: Instant) {
        (self.restarted, self.quiet, self.asked) = (Some(now), Some(now + QUIET), 0)
    }

    fn audio(&self) -> u64 {
        self.voice + CARRIAGE + if self.shared { SHARED_SOUND } else { 0 }
    }

    /// What each layer of the camera (first) and the screen is held to now:
    /// only the limits that changed since the last call. A new capture
    /// starts unlimited; one that only changed its plan stays held.
    pub fn update(&mut self, now: Instant, sending: [Option<Sending>; 2]) -> Vec<Change> {
        self.shared = sending.iter().flatten().any(|s| s.sound);
        for (slot, sending) in self.senders.iter_mut().zip(&sending) {
            match (&mut *slot, sending) {
                (_, None) => *slot = None,
                (Some(sender), Some(s)) if sender.id == s.id => {
                    if sender.plan != *s.plan {
                        sender.replan(s.plan)
                    }
                }
                (_, Some(s)) => *slot = Some(Sender::new(s.id, s.plan)),
            }
        }
        if self.senders.iter().all(Option::is_none) {
            (self.opened, self.estimate, self.doubt) = (None, None, None);
        }
        if let Some(estimate) = self.estimate.filter(|_| self.ready && self.doubt.is_none()) {
            let believed = std::mem::take(&mut self.believed);
            let grace = if believed { Duration::ZERO } else { DEEP_GRACE };
            self.share(now, estimate, grace)
        }
        [Source::Camera, Source::Screen]
            .into_iter()
            .zip(&mut self.senders)
            .filter_map(|(source, sender)| Some((source, sender.as_mut()?)))
            .flat_map(|(source, sender)| sender.changes(source))
            .collect()
    }

    /// Whether the camera's main layer is not held off.
    pub fn sends_main(&self) -> bool {
        self.senders[0].as_ref().is_none_or(|camera| camera.main_on)
    }

    /// Gives each sender its share of `estimate`, less the sound's.
    fn share(&mut self, now: Instant, estimate: u64, grace: Duration) {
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
        for ((source, sender), share) in [Source::Camera, Source::Screen]
            .into_iter()
            .zip(&mut self.senders)
            .zip(shares)
        {
            if let Some(sender) = sender {
                sender.follow(source, now, share, grace)
            }
        }
    }

    /// Whether a layer is held and it is time to probe for it.
    fn look_due(&mut self, now: Instant, full: u64) -> bool {
        let sent = self.senders.iter().flatten().map(Sender::rate).sum();
        if sent >= full {
            self.look = None;
            return false;
        }
        let found = self.estimate.unwrap_or(0);
        let Some(look) = self.look.as_mut().filter(|look| sent <= look.sent) else {
            let (at, wait) = (now + LOOK, LOOK);
            self.look = Some(Look {
                at,
                wait,
                sent,
                found,
            });
            return false;
        };
        if found as f64 > look.found as f64 * UP_STEP && look.at > now + LOOK_ON {
            (look.at, look.wait, look.found) = (now + LOOK_ON, look.wait / 2, found);
        }
        if now < look.at {
            return false;
        }
        let wait = (look.wait * 2).min(LOOK_MAX);
        *look = Look {
            at: now + wait,
            wait,
            sent,
            found,
        };
        true
    }

    /// What str0m is to be told now, if anything.
    ///
    /// It probes toward every layer at its preset and the sound beside it,
    /// as the media server asks for what its receivers want, but not beyond
    /// twice what it has found, and after a new start only once its estimate
    /// is less than all of that.
    pub fn ask(&mut self, now: Instant) -> Option<Ask> {
        let full: u64 = self.senders.iter().flatten().map(Sender::full).sum();
        if full > 0 && self.ready && self.opened.is_none() {
            (self.opened, self.restarted) = (Some(now), Some(now));
            (self.estimate, self.quiet, self.asked) = (None, None, 0);
            return Some(Ask::Restart(INITIAL_ESTIMATE));
        }
        if let Some(rate) = self.restart.take() {
            self.afresh(now);
            return Some(Ask::Restart(rate));
        }
        if self.doubt.is_some() || self.quiet.is_some_and(|until| now < until) {
            return None;
        }
        let desired = if full == 0 {
            0
        } else {
            let all = full * HEADROOM.1 / HEADROOM.0 + self.audio();
            if self.asked == 0 && self.estimate.is_some_and(|e| e >= all) {
                return None;
            }
            all.min(self.estimate.map_or(all, |e| e * 2))
        };
        let (asked, want) = (self.asked as f64, desired as f64);
        let near = want < asked * ASK_STEP && want * ASK_STEP > asked;
        let whole = desired < self.estimate.unwrap_or(0) * 2;
        let desired = if desired != self.asked && (!near || whole) {
            desired
        } else if self.look_due(now, full) {
            let still = self
                .moved
                .is_some_and(|at| now.saturating_duration_since(at) >= LOOK);
            if let Some(estimate) = self.estimate.filter(|_| still) {
                self.afresh(now);
                return Some(Ask::Restart(estimate));
            }
            // Only more than before is a reason to probe.
            self.asked + 1
        } else {
            return None;
        };
        self.asked = desired;
        Some(Ask::Desire(desired))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::video::profile;

    /// A voice of 52 kbps and what carries it.
    const VOICE: u64 = 64_000;

    fn plan(source: Source, simulcast: bool) -> Plan {
        Plan {
            main: profile::preset(source, 0),
            thumb: simulcast.then(|| profile::thumb(source)),
            codec: profile::codec(source, false),
        }
    }

    /// The allocator ticked every 20 ms through steps of a held estimate,
    /// told every 250, with everything it asked for and when.
    struct Run {
        allocator: Allocator,
        start: Instant,
        at: Duration,
        plans: [Option<Plan>; 2],
        ids: [usize; 2],
        /// The screen is shared with the system's sound.
        sound: bool,
        limits: Vec<(Duration, Change)>,
        asks: Vec<(Duration, Ask)>,
    }
    impl Run {
        fn new(camera: Option<Plan>, screen: Option<Plan>) -> Self {
            let mut allocator = Allocator::default();
            allocator.voice(VOICE - CARRIAGE);
            Self {
                allocator,
                start: Instant::now(),
                at: Duration::ZERO,
                plans: [camera, screen],
                ids: [1, 2],
                sound: true,
                limits: Vec::new(),
                asks: Vec::new(),
            }
        }
        fn camera() -> Self {
            Self::new(Some(plan(Source::Camera, true)), None)
        }
        fn now(&self) -> Instant {
            self.start + self.at
        }
        fn tick(&mut self) {
            let now = self.now();
            let mut sending = [None, None];
            for (i, sending) in sending.iter_mut().enumerate() {
                *sending = self.plans[i].as_ref().map(|plan| Sending {
                    id: self.ids[i],
                    plan,
                    sound: i == 1 && self.sound,
                })
            }
            let changes = self.allocator.update(now, sending);
            self.limits
                .extend(changes.into_iter().map(|c| (self.at, c)));
            self.asks
                .extend(self.allocator.ask(now).map(|ask| (self.at, ask)));
            self.at += Duration::from_millis(20);
        }
        fn through(&mut self, seconds: f64, estimate: u64, rtt: u64) -> &mut Self {
            let until = self.at + Duration::from_secs_f64(seconds);
            self.allocator.ready(true);
            let mut due = self.at;
            while self.at < until {
                if self.at >= due {
                    due = self.at + Duration::from_millis(250);
                    let rtt = Some(Duration::from_millis(rtt));
                    self.allocator.estimate(self.now(), estimate, rtt, 0.);
                }
                self.tick();
            }
            self
        }
        /// An estimate with nothing queued on the way.
        fn hold(&mut self, seconds: f64, estimate: u64) -> &mut Self {
            self.through(seconds, estimate, 40)
        }
        /// One with 100 ms queued: the uplink carries no more.
        fn squeeze(&mut self, seconds: f64, estimate: u64) -> &mut Self {
            self.through(seconds, estimate, 140)
        }
        fn changes(&self, source: Source, layer: Layer) -> Vec<Change> {
            let all = self.limits.iter().map(|(_, change)| *change);
            all.filter(|c| (c.source, c.layer) == (source, layer))
                .collect()
        }
        /// A layer's last limit; unlimited when none was set.
        fn last(&self, source: Source, layer: Layer) -> Limit {
            let changes = self.changes(source, layer);
            changes.last().map_or(Limit::default(), |c| c.limit)
        }
        fn main(&self) -> Limit {
            self.last(Source::Camera, Layer::Main)
        }
    }

    #[test]
    fn a_camera_starts_at_what_the_uplink_was_found_to_carry() {
        // The first guess measures nothing until a second has passed.
        let mut run = Run::camera();
        run.hold(0.9, INITIAL_ESTIMATE);
        assert!(run.limits.is_empty());
        run.hold(0.3, INITIAL_ESTIMATE);
        assert!(run.main().paused);
        assert_eq!(run.last(Source::Camera, Layer::Thumb), Limit::default());
        // An estimate that moved counts at once, up or down.
        let mut run = Run::camera();
        run.hold(0.3, 1_000_000);
        assert_eq!(
            run.main(),
            Limit {
                max_height: Some(540),
                max_bitrate: Some(600_000),
                ..Limit::default()
            }
        );
        let mut run = Run::camera();
        run.hold(0.3, 130_000);
        assert!(run.main().paused);
        // The thumb goes down to the lowest rate and keeps its size.
        assert_eq!(
            run.last(Source::Camera, Layer::Thumb).max_bitrate,
            Some(50_000)
        );
        let mut run = Run::camera();
        run.hold(5.0, 5_000_000);
        assert!(run.limits.is_empty(), "a wide uplink keeps both presets");
    }

    #[test]
    fn a_camera_pauses_main_on_a_low_estimate_and_brings_it_back() {
        let mut run = Run::camera();
        run.hold(4.0, 5_000_000);
        // 400 kbps less the voice and the thumb's 200 leaves 136, far short
        // of main's 600 minimum: main goes with the next figures, and what
        // it has queued with it.
        run.squeeze(0.24, 400_000);
        assert!(run.limits.is_empty());
        run.squeeze(0.1, 400_000);
        assert!(run.main().paused && !run.allocator.sends_main());
        assert!(run.limits.last().unwrap().1.clear);
        assert_eq!(run.last(Source::Camera, Layer::Thumb), Limit::default());
        // 900 kbps leaves 636: over the minimum but short of 1.2 times it,
        // so main stays off however long.
        run.hold(20.0, 900_000);
        assert!(run.main().paused);
        // 1 Mbps leaves 736: main comes back after four seconds, at what
        // fits, in a smaller picture.
        run.hold(3.9, 1_000_000);
        assert!(run.main().paused);
        run.hold(0.2, 1_000_000);
        let main = run.main();
        assert!(!main.paused);
        assert_eq!(
            (main.max_bitrate, main.max_height),
            (Some(600_000), Some(540))
        );
        // A wide uplink brings the whole preset back in one step.
        let changes = run.changes(Source::Camera, Layer::Main).len();
        run.hold(5.0, 5_000_000);
        assert_eq!(run.main(), Limit::default());
        assert_eq!(run.changes(Source::Camera, Layer::Main).len(), changes + 1);
    }

    #[test]
    fn main_that_keeps_having_to_go_waits_longer_each_time() {
        let mut run = Run::camera();
        run.hold(4.0, 5_000_000).squeeze(1.0, 400_000);
        run.hold(4.3, 1_000_000);
        assert!(!run.main().paused);
        run.squeeze(1.0, 400_000).hold(7.5, 1_000_000);
        assert!(run.main().paused);
        run.hold(1.0, 1_000_000);
        assert!(!run.main().paused);
    }

    #[test]
    fn main_that_only_just_fits_stays_and_does_not_flap() {
        let mut run = Run::camera();
        run.hold(4.0, 5_000_000).squeeze(3.0, 900_000);
        // 900 kbps leaves 636 for main: on, at 500 kbps and 540 lines.
        let main = run.main();
        assert!(!main.paused);
        assert_eq!(
            (main.max_bitrate, main.max_height),
            (Some(500_000), Some(540))
        );
        let changes = run.limits.len();
        // The estimate wobbles around it by 5 % either way: nothing moves.
        for _ in 0..30 {
            run.hold(0.5, 860_000).hold(0.5, 950_000);
        }
        assert_eq!(run.limits.len(), changes);
    }

    #[test]
    fn a_passing_dip_changes_nothing() {
        // A deep one that is over before it is believed, a shallow one
        // shorter than two seconds.
        for (wide, dip, long) in [(5_000_000, 300_000, 0.4), (2_100_000, 1_500_000, 1.5)] {
            let mut run = Run::camera();
            run.hold(4.0, wide).hold(long, dip).hold(5.0, wide);
            assert!(run.limits.is_empty(), "{:?}", run.limits);
            let restarts = run.asks.iter().filter(|a| matches!(a.1, Ask::Restart(_)));
            assert_eq!(restarts.count(), 1, "{:?}", run.asks);
        }
    }

    #[test]
    fn a_fall_with_nothing_queued_is_measured_again_and_then_believed() {
        let mut run = Run::camera();
        run.hold(4.0, 5_000_000).hold(0.6, 300_000);
        assert!(run.limits.is_empty());
        assert_eq!(run.asks.last().unwrap().1, Ask::Restart(4_250_000));
        // It was no slip: the same is found again.
        run.hold(1.0, 300_000);
        assert!(run.main().paused);
        // Loss is believed as a queue is.
        let mut run = Run::camera();
        run.hold(4.0, 5_000_000);
        for _ in 0..2 {
            let now = run.now();
            run.allocator.estimate(now, 300_000, None, 0.3);
            run.tick();
        }
        assert!(run.main().paused);
    }

    #[test]
    fn one_layer_gives_up_size_and_is_never_paused() {
        let mut run = Run::new(Some(plan(Source::Camera, false)), None);
        run.hold(4.0, 5_000_000).squeeze(3.0, 200_000);
        let main = run.main();
        assert!(!main.paused);
        assert_eq!(
            (main.max_bitrate, main.max_height),
            (Some(100_000), Some(180))
        );
        assert!(run.changes(Source::Camera, Layer::Thumb).is_empty());
        // Room gives more after four seconds of it, twice as much at most,
        // and the rest every two seconds after.
        for (long, rate, height) in [(4.5, 200_000, 270), (2., 400_000, 360), (2., 500_000, 540)] {
            run.hold(long, 700_000);
            let main = run.main();
            assert_eq!(
                (main.max_bitrate, main.max_height),
                (Some(rate), Some(height))
            );
        }
        run.hold(6.5, 5_000_000);
        assert_eq!(run.main(), Limit::default());
    }

    #[test]
    fn a_screen_keeps_its_size_and_drops_frames() {
        let mut run = Run::new(None, Some(plan(Source::Screen, false)));
        run.hold(4.0, 10_000_000);
        assert!(run.limits.is_empty());
        // 1.5 Mbps less both sounds leaves 1.264: 1.05 of the 2.5 preset,
        // 12 frames of its 30, so 10, at the full height.
        run.squeeze(3.0, 1_500_000);
        let held = |rate| Limit {
            paused: false,
            max_height: None,
            max_fps: Some(10),
            max_bitrate: Some(rate),
        };
        assert_eq!(run.last(Source::Screen, Layer::Main), held(1_050_000));
        // Without a sound of its own the screen has that room too.
        let mut run = Run::new(None, Some(plan(Source::Screen, false)));
        run.sound = false;
        run.hold(4.0, 10_000_000).squeeze(3.0, 1_500_000);
        assert_eq!(run.last(Source::Screen, Layer::Main), held(1_200_000));
    }

    #[test]
    fn a_screen_beside_a_camera_shares_the_uplink() {
        let camera = plan(Source::Camera, true);
        let mut run = Run::new(Some(camera), Some(plan(Source::Screen, true)));
        run.hold(4.0, 20_000_000);
        assert!(run.limits.is_empty());
        // 2.6 Mbps less both sounds is 1.182 each. The camera keeps main at
        // a lower rate; the screen's main needs 800 beside its 500 thumb
        // and gives way.
        run.squeeze(3.0, 2_600_000);
        assert!(!run.main().paused);
        assert_eq!(run.main().max_bitrate, Some(800_000));
        assert!(run.last(Source::Screen, Layer::Main).paused);
        assert_eq!(run.last(Source::Screen, Layer::Thumb), Limit::default());
    }

    #[test]
    fn a_stale_estimate_holds_every_layer() {
        let mut run = Run::camera();
        run.hold(4.0, 5_000_000);
        run.allocator.ready(false);
        let now = run.now();
        run.allocator.estimate(now, 100_000, None, 1.);
        run.allocator.estimate(now, 100_000, None, 1.);
        for _ in 0..500 {
            run.tick()
        }
        assert!(run.limits.is_empty());
    }

    #[test]
    fn a_new_capture_starts_at_what_is_known() {
        let mut run = Run::camera();
        run.hold(4.0, 5_000_000).squeeze(3.0, 400_000);
        let changes = run.limits.len();
        // Another capture with the same plan is told again, at once.
        run.ids[0] = 7;
        run.tick();
        assert_eq!(run.limits.len(), changes + 1);
        assert!(run.main().paused);
    }

    #[test]
    fn a_new_plan_keeps_what_was_held() {
        let mut run = Run::camera();
        run.hold(4.0, 5_000_000).squeeze(3.0, 400_000);
        // Encryption leaves one layer: it goes on at the thumb's rate.
        run.plans[0] = Some(plan(Source::Camera, false));
        run.tick();
        let main = run.main();
        assert!(!main.paused);
        assert_eq!(
            (main.max_bitrate, main.max_height),
            (Some(200_000), Some(270))
        );
    }

    #[test]
    fn a_new_connection_goes_on_as_held_until_it_is_measured() {
        let mut run = Run::camera();
        run.hold(4.0, 5_000_000).squeeze(1.0, 400_000);
        let changes = run.limits.len();
        run.allocator.renew();
        run.hold(0.5, INITIAL_ESTIMATE);
        assert_eq!(run.limits.len(), changes);
        let opened = |a: &&(Duration, Ask)| a.1 == Ask::Restart(INITIAL_ESTIMATE);
        assert_eq!(run.asks.iter().filter(opened).count(), 2);
        run.hold(0.1, 5_000_000);
        assert_eq!(run.main(), Limit::default());
    }

    #[test]
    fn it_probes_toward_the_presets_but_not_far_beyond_the_estimate() {
        let mut run = Run::new(None, None);
        run.hold(1.0, 5_000_000);
        assert!(run.asks.is_empty(), "a call without video asks nothing");
        let wide = 1_700_000 * 20 / 17 + VOICE;
        run.plans[0] = Some(plan(Source::Camera, true));
        run.hold(3.0, 5_000_000);
        let asks: Vec<_> = run.asks.drain(..).map(|a| a.1).collect();
        assert_eq!(asks, [Ask::Restart(INITIAL_ESTIMATE), Ask::Desire(wide)]);
        run.squeeze(1.0, 400_000);
        assert_eq!(run.asks.last().unwrap().1, Ask::Desire(800_000));
        run.hold(6.0, 5_000_000);
        assert_eq!(run.asks.last().unwrap().1, Ask::Desire(wide));
        // Both sources, then none.
        run.plans[1] = Some(plan(Source::Screen, false));
        run.hold(1.0, 20_000_000);
        let both = 4_200_000 * 20 / 17 + VOICE + SHARED_SOUND;
        assert_eq!(run.asks.last().unwrap().1, Ask::Desire(both));
        run.plans = [None, None];
        run.hold(1.0, 20_000_000);
        assert_eq!(run.asks.last().unwrap().1, Ask::Desire(0));
    }

    #[test]
    fn it_looks_for_a_held_layer_less_and_less_often() {
        let looks = |wobble: u64| {
            let mut run = Run::camera();
            run.hold(1.0, 400_000);
            run.asks.clear();
            for _ in 0..80 {
                run.hold(0.5, 400_000).hold(0.5, 400_000 + wobble);
            }
            run.asks
        };
        let asks = looks(1_000);
        let at: Vec<_> = asks.iter().map(|a| a.0.as_secs()).collect();
        assert!(
            matches!(at[..], [5 | 6, 15 | 16, 35 | 36, 75 | 76]),
            "{asks:?}"
        );
        assert!(asks.iter().all(|a| matches!(a.1, Ask::Desire(_))));
        // One that stands still is stuck: str0m starts from it again.
        assert!(looks(0).iter().any(|a| a.1 == Ask::Restart(400_000)));
    }

    #[test]
    fn a_look_that_found_more_is_followed_by_another_soon() {
        let mut run = Run::camera();
        run.hold(1.0, 300_000).hold(20.0, 300_000);
        run.asks.clear();
        // More, but too little for the layer; then nothing further.
        run.hold(3.0, 700_000);
        let at = |run: &Run| -> Vec<_> { run.asks.iter().map(|a| a.0.as_millis()).collect() };
        assert!(
            matches!(at(&run)[..], [21_000..=21_300, 22_000..=22_400]),
            "{:?}",
            run.asks
        );
        run.asks.clear();
        run.hold(5.0, 700_000);
        assert!(run.asks.is_empty(), "{:?}", run.asks);
        assert!(run.main().paused);
    }

    #[test]
    fn a_jump_from_a_voice_to_pictures_is_measured_afresh() {
        let mut run = Run::camera();
        run.hold(1.0, 2_000_000);
        let mut at = run.now();
        let mut send = |bytes| {
            at += Duration::from_millis(20);
            run.allocator.sending(at, bytes)
        };
        assert_eq!(send(1_000), None);
        assert_eq!(send(30_000), Some(2_000_000));
        // The pictures after it are none, once there is a second of them.
        for _ in 0..70 {
            send(4_000);
        }
        for _ in 0..200 {
            assert_eq!(send(4_000), None);
        }
    }

    #[test]
    fn a_new_start_that_carries_every_layer_is_not_probed() {
        let wide = 1_700_000 * 20 / 17 + VOICE;
        for (found, asks) in [(wide, None), (wide - 1, Some(Ask::Desire(wide)))] {
            let mut run = Run::camera();
            run.hold(1.0, found);
            let now = run.now();
            assert_eq!(run.allocator.sending(now, 30_000), Some(found));
            run.asks.clear();
            run.hold(3.0, found);
            assert_eq!(run.asks.first().map(|a| a.1), asks);
            // Less than every layer needs is probed for.
            run.asks.clear();
            run.squeeze(1.0, 600_000);
            assert_eq!(run.asks[0].1, Ask::Desire(1_200_000));
        }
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
