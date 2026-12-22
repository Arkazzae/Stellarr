//! A jitter buffer for each voice, doing what the web's NetEq does for it.
//! Packets wait in sequence order and play at a target delay learnt from
//! how unevenly they arrive. A lost packet is rebuilt from the next one's
//! in-band FEC, or concealed. The delay is brought back to the target by
//! shortening or lengthening frames rather than by jumps, and whole frames
//! go only when far too much has piled up, as after a stall. Loss is told
//! by sequence number: a sender whose gate was shut skips media time with
//! nothing lost, and its next talk spurt starts afresh at the target.
//! A voice has one channel, and a shared screen's sound its left and right.

use super::{
    FRAME, Sample,
    stretch::{Step, stretch},
};
use std::{
    collections::{BTreeMap, VecDeque},
    time::Instant,
};

/// Samples in a millisecond.
const MS: f32 = 48.;
/// Arrivals the target is learnt from: 10 s of packets.
const WINDOW: usize = 500;
/// How many of those an even start counts as, so one early stall is not
/// taken for a jittery link.
const PRIOR: usize = WINDOW / 2;
/// The target's floor, its ceiling, and what it keeps over the jitter, in ms.
const MIN_TARGET: f32 = 40.;
const MAX_TARGET: f32 = 400.;
const MARGIN: f32 = 20.;
/// How far the smoothed delay may stray from the target before frames are
/// shortened or lengthened, in ms.
const BAND: f32 = 10.;
/// Past the target by this much, in ms, whole frames go at once.
const CAP: f32 = 120.;
/// Lost frames concealed in a row before skipping to what waits.
const LOST_RUN: u32 = 3;
/// Frames concealed with nothing waiting before the voice falls quiet.
const DRY_RUN: u32 = 3;
/// Packets held at most: 3 s.
const HELD: usize = 150;
/// A sequence number this far from the newest belongs to another stream.
const FAR: u64 = 1_000;
/// The most samples one packet decodes to: 120 ms.
const LONGEST: usize = 5_760;
/// Samples over which a frame is eased in after frames were dropped.
const JOIN: usize = 96;

/// What the buffer needs from a decoder.
pub(in crate::voice) trait Codec<S = f32> {
    /// Decodes a packet into `out`, returning the samples written.
    fn decode(&mut self, packet: &[u8], out: &mut [S]) -> Option<usize>;
    /// Rebuilds the frame lost just before `next` from its redundancy.
    fn recover(&mut self, next: &[u8], out: &mut [S]) -> Option<usize>;
    /// Conceals one lost frame.
    fn conceal(&mut self, out: &mut [S]) -> Option<usize>;
}

/// A decoder of as many channels as `S` has sides.
impl<S: Sample> Codec<S> for opus::Decoder {
    fn decode(&mut self, packet: &[u8], out: &mut [S]) -> Option<usize> {
        self.decode_float(packet, S::flat(out), false).ok()
    }
    // Opus takes the lost frame's length from the buffer it is given, so it
    // must be exactly that frame: the next packet's length.
    fn recover(&mut self, next: &[u8], out: &mut [S]) -> Option<usize> {
        let n = self.get_nb_samples(next).ok()?.min(out.len());
        self.decode_float(next, S::flat(&mut out[..n]), true).ok()
    }
    fn conceal(&mut self, out: &mut [S]) -> Option<usize> {
        self.decode_float(&[], S::flat(&mut out[..FRAME]), false)
            .ok()
    }
}

/// What happened to a voice, for diagnostics and tests.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(in crate::voice) struct Stats {
    /// Packets decoded and played.
    pub played: u64,
    /// Lost frames rebuilt from the next packet's FEC.
    pub recovered: u64,
    /// Lost frames concealed.
    pub concealed: u64,
    /// Frames concealed while nothing waited.
    pub dry: u64,
    /// Packets that came after their turn.
    pub late: u64,
    /// Packets dropped to catch up.
    pub dropped: u64,
    pub shortened: u64,
    pub lengthened: u64,
    /// Starts afresh for another stream.
    pub resets: u64,
}

struct Packet {
    arrival: Instant,
    payload: Vec<u8>,
}

pub(in crate::voice) struct Jitter<C = opus::Decoder, S = f32> {
    codec: C,
    packets: BTreeMap<u64, Packet>,
    /// The sequence number to play next; none while the voice is quiet.
    next: Option<u64>,
    /// The last one played, so a packet behind it is known to be late.
    played: Option<u64>,
    /// The highest sequence number seen and its media time.
    newest: Option<(u64, u64)>,
    /// Decoded samples not yet handed out.
    ready: VecDeque<S>,
    /// Samples in the last decoded packet.
    frame: usize,
    lost_run: u32,
    dry_run: u32,
    /// The first arrival and its media time: the zero of `delays`.
    clock: Option<(Instant, u64)>,
    /// How late each recent packet came, in ms, against the first.
    delays: VecDeque<f32>,
    sorted: Vec<f32>,
    target: f32,
    /// The delay held, smoothed, in ms.
    level: f32,
    /// A slowly falling peak of the frames' power, so a pause is told from speech.
    loud: f32,
    /// The last sample handed out, and whether the next frame must ease in
    /// from it.
    last: S,
    join: bool,
    scratch: Box<[S]>,
    pub stats: Stats,
}

impl Jitter {
    pub fn opus() -> Option<Self> {
        opus::Decoder::new(48_000, opus::Channels::Mono)
            .ok()
            .map(Self::new)
    }
}
/// The buffer of a shared screen's sound.
pub(in crate::voice) type Stereo = Jitter<opus::Decoder, [f32; 2]>;
impl Stereo {
    /// A sound sent in one channel plays the same on both sides.
    pub fn stereo() -> Option<Self> {
        opus::Decoder::new(48_000, opus::Channels::Stereo)
            .ok()
            .map(Self::new)
    }
}

impl<S: Sample, C: Codec<S>> Jitter<C, S> {
    pub fn new(codec: C) -> Self {
        let mut jitter = Self {
            codec,
            packets: BTreeMap::new(),
            next: None,
            played: None,
            newest: None,
            ready: VecDeque::with_capacity(4 * FRAME),
            frame: FRAME,
            lost_run: 0,
            dry_run: 0,
            clock: None,
            delays: VecDeque::with_capacity(WINDOW),
            sorted: Vec::with_capacity(WINDOW),
            target: MIN_TARGET,
            level: 0.,
            loud: 0.,
            last: S::SILENT,
            join: false,
            scratch: vec![S::SILENT; LONGEST].into_boxed_slice(),
            stats: Stats::default(),
        };
        jitter.forget();
        jitter
    }
    /// The delay it aims for, in ms.
    pub fn target_ms(&self) -> f32 {
        self.target
    }
    /// The delay it holds now, in ms: what waits and what is decoded.
    pub fn delay_ms(&self) -> f32 {
        let first = self.next.or_else(|| self.packets.keys().next().copied());
        let waiting = match (first, self.packets.keys().next_back()) {
            (Some(first), Some(&last)) if last >= first => (last + 1 - first) as usize * self.frame,
            _ => 0,
        };
        (waiting + self.ready.len()) as f32 / MS
    }
    /// Takes a packet: its RTP sequence number and media time at 48 kHz,
    /// both extended past wrapping, and when it arrived.
    pub fn push(&mut self, seq: u64, time: u64, arrival: Instant, payload: Vec<u8>) {
        if payload.is_empty() {
            return;
        }
        if self.newest.is_some_and(|(s, t)| {
            s.abs_diff(seq) > FAR || (seq > s && time <= t) || (seq < s && time >= t)
        }) {
            self.reset();
        }
        let (zero, media) = *self.clock.get_or_insert((arrival, time));
        let waited = arrival.saturating_duration_since(zero).as_secs_f32() * 1000.;
        let delay = waited - (time as i64 - media as i64) as f32 / MS;
        if self.delays.len() == WINDOW {
            self.delays.pop_front();
        }
        self.delays.push_back(delay);
        if self.newest.is_none_or(|(s, _)| seq > s) {
            self.newest = Some((seq, time));
        }
        if self
            .next
            .or(self.played.map(|p| p + 1))
            .is_some_and(|n| seq < n)
        {
            self.stats.late += 1;
            return;
        }
        if self.packets.len() == HELD {
            self.packets.pop_first();
        }
        self.packets
            .entry(seq)
            .or_insert(Packet { arrival, payload });
    }
    /// Starts afresh for another stream, keeping the target it had learnt.
    pub fn reset(&mut self) {
        self.packets.clear();
        (self.next, self.played, self.newest) = (None, None, None);
        self.ready.clear();
        (self.lost_run, self.dry_run) = (0, 0);
        self.join = true;
        self.forget();
        self.stats.resets += 1;
    }
    fn forget(&mut self) {
        self.clock = None;
        self.delays.clear();
        self.delays.extend(std::iter::repeat_n(0., PRIOR));
    }
    /// The next 20 ms of this voice. False when it was silent: nothing was
    /// waiting, or the buffer is filling up to its target.
    pub fn pull(&mut self, now: Instant, out: &mut [S; FRAME]) -> bool {
        self.retarget();
        let mut sounding = false;
        while self.ready.len() < FRAME {
            match self.step(now) {
                Some(()) => sounding = true,
                None => break,
            }
        }
        let n = FRAME.min(self.ready.len());
        for (o, s) in out.iter_mut().zip(self.ready.drain(..n)) {
            *o = s;
        }
        out[n..].fill(S::SILENT);
        self.last = out[FRAME - 1];
        sounding
    }
    /// The 95th percentile of how late packets come, over the least late:
    /// what the target must cover, as NetEq aims to have 95% on time.
    fn retarget(&mut self) {
        self.sorted.clear();
        self.sorted.extend(self.delays.iter().copied());
        let k = self.sorted.len() * 95 / 100;
        if k == 0 {
            return;
        }
        let (below, high, _) = self.sorted.select_nth_unstable_by(k, f32::total_cmp);
        let low = below.iter().copied().fold(*high, f32::min);
        self.target = (*high - low + MARGIN).clamp(MIN_TARGET, MAX_TARGET);
    }
    /// Puts the next frame in `ready`; none when nothing is to be played.
    fn step(&mut self, now: Instant) -> Option<()> {
        let span = self.delay_ms();
        let next = match self.next {
            Some(next) => next,
            None => {
                // A quiet voice starts again once the target is held, or once
                // the first packet has waited that long.
                let (&first, packet) = self.packets.iter().next()?;
                let waited = now.saturating_duration_since(packet.arrival).as_secs_f32() * 1000.;
                if span < self.target && waited < self.target {
                    return None;
                }
                (self.lost_run, self.dry_run) = (0, 0);
                self.level = span;
                first
            }
        };
        self.next = Some(next);
        if span > self.target + CAP {
            self.catch_up();
            return self.step(now);
        }
        if let Some(packet) = self.packets.remove(&next) {
            self.next = Some(next + 1);
            self.played = Some(next);
            match self.codec.decode(&packet.payload, &mut self.scratch) {
                Some(n) if n > 0 => {
                    (self.lost_run, self.dry_run, self.frame) = (0, 0, n);
                    self.stats.played += 1;
                    self.place(n, span);
                }
                _ => {
                    self.stats.concealed += 1;
                    self.conceal();
                }
            }
            return Some(());
        }
        if let Some((&after, _)) = self.packets.range(next + 1..).next() {
            // Lost: rebuilt from the next packet's FEC, else concealed.
            self.next = Some(next + 1);
            self.played = Some(next);
            self.dry_run = 0;
            let rebuilt = (after == next + 1)
                .then(|| {
                    self.codec
                        .recover(&self.packets[&after].payload, &mut self.scratch)
                })
                .flatten()
                .filter(|n| *n > 0);
            match rebuilt {
                Some(n) => {
                    self.stats.recovered += 1;
                    self.lost_run = 0;
                    self.append(n);
                }
                None => {
                    self.stats.concealed += 1;
                    self.conceal();
                    self.lost_run += 1;
                    if self.lost_run >= LOST_RUN {
                        self.next = Some(after);
                        self.lost_run = 0;
                    }
                }
            }
            return Some(());
        }
        // Nothing waits: a little is concealed in case the packet is only
        // late, then the voice falls quiet until more comes.
        if self.dry_run >= DRY_RUN {
            self.next = None;
            return None;
        }
        self.dry_run += 1;
        self.stats.dry += 1;
        self.conceal();
        Some(())
    }
    fn conceal(&mut self) {
        let n = self.codec.conceal(&mut self.scratch).unwrap_or(0);
        self.append(n);
    }
    /// Far behind, as after a stall: drops what is decoded and the oldest
    /// packets until the target is held again. They are still decoded, so
    /// the decoder runs on without a break, and the next frame eases in.
    fn catch_up(&mut self) {
        self.ready.clear();
        while self.delay_ms() > self.target + self.frame as f32 / MS {
            let Some((seq, packet)) = self.packets.pop_first() else {
                break;
            };
            let _ = self.codec.decode(&packet.payload, &mut self.scratch);
            self.next = Some(seq + 1);
            self.played = Some(seq);
            self.stats.dropped += 1;
        }
        self.level = self.delay_ms();
        self.join = true;
    }
    /// Puts a decoded frame in `ready`, shortened or lengthened when the
    /// smoothed delay has strayed from the target.
    fn place(&mut self, n: usize, span: f32) {
        let frame = &self.scratch[..n];
        let sides = frame.iter().flat_map(|s| s.sides());
        let power = sides.map(|x| x * x).sum::<f32>() / (n * S::SILENT.sides().len()) as f32;
        self.loud = (self.loud * 0.995).max(power);
        let quiet = power < self.loud * 0.01 || power < 1e-7;
        self.level += (span - self.level) / 8.;
        let step = if self.level > self.target + BAND && span > self.target {
            Some(Step::Shorten)
        } else if self.level < self.target - BAND && span < self.target {
            Some(Step::Lengthen)
        } else {
            None
        };
        let (Some(step), Ok(whole)) = (step, <&[S; FRAME]>::try_from(frame)) else {
            return self.append(n);
        };
        let before = self.ready.len();
        let prev = self.ready.back().copied().unwrap_or(self.last);
        let changed = stretch(whole, quiet, step, &mut self.ready);
        self.ease(before, prev);
        let ms = changed as f32 / MS;
        match step {
            _ if changed == 0 => {}
            Step::Shorten => {
                self.stats.shortened += 1;
                self.level -= ms;
            }
            Step::Lengthen => {
                self.stats.lengthened += 1;
                self.level += ms;
            }
        }
    }
    fn append(&mut self, n: usize) {
        let before = self.ready.len();
        let prev = self.ready.back().copied().unwrap_or(self.last);
        self.ready.extend(self.scratch[..n].iter().copied());
        self.ease(before, prev);
    }
    /// After a drop, the new samples from `from` on start at the last one
    /// played and ease onto their own course.
    fn ease(&mut self, from: usize, prev: S) {
        if !std::mem::take(&mut self.join) || self.ready.len() <= from {
            return;
        }
        let offset = prev.with(self.ready[from], |prev, first| prev - first);
        let end = self.ready.len().min(from + JOIN);
        for (i, s) in self.ready.range_mut(from..end).enumerate() {
            let part = 1. - i as f32 / JOIN as f32;
            *s = s.with(offset, |s, offset| s + offset * part);
        }
    }
}

#[cfg(test)]
mod tests;
